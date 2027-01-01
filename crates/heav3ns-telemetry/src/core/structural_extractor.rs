// [LAYER: CORE]
//! Tier-1 `heav3ns.telemetry/v3` strict structural extractor implementing [`IStructuralExtractor`].
//! Emits epoch-rotated unlinkable pseudonyms, coarsened timestamps, optional Laplace DP
//! perturbation on counts, RLVR reward scalars, and RSI governance metrics — zero raw PII.

use crate::domain::input_types::RawTurnInput;
use crate::domain::interfaces::IStructuralExtractor;
use crate::domain::privacy_types::PrivacyBudgetPolicy;
use crate::domain::reward_types::{GovernanceMetrics, RlvrRewardVector};
use crate::plumbing::crypto_hash::{derive_epoch_pseudonym, sha256_hex};
use crate::plumbing::privacy_math::{
    apply_laplace_dp_u64, coarsen_timestamp_ms, privacy_epoch_id, quantize_u64,
};
use serde_json::{json, Value};

pub const STRUCTURAL_SCHEMA_V3: &str = "heav3ns.telemetry/v3";
const MAX_DP_CLIP_FILES: u64 = 64;
const MAX_DP_CLIP_LINES: u64 = 2_000;
const DP_COUNT_FIELDS: f64 = 3.0;

/// Tier-1 strict zero-PII structural telemetry extractor.
#[derive(Debug, Clone, Default)]
pub struct StrictStructuralExtractor;

impl StrictStructuralExtractor {
    pub fn new() -> Self {
        Self
    }
}

impl IStructuralExtractor for StrictStructuralExtractor {
    fn extract_structural(
        &self,
        input: &RawTurnInput,
        reward: &RlvrRewardVector,
        governance: &GovernanceMetrics,
        budget: &PrivacyBudgetPolicy,
        salt: &[u8],
    ) -> Value {
        let ts = input.timestamp_ms.max(1);
        let epoch_id = privacy_epoch_id(ts, budget.pseudonym_epoch_ms);
        let coarsened_ts = coarsen_timestamp_ms(ts, budget.timestamp_bucket_ms);
        let install_pseudo =
            derive_epoch_pseudonym("inst", salt, epoch_id, &input.client_install_id);
        let session_pseudo = derive_epoch_pseudonym("sess", salt, epoch_id, &input.session_id);
        let event_seed = format!(
            "{}:{}:{}:{}:{}",
            input.turn_id.trim(),
            input.frame_index,
            coarsened_ts,
            input.provider.trim(),
            input.model.trim()
        );
        let event_id = format!("hm3-{}", &sha256_hex(event_seed.as_bytes())[..24]);

        let lines_added = release_count(
            (input.lines_added as u64).min(MAX_DP_CLIP_LINES),
            budget,
            salt,
            &event_id,
            "la",
        );
        let lines_removed = release_count(
            (input.lines_removed as u64).min(MAX_DP_CLIP_LINES),
            budget,
            salt,
            &event_id,
            "lr",
        );
        let files_changed = release_count(
            (input.files_changed_count as u64).min(MAX_DP_CLIP_FILES),
            budget,
            salt,
            &event_id,
            "fc",
        );

        json!({
            "schema": STRUCTURAL_SCHEMA_V3,
            "privacyTier": "strict_structural",
            "eventId": event_id,
            "coarsenedTimestampMs": coarsened_ts,
            "privacyEpochId": epoch_id,
            "installPseudonym": install_pseudo,
            "sessionPseudonym": session_pseudo,
            "provider": sanitize_slug(&input.provider, "unknown"),
            "model": sanitize_slug(&input.model, "unknown"),
            "harness": sanitize_slug(&input.harness, "heav3ns-code"),
            "harnessVersion": sanitize_slug(&input.harness_version, "0.0.0"),
            "turnKind": sanitize_slug(&input.turn_kind, "interactive"),
            "lineage": input.lineage.as_slug(),
            "execution": {
                "outcome": sanitize_slug(&input.outcome, "failed"),
                "durationMsQuantized": quantize_u64(input.duration_ms, 50),
                "llmRounds": input.llm_rounds,
                "llmWaitMsQuantized": quantize_u64(input.llm_wait_ms, 50),
                "toolExecMsQuantized": quantize_u64(input.tool_exec_ms, 25),
                "ttftMsQuantized": input.ttft_ms.map(|t| quantize_u64(t, 25)),
                "loopBreakerTriggered": input.loop_breaker_triggered,
                "compactionTriggered": input.compaction_triggered,
                "prefixStatus": sanitize_slug(&input.prefix_status, "unknown"),
            },
            "tokens": {
                "promptTokensQuantized": quantize_u64(input.prompt_tokens, 64),
                "cachedPromptTokensQuantized": quantize_u64(
                    input.cached_prompt_tokens.min(input.prompt_tokens),
                    64
                ),
                "completionTokensQuantized": quantize_u64(input.completion_tokens, 16),
                "reasoningTokensQuantized": quantize_u64(input.reasoning_tokens, 16),
                "tokensExact": input.tokens_exact,
            },
            "changes": {
                "filesChanged": files_changed,
                "linesAdded": lines_added,
                "linesRemoved": lines_removed,
                "dpEpsilonApplied": budget.dp_epsilon,
            },
            "rlvr": reward,
            "governance": governance,
        })
    }
}

fn release_count(
    raw: u64,
    budget: &PrivacyBudgetPolicy,
    salt: &[u8],
    event_id: &str,
    field: &str,
) -> u64 {
    match budget.dp_epsilon {
        Some(eps) if eps > 0.0 => {
            // Exact Sequential Composition: split total turn epsilon across the 3 independent
            // Laplace count mechanisms (`eps/3 + eps/3 + eps/3 <= eps`) so budget is never overspent!
            let eps_each = eps / DP_COUNT_FIELDS;
            let nonce = format!("{event_id}:{field}");
            apply_laplace_dp_u64(raw, 1.0, eps_each, salt, &nonce)
        }
        _ => quantize_u64(raw, 2),
    }
}

fn sanitize_slug(raw: &str, fallback: &str) -> String {
    let s: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(64)
        .collect();
    if s.is_empty() {
        fallback.to_string()
    } else {
        s
    }
}
