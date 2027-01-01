// [LAYER: DOMAIN]
//! Storage batching, buffer-pooling, backpressure, and stale-telemetry TTL retention policies
//! (0% I/O, <= 3 structs).

use serde::{Deserialize, Serialize};

/// Durability-vs-throughput fsync barrier mode for batched group commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageSyncMode {
    /// Calls `sync_data()` on every individual active stream AND audit chain + anchor (maximum durability).
    StrictPerStreamFsync,
    /// Writes all active streams via `O_APPEND` and issues ONE unified durability barrier on
    /// `audit_chain.jsonl` + atomic `audit_anchor.json` (cuts 9 fsyncs/batch -> 1-2 fsyncs!).
    #[default]
    AnchorBarrierFsync,
    /// Disables explicit `fsync` syscalls for ultra-high-throughput or ephemeral edge sandboxes.
    NoFsyncFast,
}

/// Controls group-commit batching, buffer pooling, segmented rotation, and oversaturation bounds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageBatchPolicy {
    /// Maximum bundles coalesced in RAM before automatic group-commit flush (`1` = immediate).
    pub max_batch_records: usize,
    /// Maximum serialized bytes buffered before automatic group-commit flush.
    pub max_batch_bytes: usize,
    /// Maximum elapsed ms since oldest buffered record before automatic flush.
    pub max_flush_interval_ms: u64,
    /// Durability barrier strategy controlling `sync_data()` frequency per group commit.
    pub sync_mode: StorageSyncMode,
    /// Target p95 flush latency (µs) used by the adaptive pressure governor.
    pub target_p95_flush_us: u64,
    /// Maximum byte buffers retained in the pool (oversized buffers dropped on return).
    pub pool_max_buffers: usize,
    /// Initial pre-allocated byte capacity per pooled buffer.
    pub pool_initial_bytes: usize,
    /// Upper capacity ceiling for keeping returned buffers in the pool.
    pub pool_max_retain_bytes: usize,
    /// Maximum active segment size before O(1) rotation into an immutable cold segment.
    pub max_segment_bytes: u64,
    /// Maximum cold segments retained per stream before oldest cold segment is pruned.
    pub max_cold_segments_per_stream: usize,
    /// Hard pending queue record cap for oversaturation backpressure shedding.
    pub max_pending_records: usize,
    /// Hard pending queue byte cap for oversaturation backpressure shedding.
    pub max_pending_bytes: usize,
    /// Max admitted records per second before rate-limit shedding.
    pub max_records_per_sec: u64,
    /// Max admitted bytes per second before rate-limit shedding.
    pub max_bytes_per_sec: u64,
    /// Consecutive I/O failures before opening the storage circuit breaker.
    pub circuit_error_threshold: u32,
    /// Cooldown duration while storage circuit breaker stays open.
    pub circuit_cooldown_ms: u64,
    /// Maximum transient retry attempts for a failed in-flight batch before dropping safely.
    pub max_in_flight_retries: u32,
}

impl StorageBatchPolicy {
    /// Tight compute & RAM preset for constrained containers, laptops, or edge sandboxes
    /// (<= 128 KiB total pooled buffer ceiling, 512 KiB pending queue cap, 256 KiB segments).
    pub fn low_memory_constrained() -> Self {
        Self {
            max_batch_records: 8,
            max_batch_bytes: 64 * 1024,
            max_flush_interval_ms: 250,
            sync_mode: StorageSyncMode::AnchorBarrierFsync,
            target_p95_flush_us: 15_000,
            pool_max_buffers: 4,
            pool_initial_bytes: 4 * 1024,
            pool_max_retain_bytes: 32 * 1024,
            max_segment_bytes: 256 * 1024,
            max_cold_segments_per_stream: 2,
            max_pending_records: 64,
            max_pending_bytes: 512 * 1024,
            max_records_per_sec: 500,
            max_bytes_per_sec: 2 * 1024 * 1024,
            circuit_error_threshold: 3,
            circuit_cooldown_ms: 10_000,
            max_in_flight_retries: 1,
        }
    }
}

