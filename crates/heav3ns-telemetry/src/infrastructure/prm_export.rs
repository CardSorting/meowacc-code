// [LAYER: INFRASTRUCTURE]
//! Human-governed contrastive Process Reward Model (PRM) step-level dataset exporter converting
//! verified winning AND failed/backtracked `RlmRolloutTree`s into firewall-audited, group-split
//! (`prm_train.jsonl` + `prm_eval.jsonl`) corpora ONLY after passing all `HumanInTheLoopExportGate`
//! checks (distinct-contributor k-anonymity, MoE balance, synthetic ceiling, firewall re-audit,
//! and single-use HMAC-SHA256 human sign-off).

use crate::domain::attestation_types::HumanExportApproval;
use crate::domain::audit_prm_types::PrmStepRecord;
use crate::domain::finetune_types::FinetuneDatasetManifest;
use crate::domain::grpo_types::MoEBalanceReport;
use crate::domain::horizon_types::DatasetSplitKind;
use crate::domain::interfaces::{IEgressFirewall, IHumanExportGate};
use crate::domain::privacy_types::{PrivacyBudgetPolicy, PrivacyTier};
use crate::domain::reward_types::VerificationTier;
use crate::domain::rlm_types::RlmRolloutTree;
use crate::infrastructure::export_gate::HumanInTheLoopExportGate;
use crate::infrastructure::export_verifier::{check_distinct_contributors, reject_duplicate_ids};
use crate::infrastructure::grpo_export::assign_group_split;
use crate::infrastructure::vault_io::write_atomic_0600;
use crate::plumbing::crypto_hash::sha256_hex;
use serde_json::{json, Value};
use std::path::Path;

pub const PRM_STEP_SCHEMA_V1: &str = "heav3ns.prm.step/v1";
pub const PRM_MANIFEST_SCHEMA_V1: &str = "heav3ns.prm.manifest/v1";

/// Builds a human-reviewable candidate manifest for contrastive PRM step-level supervision.
/// Unlike SFT (which rejects failed trees), a frontier PRM learns step-level error localization
/// by contrasting verified (`>= E2`) winning spans with failed/backtracked negative spans, while
/// still requiring distinct-contributor k-anonymity, MoE balance, synthetic ceiling, at least one
/// `>= E2` verified tree in the cohort, and fail-closed firewall re-audit on EVERY tree.
pub fn build_prm_candidate_manifest(
    trees: &[RlmRolloutTree],
    moe_report: &MoEBalanceReport,
    budget: &PrivacyBudgetPolicy,
    firewall: &dyn IEgressFirewall,
    now_ms: u64,
) -> Result<FinetuneDatasetManifest, String> {
    reject_duplicate_ids(trees.iter().map(|t| t.rollout_id.as_str()), "rollout_id")?;
    if trees.len() < budget.k_anonymity_floor.max(1) {
        return Err(format!(
            "PRM export k-anonymity violation: {} < {}",
            trees.len(),
            budget.k_anonymity_floor
        ));
    }
    check_distinct_contributors(
        trees.iter().map(|t| t.epoch_pseudonym.as_str()),
        budget.k_anonymity_floor,
    )?;
    if moe_report.routing_collapse_risk {
        return Err(format!(
            "PRM export blocked by MoE routing-collapse guard: {}",
            moe_report.warnings.join(", ")
        ));
    }
    let synth = trees
        .iter()
        .filter(|t| t.lineage.is_synthetic_or_autonomous())
        .count();
    let synthetic_ratio = synth as f64 / trees.len().max(1) as f64;
    if synthetic_ratio > budget.max_synthetic_ratio {
        return Err(format!(
            "PRM export synthetic ceiling violation: {synthetic_ratio:.3} > {:.3}",
            budget.max_synthetic_ratio
        ));
    }
    let mut best_tier = VerificationTier::E0Unverified;
    for tree in trees {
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
                "PRM manifest firewall re-audit rejected '{}'",
                tree.rollout_id
            ));
        }
    }
    if best_tier < VerificationTier::E2CommandExitZero {
        return Err(
            "PRM export rejected: cohort contains no verified (>= E2) positive rollouts"
                .to_string(),
        );
    }
    let canonical = serde_json::to_vec(&json!({ "prmTrees": trees }))
        .map_err(|e| format!("failed to serialize PRM bundle: {e}"))?;
    let content_sha256 = sha256_hex(&canonical);
    Ok(FinetuneDatasetManifest {
        schema: PRM_MANIFEST_SCHEMA_V1.to_string(),
        manifest_id: format!("prmmf-{}", &content_sha256[..20]),
        created_at_ms: now_ms,
        episode_count: trees.len(),
        dpo_pair_count: 0,
        k_anonymity_floor: budget.k_anonymity_floor,
        synthetic_ratio: (synthetic_ratio * 10_000.0).round() / 10_000.0,
        min_verification_tier: best_tier,
        content_sha256,
        all_attestations_passed: true,
    })
}

