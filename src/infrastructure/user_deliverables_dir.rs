// [LAYER: INFRASTRUCTURE]
//! Touchless two-plane user deliverables directory resolver for macOS / POSIX.
//!
//! Separates:
//! - **Invisible Engine Plane** (`workspace_state_dir.rs` — WALs, `.jsonb` indexes, threads,
//!   locks, invisible CAS/TransactionJournal undo snapshots; ZERO `.git/` in user folders).
//! - **User-Visible Deliverables Plane** (human-readable folders with verified read+write access):
//!   1. `HEAV3NS_USER_FILES_DIR` env override (or `<workspace_root>/MAJO` when running inside
//!      system temp directories during tests so automated tests NEVER touch the user's Desktop!).
//!   2. `~/Desktop/MAJO/` — verified via an actual atomic `O_CREAT|O_EXCL|O_NOFOLLOW` write+remove
//!      probe (handles macOS TCC `EPERM` gracefully without crashing or assuming writability!).
//!   3. `~/MAJO/` — visible Home folder fallback (not hidden, not TCC-gated on macOS).
//!   4. `<runtime_dir>/MAJO/` — guaranteed last-resort fallback.

use crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir;
use crate::plumbing::secret_redactor::{CredentialDenyScope, DeterministicSecretRedactor};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

static PROBE_SEQ: AtomicU64 = AtomicU64::new(1);
static FOLDER_OP_LOCK: Mutex<()> = Mutex::new(());
const MAX_VISIBLE_FILE_SCAN: usize = 256;

/// Summary of one user-visible file or subfolder inside a Direct Chat or Project deliverables folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliverableFileEntry {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_at_ms: u64,
    pub is_dir: bool,
}

/// Resolved user-visible deliverables root and human-readable location label (e.g. `Desktop/MAJO`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDeliverablesRoot {
    pub root: PathBuf,
    pub location_label: String,
}

fn is_path_inside_temp_dir(path: &Path) -> bool {
    let tmp = std::env::temp_dir();
    let canon_p = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let canon_t = fs::canonicalize(&tmp).unwrap_or(tmp);
    canon_p.starts_with(&canon_t)
        || path.to_string_lossy().starts_with("/tmp/")
        || path.to_string_lossy().starts_with("/private/tmp/")
}

/// Empirically probes whether `dir` can be created and written to (catching macOS TCC `EPERM`,
/// read-only mounts, and permission denials before handing the path to any session).
pub fn probe_directory_writable(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let seq = PROBE_SEQ.fetch_add(1, Ordering::Relaxed);
    let probe_path = dir.join(format!(".majo-rw-probe-{}-{seq}", std::process::id()));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
        opts.mode(0o600);
    }
    let ok = match opts.open(&probe_path) {
        Ok(mut f) => f.write_all(b"ok").is_ok(),
        Err(_) => false,
    };
    let _ = fs::remove_file(&probe_path);
    ok
}

fn validate_candidate_root(candidate: &Path) -> Option<PathBuf> {
    if !candidate.is_absolute()
        || candidate
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    let raw = candidate.to_string_lossy();
    if DeterministicSecretRedactor::classify_sensitive_path(&raw, CredentialDenyScope::Process)
        .is_some()
    {
        return None;
    }
    if fs::symlink_metadata(candidate)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return None;
    }
    if probe_directory_writable(candidate) {
        Some(fs::canonicalize(candidate).unwrap_or_else(|_| candidate.to_path_buf()))
    } else {
        None
    }
}

