// [LAYER: INFRASTRUCTURE]
//! Durable JSONB-backed Studio Projects & Direct Chat Sessions store (`StudioProjectStore` /
//! `IStudioProjectStore`) with touchless two-plane storage:
//! - Invisible engine state (`.jsonb` indexes, manifests, threads, undo snapshots) under `<runtime_dir>/projects/`.
//! - User-visible, Finder-friendly deliverables under `<deliverables_root>/Direct Chat/` and
//!   `<deliverables_root>/Projects/<Human Title>/` (`Desktop/MAJO` → `Home/MAJO` → fallback).

use crate::domain::interfaces::{IStorageDrManager, IStudioProjectStore, IStudioProjectStoreAdapter};
use crate::domain::types::studio_project_types::{
    DirectChatSessionRecord, StudioProjectPhase, StudioProjectRecord, MAX_STUDIO_PROJECTS,
};
use crate::infrastructure::user_deliverables_dir::{
    allocate_project_folder, count_visible_deliverables, ensure_direct_chat_dir,
    list_visible_deliverables, probe_directory_writable, prune_empty_managed_project_folder,
    prune_excess_quarantine_files, rename_managed_project_folder, resolve_user_deliverables_root,
    sweep_orphan_project_manifests, sweep_stale_probes_and_empty_orphans, ResolvedDeliverablesRoot,
};
use crate::infrastructure::workspace_state_dir::{
    resolve_workspace_runtime_dir, write_atomic_private,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::secret_redactor::{CredentialDenyScope, DeterministicSecretRedactor};
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const INDEX_FILENAME: &str = "index.jsonb";
const DIRECT_INDEX_FILENAME: &str = "direct_chats.jsonb";
const DIRECT_INDEX_BACKUP: &str = "direct_chats.jsonb.bak";
const MAX_DIRECT_SESSIONS: usize = 256;
const DELIVERABLES_PROBE_TTL_MS: u64 = 30_000;
static PROJECT_SEQ: AtomicU64 = AtomicU64::new(1);
static DIRECT_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedProjectsIndex {
    version: u32,
    projects: Vec<StudioProjectRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedDirectChatsIndex {
    version: u32,
    sessions: Vec<DirectChatSessionRecord>,
}

fn sanitize_record_id(raw: &str) -> String {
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
        .take(64)
        .collect();
    clean.trim_matches('-').to_string()
}

/// Concrete persistent Studio Projects & Direct Chat Sessions adapter (`IStudioProjectStore`).
pub struct StudioProjectStore {
    workspace_root: PathBuf,
    root: PathBuf,
    deliverables: Mutex<(ResolvedDeliverablesRoot, u64)>,
    dr: Option<Arc<dyn IStorageDrManager>>,
    projects: Mutex<BTreeMap<String, StudioProjectRecord>>,
    direct_sessions: Mutex<BTreeMap<String, DirectChatSessionRecord>>,
    write_lock: Mutex<()>,
}

impl StudioProjectStore {
    pub fn open_for_workspace(root: &Path, dr: Option<Arc<dyn IStorageDrManager>>) -> Self {
        let projects_dir = resolve_workspace_runtime_dir(root).join("projects");
        let deliverables = resolve_user_deliverables_root(root);
        let store = Self {
            workspace_root: root.to_path_buf(),
            root: projects_dir,
            deliverables: Mutex::new((deliverables, now_ms())),
            dr,
            projects: Mutex::new(BTreeMap::new()),
            direct_sessions: Mutex::new(BTreeMap::new()),
            write_lock: Mutex::new(()),
        };
        store.load_indexes();
        store.heal_active_workspaces();
        let _ = store.sweep_storage_hygiene();
        store
    }

    /// Returns the verified writable deliverables root using a 30-second TTL cache + zero-write
    /// `is_dir()` fast-path so macOS Spotlight & iCloud Drive Desktop sync are NEVER hammered by
    /// repeated probe file create/delete churn on hot polls!
    fn current_deliverables_root(&self) -> ResolvedDeliverablesRoot {
        let now = now_ms();
        let mut guard = lock_unpoison(&self.deliverables);
        let dir_present = guard.0.root.is_dir();
        let ttl_expired = now.saturating_sub(guard.1) >= DELIVERABLES_PROBE_TTL_MS;
        if !dir_present || ttl_expired {
            if !probe_directory_writable(&guard.0.root) {
                guard.0 = resolve_user_deliverables_root(&self.workspace_root);
            }
            guard.1 = now;
        }
        guard.0.clone()
    }

    fn quarantine_corrupt_file(path: &Path) {
        if path.is_file() {
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("corrupt");
            let quarantined = path.with_file_name(format!("{file_name}.corrupt-{}", now_ms()));
            let _ = fs::rename(path, quarantined);
        }
    }

    fn reconstruct_projects_from_manifests(&self) -> Vec<StudioProjectRecord> {
        let mut recovered = Vec::new();
        let Ok(entries) = fs::read_dir(&self.root) else {
            return recovered;
        };
        for entry in entries.flatten() {
            let manifest = entry.path().join("project.json");
            if let Ok(bytes) = fs::read(&manifest) {
                if let Ok(rec) = serde_json::from_slice::<StudioProjectRecord>(&bytes) {
                    recovered.push(rec);
                }
            }
        }
        recovered.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
        recovered.truncate(MAX_STUDIO_PROJECTS);
        recovered
    }

    fn load_indexes(&self) {
        let proj_path = self.root.join(INDEX_FILENAME);
        let mut needs_proj_heal = false;
        if let Ok(bytes) = fs::read(&proj_path) {
            if let Ok(doc) = decode_jsonb_or_json::<PersistedProjectsIndex>(&bytes) {
                let mut map = lock_unpoison(&self.projects);
                for rec in doc.projects.into_iter().take(MAX_STUDIO_PROJECTS) {
                    map.insert(rec.id.clone(), rec);
                }
            } else {
                Self::quarantine_corrupt_file(&proj_path);
                needs_proj_heal = true;
            }
        } else if self.root.is_dir() {
            needs_proj_heal = true;
        }
        if needs_proj_heal {
            let recovered = self.reconstruct_projects_from_manifests();
            if !recovered.is_empty() {
                let mut map = lock_unpoison(&self.projects);
                for rec in recovered {
                    map.insert(rec.id.clone(), rec);
                }
                let _ = self.persist_index_locked(&map);
            }
        }

        let direct_path = self.root.join(DIRECT_INDEX_FILENAME);
        let direct_bak = self.root.join(DIRECT_INDEX_BACKUP);
        if let Ok(bytes) = fs::read(&direct_path) {
            if let Ok(doc) = decode_jsonb_or_json::<PersistedDirectChatsIndex>(&bytes) {
                let mut map = lock_unpoison(&self.direct_sessions);
                for rec in doc.sessions.into_iter().take(MAX_DIRECT_SESSIONS) {
                    map.insert(rec.id.clone(), rec);
                }
            } else {
                Self::quarantine_corrupt_file(&direct_path);
                if let Ok(bak_bytes) = fs::read(&direct_bak) {
                    if let Ok(doc) = decode_jsonb_or_json::<PersistedDirectChatsIndex>(&bak_bytes) {
                        let mut map = lock_unpoison(&self.direct_sessions);
                        for rec in doc.sessions.into_iter().take(MAX_DIRECT_SESSIONS) {
                            map.insert(rec.id.clone(), rec);
                        }
                        let _ = self.persist_direct_index_locked(&map);
                    }
                }
            }
        } else if let Ok(bak_bytes) = fs::read(&direct_bak) {
            if let Ok(doc) = decode_jsonb_or_json::<PersistedDirectChatsIndex>(&bak_bytes) {
                let mut map = lock_unpoison(&self.direct_sessions);
                for rec in doc.sessions.into_iter().take(MAX_DIRECT_SESSIONS) {
                    map.insert(rec.id.clone(), rec);
                }
                let _ = self.persist_direct_index_locked(&map);
            }
        }
    }

    fn heal_active_workspaces(&self) {
        let deliv = self.current_deliverables_root();
        let direct_ws = ensure_direct_chat_dir(&deliv.root)
            .to_string_lossy()
            .to_string();

        // Heal any active project whose Finder folder was deleted or lost write permissions.
        {
            let mut map = lock_unpoison(&self.projects);
            let mut changed = false;
            let mut healed_records = Vec::new();
            for rec in map.values_mut() {
                if rec.phase == StudioProjectPhase::Archived {
                    continue;
                }
                let ws_path = Path::new(&rec.workspace_path);
                if !ws_path.is_dir() || !probe_directory_writable(ws_path) {
                    if let Ok(recreated) = allocate_project_folder(&deliv.root, &rec.title) {
                        rec.workspace_path = recreated.to_string_lossy().to_string();
                        rec.updated_at_ms = now_ms();
                        healed_records.push(rec.clone());
                        changed = true;
                    }
                }
            }
            if changed {
                let _ = self.persist_index_locked(&map);
                for rec in &healed_records {
                    self.persist_project_manifest(rec);
                }
            }
        }

        // Sync active direct chat sessions to the verified writable Direct Chat folder.
        {
            let mut map = lock_unpoison(&self.direct_sessions);
            let mut changed = false;
            for rec in map.values_mut() {
                if !rec.archived && rec.workspace_path != direct_ws {
                    rec.workspace_path = direct_ws.clone();
                    changed = true;
                }
            }
            if changed {
                let _ = self.persist_direct_index_locked(&map);
            }
        }
    }

    fn encode_doc<T: Serialize>(&self, doc: &T) -> Result<Vec<u8>, String> {
        let raw_fallback = self.dr.as_ref().is_some_and(|d| {
            let p = d.containment_posture();
            p.safe_mode_active || p.compression_disabled
        });
        if raw_fallback {
            serde_json::to_vec(doc).map_err(|e| format!("project store JSON encode failed: {e}"))
        } else {
            encode_jsonb_document(doc).map(|(b, _)| b)
        }
    }

    fn persist_index_locked(&self, map: &BTreeMap<String, StudioProjectRecord>) -> Result<(), String> {
        let _guard = lock_unpoison(&self.write_lock);
        fs::create_dir_all(&self.root)
            .map_err(|e| format!("Failed creating projects directory: {e}"))?;
        let doc = PersistedProjectsIndex {
            version: 1,
            projects: map.values().cloned().collect(),
        };
        let encoded = self.encode_doc(&doc)?;
        write_atomic_private(&self.root.join(INDEX_FILENAME), &encoded)
    }

    fn persist_direct_index_locked(
        &self,
        map: &BTreeMap<String, DirectChatSessionRecord>,
    ) -> Result<(), String> {
        let _guard = lock_unpoison(&self.write_lock);
        fs::create_dir_all(&self.root)
            .map_err(|e| format!("Failed creating projects directory: {e}"))?;
        let doc = PersistedDirectChatsIndex {
            version: 1,
            sessions: map.values().cloned().collect(),
        };
        let encoded = self.encode_doc(&doc)?;
        write_atomic_private(&self.root.join(DIRECT_INDEX_FILENAME), &encoded)?;
        let _ = write_atomic_private(&self.root.join(DIRECT_INDEX_BACKUP), &encoded);
        Ok(())
    }

    fn persist_project_manifest(&self, rec: &StudioProjectRecord) {
        let dir = self.root.join(&rec.id);
        let _ = fs::create_dir_all(&dir);
        if let Ok(bytes) = serde_json::to_vec_pretty(rec) {
            let _ = write_atomic_private(&dir.join("project.json"), &bytes);
        }
    }

    /// Single source of truth for workspace folder validation across `create_project` and
    /// `set_workspace`: rejects empty paths, relative paths, `..` traversal components,
    /// non-directory files, AND symlink targets resolving to sensitive credential stores!
    fn validate_and_prepare_workspace(raw: &str) -> Result<PathBuf, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("WORKSPACE_PATH_EMPTY: workspacePath cannot be empty".to_string());
        }
        let path = Path::new(trimmed);
        if !path.is_absolute() {
            return Err("WORKSPACE_PATH_INVALID: workspacePath must be an absolute path".to_string());
        }
        if path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(
                "WORKSPACE_PATH_DENIED: Parent traversal (`..`) is not allowed in workspacePath"
                    .to_string(),
            );
        }
        if let Some(label) = DeterministicSecretRedactor::classify_sensitive_path(
            trimmed,
            CredentialDenyScope::Process,
        ) {
            return Err(format!(
                "WORKSPACE_PATH_DENIED: Refusing to attach protected credential directory ({label})"
            ));
        }
        let mut probe = path.to_path_buf();
        let mut suffix_parts = Vec::new();
        while !probe.exists() {
            let Some(name) = probe.file_name().map(|n| n.to_os_string()) else {
                break;
            };
            suffix_parts.push(name);
            let Some(parent) = probe.parent() else {
                break;
            };
            probe = parent.to_path_buf();
        }
        if probe.exists() {
            let canon_base = fs::canonicalize(&probe)
                .map_err(|e| format!("WORKSPACE_PATH_CANONICALIZE_FAILED: {e}"))?;
            let mut resolved = canon_base;
            for part in suffix_parts.into_iter().rev() {
                resolved.push(part);
            }
            let resolved_str = resolved.to_string_lossy();
            if let Some(label) = DeterministicSecretRedactor::classify_sensitive_path(
                &resolved_str,
                CredentialDenyScope::Process,
            ) {
                return Err(format!(
                    "WORKSPACE_PATH_DENIED: Symlink resolves to protected credential directory ({label})"
                ));
            }
            if resolved.exists() && !resolved.is_dir() {
                return Err("WORKSPACE_PATH_NOT_DIR: workspacePath must be a directory".to_string());
            }
            fs::create_dir_all(&resolved)
                .map_err(|e| format!("WORKSPACE_PATH_CREATE_FAILED: {e}"))?;
            return Ok(resolved);
        }
        fs::create_dir_all(path).map_err(|e| format!("WORKSPACE_PATH_CREATE_FAILED: {e}"))?;
        Ok(path.to_path_buf())
    }
}

