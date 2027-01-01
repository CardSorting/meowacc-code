// [LAYER: INFRASTRUCTURE]
use crate::infrastructure::workspace_cas_tx::{cas_fault_check, cas_telemetry, sync_dir_strict};
use crate::infrastructure::workspace_fs_confined::{ConfinedWorkspaceDir, WorkspaceRootId};
use crate::plumbing::hash_and_math::now_ms;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const RESTORE_TX_JOURNAL_NAME: &str = ".restore.staging.json";
pub const RESTORE_TX_JOURNAL_VERSION: u32 = 2;

/// Formal persistent restore transaction finite-state machine (strict WAL discipline).
/// Transition graph:
///   `Staged` (zero destinations mutated)
///     -> `BackedUp` (persisted BEFORE first `linkat`/`renameat` in Phase 4B!)
///     -> `Publishing` (persisted BEFORE first destination publication `renameat` in Phase 5)
///     -> `Committed` (linearization point; NEVER transitions to `RollingBack`!)
///     -> post-commit backup cleanup & journal removal
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestoreTxState {
    Staged,
    BackedUp,
    Publishing,
    Committed,
    RollingBack,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DestinationInventoryEntry {
    pub rel_path: String,
    pub expected_old_sha256: Option<String>,
    pub expected_old_size: Option<u64>,
    #[serde(default)]
    pub expected_old_was_dir: bool,
    pub target_sha256: Option<String>,
    pub target_size: Option<u64>,
    pub staged_tmp_rel: Option<String>,
    pub backup_tmp_rel: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreTxJournal {
    pub version: u32,
    pub tx_id: String,
    pub workspace_root: PathBuf,
    pub root_id: WorkspaceRootId,
    pub state: RestoreTxState,
    pub entries: Vec<DestinationInventoryEntry>,
    #[serde(default)]
    pub created_dirs: Vec<String>,
}

/// Distinguishes pre-rename journal write failures (`BeforeRename`, where the prior journal state
/// remains the sole state ever published) from post-rename directory-sync failures
/// (`AfterRenameDirSync`, where the new journal state is already live in the namespace).
#[derive(Debug, Clone)]
pub enum JournalPersistError {
    BeforeRename(String),
    AfterRenameDirSync(String),
}

impl JournalPersistError {
    pub fn into_message(self) -> String {
        match self {
            Self::BeforeRename(m) | Self::AfterRenameDirSync(m) => m,
        }
    }
}

pub fn persist_restore_tx_journal(
    cas_root: &Path,
    journal: &RestoreTxJournal,
) -> Result<(), String> {
    persist_restore_tx_journal_checked(cas_root, journal).map_err(JournalPersistError::into_message)
}

pub fn persist_restore_tx_journal_checked(
    cas_root: &Path,
    journal: &RestoreTxJournal,
) -> Result<(), JournalPersistError> {
    let journal_path = cas_root.join(RESTORE_TX_JOURNAL_NAME);
    if fs::symlink_metadata(&journal_path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(JournalPersistError::BeforeRename(
            "CAS_CONFINEMENT_SYMLINK: refusing symlink at restore journal".to_string(),
        ));
    }
    let serialized = serde_json::to_string(journal).map_err(|e| {
        JournalPersistError::BeforeRename(format!("Failed serializing RestoreTxJournal: {e}"))
    })?;
    static J_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = J_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = cas_root.join(format!(
        ".restore.staging.tmp.{}.{}.{}",
        std::process::id(),
        now_ms(),
        seq
    ));
    let res = (|| -> Result<(), String> {
        cas_fault_check("journal_write_before_rename")?;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| format!("{e}"))?;
        f.write_all(serialized.as_bytes())
            .map_err(|e| format!("{e}"))?;
        f.sync_all().map_err(|e| format!("{e}"))?;
        cas_telemetry::record_file_sync();
        Ok(())
    })();
    if let Err(e) = res {
        let _ = fs::remove_file(&tmp);
        return Err(JournalPersistError::BeforeRename(format!(
            "Failed writing RestoreTxJournal temp: {e}"
        )));
    }
    if let Err(e) = fs::rename(&tmp, &journal_path) {
        let _ = fs::remove_file(&tmp);
        return Err(JournalPersistError::BeforeRename(format!(
            "Failed committing RestoreTxJournal: {e}"
        )));
    }
    cas_fault_check("journal_dir_sync")
        .and_then(|()| sync_dir_strict(cas_root))
        .map_err(JournalPersistError::AfterRenameDirSync)?;
    cas_telemetry::record_journal_write();
    Ok(())
}

/// Fail-closed check for a pending restore journal (returns `Err` on non-`NotFound` metadata errors).
pub fn has_pending_restore_tx_journal(cas_root: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(cas_root.join(RESTORE_TX_JOURNAL_NAME)) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("CAS_JOURNAL_UNREADABLE: {e}")),
    }
}

