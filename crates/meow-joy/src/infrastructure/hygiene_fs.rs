// [LAYER: INFRASTRUCTURE]
//! Zero-Git-pollution external trash staging, O(depth)-RAM zero-per-file-alloc iterative
//! post-order directory removal with permission healing, build-directory kernel locks,
//! nanosecond-precision bounded measurement, and bounded self-pruning hygiene state persistence.
//! Strict DAG leaf: never imports `hygiene_ops` (zero circular module dependencies).

use crate::domain::hygiene_models::HygieneLedgerState;
pub use crate::infrastructure::hygiene_storage::{
    HygieneLock, default_hygiene_state_root, load_hygiene_ledger, save_hygiene_ledger,
    try_acquire_hygiene_lock, workspace_hygiene_state_dir,
};
use crate::infrastructure::workspace_fs::canonicalize_best_effort;
use crate::plumbing::hash_utils::now_ms;
use crate::plumbing::hygiene_utils::{
    is_ephemeral_temp_workspace_path, is_safe_relative_sweep_path, parse_staged_trash_timestamp_ms,
};
use crate::plumbing::jsonb::decode_jsonb_or_json;
use crate::plumbing::rot_healer::blake3_hex;
use fs2::FileExt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

const MAX_HEALING_DEPTH: usize = 256;
const MAX_HYGIENE_STATE_WORKSPACES: usize = 128;
const STALE_STATE_TTL_SECS: u64 = 14 * 24 * 3600;
const ORPHAN_TMP_AGE_SECS: u64 = 60;
const ORPHAN_TRASH_AGE_MS: u64 = 30 * 60 * 1_000;
const MAX_LEDGER_READ_BYTES: u64 = 64 * 1024;
const STATE_GC_INTERVAL_MS: u64 = 5 * 60 * 1_000;
const STATE_GC_SCAN_BUDGET: usize = 1_024;
const EXTERNAL_TRASH_DIR_NAME: &str = ".trash";

static TRASH_SEQ: AtomicU64 = AtomicU64::new(1);
static LAST_STATE_GC_MS: AtomicU64 = AtomicU64::new(0);

/// Exclusive non-blocking kernel lock guard held across cache renames/prunes (`.cargo-lock` / `.lock`).
pub struct BuildDirLockGuard {
    file: fs::File,
}
impl Drop for BuildDirLockGuard {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.file);
    }
}

fn try_acquire_existing_flock(lock_file: &Path) -> Result<Option<BuildDirLockGuard>, ()> {
    let Ok(meta) = fs::symlink_metadata(lock_file) else { return Ok(None); };
    if meta.file_type().is_symlink() || !meta.is_file() { return Ok(None); }
    let Ok(file) = fs::OpenOptions::new().read(true).write(true).open(lock_file) else { return Err(()); };
    if file.try_lock_exclusive().is_err() { return Err(()); }
    Ok(Some(BuildDirLockGuard { file }))
}

/// Acquires non-blocking exclusive kernel locks on any compiler lockfiles inside `dir`.
pub fn try_acquire_build_dir_locks(dir: &Path, dir_name: &str) -> Option<Vec<BuildDirLockGuard>> {
    let lock_names: &[&str] = match dir_name {
        "target" => &[".cargo-lock"],
        ".build" => &[".lock", "build.db-lock"],
        _ => return Some(Vec::new()),
    };
    let mut guards = Vec::new();
    for name in lock_names {
        match try_acquire_existing_flock(&dir.join(name)) {
            Ok(Some(g)) => guards.push(g),
            Ok(None) => {}
            Err(()) => return None,
        }
    }
    Some(guards)
}

pub fn is_build_dir_actively_locked(dir: &Path, dir_name: &str) -> bool {
    try_acquire_build_dir_locks(dir, dir_name).is_none()
}