/// Resolves the touchless user-visible deliverables root (`Desktop/MAJO` → `Home/MAJO` → fallback).
pub fn resolve_user_deliverables_root(workspace_root: &Path) -> ResolvedDeliverablesRoot {
    // 1. Explicit env override (hermetic tests / enterprise custom path)
    if let Ok(override_raw) = std::env::var("HEAV3NS_USER_FILES_DIR") {
        let trimmed = override_raw.trim();
        if !trimmed.is_empty() {
            if let Some(root) = validate_candidate_root(Path::new(trimmed)) {
                return ResolvedDeliverablesRoot {
                    root,
                    location_label: "Custom MAJO Folder".to_string(),
                };
            }
        }
    }

    // 2. Hermetic test sandbox guard: never touch real ~/Desktop during temp-dir unit tests!
    if is_path_inside_temp_dir(workspace_root) {
        let test_root = workspace_root.join("MAJO");
        if let Some(root) = validate_candidate_root(&test_root) {
            return ResolvedDeliverablesRoot {
                root,
                location_label: "MAJO".to_string(),
            };
        }
    }

    // 3. Desktop-first (`~/Desktop/MAJO`) when Desktop exists and passes real write+delete probe
    if let Ok(home_raw) = std::env::var("HOME") {
        let home = PathBuf::from(home_raw.trim());
        if home.is_absolute() && home.is_dir() {
            let desktop = home.join("Desktop");
            if desktop.is_dir() {
                if let Some(root) = validate_candidate_root(&desktop.join("MAJO")) {
                    return ResolvedDeliverablesRoot {
                        root,
                        location_label: "Desktop/MAJO".to_string(),
                    };
                }
            }
            // 4. TCC-free Home fallback (`~/MAJO`) — visible in Finder, never blocked by Desktop TCC!
            if let Some(root) = validate_candidate_root(&home.join("MAJO")) {
                return ResolvedDeliverablesRoot {
                    root,
                    location_label: "Home/MAJO".to_string(),
                };
            }
        }
    }

    // 5. Guaranteed last-resort fallback inside runtime dir
    let fallback = resolve_workspace_runtime_dir(workspace_root).join("MAJO");
    let _ = fs::create_dir_all(&fallback);
    ResolvedDeliverablesRoot {
        root: fs::canonicalize(&fallback).unwrap_or(fallback),
        location_label: "MAJO".to_string(),
    }
}

/// Ensures and returns the clean shared folder for Direct Chat files (`<root>/Direct Chat/`).
pub fn ensure_direct_chat_dir(deliverables_root: &Path) -> PathBuf {
    let dir = deliverables_root.join("Direct Chat");
    let _ = fs::create_dir_all(&dir);
    fs::canonicalize(&dir).unwrap_or(dir)
}

/// Converts any human project title into a safe, clean, Finder-friendly folder name (no slashes,
/// no leading dot, no traversal, max 48 chars).
pub fn sanitize_human_folder_name(title: &str) -> String {
    let filtered: String = title
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            other => other,
        })
        .collect();
    let collapsed = filtered
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = collapsed.trim_matches(|c: char| c == '.' || c == '-' || c.is_whitespace());
    let capped: String = trimmed.chars().take(48).collect();
    let final_name = capped.trim().to_string();
    if final_name.is_empty() || final_name == "." || final_name == ".." {
        "Untitled Project".to_string()
    } else {
        final_name
    }
}

/// Single-pass O(1)-bounded scan of visible user-facing files/folders directly inside `dir`
/// (ignoring hidden dotfiles like `.DS_Store`, `.git`, `.heav3ns`), returning `(total_count, top_recent)`.
pub fn list_visible_deliverables(dir: &Path, limit: usize) -> (usize, Vec<DeliverableFileEntry>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, Vec::new());
    };
    let mut items = Vec::new();
    for entry in entries.take(MAX_VISIBLE_FILE_SCAN).flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size_bytes = if is_dir {
            0
        } else {
            meta.as_ref().map(|m| m.len()).unwrap_or(0)
        };
        let modified_at_ms = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        items.push(DeliverableFileEntry {
            name,
            path: path.to_string_lossy().to_string(),
            size_bytes,
            modified_at_ms,
            is_dir,
        });
    }
    let total = items.len();
    items.sort_by(|a, b| {
        b.modified_at_ms
            .cmp(&a.modified_at_ms)
            .then_with(|| a.name.cmp(&b.name))
    });
    items.truncate(limit);
    (total, items)
}

/// Counts visible user-facing files/folders directly inside `dir` (ignoring hidden dotfiles like
/// `.DS_Store`, `.git`, `.heav3ns`) with a strict O(1) entry cap so UI telemetry stays instant.
pub fn count_visible_deliverables(dir: &Path) -> usize {
    list_visible_deliverables(dir, 0).0
}