pub fn remove_restore_tx_journal(cas_root: &Path) -> Result<(), String> {
    let journal_path = cas_root.join(RESTORE_TX_JOURNAL_NAME);
    match fs::symlink_metadata(&journal_path) {
        Ok(m) if m.file_type().is_symlink() => {
            return Err("CAS_CONFINEMENT_SYMLINK: refusing symlink at restore journal".to_string());
        }
        Ok(_) => {
            fs::remove_file(&journal_path)
                .map_err(|e| format!("CAS_JOURNAL_REMOVE_FAILED: {e}"))?;
            sync_dir_strict(cas_root)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("CAS_JOURNAL_UNREADABLE: {e}")),
    }
    Ok(())
}

pub fn cleanup_journal_tmp_files(cas_root: &Path) -> usize {
    let mut removed = 0usize;
    if let Ok(rd) = fs::read_dir(cas_root) {
        for entry in rd.flatten() {
            if entry
                .file_type()
                .is_ok_and(|ft| ft.is_file() && !ft.is_symlink())
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|s| s.starts_with(".restore.staging.tmp."))
                && fs::remove_file(entry.path()).is_ok()
            {
                removed += 1;
            }
        }
    }
    if removed > 0 {
        let _ = sync_dir_strict(cas_root);
    }
    removed
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_valid_private_temp_name(name: &str) -> bool {
    !name.is_empty()
        && name.starts_with('.')
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && name.contains(".heav3ns-cas-tmp-")
}

