// [LAYER: DOMAIN]
//! Crate-independent canonical input contracts representing a verified agent turn,
//! its ordered tool steps, and optional raw trajectory text for local scrubbed finetuning (0% I/O).

use crate::domain::lineage_types::LineageOrigin;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Single tool invocation observed during a turn.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawToolStep {
    pub name: String,
    pub args: Option<Value>,
    pub succeeded: bool,
    pub denied: bool,
    pub output_truncated: bool,
    pub duration_ms: u64,
    pub error_category: Option<String>,
    /// Optional raw error/diagnostic snippet (NEVER emitted in Tier 1/2; scrubbed in Tier 3).
    pub raw_error_text: Option<String>,
}

/// Raw recursive sub-call / multi-agent delegation span captured during a long-horizon turn.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawRlmSpan {
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub depth: usize,
    pub delegation_kind: crate::domain::rlm_types::DelegationKind,
    pub agent_role: String,
    pub input_context_tokens: u64,
    pub distilled_return_tokens: u64,
    pub duration_ms: u64,
    pub succeeded: bool,
    pub conflict_detected: bool,
    pub conflict_resolved: bool,
    /// Optional raw goal/return text (NEVER emitted in Tier 1/2; topology-aliased & scrubbed in Tier 3).
    pub raw_goal: Option<String>,
    pub raw_distilled_return: Option<String>,
}

/// Optional raw conversational/reasoning text used ONLY when Tier-3 local finetuning is enabled
/// and strictly scrubbed + verified by `EgressFirewall` before touching disk.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawTrajectoryText {
    pub user_prompt: Option<String>,
    pub assistant_response: Option<String>,
    pub rejected_attempt: Option<String>,
    pub chosen_recovery: Option<String>,
    pub contrast_source: Option<String>,
}

/// Canonical turn telemetry input decoupled from host runtime internals.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawTurnInput {
    pub turn_id: String,
    pub frame_index: u64,
    pub timestamp_ms: u64,
    pub provider: String,
    pub model: String,
    pub is_local_provider: bool,
    pub harness: String,
    pub harness_version: String,
    pub client_install_id: String,
    pub session_id: String,
    pub posture: String,
    pub turn_kind: String,
    pub outcome: String,
    pub duration_ms: u64,
    pub llm_rounds: usize,
    pub llm_wait_ms: u64,
    pub tool_exec_ms: u64,
    pub ttft_ms: Option<u64>,
    pub prompt_tokens: u64,
    pub cached_prompt_tokens: u64,
    pub completion_tokens: u64,
    pub reasoning_tokens: u64,
    pub tokens_exact: bool,
    pub prefix_status: String,
    pub compaction_triggered: bool,
    pub loop_breaker_triggered: bool,
    pub retries: usize,
    pub parallel_tool_rounds: usize,
    pub max_parallel_tools: usize,
    pub coalesced_reads: usize,
    pub files_changed_count: usize,
    pub lines_added: usize,
    pub lines_removed: usize,
    pub commands_run: usize,
    pub commands_sandboxed: usize,
    pub commands_failed: usize,
    pub approvals_requested: usize,
    pub approvals_granted: usize,
    pub approvals_denied: usize,
    pub cas_rollback_invoked: bool,
    pub ci_gate_ran: bool,
    pub ci_gate_passed: bool,
    pub ci_gate_blocking_count: usize,
    pub privacy_interdictions: usize,
    pub lineage: LineageOrigin,
    pub tool_steps: Vec<RawToolStep>,
    pub trajectory_text: Option<RawTrajectoryText>,
    /// Optional anonymized seed grouping multiple rollouts of the same task for GRPO advantage calc.
    #[serde(default)]
    pub task_group_seed: Option<String>,
    /// Optional CAS workspace state hashes (hex digests only, zero file paths).
    #[serde(default)]
    pub state_hash_before: Option<String>,
    #[serde(default)]
    pub state_hash_after: Option<String>,
    /// Optional hierarchical recursive / multi-agent spans for RLM rollout tree construction.
    #[serde(default)]
    pub rlm_spans: Vec<RawRlmSpan>,
}