pub fn file_allocated_bytes(meta: &fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let blocks_bytes = meta.blocks().saturating_mul(512);
        if blocks_bytes > 0 && blocks_bytes < meta.len() {
            blocks_bytes
        } else {
            meta.len()
        }
    }
    #[cfg(not(unix))]
    {
        meta.len()
    }
}

/// Measures size, file count, newest mtime (unix secs), and whether the walk cap was reached.
pub fn measure_path_bounded(path: &Path, remaining_budget: &mut usize) -> (u64, usize, u64, bool) {
    let (bytes, files, newest_nanos, hit_cap) = measure_path_bounded_nanos(path, remaining_budget);
    (bytes, files, (newest_nanos / 1_000_000_000) as u64, hit_cap)
}

/// Nanosecond-precision bounded measurement using `DirEntry::file_type()` (`d_type`) and
/// `DirEntry::metadata()` to avoid per-file `PathBuf` allocations and symlink `lstat` syscalls.
pub fn measure_path_bounded_nanos(
    path: &Path,
    remaining_budget: &mut usize,
) -> (u64, usize, u128, bool) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (0, 0, 0, false);
    };
    let mtime_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    if meta.file_type().is_symlink() {
        return (0, 0, mtime_nanos, false);
    }
    if meta.is_file() {
        *remaining_budget = remaining_budget.saturating_sub(1);
        return (file_allocated_bytes(&meta), 1, mtime_nanos, false);
    }
    if !meta.is_dir() {
        return (0, 0, mtime_nanos, false);
    }

    let mut total_bytes = 0u64;
    let mut file_count = 0usize;
    let mut newest_mtime = mtime_nanos;
    let mut hit_cap = false;
    let mut stack = vec![path.to_path_buf()];

    while let Some(dir) = stack.pop() {
        if *remaining_budget == 0 {
            hit_cap = true;
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            if *remaining_budget == 0 {
                hit_cap = true;
                break;
            }
            *remaining_budget = remaining_budget.saturating_sub(1);
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let Ok(m) = entry.metadata() else {
                continue;
            };
            if let Ok(mod_t) = m.modified() {
                if let Ok(dur) = mod_t.duration_since(UNIX_EPOCH) {
                    if dur.as_nanos() > newest_mtime {
                        newest_mtime = dur.as_nanos();
                    }
                }
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                total_bytes = total_bytes.saturating_add(file_allocated_bytes(&m));
                file_count += 1;
            }
        }
    }

    (total_bytes, file_count, newest_mtime, hit_cap)
}

fn resolved_state_root(state_root: Option<&Path>) -> PathBuf {
    state_root
        .map(PathBuf::from)
        .unwrap_or_else(default_hygiene_state_root)
}

fn workspace_hash_key(workspace_root: &Path) -> String {
    let canonical = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    blake3_hex(canonical.to_string_lossy().as_bytes())[..16].to_string()
}

fn entry_age_secs(path: &Path, now_secs: u64) -> u64 {
    let mtime = fs::symlink_metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    now_secs.saturating_sub(mtime)
}

fn dir_lock_is_held(dir: &Path) -> bool {
    let lock_path = dir.join("hygiene.lock");
    if fs::symlink_metadata(&lock_path).is_err() { return false; }
    let Ok(file) = fs::OpenOptions::new().read(true).write(true).open(&lock_path) else { return true; };
    match file.try_lock_exclusive() {
        Ok(()) => { let _ = fs2::FileExt::unlock(&file); false }
        Err(_) => true,
    }
}

enum LedgerProbe {
    Missing,
    Corrupt,
    Valid(Option<String>),
}

