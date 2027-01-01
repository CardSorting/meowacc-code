// [LAYER: CORE]
//! Local quantized & compact model fine-tuning fit evaluator implementing
//! [`ILocalModelFitEvaluator`]. Enforces hardware-feasible VRAM, sequence-length,
//! recursion-depth, and QAD zero-floor KLD weighting for local models
//! (`<= DeepSeek-V4.1-Flash-1214-TrellisMX-2.65bpw-FLARE` or smaller).

use crate::domain::input_types::RawTurnInput;
use crate::domain::interfaces::ILocalModelFitEvaluator;
use crate::domain::local_model_types::{
    AdapterMethod, LocalFinetuneFitVerdict, LocalModelTargetSpec,
};
use crate::domain::reward_types::{RlvrRewardVector, VerificationTier};
use crate::plumbing::local_model_math::{
    classify_local_packing_strategy, compute_qad_priority_weight, estimate_local_train_vram_gib,
};

/// Stateless evaluator assessing whether a turn fits a local quantized/compact fine-tune target.
#[derive(Debug, Clone, Default)]
pub struct LocalModelFitEvaluator;

impl LocalModelFitEvaluator {
    pub fn new() -> Self {
        Self
    }
}

impl ILocalModelFitEvaluator for LocalModelFitEvaluator {
    fn evaluate_fit(
        &self,
        input: &RawTurnInput,
        reward: &RlvrRewardVector,
        target: &LocalModelTargetSpec,
    ) -> LocalFinetuneFitVerdict {
        let mut rejection_reasons = Vec::new();
        if let Err(reason) = target.validate_local_ceiling() {
            rejection_reasons.push(reason);
        }

        let token_sum = (input.prompt_tokens as usize)
            .saturating_add(input.completion_tokens as usize)
            .saturating_add(input.reasoning_tokens as usize);
        let text_floor_tokens = estimate_text_tokens_floor(input);
        let seq_tokens = token_sum.max(text_floor_tokens);

        let tool_steps = input.tool_steps.len();
        let max_depth = input.rlm_spans.iter().map(|s| s.depth).max().unwrap_or(0);

        let is_full_weights = target.adapter_method == AdapterMethod::FullWeightsSmallOnly;
        let est_vram_gib = estimate_local_train_vram_gib(
            target.max_total_params_b,
            target.max_active_params_b,
            target.effective_bpw,
            target.lora_rank,
            seq_tokens,
            is_full_weights,
            target.stream_inactive_experts,
        );

        if seq_tokens > target.max_train_tokens {
            rejection_reasons.push(format!(
                "sequence_tokens_exceed_local_target:{seq_tokens}>{}",
                target.max_train_tokens
            ));
        }
        if tool_steps > target.max_tool_steps {
            rejection_reasons.push(format!(
                "tool_steps_exceed_local_target:{tool_steps}>{}",
                target.max_tool_steps
            ));
        }
        if max_depth > target.max_recursion_depth {
            rejection_reasons.push(format!(
                "recursion_depth_exceeds_local_target:{max_depth}>{}",
                target.max_recursion_depth
            ));
        }
        if est_vram_gib > target.max_vram_gib {
            rejection_reasons.push(format!(
                "estimated_vram_exceeds_local_cap:{est_vram_gib:.2}GiB>{:.2}GiB",
                target.max_vram_gib
            ));
        }

        let has_recovery_contrast = input
            .trajectory_text
            .as_ref()
            .is_some_and(|t| t.rejected_attempt.is_some() && t.chosen_recovery.is_some())
            || input
                .tool_steps
                .windows(2)
                .any(|w| !w[0].succeeded && w[1].succeeded);

        let tier_rank = verification_tier_rank(reward.verification_tier);
        let qad_priority_weight = if rejection_reasons.is_empty() {
            compute_qad_priority_weight(
                tier_rank,
                reward.composite_reward,
                tool_steps,
                target.max_tool_steps,
                seq_tokens,
                target.max_train_tokens,
                has_recovery_contrast,
                target.effective_bpw,
            )
        } else {
            0.0
        };

        let packing = if !rejection_reasons.is_empty()
            && rejection_reasons
                .iter()
                .any(|r| r.contains("forbidden") || r.contains("ceiling") || r.contains("invalid"))
        {
            "reject_invalid_target"
        } else {
            classify_local_packing_strategy(
                seq_tokens,
                target.max_train_tokens,
                tool_steps,
                target.max_tool_steps,
                max_depth,
                target.max_recursion_depth,
            )
        };

        LocalFinetuneFitVerdict {
            target_class: target.class,
            model_label: target.model_label.clone(),
            fits_target: rejection_reasons.is_empty(),
            estimated_sequence_tokens: seq_tokens,
            estimated_train_vram_gib: est_vram_gib,
            qad_priority_weight,
            recommended_packing: packing.to_string(),
            rejection_reasons,
        }
    }
}

fn estimate_text_tokens_floor(input: &RawTurnInput) -> usize {
    let mut bytes = 0usize;
    if let Some(ref t) = input.trajectory_text {
        if let Some(ref s) = t.user_prompt {
            bytes = bytes.saturating_add(s.len());
        }
        if let Some(ref s) = t.assistant_response {
            bytes = bytes.saturating_add(s.len());
        }
        if let Some(ref s) = t.chosen_recovery {
            bytes = bytes.saturating_add(s.len());
        }
    }
    for s in &input.tool_steps {
        bytes = bytes.saturating_add(s.name.len() + 24);
    }
    bytes / 4
}

fn verification_tier_rank(tier: VerificationTier) -> u8 {
    match tier {
        VerificationTier::E0Unverified => 0,
        VerificationTier::E1ToolConfirmed => 1,
        VerificationTier::E2CommandExitZero => 2,
        VerificationTier::E3CiGateVerified => 3,
        VerificationTier::E4HumanAccepted => 4,
    }
}
