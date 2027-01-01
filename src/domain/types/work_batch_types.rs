// [LAYER: DOMAIN]
//! Pure domain models for work batch qualification, authoritative multi-item batches, and
//! final completeness reconciliation reports (`<= 3` structs, 0% I/O).

use crate::domain::types::work_audit_types::{
    WorkAuditEvent, WORK_AUDIT_GENESIS_HASH,
};
use crate::domain::types::work_item_types::{WorkOutputArtifact, WorkItemRecord};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Pre-dispatch workload qualification assessment (Commission §5.1): ensures parallelism is used
/// only when independent capacity exists without excessive shared-resource contention.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkloadQualification {
    pub decomposable: bool,
    pub total_items: usize,
    pub wave_count: usize,
    pub max_wave_width: usize,
    pub sequential_edges: usize,
    pub contention_score_pct: u8,
    pub recommended_concurrency: usize,
    pub pipeline_overlap_allowed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequential_fallback_reason: Option<String>,
}

/// Authoritative Work DAG Coordinator batch persisting all work items, verified output
/// provenance protections, and monotonic mutation epochs (Commission §4.2, §4.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkBatch {
    pub batch_id: String,
    pub parent_objective_id: String,
    pub title: String,
    pub qualification: WorkloadQualification,
    pub max_concurrency: usize,
    pub min_concurrency: usize,
    #[serde(default)]
    pub items: Vec<WorkItemRecord>,
    /// Authoritative verified-artifact registry preventing any unverified output from silently
    /// overwriting an already-verified artifact (§4.6).
    #[serde(default)]
    pub verified_artifacts: BTreeMap<String, WorkOutputArtifact>,
    #[serde(default)]
    pub duplicate_submissions_prevented: u64,
    #[serde(default)]
    pub stale_commits_rejected: u64,
    #[serde(default)]
    pub lease_expired_reclaims: u64,
    #[serde(default)]
    pub audit_next_seq: u64,
    #[serde(default = "default_audit_chain_hash")]
    pub audit_chain_hash: String,
    #[serde(default)]
    pub audit_events: Vec<WorkAuditEvent>,
    pub epoch: u64,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

fn default_audit_chain_hash() -> String {
    WORK_AUDIT_GENESIS_HASH.to_string()
}

/// End-of-batch reconciliation accounting for every expected item and output before closure (§3.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkReconciliationReport {
    pub batch_id: String,
    pub total_items: usize,
    pub verified_count: usize,
    pub failed_count: usize,
    pub rejected_count: usize,
    pub cancelled_count: usize,
    pub uncertain_count: usize,
    pub in_flight_count: usize,
    pub pending_integration_count: usize,
    pub pending_verification_count: usize,
    #[serde(default)]
    pub missing_output_item_ids: Vec<String>,
    #[serde(default)]
    pub unresolved_item_ids: Vec<String>,
    pub duplicate_submissions_prevented: u64,
    pub stale_commits_rejected: u64,
    pub lease_expired_reclaims: u64,
    pub audit_chain_healthy: bool,
    pub ready_for_closure: bool,
    pub summary: String,
}
