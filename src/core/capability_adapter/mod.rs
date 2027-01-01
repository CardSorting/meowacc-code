// [LAYER: CORE]
pub mod bulkhead;
pub mod read_cache;

use crate::core::capability_adapter::bulkhead::{CapabilityBulkhead, CapabilityPermit};
pub use crate::core::capability_adapter::read_cache::{
    AsyncRpcSingleFlight, CachedFilePayload, EpochBoundedLru, IndexedWorkspaceFile,
};

pub type WorkspaceFileIndexList = Arc<Vec<IndexedWorkspaceFile>>;
use crate::domain::interfaces::ICapabilityIsolationAdapter;
use crate::domain::types::capability_admission::{
    CapabilityAdmissionError, WorkspaceReadCacheStats,
};
use crate::domain::types::capability_lane::{
    CapabilityLane, CapabilityLanePolicy, CapabilityLaneSnapshot,
};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const QUERY_CACHE_MAX_ENTRIES: usize = 256;
const QUERY_CACHE_MAX_BYTES: usize = 8 * 1024 * 1024;
const FILE_CACHE_MAX_ENTRIES: usize = 64;
const FILE_CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;
const INDEX_CACHE_MAX_ENTRIES: usize = 8;
const INDEX_CACHE_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Sovereign capability-lane admission, single-flight coalescing, and epoch-coherent read cache
/// adapter tailored to HEAV3NS-MICRO's multiplexed JSON-RPC runtime.
pub struct CapabilityIsolationAdapter {
    lanes: HashMap<CapabilityLane, CapabilityBulkhead>,
    workspace_epoch: Arc<AtomicU64>,
    query_cache: EpochBoundedLru<Arc<Value>>,
    query_flight: AsyncRpcSingleFlight<Arc<Value>>,
    file_cache: EpochBoundedLru<CachedFilePayload>,
    file_flight: AsyncRpcSingleFlight<Option<CachedFilePayload>>,
    index_cache: EpochBoundedLru<WorkspaceFileIndexList>,
    index_flight: AsyncRpcSingleFlight<WorkspaceFileIndexList>,
}

impl Default for CapabilityIsolationAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl CapabilityIsolationAdapter {
    pub fn new() -> Self {
        Self::with_policies(HashMap::new())
    }

    /// Constructs a profile-scaled adapter whose cache capacities and lane limits honor
    /// `ResourceBudgetProfile` (`Desktop | Constrained | MicroEdge`, `MEOW96 ADR-0008`).
    pub fn for_profile(
        profile: crate::domain::types::resource_profile::ResourceBudgetProfile,
    ) -> Self {
        use crate::domain::types::resource_profile::ResourceBudgetProfile;
        let (q_ent, q_bytes, f_ent, f_bytes, i_ent, i_bytes, lane_div) = match profile {
            ResourceBudgetProfile::Desktop => (
                QUERY_CACHE_MAX_ENTRIES,
                QUERY_CACHE_MAX_BYTES,
                FILE_CACHE_MAX_ENTRIES,
                FILE_CACHE_MAX_BYTES,
                INDEX_CACHE_MAX_ENTRIES,
                INDEX_CACHE_MAX_BYTES,
                1usize,
            ),
            ResourceBudgetProfile::Constrained => (
                64,
                2 * 1024 * 1024,
                16,
                8 * 1024 * 1024,
                4,
                2 * 1024 * 1024,
                2usize,
            ),
            ResourceBudgetProfile::MicroEdge => (
                16,
                512 * 1024,
                4,
                2 * 1024 * 1024,
                2,
                512 * 1024,
                4usize,
            ),
        };
        let mut lanes = HashMap::with_capacity(CapabilityLane::ALL.len());
        for lane in CapabilityLane::ALL {
            let mut policy = CapabilityLanePolicy::default_for(lane);
            policy.max_in_flight = (policy.max_in_flight / lane_div).max(1);
            lanes.insert(lane, CapabilityBulkhead::new(lane, policy));
        }
        Self {
            lanes,
            workspace_epoch: Arc::new(AtomicU64::new(1)),
            query_cache: EpochBoundedLru::new(q_ent, q_bytes),
            query_flight: AsyncRpcSingleFlight::new(),
            file_cache: EpochBoundedLru::new(f_ent, f_bytes),
            file_flight: AsyncRpcSingleFlight::new(),
            index_cache: EpochBoundedLru::new(i_ent, i_bytes),
            index_flight: AsyncRpcSingleFlight::new(),
        }
    }

