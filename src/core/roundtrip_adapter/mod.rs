// [LAYER: CORE]
pub mod freshness_cache;

use crate::core::capability_adapter::read_cache::AsyncRpcSingleFlight;
use crate::core::roundtrip_adapter::freshness_cache::{NegativeMissingCache, TimedEpochCache};
use crate::domain::interfaces::IRoundtripReductionAdapter;
use crate::domain::types::roundtrip_policy::{
    RoundtripAdapterStats, RoundtripCacheDisposition, RoundtripFreshnessPolicy,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::roundtrip_etag::{compute_weak_etag, etag_matches};
use serde_json::Value;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const READ_CACHE_MAX_ENTRIES: usize = 256;
const READ_CACHE_MAX_BYTES: usize = 8 * 1024 * 1024;
const NEGATIVE_CACHE_MAX_ENTRIES: usize = 512;

/// Zero-warm roundtrip reduction adapter tailored to `HEAV3NS-MICRO`.
///
/// Adapts GALXAI's Zero-Warm Edge Roundtrip Reduction architecture into `HEAV3NS-MICRO`'s
/// 5-zone local runtime:
/// - Subscriber-aware short freshness TTLs (`2 s`–`15 s`) coherent with `workspace_epoch`
/// - `10 s` negative missing-entry caching (cleared immediately on writes or epoch bumps)
/// - Single-flight coalescing with mandatory L1 re-check inside the leader
/// - Conditional `ETag` / `If-None-Match` (`304`-equivalent `notModified: true`) evaluation
/// - Strict zero always-warm invariant (0 background pollers, 0 keep-alive timers)
pub struct RoundtripReductionAdapter {
    policy: RoundtripFreshnessPolicy,
    workspace_epoch: Arc<AtomicU64>,
    read_cache: TimedEpochCache<Arc<Value>>,
    read_flight: AsyncRpcSingleFlight<(Arc<Value>, String)>,
    negative_cache: NegativeMissingCache,
    direct_fast_path_hits: AtomicU64,
    fresh_cache_hits: AtomicU64,
    not_modified_304_hits: AtomicU64,
    negative_cache_hits: AtomicU64,
    fail_open_fallbacks: AtomicU64,
    origin_loads: AtomicU64,
    subprocesses_avoided: AtomicU64,
}

impl Default for RoundtripReductionAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl RoundtripReductionAdapter {
    pub fn new() -> Self {
        Self::with_policy(RoundtripFreshnessPolicy::default())
    }

    pub fn with_policy(policy: RoundtripFreshnessPolicy) -> Self {
        Self::with_shared_epoch(policy, Arc::new(AtomicU64::new(1)))
    }

    pub fn with_shared_epoch(
        policy: RoundtripFreshnessPolicy,
        workspace_epoch: Arc<AtomicU64>,
    ) -> Self {
        Self {
            policy,
            workspace_epoch,
            read_cache: TimedEpochCache::new(READ_CACHE_MAX_ENTRIES, READ_CACHE_MAX_BYTES),
            read_flight: AsyncRpcSingleFlight::new(),
            negative_cache: NegativeMissingCache::new(NEGATIVE_CACHE_MAX_ENTRIES),
            direct_fast_path_hits: AtomicU64::new(0),
            fresh_cache_hits: AtomicU64::new(0),
            not_modified_304_hits: AtomicU64::new(0),
            negative_cache_hits: AtomicU64::new(0),
            fail_open_fallbacks: AtomicU64::new(0),
            origin_loads: AtomicU64::new(0),
            subprocesses_avoided: AtomicU64::new(0),
        }
    }

    pub fn into_shared(self) -> Arc<Self> {
        Arc::new(self)
    }

    /// Executes a read-only workspace/git/discovery operation through the timed epoch-coherent
    /// L1 cache + single-flight coalescer (with leader-side L1 re-check).
    ///
    /// Passing `force_refresh = true` bypasses L1 reads (fail-open fresh origin fetch) while
    /// refreshing the cache on completion.
    pub async fn execute_fresh_or_coalesce<F, Fut>(
        &self,
        key: &str,
        ttl_ms: u64,
        force_refresh: bool,
        est_bytes: usize,
        loader: F,
    ) -> (Arc<Value>, String, RoundtripCacheDisposition)
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Value>,
    {
        let epoch = self.workspace_epoch();
        let now = now_ms();
        if !force_refresh {
            if let Some((val, etag)) = self.read_cache.get(key, epoch, now) {
                self.fresh_cache_hits.fetch_add(1, Ordering::Relaxed);
                return (val, etag, RoundtripCacheDisposition::FreshHit);
            }
        }

        let flight_key = if force_refresh {
            format!("refresh:{key}@{epoch}:{now}")
        } else {
            format!("{key}@{epoch}")
        };
        let mut leader_hit_l1 = false;
        let ((val, etag), coalesced) = self
            .read_flight
            .execute(flight_key, || async {
                // Re-check L1 inside single-flight leader so staggered microtasks never bypass
                // a freshly populated cache entry.
                if !force_refresh {
                    let leader_now = now_ms();
                    if let Some(hit) = self.read_cache.get(key, epoch, leader_now) {
                        leader_hit_l1 = true;
                        return hit;
                    }
                }
                self.origin_loads.fetch_add(1, Ordering::Relaxed);
                let payload = loader().await;
                let etag = compute_value_etag(&payload);
                let shared = Arc::new(payload);
                if self.workspace_epoch() == epoch && ttl_ms > 0 {
                    let bytes = est_bytes.max(128);
                    self.read_cache.insert(
                        key.to_string(),
                        Arc::clone(&shared),
                        etag.clone(),
                        bytes,
                        epoch,
                        ttl_ms,
                        now_ms(),
                    );
                }
                (shared, etag)
            })
            .await;

        let disposition = if coalesced {
            RoundtripCacheDisposition::CoalescedSingleFlight
        } else if leader_hit_l1 {
            self.fresh_cache_hits.fetch_add(1, Ordering::Relaxed);
            RoundtripCacheDisposition::FreshHit
        } else {
            RoundtripCacheDisposition::OriginMiss
        };
        (val, etag, disposition)
    }

    /// Evaluates conditional `If-None-Match` against a current ETag/revision token.
    /// Increments `not_modified_304_hits` when matched.
    pub fn evaluate_conditional_not_modified(
        &self,
        if_none_match: Option<&str>,
        current_etag: &str,
    ) -> bool {
        if etag_matches(if_none_match, current_etag) {
            self.not_modified_304_hits.fetch_add(1, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    /// Returns `true` if `key` is known missing within the current `workspace_epoch` and negative TTL.
    pub fn is_path_known_missing(&self, key: &str) -> bool {
        let epoch = self.workspace_epoch();
        if self.negative_cache.is_known_missing(key, epoch, now_ms()) {
            self.negative_cache_hits.fetch_add(1, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    /// Records a missing path/key in the bounded 10s negative cache scoped to the current epoch.
    pub fn mark_path_missing(&self, key: impl Into<String>) {
        let epoch = self.workspace_epoch();
        self.negative_cache.mark_missing(
            key.into(),
            epoch,
            self.policy.negative_missing_ttl_ms,
            now_ms(),
        );
    }

    /// Clears a key from the negative cache immediately on write/creation.
    pub fn clear_path_missing(&self, key: &str) {
        self.negative_cache.clear_key(key);
    }

    /// Evicts all timed cache entries matching `prefix` (e.g., `git.githubStatus:` after remote changes).
    pub fn invalidate_prefix(&self, prefix: &str) {
        self.read_cache.remove_prefix(prefix);
    }

    pub fn record_direct_fast_path(&self, subprocesses_saved: u64) {
        self.direct_fast_path_hits.fetch_add(1, Ordering::Relaxed);
        if subprocesses_saved > 0 {
            self.subprocesses_avoided
                .fetch_add(subprocesses_saved, Ordering::Relaxed);
        }
    }

    pub fn record_fail_open_fallback(&self) {
        self.fail_open_fallbacks.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_subprocesses_avoided(&self, count: u64) {
        if count > 0 {
            self.subprocesses_avoided
                .fetch_add(count, Ordering::Relaxed);
        }
    }
}

fn compute_value_etag(val: &Value) -> String {
    if let Some(rev) = val.get("revision").and_then(Value::as_str) {
        if !rev.is_empty() {
            return format!("W/\"{rev}\"");
        }
    }
    let bytes = serde_json::to_vec(val).unwrap_or_default();
    compute_weak_etag(&bytes)
}

impl IRoundtripReductionAdapter for RoundtripReductionAdapter {
    fn policy(&self) -> RoundtripFreshnessPolicy {
        self.policy
    }

    fn workspace_epoch(&self) -> u64 {
        self.workspace_epoch.load(Ordering::Acquire)
    }

    fn bump_workspace_epoch(&self) -> u64 {
        self.workspace_epoch.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn invalidate_key(&self, key: &str) {
        self.read_cache.remove(key);
        self.negative_cache.clear_key(key);
    }

    fn stats(&self) -> RoundtripAdapterStats {
        let (cached_entries, cached_bytes) = self.read_cache.stats();
        RoundtripAdapterStats {
            direct_fast_path_hits: self.direct_fast_path_hits.load(Ordering::Relaxed),
            fresh_cache_hits: self.fresh_cache_hits.load(Ordering::Relaxed),
            not_modified_304_hits: self.not_modified_304_hits.load(Ordering::Relaxed),
            negative_cache_hits: self.negative_cache_hits.load(Ordering::Relaxed),
            single_flight_coalesced: self.read_flight.coalesced_total(),
            fail_open_fallbacks: self.fail_open_fallbacks.load(Ordering::Relaxed),
            origin_loads: self.origin_loads.load(Ordering::Relaxed),
            subprocesses_avoided: self.subprocesses_avoided.load(Ordering::Relaxed),
            cached_entries,
            cached_bytes,
            negative_entries: self.negative_cache.len(),
            workspace_epoch: self.workspace_epoch(),
        }
    }
}
