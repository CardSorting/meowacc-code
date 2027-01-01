// [LAYER: INFRASTRUCTURE]
//! Persistent GLXB v2 JSONB store for the GEN-3 Looping Engineer (external workspace runtime dir):
//! - `looping_engineer/workstreams/<id>.jsonb`
//! - `looping_engineer/knowledge_base.jsonb`
//! - `looping_engineer/manifest.json` (SHA-256 integrity manifest)
//!
//! Enforces atomic temp-file swap, DR Safe-Mode `GLXB` v1 fallback, and non-destructive
//! persistence across interruptions and restarts (Section 7 & Section 10).

use crate::domain::interfaces::{
    ILoopingEngineerStore, ILoopingEngineerStoreAdapter, IStorageDrManager,
};
use crate::domain::types::looping_kb_types::EngineeringKnowledgeBase;
use crate::domain::types::looping_record_types::WorkstreamRecord;
use crate::infrastructure::workspace_state_dir::{ensure_private_runtime_dir, migrate_legacy_dir_if_missing, resolve_workspace_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::jsonb_shard::{
    decode_jsonb_shard, encode_compressed_jsonb_shard, encode_raw_jsonb_shard,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct LoopingStoreManifest {
    version: u32,
    file_sha256: BTreeMap<String, String>,
    updated_at_ms: u64,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn sanitize_id(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if clean.is_empty() {
        "default".to_string()
    } else {
        clean
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_atomic_private(path, bytes)
}

pub struct FileLoopingEngineerStore {
    root_dir: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
    io_lock: Mutex<()>,
}

impl FileLoopingEngineerStore {
    pub fn open_for_workspace(
        workspace_root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Self {
        let root_dir = resolve_workspace_runtime_dir(workspace_root).join("looping_engineer");
        migrate_legacy_dir_if_missing(workspace_root, &root_dir, "looping_engineer");
        let _ = ensure_private_runtime_dir(&root_dir.join("workstreams"));
        Self {
            root_dir,
            dr,
            io_lock: Mutex::new(()),
        }
    }

    fn dr_safe_mode(&self) -> bool {
        self.dr
            .as_ref()
            .map(|d| d.containment_posture().safe_mode_active)
            .unwrap_or(false)
    }

    fn workstream_path(&self, id: &str) -> PathBuf {
        self.root_dir
            .join("workstreams")
            .join(format!("{}.jsonb", sanitize_id(id)))
    }

    fn kb_path(&self) -> PathBuf {
        self.root_dir.join("knowledge_base.jsonb")
    }

    fn manifest_path(&self) -> PathBuf {
        self.root_dir.join("manifest.json")
    }

    fn load_manifest_locked(&self) -> LoopingStoreManifest {
        let path = self.manifest_path();
        fs::read(&path)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or(LoopingStoreManifest {
                version: 1,
                file_sha256: BTreeMap::new(),
                updated_at_ms: now_ms(),
            })
    }

    fn record_hash_locked(&self, rel_key: &str, bytes: &[u8]) -> Result<(), String> {
        let mut manifest = self.load_manifest_locked();
        manifest.version = 1;
        manifest.file_sha256.insert(rel_key.to_string(), sha256_hex(bytes));
        manifest.updated_at_ms = now_ms();
        let encoded =
            serde_json::to_vec_pretty(&manifest).map_err(|e| format!("manifest encode: {e}"))?;
        write_atomic(&self.manifest_path(), &encoded)
    }

    fn encode_payload<T: Serialize>(&self, value: &T) -> Result<Vec<u8>, String> {
        let slice = std::slice::from_ref(value);
        let (bytes, _, _) = if self.dr_safe_mode() {
            encode_raw_jsonb_shard(slice)?
        } else {
            encode_compressed_jsonb_shard(slice)?
        };
        Ok(bytes)
    }

    fn decode_payload<T: DeserializeOwned>(&self, bytes: &[u8]) -> Result<T, String> {
        let mut records: Vec<T> = decode_jsonb_shard(bytes)?;
        records
            .pop()
            .ok_or_else(|| "LOOPING_STORE_EMPTY_SHARD: expected 1 record".to_string())
    }
}

impl ILoopingEngineerStore for FileLoopingEngineerStore {
    fn save_workstream(&self, workstream: &WorkstreamRecord) -> Result<(), String> {
        let _guard = lock_unpoison(&self.io_lock);
        let bytes = self.encode_payload(workstream)?;
        let path = self.workstream_path(&workstream.id);
        write_atomic(&path, &bytes)?;
        let rel = format!("workstreams/{}.jsonb", sanitize_id(&workstream.id));
        self.record_hash_locked(&rel, &bytes)
    }

    fn load_workstream(&self, id: &str) -> Result<Option<WorkstreamRecord>, String> {
        let _guard = lock_unpoison(&self.io_lock);
        let path = self.workstream_path(id);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path).map_err(|e| format!("read workstream failed: {e}"))?;
        let ws: WorkstreamRecord = self.decode_payload(&bytes)?;
        Ok(Some(ws))
    }

    fn list_workstreams(&self) -> Result<Vec<WorkstreamRecord>, String> {
        let _guard = lock_unpoison(&self.io_lock);
        let dir = self.root_dir.join("workstreams");
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let entries = fs::read_dir(&dir).map_err(|e| format!("read_dir workstreams: {e}"))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonb") {
                continue;
            }
            if let Ok(bytes) = fs::read(&path) {
                if let Ok(ws) = self.decode_payload::<WorkstreamRecord>(&bytes) {
                    out.push(ws);
                }
            }
        }
        out.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms).then_with(|| a.id.cmp(&b.id)));
        Ok(out)
    }

    fn save_knowledge_base(&self, kb: &EngineeringKnowledgeBase) -> Result<(), String> {
        let _guard = lock_unpoison(&self.io_lock);
        let bytes = self.encode_payload(kb)?;
        write_atomic(&self.kb_path(), &bytes)?;
        self.record_hash_locked("knowledge_base.jsonb", &bytes)
    }

    fn load_knowledge_base(&self) -> Result<EngineeringKnowledgeBase, String> {
        let _guard = lock_unpoison(&self.io_lock);
        let path = self.kb_path();
        if !path.exists() {
            return Ok(EngineeringKnowledgeBase {
                version: 1,
                entries: Vec::new(),
                latest_founder_audit: None,
                updated_at_ms: now_ms(),
            });
        }
        let bytes = fs::read(&path).map_err(|e| format!("read knowledge_base failed: {e}"))?;
        self.decode_payload(&bytes)
    }

    fn verify_integrity(&self) -> serde_json::Value {
        let _guard = lock_unpoison(&self.io_lock);
        let manifest = self.load_manifest_locked();
        let mut verified = 0usize;
        let mut corrupt = Vec::new();
        for (rel, expected_sha) in &manifest.file_sha256 {
            let full = self.root_dir.join(rel);
            match fs::read(&full) {
                Ok(bytes) => {
                    let actual = sha256_hex(&bytes);
                    if &actual != expected_sha {
                        corrupt.push(format!("{rel}:sha256_mismatch"));
                    } else if decode_jsonb_shard::<serde_json::Value>(&bytes).is_err() {
                        corrupt.push(format!("{rel}:glxb_decode_error"));
                    } else {
                        verified += 1;
                    }
                }
                Err(_) => corrupt.push(format!("{rel}:missing")),
            }
        }
        json!({
            "healthy": corrupt.is_empty(),
            "filesVerified": verified,
            "corruptFiles": corrupt,
            "safeMode": self.dr_safe_mode(),
        })
    }
}

impl ILoopingEngineerStoreAdapter for FileLoopingEngineerStore {}
