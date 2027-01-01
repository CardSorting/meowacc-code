// [LAYER: PLUMBING]
//! Bounded, thread-safe reusable byte-buffer pool (0% I/O, zero top-level mutable state).
//! Eliminates hot-path heap allocation churn during high-throughput telemetry batching while
//! dropping oversized buffers on return so a single burst can NEVER permanently balloon RSS.

use std::sync::{Arc, Mutex};

/// Snapshot of buffer pool reuse efficiency & active capacity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BufferPoolStats {
    pub pooled_available: usize,
    pub max_pooled: usize,
    pub hits: u64,
    pub misses: u64,
    pub returned: u64,
    pub oversized_dropped: u64,
    pub pool_full_dropped: u64,
    pub in_flight: usize,
    pub peak_in_flight: usize,
}

#[derive(Debug)]
struct PoolInner {
    buffers: Vec<Vec<u8>>,
    max_pooled: usize,
    initial_capacity: usize,
    max_retain_capacity: usize,
    hits: u64,
    misses: u64,
    returned: u64,
    oversized_dropped: u64,
    pool_full_dropped: u64,
    in_flight: usize,
    peak_in_flight: usize,
}

/// Thread-safe bounded byte buffer pool issuing RAII [`PooledByteBuffer`] leases.
#[derive(Debug, Clone)]
pub struct ByteBufferPool {
    inner: Arc<Mutex<PoolInner>>,
}

impl ByteBufferPool {
    pub fn new(max_pooled: usize, initial_capacity: usize, max_retain_capacity: usize) -> Self {
        let cap_pool = max_pooled.clamp(1, 256);
        let init_cap = initial_capacity.clamp(256, 1024 * 1024);
        let retain_cap = max_retain_capacity.max(init_cap).min(4 * 1024 * 1024);
        Self {
            inner: Arc::new(Mutex::new(PoolInner {
                buffers: Vec::with_capacity(cap_pool),
                max_pooled: cap_pool,
                initial_capacity: init_cap,
                max_retain_capacity: retain_cap,
                hits: 0,
                misses: 0,
                returned: 0,
                oversized_dropped: 0,
                pool_full_dropped: 0,
                in_flight: 0,
                peak_in_flight: 0,
            })),
        }
    }

    /// Checks out a cleared byte buffer from the pool (or allocates a fresh one if empty).
    pub fn checkout(&self) -> PooledByteBuffer {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let buf = match g.buffers.pop() {
            Some(mut b) => {
                b.clear();
                g.hits = g.hits.saturating_add(1);
                b
            }
            None => {
                g.misses = g.misses.saturating_add(1);
                Vec::with_capacity(g.initial_capacity)
            }
        };
        g.in_flight = g.in_flight.saturating_add(1);
        g.peak_in_flight = g.peak_in_flight.max(g.in_flight);
        PooledByteBuffer {
            buf: Some(buf),
            pool: Arc::clone(&self.inner),
        }
    }

    /// Returns a point-in-time snapshot of pool hit-rate and memory bounds.
    pub fn stats(&self) -> BufferPoolStats {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        BufferPoolStats {
            pooled_available: g.buffers.len(),
            max_pooled: g.max_pooled,
            hits: g.hits,
            misses: g.misses,
            returned: g.returned,
            oversized_dropped: g.oversized_dropped,
            pool_full_dropped: g.pool_full_dropped,
            in_flight: g.in_flight,
            peak_in_flight: g.peak_in_flight,
        }
    }
}

impl Default for ByteBufferPool {
    fn default() -> Self {
        Self::new(32, 16 * 1024, 256 * 1024)
    }
}

/// RAII byte buffer lease that clears and returns its allocation to [`ByteBufferPool`] on drop.
pub struct PooledByteBuffer {
    buf: Option<Vec<u8>>,
    pool: Arc<Mutex<PoolInner>>,
}

impl PooledByteBuffer {
    pub fn as_slice(&self) -> &[u8] {
        self.buf.as_deref().unwrap_or(&[])
    }

    pub fn as_mut_vec(&mut self) -> &mut Vec<u8> {
        self.buf.as_mut().expect("pooled buffer active until drop")
    }

    pub fn len(&self) -> usize {
        self.as_slice().len()
    }

    pub fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }
}

impl Drop for PooledByteBuffer {
    fn drop(&mut self) {
        let Some(mut buf) = self.buf.take() else {
            return;
        };
        buf.clear();
        let mut g = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        g.in_flight = g.in_flight.saturating_sub(1);
        if buf.capacity() > g.max_retain_capacity {
            g.oversized_dropped = g.oversized_dropped.saturating_add(1);
            return;
        }
        if g.buffers.len() >= g.max_pooled {
            g.pool_full_dropped = g.pool_full_dropped.saturating_add(1);
            return;
        }
        g.returned = g.returned.saturating_add(1);
        g.buffers.push(buf);
    }
}
