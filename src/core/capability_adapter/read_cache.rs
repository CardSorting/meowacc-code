// [LAYER: CORE]
//! 16-Shard FNV-1a Lock-Striped O(1) `IntrusiveLru` RPC caches and 16-shard bounded
//! `AsyncRpcSingleFlight` coalescer for `HEAV3NS-MICRO`'s multiplexed JSON-RPC runtime.
//!
//! Pass 2 Ceilings Eliminated:
//! - Replaced single-`Mutex` + `VecDeque` lazy compaction in `EpochBoundedLru` (which cloned a
//!   `String` on every `.get()` and stalled on O(N) sweeps) with 16-shard `IntrusiveLru`.
//! - Replaced single-`Mutex` `HashMap` in `AsyncRpcSingleFlight` with 16 FNV-1a shards +
//!   cross-shard atomic `active_inflight` cap (`MAX_SINGLE_FLIGHT_KEYS`) and panic-safe cleanup.

use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::striped_sync::CachePadded;
use meow_joy::plumbing::intrusive_lru::IntrusiveLru;
use meow_joy::plumbing::jsonb::shard_index_for_id;
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

const RPC_CACHE_SHARDS: usize = 16;

#[derive(Clone)]
struct LruEntry<V: Clone> {
    value: V,
    epoch: u64,
}

type LruShard<V> = CachePadded<Mutex<IntrusiveLru<LruEntry<V>>>>;
type SingleFlightShard<V> = CachePadded<Mutex<HashMap<String, broadcast::Sender<V>>>>;

/// 16-shard cache-line-padded FNV-1a lock-striped, zero-allocation-on-read O(1) epoch-coherent bounded LRU cache.
pub struct EpochBoundedLru<V: Clone> {
    shards: Box<[LruShard<V>]>,
    max_entry_bytes: usize,
    hits: AtomicU64,
    misses: AtomicU64,
}

impl<V: Clone> EpochBoundedLru<V> {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        let total_entries = max_entries.max(1);
        let total_bytes = max_bytes.max(1024);
        // Adaptive shard count prevents small-entry caches (e.g. 8-entry workspace index) from
        // over-fragmenting their per-shard byte budget while giving hot caches full 16-way striping.
        let shard_count = if total_entries < 16 {
            1
        } else if total_entries < 128 {
            8
        } else {
            RPC_CACHE_SHARDS
        };
        let per_shard_entries = total_entries.div_ceil(shard_count).max(1);
        let per_shard_bytes = total_bytes.div_ceil(shard_count).max(1024);
        let shards: Vec<_> = (0..shard_count)
            .map(|_| CachePadded(Mutex::new(IntrusiveLru::new(per_shard_entries, per_shard_bytes))))
            .collect();
        Self {
            shards: shards.into_boxed_slice(),
            max_entry_bytes: per_shard_bytes,
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
        }
    }

    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }

    fn shard_for(&self, key: &str) -> &Mutex<IntrusiveLru<LruEntry<V>>> {
        &self.shards[shard_index_for_id(key, self.shards.len())].0
    }

    pub fn get(&self, key: &str, expected_epoch: u64) -> Option<V> {
        let mut lru = lock_unpoison(self.shard_for(key));
        let hit_or_stale = match lru.get(key) {
            Some(entry) if entry.epoch == expected_epoch => Some(entry.value.clone()),
            Some(_) => {
                lru.remove(key);
                None
            }
            None => None,
        };
        if let Some(val) = hit_or_stale {
            self.hits.fetch_add(1, Ordering::Relaxed);
            Some(val)
        } else {
            self.misses.fetch_add(1, Ordering::Relaxed);
            None
        }
    }

    pub fn insert(&self, key: String, value: V, bytes: usize, epoch: u64) {
        if bytes > self.max_entry_bytes {
            return;
        }
        let mut lru = lock_unpoison(self.shard_for(&key));
        lru.insert(key, LruEntry { value, epoch }, bytes);
    }

    pub fn stats(&self) -> (usize, usize, u64, u64) {
        let mut entries = 0usize;
        let mut total_bytes = 0usize;
        for shard in self.shards.iter() {
            let lru = lock_unpoison(&shard.0);
            entries = entries.saturating_add(lru.len());
            total_bytes = total_bytes.saturating_add(lru.total_bytes());
        }
        (
            entries,
            total_bytes,
            self.hits.load(Ordering::Relaxed),
            self.misses.load(Ordering::Relaxed),
        )
    }

    pub fn evictions(&self) -> u64 {
        self.shards
            .iter()
            .map(|s| lock_unpoison(&s.0).evictions())
            .sum()
    }
}

/// Cached raw file bytes + pre-validated UTF-8 text + precomputed SHA-256 hex revision
/// for zero-rehash, zero-revalidation paginated `files.read` / `files.readBinary`.
#[derive(Clone)]
pub struct CachedFilePayload {
    pub bytes: Arc<Vec<u8>>,
    pub text_utf8: Arc<str>,
    pub revision_hex: Arc<String>,
    pub mtime_ns: u128,
    pub len: u64,
}

impl CachedFilePayload {
    pub fn from_bytes(bytes: Vec<u8>, revision_hex: String, mtime_ns: u128, len: u64) -> Self {
        let text_utf8: Arc<str> = match std::str::from_utf8(&bytes) {
            Ok(s) => Arc::from(s),
            Err(_) => Arc::from(String::from_utf8_lossy(&bytes).into_owned()),
        };
        Self {
            bytes: Arc::new(bytes),
            text_utf8,
            revision_hex: Arc::new(revision_hex),
            mtime_ns,
            len,
        }
    }
}