impl Default for StorageBatchPolicy {
    fn default() -> Self {
        Self {
            max_batch_records: 16,
            max_batch_bytes: 256 * 1024,
            max_flush_interval_ms: 500,
            sync_mode: StorageSyncMode::AnchorBarrierFsync,
            target_p95_flush_us: 25_000,
            pool_max_buffers: 32,
            pool_initial_bytes: 16 * 1024,
            pool_max_retain_bytes: 256 * 1024,
            max_segment_bytes: 2 * 1024 * 1024,
            max_cold_segments_per_stream: 4,
            max_pending_records: 512,
            max_pending_bytes: 8 * 1024 * 1024,
            max_records_per_sec: 2_000,
            max_bytes_per_sec: 16 * 1024 * 1024,
            circuit_error_threshold: 5,
            circuit_cooldown_ms: 5_000,
            max_in_flight_retries: 2,
        }
    }
}

/// Retention TTLs, vault disk quotas, and anti-thrashing I/O bounds for [`TelemetryStorageSweeper`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageRetentionPolicy {
    /// TTL for Tier-1 structural telemetry records (default: 14 days).
    pub structural_ttl_ms: u64,
    /// TTL for Tier-2 harness diagnostic frames (default: 30 days).
    pub harness_ttl_ms: u64,
    /// TTL for Tier-3 SFT/DPO/RLM/horizon local finetuning traces (default: 60 days).
    pub finetune_ttl_ms: u64,
    /// TTL for quarantined fail-closed records (default: 7 days).
    pub quarantine_ttl_ms: u64,
    /// Age threshold after which orphaned `*.tmp.*` crash files are safely reaped (default: 5 min).
    pub orphan_tmp_ttl_ms: u64,
    /// Optional hard floor on `privacyEpochId`: any record with older epoch is evicted as stale.
    pub min_retained_epoch_id: Option<u64>,
    /// Hard per-stream active+cold byte budget.
    pub max_stream_bytes: u64,
    /// Hard total vault disk quota across all streams & cold segments.
    pub max_total_vault_bytes: u64,
    /// Maximum bytes scanned per single sweeper pass (prevents infinite read storms).
    pub max_sweep_read_bytes: u64,
    /// Maximum bytes rewritten per single sweeper pass (prevents compaction write storms).
    pub max_sweep_write_bytes: u64,
    /// Anti-thrashing minimum interval between automatic sweeps unless `force == true`.
    pub min_sweep_cooldown_ms: u64,
}

impl StorageRetentionPolicy {
    /// Tight disk & I/O retention preset for compute/memory-constrained environments
    /// (8 MiB vault cap, 2 MiB max sweep I/O budget, shorter TTLs).
    pub fn low_memory_constrained() -> Self {
        const DAY_MS: u64 = 24 * 60 * 60 * 1000;
        Self {
            structural_ttl_ms: 3 * DAY_MS,
            harness_ttl_ms: 7 * DAY_MS,
            finetune_ttl_ms: 14 * DAY_MS,
            quarantine_ttl_ms: 2 * DAY_MS,
            orphan_tmp_ttl_ms: 60_000,
            min_retained_epoch_id: None,
            max_stream_bytes: 1024 * 1024,
            max_total_vault_bytes: 8 * 1024 * 1024,
            max_sweep_read_bytes: 2 * 1024 * 1024,
            max_sweep_write_bytes: 2 * 1024 * 1024,
            min_sweep_cooldown_ms: 15_000,
        }
    }
}

impl Default for StorageRetentionPolicy {
    fn default() -> Self {
        const DAY_MS: u64 = 24 * 60 * 60 * 1000;
        Self {
            structural_ttl_ms: 14 * DAY_MS,
            harness_ttl_ms: 30 * DAY_MS,
            finetune_ttl_ms: 60 * DAY_MS,
            quarantine_ttl_ms: 7 * DAY_MS,
            orphan_tmp_ttl_ms: 5 * 60 * 1000,
            min_retained_epoch_id: None,
            max_stream_bytes: 8 * 1024 * 1024,
            max_total_vault_bytes: 64 * 1024 * 1024,
            max_sweep_read_bytes: 32 * 1024 * 1024,
            max_sweep_write_bytes: 16 * 1024 * 1024,
            min_sweep_cooldown_ms: 30_000,
        }
    }
}