    pub fn with_policies(overrides: HashMap<CapabilityLane, CapabilityLanePolicy>) -> Self {
        let mut lanes = HashMap::with_capacity(CapabilityLane::ALL.len());
        for lane in CapabilityLane::ALL {
            let policy = overrides
                .get(&lane)
                .copied()
                .unwrap_or_else(|| CapabilityLanePolicy::default_for(lane));
            lanes.insert(lane, CapabilityBulkhead::new(lane, policy));
        }
        Self {
            lanes,
            workspace_epoch: Arc::new(AtomicU64::new(1)),
            query_cache: EpochBoundedLru::new(QUERY_CACHE_MAX_ENTRIES, QUERY_CACHE_MAX_BYTES),
            query_flight: AsyncRpcSingleFlight::new(),
            file_cache: EpochBoundedLru::new(FILE_CACHE_MAX_ENTRIES, FILE_CACHE_MAX_BYTES),
            file_flight: AsyncRpcSingleFlight::new(),
            index_cache: EpochBoundedLru::new(INDEX_CACHE_MAX_ENTRIES, INDEX_CACHE_MAX_BYTES),
            index_flight: AsyncRpcSingleFlight::new(),
        }
    }

    pub fn shared_epoch(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.workspace_epoch)
    }

    pub fn lane(&self, lane: CapabilityLane) -> &CapabilityBulkhead {
        self.lanes
            .get(&lane)
            .expect("all CapabilityLane variants registered")
    }

    pub fn try_acquire(
        &self,
        lane: CapabilityLane,
    ) -> Result<CapabilityPermit, CapabilityAdmissionError> {
        self.lane(lane).try_acquire()
    }

    pub async fn acquire(
        &self,
        lane: CapabilityLane,
    ) -> Result<CapabilityPermit, CapabilityAdmissionError> {
        self.lane(lane).acquire().await
    }

    /// Serves a cacheable workspace RPC (`files.search`, `files.list`, `spider.check`) through
    /// the zero-copy `Arc<Value>` epoch-coherent L1 LRU cache with async single-flight coalescing.
    pub async fn execute_cached_query<F, Fut>(
        &self,
        key: &str,
        est_bytes: usize,
        work: F,
    ) -> Arc<Value>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Value>,
    {
        let epoch = self.workspace_epoch();
        if let Some(hit) = self.query_cache.get(key, epoch) {
            return hit;
        }
        let flight_key = format!("{key}@{epoch}");
        let (val, coalesced) = self
            .query_flight
            .execute(flight_key, || async {
                if let Some(hit) = self.query_cache.get(key, epoch) {
                    return hit;
                }
                Arc::new(work().await)
            })
            .await;
        if !coalesced && self.workspace_epoch() == epoch {
            let bytes = est_bytes.max(128);
            self.query_cache
                .insert(key.to_string(), Arc::clone(&val), bytes, epoch);
        }
        val
    }

    /// Serves the epoch-coherent workspace file index via single-flight coalescing so distinct
    /// omnibar prefix queries (`"s"`, `"se"`, `"ser"`, ...) never re-walk the filesystem.
    pub async fn get_or_build_file_index<F, Fut>(
        &self,
        root_key: &str,
        builder: F,
    ) -> Arc<Vec<IndexedWorkspaceFile>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Vec<IndexedWorkspaceFile>>,
    {
        let epoch = self.workspace_epoch();
        if let Some(hit) = self.index_cache.get(root_key, epoch) {
            return hit;
        }
        let flight_key = format!("idx:{root_key}@{epoch}");
        let (idx, coalesced) = self
            .index_flight
            .execute(flight_key, || async {
                if let Some(hit) = self.index_cache.get(root_key, epoch) {
                    return hit;
                }
                Arc::new(builder().await)
            })
            .await;
        if !coalesced && self.workspace_epoch() == epoch {
            let est_bytes = idx.len().saturating_mul(160).max(256);
            self.index_cache
                .insert(root_key.to_string(), Arc::clone(&idx), est_bytes, epoch);
        }
        idx
    }

    /// Serves a stat-verified file payload from L1 cache or coalesced single-flight loader.
    /// Avoids re-reading and re-hashing full multi-MiB files across paginated `files.read` calls.
    pub async fn load_file_cached<F, Fut>(
        &self,
        canonical_key: &str,
        len: u64,
        mtime_ns: u128,
        loader: F,
    ) -> Option<CachedFilePayload>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Option<CachedFilePayload>>,
    {
        let epoch = self.workspace_epoch();
        if let Some(hit) = self.file_cache.get(canonical_key, epoch) {
            if hit.len == len && hit.mtime_ns == mtime_ns {
                return Some(hit);
            }
        }
        let flight_key = format!("file:{canonical_key}:{len}:{mtime_ns}@{epoch}");
        let (loaded, coalesced) = self
            .file_flight
            .execute(flight_key, || async {
                if let Some(hit) = self.file_cache.get(canonical_key, epoch) {
                    if hit.len == len && hit.mtime_ns == mtime_ns {
                        return Some(hit);
                    }
                }
                loader().await
            })
            .await;
        if !coalesced {
            if let Some(ref entry) = loaded {
                if self.workspace_epoch() == epoch {
                    let size = entry.bytes.len().saturating_add(128);
                    self.file_cache
                        .insert(canonical_key.to_string(), entry.clone(), size, epoch);
                }
            }
        }
        loaded
    }

    /// Synchronous lookup/insert helper for direct paginated file reads without async overhead.
    pub fn get_or_load_file_sync<F>(
        &self,
        canonical_key: &str,
        len: u64,
        mtime_ns: u128,
        loader: F,
    ) -> Option<CachedFilePayload>
    where
        F: FnOnce() -> Option<CachedFilePayload>,
    {
        let epoch = self.workspace_epoch();
        if let Some(hit) = self.file_cache.get(canonical_key, epoch) {
            if hit.len == len && hit.mtime_ns == mtime_ns {
                return Some(hit);
            }
        }
        let loaded = loader()?;
        if self.workspace_epoch() == epoch {
            let size = loaded.bytes.len().saturating_add(128);
            self.file_cache
                .insert(canonical_key.to_string(), loaded.clone(), size, epoch);
        }
        Some(loaded)
    }

    pub fn into_shared(self) -> Arc<Self> {
        Arc::new(self)
    }
}

