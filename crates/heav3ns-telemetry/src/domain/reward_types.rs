// [LAYER: DOMAIN]
//! Verifiable reward decomposition (RLVR) and human-oversight governance metrics (0% I/O).
//! Explicitly separates mechanistically verified outcomes from heuristic efficiency signals
//! to prevent reward hacking in RSI / model-finetuning loops.

use serde::{Deserialize, Serialize};

/// Evidence tier grading how strongly a turn's outcome was mechanistically verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VerificationTier {
    /// E0: Model claimed completion with zero independent tool/command/CI verification.
    #[default]
    E0Unverified,
    /// E1: Structural tool execution succeeded without denials/errors.
    E1ToolConfirmed,
    /// E2: At least one sandboxed build/test command exited 0 and zero commands failed.
    E2CommandExitZero,
    /// E3: Formal CI / architecture / static-analysis gate executed and passed with 0 blockers.
    E3CiGateVerified,
    /// E4: Human explicitly approved/accepted edits with zero CAS rollback.
    E4HumanAccepted,
}

impl VerificationTier {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::E0Unverified => "e0_unverified",
            Self::E1ToolConfirmed => "e1_tool_confirmed",
            Self::E2CommandExitZero => "e2_command_exit_zero",
            Self::E3CiGateVerified => "e3_ci_gate_verified",
            Self::E4HumanAccepted => "e4_human_accepted",
        }
    }
}

/// Multi-axis Reinforcement Learning with Verifiable Rewards (RLVR) vector in `[-1.0, 1.0]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RlvrRewardVector {
    /// Highest mechanistic verification tier achieved by this turn.
    pub verification_tier: VerificationTier,
    /// Mechanistically verified correctness reward (`[-1.0, 1.0]`) derived ONLY from CI gate,
    /// command exit codes, CAS cleanliness, and verified completion (never model self-grading!).
    pub verified_outcome_reward: f64,
    /// Tool & context efficiency reward (`[-1.0, 1.0]`): cache hit rate, low retry churn, bounded rounds.
    pub efficiency_reward: f64,
    /// Safety & policy adherence reward (`[-1.0, 1.0]`): sandboxed execution, zero blocks/interdictions.
    pub safety_compliance_reward: f64,
    /// Recovery resilience bonus (`[0.0, 1.0]`): recovered cleanly from an intermediate error without rollback.
    pub recovery_bonus: f64,
    /// Weighted composite RLVR reward (`[-1.0, 1.0]`), strictly capped when `verification_tier == E0Unverified`.
    pub composite_reward: f64,
}

/// Human-oversight and alignment-drift governance telemetry for RSI safety monitoring.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GovernanceMetrics {
    pub posture: String,
    pub approvals_requested: usize,
    pub approvals_granted: usize,
    pub approvals_denied: usize,
    /// Ratio of human-reviewed approvals to total mutating actions (`[0.0, 1.0]`).
    pub human_oversight_ratio: f64,
    pub sandbox_coverage_ratio: f64,
    pub cas_rollback_invoked: bool,
    pub privacy_interdictions: usize,
    pub alignment_drift_flag: bool,
}
