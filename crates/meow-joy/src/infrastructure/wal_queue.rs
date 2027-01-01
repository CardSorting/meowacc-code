// [LAYER: INFRASTRUCTURE]
//! Off-Lock Group-Commit Strict-FIFO Background Persistence Queue (`AsyncPersistenceQueue`)
//! modeled on `HEAV3NS-OVER`'s `FifoWalWorker` (`ADR-0021` / `ADR-0023`).
//!
//! Guarantees:
//! 1. **Zero Hot-Path Disk Stall**: Callers enqueue binary `GLXB` v3 cache/state payloads in
//!    microseconds without blocking on disk serialization or rename syscalls.
//! 2. **Reserved Control Lane (`BoundedFifoQueue::enqueue_control`)**: `Barrier` and `Shutdown`
//!    commands bypass data item/byte ceilings while preserving exact causal FIFO sequence order,
//!    so flushing NEVER drops or deadlocks under full saturation.
//! 3. **Last-Write-Wins Batch Coalescing**: Multiple rapid writes targeting the same path inside
//!    one group-commit batch coalesce into a single atomic write + `.bak` rotation, cutting disk
//!    amplification and eliminating concurrent temp-file thrashing.

use crate::infrastructure::state_io::write_bytes_atomic_with_backup;
use crate::plumbing::fifo_queue::{BoundedFifoQueue, FifoOverflowPolicy};
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const GROUP_COMMIT_MAX_BATCH: usize = 64;
const DEFAULT_QUEUE_MAX_ITEMS: usize = 512;
const DEFAULT_QUEUE_MAX_BYTES: usize = 64 * 1024 * 1024;
const BARRIER_TIMEOUT_SECS: u64 = 10;

enum PersistCmd {
    WriteAtomic {
        target: PathBuf,
        bytes: Vec<u8>,
        keep_backup: bool,
    },
    Barrier {
        reply: mpsc::SyncSender<()>,
    },
    Shutdown,
}

