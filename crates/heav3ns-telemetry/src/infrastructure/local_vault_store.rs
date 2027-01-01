// [LAYER: INFRASTRUCTURE]
//! Crash-safe local-first telemetry, RLM rollout tree, long-horizon episode, and Right-to-Erasure
//! vault implementing [`ITelemetryVaultStore`]. Uses explicit `privacyEpochId` and `epochPseudonym`
//! matching (zero hardcoded 24h epoch assumptions!).

use crate::domain::audit_prm_types::AuditChainVerification;
use crate::domain::budget_types::ErasureTombstone;
use crate::domain::factory_types::ProcessedTurnTelemetry;
use crate::domain::finetune_types::{DpoPreferencePair, SftEpisode};
use crate::domain::horizon_types::LongHorizonEpisode;
use crate::domain::interfaces::ITelemetryVaultStore;
use crate::domain::rlm_types::RlmRolloutTree;
use crate::infrastructure::audit_chain::{append_audit_chain_entry, verify_audit_chain_file};
use crate::infrastructure::vault_io::{
    append_jsonl_fifo, ensure_private_dir, write_atomic_0600, VaultFileLock,
};
use crate::infrastructure::vault_segments::{purge_segmented_jsonl, read_segmented_jsonl};
use crate::plumbing::crypto_hash::sha256_hex;
use crate::plumbing::entropy_salt::{generate_ephemeral_salt_32, is_strong_pseudonym_salt};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const DEFAULT_MAX_STREAM_BYTES: u64 = 8 * 1024 * 1024;
const ALL_STREAMS: &[&str] = &[
    "structural.jsonl",
    "harness.jsonl",
    "sft_episodes.jsonl",
    "dpo_pairs.jsonl",
    "rlm_trees.jsonl",
    "long_horizons.jsonl",
    "quarantine.jsonl",
];

/// Crash-safe local-first telemetry & RLM rollout vault with epoch & pseudonym Right-to-Erasure.
#[derive(Debug, Clone)]
pub struct LocalTelemetryVaultStore {
    root_dir: PathBuf,
    max_stream_bytes: u64,
}

impl LocalTelemetryVaultStore {
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
            max_stream_bytes: DEFAULT_MAX_STREAM_BYTES,
        }
    }

    pub fn with_max_stream_bytes(mut self, max_bytes: u64) -> Self {
        self.max_stream_bytes = max_bytes.max(4096);
        self
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    fn lock(&self) -> Result<VaultFileLock, String> {
        ensure_private_dir(&self.root_dir)?;
        VaultFileLock::acquire(&self.root_dir.join(".vault.lock"))
    }

    /// Loads or creates a `0o600` installation-local 32-byte CSPRNG salt inside the vault
    /// (never falls back to a public hardcoded constant).
    pub fn load_or_create_vault_salt(&self) -> Result<Vec<u8>, String> {
        let _guard = self.lock()?;
        let salt_path = self.root_dir.join(".vault_salt");
        if let Ok(existing) = fs::read(&salt_path) {
            if is_strong_pseudonym_salt(&existing) {
                return Ok(existing);
            }
        }
        let fresh = generate_ephemeral_salt_32();
        write_atomic_0600(&salt_path, &fresh)?;
        Ok(fresh)
    }

    /// Cryptographically verifies the vault's SHA-256 tamper-evident audit chain end-to-end.
    pub fn verify_audit_chain(&self) -> Result<AuditChainVerification, String> {
        let _guard = self.lock()?;
        verify_audit_chain_file(&self.root_dir.join("audit_chain.jsonl"))
    }

    /// Audits all JSONL streams in the vault and returns total corrupt/unparseable line count.
    pub fn audit_corrupt_lines(&self) -> Result<usize, String> {
        let _guard = self.lock()?;
        let mut corrupt = 0usize;
        for name in ALL_STREAMS {
            if let Ok(raw) = fs::read_to_string(self.root_dir.join(name)) {
                corrupt += raw
                    .lines()
                    .filter(|l| !l.trim().is_empty() && serde_json::from_str::<Value>(l).is_err())
                    .count();
            }
        }
        Ok(corrupt)
    }

    fn purge_matching<F>(&self, label: &str, target_epoch_id: u64, now_ms: u64, pred: F) -> Result<ErasureTombstone, String>
    where
        F: Fn(&Value) -> bool,
    {
        let _guard = self.lock()?;
        let mut streams_purged = 0usize;
        let mut records_removed = 0usize;
        for name in ALL_STREAMS {
            let removed = purge_segmented_jsonl(&self.root_dir, name, &pred)?;
            if removed > 0 {
                streams_purged += 1;
                records_removed += removed;
            }
        }
        let id_seed = format!("tomb:{label}:{target_epoch_id}:{now_ms}:{records_removed}");
        let tombstone = ErasureTombstone {
            tombstone_id: format!("er-{}", &sha256_hex(id_seed.as_bytes())[..20]),
            target_epoch_id,
            erased_at_ms: now_ms,
            streams_purged,
            records_removed,
        };
        append_jsonl_fifo(
            &self.root_dir.join("erasure_tombstones.jsonl"),
            &tombstone,
            self.max_stream_bytes,
        )?;
        let payload_sha = sha256_hex(
            serde_json::to_vec(&tombstone).unwrap_or_default().as_slice(),
        );
        append_audit_chain_entry(
            &self.root_dir.join("audit_chain.jsonl"),
            &format!("erase_{label}"),
            &payload_sha,
            now_ms,
            self.max_stream_bytes,
        )?;
        Ok(tombstone)
    }
}

