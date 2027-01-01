// [LAYER: INFRASTRUCTURE]
//! Tiered SHA-256 Disaster Recovery, forensic quarantine scrubbing & live containment switches
//! over `.heav3ns/` (ported from `HEAV3NS-OVER` ADR-0022).

use crate::domain::interfaces::IStorageDrManager;
use crate::domain::types::storage_dr_types::{
    DrSnapshotRecord, DrSnapshotTier, StorageContainmentPosture, StorageScrubReport,
};
use crate::infrastructure::confined_fs_openat::{
    read_file_confined_nofollow, write_atomic_confined_nofollow,
};
use crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::io_loop_guard::{IoCycleBudget, IoCycleGuard};
use crate::plumbing::text_tokens::constant_time_eq;
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document, is_jsonb_magic};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

const MAX_DR_BLOB_BYTES: usize = 32 * 1024 * 1024;
const SNAPSHOT_DIR_NAME: &str = "_snapshots";
const QUARANTINE_DIR_NAME: &str = "_quarantine";
const CATALOG_FILE_NAME: &str = "catalog.jsonb";

fn sha256_hex_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn sanitize_rel_key(rel: &str) -> Result<PathBuf, String> {
    let clean = rel.trim().trim_start_matches('/');
    if clean.is_empty() || clean.contains("..") || clean.contains('\0') {
        return Err(format!("invalid relative storage path '{rel}'"));
    }
    Ok(PathBuf::from(clean))
}

fn read_rel_bounded_confined(
    root: &Path,
    rel: &Path,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    read_file_confined_nofollow(root, rel, max_bytes)?
        .ok_or_else(|| format!("DR target '{}' not found", rel.display()))
}

fn atomic_write_dr_confined(root: &Path, rel: &Path, bytes: &[u8]) -> Result<(), String> {
    write_atomic_confined_nofollow(root, rel, bytes)
        .map_err(|e| e.replace("RUNTIME_FILE_SYMLINK_REFUSED", "refusing symlink DR write"))
}

/// Concrete Disaster Recovery, forensic quarantine scrubber & containment manager (`IStorageDrManager`).
/// Hardened with MEOW96 invariants: serialized catalog writes, `IoCycleGuard` scrub bounds,
/// and constant-time SHA-256 verification on snapshot recovery.
pub struct SovereignDrManager {
    storage_root: PathBuf,
    catalog_lock: Mutex<()>,
    snap_seq: AtomicU64,
    safe_mode: AtomicBool,
    disable_compression: AtomicBool,
    disable_sharding: AtomicBool,
    rejected_payloads: AtomicU64,
    integrity_failures: AtomicU64,
}

impl SovereignDrManager {
    pub fn open(storage_root: impl Into<PathBuf>) -> Self {
        Self {
            storage_root: storage_root.into(),
            catalog_lock: Mutex::new(()),
            snap_seq: AtomicU64::new(1),
            safe_mode: AtomicBool::new(false),
            disable_compression: AtomicBool::new(false),
            disable_sharding: AtomicBool::new(false),
            rejected_payloads: AtomicU64::new(0),
            integrity_failures: AtomicU64::new(0),
        }
    }

    pub fn open_for_workspace(workspace_root: &Path) -> Self {
        Self::open(resolve_workspace_runtime_dir(workspace_root))
    }

    fn catalog_rel_path() -> PathBuf {
        PathBuf::from(SNAPSHOT_DIR_NAME).join(CATALOG_FILE_NAME)
    }