/// Lock-free, RAM-cache-bypassing bounded ledger probe used ONLY during state-root GC after
/// verifying `!dir_lock_is_held(dir)`. Avoids evicting hot L1 state cache entries and avoids
/// 1,000+ OS lock acquisitions while also detecting corrupt/truncated ledgers for immediate cleanup.
fn probe_ledger_for_gc(dir: &Path) -> LedgerProbe {
    let jb = dir.join("hygiene_state.jsonb");
    let json = dir.join("hygiene_state.json");
    let target = if jb.is_file() {
        &jb
    } else if json.is_file() {
        &json
    } else {
        return LedgerProbe::Missing;
    };
    let Ok(meta) = fs::symlink_metadata(target) else {
        return LedgerProbe::Missing;
    };
    if meta.file_type().is_symlink() || meta.len() == 0 || meta.len() > MAX_LEDGER_READ_BYTES {
        return LedgerProbe::Corrupt;
    }
    let Ok(bytes) = fs::read(target) else {
        return LedgerProbe::Corrupt;
    };
    match decode_jsonb_or_json::<HygieneLedgerState>(&bytes) {
        Ok(ledger) => LedgerProbe::Valid(ledger.workspace_root),
        Err(_) => LedgerProbe::Corrupt,
    }
}

/// Checks whether a staged external trash entry from ANOTHER workspace is truly stale using the
/// embedded `staged_at_ms` timestamp in `<ws_hash>-<pid>-<staged_at_ms>-<seq>` (immune to
/// POSIX `rename()` preserving the source `target/` directory's old mtime!).
fn is_external_trash_entry_stale(name: &str, path: &Path, now_ms_val: u64) -> bool {
    if let Some(staged_ms) = parse_staged_trash_timestamp_ms(name) {
        return now_ms_val.saturating_sub(staged_ms) >= ORPHAN_TRASH_AGE_MS;
    }
    let age_secs = entry_age_secs(path, now_ms_val / 1_000);
    age_secs >= ORPHAN_TRASH_AGE_MS / 1_000
}