impl IStudioProjectStore for StudioProjectStore {
    fn deliverables_root_info(&self) -> (String, String) {
        let deliv = self.current_deliverables_root();
        (
            deliv.root.to_string_lossy().to_string(),
            deliv.location_label,
        )
    }

    fn direct_chat_workspace_dir(&self) -> String {
        let deliv = self.current_deliverables_root();
        ensure_direct_chat_dir(&deliv.root)
            .to_string_lossy()
            .to_string()
    }

    fn visible_file_count(&self, workspace_path: &str) -> usize {
        let trimmed = workspace_path.trim();
        if trimmed.is_empty() {
            return 0;
        }
        count_visible_deliverables(Path::new(trimmed))
    }

    fn visible_deliverables_summary(
        &self,
        workspace_path: &str,
        limit: usize,
    ) -> (usize, Vec<serde_json::Value>) {
        let trimmed = workspace_path.trim();
        if trimmed.is_empty() {
            return (0, Vec::new());
        }
        let (total, entries) = list_visible_deliverables(Path::new(trimmed), limit);
        let values = entries
            .into_iter()
            .filter_map(|e| serde_json::to_value(e).ok())
            .collect();
        (total, values)
    }

    fn ensure_project_workspace_healthy(&self, project_id: &str) -> Option<StudioProjectRecord> {
        let key = sanitize_record_id(project_id);
        let deliv = self.current_deliverables_root();
        let mut map = lock_unpoison(&self.projects);
        let rec = map.get_mut(&key)?;
        let ws = Path::new(&rec.workspace_path);
        if !ws.is_dir() || !probe_directory_writable(ws) {
            if let Ok(recreated) = allocate_project_folder(&deliv.root, &rec.title) {
                rec.workspace_path = recreated.to_string_lossy().to_string();
                rec.updated_at_ms = now_ms();
                let saved = rec.clone();
                let _ = self.persist_index_locked(&map);
                self.persist_project_manifest(&saved);
                return Some(saved);
            }
        }
        Some(rec.clone())
    }