/// Atomically allocates a unique human-readable directory under `<deliverables_root>/Projects/<Title>/`
/// using OS-level `mkdir` (`fs::create_dir` -> `ErrorKind::AlreadyExists`) so concurrent calls
/// NEVER race or collide into the same directory!
pub fn allocate_project_folder(deliverables_root: &Path, title: &str) -> Result<PathBuf, String> {
    let _guard = FOLDER_OP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let projects_root = deliverables_root.join("Projects");
    fs::create_dir_all(&projects_root)
        .map_err(|e| format!("Failed creating Projects folder: {e}"))?;
    let base_name = sanitize_human_folder_name(title);
    for attempt in 1..=200u32 {
        let candidate_name = if attempt == 1 {
            base_name.clone()
        } else {
            format!("{base_name} {attempt}")
        };
        let candidate = projects_root.join(&candidate_name);
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(fs::canonicalize(&candidate).unwrap_or(candidate)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Failed creating project folder: {e}")),
        }
    }
    Err("PROJECT_FOLDER_ALLOCATION_EXHAUSTED".to_string())
}

/// Safely renames a managed project folder inside `<deliverables_root>/Projects/` when Team Builder
/// or the user refines the project title. Serialized under `FOLDER_OP_LOCK`, rejects symlinks,
/// preserves APFS case-insensitive matches, and never overwrites an existing target directory.
pub fn rename_managed_project_folder(
    deliverables_root: &Path,
    current_workspace: &Path,
    new_title: &str,
) -> Option<PathBuf> {
    let _guard = FOLDER_OP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if fs::symlink_metadata(current_workspace)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return None;
    }
    let projects_root = fs::canonicalize(deliverables_root.join("Projects"))
        .unwrap_or_else(|_| deliverables_root.join("Projects"));
    let current_canon = fs::canonicalize(current_workspace).ok()?;
    if current_canon.parent() != Some(projects_root.as_path()) {
        return None;
    }
    let desired_base = sanitize_human_folder_name(new_title);
    if current_canon
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case(&desired_base))
        .unwrap_or(false)
    {
        return Some(current_canon);
    }
    for attempt in 1..=100u32 {
        let candidate_name = if attempt == 1 {
            desired_base.clone()
        } else {
            format!("{desired_base} {attempt}")
        };
        let target = projects_root.join(&candidate_name);
        if fs::symlink_metadata(&target).is_err() {
            if fs::rename(&current_canon, &target).is_ok() {
                return Some(fs::canonicalize(&target).unwrap_or(target));
            }
            return None;
        }
    }
    None
}

/// Non-destructive touchless cleanup on archive: removes ONLY completely empty managed project
/// placeholder directories (ignoring macOS `.DS_Store`), NEVER deleting any directory that contains
/// user or agent files!
pub fn prune_empty_managed_project_folder(
    deliverables_root: &Path,
    workspace_path: &Path,
) -> bool {
    let Ok(projects_root) = fs::canonicalize(deliverables_root.join("Projects")) else {
        return false;
    };
    let Ok(target) = fs::canonicalize(workspace_path) else {
        return false;
    };
    if target.parent() != Some(projects_root.as_path()) || !target.is_dir() {
        return false;
    }
    let Ok(entries) = fs::read_dir(&target) else {
        return false;
    };
    let mut ds_store_path = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name == ".DS_Store" && entry.path().is_file() {
            ds_store_path = Some(entry.path());
            continue;
        }
        // Any real file or subfolder exists -> preserve user's deliverables untouched!
        return false;
    }
    if let Some(ds) = ds_store_path {
        let _ = fs::remove_file(ds);
    }
    fs::remove_dir(&target).is_ok()
}

