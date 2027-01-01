// [LAYER: INFRASTRUCTURE]
//! 16-Shard Lock-Striped O(1) LRU Cache (`ShardedLruCache<V>`) and Bounded Deadlock-Free
//! N->1 Single-Flight Coalescer (`SingleFlightGroup<V>`).
//!
//! Eliminates single-lock contention across `rayon` parallel workers and concurrent daemon
//! callers while enforcing strict memory bounds, caller-side wait deadlines (`Condvar::wait_timeout`),
//! panic-safe RAII leader release, and `MAX_INFLIGHT` saturation backpressure.

use crate::plumbing::intrusive_lru::IntrusiveLru;
use crate::plumbing::jsonb::shard_index_for_id;
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_SHARD_COUNT: usize = 16;

#[derive(Debug, Clone, Copy, Default)]
pub struct ShardedCacheStats {
    pub shards: usize,
    pub entries: usize,
    pub total_bytes: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
}

/// 16-way FNV-1a lock-striped O(1) intrusive LRU cache with per-shard entry & byte caps.
pub struct ShardedLruCache<V> {
    shards: Vec<Mutex<IntrusiveLru<V>>>,
}

impl<V: Clone> ShardedLruCache<V> {
    pub fn new(shard_count: usize, total_max_entries: usize, total_max_bytes: usize) -> Self {
        let count = shard_count.clamp(1, 64);
        let per_entries = (total_max_entries / count).max(1);
        let per_bytes = if total_max_bytes == 0 {
            0
        } else {
            (total_max_bytes / count).max(4096)
        };
        let shards = (0..count)
            .map(|_| Mutex::new(IntrusiveLru::new(per_entries, per_bytes)))
            .collect();
        Self { shards }
    }

    fn shard_for(&self, key: &str) -> &Mutex<IntrusiveLru<V>> {
        let idx = shard_index_for_id(key, self.shards.len());
        &self.shards[idx]
    }

    pub fn get(&self, key: &str) -> Option<V> {
        let mut guard = self.shard_for(key).lock().unwrap_or_else(|e| e.into_inner());
        guard.get(key).cloned()
    }

    pub fn insert(&self, key: String, value: V, bytes: usize) {
        let idx = shard_index_for_id(&key, self.shards.len());
        let mut guard = self.shards[idx].lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(key, value, bytes);
    }

    pub fn insert_batch(&self, items: Vec<(String, V, usize)>) {
        if items.is_empty() {
            return;
        }
        // Group by shard index so each shard lock is acquired at most once per batch!
        let mut buckets: Vec<Vec<(String, V, usize)>> = (0..self.shards.len()).map(|_| Vec::new()).collect();
        for (k, v, b) in items {
            let idx = shard_index_for_id(&k, self.shards.len());
            buckets[idx].push((k, v, b));
        }
        for (idx, bucket) in buckets.into_iter().enumerate() {
            if bucket.is_empty() {
                continue;
            }
            let mut guard = self.shards[idx].lock().unwrap_or_else(|e| e.into_inner());
            for (k, v, b) in bucket {
                guard.insert(k, v, b);
            }
        }
    }

    pub fn remove(&self, key: &str) -> Option<V> {
        let mut guard = self.shard_for(key).lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(key)
    }

    pub fn retain<F>(&self, mut pred: F)
    where
        F: FnMut(&str, &V) -> bool,
    {
        for shard in &self.shards {
            let mut guard = shard.lock().unwrap_or_else(|e| e.into_inner());
            guard.retain(&mut pred);
        }
    }

    pub fn clear(&self) {
        for shard in &self.shards {
            let mut guard = shard.lock().unwrap_or_else(|e| e.into_inner());
            guard.clear();
        }
    }

    pub fn stats(&self) -> ShardedCacheStats {
        let mut s = ShardedCacheStats {
            shards: self.shards.len(),
            ..ShardedCacheStats::default()
        };
        for shard in &self.shards {
            let guard = shard.lock().unwrap_or_else(|e| e.into_inner());
            s.entries += guard.len();
            s.total_bytes += guard.total_bytes();
            s.hits = s.hits.saturating_add(guard.hits());
            s.misses = s.misses.saturating_add(guard.misses());
            s.evictions = s.evictions.saturating_add(guard.evictions());
        }
        s
    }
}

struct FlightSlot<V> {
    done: Mutex<Option<Result<V, String>>>,
    cvar: Condvar,
    followers: AtomicUsize,
}

