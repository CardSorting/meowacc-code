// [LAYER: INFRASTRUCTURE]
//! Human-governed multi-turn `LongHorizonEpisode` & cross-turn DPO recovery exporter producing
//! leak-proof group-split (`horizon_train.jsonl`, `horizon_eval.jsonl`, `horizon_dpo.jsonl`)
//! datasets ONLY after distinct-contributor k-anonymity, CAS contiguity, synthetic ceiling,
//! fail-closed firewall re-audit, and single-use HMAC-SHA256 human approval.

use crate::domain::attestation_types::HumanExportApproval;
use crate::domain::finetune_types::FinetuneDatasetManifest;
use crate::domain::horizon_types::{DatasetSplitKind, LongHorizonEpisode};
use crate::domain::interfaces::{IEgressFirewall, IHumanExportGate};
use crate::domain::privacy_types::{PrivacyBudgetPolicy, PrivacyTier};
use crate::domain::reward_types::VerificationTier;
use crate::infrastructure::export_gate::HumanInTheLoopExportGate;
use crate::infrastructure::export_verifier::{check_distinct_contributors, reject_duplicate_ids};
use crate::infrastructure::grpo_export::assign_group_split;
use crate::infrastructure::vault_io::write_atomic_0600;
use crate::plumbing::crypto_hash::sha256_hex;
use serde_json::{json, Value};
use std::path::Path;

pub const HORIZON_MANIFEST_SCHEMA_V1: &str = "heav3ns.horizon.manifest/v1";

/// Builds a human-reviewable candidate manifest for stitched multi-turn `LongHorizonEpisode`s.
pub fn build_horizon_candidate_manifest(
    horizons: &[LongHorizonEpisode],
    budget: &PrivacyBudgetPolicy,
    firewall: &dyn IEgressFirewall,
    now_ms: u64,
) -> Result<FinetuneDatasetManifest, String> {
    reject_duplicate_ids(horizons.iter().map(|h| h.horizon_id.as_str()), "horizon_id")?;
    if horizons.len() < budget.k_anonymity_floor.max(1) {
        return Err(format!(
            "Long-horizon export k-anonymity violation: {} < {}",
            horizons.len(),
            budget.k_anonymity_floor
        ));
    }
    check_distinct_contributors(
        horizons.iter().map(|h| h.epoch_pseudonym.as_str()),
        budget.k_anonymity_floor,
    )?;
    let synth = horizons
        .iter()
        .filter(|h| h.lineage.is_synthetic_or_autonomous())
        .count();
    let synthetic_ratio = synth as f64 / horizons.len().max(1) as f64;
    if synthetic_ratio > budget.max_synthetic_ratio {
        return Err(format!(
            "Long-horizon export synthetic ceiling violation: {synthetic_ratio:.3} > {:.3}",
            budget.max_synthetic_ratio
        ));
    }

    let mut min_tier = VerificationTier::E4HumanAccepted;
    let mut dpo_count = 0usize;
    for hor in horizons {
        if !hor.eligible_for_horizon_training
            || hor.turn_count < 2
            || !hor.cas_chain_contiguous
            || hor.terminal_reward.verification_tier < VerificationTier::E2CommandExitZero
        {
            return Err(format!(
                "Long-horizon export rejected ineligible or non-contiguous horizon '{}'",
                hor.horizon_id
            ));
        }
        if hor.terminal_reward.verification_tier < min_tier {
            min_tier = hor.terminal_reward.verification_tier;
        }
        dpo_count += hor.synthesized_dpo_pairs.len();
        let val = serde_json::to_value(hor).unwrap_or(Value::Null);
        let att = firewall.verify_and_attest(&val, PrivacyTier::FinetuneRedactedLocal, 0, now_ms);
        if !att.passed {
            return Err(format!(
                "Long-horizon firewall re-audit rejected '{}'",
                hor.horizon_id
            ));
        }
    }

    let canonical = serde_json::to_vec(&json!({ "longHorizons": horizons }))
        .map_err(|e| format!("failed to serialize long-horizon bundle: {e}"))?;
    let content_sha256 = sha256_hex(&canonical);
    Ok(FinetuneDatasetManifest {
        schema: HORIZON_MANIFEST_SCHEMA_V1.to_string(),
        manifest_id: format!("hormf-{}", &content_sha256[..20]),
        created_at_ms: now_ms,
        episode_count: horizons.len(),
        dpo_pair_count: dpo_count,
        k_anonymity_floor: budget.k_anonymity_floor,
        synthetic_ratio: (synthetic_ratio * 10_000.0).round() / 10_000.0,
        min_verification_tier: min_tier,
        content_sha256,
        all_attestations_passed: true,
    })
}

