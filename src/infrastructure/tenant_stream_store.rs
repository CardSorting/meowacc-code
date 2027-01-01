// [LAYER: INFRASTRUCTURE]
//! Durable JSONB-backed Per-Tenant Bot Stream Checkpoint Store (`FileTenantStreamStore` /
//! `ITenantStreamStore`) stored in the external workspace runtime directory (`bots/tenant_streams.jsonb`) with
//! atomic `0o600` temp-rename writes, symlink refusal, and forensic `.corrupt.<ts>` quarantine (`G182`).

use crate::domain::interfaces::{IFileTenantStreamStore, IStorageDrManager, ITenantStreamStore};
use crate::infrastructure::workspace_state_dir::{migrate_legacy_file_if_missing, resolve_workspace_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::tenant_stream_seal::PersistedTenantStreamSnapshot;
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const TENANT_STREAMS_FILENAME: &str = "tenant_streams.jsonb";

/// Concrete persistent multi-tenant stream checkpoint adapter (`ITenantStreamStore`).
pub struct FileTenantStreamStore {
    path: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
}

impl FileTenantStreamStore {
    pub fn open_for_workspace(root: &Path, dr: Option<Arc<dyn IStorageDrManager>>) -> Self {
        let path = resolve_workspace_runtime_dir(root)
            .join("bots")
            .join(TENANT_STREAMS_FILENAME);
        migrate_legacy_file_if_missing(root, &path, "bots/tenant_streams.jsonb");
        Self { path, dr }
    }
}

impl ITenantStreamStore for FileTenantStreamStore {
    fn load_snapshot(&self) -> (PersistedTenantStreamSnapshot, bool) {
        match fs::read(&self.path) {
            Ok(bytes) => match decode_jsonb_or_json::<PersistedTenantStreamSnapshot>(&bytes) {
                Ok(snap) => (snap, false),
                Err(_) => {
                    let quarantine = self
                        .path
                        .with_extension(format!("jsonb.corrupt.{}", now_ms()));
                    let _ = fs::rename(&self.path, &quarantine);
                    (PersistedTenantStreamSnapshot::default(), true)
                }
            },
            Err(_) => (PersistedTenantStreamSnapshot::default(), false),
        }
    }

    fn save_snapshot(&self, snapshot: &PersistedTenantStreamSnapshot) -> Result<(), String> {
        let raw_fallback = self.dr.as_ref().is_some_and(|d| {
            let p = d.containment_posture();
            p.safe_mode_active || p.compression_disabled
        });
        let bytes = if raw_fallback {
            serde_json::to_vec(snapshot)
                .map_err(|e| format!("tenant stream JSON encode failed: {e}"))?
        } else {
            encode_jsonb_document(snapshot).map(|(b, _)| b)?
        };
        write_atomic_private(&self.path, &bytes)
            .map_err(|e| e.replace("RUNTIME_FILE_SYMLINK_REFUSED", "TENANT_STREAM_SYMLINK_REFUSED"))
    }
}

impl IFileTenantStreamStore for FileTenantStreamStore {}