/// Complete bi-directional semantic validation of `RestoreTxJournal` BEFORE recovery mutates any file.
/// Guarantees that a corrupted or contradictory journal can NEVER unlink an unrelated user file
/// or `rmdir` an unrelated empty user directory.
pub fn validate_restore_tx_journal(journal: &RestoreTxJournal) -> Result<(), String> {
    if journal.version != RESTORE_TX_JOURNAL_VERSION {
        return Err(format!(
            "CAS_JOURNAL_CORRUPT: unsupported restore journal version {}",
            journal.version
        ));
    }
    if journal.tx_id.trim().is_empty() || journal.entries.is_empty() {
        return Err("CAS_JOURNAL_CORRUPT: empty tx_id or entries in restore journal".to_string());
    }
    let mut seen_rel: BTreeSet<&str> = BTreeSet::new();
    let mut seen_tmp: BTreeSet<&str> = BTreeSet::new();
    let mut allowed_created_prefixes: BTreeSet<String> = BTreeSet::new();

    for entry in &journal.entries {
        let comps = ConfinedWorkspaceDir::parse_rel_components(&entry.rel_path).map_err(|e| {
            format!(
                "CAS_JOURNAL_CORRUPT: invalid rel_path '{}': {e}",
                entry.rel_path
            )
        })?;
        if !seen_rel.insert(entry.rel_path.as_str()) {
            return Err(format!(
                "CAS_JOURNAL_CORRUPT: duplicate rel_path '{}'",
                entry.rel_path
            ));
        }
        // Bi-directional presence invariants:
        // 1. Every entry must either remove an old file or restore a target file.
        if entry.expected_old_sha256.is_none() && entry.target_sha256.is_none() {
            return Err(format!(
                "CAS_JOURNAL_CORRUPT: no-op entry '{}'",
                entry.rel_path
            ));
        }
        // 2. Old file hash <-> old size <-> backup temp must all agree.
        if entry.expected_old_sha256.is_some() != entry.expected_old_size.is_some()
            || entry.expected_old_sha256.is_some() != entry.backup_tmp_rel.is_some()
        {
            return Err(format!(
                "CAS_JOURNAL_CORRUPT: contradictory old-file/backup fields for '{}'",
                entry.rel_path
            ));
        }
        // 3. Target file hash <-> target size <-> staged temp must all agree.
        if entry.target_sha256.is_some() != entry.target_size.is_some()
            || entry.target_sha256.is_some() != entry.staged_tmp_rel.is_some()
        {
            return Err(format!(
                "CAS_JOURNAL_CORRUPT: contradictory target/staged fields for '{}'",
                entry.rel_path
            ));
        }
        // 4. `expected_old_was_dir` is only valid for dir -> file transitions (`old == None && target == Some`).
        if entry.expected_old_was_dir
            && (entry.expected_old_sha256.is_some() || entry.target_sha256.is_none())
        {
            return Err(format!(
                "CAS_JOURNAL_CORRUPT: contradictory expected_old_was_dir for '{}'",
                entry.rel_path
            ));
        }
        if let Some(ref h) = entry.expected_old_sha256 {
            if !is_valid_sha256_hex(h) {
                return Err(format!(
                    "CAS_JOURNAL_CORRUPT: invalid expected_old_sha256 for '{}'",
                    entry.rel_path
                ));
            }
        }
        if let Some(ref h) = entry.target_sha256 {
            if !is_valid_sha256_hex(h) {
                return Err(format!(
                    "CAS_JOURNAL_CORRUPT: invalid target_sha256 for '{}'",
                    entry.rel_path
                ));
            }
            let mut acc = String::new();
            for comp in &comps[..comps.len() - 1] {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(comp);
                allowed_created_prefixes.insert(acc.clone());
            }
        }
        if let Some(ref stg) = entry.staged_tmp_rel {
            if !is_valid_private_temp_name(stg) || !seen_tmp.insert(stg.as_str()) {
                return Err(format!(
                    "CAS_JOURNAL_CORRUPT: unsafe or duplicate staged_tmp_rel '{stg}'"
                ));
            }
        }
        if let Some(ref bak) = entry.backup_tmp_rel {
            if !is_valid_private_temp_name(bak) || !seen_tmp.insert(bak.as_str()) {
                return Err(format!(
                    "CAS_JOURNAL_CORRUPT: unsafe or duplicate backup_tmp_rel '{bak}'"
                ));
            }
        }
    }
    // 5. `seen_rel` and `seen_tmp` must be strictly disjoint.
    if seen_rel.iter().any(|r| seen_tmp.contains(r)) {
        return Err("CAS_JOURNAL_CORRUPT: rel_path collides with temp filename".to_string());
    }
    // 6. Every `created_dirs` entry must be a strict ancestor of at least one `to_restore` target!
    for d in &journal.created_dirs {
        ConfinedWorkspaceDir::parse_rel_components(d)
            .map_err(|e| format!("CAS_JOURNAL_CORRUPT: invalid created_dir '{d}': {e}"))?;
        if !allowed_created_prefixes.contains(d) {
            return Err(format!("CAS_JOURNAL_CORRUPT: unrelated created_dir '{d}' not an ancestor of any restore target"));
        }
    }
    Ok(())
}
