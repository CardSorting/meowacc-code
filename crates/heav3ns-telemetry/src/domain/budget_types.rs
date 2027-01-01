// [LAYER: DOMAIN]
//! Cumulative Differential Privacy epoch budget accounting, Right-to-Erasure tombstones,
//! and cryptographic canary leak-proof self-audit types (0% I/O, <= 3 structs).

use serde::{Deserialize, Serialize};

/// Live cumulative Differential Privacy budget state for the active privacy rotation epoch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EpochBudgetStatus {
    pub epoch_id: u64,
    pub consumed_epsilon: f64,
    pub max_epoch_epsilon: f64,
    pub releases_counted: u64,
    pub exhausted: bool,
}

/// Auditable Right-to-Erasure tombstone proving a pseudonym/epoch salt was shredded locally.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErasureTombstone {
    pub tombstone_id: String,
    pub target_epoch_id: u64,
    pub erased_at_ms: u64,
    pub streams_purged: usize,
    pub records_removed: usize,
}

/// Result of injecting synthetic secret/PII/encoded-secret canaries through a pipeline to
/// mathematically verify zero-leakage end-to-end before production or contribution use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanaryAuditReport {
    pub passed: bool,
    pub canaries_tested: usize,
    pub canaries_blocked_or_scrubbed: usize,
    pub failed_canary_ids: Vec<String>,
}
