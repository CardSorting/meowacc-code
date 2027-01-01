// [LAYER: INFRASTRUCTURE]
//! Human-in-the-loop dataset & RLM rollout export gate implementing [`IHumanExportGate`].
//! Enforces k-anonymity, anti-collapse ceilings, fail-closed `IEgressFirewall` re-auditing,
//! MoE routing-collapse checks, and HMAC-SHA256 human sign-off.

use crate::domain::attestation_types::HumanExportApproval;
use crate::domain::finetune_types::{DpoPreferencePair, FinetuneDatasetManifest, SftEpisode};
use crate::domain::grpo_types::MoEBalanceReport;
use crate::domain::interfaces::{IEgressFirewall, IHumanExportGate};
use crate::domain::privacy_types::{PrivacyBudgetPolicy, PrivacyTier};
use crate::domain::reward_types::VerificationTier;
use crate::domain::rlm_types::RlmRolloutTree;
use crate::infrastructure::export_verifier::{
    check_cohort_collapse, check_distinct_contributors, compute_approval_mac,
    reject_duplicate_ids, verify_human_approval_signature,
};
use crate::infrastructure::vault_io::{
    append_jsonl_fifo, ensure_private_dir, read_jsonl_records, write_atomic_0600, VaultFileLock,
};
use crate::plumbing::crypto_hash::sha256_hex;
use crate::plumbing::privacy_math::satisfies_k_anonymity;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const DATASET_MANIFEST_SCHEMA_V1: &str = "heav3ns.finetune.manifest/v1";
pub const RLM_DATASET_MANIFEST_SCHEMA_V1: &str = "heav3ns.rlm.manifest/v1";
const REPLAY_LEDGER_MAX_BYTES: u64 = 1024 * 1024;

/// Cryptographic human-oversight export gate preventing unauthorized, replayed, or collapsed release.
pub struct HumanInTheLoopExportGate {
    firewall: Arc<dyn IEgressFirewall>,
    consumed_approvals: Mutex<BTreeSet<String>>,
    replay_ledger_dir: Option<PathBuf>,
}

impl HumanInTheLoopExportGate {
    pub fn new(firewall: Arc<dyn IEgressFirewall>) -> Self {
        Self {
            firewall,
            consumed_approvals: Mutex::new(BTreeSet::new()),
            replay_ledger_dir: None,
        }
    }