    fn verify_blob(path: &Path, bytes: &[u8]) -> Result<String, String> {
        let is_jsonb_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jsonb"));
        if is_jsonb_magic(bytes) || is_jsonb_ext {
            decode_jsonb_or_json::<serde_json::Value>(bytes)
                .map_err(|e| format!("GLXB/JSONB integrity verification failed: {e}"))?;
            return Ok("GLXB_V3".to_string());
        }
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            serde_json::from_slice::<serde_json::Value>(bytes)
                .map_err(|e| format!("JSON integrity verification failed: {e}"))?;
            return Ok("JSON".to_string());
        }
        Ok("RAW".to_string())
    }

    fn load_catalog(&self) -> Result<Vec<DrSnapshotRecord>, String> {
        let rel = Self::catalog_rel_path();
        let Some(raw) = read_file_confined_nofollow(&self.storage_root, &rel, MAX_DR_BLOB_BYTES)
            .map_err(|e| format!("read DR catalog: {e}"))?
        else {
            return Ok(Vec::new());
        };
        decode_jsonb_or_json::<Vec<DrSnapshotRecord>>(&raw)
            .map_err(|e| format!("corrupt DR catalog: {e}"))
    }

    fn save_catalog(&self, records: &[DrSnapshotRecord]) -> Result<(), String> {
        // Honor live containment kill-switches (`safe_mode` / `disable_compression`):
        // fall back to plain uncompressed JSON while keeping `load_catalog` 100% compatible.
        let disable_comp = self.safe_mode.load(Ordering::Acquire)
            || self.disable_compression.load(Ordering::Acquire);
        let bytes = if disable_comp {
            serde_json::to_vec(records).map_err(|e| format!("encode raw DR catalog: {e}"))?
        } else {
            let (enc, _) = encode_jsonb_document(&records)
                .map_err(|e| format!("encode DR catalog: {e}"))?;
            enc
        };
        atomic_write_dr_confined(&self.storage_root, &Self::catalog_rel_path(), &bytes)
            .map_err(|e| format!("write DR catalog: {e}"))
    }
}

impl IStorageDrManager for SovereignDrManager {
    fn create_snapshot(
        &self,
        source_rel_path: &str,
        tier: DrSnapshotTier,
        reason: &str,
    ) -> Result<DrSnapshotRecord, String> {
        let rel = sanitize_rel_key(source_rel_path)?;
        let src_path = self.storage_root.join(&rel);
        let bytes = read_rel_bounded_confined(&self.storage_root, &rel, MAX_DR_BLOB_BYTES)
            .map_err(|e| format!("read source '{source_rel_path}': {e}"))?;
        let format = Self::verify_blob(&src_path, &bytes).inspect_err(|_e| {
            self.rejected_payloads.fetch_add(1, Ordering::Relaxed);
            self.integrity_failures.fetch_add(1, Ordering::Relaxed);
        })?;
        let ts_ms = now_ms();
        let seq = self.snap_seq.fetch_add(1, Ordering::Relaxed);
        let encoded_src = rel.to_string_lossy().replace(['/', '\\'], "__");
        let snapshot_key = format!(
            "{SNAPSHOT_DIR_NAME}/{}/{encoded_src}/{ts_ms}_{seq}.snap",
            tier.slug()
        );
        atomic_write_dr_confined(&self.storage_root, Path::new(&snapshot_key), &bytes)
            .map_err(|e| format!("write DR snapshot: {e}"))?;
        let sha = sha256_hex_bytes(&bytes);
        let record = DrSnapshotRecord {
            snapshot_key,
            source_key: rel.to_string_lossy().replace('\\', "/"),
            tier,
            created_at_ms: ts_ms,
            byte_len: bytes.len(),
            sha256_hex: sha,
            format,
            reason: reason.to_string(),
        };
        let _cat_guard = lock_unpoison(&self.catalog_lock);
        let mut catalog = self.load_catalog()?;
        catalog.push(record.clone());
        self.save_catalog(&catalog)?;
        Ok(record)
    }

    fn list_snapshots(&self) -> Result<Vec<DrSnapshotRecord>, String> {
        self.load_catalog()
    }

