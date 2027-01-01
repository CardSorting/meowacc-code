// [LAYER: CORE]
//! 16-Shard FNV-1a Lock-Striped O(1) `IntrusiveLru` freshness and negative caches for
//! `RoundtripReductionAdapter`.
//!
//! Pass 2 Ceilings Eliminated:
//! - Replaced single-`Mutex` + `VecDeque` lazy compaction in `TimedEpochCache` with 16-shard
//!   `IntrusiveLru` (zero heap allocations on `.get()`, O(1) eviction, 16× parallel throughput).
//! - Replaced single-`Mutex` `HashMap` + O(N) `retain` + random-key eviction in
//!   `NegativeMissingCache` with 16-shard `IntrusiveLru` (deterministic O(1) LRU eviction).

use crate::plumbing::hash_and_math::lock_unpoison;
use meow_joy::plumbing::intrusive_lru::IntrusiveLru;
use meow_joy::plumbing::jsonb::shard_index_for_id;
use std::sync::Mutex;

const FRESHNESS_CACHE_SHARDS: usize = 16;

#[derive(Clone)]
struct TimedEntry<V: Clone> {
    value: V,
    etag: String,
    epoch: u64,
    expires_at_ms: u64,
}

/// 16-shard FNV-1a lock-striped O(1) LRU cache combining TTL freshness with `workspace_epoch`
/// coherence and conditional `ETag` tags.
pub struct TimedEpochCache<V: Clone> {
    shards: Vec<Mutex<IntrusiveLru<TimedEntry<V>>>>,
    max_entry_bytes: usize,
}

impl<V: Clone> TimedEpochCache<V> {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        let total_entries = max_entries.max(1);
        let total_bytes = max_bytes.max(1024);
        let shard_count = if total_entries < 16 {
            1
        } else if total_entries < 128 {
            8
        } else {
            FRESHNESS_CACHE_SHARDS
        };
        let per_shard_entries = total_entries.div_ceil(shard_count).max(1);
        let per_shard_bytes = total_bytes.div_ceil(shard_count).max(1024);
        let shards = (0..shard_count)
            .map(|_| Mutex::new(IntrusiveLru::new(per_shard_entries, per_shard_bytes)))
            .collect();
        Self {
            shards,
            max_entry_bytes: per_shard_bytes,
        }
    }

    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }

    fn shard_for(&self, key: &str) -> &Mutex<IntrusiveLru<TimedEntry<V>>> {
        &self.shards[shard_index_for_id(key, self.shards.len())]
    }

    pub fn get(&self, key: &str, expected_epoch: u64, now_ms: u64) -> Option<(V, String)> {
        let mut lru = lock_unpoison(self.shard_for(key));
        match lru.get(key) {
            Some(entry) if entry.epoch == expected_epoch && now_ms < entry.expires_at_ms => {
                Some((entry.value.clone(), entry.etag.clone()))
            }
            Some(_) => {
                lru.remove(key);
                None
            }
            None => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert(
        &self,
        key: String,
        value: V,
        etag: String,
        bytes: usize,
        epoch: u64,
        ttl_ms: u64,
        now_ms: u64,
    ) {
        if ttl_ms == 0 || bytes > self.max_entry_bytes {
            return;
        }
        let mut lru = lock_unpoison(self.shard_for(&key));
        lru.insert(
            key,
            TimedEntry {
                value,
                etag,
                epoch,
                expires_at_ms: now_ms.saturating_add(ttl_ms),
            },
            bytes,
        );
    }

    pub fn remove(&self, key: &str) {
        lock_unpoison(self.shard_for(key)).remove(key);
    }

    pub fn remove_prefix(&self, prefix: &str) {
        for shard in &self.shards {
            let mut lru = lock_unpoison(shard);
            if !lru.is_empty() {
                lru.retain(|k, _| !k.starts_with(prefix));
            }
        }
    }

    pub fn stats(&self) -> (usize, usize) {
        let mut entries = 0usize;
        let mut total_bytes = 0usize;
        for shard in &self.shards {
            let lru = lock_unpoison(shard);
            entries = entries.saturating_add(lru.len());
            total_bytes = total_bytes.saturating_add(lru.total_bytes());
        }
        (entries, total_bytes)
    }
}

struct NegativeEntry {
    epoch: u64,
    expires_at_ms: u64,
}

/// 16-shard FNV-1a lock-striped O(1) LRU epoch-coherent negative cache (`404` / missing path /
/// unreachable local probe). Automatically invalidated on `workspace_epoch` change or `clear_key`.
pub struct NegativeMissingCache {
    shards: Vec<Mutex<IntrusiveLru<NegativeEntry>>>,
}

impl NegativeMissingCache {
    pub fn new(max_entries: usize) -> Self {
        let total_entries = max_entries.max(16);
        let per_shard_entries = total_entries.div_ceil(FRESHNESS_CACHE_SHARDS).max(1);
        let per_shard_bytes = per_shard_entries.saturating_mul(256).max(4096);
        let shards = (0..FRESHNESS_CACHE_SHARDS)
            .map(|_| Mutex::new(IntrusiveLru::new(per_shard_entries, per_shard_bytes)))
            .collect();
        Self { shards }
    }

    fn shard_for(&self, key: &str) -> &Mutex<IntrusiveLru<NegativeEntry>> {
        &self.shards[shard_index_for_id(key, self.shards.len())]
    }

    pub fn is_known_missing(&self, key: &str, expected_epoch: u64, now_ms: u64) -> bool {
        let mut lru = lock_unpoison(self.shard_for(key));
        match lru.get(key) {
            Some(entry) if entry.epoch == expected_epoch && now_ms < entry.expires_at_ms => true,
            Some(_) => {
                lru.remove(key);
                false
            }
            None => false,
        }
    }

    pub fn mark_missing(&self, key: String, epoch: u64, ttl_ms: u64, now_ms: u64) {
        if ttl_ms == 0 {
            return;
        }
        let approx_bytes = key.len().saturating_add(32).min(256);
        let mut lru = lock_unpoison(self.shard_for(&key));
        lru.insert(
            key,
            NegativeEntry {
                epoch,
                expires_at_ms: now_ms.saturating_add(ttl_ms),
            },
            approx_bytes,
        );
    }

    pub fn clear_key(&self, key: &str) {
        lock_unpoison(self.shard_for(key)).remove(key);
    }

    pub fn len(&self) -> usize {
        self.shards.iter().map(|s| lock_unpoison(s).len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