/// Unbypassable, human-approved multi-turn long-horizon exporter writing `horizon_train.jsonl`,
/// `horizon_eval.jsonl`, and extracted cross-turn `horizon_dpo.jsonl`. Returns `(train, eval, dpo)`.
#[allow(clippy::too_many_arguments)]
pub fn verify_and_export_horizon_splits(
    gate: &HumanInTheLoopExportGate,
    horizons: &[LongHorizonEpisode],
    approval: &HumanExportApproval,
    signing_key: &[u8],
    budget: &PrivacyBudgetPolicy,
    holdout_percent: u8,
    firewall: &dyn IEgressFirewall,
    now_ms: u64,
    out_dir: &Path,
) -> Result<(usize, usize, usize), String> {
    let manifest = build_horizon_candidate_manifest(horizons, budget, firewall, now_ms)?;
    gate.verify_approval(&manifest, approval, signing_key, budget, now_ms)?;
    gate.consume_approval_once(&approval.approval_id, now_ms)?;

    let splits = serialize_horizon_splits(horizons, holdout_percent)?;
    write_atomic_0600(&out_dir.join("horizon_train.jsonl"), splits.train_buf.as_bytes())?;
    write_atomic_0600(&out_dir.join("horizon_eval.jsonl"), splits.eval_buf.as_bytes())?;
    write_atomic_0600(&out_dir.join("horizon_dpo.jsonl"), splits.dpo_buf.as_bytes())?;
    Ok((splits.train_n, splits.eval_n, splits.dpo_n))
}

struct HorizonSplitBuffers {
    train_buf: String,
    eval_buf: String,
    dpo_buf: String,
    train_n: usize,
    eval_n: usize,
    dpo_n: usize,
}

fn serialize_horizon_splits(
    horizons: &[LongHorizonEpisode],
    holdout_percent: u8,
) -> Result<HorizonSplitBuffers, String> {
    let mut train_buf = String::new();
    let mut eval_buf = String::new();
    let mut dpo_buf = String::new();
    let mut train_n = 0usize;
    let mut eval_n = 0usize;
    let mut dpo_n = 0usize;

    for hor in horizons {
        let line = serde_json::to_string(hor)
            .map_err(|e| format!("failed to serialize long-horizon episode: {e}"))?;
        match assign_group_split(&hor.task_group_hash, holdout_percent) {
            DatasetSplitKind::Train => {
                train_buf.push_str(&line);
                train_buf.push('\n');
                train_n += 1;
            }
            DatasetSplitKind::HoldoutEval => {
                eval_buf.push_str(&line);
                eval_buf.push('\n');
                eval_n += 1;
            }
        }
        for pair in &hor.synthesized_dpo_pairs {
            let pline = serde_json::to_string(pair)
                .map_err(|e| format!("failed to serialize horizon DPO pair: {e}"))?;
            dpo_buf.push_str(&pline);
            dpo_buf.push('\n');
            dpo_n += 1;
        }
    }
    Ok(HorizonSplitBuffers {
        train_buf,
        eval_buf,
        dpo_buf,
        train_n,
        eval_n,
        dpo_n,
    })
}