    fn scrub_storage(&self) -> Result<StorageScrubReport, String> {
        let mut report = StorageScrubReport::default();
        if !self.storage_root.exists() {
            return Ok(report);
        }
        let mut cycle_guard = IoCycleGuard::new(IoCycleBudget::default());
        let files = match crate::infrastructure::confined_fs_openat::walk_regular_files_confined_nofollow(
            &self.storage_root,
            Some(QUARANTINE_DIR_NAME),
            16,
            2_048,
        ) {
            Ok(f) => f,
            Err(reason) => {
                report
                    .findings
                    .push(format!("scrub_walk_guard_halted: {reason}"));
                Vec::new()
            }
        };
        for (rel, file_len) in files {
            let path = self.storage_root.join(&rel);
            if rel.contains(".tmp.") {
                if crate::infrastructure::confined_fs_openat::unlink_file_confined_nofollow(
                    &self.storage_root,
                    Path::new(&rel),
                )
                .unwrap_or(false)
                {
                    report.swept_tmp_files += 1;
                }
                continue;
            }
            if rel.starts_with(&format!("{SNAPSHOT_DIR_NAME}/")) && rel.ends_with(".snap") {
                continue;
            }
            if let Err(reason) = cycle_guard.try_record_read(file_len) {
                report
                    .findings
                    .push(format!("scrub_cycle_guard_halted: {reason}"));
                break;
            }
            report.scanned_files += 1;
            let bytes = match read_rel_bounded_confined(
                &self.storage_root,
                Path::new(&rel),
                MAX_DR_BLOB_BYTES,
            ) {
                Ok(b) => b,
                Err(e) => {
                    report.findings.push(format!("{rel}: read error: {e}"));
                    continue;
                }
            };
            match Self::verify_blob(&path, &bytes) {
                Ok(_) => report.healthy_files += 1,
                Err(issue) => {
                    self.rejected_payloads.fetch_add(1, Ordering::Relaxed);
                    self.integrity_failures.fetch_add(1, Ordering::Relaxed);
                    let q_len = bytes.len() as u64;
                    if let Err(reason) = cycle_guard.try_record_write(q_len, q_len) {
                        report
                            .findings
                            .push(format!("scrub_write_guard_halted: {reason}"));
                        break;
                    }
                    let q_rel = PathBuf::from(QUARANTINE_DIR_NAME).join(&rel);
                    if atomic_write_dr_confined(&self.storage_root, &q_rel, &bytes).is_ok() {
                        let _ = crate::infrastructure::confined_fs_openat::unlink_file_confined_nofollow(
                            &self.storage_root,
                            Path::new(&rel),
                        );
                        report.quarantined_files += 1;
                        report
                            .findings
                            .push(format!("{rel} -> _quarantine/{rel}: {issue}"));
                    } else {
                        report
                            .findings
                            .push(format!("{rel}: quarantine write failed: {issue}"));
                    }
                }
            }
        }
        Ok(report)
    }

    fn recover_from_snapshot(&self, snapshot_key: &str) -> Result<DrSnapshotRecord, String> {
        let rel_snap = sanitize_rel_key(snapshot_key)?;
        let catalog = self.load_catalog()?;
        let record = catalog
            .into_iter()
            .find(|r| r.snapshot_key == snapshot_key)
            .ok_or_else(|| format!("snapshot '{snapshot_key}' missing from DR catalog"))?;
        let bytes = read_rel_bounded_confined(&self.storage_root, &rel_snap, MAX_DR_BLOB_BYTES)
            .map_err(|e| format!("read snapshot '{snapshot_key}': {e}"))?;
        let actual_sha = sha256_hex_bytes(&bytes);
        if !constant_time_eq(actual_sha.as_bytes(), record.sha256_hex.as_bytes()) {
            self.integrity_failures.fetch_add(1, Ordering::Relaxed);
            return Err(format!(
                "snapshot '{snapshot_key}' SHA-256 mismatch: expected {}, got {actual_sha}",
                record.sha256_hex
            ));
        }
        let dest_rel = sanitize_rel_key(&record.source_key)?;
        let dest_path = self.storage_root.join(&dest_rel);
        Self::verify_blob(&dest_path, &bytes)?;
        atomic_write_dr_confined(&self.storage_root, &dest_rel, &bytes)
            .map_err(|e| format!("restore snapshot to '{}': {e}", record.source_key))?;
        Ok(record)
    }

    fn containment_posture(&self) -> StorageContainmentPosture {
        let safe = self.safe_mode.load(Ordering::Acquire);
        let snap_count = self.load_catalog().map(|c| c.len()).unwrap_or(0);
        StorageContainmentPosture {
            safe_mode_active: safe,
            compression_disabled: safe || self.disable_compression.load(Ordering::Acquire),
            sharding_disabled: safe || self.disable_sharding.load(Ordering::Acquire),
            rejected_payloads: self.rejected_payloads.load(Ordering::Relaxed),
            integrity_failures: self.integrity_failures.load(Ordering::Relaxed),
            snapshot_count: snap_count,
        }
    }

    fn set_containment_overrides(
        &self,
        safe_mode: bool,
        disable_compression: bool,
        disable_sharding: bool,
    ) -> StorageContainmentPosture {
        self.safe_mode.store(safe_mode, Ordering::SeqCst);
        self.disable_compression
            .store(disable_compression, Ordering::SeqCst);
        self.disable_sharding
            .store(disable_sharding, Ordering::SeqCst);
        self.containment_posture()
    }
}
