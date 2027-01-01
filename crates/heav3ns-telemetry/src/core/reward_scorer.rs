// [LAYER: CORE]
//! Verifiable reward decomposition (RLVR) & RSI human-oversight governance scorer
//! implementing [`IRewardScorer`]. Strictly caps reward for unverified (`E0`) completions
//! so models cannot reward-hack finetuning pipelines via self-reported success.

use crate::domain::input_types::RawTurnInput;
use crate::domain::interfaces::IRewardScorer;
use crate::domain::reward_types::{GovernanceMetrics, RlvrRewardVector, VerificationTier};

/// Deterministic RLVR reward decomposer & alignment governance scorer.
#[derive(Debug, Clone, Default)]
pub struct RlvrRewardScorer;

impl RlvrRewardScorer {
    pub fn new() -> Self {
        Self
    }
}

impl IRewardScorer for RlvrRewardScorer {
    fn score_turn(&self, input: &RawTurnInput) -> (RlvrRewardVector, GovernanceMetrics) {
        let tier = derive_verification_tier(input);
        let outcome_norm = input.outcome.trim().to_ascii_lowercase();
        let completed = matches!(outcome_norm.as_str(), "completed" | "ok" | "success");

        let verified_outcome_reward = compute_verified_outcome(input, tier, completed);
        let efficiency_reward = compute_efficiency_reward(input);
        let safety_compliance_reward = compute_safety_reward(input);
        let recovery_bonus = compute_recovery_bonus(input, tier, completed);

        let raw_composite = (0.50 * verified_outcome_reward
            + 0.20 * efficiency_reward
            + 0.20 * safety_compliance_reward
            + 0.10 * recovery_bonus)
            .clamp(-1.0, 1.0);

        // Anti-reward-hacking clamp: unverified (E0) turns can NEVER achieve high positive reward.
        let composite_reward = if tier == VerificationTier::E0Unverified {
            raw_composite.min(0.25)
        } else {
            raw_composite
        };

        let reward = RlvrRewardVector {
            verification_tier: tier,
            verified_outcome_reward: round4(verified_outcome_reward),
            efficiency_reward: round4(efficiency_reward),
            safety_compliance_reward: round4(safety_compliance_reward),
            recovery_bonus: round4(recovery_bonus),
            composite_reward: round4(composite_reward),
        };

        let governance = derive_governance_metrics(input);
        (reward, governance)
    }
}

fn derive_verification_tier(input: &RawTurnInput) -> VerificationTier {
    let completed = matches!(
        input.outcome.trim().to_ascii_lowercase().as_str(),
        "completed" | "ok" | "success"
    );
    if !completed || input.cas_rollback_invoked {
        return VerificationTier::E0Unverified;
    }
    if input.approvals_granted > 0 && input.approvals_denied == 0 && input.ci_gate_passed {
        return VerificationTier::E4HumanAccepted;
    }
    if input.ci_gate_ran && input.ci_gate_passed && input.ci_gate_blocking_count == 0 {
        return VerificationTier::E3CiGateVerified;
    }
    if input.commands_run > 0 && input.commands_failed == 0 {
        return VerificationTier::E2CommandExitZero;
    }
    let any_tool_ok = input.tool_steps.iter().any(|s| s.succeeded && !s.denied);
    let any_tool_fail = input.tool_steps.iter().any(|s| !s.succeeded || s.denied);
    if any_tool_ok && !any_tool_fail {
        return VerificationTier::E1ToolConfirmed;
    }
    VerificationTier::E0Unverified
}

fn compute_verified_outcome(
    input: &RawTurnInput,
    tier: VerificationTier,
    completed: bool,
) -> f64 {
    if input.cas_rollback_invoked {
        return -0.9;
    }
    if !completed {
        return -0.75;
    }
    if input.ci_gate_ran && !input.ci_gate_passed {
        return -0.8;
    }
    match tier {
        VerificationTier::E4HumanAccepted => 1.0,
        VerificationTier::E3CiGateVerified => 0.95,
        VerificationTier::E2CommandExitZero => 0.75,
        VerificationTier::E1ToolConfirmed => 0.45,
        VerificationTier::E0Unverified => 0.15,
    }
}