    /// Enables cross-process persistent single-use approval replay protection (`consumed_approvals.jsonl`).
    pub fn with_replay_ledger_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.replay_ledger_dir = Some(dir.into());
        self
    }

    /// Consumes an `approval_id` strictly once (in-memory AND optionally on disk under `flock`),
    /// preventing replay attacks where an old signed approval is reused before expiration.
    pub(crate) fn consume_approval_once(&self, approval_id: &str, now_ms: u64) -> Result<(), String> {
        let id = approval_id.trim();
        if id.is_empty() {
            return Err("export blocked: empty approval_id".to_string());
        }
        let mut mem = self
            .consumed_approvals
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if mem.contains(id) {
            return Err(format!("export blocked: replay of already-consumed approval '{id}'"));
        }
        if let Some(ref dir) = self.replay_ledger_dir {
            ensure_private_dir(dir)?;
            let _lock = VaultFileLock::acquire(&dir.join(".approval_replay.lock"))?;
            let ledger = dir.join("consumed_approvals.jsonl");
            let existing: Vec<Value> = read_jsonl_records(&ledger)?;
            if existing
                .iter()
                .any(|v| v.get("approvalId").and_then(Value::as_str) == Some(id))
            {
                mem.insert(id.to_string());
                return Err(format!(
                    "export blocked: persistent replay of already-consumed approval '{id}'"
                ));
            }
            append_jsonl_fifo(
                &ledger,
                &json!({ "approvalId": id, "consumedAtMs": now_ms }),
                REPLAY_LEDGER_MAX_BYTES,
            )?;
        }
        mem.insert(id.to_string());
        Ok(())
    }

    /// Mints a cryptographically signed [`HumanExportApproval`] after human review of a manifest.
    pub fn issue_approval(
        approval_id: &str,
        reviewer_hash: &str,
        manifest: &FinetuneDatasetManifest,
        issued_at_ms: u64,
        expires_at_ms: u64,
        signing_key: &[u8],
    ) -> HumanExportApproval {
        let sig = compute_approval_mac(
            signing_key,
            approval_id,
            reviewer_hash,
            &manifest.content_sha256,
            PrivacyTier::FinetuneRedactedLocal,
            issued_at_ms,
            expires_at_ms,
        );
        HumanExportApproval {
            approval_id: approval_id.to_string(),
            reviewer_hash: reviewer_hash.to_string(),
            approved_manifest_sha256: manifest.content_sha256.clone(),
            approved_tier: PrivacyTier::FinetuneRedactedLocal,
            issued_at_ms,
            expires_at_ms,
            signature_hex: sig,
        }
    }

    /// Builds an attested candidate manifest specifically for frontier RLM rollout trees (`4.0 -> 4.1`),
    /// enforcing k-anonymity, synthetic ceiling, MoE routing-balance check, and full span re-audit.
    pub fn build_rlm_candidate_manifest(
        &self,
        trees: &[RlmRolloutTree],
        moe_report: &MoEBalanceReport,
        budget: &PrivacyBudgetPolicy,
        now_ms: u64,
    ) -> Result<FinetuneDatasetManifest, String> {
        reject_duplicate_ids(trees.iter().map(|t| t.rollout_id.as_str()), "rollout_id")?;
        if !satisfies_k_anonymity(trees.len(), budget.k_anonymity_floor) {
            return Err(format!(
                "RLM export k-anonymity violation: {} < {}",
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
                "RLM export blocked by MoE routing-collapse guard: {}",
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
                "RLM export synthetic ceiling violation: {synthetic_ratio:.3} > {:.3}",
                budget.max_synthetic_ratio
            ));
        }

        let mut min_tier = VerificationTier::E4HumanAccepted;
        for tree in trees {
            if !tree.eligible_for_rlm_training
                || tree.terminal_reward.verification_tier == VerificationTier::E0Unverified
            {
                return Err(format!(
                    "RLM export rejected ineligible or E0 rollout '{}'",
                    tree.rollout_id
                ));
            }
            if tree.terminal_reward.verification_tier < min_tier {
                min_tier = tree.terminal_reward.verification_tier;
            }
            self.audit_serializable(tree, &tree.rollout_id, tree.redactions_applied, now_ms)?;
        }

        let canonical = serde_json::to_vec(&json!({ "rlmTrees": trees }))
            .map_err(|e| format!("failed to serialize RLM rollout bundle: {e}"))?;
        let content_sha256 = sha256_hex(&canonical);
        Ok(FinetuneDatasetManifest {
            schema: RLM_DATASET_MANIFEST_SCHEMA_V1.to_string(),
            manifest_id: format!("rlmmf-{}", &content_sha256[..20]),
            created_at_ms: now_ms,
            episode_count: trees.len(),
            dpo_pair_count: 0,
            k_anonymity_floor: budget.k_anonymity_floor,
            synthetic_ratio: (synthetic_ratio * 10_000.0).round() / 10_000.0,
            min_verification_tier: min_tier,
            content_sha256,
            all_attestations_passed: true,
        })
    }

    /// Atomic, unbypassable end-to-end SFT + DPO export with `0o600` atomic write.
    #[allow(clippy::too_many_arguments)]
    pub fn verify_and_export_jsonl(
        &self,
        episodes: &[SftEpisode],
        pairs: &[DpoPreferencePair],
        approval: &HumanExportApproval,
        signing_key: &[u8],
        budget: &PrivacyBudgetPolicy,
        now_ms: u64,
        out_path: &Path,
    ) -> Result<FinetuneDatasetManifest, String> {
        let manifest = self.build_candidate_manifest(episodes, pairs, budget, now_ms)?;
        self.verify_approval(&manifest, approval, signing_key, budget, now_ms)?;
        self.consume_approval_once(&approval.approval_id, now_ms)?;
        let mut buf = serialize_jsonl_slice(episodes)?;
        buf.push_str(&serialize_jsonl_slice(pairs)?);
        write_atomic_0600(out_path, buf.as_bytes())?;
        Ok(manifest)
    }

    /// Atomic, unbypassable end-to-end RLM rollout tree export with MoE balance + human sign-off.
    #[allow(clippy::too_many_arguments)]
    pub fn verify_and_export_rlm_jsonl(
        &self,
        trees: &[RlmRolloutTree],
        moe_report: &MoEBalanceReport,
        approval: &HumanExportApproval,
        signing_key: &[u8],
        budget: &PrivacyBudgetPolicy,
        now_ms: u64,
        out_path: &Path,
    ) -> Result<FinetuneDatasetManifest, String> {
        let manifest = self.build_rlm_candidate_manifest(trees, moe_report, budget, now_ms)?;
        self.verify_approval(&manifest, approval, signing_key, budget, now_ms)?;
        self.consume_approval_once(&approval.approval_id, now_ms)?;
        let buf = serialize_jsonl_slice(trees)?;
        write_atomic_0600(out_path, buf.as_bytes())?;
        Ok(manifest)
    }

    fn audit_serializable<T: Serialize>(
        &self,
        item: &T,
        id: &str,
        redactions: usize,
        now_ms: u64,
    ) -> Result<(), String> {
        let val = serde_json::to_value(item).unwrap_or(Value::Null);
        let att = self.firewall.verify_and_attest(
            &val,
            PrivacyTier::FinetuneRedactedLocal,
            redactions,
            now_ms,
        );
        if !att.passed {
            return Err(format!(
                "fail-closed export re-audit rejected '{id}' ({} violation(s))",
                att.violations.len()
            ));
        }
        Ok(())
    }
}

