// [LAYER: PLUMBING]
//! Pure, bounded Strict-FIFO Queue (`BoundedFifoQueue<T>`) with a causally-ordered reserved
//! control lane (preventing barrier/shutdown drops under saturation), `PriorityFifoQueue<T>`
//! with `(priority DESC, seq ASC)` BroccoliQueue scheduling order, and a zero-dependency
//! reusable `BufferPool` with RAII return-on-drop.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};
use std::sync::{Arc, Mutex};

/// Behavior when a bounded queue reaches its `max_items` or `max_bytes` ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FifoOverflowPolicy {
    /// Reject incoming items with an explicit backpressure error (required for WAL durability).
    RejectNew,
    /// Evict oldest FIFO items until the new item fits (ideal for bounded telemetry/audit rings).
    DropOldest,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FifoQueueStats {
    pub depth: usize,
    pub max_items: usize,
    pub used_bytes: usize,
    pub max_bytes: usize,
    pub peak_depth: usize,
    pub peak_bytes: usize,
    pub enqueued_total: u64,
    pub control_enqueued_total: u64,
    pub dequeued_total: u64,
    pub rejected_total: u64,
    pub dropped_oldest_total: u64,
    pub next_seq: u64,
}

struct FifoEntry<T> {
    seq: u64,
    bytes: usize,
    item: T,
}

/// Strict FIFO ring queue enforcing simultaneous item-count and byte-budget limits on data items,
/// paired with a causally-sequenced reserved control lane so `Barrier`/`Shutdown` signals never
/// drop under full backpressure while still executing strictly after all preceding data items.
pub struct BoundedFifoQueue<T> {
    max_items: usize,
    max_bytes: usize,
    policy: FifoOverflowPolicy,
    ring: VecDeque<FifoEntry<T>>,
    control_ring: VecDeque<FifoEntry<T>>,
    used_bytes: usize,
    peak_depth: usize,
    peak_bytes: usize,
    next_seq: u64,
    enqueued_total: u64,
    control_enqueued_total: u64,
    dequeued_total: u64,
    rejected_total: u64,
    dropped_oldest_total: u64,
}

impl<T> BoundedFifoQueue<T> {
    pub fn new(max_items: usize, max_bytes: usize, policy: FifoOverflowPolicy) -> Self {
        let cap = max_items.max(1);
        Self {
            max_items: cap,
            max_bytes: max_bytes.max(1),
            policy,
            ring: VecDeque::with_capacity(cap.min(1024)),
            control_ring: VecDeque::with_capacity(16),
            used_bytes: 0,
            peak_depth: 0,
            peak_bytes: 0,
            next_seq: 1,
            enqueued_total: 0,
            control_enqueued_total: 0,
            dequeued_total: 0,
            rejected_total: 0,
            dropped_oldest_total: 0,
        }
    }

    /// Enqueues `item` with estimated footprint `bytes` at the FIFO tail, returning its strict
    /// monotonic sequence number on admission.
    pub fn try_enqueue(&mut self, item: T, bytes: usize) -> Result<u64, String> {
        if bytes > self.max_bytes {
            self.rejected_total = self.rejected_total.saturating_add(1);
            return Err(format!(
                "FIFO_ITEM_TOO_LARGE: item={}B exceeds max_bytes={}B",
                bytes, self.max_bytes
            ));
        }

        while self.ring.len() >= self.max_items
            || self.used_bytes.saturating_add(bytes) > self.max_bytes
        {
            match self.policy {
                FifoOverflowPolicy::RejectNew => {
                    self.rejected_total = self.rejected_total.saturating_add(1);
                    return Err(format!(
                        "FIFO_QUEUE_FULL: depth={}/{}, bytes={}/{}",
                        self.ring.len(),
                        self.max_items,
                        self.used_bytes,
                        self.max_bytes
                    ));
                }
                FifoOverflowPolicy::DropOldest => {
                    if let Some(dropped) = self.ring.pop_front() {
                        self.used_bytes = self.used_bytes.saturating_sub(dropped.bytes);
                        self.dropped_oldest_total = self.dropped_oldest_total.saturating_add(1);
                    } else {
                        break;
                    }
                }
            }
        }

        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.ring.push_back(FifoEntry { seq, bytes, item });
        self.used_bytes = self.used_bytes.saturating_add(bytes);
        self.enqueued_total = self.enqueued_total.saturating_add(1);
        let depth = self.ring.len() + self.control_ring.len();
        if depth > self.peak_depth {
            self.peak_depth = depth;
        }
        if self.used_bytes > self.peak_bytes {
            self.peak_bytes = self.used_bytes;
        }
        Ok(seq)
    }