/// Unbypassable, human-approved step-level PRM exporter enforcing distinct-contributor k-anonymity,
/// synthetic ceiling, MoE routing balance, air-gap policy, fail-closed firewall re-audit, and
/// single-use HMAC-SHA256 human sign-off. Returns `(train_steps, eval_steps)`.
#[allow(clippy::too_many_arguments)]
pub fn verify_and_export_prm_splits(
    gate: &HumanInTheLoopExportGate,
    trees: &[RlmRolloutTree],
    moe_report: &MoEBalanceReport,
    approval: &HumanExportApproval,
    signing_key: &[u8],
    budget: &PrivacyBudgetPolicy,
    holdout_percent: u8,
    firewall: &dyn IEgressFirewall,
    now_ms: u64,
    out_dir: &Path,
) -> Result<(usize, usize), String> {
    let manifest = build_prm_candidate_manifest(trees, moe_report, budget, firewall, now_ms)?;
    gate.verify_approval(&manifest, approval, signing_key, budget, now_ms)?;
    gate.consume_approval_once(&approval.approval_id, now_ms)?;

    let (train_buf, eval_buf, train_n, eval_n) =
        collect_prm_records(trees, holdout_percent, firewall, now_ms)?;
    write_atomic_0600(&out_dir.join("prm_train.jsonl"), train_buf.as_bytes())?;
    write_atomic_0600(&out_dir.join("prm_eval.jsonl"), eval_buf.as_bytes())?;
    Ok((train_n, eval_n))
}

fn collect_prm_records(
    trees: &[RlmRolloutTree],
    holdout_percent: u8,
    firewall: &dyn IEgressFirewall,
    now_ms: u64,
) -> Result<(String, String, usize, usize), String> {
    let mut train_buf = String::new();
    let mut eval_buf = String::new();
    let mut train_n = 0usize;
    let mut eval_n = 0usize;

    for tree in trees {
        let split = assign_group_split(&tree.task_group_hash, holdout_percent);
        for span in &tree.spans {
            let rec = PrmStepRecord {
                schema: PRM_STEP_SCHEMA_V1.to_string(),
                rollout_id: tree.rollout_id.clone(),
                task_group_hash: tree.task_group_hash.clone(),
                span_id: span.span_id.clone(),
                depth: span.depth,
                delegation_kind: span.delegation_kind,
                agent_role: span.agent_role.clone(),
                context_compression_ratio: span.context_compression_ratio,
                sanitized_goal: span.sanitized_goal.clone(),
                sanitized_distilled_return: span.sanitized_distilled_return.clone(),
                step_process_reward: span.assigned_credit,
                terminal_verified: tree.eligible_for_rlm_training,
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
                    "PRM export blocked by fail-closed firewall on '{}:{}'",
                    tree.rollout_id, span.span_id
                ));
            }
            let line = serde_json::to_string(&rec)
                .map_err(|e| format!("failed to serialize PRM step record: {e}"))?;
            match split {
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
    }
    Ok((train_buf, eval_buf, train_n, eval_n))
}
