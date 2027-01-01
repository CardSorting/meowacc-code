// [LAYER: INFRASTRUCTURE]
use crate::infrastructure::workspace_cas_codec::{
    stage_restore_blob_to_opened_file, stream_hash_opened_file,
};
use crate::infrastructure::workspace_cas_tx::{cas_fault_check, cas_telemetry, open_file_nofollow};
use crate::infrastructure::workspace_fs_confined::{ConfinedLeafState, ConfinedWorkspaceDir};
pub use crate::infrastructure::workspace_restore_journal::{
    cleanup_journal_tmp_files, has_pending_restore_tx_journal, persist_restore_tx_journal,
    persist_restore_tx_journal_checked, remove_restore_tx_journal, validate_restore_tx_journal,
    DestinationInventoryEntry, JournalPersistError, RestoreTxJournal, RestoreTxState,
    RESTORE_TX_JOURNAL_NAME, RESTORE_TX_JOURNAL_VERSION,
};
use crate::plumbing::hash_and_math::now_ms;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::Path;

fn parent_rel_dir(rel: &str) -> String {
    rel.rsplit_once('/').map_or("", |(p, _)| p).to_string()
}

fn insert_created_dir_and_parents(dir: &str, dirty: &mut BTreeSet<String>) {
    dirty.insert(dir.to_string());
    dirty.insert(parent_rel_dir(dir));
}

/// Unconditionally collects `""` and ALL ancestor directory prefixes of every entry and `created_dirs`
/// entry so that even on a resumed recovery attempt (after an earlier attempt crashed before `sync_rel_dir`),
/// every intermediate directory created/modified by earlier attempts is durably synced BEFORE journal deletion!
fn collect_all_recovery_sync_dirs(journal: &RestoreTxJournal, dirty_dirs: &mut BTreeSet<String>) {
    dirty_dirs.insert(String::new());
    for entry in &journal.entries {
        let mut cur = parent_rel_dir(&entry.rel_path);
        while !cur.is_empty() {
            dirty_dirs.insert(cur.clone());
            cur = parent_rel_dir(&cur);
        }
    }
    for d in &journal.created_dirs {
        let mut cur = parent_rel_dir(d);
        while !cur.is_empty() {
            dirty_dirs.insert(cur.clone());
            cur = parent_rel_dir(&cur);
        }
    }
}

