// [LAYER: INFRASTRUCTURE]
//! Dedicated anti-thrashing, hard-bounded-I/O stale-telemetry & vault-quota sweeper
//! implementing [`ITelemetryStorageSweeper`].

use crate::domain::interfaces::ITelemetryStorageSweeper;
use crate::domain::storage_policy_types::StorageRetentionPolicy;
use crate::domain::storage_report_types::StorageSweepReport;
use crate::infrastructure::audit_chain::append_audit_chain_entry;
use crate::infrastructure::storage_sweeper_ops::{
    compact_stream_file, is_segment_fully_expired, reap_orphan_tmp_files,
};
use crate::infrastructure::vault_io::{ensure_private_dir, VaultFileLock};
use crate::infrastructure::vault_segments::{list_cold_segments, total_vault_jsonl_bytes};
use crate::plumbing::crypto_hash::sha256_hex;
use crate::plumbing::io_loop_guard::{IoCycleBudget, IoCycleGuard};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PRUNE_PRIORITY_STREAMS: [&str; 7] = [
    "quarantine.jsonl",
    "structural.jsonl",
    "harness.jsonl",
    "sft_episodes.jsonl",
    "dpo_pairs.jsonl",
    "rlm_trees.jsonl",
    "long_horizons.jsonl",
];

/// Dedicated anti-thrashing, bounded-I/O telemetry storage sweeper.
pub struct TelemetryStorageSweeper {
    root_dir: PathBuf,
    policy: StorageRetentionPolicy,
    last_sweep_ms: Mutex<u64>,
}

impl TelemetryStorageSweeper {
    pub fn new(root_dir: impl Into<PathBuf>, policy: StorageRetentionPolicy) -> Self {
        Self {
            root_dir: root_dir.into(),
            policy,
            last_sweep_ms: Mutex::new(0),
        }
    }

    fn ttl_for_stream(&self, stream: &str) -> u64 {
        match stream {
            "quarantine.jsonl" => self.policy.quarantine_ttl_ms,
            "structural.jsonl" => self.policy.structural_ttl_ms,
            "harness.jsonl" => self.policy.harness_ttl_ms,
            _ => self.policy.finetune_ttl_ms,
        }
    }
}

impl ITelemetryStorageSweeper for TelemetryStorageSweeper {
    fn sweep(&self, now_ms: u64, force: bool) -> Result<StorageSweepReport, String> {
        {
            let last = *self.last_sweep_ms.lock().unwrap_or_else(|e| e.into_inner());
            if !force && last > 0 && now_ms.saturating_sub(last) < self.policy.min_sweep_cooldown_ms
            {
                return Ok(StorageSweepReport {
                    swept_at_ms: now_ms,
                    skipped_cooldown: true,
                    total_vault_bytes_after: total_vault_jsonl_bytes(&self.root_dir),
                    ..Default::default()
                });
            }
        }
        if !self.root_dir.exists() {
            return Ok(StorageSweepReport {
                swept_at_ms: now_ms,
                ..Default::default()
            });
        }
        ensure_private_dir(&self.root_dir)?;
        let _lock = VaultFileLock::acquire(&self.root_dir.join(".vault.lock"))?;

        let mut guard = IoCycleGuard::new(IoCycleBudget {
            max_read_bytes: self.policy.max_sweep_read_bytes,
            max_write_bytes: self.policy.max_sweep_write_bytes,
            ..Default::default()
        });
        let mut report = StorageSweepReport {
            swept_at_ms: now_ms,
            ..Default::default()
        };

        reap_orphan_tmp_files(&self.root_dir, now_ms, self.policy.orphan_tmp_ttl_ms, &mut report);

        for stream in PRUNE_PRIORITY_STREAMS {
            let ttl_ms = self.ttl_for_stream(stream);
            if !sweep_single_stream(
                &self.root_dir,
                stream,
                now_ms,
                ttl_ms,
                &self.policy,
                &mut guard,
                &mut report,
            )? {
                report.budget_capped = true;
                break;
            }
        }

        enforce_total_vault_quota(&self.root_dir, &self.policy, &mut guard, &mut report);
        report.bytes_scanned = guard.read_bytes();
        report.bytes_written = guard.write_bytes();
        report.total_vault_bytes_after = total_vault_jsonl_bytes(&self.root_dir);

        let audit_sha = sha256_hex(serde_json::to_vec(&report).unwrap_or_default().as_slice());
        append_audit_chain_entry(
            &self.root_dir.join("audit_chain.jsonl"),
            "storage_sweep",
            &audit_sha,
            now_ms,
            self.policy.max_stream_bytes.max(1024 * 1024),
        )?;
        *self.last_sweep_ms.lock().unwrap_or_else(|e| e.into_inner()) = now_ms;
        Ok(report)
    }
}

fn sweep_single_stream(
    root_dir: &Path,
    stream: &str,
    now_ms: u64,
    ttl_ms: u64,
    policy: &StorageRetentionPolicy,
    guard: &mut IoCycleGuard,
    report: &mut StorageSweepReport,
) -> Result<bool, String> {
    let active = root_dir.join(stream);
    if active.exists() {
        let file_len = fs::metadata(&active).map(|m| m.len()).unwrap_or(0);
        if guard.try_record_read(file_len).is_err() {
            return Ok(false);
        }
        report.streams_scanned = report.streams_scanned.saturating_add(1);
        compact_stream_file(&active, now_ms, ttl_ms, policy, guard, report)?;
        if guard.is_tripped() {
            return Ok(false);
        }
    }

    for (_, seg_path, seg_len) in list_cold_segments(root_dir, stream) {
        if guard.try_record_read(seg_len).is_err() {
            return Ok(false);
        }
        if is_segment_fully_expired(&seg_path, now_ms, ttl_ms, policy.min_retained_epoch_id)
            && fs::remove_file(&seg_path).is_ok()
        {
            report.cold_segments_pruned = report.cold_segments_pruned.saturating_add(1);
            report.bytes_reclaimed = report.bytes_reclaimed.saturating_add(seg_len);
        }
    }
    Ok(true)
}

fn enforce_total_vault_quota(
    root_dir: &Path,
    policy: &StorageRetentionPolicy,
    guard: &mut IoCycleGuard,
    report: &mut StorageSweepReport,
) {
    let mut total = total_vault_jsonl_bytes(root_dir);
    if total <= policy.max_total_vault_bytes {
        return;
    }
    for stream in PRUNE_PRIORITY_STREAMS {
        for (_, seg_path, seg_len) in list_cold_segments(root_dir, stream) {
            if total <= policy.max_total_vault_bytes {
                return;
            }
            let removed = fs::remove_file(&seg_path).is_ok();
            if guard.try_record_progress(removed).is_err() {
                report.budget_capped = true;
                return;
            }
            if removed {
                total = total.saturating_sub(seg_len);
                report.cold_segments_pruned += 1;
                report.bytes_reclaimed = report.bytes_reclaimed.saturating_add(seg_len);
            }
        }
    }
}
