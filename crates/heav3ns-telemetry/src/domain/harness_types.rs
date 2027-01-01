// [LAYER: DOMAIN]
//! Agent harness engineering telemetry types: ordered tool transition DAGs, argument JSON
//! shapes (zero values), failure-to-recovery edges, and orchestration diagnostics (0% I/O).

use crate::domain::reward_types::{GovernanceMetrics, RlvrRewardVector};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Single step inside an agent turn's ordered tool-execution graph (zero argument/output values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStepTransition {
    pub step_index: usize,
    pub tool_name: String,
    pub prev_tool_name: Option<String>,
    pub succeeded: bool,
    pub denied: bool,
    pub output_truncated: bool,
    pub duration_ms_bucket: String,
    /// Structural JSON schema of the arguments (keys, primitive types, size buckets — zero values!).
    pub arg_shape: Value,
    /// Canonical error category slug if failed (e.g., `sandbox_timeout`, `tool_exec_failed`).
    pub error_category: Option<String>,
    /// True when this step immediately succeeded after a preceding failed step (recovery edge).
    pub recovered_previous_failure: bool,
}

/// Recurring harness failure or friction pattern detected within a turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessFailurePattern {
    pub pattern_code: String,
    pub severity: String,
    pub occurrences: u32,
    pub recovered: bool,
}

/// Tier-2 `heav3ns.harness_diag/v1` diagnostic frame tailored for agent harness developers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessDiagnosticFrame {
    pub schema: String,
    pub event_id: String,
    pub privacy_epoch_id: u64,
    pub epoch_pseudonym: String,
    pub session_pseudonym: String,
    pub coarsened_timestamp_ms: u64,
    pub provider: String,
    pub model: String,
    pub harness: String,
    pub harness_version: String,
    pub turn_kind: String,
    pub outcome: String,
    pub step_transitions: Vec<ToolStepTransition>,
    pub failure_patterns: Vec<HarnessFailurePattern>,
    pub loop_breaker_triggered: bool,
    pub compaction_triggered: bool,
    pub prefix_status: String,
    pub cas_rollback_invoked: bool,
    pub parallel_efficiency_ratio: f64,
    pub cache_hit_ratio: f64,
    pub reward: RlvrRewardVector,
    pub governance: GovernanceMetrics,
}