    /// Enqueues a reserved control signal (e.g. WAL `Barrier` or `Shutdown`) bypassing data
    /// `max_items`/`max_bytes` ceilings while preserving exact causal FIFO sequence order.
    pub fn enqueue_control(&mut self, item: T) -> u64 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.control_ring.push_back(FifoEntry {
            seq,
            bytes: 0,
            item,
        });
        self.control_enqueued_total = self.control_enqueued_total.saturating_add(1);
        let depth = self.ring.len() + self.control_ring.len();
        if depth > self.peak_depth {
            self.peak_depth = depth;
        }
        seq
    }

    /// Dequeues the oldest `(seq, item)` across data and control lanes in exact sequence order in O(1).
    pub fn dequeue(&mut self) -> Option<(u64, T)> {
        let take_control = match (self.ring.front(), self.control_ring.front()) {
            (Some(d), Some(c)) => c.seq < d.seq,
            (None, Some(_)) => true,
            _ => false,
        };
        let entry = if take_control {
            self.control_ring.pop_front()?
        } else {
            let e = self.ring.pop_front()?;
            self.used_bytes = self.used_bytes.saturating_sub(e.bytes);
            e
        };
        self.dequeued_total = self.dequeued_total.saturating_add(1);
        Some((entry.seq, entry.item))
    }

    /// Drains up to `max_batch` items in strict causal FIFO order (used for group-commit coalescing).
    pub fn drain_batch(&mut self, max_batch: usize) -> Vec<(u64, T)> {
        let take = max_batch.min(self.len());
        let mut out = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(pair) = self.dequeue() {
                out.push(pair);
            }
        }
        out
    }

    pub fn peek(&self) -> Option<(u64, &T)> {
        match (self.ring.front(), self.control_ring.front()) {
            (Some(d), Some(c)) if c.seq < d.seq => Some((c.seq, &c.item)),
            (Some(d), _) => Some((d.seq, &d.item)),
            (None, Some(c)) => Some((c.seq, &c.item)),
            (None, None) => None,
        }
    }

    pub fn len(&self) -> usize {
        self.ring.len() + self.control_ring.len()
    }

    pub fn data_len(&self) -> usize {
        self.ring.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ring.is_empty() && self.control_ring.is_empty()
    }

    pub fn stats(&self) -> FifoQueueStats {
        FifoQueueStats {
            depth: self.len(),
            max_items: self.max_items,
            used_bytes: self.used_bytes,
            max_bytes: self.max_bytes,
            peak_depth: self.peak_depth,
            peak_bytes: self.peak_bytes,
            enqueued_total: self.enqueued_total,
            control_enqueued_total: self.control_enqueued_total,
            dequeued_total: self.dequeued_total,
            rejected_total: self.rejected_total,
            dropped_oldest_total: self.dropped_oldest_total,
            next_seq: self.next_seq,
        }
    }
}

struct PriorityEntry<T> {
    priority: i32,
    seq: u64,
    bytes: usize,
    item: T,
}

impl<T> PartialEq for PriorityEntry<T> {
    fn eq(&self, other: &Self) -> bool {
        self.priority == other.priority && self.seq == other.seq
    }
}

impl<T> Eq for PriorityEntry<T> {}

