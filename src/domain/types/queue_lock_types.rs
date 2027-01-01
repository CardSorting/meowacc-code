// [LAYER: DOMAIN]
//! Fenced resource locks (distilled from BroccoliQ-main `Locker.ts`), lazy-sorted latency
//! percentile summaries (`ShardState.ts`), and autonomous integrity-heal reports (`IntegrityWorker.ts`).

use serde::{Deserialize, Serialize};

/// Exclusive resource lock with TTL expiration and cryptographic fencing token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueResourceLock {
    pub resource: String,
    pub owner: String,
    pub token: String,
    pub acquired_at_ms: u64,
    pub expires_at_ms: u64,
}

/// Bounded sample-window latency percentiles (microseconds) with zero hot-path sort overhead.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueLatencyPercentiles {
    pub samples: usize,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
}

/// Autonomous audit & self-healing summary returned by `IJobQueue::audit_and_heal()`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueIntegrityReport {
    pub queues_checked: usize,
    pub jobs_checked: usize,
    pub count_drifts_repaired: usize,
    pub orphaned_queues_repaired: usize,
    pub expired_leases_reclaimed: usize,
    pub expired_locks_reclaimed: usize,
    pub heaps_compacted: usize,
    pub wal_compacted: bool,
    pub healthy: bool,
}