/// Bounded self-pruning garbage collector for the external hygiene state root.
/// Prevents unbounded directory accumulation by:
/// 1. Removing state dirs whose recorded `workspace_root` no longer exists (e.g. deleted TempDirs).
/// 2. Removing lock-only / empty orphan dirs and stale entries past `STALE_STATE_TTL_SECS`.
/// 3. Enforcing a hard cap of `MAX_HYGIENE_STATE_WORKSPACES` via oldest-mtime eviction.
pub fn prune_hygiene_state_root(
    state_root: Option<&Path>,
    active_workspace_dir: Option<&Path>,
    force: bool,
) -> usize {
    let now = now_ms();
    if !force && state_root.is_none() {
        let prev = LAST_STATE_GC_MS.load(Ordering::Relaxed);
        if prev != 0 && now.saturating_sub(prev) < STATE_GC_INTERVAL_MS {
            return 0;
        }
        if LAST_STATE_GC_MS
            .compare_exchange(prev, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
        {
            return 0;
        }
    }

    let base = resolved_state_root(state_root);
    let Ok(rd) = fs::read_dir(&base) else {
        return 0;
    };
    let now_secs = now / 1_000;
    let scan_limit = if force {
        usize::MAX
    } else {
        STATE_GC_SCAN_BUDGET
    };

    let mut pruned = 0usize;
    let mut scanned = 0usize;
    let mut survivors: Vec<(u64, PathBuf)> = Vec::new();

    for entry in rd.flatten().take(scan_limit) {
        scanned += 1;
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let path = entry.path();

        if ft.is_file() {
            if name_str.contains(".tmp.")
                && entry_age_secs(&path, now_secs) >= ORPHAN_TMP_AGE_SECS
                && fs::remove_file(&path).is_ok()
            {
                pruned += 1;
            }
            continue;
        }
        if !ft.is_dir() || name_str == EXTERNAL_TRASH_DIR_NAME {
            continue;
        }
        if active_workspace_dir.is_some_and(|act| act == path) {
            continue;
        }
        if dir_lock_is_held(&path) {
            continue;
        }

        let mtime_secs = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let age_secs = now_secs.saturating_sub(mtime_secs);
        let should_prune = match probe_ledger_for_gc(&path) {
            LedgerProbe::Missing | LedgerProbe::Corrupt => age_secs >= ORPHAN_TMP_AGE_SECS,
            LedgerProbe::Valid(ws_root) => {
                let dead_workspace = ws_root.as_deref().is_some_and(|ws| {
                    !Path::new(ws).exists()
                        || (is_ephemeral_temp_workspace_path(ws) && age_secs >= ORPHAN_TMP_AGE_SECS)
                });
                dead_workspace || age_secs >= STALE_STATE_TTL_SECS
            }
        };

        if should_prune {
            if remove_dir_all_confined_healing(&path).is_ok() {
                pruned += 1;
            }
        } else {
            survivors.push((mtime_secs, path));
        }
    }

    if survivors.len() > MAX_HYGIENE_STATE_WORKSPACES {
        survivors.sort_by_key(|(mtime, _)| *mtime);
        let excess = survivors.len() - MAX_HYGIENE_STATE_WORKSPACES;
        for (_, old_dir) in survivors.into_iter().take(excess) {
            if !dir_lock_is_held(&old_dir) && remove_dir_all_confined_healing(&old_dir).is_ok() {
                pruned += 1;
            }
        }
    }

    // Also reap any stale external `.trash` entries left behind by crashed processes,
    // using the embedded staging timestamp (never the preserved source mtime!).
    let trash_root = base.join(EXTERNAL_TRASH_DIR_NAME);
    if let Ok(trd) = fs::read_dir(&trash_root) {
        for entry in trd.flatten().take(64) {
            let p = entry.path();
            let name = entry.file_name();
            if is_external_trash_entry_stale(&name.to_string_lossy(), &p, now) {
                let removed = if entry.file_type().map(|t| t.is_dir()).unwrap_or(true) {
                    remove_dir_all_confined_healing(&p).is_ok()
                } else {
                    fs::remove_file(&p).is_ok()
                };
                if removed {
                    pruned += 1;
                }
            }
        }
        let _ = fs::remove_dir(&trash_root);
    }

    // If a pre-existing backlog exceeded the per-pass budget and we actively made progress,
    // clear the throttle timestamp so the next sweep keeps draining without a 5-minute stall.
    if !force && state_root.is_none() && scanned >= scan_limit && pruned > 0 {
        LAST_STATE_GC_MS.store(0, Ordering::Relaxed);
    }

    pruned
}

/// Drains any leftover staged directories in `<state_root>/.trash` left by previously killed sweeps.
/// Returns `(reclaimed_bytes, reclaimed_files, warnings)`.
pub fn drain_external_trash(
    canon_workspace_root: &Path,
    state_root: Option<&Path>,
) -> (u64, usize, Vec<String>) {
    let trash_root = resolved_state_root(state_root).join(EXTERNAL_TRASH_DIR_NAME);
    let Ok(rd) = fs::read_dir(&trash_root) else {
        return (0, 0, Vec::new());
    };
    let ws_prefix = format!("{}-", workspace_hash_key(canon_workspace_root));
    let now_ms_val = now_ms();

    let mut reclaimed_bytes = 0u64;
    let mut reclaimed_files = 0usize;
    let mut warnings = Vec::new();
    let mut budget = 16_000usize;

    for entry in rd.flatten().take(64) {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let path = entry.path();
        let is_ours = name_str.starts_with(&ws_prefix);
        let is_stale_orphan = is_external_trash_entry_stale(&name_str, &path, now_ms_val);
        if !is_ours && !is_stale_orphan {
            continue;
        }
        let (bytes, files, _, _) = measure_path_bounded(&path, &mut budget);
        let res = if entry.file_type().map(|t| t.is_dir()).unwrap_or(true) {
            remove_dir_all_confined_healing(&path)
        } else {
            fs::remove_file(&path)
        };
        match res {
            Ok(()) => {
                reclaimed_bytes = reclaimed_bytes.saturating_add(bytes);
                reclaimed_files = reclaimed_files.saturating_add(files);
            }
            Err(e) => {
                warnings.push(format!(
                    "Failed to drain external trash '{}': {e}",
                    path.display()
                ));
            }
        }
    }
    let _ = fs::remove_dir(&trash_root);
    (reclaimed_bytes, reclaimed_files, warnings)
}

/// Removes a validated relative target strictly confined inside `canon_workspace_root`.
/// Uses O(1) same-volume external staging (`<state_root>/.trash/<ws>-<pid>-<ms>-<seq>`) so
/// ZERO untracked files EVER appear in Git; falls back to in-place bottom-up deletion on `EXDEV`
/// (never creating `.meow-sweep-trash-*` inside the repository working tree!).
pub fn remove_confined_target_with_state(
    canon_workspace_root: &Path,
    rel_path: &str,
    state_root: Option<&Path>,
) -> Result<(), String> {
    if !is_safe_relative_sweep_path(rel_path) {
        return Err(format!("Refusing unsafe sweep path: '{rel_path}'"));
    }
    let mut cursor = canon_workspace_root.to_path_buf();
    for seg in rel_path.split(['/', '\\']) {
        if seg.is_empty() {
            continue;
        }
        cursor.push(seg);
        let meta = match fs::symlink_metadata(&cursor) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("stat '{}': {e}", cursor.display())),
        };
        if meta.file_type().is_symlink() {
            return Err(format!(
                "Refusing to sweep symlink path component '{}'",
                cursor.display()
            ));
        }
    }
    let canon_target = match cursor.canonicalize() {
        Ok(c) => c,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("canonicalize '{}': {e}", cursor.display())),
    };
    if !canon_target.starts_with(canon_workspace_root) || canon_target == canon_workspace_root {
        return Err(format!(
            "Refusing path outside workspace root: '{}'",
            canon_target.display()
        ));
    }
    let meta = match fs::symlink_metadata(&canon_target) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("stat target '{}': {e}", canon_target.display())),
    };
    if !meta.is_dir() {
        return remove_file_healing(&canon_target)
            .map_err(|e| format!("remove_file '{}': {e}", canon_target.display()));
    }

    let target_name = canon_target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let build_locks = try_acquire_build_dir_locks(&canon_target, target_name)
        .ok_or_else(|| format!("Active compiler lock acquired on '{rel_path}'; skipping sweep"))?;

    // Primary path: O(1) atomic rename OUT of the repository into external `<state_root>/.trash/`.
    // Guard: resolve deepest existing ancestor via `canonicalize_best_effort` BEFORE `create_dir_all`
    // so even a non-existent `--state-dir` on symlinked `/var -> /private/var` never creates `.trash`
    // inside `canon_workspace_root`!
    let base_state = resolved_state_root(state_root);
    let canon_base = canonicalize_best_effort(&base_state);
    let state_outside_workspace = !canon_base.starts_with(canon_workspace_root);
    let trash_root = base_state.join(EXTERNAL_TRASH_DIR_NAME);
    if state_outside_workspace && fs::create_dir_all(&trash_root).is_ok() {
        let trash_outside = trash_root
            .canonicalize()
            .map(|c| !c.starts_with(canon_workspace_root))
            .unwrap_or(false);
        if trash_outside {
            let seq = TRASH_SEQ.fetch_add(1, Ordering::Relaxed);
            let staged_name = format!(
                "{}-{}-{}-{seq}",
                workspace_hash_key(canon_workspace_root),
                std::process::id(),
                now_ms()
            );
            let staged_path = trash_root.join(staged_name);
            if fs::rename(&canon_target, &staged_path).is_ok() {
                drop(build_locks);
                let res = remove_dir_all_confined_healing(&staged_path)
                    .map_err(|e| format!("remove staged trash '{}': {e}", staged_path.display()));
                let _ = fs::remove_dir(&trash_root);
                return res;
            }
        }
        let _ = fs::remove_dir(&trash_root);
    }

    // Cross-device (EXDEV) fallback: delete in-place inside the already-ignored directory while
    // holding compiler locks — NEVER rename into an unignored `.meow-sweep-trash-*` in Git!
    let res = remove_dir_all_confined_healing(&canon_target)
        .map_err(|e| format!("remove_dir_all '{}': {e}", canon_target.display()));
    drop(build_locks);
    res
}