impl ICapabilityIsolationAdapter for CapabilityIsolationAdapter {
    fn policy_for(&self, lane: CapabilityLane) -> CapabilityLanePolicy {
        self.lane(lane).policy()
    }

    fn snapshot_lane(&self, lane: CapabilityLane) -> CapabilityLaneSnapshot {
        self.lane(lane).snapshot()
    }

    fn workspace_epoch(&self) -> u64 {
        self.workspace_epoch.load(Ordering::Acquire)
    }

    fn bump_workspace_epoch(&self) -> u64 {
        self.workspace_epoch.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn read_cache_stats(&self) -> WorkspaceReadCacheStats {
        let (qe, qb, qh, qm) = self.query_cache.stats();
        let (fe, fb, fh, fm) = self.file_cache.stats();
        WorkspaceReadCacheStats {
            query_entries: qe,
            query_bytes: qb,
            query_hits: qh,
            query_misses: qm,
            file_entries: fe,
            file_bytes: fb,
            file_hits: fh,
            file_misses: fm,
            single_flight_coalesced: self
                .query_flight
                .coalesced_total()
                .saturating_add(self.file_flight.coalesced_total())
                .saturating_add(self.index_flight.coalesced_total()),
            workspace_epoch: self.workspace_epoch(),
        }
    }
}
