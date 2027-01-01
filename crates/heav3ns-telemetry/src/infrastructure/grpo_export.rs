// [LAYER: INFRASTRUCTURE]
//! Human-governed, leak-proof GRPO trainer export builder producing zero-variance-filtered,
//! group-split (`Train` vs `HoldoutEval` strictly by `task_group_hash`) JSONL datasets.
//! Enforces ALL 5 HumanInTheLoopExportGate invariants (k-anonymity, synthetic ceiling,
//! MoE routing balance, fail-closed firewall re-audit, and HMAC-SHA256 human sign-off).

use crate::domain::attestation_types::HumanExportApproval;
use crate::domain::curriculum_types::CurriculumTag;
use crate::domain::export_types::{GrpoExportSummary, GrpoTrainingRecord};
use crate::domain::finetune_types::FinetuneDatasetManifest;
use crate::domain::grpo_types::MoEBalanceReport;
use crate::domain::horizon_types::DatasetSplitKind;
use crate::domain::interfaces::{IEgressFirewall, IHumanExportGate};
use crate::domain::privacy_types::{PrivacyBudgetPolicy, PrivacyTier};
use crate::domain::reward_types::VerificationTier;
use crate::domain::rlm_types::RlmRolloutTree;
use crate::infrastructure::export_gate::HumanInTheLoopExportGate;
use crate::infrastructure::export_verifier::{check_distinct_contributors, reject_duplicate_ids};
use crate::infrastructure::vault_io::write_atomic_0600;
use crate::plumbing::crypto_hash::{fnv1a_64, sha256_hex};
use crate::plumbing::grpo_math::compute_grpo_advantages;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub const GRPO_TRAINING_RECORD_SCHEMA_V1: &str = "heav3ns.grpo.record/v1";

/// Deterministic, leak-proof train/eval split strictly at the `task_group_hash` boundary.
pub fn assign_group_split(task_group_hash: &str, holdout_percent: u8) -> DatasetSplitKind {
    let pct = u64::from(holdout_percent.min(50));
    if pct == 0 {
        return DatasetSplitKind::Train;
    }
    if fnv1a_64(task_group_hash.as_bytes()) % 100 < pct {
        DatasetSplitKind::HoldoutEval
    } else {
        DatasetSplitKind::Train
    }
}

/// Builds a human-reviewable candidate manifest for a GRPO dataset before writing any files.
/// Unlike SFT (which rejects all failed rollouts), GRPO groups intentionally pair verified
/// winning rollouts (`>= E2`) with failed/rolled-back negative rollouts from the same task group;
/// enforces k-anonymity, MoE balance, synthetic ceiling, and fail-closed firewall re-audit on ALL trees.
pub fn build_grpo_candidate_manifest(
    _gate: &HumanInTheLoopExportGate,
    items: &[(RlmRolloutTree, CurriculumTag)],
    moe_report: &MoEBalanceReport,
    budget: &PrivacyBudgetPolicy,
    firewall: &dyn IEgressFirewall,
    now_ms: u64,
) -> Result<FinetuneDatasetManifest, String> {
    reject_duplicate_ids(items.iter().map(|(t, _)| t.rollout_id.as_str()), "rollout_id")?;
    if items.len() < budget.k_anonymity_floor.max(1) {
        return Err(format!(
            "GRPO export k-anonymity violation: {} < {}",
            items.len(),
            budget.k_anonymity_floor
        ));
    }
    check_distinct_contributors(
        items.iter().map(|(t, _)| t.epoch_pseudonym.as_str()),
        budget.k_anonymity_floor,
    )?;
    if moe_report.routing_collapse_risk {
        return Err(format!(
            "GRPO export blocked by MoE routing-collapse guard: {}",
            moe_report.warnings.join(", ")
        ));
    }
    let synth = items
        .iter()
        .filter(|(t, _)| t.lineage.is_synthetic_or_autonomous())
        .count();
    let synthetic_ratio = synth as f64 / items.len().max(1) as f64;
    if synthetic_ratio > budget.max_synthetic_ratio {
        return Err(format!(
            "GRPO export synthetic ceiling violation: {synthetic_ratio:.3} > {:.3}",
            budget.max_synthetic_ratio
        ));
    }
    let mut best_tier = crate::domain::reward_types::VerificationTier::E0Unverified;
    for (tree, _) in items {
        if tree.terminal_reward.verification_tier > best_tier {
            best_tier = tree.terminal_reward.verification_tier;
        }
        let val = serde_json::to_value(tree).unwrap_or(Value::Null);
        let att = firewall.verify_and_attest(
            &val,
            PrivacyTier::FinetuneRedactedLocal,
            tree.redactions_applied,
            now_ms,
        );
        if !att.passed {
            return Err(format!(
                "GRPO manifest firewall re-audit rejected '{}'",
                tree.rollout_id
            ));
        }
    }
    if best_tier < crate::domain::reward_types::VerificationTier::E2CommandExitZero {
        return Err("GRPO export rejected: cohort contains no verified (>= E2) positive rollouts".to_string());
    }
    let canonical = serde_json::to_vec(&serde_json::json!({ "grpoItems": items }))
        .map_err(|e| format!("failed to serialize GRPO bundle: {e}"))?;
    let content_sha256 = sha256_hex(&canonical);
    Ok(FinetuneDatasetManifest {
        schema: "heav3ns.grpo.manifest/v1".to_string(),
        manifest_id: format!("grpomf-{}", &content_sha256[..20]),
        created_at_ms: now_ms,
        episode_count: items.len(),
        dpo_pair_count: 0,
        k_anonymity_floor: budget.k_anonymity_floor,
        synthetic_ratio: (synthetic_ratio * 10_000.0).round() / 10_000.0,
        min_verification_tier: best_tier,
        content_sha256,
        all_attestations_passed: true,
    })
}

