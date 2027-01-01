// [LAYER: DOMAIN]
//! Storage health, group-commit batching efficiency, buffer-pool utilization, and sweeper
//! reclamation reports (0% I/O, <= 3 structs).

use serde::{Deserialize, Serialize};

/// Live operational telemetry for the batched pooled telemetry storage engine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageHealthSnapshot {
    pub pending_records: usize,
    pub pending_bytes: usize,
    pub total_enqueued: u64,
    pub total_flushed_records: u64,
    pub total_flushed_batches: u64,
    pub total_logical_bytes: u64,
    pub total_physical_bytes: u64,
    pub write_amplification_ratio: f64,
    pub shed_rate_limit: u64,
    pub shed_queue_saturated: u64,
    pub shed_circuit_open: u64,
    pub circuit_open: bool,
    pub segments_rotated: u64,
    pub pool_hits: u64,
    pub pool_misses: u64,
    pub pool_oversized_dropped: u64,
    pub dedup_dropped: u64,
    pub async_queue_dropped: u64,
    pub flush_p50_us: u64,
    pub flush_p95_us: u64,
    pub flush_p99_us: u64,
    pub pressure_level: String,
    pub last_flush_ms: u64,
}

/// Deterministic audit report returned by each [`ITelemetryStorageSweeper::sweep`] pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSweepReport {
    pub swept_at_ms: u64,
    pub skipped_cooldown: bool,
    pub budget_capped: bool,
    pub streams_scanned: usize,
    pub streams_compacted: usize,
    pub expired_records_evicted: usize,
    pub fifo_records_evicted: usize,
    pub stale_epoch_records_evicted: usize,
    pub cold_segments_pruned: usize,
    pub orphan_tmps_removed: usize,
    pub bytes_scanned: u64,
    pub bytes_written: u64,
    pub bytes_reclaimed: u64,
    pub total_vault_bytes_after: u64,
}