impl<T> PartialOrd for PriorityEntry<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for PriorityEntry<T> {
    /// Higher `priority` runs first; equal priorities preserve strict FIFO (`seq` ascending).
    fn cmp(&self, other: &Self) -> Ordering {
        self.priority
            .cmp(&other.priority)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

/// Bounded Priority + Strict-FIFO Queue (`(priority DESC, seq ASC)`) enforcing simultaneous
/// item-count and byte-budget limits in O(log N) per enqueue/dequeue.
pub struct PriorityFifoQueue<T> {
    max_items: usize,
    max_bytes: usize,
    heap: BinaryHeap<PriorityEntry<T>>,
    used_bytes: usize,
    peak_depth: usize,
    peak_bytes: usize,
    next_seq: u64,
    enqueued_total: u64,
    dequeued_total: u64,
    rejected_total: u64,
}

impl<T> PriorityFifoQueue<T> {
    pub fn new(max_items: usize, max_bytes: usize) -> Self {
        let cap = max_items.max(1);
        Self {
            max_items: cap,
            max_bytes: max_bytes.max(1),
            heap: BinaryHeap::with_capacity(cap.min(1024)),
            used_bytes: 0,
            peak_depth: 0,
            peak_bytes: 0,
            next_seq: 1,
            enqueued_total: 0,
            dequeued_total: 0,
            rejected_total: 0,
        }
    }

    pub fn try_enqueue(&mut self, item: T, priority: i32, bytes: usize) -> Result<u64, String> {
        if bytes > self.max_bytes {
            self.rejected_total = self.rejected_total.saturating_add(1);
            return Err(format!(
                "PRIORITY_FIFO_ITEM_TOO_LARGE: item={}B exceeds max_bytes={}B",
                bytes, self.max_bytes
            ));
        }
        if self.heap.len() >= self.max_items || self.used_bytes.saturating_add(bytes) > self.max_bytes
        {
            self.rejected_total = self.rejected_total.saturating_add(1);
            return Err(format!(
                "PRIORITY_FIFO_QUEUE_FULL: depth={}/{}, bytes={}/{}",
                self.heap.len(),
                self.max_items,
                self.used_bytes,
                self.max_bytes
            ));
        }
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.heap.push(PriorityEntry {
            priority,
            seq,
            bytes,
            item,
        });
        self.used_bytes = self.used_bytes.saturating_add(bytes);
        self.enqueued_total = self.enqueued_total.saturating_add(1);
        if self.heap.len() > self.peak_depth {
            self.peak_depth = self.heap.len();
        }
        if self.used_bytes > self.peak_bytes {
            self.peak_bytes = self.used_bytes;
        }
        Ok(seq)
    }

    pub fn dequeue(&mut self) -> Option<(i32, u64, T)> {
        let entry = self.heap.pop()?;
        self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
        self.dequeued_total = self.dequeued_total.saturating_add(1);
        Some((entry.priority, entry.seq, entry.item))
    }

    pub fn drain_batch(&mut self, max_batch: usize) -> Vec<(i32, u64, T)> {
        let take = max_batch.min(self.heap.len());
        let mut out = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(triple) = self.dequeue() {
                out.push(triple);
            }
        }
        out
    }

    pub fn peek(&self) -> Option<(i32, u64, &T)> {
        self.heap.peek().map(|e| (e.priority, e.seq, &e.item))
    }

    pub fn len(&self) -> usize {
        self.heap.len()
    }

    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    pub fn stats(&self) -> FifoQueueStats {
        FifoQueueStats {
            depth: self.heap.len(),
            max_items: self.max_items,
            used_bytes: self.used_bytes,
            max_bytes: self.max_bytes,
            peak_depth: self.peak_depth,
            peak_bytes: self.peak_bytes,
            enqueued_total: self.enqueued_total,
            control_enqueued_total: 0,
            dequeued_total: self.dequeued_total,
            rejected_total: self.rejected_total,
            dropped_oldest_total: 0,
            next_seq: self.next_seq,
        }
    }
}

struct PoolInner {
    buffers: Vec<Vec<u8>>,
    max_pooled: usize,
    max_buf_cap: usize,
    reuses: u64,
    allocs: u64,
}

/// Thread-safe reusable byte-buffer pool minimizing heap churn on hot JSONB/object I/O paths.
#[derive(Clone)]
pub struct BufferPool {
    inner: Arc<Mutex<PoolInner>>,
}

impl BufferPool {
    pub fn new(max_pooled: usize, max_buf_cap: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(PoolInner {
                buffers: Vec::with_capacity(max_pooled.min(64)),
                max_pooled: max_pooled.max(1),
                max_buf_cap: max_buf_cap.max(4096),
                reuses: 0,
                allocs: 0,
            })),
        }
    }

    /// Checks out a cleared `PooledBuffer` with at least `min_cap` capacity; returned to pool on Drop.
    pub fn checkout(&self, min_cap: usize) -> PooledBuffer {
        let buf = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(mut existing) = guard.buffers.pop() {
                existing.clear();
                if existing.capacity() < min_cap {
                    existing.reserve(min_cap - existing.capacity());
                }
                guard.reuses = guard.reuses.saturating_add(1);
                existing
            } else {
                guard.allocs = guard.allocs.saturating_add(1);
                Vec::with_capacity(min_cap)
            }
        };
        PooledBuffer {
            buf,
            pool: Arc::clone(&self.inner),
        }
    }

    /// Returns `(reuses, allocs, currently_idle_buffers)`.
    pub fn stats(&self) -> (u64, u64, usize) {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (guard.reuses, guard.allocs, guard.buffers.len())
    }
}

/// RAII handle wrapping a pooled `Vec<u8>` that automatically returns its allocation on `Drop`.
pub struct PooledBuffer {
    buf: Vec<u8>,
    pool: Arc<Mutex<PoolInner>>,
}

impl PooledBuffer {
    pub fn as_mut_vec(&mut self) -> &mut Vec<u8> {
        &mut self.buf
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }
}

impl Drop for PooledBuffer {
    fn drop(&mut self) {
        let mut guard = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        if guard.buffers.len() < guard.max_pooled && self.buf.capacity() <= guard.max_buf_cap {
            let mut returned = std::mem::take(&mut self.buf);
            returned.clear();
            guard.buffers.push(returned);
        }
    }
}
