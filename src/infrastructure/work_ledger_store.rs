// [LAYER: INFRASTRUCTURE]
//! Durable per-batch Work DAG Coordinator ledger persistence (`FileWorkLedgerStore` /
//! `IWorkLedgerStore`) stored atomically (`0o600` JSONB + corrupt quarantine) under
//! `<runtime_dir>/work_batches/<batch_id>.jsonb`, plus an isolated in-memory adapter for
//! fast reproducible benchmarks and tests.

use crate::domain::interfaces::work_coordination::{
    IWorkLedgerStore, IFileWorkLedgerStore, IInMemoryWorkLedgerStore,
};
use crate::domain::interfaces::IStorageDrManager;
use crate::domain::types::work_batch_types::WorkBatch;
use crate::infrastructure::user_deliverables_dir::prune_excess_quarantine_files;
use crate::infrastructure::workspace_state_dir::{resolve_workspace_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_CACHED_BATCHES: usize = 64;

fn sanitize_batch_slug(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(80)
        .collect();
    let trimmed = clean.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "default-batch".to_string()
    } else {
        trimmed
    }
}

/// Persistent atomic JSONB work-batch store with DR safe-mode fallback and corrupt quarantine.
pub struct FileWorkLedgerStore {
    root: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
    cache: Mutex<BTreeMap<String, WorkBatch>>,
    write_lock: Mutex<()>,
}

impl FileWorkLedgerStore {
    pub fn open_for_workspace(workspace_root: &Path, dr: Option<Arc<dyn IStorageDrManager>>) -> Self {
        let root = resolve_workspace_runtime_dir(workspace_root).join("work_batches");
        Self {
            root,
            dr,
            cache: Mutex::new(BTreeMap::new()),
            write_lock: Mutex::new(()),
        }
    }

    pub fn open_at_dir(root: PathBuf, dr: Option<Arc<dyn IStorageDrManager>>) -> Self {
        Self {
            root,
            dr,
            cache: Mutex::new(BTreeMap::new()),
            write_lock: Mutex::new(()),
        }
    }

    fn batch_path(&self, slug: &str) -> PathBuf {
        self.root.join(format!("{slug}.jsonb"))
    }

    fn encode_batch(&self, batch: &WorkBatch) -> Result<Vec<u8>, String> {
        let raw_fallback = self.dr.as_ref().is_some_and(|d| {
            let p = d.containment_posture();
            p.safe_mode_active || p.compression_disabled
        });
        if raw_fallback {
            serde_json::to_vec(batch).map_err(|e| format!("work ledger JSON encode failed: {e}"))
        } else {
            encode_jsonb_document(batch).map(|(bytes, _)| bytes)
        }
    }

    fn cache_insert(&self, slug: String, batch: WorkBatch) {
        let mut cache = lock_unpoison(&self.cache);
        if cache.len() >= MAX_CACHED_BATCHES && !cache.contains_key(&slug) {
            if let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, b)| b.updated_at_ms)
                .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest);
            }
        }
        cache.insert(slug, batch);
    }
}

impl IFileWorkLedgerStore for FileWorkLedgerStore {}

impl IWorkLedgerStore for FileWorkLedgerStore {
    fn save_batch(&self, batch: &WorkBatch) -> Result<(), String> {
        let slug = sanitize_batch_slug(&batch.batch_id);
        let _guard = lock_unpoison(&self.write_lock);
        fs::create_dir_all(&self.root)
            .map_err(|e| format!("Failed creating work_batches dir: {e}"))?;
        let encoded = self.encode_batch(batch)?;
        write_atomic_private(&self.batch_path(&slug), &encoded)?;
        self.cache_insert(slug, batch.clone());
        Ok(())
    }

    fn load_batch(&self, batch_id: &str) -> Result<Option<WorkBatch>, String> {
        let slug = sanitize_batch_slug(batch_id);
        {
            let cache = lock_unpoison(&self.cache);
            if let Some(existing) = cache.get(&slug) {
                return Ok(Some(existing.clone()));
            }
        }
        self.load_batch_fresh(batch_id)
    }

    fn load_batch_fresh(&self, batch_id: &str) -> Result<Option<WorkBatch>, String> {
        let slug = sanitize_batch_slug(batch_id);
        let _guard = lock_unpoison(&self.write_lock);
        let path = self.batch_path(&slug);
        if !path.exists() {
            lock_unpoison(&self.cache).remove(&slug);
            return Ok(None);
        }
        if fs::symlink_metadata(&path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err("WORK_LEDGER_SYMLINK_REFUSED: Refusing symlinked work ledger file".to_string());
        }
        let bytes = fs::read(&path).map_err(|e| format!("Failed reading work ledger: {e}"))?;
        match decode_jsonb_or_json::<WorkBatch>(&bytes) {
            Ok(batch) => {
                self.cache_insert(slug, batch.clone());
                Ok(Some(batch))
            }
            Err(err) => {
                let quarantine = path.with_extension(format!("jsonb.corrupt-{}", now_ms()));
                let _ = fs::rename(&path, quarantine);
                let _ = prune_excess_quarantine_files(&self.root, 8);
                lock_unpoison(&self.cache).remove(&slug);
                Err(format!("WORK_LEDGER_CORRUPT_QUARANTINED: {err}"))
            }
        }
    }

    fn list_batch_ids(&self) -> Vec<String> {
        let _guard = lock_unpoison(&self.write_lock);
        let mut ids = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("jsonb") {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        ids.push(stem.to_string());
                    }
                }
            }
        }
        ids.sort();
        ids.dedup();
        ids
    }

    fn delete_batch(&self, batch_id: &str) -> Result<bool, String> {
        let slug = sanitize_batch_slug(batch_id);
        let _guard = lock_unpoison(&self.write_lock);
        lock_unpoison(&self.cache).remove(&slug);
        let path = self.batch_path(&slug);
        if !path.exists() {
            return Ok(false);
        }
        fs::remove_file(&path).map_err(|e| format!("Failed deleting work ledger: {e}"))?;
        Ok(true)
    }
}

/// In-memory authoritative work-batch store for deterministic benchmarks and unit tests.
#[derive(Default)]
pub struct InMemoryWorkLedgerStore {
    batches: Mutex<BTreeMap<String, WorkBatch>>,
}

impl InMemoryWorkLedgerStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl IInMemoryWorkLedgerStore for InMemoryWorkLedgerStore {}

impl IWorkLedgerStore for InMemoryWorkLedgerStore {
    fn save_batch(&self, batch: &WorkBatch) -> Result<(), String> {
        lock_unpoison(&self.batches).insert(batch.batch_id.clone(), batch.clone());
        Ok(())
    }

    fn load_batch(&self, batch_id: &str) -> Result<Option<WorkBatch>, String> {
        Ok(lock_unpoison(&self.batches).get(batch_id).cloned())
    }

    fn list_batch_ids(&self) -> Vec<String> {
        lock_unpoison(&self.batches).keys().cloned().collect()
    }

    fn delete_batch(&self, batch_id: &str) -> Result<bool, String> {
        Ok(lock_unpoison(&self.batches).remove(batch_id).is_some())
    }
}