/// Bounded touchless deliverables sweeper:
/// 1. Removes stale `.majo-rw-probe-*` temp files left behind by crashed probes (older than
///    `stale_probe_age_secs`, never touching live probes from concurrent processes).
/// 2. Prunes ONLY completely empty (`.DS_Store`-only) orphaned folders under `<root>/Projects/`
///    that are NOT in `active_project_workspaces` — NEVER deleting any folder with real user files!
///
/// Returns `(stale_probes_removed, empty_orphan_folders_pruned)`.
pub fn sweep_stale_probes_and_empty_orphans(
    deliverables_root: &Path,
    active_project_workspaces: &std::collections::HashSet<PathBuf>,
    stale_probe_age_secs: u64,
) -> (usize, usize) {
    let _guard = FOLDER_OP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut stale_probes_removed = 0usize;
    let mut empty_orphans_pruned = 0usize;
    let now_sys = std::time::SystemTime::now();

    // 1. Sweep stale probe temp files in deliverables_root and Direct Chat
    for scan_dir in [deliverables_root.to_path_buf(), deliverables_root.join("Direct Chat")] {
        let Ok(entries) = fs::read_dir(&scan_dir) else {
            continue;
        };
        for entry in entries.take(MAX_VISIBLE_FILE_SCAN).flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if !name_str.starts_with(".majo-rw-probe-") {
                continue;
            }
            let path = entry.path();
            let is_stale = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| now_sys.duration_since(t).ok())
                .map(|age| age.as_secs() >= stale_probe_age_secs)
                .unwrap_or(stale_probe_age_secs == 0);
            if is_stale && path.is_file() && fs::remove_file(&path).is_ok() {
                stale_probes_removed += 1;
            }
        }
    }

    // 2. Sweep completely empty orphaned folders under `<deliverables_root>/Projects/`
    let projects_root = deliverables_root.join("Projects");
    if let Ok(canon_projects) = fs::canonicalize(&projects_root) {
        if let Ok(entries) = fs::read_dir(&canon_projects) {
            for entry in entries.take(MAX_VISIBLE_FILE_SCAN).flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if active_project_workspaces.contains(&canon) {
                    continue;
                }
                if prune_empty_managed_project_folder(deliverables_root, &canon) {
                    empty_orphans_pruned += 1;
                }
            }
        }
    }

    (stale_probes_removed, empty_orphans_pruned)
}

