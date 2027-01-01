// [LAYER: DOMAIN]
//! Local-vault-only redacted SFT episode, DPO preference pair, and signed dataset manifest
//! schemas for privacy-preserving model finetuning (0% I/O).

use crate::domain::lineage_types::LineageOrigin;
use crate::domain::reward_types::{RlvrRewardVector, VerificationTier};
use serde::{Deserialize, Serialize};

/// Privacy-scrubbed Supervised Fine-Tuning (SFT) / RLVR trajectory episode stored ONLY in local vault.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SftEpisode {
    pub schema: String,
    pub episode_id: String,
    pub privacy_epoch_id: u64,
    pub epoch_pseudonym: String,
    pub coarsened_timestamp_ms: u64,
    pub provider: String,
    pub model: String,
    pub harness_version: String,
    pub lineage: LineageOrigin,
    pub trajectory_simhash: u64,
    pub trajectory_entropy: f64,
    pub sanitized_task_summary: String,
    pub sanitized_action_trace: Vec<String>,
    pub sanitized_outcome_summary: String,
    pub reward: RlvrRewardVector,
    pub redactions_applied: usize,
    pub eligible_for_training: bool,
}

/// Direct Preference Optimization (DPO) / contrastive pair extracted strictly from verified
/// runtime failure-to-recovery, CAS-rollback, or approval-revision contrasts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DpoPreferencePair {
    pub pair_id: String,
    pub episode_id: String,
    pub privacy_epoch_id: u64,
    pub epoch_pseudonym: String,
    pub contrast_source: String,
    pub prompt_context: String,
    pub chosen_trace: String,
    pub rejected_trace: String,
    pub chosen_verification: VerificationTier,
    pub reward_margin: f64,
    pub lineage: LineageOrigin,
}

/// Cryptographically verifiable manifest for a local finetuning dataset export candidate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinetuneDatasetManifest {
    pub schema: String,
    pub manifest_id: String,
    pub created_at_ms: u64,
    pub episode_count: usize,
    pub dpo_pair_count: usize,
    pub k_anonymity_floor: usize,
    pub synthetic_ratio: f64,
    pub min_verification_tier: VerificationTier,
    pub content_sha256: String,
    pub all_attestations_passed: bool,
}
