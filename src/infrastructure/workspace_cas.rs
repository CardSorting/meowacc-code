// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::IWorkspaceSnapshotCas;
use crate::domain::types::tick_result::{FileChangeReceipt, TurnReceipt};
use crate::infrastructure::search_tools::is_ignored_dir;
use crate::plumbing::gitignore_prune::{is_gitignore_pruned_dir, is_gitignore_pruned_rel_path, parse_gitignore_ignored_dirs};
use crate::infrastructure::workspace_cas_codec::{
    decode_blob_to_vec_bounded, stream_hash_opened_file,
};
use crate::infrastructure::workspace_cas_storage::{
    acquire_cas_lock, acquire_cas_shared_lock, append_turn_receipt_locked, is_valid_sha256_hex,
    load_manifests_with_paths, load_recent_receipts_bounded, reconcile_cas_locked,
    reconcile_cas_with_pins_locked, reject_if_symlink, CasSharedLock,
};
pub use crate::infrastructure::workspace_cas_storage::{
    CasFileEntry, CasReconcileStats, CasSnapshotManifest, MAX_RECEIPTS_BYTES, MAX_STORED_SNAPSHOTS,
    MAX_WORKSPACE_CAS_BYTES,
};
use crate::infrastructure::workspace_fs_confined::{ConfinedLeafState, ConfinedWorkspaceDir};
use crate::infrastructure::workspace_restore_tx::{
    has_pending_restore_tx_journal, recover_restore_tx_journal,
};
use crate::plumbing::hash_and_math::fnv1a_32;
use crate::plumbing::secret_redactor::{CredentialDenyScope, DeterministicSecretRedactor};
use crate::plumbing::text_tokens::render_unified_diff_with_stats;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_CAS_TRACKED_FILES: usize = 25_000;
pub const MAX_SINGLE_BLOB_BYTES: u64 = 2 * 1024 * 1024;
const MAX_DIFF_TEXT_BYTES: u64 = 2 * 1024 * 1024;

/// Pure-Rust Streaming Transactional Content-Addressable Workspace Snapshot Store (`CAS`).
/// - Ingestion: bounded-memory streaming with pre-write `CasBudgetLedger` reservations, descriptor-relative
///   workspace walking (`ConfinedWorkspaceDir`), and per-file `FileIdentity` mutation detection.
///   Note: snapshot capture provides cooperative isolation under `CasLock` and per-file consistency against
///   uncooperative writers; it does NOT provide cross-file point-in-time snapshot isolation against uncooperative writers.
/// - Restoration & Undo: single-pass verified staging + WAL-ordered 5-state FSM (`RestoreTxJournal`) + POSIX `*at` confinement.
/// - Visibility: per-file atomicity (`linkat` backups + `renameat`) and cooperative reader isolation (`CasSharedLock` / `read_transaction`);
///   uncooperative external POSIX readers on an in-place directory can observe mixed generations during multi-file publication.
/// - Identity: canonical `SHA-256(original uncompressed bytes)`, versioned `HCASOBJ` v1 + legacy raw compatible.
pub struct WorkspaceSnapshotCas {
    pub(crate) workspace_root: PathBuf,
    pub(crate) cas_root: PathBuf,
    pub(crate) snapshots: Vec<CasSnapshotManifest>,
    pub(crate) max_cas_bytes: u64,
    pub(crate) max_receipts_bytes: u64,
    pub(crate) max_single_blob_bytes: u64,
}