    fn list_projects(&self) -> Vec<StudioProjectRecord> {
        let mut list: Vec<StudioProjectRecord> = lock_unpoison(&self.projects)
            .values()
            .filter(|p| p.phase != StudioProjectPhase::Archived)
            .cloned()
            .collect();
        list.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
        list
    }

    fn get_project(&self, project_id: &str) -> Option<StudioProjectRecord> {
        let key = sanitize_record_id(project_id);
        lock_unpoison(&self.projects).get(&key).cloned()
    }

    fn find_project_by_mission_id(&self, mission_id: &str) -> Option<StudioProjectRecord> {
        let target = mission_id.trim();
        if target.is_empty() {
            return None;
        }
        lock_unpoison(&self.projects)
            .values()
            .find(|p| p.mission_id.as_deref() == Some(target))
            .cloned()
    }

    fn create_project(
        &self,
        title: &str,
        auto_promoted: bool,
        attached_workspace: Option<String>,
    ) -> Result<StudioProjectRecord, String> {
        let now = now_ms();
        let seq = PROJECT_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = format!("proj-{now}-{seq}");
        let clean_title = title.trim();
        let effective_title = if clean_title.is_empty() {
            "New Project".to_string()
        } else {
            clean_title.to_string()
        };
        let deliv = self.current_deliverables_root();
        let workspace_dir = match attached_workspace
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(custom) => Self::validate_and_prepare_workspace(custom)?,
            None => allocate_project_folder(&deliv.root, &effective_title)?,
        };
        let container_dir = self.root.join(&id);
        fs::create_dir_all(&container_dir)
            .map_err(|e| format!("Failed creating project metadata dir: {e}"))?;
        let rec = StudioProjectRecord {
            id: id.clone(),
            title: effective_title,
            phase: StudioProjectPhase::Deliberating,
            brief: String::new(),
            proposed_team: Vec::new(),
            workspace_path: workspace_dir.to_string_lossy().to_string(),
            mission_id: None,
            thread_key: format!("project-{id}-lead"),
            auto_promoted,
            created_at_ms: now,
            updated_at_ms: now,
        };
        let mut map = lock_unpoison(&self.projects);
        if map.len() >= MAX_STUDIO_PROJECTS {
            // Evict archived tombstones first; never evict an active/executing project if archived entries exist.
            let evict_key = map
                .values()
                .filter(|p| p.phase == StudioProjectPhase::Archived)
                .min_by_key(|p| p.updated_at_ms)
                .or_else(|| {
                    map.values()
                        .filter(|p| p.phase != StudioProjectPhase::Executing)
                        .min_by_key(|p| p.updated_at_ms)
                })
                .or_else(|| map.values().min_by_key(|p| p.updated_at_ms))
                .map(|p| p.id.clone());
            if let Some(oldest_key) = evict_key {
                map.remove(&oldest_key);
                // Clean up evicted manifest dir so evicted projects can NEVER resurrect on index rebuild!
                let _ = fs::remove_dir_all(self.root.join(&oldest_key));
            }
        }
        map.insert(id, rec.clone());
        self.persist_index_locked(&map)?;
        self.persist_project_manifest(&rec);
        Ok(rec)
    }

    fn update_project(&self, mut record: StudioProjectRecord) -> Result<StudioProjectRecord, String> {
        record.updated_at_ms = now_ms();
        let mut map = lock_unpoison(&self.projects);
        if !map.contains_key(&record.id) {
            return Err(format!("PROJECT_NOT_FOUND: '{}'", record.id));
        }
        map.insert(record.id.clone(), record.clone());
        self.persist_index_locked(&map)?;
        self.persist_project_manifest(&record);
        Ok(record)
    }

    fn rename_project_folder_if_managed(
        &self,
        project_id: &str,
        new_title: &str,
    ) -> Result<StudioProjectRecord, String> {
        let trimmed = new_title.trim();
        if trimmed.is_empty() {
            return Err("PROJECT_TITLE_EMPTY: Project title cannot be empty".to_string());
        }
        let deliv = self.current_deliverables_root();
        let key = sanitize_record_id(project_id);
        let mut map = lock_unpoison(&self.projects);
        let Some(rec) = map.get_mut(&key) else {
            return Err(format!("PROJECT_NOT_FOUND: '{project_id}'"));
        };
        // CRITICAL LIVE-EXECUTION SAFETY: Never rename the directory out from under running
        // specialist bot jobs (which would cause ENOENT mid-mission)! Update the UI title now;
        // the Finder folder automatically syncs when the mission settles.
        if rec.phase != StudioProjectPhase::Executing {
            if let Some(renamed_path) = rename_managed_project_folder(
                &deliv.root,
                Path::new(&rec.workspace_path),
                trimmed,
            ) {
                rec.workspace_path = renamed_path.to_string_lossy().to_string();
            }
        }
        rec.title = trimmed.to_string();
        rec.updated_at_ms = now_ms();
        let saved = rec.clone();
        self.persist_index_locked(&map)?;
        self.persist_project_manifest(&saved);
        Ok(saved)
    }

    fn set_workspace(
        &self,
        project_id: &str,
        workspace_path: &str,
    ) -> Result<StudioProjectRecord, String> {
        let resolved = Self::validate_and_prepare_workspace(workspace_path)?;
        let key = sanitize_record_id(project_id);
        let mut map = lock_unpoison(&self.projects);
        let Some(rec) = map.get_mut(&key) else {
            return Err(format!("PROJECT_NOT_FOUND: '{project_id}'"));
        };
        rec.workspace_path = resolved.to_string_lossy().to_string();
        rec.updated_at_ms = now_ms();
        let saved = rec.clone();
        self.persist_index_locked(&map)?;
        self.persist_project_manifest(&saved);
        Ok(saved)
    }

    fn archive_project(&self, project_id: &str) -> Result<bool, String> {
        let key = sanitize_record_id(project_id);
        let mut map = lock_unpoison(&self.projects);
        let Some(rec) = map.get_mut(&key) else {
            return Ok(false);
        };
        rec.phase = StudioProjectPhase::Archived;
        rec.updated_at_ms = now_ms();
        let ws_path = PathBuf::from(&rec.workspace_path);
        let saved = rec.clone();
        self.persist_index_locked(&map)?;
        self.persist_project_manifest(&saved);
        drop(map);
        // Touchless hygiene: prune ONLY completely empty placeholder folders; preserve any folder with files!
        let deliv = self.current_deliverables_root();
        let _ = prune_empty_managed_project_folder(&deliv.root, &ws_path);
        Ok(true)
    }

    fn list_direct_sessions(&self) -> Vec<DirectChatSessionRecord> {
        let mut list: Vec<DirectChatSessionRecord> = lock_unpoison(&self.direct_sessions)
            .values()
            .filter(|s| !s.archived)
            .cloned()
            .collect();
        list.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
        list
    }

    fn get_direct_session(&self, session_id: &str) -> Option<DirectChatSessionRecord> {
        let key = sanitize_record_id(session_id);
        lock_unpoison(&self.direct_sessions).get(&key).cloned()
    }

    fn create_direct_session(&self, title: &str) -> Result<DirectChatSessionRecord, String> {
        let now = now_ms();
        let seq = DIRECT_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = format!("chat-{now}-{seq}");
        let clean = title.trim();
        let rec = DirectChatSessionRecord {
            id: id.clone(),
            title: if clean.is_empty() {
                "New Chat".to_string()
            } else {
                clean.to_string()
            },
            thread_key: format!("direct-{id}"),
            workspace_path: self.direct_chat_workspace_dir(),
            archived: false,
            created_at_ms: now,
            updated_at_ms: now,
        };
        let mut map = lock_unpoison(&self.direct_sessions);
        if map.len() >= MAX_DIRECT_SESSIONS {
            let evict_key = map
                .values()
                .filter(|s| s.archived)
                .min_by_key(|s| s.updated_at_ms)
                .or_else(|| map.values().min_by_key(|s| s.updated_at_ms))
                .map(|s| s.id.clone());
            if let Some(oldest_key) = evict_key {
                map.remove(&oldest_key);
                // Clean up evicted manifest dir so evicted projects can NEVER resurrect on index rebuild!
                let _ = fs::remove_dir_all(self.root.join(&oldest_key));
            }
        }
        map.insert(id, rec.clone());
        self.persist_direct_index_locked(&map)?;
        Ok(rec)
    }

    fn update_direct_session(
        &self,
        mut record: DirectChatSessionRecord,
    ) -> Result<DirectChatSessionRecord, String> {
        record.updated_at_ms = now_ms();
        let mut map = lock_unpoison(&self.direct_sessions);
        if !map.contains_key(&record.id) {
            return Err(format!("DIRECT_SESSION_NOT_FOUND: '{}'", record.id));
        }
        map.insert(record.id.clone(), record.clone());
        self.persist_direct_index_locked(&map)?;
        Ok(record)
    }

    fn rename_direct_session(
        &self,
        session_id: &str,
        new_title: &str,
    ) -> Result<DirectChatSessionRecord, String> {
        let trimmed = new_title.trim();
        if trimmed.is_empty() {
            return Err("DIRECT_TITLE_EMPTY: Chat title cannot be empty".to_string());
        }
        let key = sanitize_record_id(session_id);
        let mut map = lock_unpoison(&self.direct_sessions);
        let Some(rec) = map.get_mut(&key) else {
            return Err(format!("DIRECT_SESSION_NOT_FOUND: '{session_id}'"));
        };
        rec.title = trimmed.chars().take(80).collect();
        rec.updated_at_ms = now_ms();
        let saved = rec.clone();
        self.persist_direct_index_locked(&map)?;
        Ok(saved)
    }

    fn archive_direct_session(&self, session_id: &str) -> Result<bool, String> {
        let key = sanitize_record_id(session_id);
        let mut map = lock_unpoison(&self.direct_sessions);
        let Some(rec) = map.get_mut(&key) else {
            return Ok(false);
        };
        rec.archived = true;
        rec.updated_at_ms = now_ms();
        self.persist_direct_index_locked(&map)?;
        Ok(true)
    }

    fn all_retained_thread_keys(&self) -> std::collections::BTreeSet<String> {
        let mut keys = std::collections::BTreeSet::new();
        for p in lock_unpoison(&self.projects).values() {
            keys.insert(p.thread_key.clone());
        }
        for s in lock_unpoison(&self.direct_sessions).values() {
            keys.insert(s.thread_key.clone());
        }
        keys
    }

    fn sweep_storage_hygiene(&self) -> serde_json::Value {
        let deliv = self.current_deliverables_root();
        let (retained_ids, active_workspaces): (std::collections::HashSet<String>, std::collections::HashSet<PathBuf>) = {
            let map = lock_unpoison(&self.projects);
            let ids = map.keys().cloned().collect();
            let ws = map
                .values()
                .filter(|p| p.phase != StudioProjectPhase::Archived)
                .map(|p| fs::canonicalize(&p.workspace_path).unwrap_or_else(|_| PathBuf::from(&p.workspace_path)))
                .collect();
            (ids, ws)
        };
        let quarantine_pruned = prune_excess_quarantine_files(&self.root, 8);
        let orphan_manifests_removed = sweep_orphan_project_manifests(&self.root, &retained_ids);
        let (stale_probes_removed, empty_orphan_folders_pruned) =
            sweep_stale_probes_and_empty_orphans(&deliv.root, &active_workspaces, 60);
        serde_json::json!({
            "quarantinePruned": quarantine_pruned,
            "orphanManifestsRemoved": orphan_manifests_removed,
            "staleProbesRemoved": stale_probes_removed,
            "emptyOrphanFoldersPruned": empty_orphan_folders_pruned
        })
    }
}

impl IStudioProjectStoreAdapter for StudioProjectStore {}
