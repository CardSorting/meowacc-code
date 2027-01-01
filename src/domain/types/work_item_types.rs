// [LAYER: DOMAIN]
//! Pure domain models for GEN-3 Work DAG Coordinator work items, authoritative 15-state
//! lifecycle transitions, 7-way verification verdicts, and output provenance (`<= 3` structs, 0% I/O).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Authoritative work-item lifecycle enforcing strict separation between runner completion,
/// integration, independent verification, and uncertain-completion recovery (Commission §4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WorkItemState {
    #[default]
    Planned,
    Ready,
    Assigned,
    Running,
    Blocked,
    RunnerCompleted,
    IntegrationPending,
    Integrated,
    VerificationPending,
    Verified,
    Rejected,
    UncertainCompletion,
    RecoveryPending,
    Failed,
    Cancelled,
}

impl WorkItemState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Verified | Self::Failed | Self::Cancelled)
    }

    pub fn is_active_work(self) -> bool {
        matches!(self, Self::Assigned | Self::Running)
    }

    /// Strict state transition matrix: workers can NEVER unilaterally jump to `Integrated` or `Verified`,
    /// and terminal states (`Verified`, `Failed`, `Cancelled`) are immutable.
    pub fn can_transition_to(self, next: Self) -> bool {
        if self == next {
            return false;
        }
        match self {
            Self::Planned => matches!(next, Self::Ready | Self::Blocked | Self::Cancelled),
            Self::Blocked => matches!(next, Self::Ready | Self::Failed | Self::Cancelled),
            Self::Ready => matches!(next, Self::Assigned | Self::Blocked | Self::Cancelled),
            Self::Assigned => matches!(
                next,
                Self::Running | Self::Ready | Self::RecoveryPending | Self::Cancelled
            ),
            Self::Running => matches!(
                next,
                Self::RunnerCompleted
                    | Self::UncertainCompletion
                    | Self::RecoveryPending
                    | Self::Failed
                    | Self::Cancelled
            ),
            Self::RunnerCompleted => matches!(
                next,
                Self::IntegrationPending | Self::RecoveryPending | Self::Failed | Self::Cancelled
            ),
            Self::IntegrationPending => matches!(
                next,
                Self::Integrated | Self::RecoveryPending | Self::Failed | Self::Cancelled
            ),
            Self::Integrated => matches!(
                next,
                Self::VerificationPending | Self::RecoveryPending | Self::Cancelled
            ),
            Self::VerificationPending => matches!(
                next,
                Self::Verified | Self::Rejected | Self::RecoveryPending | Self::Cancelled
            ),
            Self::Rejected => matches!(next, Self::RecoveryPending | Self::Failed | Self::Cancelled),
            Self::UncertainCompletion => matches!(
                next,
                Self::RecoveryPending
                    | Self::IntegrationPending
                    | Self::Failed
                    | Self::Cancelled
            ),
            Self::RecoveryPending => matches!(
                next,
                Self::Ready
                    | Self::IntegrationPending
                    | Self::Blocked
                    | Self::Failed
                    | Self::Cancelled
            ),
            Self::Verified | Self::Failed | Self::Cancelled => false,
        }
    }
}

/// Seven-way independent assurance verdict taxonomy (Commission §3.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationVerdict {
    CompleteCorrect,
    CompleteIncorrect,
    PartiallyComplete,
    Missing,
    Corrupted,
    Unverifiable,
    Conflicting,
}

impl VerificationVerdict {
    pub fn is_passing(self) -> bool {
        matches!(self, Self::CompleteCorrect)
    }
}

/// Side-effect classification governing timeout/lost-response recovery policy (Commission §VII).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SideEffectClass {
    /// Pure read or deterministic local compute; safe to retry automatically on timeout.
    #[default]
    ReadOnly,
    /// Mutating but protected by a verified idempotency key; safe to retry with same key.
    Idempotent,
    /// External/irreversible mutation; timeout MUST enter `UncertainCompletion` and reconcile first.
    ExternalMutating,
}

/// Provenance-tracked output artifact attributable to a specific work item & generation (§4.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkOutputArtifact {
    pub artifact_key: String,
    pub sha256_digest: String,
    pub size_bytes: u64,
    pub version: u32,
    pub item_id: String,
    pub worker_id: String,
    pub generation: u64,
    #[serde(default)]
    pub integrated: bool,
    #[serde(default)]
    pub verified: bool,
    pub produced_at_ms: u64,
}

/// Independent assurance evaluation record (distinct from worker completion claims, §3.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkItemVerification {
    pub verdict: VerificationVerdict,
    pub verifier_id: String,
    pub checked_at_ms: u64,
    pub summary: String,
    #[serde(default)]
    pub evidence_refs: Vec<String>,
}

/// Authoritative work-item record stored in the Work DAG Coordinator ledger (§4.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkItemRecord {
    pub item_id: String,
    pub parent_objective_id: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub shared_resources: Vec<String>,
    pub required_worker_kind: String,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub critical_depth: u32,
    #[serde(default)]
    pub side_effect_class: SideEffectClass,
    pub idempotency_key: String,
    #[serde(default)]
    pub acceptance_criteria: Vec<String>,
    #[serde(default)]
    pub input_payload: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_worker_id: Option<String>,
    #[serde(default)]
    pub generation: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fencing_token: Option<String>,
    #[serde(default = "default_item_lease_ttl_ms")]
    pub lease_ttl_ms: u64,
    #[serde(default = "default_item_max_run_ms")]
    pub max_run_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease_expires_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_heartbeat_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heartbeat_progress: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_before_ms: Option<u64>,
    #[serde(default)]
    pub state: WorkItemState,
    pub created_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatched_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrated_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_at_ms: Option<u64>,
    #[serde(default)]
    pub output_artifacts: Vec<WorkOutputArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<WorkItemVerification>,
    #[serde(default)]
    pub retry_count: u32,
    #[serde(default = "default_max_item_attempts")]
    pub max_attempts: u32,
    #[serde(default)]
    pub retry_history: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertain_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration_status: Option<String>,
}

fn default_max_item_attempts() -> u32 {
    3
}

fn default_item_lease_ttl_ms() -> u64 {
    30_000
}

fn default_item_max_run_ms() -> u64 {
    120_000
}