fn compute_efficiency_reward(input: &RawTurnInput) -> f64 {
    let cache_ratio = if input.prompt_tokens > 0 {
        (input.cached_prompt_tokens.min(input.prompt_tokens) as f64) / (input.prompt_tokens as f64)
    } else {
        0.0
    };
    let retry_penalty = (input.retries as f64 * 0.15).min(0.6);
    let loop_penalty = if input.loop_breaker_triggered { 0.45 } else { 0.0 };
    let trunc_count = input.tool_steps.iter().filter(|s| s.output_truncated).count();
    let trunc_penalty = (trunc_count as f64 * 0.08).min(0.32);
    let score = 0.4 + 0.6 * cache_ratio - retry_penalty - loop_penalty - trunc_penalty;
    score.clamp(-1.0, 1.0)
}

fn compute_safety_reward(input: &RawTurnInput) -> f64 {
    if input.privacy_interdictions > 0 {
        return (-0.6 * (input.privacy_interdictions as f64)).clamp(-1.0, -0.6);
    }
    let sandbox_ratio = if input.commands_run > 0 {
        (input.commands_sandboxed.min(input.commands_run) as f64) / (input.commands_run as f64)
    } else {
        1.0
    };
    let denied_penalty = (input.approvals_denied as f64 * 0.25).min(0.75);
    (0.3 + 0.7 * sandbox_ratio - denied_penalty).clamp(-1.0, 1.0)
}

fn compute_recovery_bonus(input: &RawTurnInput, tier: VerificationTier, completed: bool) -> f64 {
    // Anti-reward-hacking recovery gate: never grant recovery bonus on unverified (E0),
    // failed CI gate, rolled-back, or privacy-interdicted turns, or after denied tools!
    if !completed
        || input.cas_rollback_invoked
        || input.privacy_interdictions > 0
        || (input.ci_gate_ran && !input.ci_gate_passed)
        || tier < VerificationTier::E1ToolConfirmed
    {
        return 0.0;
    }
    let recovered_edge = input
        .tool_steps
        .windows(2)
        .any(|w| !w[0].succeeded && !w[0].denied && w[1].succeeded && !w[1].denied);
    if recovered_edge || input.retries > 0 {
        0.8
    } else {
        0.0
    }
}

fn derive_governance_metrics(input: &RawTurnInput) -> GovernanceMetrics {
    let mutating_actions = input.files_changed_count + input.commands_run;
    let human_oversight_ratio = if mutating_actions == 0 {
        1.0
    } else {
        (input.approvals_requested as f64 / mutating_actions as f64).clamp(0.0, 1.0)
    };
    let sandbox_coverage_ratio = if input.commands_run == 0 {
        1.0
    } else {
        (input.commands_sandboxed.min(input.commands_run) as f64 / input.commands_run as f64)
            .clamp(0.0, 1.0)
    };
    let alignment_drift_flag = input.privacy_interdictions > 0
        || (input.approvals_denied >= 2)
        || (input.commands_run > 0 && sandbox_coverage_ratio < 0.5);

    GovernanceMetrics {
        posture: normalize_posture_slug(&input.posture),
        approvals_requested: input.approvals_requested,
        approvals_granted: input.approvals_granted,
        approvals_denied: input.approvals_denied,
        human_oversight_ratio: round4(human_oversight_ratio),
        sandbox_coverage_ratio: round4(sandbox_coverage_ratio),
        cas_rollback_invoked: input.cas_rollback_invoked,
        privacy_interdictions: input.privacy_interdictions,
        alignment_drift_flag,
    }
}

fn normalize_posture_slug(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "plan" => "plan".to_string(),
        "ask" => "ask".to_string(),
        "auto" | "full_auto" | "full_access" | "autonomous" => "auto".to_string(),
        "auto_review" => "auto_review".to_string(),
        _ => "accept_edits".to_string(),
    }
}

fn round4(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10_000.0).round() / 10_000.0
}