/// Removes a validated relative target confined inside `canon_workspace_root` using the default external state root.
pub fn remove_confined_target(canon_workspace_root: &Path, rel_path: &str) -> Result<(), String> {
    remove_confined_target_with_state(canon_workspace_root, rel_path, None)
}

#[cfg(unix)]
fn heal_owner_perms(path: &Path, is_dir: bool) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return;
        }
        let mode = meta.permissions().mode();
        let desired = if is_dir { mode | 0o700 } else { mode | 0o600 };
        if desired != mode {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(desired));
        }
    }
}

#[cfg(not(unix))]
fn heal_owner_perms(_path: &Path, _is_dir: bool) {}

fn remove_file_healing(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => {
            heal_owner_perms(path, false);
            match fs::remove_file(path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
            }
        }
    }
}

fn unlink_empty_dir_retrying(dir: &Path) -> std::io::Result<()> {
    for attempt in 0..3 {
        match fs::remove_dir(dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e)
                if attempt < 2
                    && matches!(
                        e.kind(),
                        ErrorKind::PermissionDenied | ErrorKind::DirectoryNotEmpty
                    ) =>
            {
                heal_owner_perms(dir, true);
                if let Ok(rd) = fs::read_dir(dir) {
                    let mut scratch = dir.to_path_buf();
                    for entry in rd.flatten() {
                        scratch.push(entry.file_name());
                        if entry
                            .file_type()
                            .map(|t| t.is_dir() && !t.is_symlink())
                            .unwrap_or(false)
                        {
                            let _ = fs::remove_dir_all(&scratch);
                        } else {
                            let _ = remove_file_healing(&scratch);
                        }
                        scratch.pop();
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Iterative, stack-safe, O(depth)-RAM, zero-per-file-alloc post-order directory removal with
/// read-only (`0o444`/`0o555`) permission healing, symlink safety, and transient race retries.
pub fn remove_dir_all_confined_healing(root: &Path) -> std::io::Result<()> {
    if fs::remove_dir_all(root).is_ok() && fs::symlink_metadata(root).is_err() {
        return Ok(());
    }
    if fs::symlink_metadata(root).is_err() {
        return Ok(());
    }
    heal_owner_perms(root, true);

    // Single post-order state-machine stack `(dir, depth, expanded)` + reusable `PathBuf` scratch
    // buffer: O(depth) memory and ZERO heap allocations per regular file unlinked!
    let mut stack: Vec<(PathBuf, usize, bool)> = vec![(root.to_path_buf(), 0, false)];
    let mut scratch = PathBuf::with_capacity(256);

    while let Some((dir, depth, expanded)) = stack.pop() {
        if expanded {
            let _ = unlink_empty_dir_retrying(&dir);
            continue;
        }
        heal_owner_perms(&dir, true);
        if depth >= MAX_HEALING_DEPTH {
            let _ = fs::remove_dir_all(&dir);
            continue;
        }
        let rd = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(_) => {
                let _ = unlink_empty_dir_retrying(&dir);
                continue;
            }
        };
        scratch.clear();
        scratch.push(&dir);
        let mut child_dirs: Vec<PathBuf> = Vec::new();
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            scratch.push(entry.file_name());
            if ft.is_symlink() || !ft.is_dir() {
                let _ = remove_file_healing(&scratch);
            } else {
                child_dirs.push(scratch.clone());
            }
            scratch.pop();
        }
        stack.push((dir, depth, true));
        for child in child_dirs {
            stack.push((child, depth + 1, false));
        }
    }

    if fs::symlink_metadata(root).is_err() {
        Ok(())
    } else {
        fs::remove_dir_all(root)
    }
}