/// Unbypassable, human-approved GRPO dataset exporter: enforces k-anonymity, anti-collapse
/// synthetic ratio, MoE routing balance, air-gap policy, fail-closed firewall re-audit, and
/// cryptographic `HumanExportApproval` before writing `grpo_train.jsonl` + `grpo_eval.jsonl`.
#[allow(clippy::too_many_arguments)]
pub fn verify_and_export_grpo_splits(
    gate: &HumanInTheLoopExportGate,
    items: &[(RlmRolloutTree, CurriculumTag)],
    moe_report: &MoEBalanceReport,
    approval: &HumanExportApproval,
    signing_key: &[u8],
    budget: &PrivacyBudgetPolicy,
    holdout_percent: u8,
    firewall: &dyn IEgressFirewall,
    now_ms: u64,
    out_dir: &Path,
) -> Result<GrpoExportSummary, String> {
    let manifest =
        build_grpo_candidate_manifest(gate, items, moe_report, budget, firewall, now_ms)?;
    gate.verify_approval(&manifest, approval, signing_key, budget, now_ms)?;
    gate.consume_approval_once(&approval.approval_id, now_ms)?;

    let (records, zero_var_dropped, total_groups) =
        assemble_grpo_records(items, holdout_percent, firewall, now_ms)?;
    write_grpo_split_files(&records, zero_var_dropped, total_groups, out_dir)
}

fn assemble_grpo_records(
    items: &[(RlmRolloutTree, CurriculumTag)],
    holdout_percent: u8,
    firewall: &dyn IEgressFirewall,
    now_ms: u64,
) -> Result<(Vec<GrpoTrainingRecord>, usize, usize), String> {
    let mut by_group: BTreeMap<&str, Vec<&(RlmRolloutTree, CurriculumTag)>> = BTreeMap::new();
    for item in items {
        by_group.entry(item.0.task_group_hash.as_str()).or_default().push(item);
    }

    let mut records = Vec::new();
    let mut filtered_groups = 0usize;
    for (group_hash, group_items) in &by_group {
        // Per-group RLVR anti-reward-hacking gate: drop any GRPO group lacking at least one
        // verified (>= E2) positive rollout so unverified E0/E1 noise never gets positive advantage!
        let has_verified_winner = group_items
            .iter()
            .any(|(t, _)| t.terminal_reward.verification_tier >= VerificationTier::E2CommandExitZero);
        if !has_verified_winner {
            filtered_groups += 1;
            continue;
        }
        let rewards: Vec<f64> = group_items
            .iter()
            .map(|(t, _)| t.terminal_reward.composite_reward)
            .collect();
        let (advs, is_zero_var) = compute_grpo_advantages(&rewards);
        if is_zero_var {
            filtered_groups += 1;
            continue;
        }
        let split = assign_group_split(group_hash, holdout_percent);
        for ((tree, tag), adv) in group_items.iter().zip(advs.into_iter()) {
            let rec = GrpoTrainingRecord {
                schema: GRPO_TRAINING_RECORD_SCHEMA_V1.to_string(),
                rollout: tree.clone(),
                curriculum: tag.clone(),
                grpo_advantage: adv,
                split,
            };
            let val = serde_json::to_value(&rec).unwrap_or(Value::Null);
            let att = firewall.verify_and_attest(
                &val,
                PrivacyTier::FinetuneRedactedLocal,
                tree.redactions_applied,
                now_ms,
            );
            if !att.passed {
                return Err(format!(
                    "GRPO export blocked by fail-closed firewall on rollout '{}'",
                    tree.rollout_id
                ));
            }
            records.push(rec);
        }
    }
    Ok((records, filtered_groups, by_group.len()))
}

fn write_grpo_split_files(
    records: &[GrpoTrainingRecord],
    zero_var_dropped: usize,
    total_groups: usize,
    out_dir: &Path,
) -> Result<GrpoExportSummary, String> {
    let mut train_buf = String::new();
    let mut eval_buf = String::new();
    let mut train_n = 0usize;
    let mut eval_n = 0usize;
    let mut depth_sum = 0usize;

    for rec in records {
        let line = serde_json::to_string(rec)
            .map_err(|e| format!("failed to serialize GRPO record: {e}"))?;
        depth_sum += rec.rollout.max_recursion_depth;
        match rec.split {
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
    }

    write_atomic_0600(&out_dir.join("grpo_train.jsonl"), train_buf.as_bytes())?;
    write_atomic_0600(&out_dir.join("grpo_eval.jsonl"), eval_buf.as_bytes())?;

    let mut all_bytes = train_buf.into_bytes();
    all_bytes.extend_from_slice(eval_buf.as_bytes());
    let total = records.len();
    let mean_depth = if total == 0 {
        0.0
    } else {
        ((depth_sum as f64 / total as f64) * 10_000.0).round() / 10_000.0
    };

    Ok(GrpoExportSummary {
        total_records: total,
        train_records: train_n,
        holdout_eval_records: eval_n,
        zero_variance_groups_dropped: zero_var_dropped,
        unique_task_groups: total_groups.saturating_sub(zero_var_dropped),
        mean_recursion_depth: mean_depth,
        content_sha256: sha256_hex(&all_bytes),
    })
}
