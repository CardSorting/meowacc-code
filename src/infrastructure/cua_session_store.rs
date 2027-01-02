// [LAYER: INFRASTRUCTURE]
//! Durable, atomic `0o600` JSONB persistence adapter (`FileCuaSessionPersistence` /
//! `ICuaSessionPersistence`) for `CuaSessionBridge`, stored invisibly under
//! `<runtime_dir>/cua_session_bridge.jsonb`.
//!
//! Guarantees:
//! - Anti-duplicate/triple-work claims, reconciled desktop facts, hash-chained settlement
//!   receipts, and SHA-256 finality seals survive crashes and process restarts.
//! - Atomic `write_atomic_private` (`0o600`), DR safe-mode raw JSON fallback, corrupt-file
//!   quarantine (`<= 8` files), and strict cryptographic chain verification on reload.

use crate::domain::cua_session_bridge::CuaScopeLedger;
use crate::domain::interfaces::{
    ICuaSessionPersistence, IFileCuaSessionPersistence, IStorageDrManager,
};
use crate::domain::types::cua_settlement_types::verify_cua_settlement_chain_strict;
use crate::infrastructure::user_deliverables_dir::prune_excess_quarantine_files;
use crate::infrastructure::workspace_state_dir::{resolve_workspace_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Concrete persistent storage adapter for `CuaSessionBridge` implementing [`ICuaSessionPersistence`].
pub struct FileCuaSessionPersistence {
    root: PathBuf,
    file_path: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
    io_lock: Mutex<()>,
    last_persisted_version: AtomicU64,
}

impl FileCuaSessionPersistence {
    pub fn open_for_workspace(
        workspace_root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Self {
        let root = resolve_workspace_runtime_dir(workspace_root);
        let file_path = root.join("cua_session_bridge.jsonb");
        Self {
            root,
            file_path,
            dr,
            io_lock: Mutex::new(()),
            last_persisted_version: AtomicU64::new(0),
        }
    }

    fn encode(&self, scopes: &BTreeMap<String, CuaScopeLedger>) -> Result<Vec<u8>, String> {
        let raw_fallback = self.dr.as_ref().is_some_and(|d| {
            let p = d.containment_posture();
            p.safe_mode_active || p.compression_disabled
        });
        if raw_fallback {
            serde_json::to_vec(scopes)
                .map_err(|e| format!("CUA session bridge JSON encode failed: {e}"))
        } else {
            encode_jsonb_document(scopes).map(|(b, _)| b)
        }
    }
}

impl ICuaSessionPersistence for FileCuaSessionPersistence {
    fn load_scopes(&self) -> BTreeMap<String, CuaScopeLedger> {
        let _guard = lock_unpoison(&self.io_lock);
        let Ok(bytes) = fs::read(&self.file_path) else {
            return BTreeMap::new();
        };
        match decode_jsonb_or_json::<BTreeMap<String, CuaScopeLedger>>(&bytes) {
            Ok(mut scopes) => {
                // Verify cryptographic integrity of every persisted scope; drop any tampered scope.
                let all_valid = scopes.values().all(|ledger| {
                    verify_cua_settlement_chain_strict(
                        &ledger.receipts,
                        &ledger.chain_head,
                        ledger.next_receipt_seq,
                    )
                });
                if !all_valid {
                    let q = self
                        .file_path
                        .with_extension(format!("jsonb.tampered-{}", now_ms()));
                    let _ = fs::copy(&self.file_path, q);
                    let _ = prune_excess_quarantine_files(&self.root, 8);
                    scopes.retain(|_, ledger| {
                        verify_cua_settlement_chain_strict(
                            &ledger.receipts,
                            &ledger.chain_head,
                            ledger.next_receipt_seq,
                        )
                    });
                }
                scopes
            }
            Err(_) => {
                let q = self
                    .file_path
                    .with_extension(format!("jsonb.corrupt-{}", now_ms()));
                let _ = fs::rename(&self.file_path, q);
                let _ = prune_excess_quarantine_files(&self.root, 8);
                BTreeMap::new()
            }
        }
    }

    fn save_scopes(&self, scopes: &BTreeMap<String, CuaScopeLedger>) -> Result<(), String> {
        let _guard = lock_unpoison(&self.io_lock);
        fs::create_dir_all(&self.root)
            .map_err(|e| format!("Failed creating CUA session bridge dir: {e}"))?;
        let encoded = self.encode(scopes)?;
        write_atomic_private(&self.file_path, &encoded)
    }

    fn save_scopes_versioned(
        &self,
        version: u64,
        scopes: &BTreeMap<String, CuaScopeLedger>,
    ) -> Result<bool, String> {
        let encoded = self.encode(scopes)?;
        self.save_encoded_scopes_versioned(version, &encoded)
    }

    fn encode_scopes_borrowed(
        &self,
        scopes: &BTreeMap<String, CuaScopeLedger>,
    ) -> Result<Option<Vec<u8>>, String> {
        self.encode(scopes).map(Some)
    }

    fn save_encoded_scopes_versioned(
        &self,
        version: u64,
        encoded: &[u8],
    ) -> Result<bool, String> {
        let _guard = lock_unpoison(&self.io_lock);
        let prev = self.last_persisted_version.load(Ordering::Acquire);
        if version > 0 && version < prev {
            // Stale concurrent snapshot cannot overwrite a newer already-persisted epoch!
            return Ok(false);
        }
        fs::create_dir_all(&self.root)
            .map_err(|e| format!("Failed creating CUA session bridge dir: {e}"))?;
        write_atomic_private(&self.file_path, encoded)?;
        if version > prev {
            self.last_persisted_version.store(version, Ordering::Release);
        }
        Ok(true)
    }
}

impl IFileCuaSessionPersistence for FileCuaSessionPersistence {}