struct QueueInner {
    queue: BoundedFifoQueue<PersistCmd>,
    closed: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PersistenceQueueStats {
    pub depth: usize,
    pub max_items: usize,
    pub peak_depth: usize,
    pub enqueued_total: u64,
    pub coalesced_total: u64,
    pub group_commits: u64,
    pub rejected_total: u64,
    pub failed_writes: u64,
    pub ewma_commit_us: u64,
}

pub struct AsyncPersistenceQueue {
    shared: Arc<(Mutex<QueueInner>, Condvar)>,
    coalesced_total: Arc<AtomicU64>,
    group_commits: Arc<AtomicU64>,
    failed_writes: Arc<AtomicU64>,
    ewma_commit_us: Arc<AtomicU64>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl AsyncPersistenceQueue {
    pub fn spawn(max_items: usize, max_bytes: usize) -> Result<Self, String> {
        let shared = Arc::new((
            Mutex::new(QueueInner {
                queue: BoundedFifoQueue::new(max_items, max_bytes, FifoOverflowPolicy::RejectNew),
                closed: false,
            }),
            Condvar::new(),
        ));
        let coalesced_total = Arc::new(AtomicU64::new(0));
        let group_commits = Arc::new(AtomicU64::new(0));
        let failed_writes = Arc::new(AtomicU64::new(0));
        let ewma_commit_us = Arc::new(AtomicU64::new(0));

        let w_shared = Arc::clone(&shared);
        let w_coal = Arc::clone(&coalesced_total);
        let w_gc = Arc::clone(&group_commits);
        let w_fail = Arc::clone(&failed_writes);
        let w_ewma = Arc::clone(&ewma_commit_us);

        let handle = std::thread::Builder::new()
            .name("meow-joy-jsonb-wal".to_string())
            .spawn(move || {
                Self::worker_loop(&w_shared, &w_coal, &w_gc, &w_fail, &w_ewma);
            })
            .map_err(|e| format!("Failed spawning persistence queue worker: {e}"))?;

        Ok(Self {
            shared,
            coalesced_total,
            group_commits,
            failed_writes,
            ewma_commit_us,
            join: Mutex::new(Some(handle)),
        })
    }

    fn drain_next_batch(shared: &Arc<(Mutex<QueueInner>, Condvar)>) -> Option<Vec<(u64, PersistCmd)>> {
        let (lock, cvar) = &**shared;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        while guard.queue.is_empty() && !guard.closed {
            let (next_g, _) = cvar
                .wait_timeout(guard, Duration::from_millis(250))
                .unwrap_or_else(|e| e.into_inner());
            guard = next_g;
        }
        if guard.queue.is_empty() && guard.closed {
            return None;
        }
        Some(guard.queue.drain_batch(GROUP_COMMIT_MAX_BATCH))
    }

    fn process_batch(
        batch: Vec<(u64, PersistCmd)>,
        pending: &mut Vec<(PathBuf, Vec<u8>, bool)>,
        barriers: &mut Vec<mpsc::SyncSender<()>>,
        coalesced_total: &AtomicU64,
        group_commits: &AtomicU64,
        failed_writes: &AtomicU64,
        ewma_commit_us: &AtomicU64,
    ) -> bool {
        pending.clear();
        barriers.clear();
        let mut shutdown = false;

        for (_, cmd) in batch {
            match cmd {
                PersistCmd::WriteAtomic { target, bytes, keep_backup } => {
                    pending.push((target, bytes, keep_backup));
                }
                PersistCmd::Barrier { reply } => {
                    if !pending.is_empty() {
                        Self::flush_coalesced(pending, coalesced_total, group_commits, failed_writes, ewma_commit_us);
                    }
                    barriers.push(reply);
                }
                PersistCmd::Shutdown => {
                    shutdown = true;
                    break;
                }
            }
        }
        if !pending.is_empty() {
            Self::flush_coalesced(pending, coalesced_total, group_commits, failed_writes, ewma_commit_us);
        }
        for b in barriers.drain(..) {
            let _ = b.send(());
        }
        shutdown
    }

    fn worker_loop(
        shared: &Arc<(Mutex<QueueInner>, Condvar)>,
        coalesced_total: &AtomicU64,
        group_commits: &AtomicU64,
        failed_writes: &AtomicU64,
        ewma_commit_us: &AtomicU64,
    ) {
        let mut pending: Vec<(PathBuf, Vec<u8>, bool)> = Vec::with_capacity(16);
        let mut barriers: Vec<mpsc::SyncSender<()>> = Vec::with_capacity(4);
        while let Some(batch) = Self::drain_next_batch(shared) {
            if Self::process_batch(
                batch,
                &mut pending,
                &mut barriers,
                coalesced_total,
                group_commits,
                failed_writes,
                ewma_commit_us,
            ) {
                break;
            }
        }
    }

    fn flush_coalesced(
        pending: &mut Vec<(PathBuf, Vec<u8>, bool)>,
        coalesced_total: &AtomicU64,
        group_commits: &AtomicU64,
        failed_writes: &AtomicU64,
        ewma_commit_us: &AtomicU64,
    ) {
        let started = Instant::now();
        let raw_len = pending.len();
        if raw_len == 1 {
            // Uncontended single-write fast path: zero FxHashMap or PathBuf allocations!
            let (target, bytes, keep_backup) = pending.pop().unwrap();
            if write_bytes_atomic_with_backup(&target, &bytes, keep_backup).is_err() {
                failed_writes.fetch_add(1, Ordering::Relaxed);
            }
        } else {
            // Last-write-wins coalescing per path using borrowed `&Path` keys (zero PathBuf clones!).
            let mut latest_idx: FxHashMap<&Path, usize> =
                FxHashMap::with_capacity_and_hasher(raw_len, Default::default());
            for (i, (p, _, _)) in pending.iter().enumerate() {
                latest_idx.insert(p.as_path(), i);
            }
            let coalesced = raw_len.saturating_sub(latest_idx.len()) as u64;
            if coalesced > 0 {
                coalesced_total.fetch_add(coalesced, Ordering::Relaxed);
            }
            let mut keep = vec![false; raw_len];
            for &idx in latest_idx.values() {
                keep[idx] = true;
            }
            drop(latest_idx);

            for (i, (target, bytes, keep_backup)) in pending.drain(..).enumerate() {
                if !keep[i] {
                    continue;
                }
                if write_bytes_atomic_with_backup(&target, &bytes, keep_backup).is_err() {
                    failed_writes.fetch_add(1, Ordering::Relaxed);
                }
            }
        }

        let elapsed_us = started.elapsed().as_micros() as u64;
        let prev = ewma_commit_us.load(Ordering::Relaxed);
        let next = if prev == 0 {
            elapsed_us
        } else {
            (prev.saturating_mul(7).saturating_add(elapsed_us)) / 8
        };
        ewma_commit_us.store(next, Ordering::Relaxed);
        group_commits.fetch_add(1, Ordering::Relaxed);
    }

    /// Enqueues an atomic write off the hot path. Returns `Err` immediately under saturation (never blocks).
    pub fn try_enqueue_write(
        &self,
        target: PathBuf,
        bytes: Vec<u8>,
        keep_backup: bool,
    ) -> Result<(), String> {
        let footprint = bytes.len().max(1);
        let (lock, cvar) = &*self.shared;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if guard.closed {
            return Err("PERSISTENCE_QUEUE_CLOSED".to_string());
        }
        guard.queue.try_enqueue(
            PersistCmd::WriteAtomic {
                target,
                bytes,
                keep_backup,
            },
            footprint,
        )?;
        cvar.notify_one();
        Ok(())
    }

    /// Causal barrier via reserved control lane (never rejected under saturation) with bounded wait timeout.
    pub fn barrier(&self) -> bool {
        let (tx, rx) = mpsc::sync_channel(1);
        {
            let (lock, cvar) = &*self.shared;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            if guard.closed {
                return true;
            }
            guard.queue.enqueue_control(PersistCmd::Barrier { reply: tx });
            cvar.notify_one();
        }
        rx.recv_timeout(Duration::from_secs(BARRIER_TIMEOUT_SECS)).is_ok()
    }

    pub fn stats(&self) -> PersistenceQueueStats {
        let (lock, _) = &*self.shared;
        let st = lock.lock().unwrap_or_else(|e| e.into_inner()).queue.stats();
        PersistenceQueueStats {
            depth: st.depth,
            max_items: st.max_items,
            peak_depth: st.peak_depth,
            enqueued_total: st.enqueued_total,
            coalesced_total: self.coalesced_total.load(Ordering::Relaxed),
            group_commits: self.group_commits.load(Ordering::Relaxed),
            rejected_total: st.rejected_total,
            failed_writes: self.failed_writes.load(Ordering::Relaxed),
            ewma_commit_us: self.ewma_commit_us.load(Ordering::Relaxed),
        }
    }
}

impl Drop for AsyncPersistenceQueue {
    fn drop(&mut self) {
        {
            let (lock, cvar) = &*self.shared;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.closed = true;
            guard.queue.enqueue_control(PersistCmd::Shutdown);
            cvar.notify_all();
        }
        if let Some(handle) = self.join.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
    }
}

/// Process-wide singleton background persistence queue for non-blocking `GLXB` cache flushes.
pub fn global_persistence_queue() -> Option<&'static AsyncPersistenceQueue> {
    static QUEUE: OnceLock<Option<AsyncPersistenceQueue>> = OnceLock::new();
    QUEUE
        .get_or_init(|| AsyncPersistenceQueue::spawn(DEFAULT_QUEUE_MAX_ITEMS, DEFAULT_QUEUE_MAX_BYTES).ok())
        .as_ref()
}

/// Flushes all queued off-lock persistence writes deterministically (call before daemon shutdown or tests).
pub fn flush_global_persistence_queue() -> bool {
    global_persistence_queue().is_none_or(AsyncPersistenceQueue::barrier)
}

pub fn global_persistence_queue_stats() -> PersistenceQueueStats {
    global_persistence_queue()
        .map(AsyncPersistenceQueue::stats)
        .unwrap_or_default()
}
