// [LAYER: CORE]
//! Tier-3 local-vault-only finetuning extractor implementing [`IFinetuneExtractor`].
//! Extracts scrubbed SFT episodes and verified DPO preference pairs (`chosen` vs `rejected`)
//! grounded in RLVR verification tiers and SimHash / Shannon-entropy diversity signatures.

use crate::domain::finetune_types::{DpoPreferencePair, SftEpisode};
use crate::domain::input_types::RawTurnInput;
use crate::domain::interfaces::{IFinetuneExtractor, IPrivacyScrubber};
use crate::domain::privacy_types::PrivacyBudgetPolicy;
use crate::domain::reward_types::{RlvrRewardVector, VerificationTier};
use crate::plumbing::crypto_hash::{derive_epoch_pseudonym, hmac_sha256, sha256_hex};
use crate::plumbing::privacy_math::{coarsen_timestamp_ms, privacy_epoch_id};
use crate::plumbing::trajectory_math::{
    normalized_sequence_entropy, simhash_64, transition_bigrams,
};

pub const SFT_EPISODE_SCHEMA_V1: &str = "heav3ns.finetune.sft/v1";

/// Tier-3 local finetuning SFT + DPO extractor.
#[derive(Debug, Clone, Default)]
pub struct RedactedFinetuneExtractor;

impl RedactedFinetuneExtractor {
    pub fn new() -> Self {
        Self
    }
}

impl IFinetuneExtractor for RedactedFinetuneExtractor {
    fn extract_finetune(
        &self,
        input: &RawTurnInput,
        reward: &RlvrRewardVector,
        scrubber: &dyn IPrivacyScrubber,
        budget: &PrivacyBudgetPolicy,
        salt: &[u8],
        min_verification: VerificationTier,
    ) -> (SftEpisode, Option<DpoPreferencePair>) {
        let ts = input.timestamp_ms.max(1);
        let epoch_id = privacy_epoch_id(ts, budget.pseudonym_epoch_ms);
        let coarsened_ts = coarsen_timestamp_ms(ts, budget.timestamp_bucket_ms);
        let epoch_pseudonym = derive_epoch_pseudonym("inst", salt, epoch_id, &input.client_install_id);
        let episode_seed = format!(
            "ep:{}:{}:{}:{}",
            input.turn_id.trim(),
            input.frame_index,
            coarsened_ts,
            input.model.trim()
        );
        let episode_id = format!("ep-{}", &sha256_hex(episode_seed.as_bytes())[..24]);
        let salt_seed = if !input.session_id.trim().is_empty() {
            format!("sess:{epoch_id}:{}", input.session_id.trim())
        } else {
            episode_id.clone()
        };
        let episode_salt = hmac_sha256(salt, salt_seed.as_bytes());

        let mut redactions = 0usize;
        let raw_prompt = input
            .trajectory_text
            .as_ref()
            .and_then(|t| t.user_prompt.as_deref())
            .unwrap_or("turn_task_redacted");
        let prompt_scrub = scrubber.scrub_text(raw_prompt, &episode_salt);
        redactions += prompt_scrub.redactions_applied;

        let raw_outcome = input
            .trajectory_text
            .as_ref()
            .and_then(|t| t.assistant_response.as_deref())
            .unwrap_or(&input.outcome);
        let outcome_scrub = scrubber.scrub_text(raw_outcome, &episode_salt);
        redactions += outcome_scrub.redactions_applied;

        let mut action_trace = Vec::with_capacity(input.tool_steps.len());
        let mut step_labels = Vec::with_capacity(input.tool_steps.len());
        for step in input.tool_steps.iter().take(64) {
            let status = if step.denied {
                "denied"
            } else if step.succeeded {
                "ok"
            } else {
                "err"
            };
            let tool_slug = sanitize_slug(&step.name, "tool");
            step_labels.push(format!("{tool_slug}:{status}"));
            let err_note = match &step.raw_error_text {
                Some(raw_err) if !raw_err.trim().is_empty() => {
                    let s = scrubber.scrub_text(raw_err, &episode_salt);
                    redactions += s.redactions_applied;
                    format!(" ({})", truncate_tag_safe(&s.scrubbed_text, 120))
                }
                _ => String::new(),
            };
            action_trace.push(format!("{tool_slug}:{status}{err_note}"));
        }

        let label_refs: Vec<&str> = step_labels.iter().map(String::as_str).collect();
        let trajectory_entropy =
            (normalized_sequence_entropy(&label_refs) * 10_000.0).round() / 10_000.0;
        let bigrams = if step_labels.is_empty() {
            vec![format!(
                "notool:{}:{}",
                sanitize_slug(&input.turn_kind, "interactive"),
                sanitize_slug(&input.outcome, "unknown")
            )]
        } else {
            transition_bigrams(&step_labels)
        };
        let trajectory_simhash = simhash_64(&bigrams);

        let eligible_for_training = reward.verification_tier >= min_verification
            && reward.composite_reward > 0.0
            && !input.cas_rollback_invoked
            && input.privacy_interdictions == 0;

        let dpo_pair = extract_verified_dpo_pair(
            input,
            &episode_id,
            epoch_id,
            &epoch_pseudonym,
            &prompt_scrub.scrubbed_text,
            reward,
            scrubber,
            &episode_salt,
            &mut redactions,
            min_verification,
        );

        let episode = SftEpisode {
            schema: SFT_EPISODE_SCHEMA_V1.to_string(),
            episode_id,
            privacy_epoch_id: epoch_id,
            epoch_pseudonym,
            coarsened_timestamp_ms: coarsened_ts,
            provider: sanitize_slug(&input.provider, "unknown"),
            model: sanitize_slug(&input.model, "unknown"),
            harness_version: sanitize_slug(&input.harness_version, "0.0.0"),
            lineage: input.lineage,
            trajectory_simhash,
            trajectory_entropy,
            sanitized_task_summary: prompt_scrub.scrubbed_text,
            sanitized_action_trace: action_trace,
            sanitized_outcome_summary: outcome_scrub.scrubbed_text,
            reward: reward.clone(),
            redactions_applied: redactions,
            eligible_for_training,
        };

        (episode, dpo_pair)
    }
}