/// Compact pre-lowercased entry in the epoch-coherent workspace file index so omnibar keystroke
/// bursts (`"s"`, `"se"`, `"ser"`, ...) filter in memory with zero redundant `fs::read_dir` walks.
#[derive(Clone)]
pub struct IndexedWorkspaceFile {
    pub rel_path: String,
    pub rel_lower: String,
    pub name: String,
    pub name_lower: String,
}

/// Explicit saturation bound for concurrent distinct single-flight keys (`zenith-long-horizon` §2.4).
const MAX_SINGLE_FLIGHT_KEYS: usize = 1024;
/// Bounded waiter deadline so a hung leader never stalls coalesced RPC callers indefinitely.
const SINGLE_FLIGHT_WAIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// 16-shard cache-line-padded FNV-1a lock-striped, panic-safe, saturation-bounded async
/// single-flight coalescer deduplicating concurrent identical workspace RPCs with zero
/// follower-less result clones (`MEOW-JOY Pass 5` + `MEOW96 ADR-0008`).
pub struct AsyncRpcSingleFlight<V: Clone + Send + 'static> {
    shards: Box<[SingleFlightShard<V>]>,
    active_inflight: AtomicUsize,
    coalesced: AtomicU64,
    saturated_bypasses: AtomicU64,
}

impl<V: Clone + Send + 'static> Default for AsyncRpcSingleFlight<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: Clone + Send + 'static> AsyncRpcSingleFlight<V> {
    pub fn new() -> Self {
        let shards: Vec<_> = (0..RPC_CACHE_SHARDS)
            .map(|_| CachePadded(Mutex::new(HashMap::new())))
            .collect();
        Self {
            shards: shards.into_boxed_slice(),
            active_inflight: AtomicUsize::new(0),
            coalesced: AtomicU64::new(0),
            saturated_bypasses: AtomicU64::new(0),
        }
    }

    fn shard_for(&self, key: &str) -> &Mutex<HashMap<String, broadcast::Sender<V>>> {
        &self.shards[shard_index_for_id(key, self.shards.len())].0
    }

    pub fn coalesced_total(&self) -> u64 {
        self.coalesced.load(Ordering::Relaxed)
    }

    pub fn saturated_bypass_total(&self) -> u64 {
        self.saturated_bypasses.load(Ordering::Relaxed)
    }

    pub fn active_inflight(&self) -> usize {
        self.active_inflight.load(Ordering::Acquire)
    }

    pub async fn execute<F, Fut>(&self, key: String, work: F) -> (V, bool)
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = V>,
    {
        self.execute_bounded(key, SINGLE_FLIGHT_WAIT_TIMEOUT, MAX_SINGLE_FLIGHT_KEYS, work)
            .await
    }

    pub async fn execute_bounded<F, Fut>(
        &self,
        key: String,
        wait_timeout: std::time::Duration,
        max_inflight: usize,
        work: F,
    ) -> (V, bool)
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = V>,
    {
        enum Role<T> {
            Waiter(broadcast::Receiver<T>),
            Leader,
            SaturatedBypass,
        }

        let shard = self.shard_for(&key);
        let cap = max_inflight.max(1);
        let role = {
            let mut map = lock_unpoison(shard);
            if let Some(tx) = map.get(&key) {
                self.coalesced.fetch_add(1, Ordering::Relaxed);
                Role::Waiter(tx.subscribe())
            } else {
                let reserved = self
                    .active_inflight
                    .fetch_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
                        if cur < cap { Some(cur + 1) } else { None }
                    })
                    .is_ok();
                if !reserved {
                    self.saturated_bypasses.fetch_add(1, Ordering::Relaxed);
                    Role::SaturatedBypass
                } else {
                    let (tx, _rx) = broadcast::channel(1);
                    map.insert(key.clone(), tx);
                    Role::Leader
                }
            }
        };

        match role {
            Role::SaturatedBypass => return (work().await, false),
            Role::Waiter(mut rx) => {
                if let Ok(Ok(val)) = tokio::time::timeout(wait_timeout, rx.recv()).await {
                    return (val, true);
                }
                return (work().await, false);
            }
            Role::Leader => {}
        }

        struct Cleanup<'a, T: Clone + Send + 'static> {
            shard: &'a Mutex<HashMap<String, broadcast::Sender<T>>>,
            active: &'a AtomicUsize,
            key: String,
            armed: bool,
        }
        impl<T: Clone + Send + 'static> Drop for Cleanup<'_, T> {
            fn drop(&mut self) {
                if self.armed {
                    let removed = lock_unpoison(self.shard).remove(&self.key).is_some();
                    if removed {
                        self.active.fetch_sub(1, Ordering::AcqRel);
                    }
                }
            }
        }

        let mut guard = Cleanup {
            shard,
            active: &self.active_inflight,
            key: key.clone(),
            armed: true,
        };
        let value = work().await;
        let tx = {
            let mut map = lock_unpoison(shard);
            guard.armed = false;
            let removed = map.remove(&key);
            if removed.is_some() {
                self.active_inflight.fetch_sub(1, Ordering::AcqRel);
            }
            removed
        };
        if let Some(tx) = tx {
            // Skip cloning `value` when zero coalesced followers are listening (MEOW-JOY Pass 5).
            if tx.receiver_count() > 0 {
                let _ = tx.send(value.clone());
            }
        }
        (value, false)
    }
}
