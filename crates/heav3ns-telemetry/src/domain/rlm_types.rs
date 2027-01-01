// [LAYER: DOMAIN]
//! Recursive Language Model (RLM) hierarchical call-tree & multi-agent orchestration trace
//! schemas (0% I/O, <= 3 structs). Built for long-horizon coding, knowledge synthesis,
//! recursive context compression, and step-level branch credit assignment (`4.0 -> 4.1`).

use crate::domain::lineage_types::LineageOrigin;
use crate::domain::reward_types::RlvrRewardVector;
use serde::{Deserialize, Serialize};

/// Semantic role of a recursive sub-call or delegated specialist inside an RLM rollout tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DelegationKind {
    #[default]
    RootCoordinator,
    RecursiveContextQuery,
    SpecialistSubAgent,
    CodeVerifier,
    PlannerDecomposer,
    ReplCodeExec,
    ConflictResolver,
}

impl DelegationKind {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::RootCoordinator => "root_coordinator",
            Self::RecursiveContextQuery => "recursive_context_query",
            Self::SpecialistSubAgent => "specialist_sub_agent",
            Self::CodeVerifier => "code_verifier",
            Self::PlannerDecomposer => "planner_decomposer",
            Self::ReplCodeExec => "repl_code_exec",
            Self::ConflictResolver => "conflict_resolver",
        }
    }
}

/// Single scrubbed recursive span inside an RLM execution tree with branch-level credit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RlmSpanNode {
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub depth: usize,
    pub delegation_kind: DelegationKind,
    pub agent_role: String,
    pub input_tokens_bucket: String,
    pub output_tokens_bucket: String,
    /// Ratio `input_context_tokens / distilled_return_tokens` measuring recursive compression.
    pub context_compression_ratio: f64,
    pub duration_ms_bucket: String,
    pub succeeded: bool,
    pub conflict_detected: bool,
    pub conflict_resolved: bool,
    pub sanitized_goal: String,
    pub sanitized_distilled_return: String,
    /// Discounted branch credit propagated backward from terminal verified RLVR reward.
    pub assigned_credit: f64,
}

/// Hierarchical RLM rollout tree supporting long-horizon multi-agent post-training & PRM/GRPO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RlmRolloutTree {
    pub schema: String,
    pub rollout_id: String,
    pub task_group_hash: String,
    pub privacy_epoch_id: u64,
    pub epoch_pseudonym: String,
    pub coarsened_timestamp_ms: u64,
    pub provider: String,
    pub model: String,
    pub harness_version: String,
    pub lineage: LineageOrigin,
    pub max_recursion_depth: usize,
    pub active_agent_count: usize,
    pub wavefront_parallelism: usize,
    pub mean_compression_ratio: f64,
    pub redundant_branch_ratio: f64,
    pub cycles_broken: usize,
    pub orphans_reparented: usize,
    pub state_hash_before: Option<String>,
    pub state_hash_after: Option<String>,
    pub spans: Vec<RlmSpanNode>,
    pub terminal_reward: RlvrRewardVector,
    pub redactions_applied: usize,
    pub eligible_for_rlm_training: bool,
}