#[allow(clippy::too_many_arguments)]
fn extract_verified_dpo_pair(
    input: &RawTurnInput,
    episode_id: &str,
    privacy_epoch_id: u64,
    epoch_pseudonym: &str,
    prompt_context: &str,
    reward: &RlvrRewardVector,
    scrubber: &dyn IPrivacyScrubber,
    episode_salt: &[u8],
    redactions: &mut usize,
    min_verification: VerificationTier,
) -> Option<DpoPreferencePair> {
    if reward.verification_tier < min_verification || input.privacy_interdictions > 0 {
        return None;
    }
    let traj = input.trajectory_text.as_ref()?;
    let rejected_raw = traj.rejected_attempt.as_deref()?.trim();
    let chosen_raw = traj.chosen_recovery.as_deref()?.trim();
    if rejected_raw.is_empty() || chosen_raw.is_empty() || rejected_raw == chosen_raw {
        return None;
    }
    let rej_scrub = scrubber.scrub_text(rejected_raw, episode_salt);
    let cho_scrub = scrubber.scrub_text(chosen_raw, episode_salt);
    *redactions += rej_scrub.redactions_applied + cho_scrub.redactions_applied;
    // Reject degenerate zero-contrast DPO pairs that collapse to identical text after scrubbing!
    if rej_scrub.scrubbed_text.trim().is_empty()
        || cho_scrub.scrubbed_text.trim().is_empty()
        || rej_scrub.scrubbed_text == cho_scrub.scrubbed_text
    {
        return None;
    }

    let contrast_source = traj
        .contrast_source
        .as_deref()
        .map(|s| sanitize_slug(s, "verified_recovery"))
        .unwrap_or_else(|| "verified_recovery".to_string());
    let pair_id = format!(
        "dpo-{}",
        &sha256_hex(format!("{episode_id}:{contrast_source}").as_bytes())[..20]
    );

    Some(DpoPreferencePair {
        pair_id,
        episode_id: episode_id.to_string(),
        privacy_epoch_id,
        epoch_pseudonym: epoch_pseudonym.to_string(),
        contrast_source,
        prompt_context: prompt_context.to_string(),
        chosen_trace: cho_scrub.scrubbed_text,
        rejected_trace: rej_scrub.scrubbed_text,
        chosen_verification: reward.verification_tier,
        reward_margin: ((reward.verified_outcome_reward + 0.5).clamp(0.1, 1.5) * 10_000.0).round()
            / 10_000.0,
        lineage: input.lineage,
    })
}

fn truncate_tag_safe(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let slice = &s[..end];
    if let Some(open) = slice.rfind('<') {
        if !slice[open..].contains('>') {
            return slice[..open].trim_end();
        }
    }
    slice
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
