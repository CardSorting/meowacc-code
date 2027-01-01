// [LAYER: INFRASTRUCTURE]
//! Cryptographic human-approval MAC verification & cohort anti-collapse validation helpers
//! shared by [`crate::infrastructure::export_gate::HumanInTheLoopExportGate`].

use crate::domain::attestation_types::HumanExportApproval;
use crate::domain::finetune_types::{FinetuneDatasetManifest, SftEpisode};
use crate::domain::privacy_types::{PrivacyBudgetPolicy, PrivacyTier};
use crate::plumbing::crypto_hash::{constant_time_eq, hmac_sha256_hex};
use crate::plumbing::entropy_salt::is_strong_pseudonym_salt;
use crate::plumbing::pii_detectors::find_pii_matches;
use crate::plumbing::privacy_math::satisfies_k_anonymity;
use crate::plumbing::secret_detectors::find_secret_matches;
use crate::plumbing::trajectory_math::hamming_distance_64;
use std::collections::BTreeSet;

const MAX_CLOCK_SKEW_MS: u64 = 60_000;

pub(crate) fn compute_approval_mac(
    signing_key: &[u8],
    approval_id: &str,
    reviewer_hash: &str,
    manifest_sha256: &str,
    tier: PrivacyTier,
    issued_at_ms: u64,
    expires_at_ms: u64,
) -> String {
    let payload = format!(
        "heav3ns.export_approval.v2:{approval_id}:{reviewer_hash}:{manifest_sha256}:{}:{issued_at_ms}:{expires_at_ms}",
        tier.as_slug()
    );
    hmac_sha256_hex(signing_key, payload.as_bytes())
}

/// Enforces true distinct-contributor k-anonymity: blocks single-user Sybil cohorts where
/// fewer than `k_floor` distinct `epoch_pseudonym`s generated all episodes.
pub(crate) fn check_distinct_contributors<'a>(
    pseudonyms: impl Iterator<Item = &'a str>,
    k_floor: usize,
) -> Result<usize, String> {
    let distinct: BTreeSet<&str> = pseudonyms
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let required = k_floor.max(1);
    if distinct.len() < required {
        return Err(format!(
            "distinct-contributor k-anonymity violation: {} unique pseudonym(s) < required floor {required}",
            distinct.len()
        ));
    }
    Ok(distinct.len())
}

/// Rejects duplicate episode/rollout/horizon IDs within an export batch so duplicate records
/// can NEVER inflate cohort counts or distort GRPO mean/std group advantages.
pub(crate) fn reject_duplicate_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    label: &str,
) -> Result<(), String> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for id in ids {
        let trimmed = id.trim();
        if trimmed.is_empty() || !seen.insert(trimmed) {
            return Err(format!(
                "export rejected: duplicate or empty {label} '{trimmed}' in cohort"
            ));
        }
    }
    Ok(())
}

pub(crate) fn check_cohort_collapse(
    episodes: &[SftEpisode],
    budget: &PrivacyBudgetPolicy,
) -> Result<f64, String> {
    reject_duplicate_ids(episodes.iter().map(|e| e.episode_id.as_str()), "episode_id")?;
    if !satisfies_k_anonymity(episodes.len(), budget.k_anonymity_floor) {
        return Err(format!(
            "k-anonymity floor violation: cohort size {} < required floor {}",
            episodes.len(),
            budget.k_anonymity_floor
        ));
    }
    check_distinct_contributors(
        episodes.iter().map(|e| e.epoch_pseudonym.as_str()),
        budget.k_anonymity_floor,
    )?;
    let synth = episodes
        .iter()
        .filter(|e| e.lineage.is_synthetic_or_autonomous())
        .count();
    let ratio = synth as f64 / episodes.len().max(1) as f64;
    if ratio > budget.max_synthetic_ratio {
        return Err(format!(
            "anti-collapse synthetic ceiling violation: ratio {ratio:.3} > max {:.3}",
            budget.max_synthetic_ratio
        ));
    }
    if episodes.len() >= 10 {
        let near_dups = (1..episodes.len())
            .filter(|&i| {
                let sh = episodes[i].trajectory_simhash;
                episodes[..i]
                    .iter()
                    .any(|prev| hamming_distance_64(prev.trajectory_simhash, sh) <= 4)
            })
            .count();
        let dup_rate = near_dups as f64 / episodes.len() as f64;
        if dup_rate > 0.45 {
            return Err(format!(
                "anti-collapse near-duplicate violation: duplicate rate {dup_rate:.3} > 0.450"
            ));
        }
    }
    Ok(ratio)
}

pub(crate) fn verify_human_approval_signature(
    manifest: &FinetuneDatasetManifest,
    approval: &HumanExportApproval,
    signing_key: &[u8],
    budget: &PrivacyBudgetPolicy,
    now_ms: u64,
) -> Result<(), String> {
    if !is_strong_pseudonym_salt(signing_key) {
        return Err(
            "export blocked: signing key must be >= 16 bytes with non-degenerate entropy"
                .to_string(),
        );
    }
    if budget.local_only_airgap {
        return Err("export blocked: local_only_airgap policy is active".to_string());
    }
    if !manifest.all_attestations_passed {
        return Err("export blocked: manifest failed privacy re-attestation".to_string());
    }
    if !satisfies_k_anonymity(manifest.episode_count, budget.k_anonymity_floor) {
        return Err("export blocked: manifest violates k-anonymity cohort floor".to_string());
    }
    if manifest.synthetic_ratio > budget.max_synthetic_ratio {
        return Err("export blocked: manifest exceeds anti-collapse synthetic ratio ceiling".to_string());
    }
    validate_approval_fields(approval, manifest, now_ms)?;

    let expected = compute_approval_mac(
        signing_key,
        &approval.approval_id,
        &approval.reviewer_hash,
        &approval.approved_manifest_sha256,
        approval.approved_tier,
        approval.issued_at_ms,
        approval.expires_at_ms,
    );
    if !constant_time_eq(expected.as_bytes(), approval.signature_hex.as_bytes()) {
        return Err("export blocked: invalid human approval HMAC-SHA256 signature".to_string());
    }
    Ok(())
}

fn validate_approval_fields(
    approval: &HumanExportApproval,
    manifest: &FinetuneDatasetManifest,
    now_ms: u64,
) -> Result<(), String> {
    let bad_reviewer = approval.reviewer_hash.trim().is_empty()
        || !find_pii_matches(&approval.reviewer_hash).is_empty()
        || !find_secret_matches(&approval.reviewer_hash).is_empty();
    if bad_reviewer {
        return Err("export blocked: reviewer_hash must be non-empty and free of PII/secrets".to_string());
    }
    if approval.approved_tier != PrivacyTier::FinetuneRedactedLocal {
        return Err("export blocked: approval tier does not authorize finetune dataset export".to_string());
    }
    if approval.issued_at_ms >= approval.expires_at_ms {
        return Err("export blocked: approval issued_at_ms >= expires_at_ms".to_string());
    }
    if approval.issued_at_ms > now_ms.saturating_add(MAX_CLOCK_SKEW_MS) {
        return Err("export blocked: approval timestamp is in the future".to_string());
    }
    if now_ms >= approval.expires_at_ms {
        return Err("export blocked: human export approval has expired".to_string());
    }
    if !constant_time_eq(
        manifest.content_sha256.as_bytes(),
        approval.approved_manifest_sha256.as_bytes(),
    ) {
        return Err("export blocked: approval manifest SHA-256 mismatch".to_string());
    }
    Ok(())
}
