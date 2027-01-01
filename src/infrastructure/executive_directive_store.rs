// [LAYER: INFRASTRUCTURE]
//! Atomic `0o600` durable persistence adapter for the GEN-3 Executive Directive Registry
//! (external workspace runtime directory `bots/executive_directives.jsonb`) with symlink refusal, fsync-before-rename,
//! `IStorageDrManager` safe-mode read-only enforcement, and corrupt-file detection (`SPI-107`).

use crate::domain::interfaces::{
    IExecutiveDirectiveStore, IFileExecutiveDirectiveStore, IStorageDrManager,
};
use crate::domain::types::executive_registry_types::ExecutiveDirectiveSnapshot;
use crate::infrastructure::workspace_state_dir::{ensure_private_runtime_dir, migrate_legacy_file_if_missing, resolve_workspace_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::lock_unpoison;
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const DIRECTIVES_FILENAME: &str = "executive_directives.jsonb";
const DIRECTIVES_MD_FILENAME: &str = "EXECUTIVE_DIRECTIVES.md";
const MAX_DIRECTIVES_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Durable atomic JSONB adapter implementing `IExecutiveDirectiveStore`.
pub struct FileExecutiveDirectiveStore {
    file_path: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
    io_lock: Mutex<()>,
}

impl FileExecutiveDirectiveStore {
    pub fn open_for_workspace(
        workspace_root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Self {
        let dir = resolve_workspace_runtime_dir(workspace_root).join("bots");
        let _ = ensure_private_runtime_dir(&dir);
        let file_path = dir.join(DIRECTIVES_FILENAME);
        migrate_legacy_file_if_missing(
            workspace_root,
            &file_path,
            "bots/executive_directives.jsonb",
        );
        Self {
            file_path,
            dr,
            io_lock: Mutex::new(()),
        }
    }

    fn check_writable(&self) -> Result<(), String> {
        if let Some(ref dr) = self.dr {
            if dr.containment_posture().safe_mode_active {
                return Err(
                    "EXEC_STORE_SAFE_MODE_READONLY: Storage DR safe mode is active".to_string(),
                );
            }
        }
        Ok(())
    }

    fn atomic_write(&self, target: &Path, bytes: &[u8]) -> Result<(), String> {
        self.check_writable()?;
        write_atomic_private(target, bytes)
            .map_err(|e| e.replace("RUNTIME_FILE_SYMLINK_REFUSED", "EXEC_STORE_SYMLINK_REFUSED"))
    }

    fn decode_from_disk(&self) -> Result<Option<ExecutiveDirectiveSnapshot>, String> {
        let Ok(meta) = fs::symlink_metadata(&self.file_path) else {
            return Ok(None);
        };
        if meta.file_type().is_symlink() {
            return Err("EXEC_STORE_SYMLINK_DETECTED".to_string());
        }
        if meta.len() > MAX_DIRECTIVES_FILE_BYTES {
            return Err(format!(
                "EXEC_STORE_SIZE_LIMIT_EXCEEDED: {} bytes > {MAX_DIRECTIVES_FILE_BYTES}",
                meta.len()
            ));
        }
        let bytes = fs::read(&self.file_path).map_err(|e| format!("read directives file: {e}"))?;
        let snap = decode_jsonb_or_json::<ExecutiveDirectiveSnapshot>(&bytes)
            .map_err(|e| format!("EXEC_STORE_CORRUPT_DECODE: {e}"))?;
        Ok(Some(snap))
    }
}

impl IExecutiveDirectiveStore for FileExecutiveDirectiveStore {
    fn load_snapshot(&self) -> (ExecutiveDirectiveSnapshot, bool) {
        let _guard = lock_unpoison(&self.io_lock);
        match self.decode_from_disk() {
            Ok(Some(snap)) => (snap, false),
            Ok(None) => (ExecutiveDirectiveSnapshot::default(), false),
            Err(_) => {
                // Quarantine corrupt artifact non-destructively with a unique timestamp so multiple
                // corrupt snapshots never overwrite prior forensic evidence.
                if self.file_path.exists() {
                    let ts = crate::plumbing::hash_and_math::now_ms();
                    let mut quarantine = self
                        .file_path
                        .with_extension(format!("jsonb.corrupt.{ts}"));
                    let mut bump = 1u32;
                    while quarantine.exists() && bump < 64 {
                        quarantine = self
                            .file_path
                            .with_extension(format!("jsonb.corrupt.{ts}.{bump}"));
                        bump += 1;
                    }
                    let _ = fs::rename(&self.file_path, &quarantine);
                }
                (ExecutiveDirectiveSnapshot::default(), true)
            }
        }
    }

    fn save_snapshot(&self, snapshot: &ExecutiveDirectiveSnapshot) -> Result<(), String> {
        let _guard = lock_unpoison(&self.io_lock);
        let raw_fallback = self.dr.as_ref().is_some_and(|d| {
            let p = d.containment_posture();
            p.safe_mode_active || p.compression_disabled
        });
        let bytes = if raw_fallback {
            serde_json::to_vec(snapshot).map_err(|e| format!("directives JSON encode: {e}"))?
        } else {
            encode_jsonb_document(snapshot).map(|(b, _)| b)?
        };
        if bytes.len() as u64 > MAX_DIRECTIVES_FILE_BYTES {
            return Err(format!(
                "EXEC_STORE_SIZE_LIMIT_EXCEEDED: encoded snapshot {} bytes > {MAX_DIRECTIVES_FILE_BYTES}; refusing write that would fail reload.",
                bytes.len()
            ));
        }
        self.atomic_write(&self.file_path, &bytes)
    }

    fn save_directives_markdown(&self, markdown: &str) -> Result<(), String> {
        let _guard = lock_unpoison(&self.io_lock);
        let dir = self
            .file_path
            .parent()
            .ok_or_else(|| "missing directives parent dir".to_string())?;
        self.atomic_write(&dir.join(DIRECTIVES_MD_FILENAME), markdown.as_bytes())
    }

    fn verify_store_integrity(&self) -> serde_json::Value {
        let _guard = lock_unpoison(&self.io_lock);
        match self.decode_from_disk() {
            Ok(Some(snap)) => json!({
                "healthy": true,
                "present": true,
                "epoch": snap.epoch,
                "ledgerChainHash": snap.ledger_chain_hash,
                "orders": snap.orders.len(),
                "commissions": snap.commissions.len(),
                "mandates": snap.mandates.len(),
                "plans": snap.operational_plans.len(),
                "assessments": snap.assessments.len(),
                "events": snap.events.len(),
            }),
            Ok(None) => json!({
                "healthy": true,
                "present": false,
                "epoch": 0,
            }),
            Err(err) => json!({
                "healthy": false,
                "present": true,
                "error": err,
            }),
        }
    }
}

impl IFileExecutiveDirectiveStore for FileExecutiveDirectiveStore {}