fn sync_recovery_dirs(
    confined: &ConfinedWorkspaceDir,
    dirty_dirs: &BTreeSet<String>,
) -> Result<(), String> {
    for dir in dirty_dirs {
        match confined.sync_rel_dir(dir) {
            Ok(()) => {}
            // Pruned directories or file-replaced ancestors cannot be opened as dirs; root "" is always synced.
            Err(e)
                if !dir.is_empty()
                    && (e.starts_with("CAS_CONFINEMENT_ENOENT:")
                        || e.starts_with("CAS_CONFINEMENT_NOTDIR:")) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Cleans up `Staged` temps on pre-backup abort, gating journal deletion strictly on all unlinks
/// AND `sync_rel_dir("")` succeeding so no staged temp can ever be permanently orphaned.
fn abort_staged_cleanup(cas_root: &Path, confined: &ConfinedWorkspaceDir, staged_ok: &[String]) {
    let mut all_clean = true;
    for prev in staged_ok {
        if confined.unlink_file_confined(prev).is_err() {
            all_clean = false;
        }
    }
    if all_clean && confined.sync_rel_dir("").is_ok() {
        let _ = remove_restore_tx_journal(cas_root);
    }
}

/// Idempotent, identity-verifying crash recovery for `RestoreTxJournal`.
/// Fails closed on corrupted/truncated/contradictory journal JSON or workspace root `(dev, ino)` mismatch.
pub fn recover_restore_tx_journal(
    cas_root: &Path,
    confined_opt: Option<&ConfinedWorkspaceDir>,
) -> Result<usize, String> {
    let mut actions = cleanup_journal_tmp_files(cas_root);
    let journal_path = cas_root.join(RESTORE_TX_JOURNAL_NAME);
    let meta = match fs::symlink_metadata(&journal_path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(actions),
        Err(e) => return Err(format!("CAS_JOURNAL_UNREADABLE: {e}")),
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("CAS_JOURNAL_CORRUPT: restore journal is not a regular file".to_string());
    }
    let mut raw = String::new();
    open_file_nofollow(&journal_path)
        .and_then(|mut f| f.read_to_string(&mut raw))
        .map_err(|e| format!("CAS_JOURNAL_UNREADABLE: {e}"))?;
    let mut journal: RestoreTxJournal = serde_json::from_str(&raw).map_err(|e| {
        format!("CAS_JOURNAL_CORRUPT: invalid or truncated restore journal JSON: {e}")
    })?;
    validate_restore_tx_journal(&journal)?;

    let owned_confined;
    let confined = match confined_opt {
        Some(c) => c,
        None => {
            owned_confined = ConfinedWorkspaceDir::open(&journal.workspace_root)?;
            &owned_confined
        }
    };
    confined.verify_root_identity(Some(journal.root_id))?;

    let mut dirty_dirs: BTreeSet<String> = BTreeSet::new();
    match journal.state {
        RestoreTxState::Staged => {
            for entry in &journal.entries {
                if let Some(ref tmp) = entry.staged_tmp_rel {
                    cas_fault_check("tx_recovery_staged_step")?;
                    if confined.unlink_file_confined(tmp)? {
                        dirty_dirs.insert(parent_rel_dir(tmp));
                        actions += 1;
                    }
                }
            }
        }
        RestoreTxState::BackedUp | RestoreTxState::Publishing | RestoreTxState::RollingBack => {
            if journal.state != RestoreTxState::RollingBack {
                journal.state = RestoreTxState::RollingBack;
                persist_restore_tx_journal(cas_root, &journal)?;
            }
            cas_fault_check("tx_recovery_rollback")?;
            actions += rollback_entries_confined(confined, &journal, &mut dirty_dirs)?;
        }
        RestoreTxState::Committed => {
            // `Committed` is the durable linearization point (persisted ONLY after every target rename
            // and dirty/created directory fsync completed). Legitimate post-commit user edits are valid,
            // so post-commit recovery MUST NEVER brick on live target hashes — it strictly cleans up
            // validated private `.heav3ns-cas-tmp-*` backups/temps and removes the journal!
            for entry in &journal.entries {
                if let Some(ref bak) = entry.backup_tmp_rel {
                    cas_fault_check("tx_recovery_committed_step")?;
                    if confined.unlink_file_confined(bak)? {
                        dirty_dirs.insert(parent_rel_dir(bak));
                        actions += 1;
                    }
                }
                if let Some(ref tmp) = entry.staged_tmp_rel {
                    if confined.unlink_file_confined(tmp)? {
                        dirty_dirs.insert(parent_rel_dir(tmp));
                        actions += 1;
                    }
                }
            }
        }
    }

    // D1 fix: unconditionally sync root + all entry/created_dir parents even on resumed recovery attempts!
    cas_fault_check("tx_recovery_pre_sync")?;
    collect_all_recovery_sync_dirs(&journal, &mut dirty_dirs);
    sync_recovery_dirs(confined, &dirty_dirs)?;
    remove_restore_tx_journal(cas_root)?;
    Ok(actions)
}

/// Deterministically rolls back an uncommitted transaction (`BackedUp`/`Publishing`/`RollingBack`)
/// to 100% Old Generation. Never destroys an existing file before its backup is verified, and
/// propagates every confinement/unlink/sync error instead of silently deleting the journal.
pub fn rollback_entries_confined(
    confined: &ConfinedWorkspaceDir,
    journal: &RestoreTxJournal,
    dirty_dirs: &mut BTreeSet<String>,
) -> Result<usize, String> {
    let mut actions = 0usize;
    let mut first_err: Option<String> = None;

    // 1. Remove newly added files (entries WITHOUT a backup!) ONLY if content matches uncommitted `target_sha256`,
    //    and remove staged temp files. Do NOT destructively unlink backed-up destinations before Step 3!
    for entry in &journal.entries {
        if entry.backup_tmp_rel.is_none() {
            if let Some(ref tgt_sha) = entry.target_sha256 {
                cas_fault_check("tx_recovery_step1")?;
                match confined.inspect_leaf(&entry.rel_path) {
                    Ok(ConfinedLeafState::RegularFile(mut f, _)) => {
                        match stream_hash_opened_file(&mut f) {
                            Ok((actual_sha, _)) if actual_sha == *tgt_sha => {
                                drop(f);
                                match confined.unlink_file_confined(&entry.rel_path) {
                                    Ok(true) => {
                                        dirty_dirs.insert(parent_rel_dir(&entry.rel_path));
                                        actions += 1;
                                    }
                                    Ok(false) => {}
                                    Err(e) => {
                                        if first_err.is_none() {
                                            first_err = Some(e);
                                        }
                                    }
                                }
                            }
                            Ok(_) => {}
                            Err(e) => {
                                if first_err.is_none() {
                                    first_err = Some(e);
                                }
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(e) if e.contains("CAS_CONFINEMENT_NOTDIR") => {}
                    Err(e) => {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                }
            }
        }
        if let Some(ref tmp) = entry.staged_tmp_rel {
            match confined.unlink_file_confined(tmp) {
                Ok(true) => {
                    dirty_dirs.insert(parent_rel_dir(tmp));
                    actions += 1;
                }
                Ok(false) => {}
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            }
        }
    }

    // 2. Remove newly created nested directories deepest-first (clearing the way for restored regular-file ancestors)
    for d in journal.created_dirs.iter().rev() {
        cas_fault_check("tx_recovery_step2")?;
        match confined.rmdir_confined(d) {
            Ok(true) => {
                dirty_dirs.remove(d);
                dirty_dirs.insert(parent_rel_dir(d));
            }
            Ok(false) => {}
            Err(e)
                if e.starts_with("CAS_CONFINEMENT_NOTEMPTY:")
                    || e.starts_with("CAS_CONFINEMENT_NOTDIR:") => {}
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }

    // 3. Verify and restore EVERY available backup back to its original destination (atomic rename replaces overwritten targets!)
    for entry in journal.entries.iter().rev() {
        let (Some(ref bak), Some(ref exp_old_sha)) =
            (&entry.backup_tmp_rel, &entry.expected_old_sha256)
        else {
            continue;
        };
        cas_fault_check("tx_recovery_rollback_step")?;
        match confined.inspect_leaf(bak) {
            Ok(ConfinedLeafState::Absent) => match confined.inspect_leaf(&entry.rel_path) {
                Ok(ConfinedLeafState::RegularFile(mut f, _)) => {
                    match stream_hash_opened_file(&mut f) {
                        Ok((actual_sha, _)) if actual_sha == *exp_old_sha => {}
                        Ok(_) => {
                            if first_err.is_none() {
                                first_err = Some(format!(
                                    "CAS_RECOVERY_BACKUP_MISSING: backup '{bak}' missing and '{}' hash mismatch",
                                    entry.rel_path
                                ));
                            }
                        }
                        Err(e) => {
                            if first_err.is_none() {
                                first_err = Some(e);
                            }
                        }
                    }
                }
                _ => {
                    if first_err.is_none() {
                        first_err = Some(format!(
                            "CAS_RECOVERY_BACKUP_MISSING: backup '{bak}' missing and '{}' absent",
                            entry.rel_path
                        ));
                    }
                }
            },
            Ok(ConfinedLeafState::RegularFile(mut f, bak_meta)) => {
                let (bak_sha, _) = match stream_hash_opened_file(&mut f) {
                    Ok(v) => v,
                    Err(e) => {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                        continue;
                    }
                };
                drop(f);
                if bak_sha != *exp_old_sha {
                    if first_err.is_none() {
                        first_err = Some(format!(
                            "CAS_RECOVERY_BACKUP_CORRUPT: backup '{bak}' hash ({bak_sha}) != expected old ({exp_old_sha})"
                        ));
                    }
                    continue;
                }
                #[cfg(unix)]
                let same_inode = {
                    use std::os::unix::fs::MetadataExt;
                    matches!(
                        confined.inspect_leaf(&entry.rel_path),
                        Ok(ConfinedLeafState::RegularFile(_, cur_meta))
                            if cur_meta.dev() == bak_meta.dev() && cur_meta.ino() == bak_meta.ino()
                    )
                };
                #[cfg(not(unix))]
                let same_inode = {
                    let _ = bak_meta;
                    false
                };

                if same_inode {
                    if let Err(e) = confined.unlink_file_confined(bak) {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                        continue;
                    }
                    dirty_dirs.insert(parent_rel_dir(bak));
                } else {
                    let mut rb_created: Vec<String> = Vec::new();
                    if let Err(e) =
                        confined.rename_confined(bak, &entry.rel_path, true, Some(&mut rb_created))
                    {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                        continue;
                    }
                    for d in &rb_created {
                        insert_created_dir_and_parents(d, dirty_dirs);
                    }
                    dirty_dirs.insert(parent_rel_dir(bak));
                    dirty_dirs.insert(parent_rel_dir(&entry.rel_path));
                }
                actions += 1;
            }
            Ok(_) => {
                if first_err.is_none() {
                    first_err = Some(format!(
                        "CAS_RECOVERY_BACKUP_CORRUPT: backup '{bak}' is not a regular file"
                    ));
                }
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }
    if let Some(err) = first_err {
        return Err(err);
    }
    Ok(actions)
}

/// Complete descriptor-confined, WAL-ordered FSM restore/undo execution kernel operating on a single
/// caller-pinned `ConfinedWorkspaceDir` handle.
#[allow(clippy::too_many_arguments)]
pub fn execute_confined_restore_tx<F>(
    cas_root: &Path,
    confined: &ConfinedWorkspaceDir,
    to_remove: &[String],
    to_restore: &[(String, String, u64)],
    required_old_hashes: Option<&BTreeMap<String, Option<String>>>,
    mut capture_pre_snapshot: F,
) -> Result<Vec<String>, String>
where
    F: FnMut() -> Result<(), String>,
{
    recover_restore_tx_journal(cas_root, Some(confined))?;

    let mut entries: Vec<DestinationInventoryEntry> =
        Vec::with_capacity(to_remove.len() + to_restore.len());
    let mut restore_modes: Vec<(usize, u32)> = Vec::new();
    let mut removed_regular_paths: BTreeSet<String> = BTreeSet::new();

    for rel in to_remove {
        ConfinedWorkspaceDir::parse_rel_components(rel)?;
        let (old_sha, old_size) = match confined.inspect_leaf(rel)? {
            ConfinedLeafState::Absent => {
                if let Some(req) = required_old_hashes {
                    if req.get(rel).and_then(|o| o.as_ref()).is_some() {
                        return Err(format!("WouldBlock: '{rel}' was deleted externally after the turn modified it."));
                    }
                }
                continue;
            }
            ConfinedLeafState::RegularFile(mut f, _) => stream_hash_opened_file(&mut f)?,
            ConfinedLeafState::Symlink => {
                return Err(format!(
                    "CAS_CONFINEMENT_SYMLINK: refusing to remove symlink '{rel}'"
                ));
            }
            _ => {
                return Err(format!(
                    "CAS_WORKSPACE_CONFLICT: removal target '{rel}' is not a regular file"
                ));
            }
        };
        if let Some(req) = required_old_hashes {
            if let Some(expected_opt) = req.get(rel) {
                match expected_opt {
                    Some(exp) if *exp != old_sha => {
                        return Err(format!(
                            "WouldBlock: '{rel}' was modified externally after the turn completed."
                        ));
                    }
                    None => {
                        return Err(format!("WouldBlock: '{rel}' was re-created externally after the turn deleted it."));
                    }
                    _ => {}
                }
            }
        }
        removed_regular_paths.insert(rel.clone());
        entries.push(DestinationInventoryEntry {
            rel_path: rel.clone(),
            expected_old_sha256: Some(old_sha),
            expected_old_size: Some(old_size),
            expected_old_was_dir: false,
            target_sha256: None,
            target_size: None,
            staged_tmp_rel: None,
            backup_tmp_rel: Some(ConfinedWorkspaceDir::allocate_root_temp_rel("bak")),
        });
    }

    let has_removed_file_ancestor = |rel: &str| -> bool {
        let mut cur = rel;
        while let Some((parent, _)) = cur.rsplit_once('/') {
            if removed_regular_paths.contains(parent) {
                return true;
            }
            cur = parent;
        }
        false
    };

    let mut planned_created_dirs: Vec<String> = Vec::new();
    let mut planned_created_set: BTreeSet<String> = BTreeSet::new();
    for (rel, tgt_sha, tgt_size) in to_restore {
        if tgt_sha.len() != 64
            || !tgt_sha
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(format!(
                "CAS_MANIFEST_INVALID: unsafe target sha256 '{tgt_sha}' for '{rel}'"
            ));
        }
        let comps = ConfinedWorkspaceDir::parse_rel_components(rel)?;
        let mut acc = String::new();
        for comp in &comps[..comps.len() - 1] {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(comp);
            if !planned_created_set.contains(&acc) && !confined.dir_exists_confined(&acc)? {
                planned_created_set.insert(acc.clone());
                planned_created_dirs.push(acc.clone());
            }
        }
        let leaf_state = match confined.inspect_leaf(rel) {
            Ok(s) => s,
            Err(e) if e.contains("CAS_CONFINEMENT_NOTDIR") && has_removed_file_ancestor(rel) => {
                ConfinedLeafState::Absent
            }
            Err(e) => return Err(e),
        };
        let (old_sha, old_size, was_dir, backup_tmp, mode) = match leaf_state {
            ConfinedLeafState::Absent => (None, None, false, None, 0o644u32),
            ConfinedLeafState::RegularFile(mut f, meta) => {
                let (sha, sz) = stream_hash_opened_file(&mut f)?;
                #[cfg(unix)]
                let m = {
                    use std::os::unix::fs::PermissionsExt;
                    meta.permissions().mode() & 0o777
                };
                #[cfg(not(unix))]
                let m = {
                    let _ = meta;
                    0o644u32
                };
                (
                    Some(sha),
                    Some(sz),
                    false,
                    Some(ConfinedWorkspaceDir::allocate_root_temp_rel("bak")),
                    m,
                )
            }
            ConfinedLeafState::Symlink => {
                return Err(format!(
                    "CAS_CONFINEMENT_SYMLINK: refusing to overwrite symlink '{rel}'"
                ));
            }
            ConfinedLeafState::Directory => {
                let prefix = format!("{rel}/");
                if !to_remove.iter().any(|r| r.starts_with(&prefix)) {
                    return Err(format!(
                        "CAS_WORKSPACE_CONFLICT: destination '{rel}' is a non-removable directory"
                    ));
                }
                (None, None, true, None, 0o644u32)
            }
            ConfinedLeafState::Other => {
                return Err(format!(
                    "CAS_WORKSPACE_CONFLICT: destination '{rel}' is an unsupported file type"
                ));
            }
        };
        if let Some(req) = required_old_hashes {
            if let Some(expected_opt) = req.get(rel) {
                if expected_opt.as_deref() != old_sha.as_deref() {
                    return Err(format!(
                        "WouldBlock: '{rel}' changed externally after the turn completed."
                    ));
                }
            }
        }
        let idx = entries.len();
        restore_modes.push((idx, mode));
        entries.push(DestinationInventoryEntry {
            rel_path: rel.clone(),
            expected_old_sha256: old_sha,
            expected_old_size: old_size,
            expected_old_was_dir: was_dir,
            target_sha256: Some(tgt_sha.clone()),
            target_size: Some(*tgt_size),
            staged_tmp_rel: Some(ConfinedWorkspaceDir::allocate_root_temp_rel("stg")),
            backup_tmp_rel: backup_tmp,
        });
    }

    if entries.is_empty() {
        return Ok(Vec::new());
    }

    let mut journal = RestoreTxJournal {
        version: RESTORE_TX_JOURNAL_VERSION,
        tx_id: format!("rtx-{}-{}", std::process::id(), now_ms()),
        workspace_root: confined.root_path().to_path_buf(),
        root_id: confined.root_id(),
        state: RestoreTxState::Staged,
        entries,
        created_dirs: planned_created_dirs,
    };

    persist_restore_tx_journal(cas_root, &journal)?;

    // 2. Single-pass verified decode + SHA-256 + length + sync_all into confined root-level private temps
    let mut staged_ok: Vec<String> = Vec::new();
    for (idx, mode) in &restore_modes {
        let entry = &journal.entries[*idx];
        let tmp_rel = entry.staged_tmp_rel.as_deref().unwrap();
        let tgt_sha = entry.target_sha256.as_deref().unwrap();
        let tgt_size = entry.target_size.unwrap();
        let blob_path = cas_root.join("blobs").join(tgt_sha);
        let stage_res = confined.create_file_excl(tmp_rel, *mode).and_then(|f| {
            stage_restore_blob_to_opened_file(&blob_path, tgt_sha, Some(tgt_size), f)
        });
        if let Err(e) = stage_res {
            staged_ok.push(tmp_rel.to_string());
            abort_staged_cleanup(cas_root, confined, &staged_ok);
            return Err(format!(
                "CAS blob '{tgt_sha}' invalid/missing for '{}'; aborting restore before workspace mutation ({e})",
                entry.rel_path
            ));
        }
        cas_telemetry::record_staging_bytes(tgt_size);
        staged_ok.push(tmp_rel.to_string());
    }
    if let Err(e) = cas_fault_check("tx_state_staged") {
        abort_staged_cleanup(cas_root, confined, &staged_ok);
        return Err(e);
    }

    // 3. Capture pre-mutation snapshot (confined walker skips `.heav3ns-cas-tmp-*`)
    let _ = capture_pre_snapshot();

    // 4A. Conflict detection pre-check (still in `Staged` state — ZERO destinations displaced yet!)
    let conflict_check = (|| -> Result<(), String> {
        cas_fault_check("tx_before_conflict_check")?;
        confined.verify_root_identity(Some(journal.root_id))?;
        for entry in &journal.entries {
            let state = match confined.inspect_leaf(&entry.rel_path) {
                Ok(s) => s,
                Err(e)
                    if e.contains("CAS_CONFINEMENT_NOTDIR")
                        && has_removed_file_ancestor(&entry.rel_path) =>
                {
                    ConfinedLeafState::Absent
                }
                Err(e) => return Err(e),
            };
            match (&entry.expected_old_sha256, state) {
                (None, ConfinedLeafState::Absent) if !entry.expected_old_was_dir => {}
                (None, ConfinedLeafState::Directory) if entry.expected_old_was_dir => {}
                (None, _) => {
                    return Err(format!("CAS_WORKSPACE_CONFLICT: '{}' appeared or changed externally after inventory", entry.rel_path));
                }
                (Some(exp_sha), ConfinedLeafState::RegularFile(mut f, _)) => {
                    let (actual_sha, _) = stream_hash_opened_file(&mut f)?;
                    if actual_sha != *exp_sha {
                        return Err(format!(
                            "CAS_WORKSPACE_CONFLICT: '{}' modified externally after inventory",
                            entry.rel_path
                        ));
                    }
                }
                (Some(_), _) => {
                    return Err(format!("CAS_WORKSPACE_CONFLICT: '{}' deleted or replaced externally after inventory", entry.rel_path));
                }
            }
        }
        Ok(())
    })();
    if let Err(e) = conflict_check {
        abort_staged_cleanup(cas_root, confined, &staged_ok);
        return Err(e);
    }

    // 4B. Strict WAL Backup Phase: persist `BackedUp` BEFORE the VERY FIRST destination link/rename!
    journal.state = RestoreTxState::BackedUp;
    persist_restore_tx_journal(cas_root, &journal)?;

    let mut backup_dirty_dirs: BTreeSet<String> = BTreeSet::new();
    let backup_phase = (|| -> Result<(), String> {
        for entry in &journal.entries {
            if let Some(ref bak) = entry.backup_tmp_rel {
                cas_fault_check("tx_backup_move")?;
                if entry.target_sha256.is_some() {
                    if confined.hardlink_confined(&entry.rel_path, bak).is_ok() {
                        cas_telemetry::record_linkat_backup();
                    } else {
                        confined.rename_confined(&entry.rel_path, bak, false, None)?;
                        backup_dirty_dirs.insert(parent_rel_dir(&entry.rel_path));
                    }
                    backup_dirty_dirs.insert(String::new());
                } else {
                    confined.rename_confined(&entry.rel_path, bak, false, None)?;
                    backup_dirty_dirs.insert(parent_rel_dir(&entry.rel_path));
                    backup_dirty_dirs.insert(String::new());
                    confined.prune_empty_parents_confined(&entry.rel_path, &mut backup_dirty_dirs);
                }
            }
        }
        for d in &backup_dirty_dirs {
            confined.sync_rel_dir(d)?;
        }
        cas_fault_check("tx_state_backed_up")?;
        Ok(())
    })();

    if let Err(e) = backup_phase {
        journal.state = RestoreTxState::RollingBack;
        let _ = persist_restore_tx_journal(cas_root, &journal);
        let mut rb_dirs: BTreeSet<String> = BTreeSet::new();
        if rollback_entries_confined(confined, &journal, &mut rb_dirs).is_ok() {
            collect_all_recovery_sync_dirs(&journal, &mut rb_dirs);
            if sync_recovery_dirs(confined, &rb_dirs).is_ok() {
                let _ = remove_restore_tx_journal(cas_root);
            }
        }
        return Err(e);
    }

    // 5. Publication Phase (`BackedUp -> Publishing -> Committed`)
    let mut actions: Vec<String> = Vec::with_capacity(journal.entries.len());
    let mut created_dirs: Vec<String> = Vec::new();
    let mut pub_dirty_dirs: BTreeSet<String> = BTreeSet::new();
    let pub_phase = (|| -> Result<(), String> {
        journal.state = RestoreTxState::Publishing;
        persist_restore_tx_journal(cas_root, &journal)?;
        cas_fault_check("tx_state_publishing")?;

        for entry in &journal.entries {
            if let Some(ref tmp) = entry.staged_tmp_rel {
                cas_fault_check("restore_rename")?;
                confined.rename_confined(tmp, &entry.rel_path, true, Some(&mut created_dirs))?;
                pub_dirty_dirs.insert(parent_rel_dir(&entry.rel_path));
                pub_dirty_dirs.insert(String::new());
                actions.push(format!("[Restored] {}", entry.rel_path));
            } else {
                actions.push(format!("[Removed] {}", entry.rel_path));
            }
        }
        for d in &created_dirs {
            insert_created_dir_and_parents(d, &mut pub_dirty_dirs);
            if !journal.created_dirs.contains(d) {
                journal.created_dirs.push(d.clone());
            }
        }
        for d in &pub_dirty_dirs {
            confined.sync_rel_dir(d)?;
        }
        Ok(())
    })();

    if let Err(e) = pub_phase {
        journal.state = RestoreTxState::RollingBack;
        let _ = persist_restore_tx_journal(cas_root, &journal);
        let mut rb_dirs: BTreeSet<String> = BTreeSet::new();
        if rollback_entries_confined(confined, &journal, &mut rb_dirs).is_ok() {
            collect_all_recovery_sync_dirs(&journal, &mut rb_dirs);
            if sync_recovery_dirs(confined, &rb_dirs).is_ok() {
                let _ = remove_restore_tx_journal(cas_root);
            }
        }
        return Err(e);
    }

    // 5B. Monotonic Linearization Transition (`Publishing -> Committed`):
    //     - BeforeRename error: `Committed` never entered namespace -> safe to roll back (`Publishing -> RollingBack`).
    //     - AfterRenameDirSync error: `Committed` IS live in namespace -> FORBIDDEN to roll back, delete backups, or return Ok!
    journal.state = RestoreTxState::Committed;
    match persist_restore_tx_journal_checked(cas_root, &journal) {
        Ok(()) => {}
        Err(JournalPersistError::BeforeRename(e)) => {
            journal.state = RestoreTxState::RollingBack;
            let _ = persist_restore_tx_journal(cas_root, &journal);
            let mut rb_dirs: BTreeSet<String> = BTreeSet::new();
            if rollback_entries_confined(confined, &journal, &mut rb_dirs).is_ok() {
                collect_all_recovery_sync_dirs(&journal, &mut rb_dirs);
                if sync_recovery_dirs(confined, &rb_dirs).is_ok() {
                    let _ = remove_restore_tx_journal(cas_root);
                }
            }
            return Err(e);
        }
        Err(JournalPersistError::AfterRenameDirSync(e)) => {
            return Err(format!("CAS_COMMIT_DURABILITY_AMBIGUOUS: {e}"));
        }
    }

    // 6. Post-Commit Cleanup (strictly AFTER durable `Committed` — any failure preserves the
    //    `Committed` journal so the next recovery/reconcile finishes removing leftover backups!)
    cas_fault_check("tx_state_committed")?;
    let mut all_clean = true;
    for entry in &journal.entries {
        if let Some(ref bak) = entry.backup_tmp_rel {
            if cas_fault_check("tx_post_commit_cleanup").is_err()
                || confined.unlink_file_confined(bak).is_err()
            {
                all_clean = false;
            }
        }
    }
    if all_clean && confined.sync_rel_dir("").is_ok() {
        let _ = remove_restore_tx_journal(cas_root);
    }
    Ok(actions)
}
