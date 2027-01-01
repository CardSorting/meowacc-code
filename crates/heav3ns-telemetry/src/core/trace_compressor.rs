// [LAYER: CORE]
//! Active signal-preserving trace distiller implementing [`ITraceCompressor`].
//! Compresses scrubbed Tier-3 SFT episodes and DPO pairs into ultra-dense training specimens
//! for `NanoEdge05BTo3B` (`1.58 bpw`), `EdgeCompact3BTo9B`, and sub-3bpw QAD local targets
//! while preserving recovery pivots, redaction tags, and contrastive DPO integrity.

use crate::domain::finetune_types::{DpoPreferencePair, SftEpisode};
use crate::domain::interfaces::ITraceCompressor;
use crate::domain::local_model_types::{
    LocalFinetuneFitVerdict, LocalModelTargetSpec, TraceCompressionReceipt,
};
use crate::plumbing::text_compaction::compact_middle_out_tag_safe;
use crate::plumbing::trace_compression::{
    compute_compression_ratio, fold_action_trace_preserving_pivots,
};

/// Stateless active trace compressor for ultra-compact & sub-3bpw local fine-tuning targets.
#[derive(Debug, Clone, Default)]
pub struct CompactTraceDistiller;

impl CompactTraceDistiller {
    pub fn new() -> Self {
        Self
    }
}

impl ITraceCompressor for CompactTraceDistiller {
    fn compress_for_target(
        &self,
        episode: &mut SftEpisode,
        dpo_pair: &mut Option<DpoPreferencePair>,
        fit: &LocalFinetuneFitVerdict,
        target: &LocalModelTargetSpec,
    ) -> TraceCompressionReceipt {
        let orig_bytes = measure_episode_bytes(episode);
        let steps_before = episode.sanitized_action_trace.len();

        if !target.enable_trace_compression
            || target.validate_local_ceiling().is_err()
            || fit.recommended_packing == "reject_invalid_target"
        {
            return TraceCompressionReceipt {
                applied: false,
                original_bytes: orig_bytes,
                compressed_bytes: orig_bytes,
                compression_ratio: 1.0,
                steps_before,
                steps_after: steps_before,
                duplicate_steps_folded: 0,
                recovery_pivots_preserved: 0,
                estimated_tokens_after: fit.estimated_sequence_tokens,
                salvaged_for_target: false,
            };
        }

        let needs_compression = !fit.fits_target
            || orig_bytes > target.max_episode_bytes
            || steps_before > target.max_tool_steps
            || has_adjacent_duplicate_steps(&episode.sanitized_action_trace);

        if !needs_compression {
            return TraceCompressionReceipt {
                applied: false,
                original_bytes: orig_bytes,
                compressed_bytes: orig_bytes,
                compression_ratio: 1.0,
                steps_before,
                steps_after: steps_before,
                duplicate_steps_folded: 0,
                recovery_pivots_preserved: 0,
                estimated_tokens_after: fit.estimated_sequence_tokens,
                salvaged_for_target: false,
            };
        }

        // 1. Fold repetitive tool steps while strictly preserving error -> recovery pivots.
        let (folded_steps, dup_folded, pivots) = fold_action_trace_preserving_pivots(
            &episode.sanitized_action_trace,
            target.max_tool_steps,
        );
        episode.sanitized_action_trace = folded_steps;

        // 2. Compact prompt & outcome text middle-out within the target byte budget.
        let byte_cap = target.max_episode_bytes.max(512);
        let prompt_cap = (byte_cap * 45) / 100;
        let outcome_cap = (byte_cap * 35) / 100;
        episode.sanitized_task_summary =
            compact_middle_out_tag_safe(&episode.sanitized_task_summary, prompt_cap);
        episode.sanitized_outcome_summary =
            compact_middle_out_tag_safe(&episode.sanitized_outcome_summary, outcome_cap);

        // 3. Compact DPO pair if present, dropping it fail-closed if contrast collapses.
        if let Some(pair) = dpo_pair.as_mut() {
            let dpo_cap = (byte_cap * 40) / 100;
            pair.prompt_context = compact_middle_out_tag_safe(&pair.prompt_context, prompt_cap);
            pair.chosen_trace = compact_middle_out_tag_safe(&pair.chosen_trace, dpo_cap);
            pair.rejected_trace = compact_middle_out_tag_safe(&pair.rejected_trace, dpo_cap);
            if pair.chosen_trace.trim().is_empty()
                || pair.rejected_trace.trim().is_empty()
                || pair.chosen_trace == pair.rejected_trace
            {
                *dpo_pair = None;
            }
        }

        let comp_bytes = measure_episode_bytes(episode);
        let steps_after = episode.sanitized_action_trace.len();
        let ratio = compute_compression_ratio(orig_bytes, comp_bytes);
        let est_tokens_after = ((comp_bytes / 4).max(1)).min(fit.estimated_sequence_tokens.max(1));

        // Salvage ONLY when the original failure was strictly sequence/step overflow (NOT invalid
        // target, NOT VRAM overflow, NOT recursion-depth overflow) and compressed specimen fits!
        let only_recoverable_overflow = !fit.fits_target
            && !fit.rejection_reasons.is_empty()
            && fit.rejection_reasons.iter().all(|r| {
                r.starts_with("sequence_tokens_exceed_local_target:")
                    || r.starts_with("tool_steps_exceed_local_target:")
            });
        let salvaged = only_recoverable_overflow
            && est_tokens_after <= target.max_train_tokens
            && steps_after <= target.max_tool_steps
            && comp_bytes <= byte_cap.saturating_mul(2);

        TraceCompressionReceipt {
            applied: true,
            original_bytes: orig_bytes,
            compressed_bytes: comp_bytes,
            compression_ratio: ratio,
            steps_before,
            steps_after,
            duplicate_steps_folded: dup_folded,
            recovery_pivots_preserved: pivots,
            estimated_tokens_after: est_tokens_after,
            salvaged_for_target: salvaged,
        }
    }
}

fn measure_episode_bytes(ep: &SftEpisode) -> usize {
    let trace_bytes: usize = ep.sanitized_action_trace.iter().map(|s| s.len() + 2).sum();
    ep.sanitized_task_summary
        .len()
        .saturating_add(ep.sanitized_outcome_summary.len())
        .saturating_add(trace_bytes)
}

fn has_adjacent_duplicate_steps(steps: &[String]) -> bool {
    steps.windows(2).any(|w| w[0] == w[1])
}