impl WorkspaceSnapshotCas {
    pub fn open(workspace_root: &Path) -> Self {
        let canonical_ws = workspace_root
            .canonicalize()
            .unwrap_or_else(|_| workspace_root.to_path_buf());
        let ws_hash = format!(
            "{:08x}",
            fnv1a_32(canonical_ws.to_string_lossy().as_bytes())
        );
        let base_state =
            crate::infrastructure::workspace_state_dir::state_root_for_workspace(&canonical_ws);
        let cas_root = base_state.join("workspaces").join(ws_hash);
        let blobs_dir = cas_root.join("blobs");
        let manifests_dir = cas_root.join("manifests");
        if reject_if_symlink(&cas_root).is_ok()
            && reject_if_symlink(&blobs_dir).is_ok()
            && reject_if_symlink(&manifests_dir).is_ok()
        {
            let _ = fs::create_dir_all(&blobs_dir);
            let _ = fs::create_dir_all(&manifests_dir);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if reject_if_symlink(&cas_root).is_ok() {
                    let _ = fs::set_permissions(&cas_root, fs::Permissions::from_mode(0o700));
                }
            }
            crate::infrastructure::workspace_state_dir::stamp_workspace_origin_jsonb_if_missing(
                &cas_root,
                &canonical_ws,
            );
        }
        let snapshots = match acquire_cas_lock(&cas_root) {
            Ok(lock) => {
                // D4 fix: pin `workspace_root` via ConfinedWorkspaceDir so startup recovery can NEVER
                // be redirected to an unrelated directory named inside a crafted journal!
                let confined = ConfinedWorkspaceDir::open(workspace_root).ok();
                match reconcile_cas_locked(
                    &cas_root,
                    confined.as_ref(),
                    MAX_STORED_SNAPSHOTS,
                    &lock,
                ) {
                    Ok((manifests, _)) => manifests.into_iter().map(|(_, m)| m).collect(),
                    Err(_) => Self::load_existing_manifests(&cas_root),
                }
            }
            Err(_) => Self::load_existing_manifests(&cas_root),
        };
        Self {
            workspace_root: workspace_root.to_path_buf(),
            cas_root,
            snapshots,
            max_cas_bytes: MAX_WORKSPACE_CAS_BYTES,
            max_receipts_bytes: MAX_RECEIPTS_BYTES,
            max_single_blob_bytes: MAX_SINGLE_BLOB_BYTES,
        }
    }

    pub fn with_max_cas_bytes(mut self, max_bytes: u64) -> Self {
        self.max_cas_bytes = max_bytes;
        self
    }
    pub fn with_max_receipts_bytes(mut self, max_bytes: u64) -> Self {
        self.max_receipts_bytes = max_bytes;
        self
    }
    pub fn with_max_single_blob_bytes(mut self, max_bytes: u64) -> Self {
        self.max_single_blob_bytes = max_bytes;
        self
    }
    pub fn cas_root(&self) -> &Path {
        &self.cas_root
    }
    pub fn snapshots(&self) -> &[CasSnapshotManifest] {
        &self.snapshots
    }
    pub fn earliest_snapshot_id(&self) -> Option<&str> {
        self.snapshots.first().map(|s| s.id.as_str())
    }
    pub fn latest_snapshot_id(&self) -> Option<&str> {
        self.snapshots.last().map(|s| s.id.as_str())
    }

    pub fn reconcile(&mut self) -> Result<CasReconcileStats, String> {
        let lock = acquire_cas_lock(&self.cas_root)?;
        let confined = ConfinedWorkspaceDir::open(&self.workspace_root)?;
        let recovered = recover_restore_tx_journal(&self.cas_root, Some(&confined))?;
        let (manifests, mut stats) = reconcile_cas_with_pins_locked(
            &self.cas_root,
            Some(&confined),
            MAX_STORED_SNAPSHOTS,
            &HashSet::new(),
            &HashSet::new(),
            false,
            &lock,
        )?;
        stats.tmp_restore_files_removed = stats.tmp_restore_files_removed.saturating_add(recovered);
        self.snapshots = manifests.into_iter().map(|(_, m)| m).collect();
        Ok(stats)
    }

    /// Acquires a shared cooperative lock (`LOCK_SH`) after ensuring no unrecovered crash journal exists.
    /// If a crashed restore journal is found, upgrades cleanly to `LOCK_EX` to complete recovery (or fails closed
    /// on corruption) before re-acquiring `LOCK_SH`. Cooperating readers therefore NEVER observe a torn state.
    fn acquire_clean_shared_lock(&self) -> Result<(CasSharedLock, ConfinedWorkspaceDir), String> {
        loop {
            let shared = acquire_cas_shared_lock(&self.cas_root)?;
            if !has_pending_restore_tx_journal(&self.cas_root)? {
                let confined = ConfinedWorkspaceDir::open(&self.workspace_root)?;
                return Ok((shared, confined));
            }
            drop(shared);
            let _excl = acquire_cas_lock(&self.cas_root)?;
            let confined = ConfinedWorkspaceDir::open(&self.workspace_root)?;
            recover_restore_tx_journal(&self.cas_root, Some(&confined))?;
        }
    }

    /// Executes a cooperating read transaction under shared `CasSharedLock` (`flock(LOCK_SH)`)
    /// and a descriptor-pinned `ConfinedWorkspaceDir`. Cooperating readers never observe
    /// mixed generations during in-flight or crashed restore/undo transactions.
    pub fn read_transaction<T, F>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&ConfinedWorkspaceDir) -> Result<T, String>,
    {
        let (_shared, confined) = self.acquire_clean_shared_lock()?;
        f(&confined)
    }

    /// Executes a cooperating write operation (e.g. VFS `/commit`, journal fallback) serialized
    /// under exclusive `CasLock` after ensuring any pending `RestoreTxJournal` is recovered first.
    pub fn execute_under_exclusive_lock<T, F>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&ConfinedWorkspaceDir) -> Result<T, String>,
    {
        let _lock = acquire_cas_lock(&self.cas_root)?;
        let confined = ConfinedWorkspaceDir::open(&self.workspace_root)?;
        recover_restore_tx_journal(&self.cas_root, Some(&confined))?;
        f(&confined)
    }

    pub fn append_turn_receipt(&self, receipt: &TurnReceipt) {
        if let Ok(lock) = acquire_cas_lock(&self.cas_root) {
            let _ =
                append_turn_receipt_locked(&self.cas_root, receipt, self.max_receipts_bytes, &lock);
        }
    }

    pub fn load_recent_receipts(&self, limit: usize) -> Vec<TurnReceipt> {
        let Ok(_shared) = acquire_cas_shared_lock(&self.cas_root) else {
            return Vec::new();
        };
        load_recent_receipts_bounded(&self.cas_root, limit)
    }

    /// Atomically rewrites `receipts.jsonl` under exclusive `CasLock` (used on `/undo` and rewind to prevent zombie receipts after restart).
    pub fn rewrite_turn_receipts(&self, receipts: &[TurnReceipt]) {
        let Ok(_lock) = acquire_cas_lock(&self.cas_root) else {
            return;
        };
        let path = self.cas_root.join("receipts.jsonl");
        let tmp = self
            .cas_root
            .join(format!("receipts.jsonl.tmp.{}", std::process::id()));
        let mut buf = String::new();
        for r in receipts {
            if let Ok(line) = serde_json::to_string(r) {
                buf.push_str(&line);
                buf.push('\n');
            }
        }
        if fs::write(&tmp, buf.as_bytes()).is_ok() && fs::rename(&tmp, &path).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }

    fn load_existing_manifests(cas_root: &Path) -> Vec<CasSnapshotManifest> {
        load_manifests_with_paths(cas_root)
            .into_iter()
            .map(|(_, m)| m)
            .collect()
    }

    pub(crate) fn blob_path(&self, sha256: &str) -> PathBuf {
        self.cas_root.join("blobs").join(sha256)
    }

    /// Descriptor-relative workspace tree enumeration via `ConfinedWorkspaceDir::walk_regular_files_confined`
    /// (`dup` + `fdopendir` + `readdir` + `openat(O_NOFOLLOW)` + `st_dev == root_dev`). Zero `fs::read_dir` calls.
    pub(crate) fn collect_workspace_files(
        &self,
        confined: &ConfinedWorkspaceDir,
    ) -> Result<Vec<(String, u64)>, String> {
        let (gi_dirs, gi_prefixes) = fs::read_to_string(self.workspace_root.join(".gitignore"))
            .ok()
            .filter(|s| s.len() <= 64 * 1024)
            .map(|s| parse_gitignore_ignored_dirs(&s))
            .unwrap_or_default();
        confined.walk_regular_files_confined(
            14,
            MAX_CAS_TRACKED_FILES,
            self.max_single_blob_bytes,
            &|name: &str| {
                is_ignored_dir(name)
                    || is_gitignore_pruned_dir(name, &gi_dirs, &gi_prefixes)
                    || name.contains(".heav3ns-cas-tmp-")
                    || matches!(name, ".build" | ".heav3ns" | ".codewhale" | ".joy-state")
            },
            &|rel: &str| {
                is_gitignore_pruned_rel_path(rel, &gi_prefixes)
                    || DeterministicSecretRedactor::classify_sensitive_path(
                        rel,
                        CredentialDenyScope::ModelContext,
                    )
                    .is_some()
            },
        )
    }

    fn scan_working_tree_hashes(
        &self,
        confined: &ConfinedWorkspaceDir,
    ) -> Result<BTreeMap<String, CasFileEntry>, String> {
        let mut tree = BTreeMap::new();
        for (rel, _) in self.collect_workspace_files(confined)? {
            match confined.inspect_leaf(&rel) {
                Ok(ConfinedLeafState::RegularFile(mut f, meta)) => {
                    if meta.len() > self.max_single_blob_bytes {
                        continue;
                    }
                    let (sha256, size) = stream_hash_opened_file(&mut f)?;
                    if size <= self.max_single_blob_bytes {
                        tree.insert(rel, CasFileEntry { sha256, size });
                    }
                }
                Ok(_) => continue,
                Err(e) if e.contains("CAS_CONFINEMENT_SYMLINK") => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(tree)
    }

    fn find_manifest(&self, id: &str) -> Option<CasSnapshotManifest> {
        // C11-D1: Always consult authoritative on-disk validated manifests under lock; never serve evicted RAM cache.
        load_manifests_with_paths(&self.cas_root)
            .into_iter()
            .map(|(_, m)| m)
            .find(|s| s.id == id)
    }
}

impl IWorkspaceSnapshotCas for WorkspaceSnapshotCas {
    fn capture_snapshot(&mut self, label: &str, turn_number: u64) -> Result<String, String> {
        let lock = acquire_cas_lock(&self.cas_root)?;
        self.capture_snapshot_locked(label, turn_number, &lock)
    }

    fn diff_between(
        &self,
        base_id: &str,
        target_id: Option<&str>,
    ) -> Result<(Vec<FileChangeReceipt>, String), String> {
        let (_lock, confined) = self.acquire_clean_shared_lock()?;
        let base = self
            .find_manifest(base_id)
            .ok_or_else(|| format!("Snapshot '{base_id}' not found"))?;
        let target_entries: BTreeMap<String, CasFileEntry> = if let Some(tid) = target_id {
            self.find_manifest(tid)
                .ok_or_else(|| format!("Target snapshot '{tid}' not found"))?
                .files
        } else {
            self.scan_working_tree_hashes(&confined)?
        };

        let mut all_paths: BTreeSet<String> = base.files.keys().cloned().collect();
        all_paths.extend(target_entries.keys().cloned());
        let mut receipts = Vec::new();
        let mut unified_chunks = Vec::new();

        for path in all_paths {
            let (b_entry, t_entry) = (base.files.get(&path), target_entries.get(&path));
            if let (Some(b), Some(t)) = (b_entry, t_entry) {
                if b.sha256 == t.sha256 {
                    continue;
                }
            }
            let old_bytes = match b_entry {
                Some(b) => {
                    if !is_valid_sha256_hex(&b.sha256) {
                        return Err(format!(
                            "CAS_MANIFEST_INVALID: invalid blob sha256 '{}' for '{path}'",
                            b.sha256
                        ));
                    }
                    Some(decode_blob_to_vec_bounded(
                        &self.blob_path(&b.sha256),
                        &b.sha256,
                        Some(b.size),
                        MAX_DIFF_TEXT_BYTES,
                    )?)
                }
                None => None,
            };
            let new_bytes = match t_entry {
                Some(t) if target_id.is_some() => {
                    if !is_valid_sha256_hex(&t.sha256) {
                        return Err(format!(
                            "CAS_MANIFEST_INVALID: invalid blob sha256 '{}' for '{path}'",
                            t.sha256
                        ));
                    }
                    Some(decode_blob_to_vec_bounded(
                        &self.blob_path(&t.sha256),
                        &t.sha256,
                        Some(t.size),
                        MAX_DIFF_TEXT_BYTES,
                    )?)
                }
                Some(_) => confined.read_regular_file_bounded(&path, MAX_DIFF_TEXT_BYTES)?,
                None => None,
            };
            let old_str = old_bytes
                .as_deref()
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            let new_str = new_bytes
                .as_deref()
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            let (diff_chunk, added, removed) =
                render_unified_diff_with_stats(&path, &old_str, &new_str);
            unified_chunks.push(diff_chunk);
            let (kind, after_hash) = match (b_entry, t_entry) {
                (None, Some(t)) => (
                    "added",
                    crate::plumbing::text_tokens::safe_utf8_prefix(&t.sha256, 8).to_string(),
                ),
                (Some(_), None) => ("deleted", "00000000".to_string()),
                (Some(_), Some(t)) => (
                    "modified",
                    crate::plumbing::text_tokens::safe_utf8_prefix(&t.sha256, 8).to_string(),
                ),
                (None, None) => continue,
            };
            receipts.push(FileChangeReceipt {
                path,
                kind: kind.to_string(),
                lines_added: added,
                lines_removed: removed,
                after_hash,
            });
        }
        Ok((receipts, unified_chunks.join("\n")))
    }

    fn undo_turn_changes(
        &mut self,
        pre_turn_id: &str,
        post_turn_id: &str,
        force: bool,
    ) -> Result<Vec<String>, String> {
        let lock = acquire_cas_lock(&self.cas_root)?;
        let confined = ConfinedWorkspaceDir::open(&self.workspace_root)?;
        recover_restore_tx_journal(&self.cas_root, Some(&confined))?;
        let pre = self
            .find_manifest(pre_turn_id)
            .ok_or_else(|| format!("Pre-turn snapshot '{pre_turn_id}' not found"))?;
        let post = self
            .find_manifest(post_turn_id)
            .ok_or_else(|| format!("Post-turn snapshot '{post_turn_id}' not found"))?;

        let mut touched_paths = BTreeSet::new();
        for p in pre.files.keys().chain(post.files.keys()) {
            if pre.files.get(p).map(|e| e.sha256.as_str())
                != post.files.get(p).map(|e| e.sha256.as_str())
            {
                touched_paths.insert(p.clone());
            }
        }
        if touched_paths.is_empty() {
            return Ok(Vec::new());
        }

        let mut required_old: BTreeMap<String, Option<String>> = BTreeMap::new();
        if !force {
            for rel in &touched_paths {
                required_old.insert(rel.clone(), post.files.get(rel).map(|e| e.sha256.clone()));
                let disk_sha = match confined.inspect_leaf(rel) {
                    Ok(ConfinedLeafState::RegularFile(mut f, _)) => {
                        Some(stream_hash_opened_file(&mut f)?.0)
                    }
                    Ok(ConfinedLeafState::Absent) => None,
                    Ok(ConfinedLeafState::Symlink) => {
                        return Err(format!(
                            "WouldBlock: '{rel}' is or traverses a symlink; refusing CAS undo."
                        ));
                    }
                    Err(e) if e.contains("CAS_CONFINEMENT_SYMLINK") => {
                        return Err(format!(
                            "WouldBlock: '{rel}' is or traverses a symlink; refusing CAS undo."
                        ));
                    }
                    Ok(_) => None,
                    Err(e) => return Err(e),
                };
                match (post.files.get(rel), disk_sha) {
                    (Some(expected), Some(actual_sha)) if actual_sha != expected.sha256 => {
                        return Err(format!("WouldBlock: '{rel}' was modified after the turn completed. Use `/undo --force` or `/restore {pre_turn_id}` to overwrite external edits."));
                    }
                    (None, Some(_)) => {
                        return Err(format!("WouldBlock: '{rel}' was re-created externally after the turn deleted it. Use `/undo --force` to overwrite."));
                    }
                    (Some(_), None) => {
                        return Err(format!("WouldBlock: '{rel}' was deleted externally after the turn modified it. Use `/undo --force` to restore anyway."));
                    }
                    _ => {}
                }
            }
        }

        let mut to_restore = Vec::new();
        let mut to_remove = Vec::new();
        for rel in touched_paths {
            if let Some(pre_entry) = pre.files.get(&rel) {
                to_restore.push((rel, pre_entry.clone()));
            } else {
                to_remove.push(rel);
            }
        }

        let pinned_ids = vec![pre.id.clone(), post.id.clone()];
        let pinned_blobs: Vec<String> = pre
            .files
            .values()
            .chain(post.files.values())
            .map(|e| e.sha256.clone())
            .collect();
        self.execute_one_pass_restore_tx(
            &confined,
            &format!("pre-undo:{post_turn_id}"),
            post.turn_number,
            &to_remove,
            &to_restore,
            &pinned_ids,
            &pinned_blobs,
            if force { None } else { Some(&required_old) },
            &lock,
        )
    }

    fn restore_full_snapshot(&mut self, snapshot_id: &str) -> Result<Vec<String>, String> {
        let lock = acquire_cas_lock(&self.cas_root)?;
        let confined = ConfinedWorkspaceDir::open(&self.workspace_root)?;
        recover_restore_tx_journal(&self.cas_root, Some(&confined))?;
        let target = self
            .find_manifest(snapshot_id)
            .ok_or_else(|| format!("Snapshot '{snapshot_id}' not found"))?;
        let live = self.scan_working_tree_hashes(&confined)?;

        let mut to_restore: Vec<(String, CasFileEntry)> = Vec::new();
        for (rel, t_entry) in &target.files {
            if live
                .get(rel)
                .map(|l| l.sha256 != t_entry.sha256)
                .unwrap_or(true)
            {
                to_restore.push((rel.clone(), t_entry.clone()));
            }
        }
        let mut to_remove: Vec<String> = Vec::new();
        for rel in live.keys() {
            if !target.files.contains_key(rel) {
                to_remove.push(rel.clone());
            }
        }

        let pinned_ids = vec![target.id.clone()];
        let pinned_blobs: Vec<String> = target.files.values().map(|e| e.sha256.clone()).collect();
        self.execute_one_pass_restore_tx(
            &confined,
            &format!("pre-restore:{snapshot_id}"),
            target.turn_number,
            &to_remove,
            &to_restore,
            &pinned_ids,
            &pinned_blobs,
            None,
            &lock,
        )
    }

    fn snapshots(&self) -> &[CasSnapshotManifest] {
        WorkspaceSnapshotCas::snapshots(self)
    }

    fn earliest_snapshot_id(&self) -> Option<&str> {
        WorkspaceSnapshotCas::earliest_snapshot_id(self)
    }

    fn latest_snapshot_id(&self) -> Option<&str> {
        WorkspaceSnapshotCas::latest_snapshot_id(self)
    }

    fn reconcile(&mut self) -> Result<CasReconcileStats, String> {
        WorkspaceSnapshotCas::reconcile(self)
    }

    fn prune_stale_snapshots(
        &mut self,
        max_age_ms: u64,
        keep_min_snapshots: usize,
    ) -> Result<CasReconcileStats, String> {
        WorkspaceSnapshotCas::prune_stale_snapshots(self, max_age_ms, keep_min_snapshots)
    }

    fn append_turn_receipt(&self, receipt: &TurnReceipt) {
        WorkspaceSnapshotCas::append_turn_receipt(self, receipt)
    }

    fn load_recent_receipts(&self, limit: usize) -> Vec<TurnReceipt> {
        WorkspaceSnapshotCas::load_recent_receipts(self, limit)
    }

    fn rewrite_turn_receipts(&self, receipts: &[TurnReceipt]) {
        WorkspaceSnapshotCas::rewrite_turn_receipts(self, receipts)
    }

    fn commit_vfs_under_exclusive_lock(
        &mut self,
        vfs: &mut dyn crate::domain::interfaces::ISessionVfs,
        workspace_root: &Path,
    ) -> Result<Vec<String>, String> {
        self.execute_under_exclusive_lock(|_| vfs.commit_all_in(workspace_root))
    }

    fn rollback_journal_under_exclusive_lock(
        &mut self,
        journal: &mut dyn crate::domain::interfaces::ITransactionJournal,
        turn_id: Option<&str>,
        use_turn_rollback: bool,
    ) -> Result<crate::domain::types::tool_schedule::RollbackResult, String> {
        self.execute_under_exclusive_lock(|_| {
            Ok(if use_turn_rollback {
                journal.rollback_turn(turn_id)
            } else {
                journal.rollback_last()
            })
        })
    }
}