impl<V> FlightSlot<V> {
    fn new() -> Self {
        Self {
            done: Mutex::new(None),
            cvar: Condvar::new(),
            followers: AtomicUsize::new(0),
        }
    }

    fn finish(&self, result: Result<V, String>) {
        let mut g = self.done.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none() {
            *g = Some(result);
            self.cvar.notify_all();
        }
    }
}

/// Panic-safe RAII guard ensuring followers are ALWAYS woken and inflight counters released
/// even if the leader closure panics or exits early (zero orphaned deadlocks).
struct LeaderGuard<'a, V: Clone> {
    group: &'a SingleFlightGroup<V>,
    shard_idx: usize,
    key: Arc<str>,
    slot: Arc<FlightSlot<V>>,
    unregistered: bool,
    completed: bool,
}

impl<V: Clone> LeaderGuard<'_, V> {
    fn unregister(&mut self) {
        if self.unregistered {
            return;
        }
        self.unregistered = true;
        {
            let mut map = self.group.shards[self.shard_idx]
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(current) = map.get(&self.key) {
                if Arc::ptr_eq(current, &self.slot) {
                    map.remove(&self.key);
                }
            }
        }
        self.group.inflight.fetch_sub(1, Ordering::AcqRel);
    }
}

impl<V: Clone> Drop for LeaderGuard<'_, V> {
    fn drop(&mut self) {
        self.unregister();
        if !self.completed {
            self.slot.finish(Err(
                "SINGLE_FLIGHT_LEADER_ABORTED: leader exited unexpectedly".to_string(),
            ));
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SingleFlightStats {
    pub active_inflight: usize,
    pub max_inflight: usize,
    pub leaders_executed: u64,
    pub followers_coalesced: u64,
    pub saturation_rejections: u64,
    pub deadline_timeouts: u64,
}

type FlightShardMap<V> = FxHashMap<Arc<str>, Arc<FlightSlot<V>>>;

/// Sharded N->1 Single-Flight Coalescer with `FxHashMap` + `Arc<str>` single-alloc keys,
/// zero-clone uncontended fast path (skips `result.clone()` when 0 followers attached),
/// bounded `Condvar::wait_timeout` deadlines, and fail-closed `max_inflight` saturation cap.
pub struct SingleFlightGroup<V: Clone> {
    shards: Vec<Mutex<FlightShardMap<V>>>,
    max_inflight: usize,
    wait_timeout: Duration,
    inflight: AtomicUsize,
    leaders_executed: AtomicU64,
    followers_coalesced: AtomicU64,
    saturation_rejections: AtomicU64,
    deadline_timeouts: AtomicU64,
}

impl<V: Clone> SingleFlightGroup<V> {
    pub fn new(shard_count: usize, max_inflight: usize, wait_timeout: Duration) -> Self {
        let count = shard_count.clamp(1, 64);
        let shards = (0..count)
            .map(|_| Mutex::new(FxHashMap::default()))
            .collect();
        Self {
            shards,
            max_inflight: max_inflight.max(1),
            wait_timeout,
            inflight: AtomicUsize::new(0),
            leaders_executed: AtomicU64::new(0),
            followers_coalesced: AtomicU64::new(0),
            saturation_rejections: AtomicU64::new(0),
            deadline_timeouts: AtomicU64::new(0),
        }
    }

    pub fn execute<F>(&self, key: &str, work: F) -> Result<V, String>
    where
        F: FnOnce() -> Result<V, String>,
    {
        let shard_idx = shard_index_for_id(key, self.shards.len());
        let follower_slot: Option<Arc<FlightSlot<V>>>;
        let leader_entry: Option<(Arc<str>, Arc<FlightSlot<V>>)>;

        {
            let mut map = self.shards[shard_idx]
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = map.get(key) {
                existing.followers.fetch_add(1, Ordering::AcqRel);
                follower_slot = Some(Arc::clone(existing));
                leader_entry = None;
            } else {
                let prev = self.inflight.fetch_add(1, Ordering::AcqRel);
                if prev >= self.max_inflight {
                    self.inflight.fetch_sub(1, Ordering::AcqRel);
                    self.saturation_rejections.fetch_add(1, Ordering::Relaxed);
                    return Err(format!(
                        "SINGLE_FLIGHT_SATURATED: active={} reached max_inflight={}",
                        prev, self.max_inflight
                    ));
                }
                let shared_key: Arc<str> = Arc::from(key);
                let slot = Arc::new(FlightSlot::new());
                map.insert(Arc::clone(&shared_key), Arc::clone(&slot));
                follower_slot = None;
                leader_entry = Some((shared_key, slot));
            }
        }

        if let Some(slot) = follower_slot {
            self.followers_coalesced.fetch_add(1, Ordering::Relaxed);
            let deadline = Instant::now() + self.wait_timeout;
            let mut g = slot.done.lock().unwrap_or_else(|e| e.into_inner());
            while g.is_none() {
                let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                    self.deadline_timeouts.fetch_add(1, Ordering::Relaxed);
                    return Err(format!(
                        "SINGLE_FLIGHT_TIMEOUT: follower exceeded {}ms wait deadline for `{key}`",
                        self.wait_timeout.as_millis()
                    ));
                };
                let (next_g, wait_res) = slot
                    .cvar
                    .wait_timeout(g, rem)
                    .unwrap_or_else(|e| e.into_inner());
                g = next_g;
                if wait_res.timed_out() && g.is_none() {
                    self.deadline_timeouts.fetch_add(1, Ordering::Relaxed);
                    return Err(format!(
                        "SINGLE_FLIGHT_TIMEOUT: follower exceeded {}ms wait deadline for `{key}`",
                        self.wait_timeout.as_millis()
                    ));
                }
            }
            return g
                .clone()
                .unwrap_or_else(|| Err("SINGLE_FLIGHT_EMPTY_RESULT".to_string()));
        }

        let (shared_key, slot) = leader_entry.expect("leader slot present");
        let mut guard = LeaderGuard {
            group: self,
            shard_idx,
            key: shared_key,
            slot: Arc::clone(&slot),
            unregistered: false,
            completed: false,
        };
        self.leaders_executed.fetch_add(1, Ordering::Relaxed);
        let result = work();
        // Unregister BEFORE checking follower count so no new follower can attach afterward.
        // If zero followers attached (the uncontended fast path), skip cloning `result` entirely!
        guard.unregister();
        if slot.followers.load(Ordering::Acquire) > 0 {
            slot.finish(result.clone());
        }
        guard.completed = true;
        result
    }

    pub fn stats(&self) -> SingleFlightStats {
        SingleFlightStats {
            active_inflight: self.inflight.load(Ordering::Relaxed),
            max_inflight: self.max_inflight,
            leaders_executed: self.leaders_executed.load(Ordering::Relaxed),
            followers_coalesced: self.followers_coalesced.load(Ordering::Relaxed),
            saturation_rejections: self.saturation_rejections.load(Ordering::Relaxed),
            deadline_timeouts: self.deadline_timeouts.load(Ordering::Relaxed),
        }
    }
}

/// Bounded RAII `Vec<u8>` buffer pool eliminating repeated hot-path scratch heap allocations.
#[derive(Clone)]
pub struct BufferPool {
    max_pooled: usize,
    max_buf_cap: usize,
    free: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl BufferPool {
    pub fn new(max_pooled: usize, max_buf_cap: usize) -> Self {
        Self {
            max_pooled: max_pooled.max(1),
            max_buf_cap: max_buf_cap.max(4096),
            free: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn checkout(&self, min_cap: usize) -> PooledBuffer {
        let mut buf = {
            let mut g = self.free.lock().unwrap_or_else(|e| e.into_inner());
            g.pop().unwrap_or_default()
        };
        buf.clear();
        if buf.capacity() < min_cap {
            buf.reserve(min_cap - buf.capacity());
        }
        PooledBuffer {
            buf: Some(buf),
            pool: self.clone(),
        }
    }

    fn return_buf(&self, mut buf: Vec<u8>) {
        if buf.capacity() > self.max_buf_cap {
            return;
        }
        buf.clear();
        let mut g = self.free.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() < self.max_pooled {
            g.push(buf);
        }
    }
}

pub struct PooledBuffer {
    buf: Option<Vec<u8>>,
    pool: BufferPool,
}

impl PooledBuffer {
    pub fn as_mut_vec(&mut self) -> &mut Vec<u8> {
        self.buf.get_or_insert_with(Vec::new)
    }
}

impl Drop for PooledBuffer {
    fn drop(&mut self) {
        if let Some(b) = self.buf.take() {
            self.pool.return_buf(b);
        }
    }
}
