// [LAYER: DOMAIN]
//! Pure domain assignment & settlement contracts exchanged across `IWorkRunner`,
//! `IArtifactIntegrator`, and `IWorkItemVerifier` boundaries (`<= 3` structs, 0% I/O).

use crate::domain::types::work_item_types::{SideEffectClass, WorkOutputArtifact};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Bounded work-item claim delivered to any heterogeneous `IWorkRunner` (§3.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkItemClaim {
    pub batch_id: String,
    pub item_id: String,
    pub parent_objective_id: String,
    pub title: String,
    pub description: String,
    pub required_worker_kind: String,
    pub generation: u64,
    pub fencing_token: String,
    pub lease_ttl_ms: u64,
    pub max_run_ms: u64,
    #[serde(default)]
    pub queued_wait_ms: u64,
    pub idempotency_key: String,
    pub side_effect_class: SideEffectClass,
    pub input_payload: Value,
    pub acceptance_criteria: Vec<String>,
    pub shared_resources: Vec<String>,
}

/// Outcome returned by a worker. Workers can report completion, transient/deterministic failure,
/// throttling, or uncertain external completion—never `Verified` (§3.7, §4.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkRunnerOutcome {
    pub worker_id: String,
    pub status: WorkRunnerOutcomeKind,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
    #[serde(default)]
    pub artifacts: Vec<WorkOutputArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub throttled: bool,
}

/// Classification of an `IWorkRunner` return value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkRunnerOutcomeKind {
    Completed,
    TransientFailure,
    DeterministicFailure,
    UncertainExternal,
}

/// Receipt emitted by `IArtifactIntegrator` after validating provenance and committing outputs (§3.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkIntegrationReceipt {
    pub item_id: String,
    pub generation: u64,
    pub integrated_at_ms: u64,
    pub artifacts_committed: Vec<WorkOutputArtifact>,
    pub status_summary: String,
}