/// Bounds `*.corrupt-*` / `*.corrupt.*` quarantine files in `dir` to the newest `max_keep` entries
/// so repeated corruption events can NEVER exhaust disk space.
pub fn prune_excess_quarantine_files(dir: &Path, max_keep: usize) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut corrupt: Vec<(u64, PathBuf)> = entries
        .take(512)
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            if !(name.contains(".corrupt-") || name.contains(".corrupt.")) {
                return None;
            }
            let path = e.path();
            if !path.is_file() {
                return None;
            }
            let mtime = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            Some((mtime, path))
        })
        .collect();
    if corrupt.len() <= max_keep {
        return 0;
    }
    corrupt.sort_by(|a, b| b.0.cmp(&a.0));
    let mut removed = 0usize;
    for (_, path) in corrupt.into_iter().skip(max_keep) {
        if fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Removes orphaned `<store_root>/proj-*` manifest directories whose ID is no longer present in
/// `retained_project_ids`, preventing evicted projects from resurrecting during crash recovery.
pub fn sweep_orphan_project_manifests(
    store_root: &Path,
    retained_project_ids: &std::collections::HashSet<String>,
) -> usize {
    let Ok(entries) = fs::read_dir(store_root) else {
        return 0;
    };
    let mut removed = 0usize;
    for entry in entries.take(512).flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !name.starts_with("proj-") || retained_project_ids.contains(&name) {
            continue;
        }
        if fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plumbing::hash_and_math::now_ms;

    #[test]
    fn test_deliverables_probe_sanitizer_symlink_and_ds_store_pruning() {
        assert_eq!(sanitize_human_folder_name("../../etc/passwd"), "etc passwd");
        assert_eq!(sanitize_human_folder_name(".hidden/secret:file*"), "hidden secret file");
        assert_eq!(sanitize_human_folder_name("   ...   "), "Untitled Project");

        let root = std::env::temp_dir().join(format!("heav3ns_deliv_unit_{}", now_ms()));
        fs::create_dir_all(&root).unwrap();

        // Empty managed project folder containing only macOS `.DS_Store` is safely pruned.
        let ds_folder = allocate_project_folder(&root, "Empty Preview").unwrap();
        fs::write(ds_folder.join(".DS_Store"), b"mac-finder-meta").unwrap();
        assert!(prune_empty_managed_project_folder(&root, &ds_folder));
        assert!(!ds_folder.exists());

        // Managed folder outside `<root>/Projects/` is NEVER pruned even if empty.
        let outside = root.join("External Empty");
        fs::create_dir_all(&outside).unwrap();
        assert!(!prune_empty_managed_project_folder(&root, &outside));
        assert!(outside.is_dir());

        #[cfg(unix)]
        {
            use std::os::unix::fs::{symlink, PermissionsExt};
            // Symlink candidate root MUST be rejected to prevent symlink redirection.
            let target = root.join("real_target");
            fs::create_dir_all(&target).unwrap();
            let link = root.join("symlink_majo");
            symlink(&target, &link).unwrap();
            assert!(
                validate_candidate_root(&link).is_none(),
                "validate_candidate_root must reject symlink roots"
            );

            // Read-only (0o500) directory probe MUST cleanly return false (TCC/EPERM parity).
            let ro_dir = root.join("readonly_desktop");
            fs::create_dir_all(&ro_dir).unwrap();
            fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o500)).unwrap();
            let writable = probe_directory_writable(&ro_dir);
            let _ = fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o700));
            if unsafe { libc::geteuid() } != 0 {
                assert!(!writable, "probe_directory_writable must return false on 0o500 dir");
            }
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_concurrent_folder_allocation_zero_collisions_and_visible_file_count() {
        use std::collections::HashSet;
        use std::sync::Arc;
        let root = Arc::new(
            std::env::temp_dir().join(format!("heav3ns_concurrent_alloc_{}", now_ms())),
        );
        fs::create_dir_all(root.as_ref()).unwrap();

        let mut handles = Vec::new();
        for _ in 0..16 {
            let r = Arc::clone(&root);
            handles.push(std::thread::spawn(move || {
                allocate_project_folder(&r, "Concurrent Launch").unwrap()
            }));
        }
        let paths: HashSet<PathBuf> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(
            paths.len(),
            16,
            "Atomic mkdir allocation must yield 16 strictly distinct folders under concurrency"
        );

        let sample = paths.iter().next().unwrap();
        fs::write(sample.join("brief.md"), b"# Brief").unwrap();
        fs::write(sample.join("deck.pdf"), b"%PDF").unwrap();
        fs::write(sample.join(".DS_Store"), b"finder").unwrap();
        fs::create_dir_all(sample.join(".git")).unwrap();
        assert_eq!(
            count_visible_deliverables(sample),
            2,
            "Visible deliverable counter must ignore dotfiles like .DS_Store and .git"
        );

        let _ = fs::remove_dir_all(root.as_ref());
    }

    #[test]
    fn test_corrupt_index_healing_and_bounded_touchless_sweeper() {
        use crate::domain::interfaces::{IBotRosterStore, IStudioProjectStore};
        use crate::infrastructure::bot_roster_store::BotRosterStore;
        use crate::infrastructure::studio_project_store::StudioProjectStore;
        use crate::domain::types::messages::{Role, SessionMessage};

        let ws = std::env::temp_dir().join(format!("heav3ns_store_sweep_{}", now_ms()));
        fs::create_dir_all(&ws).unwrap();

        let (p1_id, p1_ws, s1_id) = {
            let store = StudioProjectStore::open_for_workspace(&ws, None);
            let p1 = store.create_project("Brand Refresh", false, None).unwrap();
            let s1 = store.create_direct_session("Quarterly Notes").unwrap();
            let renamed = store.rename_direct_session(&s1.id, "Q4 Exec Notes").unwrap();
            assert_eq!(renamed.title, "Q4 Exec Notes");
            assert!(store.rename_direct_session(&s1.id, "   ").is_err());
            (p1.id, PathBuf::from(&p1.workspace_path), s1.id)
        };

        // Simulate catastrophic index corruption + external Finder deletion + orphan clutter!
        let store_dir = resolve_workspace_runtime_dir(&ws).join("projects");
        fs::write(store_dir.join("index.jsonb"), b"CORRUPT_PROJ_INDEX").unwrap();
        fs::write(store_dir.join("direct_chats.jsonb"), b"CORRUPT_DIRECT_INDEX").unwrap();
        fs::remove_dir_all(&p1_ws).unwrap();
        // Seed 12 excess corrupt quarantine files + 1 orphaned manifest dir + 1 empty orphan folder + 1 non-empty orphan folder!
        for i in 0..12 {
            fs::write(store_dir.join(format!("old.corrupt-{i}")), b"junk").unwrap();
        }
        fs::create_dir_all(store_dir.join("proj-evicted-999")).unwrap();
        fs::write(store_dir.join("proj-evicted-999/leftover.txt"), b"x").unwrap();

        let reopened = StudioProjectStore::open_for_workspace(&ws, None);
        let recovered_p1 = reopened
            .get_project(&p1_id)
            .expect("Project must be reconstructed from per-project manifest after index corruption");
        assert_eq!(recovered_p1.title, "Brand Refresh");
        assert!(Path::new(&recovered_p1.workspace_path).is_dir());
        let recovered_s1 = reopened
            .get_direct_session(&s1_id)
            .expect("Direct Chat session must recover from .bak after index corruption");
        assert_eq!(recovered_s1.title, "Q4 Exec Notes");

        // Excess corrupt files MUST be bounded to <= 8!
        let remaining_corrupt = fs::read_dir(&store_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
            .count();
        assert!(
            remaining_corrupt <= 8,
            "Sweeper must cap quarantine files at <= 8, found {remaining_corrupt}"
        );
        assert!(
            !store_dir.join("proj-evicted-999").exists(),
            "Sweeper must prune orphaned manifest directories"
        );

        // Seed stale probe + empty orphan project dir + non-empty orphan project dir -> run sweeper!
        let (deliv_root_str, _) = reopened.deliverables_root_info();
        let deliv_root = PathBuf::from(&deliv_root_str);
        let probe_file = deliv_root.join(".majo-rw-probe-99999-1");
        fs::write(&probe_file, b"stale").unwrap();
        let empty_orphan = deliv_root.join("Projects").join("Ghost Empty");
        fs::create_dir_all(&empty_orphan).unwrap();
        let nonempty_orphan = deliv_root.join("Projects").join("Saved User Work");
        fs::create_dir_all(&nonempty_orphan).unwrap();
        fs::write(nonempty_orphan.join("important.txt"), b"keep me").unwrap();

        let active_set = std::collections::HashSet::from([
            fs::canonicalize(&recovered_p1.workspace_path).unwrap(),
        ]);
        let (probes, empty_pruned) = sweep_stale_probes_and_empty_orphans(&deliv_root, &active_set, 0);
        assert_eq!(probes, 1);
        assert_eq!(empty_pruned, 1);
        assert!(!probe_file.exists());
        assert!(!empty_orphan.exists());
        assert!(
            nonempty_orphan.join("important.txt").is_file(),
            "Sweeper must NEVER delete a non-empty folder containing user files!"
        );

        // Orphaned session thread sweeper in BotRosterStore:
        let roster = BotRosterStore::open_for_workspace(&ws, None);
        roster
            .append_thread_message("direct-ghost-evicted", SessionMessage::new(Role::User, "old"))
            .unwrap();
        roster
            .append_thread_message(&recovered_s1.thread_key, SessionMessage::new(Role::User, "live"))
            .unwrap();
        let retained = reopened.all_retained_thread_keys();
        let (threads_swept, _) = roster.sweep_orphaned_session_threads(&retained);
        assert_eq!(threads_swept, 1, "Orphaned direct-* thread must be swept");
        assert!(
            !roster.load_thread(&recovered_s1.thread_key).is_empty(),
            "Retained session thread must stay intact"
        );

        let _ = fs::remove_dir_all(&ws);
    }
}