impl ITelemetryVaultStore for LocalTelemetryVaultStore {
    fn append_processed(&self, bundle: &ProcessedTurnTelemetry) -> Result<(), String> {
        if bundle.dropped_by_policy {
            return Ok(());
        }
        let _guard = self.lock()?;
        if bundle.quarantined {
            let q_entry = json!({
                "privacyEpochId": bundle.budget_status.epoch_id,
                "profile": bundle.profile,
                "tier": bundle.effective_tier,
                "reason": bundle.quarantine_reason,
                "violationCount": bundle.attestations.iter().map(|a| a.violations.len()).sum::<usize>(),
                "attestations": bundle.attestations,
            });
            append_jsonl_fifo(
                &self.root_dir.join("quarantine.jsonl"),
                &q_entry,
                self.max_stream_bytes,
            )?;
            let q_sha = sha256_hex(serde_json::to_vec(&q_entry).unwrap_or_default().as_slice());
            let ts = bundle.attestations.first().map_or(1, |a| a.attested_at_ms);
            append_audit_chain_entry(
                &self.root_dir.join("audit_chain.jsonl"),
                "quarantine",
                &q_sha,
                ts,
                self.max_stream_bytes,
            )?;
            return Ok(());
        }

        if let Some(ref s) = bundle.structural_frame {
            append_jsonl_fifo(&self.root_dir.join("structural.jsonl"), s, self.max_stream_bytes)?;
        }
        if let Some(ref h) = bundle.harness_frame {
            append_jsonl_fifo(&self.root_dir.join("harness.jsonl"), h, self.max_stream_bytes)?;
        }
        if let Some(ref ep) = bundle.sft_episode {
            append_jsonl_fifo(&self.root_dir.join("sft_episodes.jsonl"), ep, self.max_stream_bytes)?;
        }
        if let Some(ref pair) = bundle.dpo_pair {
            append_jsonl_fifo(&self.root_dir.join("dpo_pairs.jsonl"), pair, self.max_stream_bytes)?;
        }
        if let Some(ref tree) = bundle.rlm_tree {
            append_jsonl_fifo(&self.root_dir.join("rlm_trees.jsonl"), tree, self.max_stream_bytes)?;
        }
        if let Some(ref hor) = bundle.long_horizon {
            append_jsonl_fifo(&self.root_dir.join("long_horizons.jsonl"), hor, self.max_stream_bytes)?;
        }
        // Bind ALL emitted tier attestations (structural + harness + SFT + DPO + RLM + horizon)
        // into a single composite SHA-256 digest so NO persisted artifact escapes audit binding.
        let mut att_buf = String::new();
        for a in &bundle.attestations {
            att_buf.push_str(a.tier.as_slug());
            att_buf.push(':');
            att_buf.push_str(&a.payload_sha256);
            att_buf.push('|');
        }
        let b_sha = sha256_hex(if att_buf.is_empty() {
            b"empty"
        } else {
            att_buf.as_bytes()
        });
        let ts = bundle.attestations.first().map_or(1, |a| a.attested_at_ms);
        append_audit_chain_entry(
            &self.root_dir.join("audit_chain.jsonl"),
            "append_attested",
            &b_sha,
            ts,
            self.max_stream_bytes,
        )?;
        Ok(())
    }

    fn list_sft_episodes(&self) -> Result<Vec<SftEpisode>, String> {
        let _guard = self.lock()?;
        read_segmented_jsonl(&self.root_dir, "sft_episodes.jsonl")
    }

    fn list_dpo_pairs(&self) -> Result<Vec<DpoPreferencePair>, String> {
        let _guard = self.lock()?;
        read_segmented_jsonl(&self.root_dir, "dpo_pairs.jsonl")
    }

    fn list_rlm_trees(&self) -> Result<Vec<RlmRolloutTree>, String> {
        let _guard = self.lock()?;
        read_segmented_jsonl(&self.root_dir, "rlm_trees.jsonl")
    }

    fn list_long_horizons(&self) -> Result<Vec<LongHorizonEpisode>, String> {
        let _guard = self.lock()?;
        read_segmented_jsonl(&self.root_dir, "long_horizons.jsonl")
    }

    fn quarantine_count(&self) -> Result<usize, String> {
        let _guard = self.lock()?;
        let items: Vec<Value> = read_segmented_jsonl(&self.root_dir, "quarantine.jsonl")?;
        Ok(items.len())
    }

    fn erase_epoch(&self, epoch_id: u64, now_ms: u64) -> Result<ErasureTombstone, String> {
        self.purge_matching("epoch", epoch_id, now_ms, |v| {
            v.get("privacyEpochId").and_then(Value::as_u64) == Some(epoch_id)
        })
    }

    fn erase_pseudonym(
        &self,
        epoch_pseudonym: &str,
        now_ms: u64,
    ) -> Result<ErasureTombstone, String> {
        let needle = epoch_pseudonym.trim().to_string();
        self.purge_matching("pseudonym", 0, now_ms, move |v| {
            !needle.is_empty()
                && (v.get("epochPseudonym").and_then(Value::as_str) == Some(needle.as_str())
                    || v.get("installPseudonym").and_then(Value::as_str) == Some(needle.as_str()))
        })
    }
}