impl IHumanExportGate for HumanInTheLoopExportGate {
    fn build_candidate_manifest(
        &self,
        episodes: &[SftEpisode],
        pairs: &[DpoPreferencePair],
        budget: &PrivacyBudgetPolicy,
        now_ms: u64,
    ) -> Result<FinetuneDatasetManifest, String> {
        let synthetic_ratio = check_cohort_collapse(episodes, budget)?;
        let mut min_tier = VerificationTier::E4HumanAccepted;
        for ep in episodes {
            if !ep.eligible_for_training
                || ep.reward.verification_tier == VerificationTier::E0Unverified
            {
                return Err(format!(
                    "export rejected: episode '{}' is not eligible_for_training or is E0 unverified",
                    ep.episode_id
                ));
            }
            if ep.reward.verification_tier < min_tier {
                min_tier = ep.reward.verification_tier;
            }
            self.audit_serializable(ep, &ep.episode_id, ep.redactions_applied, now_ms)?;
        }
        for pair in pairs {
            self.audit_serializable(pair, &pair.pair_id, 0, now_ms)?;
        }

        let canonical = serde_json::to_vec(&json!({ "episodes": episodes, "pairs": pairs }))
            .map_err(|e| format!("failed to serialize dataset bundle: {e}"))?;
        let content_sha256 = sha256_hex(&canonical);
        Ok(FinetuneDatasetManifest {
            schema: DATASET_MANIFEST_SCHEMA_V1.to_string(),
            manifest_id: format!("mf-{}", &content_sha256[..20]),
            created_at_ms: now_ms,
            episode_count: episodes.len(),
            dpo_pair_count: pairs.len(),
            k_anonymity_floor: budget.k_anonymity_floor,
            synthetic_ratio: (synthetic_ratio * 10_000.0).round() / 10_000.0,
            min_verification_tier: min_tier,
            content_sha256,
            all_attestations_passed: true,
        })
    }

    fn verify_approval(
        &self,
        manifest: &FinetuneDatasetManifest,
        approval: &HumanExportApproval,
        signing_key: &[u8],
        budget: &PrivacyBudgetPolicy,
        now_ms: u64,
    ) -> Result<(), String> {
        verify_human_approval_signature(manifest, approval, signing_key, budget, now_ms)
    }
}

fn serialize_jsonl_slice<T: Serialize>(items: &[T]) -> Result<String, String> {
    let mut buf = String::new();
    for item in items {
        let line = serde_json::to_string(item)
            .map_err(|e| format!("failed to serialize export item: {e}"))?;
        buf.push_str(&line);
        buf.push('\n');
    }
    Ok(buf)
}
