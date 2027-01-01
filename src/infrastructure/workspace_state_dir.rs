// [LAYER: INFRASTRUCTURE]
//! External per-workspace runtime state directory resolver.
//!
//! All internal governing state — sharded `.jsonb` context pools, bot rosters/threads,
//! blackboards, autopilot state, executive directives, looping-engineer knowledge bases,
//! job queues, action WALs, DR snapshots/quarantine, agent keychain material, and media
//! captures — lives strictly outside user repositories under:
//!   `<state_root>/workspace-state/<sha256_prefix_24>/`
//!
//! Hardening guarantees:
//! - Directories are born `0o700` via `DirBuilder::mode(0o700)` (zero umask window).
//! - Files are written atomically with `O_NOFOLLOW`, `0o600`, `sync_all()`, `rename()`,
//!   and parent-directory `fsync()`.
//! - Cross-process POSIX `flock(LOCK_EX)` on `.migration.lock` serializes legacy imports.
//! - O(1) bounded in-process cache eliminates repeated disk reads after migration settles.
//! - Validated `HEAV3NS_STATE_DIR` and `HOME` (absolute, no `..`, non-root).
//! - UID-scoped temp fallback (`heav3ns-state-<uid>`) on shared multi-user systems.

use crate::infrastructure::confined_fs_openat::{ensure_dir_confined_nofollow, open_regular_file_confined_nofollow, path_has_trailing_slash_or_dot, read_file_confined_nofollow, strip_trailing_slashes_and_dots, unlink_file_confined_nofollow, walk_regular_files_confined_nofollow, write_atomic_confined_nofollow};
use crate::plumbing::hash_and_math::sha256_hex;
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_LEGACY_MIGRATE_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_LEGACY_MIGRATE_TOTAL_BYTES: u64 = 128 * 1024 * 1024;
const MAX_LEGACY_MIGRATE_FILES: usize = 1024;
const MAX_LEGACY_MIGRATE_DEPTH: usize = 6;
const MAX_MIGRATION_CACHE_ENTRIES: usize = 4096;
const STATE_NAMESPACE_DIR: &str = "workspace-state";
const MIGRATION_SENTINEL_FILENAME: &str = ".legacy_migration.jsonb";
const MIGRATION_SENTINEL_LEGACY_FILENAME: &str = ".legacy_migration.json";
const MIGRATION_LOCK_FILENAME: &str = ".migration.lock";
pub const WORKSPACE_ORIGIN_JSONB_FILENAME: &str = ".workspace_origin.jsonb";
pub const WORKSPACE_ORIGIN_LEGACY_JSON_FILENAME: &str = ".workspace_origin.json";

/// Typed binary `.jsonb` origin descriptor stamped into every live workspace runtime/CAS dir
/// so single-pass orphan GC can verify live vs. deleted workspaces in O(1) without dynamic JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceOriginRecord {
    pub version: u32,
    pub workspace_path: String,
    #[serde(default)]
    pub created_at_ms: u64,
}

static MIGRATION_LOCK: Mutex<()> = Mutex::new(());

fn completed_cache() -> &'static Mutex<HashSet<(PathBuf, String)>> {
    static CACHE: OnceLock<Mutex<HashSet<(PathBuf, String)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashSet::new()))
}

fn cache_contains(runtime_root: &Path, key: &str) -> bool {
    completed_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&(runtime_root.to_path_buf(), key.to_string()))
}

fn cache_insert(runtime_root: &Path, key: &str) {
    let mut cache = completed_cache().lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= MAX_MIGRATION_CACHE_ENTRIES {
        cache.clear();
    }
    cache.insert((runtime_root.to_path_buf(), key.to_string()));
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyMigrationSentinel {
    version: u32,
    completed_keys: BTreeSet<String>,
}

struct MigrationBudget {
    files_copied: usize,
    bytes_copied: u64,
}

fn is_safe_relative_path(rel: &str) -> bool {
    if rel.is_empty() || rel.contains('\0') {
        return false;
    }
    Path::new(rel)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
}

fn is_valid_abs_dir(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let p = PathBuf::from(trimmed);
    if !p.is_absolute() {
        return None;
    }
    let has_parent_dir = p.components().any(|c| matches!(c, Component::ParentDir));
    let normal_count = p.components().filter(|c| matches!(c, Component::Normal(_))).count();
    if has_parent_dir || normal_count == 0 {
        return None;
    }
    Some(p)
}

pub(crate) fn is_symlink(path: &Path) -> bool {
    let clean = strip_trailing_slashes_and_dots(path);
    fs::symlink_metadata(&clean)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

pub(crate) fn fallback_temp_state_root() -> PathBuf {
    #[cfg(unix)]
    {
        let uid = unsafe { libc::geteuid() };
        std::env::temp_dir().join(format!("heav3ns-state-{uid}"))
    }
    #[cfg(not(unix))]
    {
        std::env::temp_dir().join("heav3ns-state")
    }
}

/// Returns true iff `workspace_root` resides inside an OS ephemeral temp directory
/// (`/tmp`, `/private/tmp`, `/var/folders`, `std::env::temp_dir()`).
/// Prevents unit tests and ephemeral scratch folders from permanently polluting `$HOME/.heav3ns/`.
pub fn is_ephemeral_temp_workspace(workspace_root: &Path) -> bool {
    let canon = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let temp = std::env::temp_dir();
    let canon_temp = temp.canonicalize().unwrap_or_else(|_| temp.clone());
    if canon.starts_with(&canon_temp) || canon.starts_with(&temp) {
        return true;
    }
    #[cfg(unix)]
    {
        let s = canon.to_string_lossy();
        if s.starts_with("/tmp/")
            || s == "/tmp"
            || s.starts_with("/private/tmp/")
            || s == "/private/tmp"
            || s.starts_with("/var/folders/")
            || s.starts_with("/private/var/folders/")
        {
            return true;
        }
    }
    false
}

/// Resolves the state root appropriate for `workspace_root` — isolating ephemeral temp workspaces
/// into `heav3ns-state-<uid>` under OS temp instead of permanently polluting `$HOME/.heav3ns/`.
pub fn state_root_for_workspace(workspace_root: &Path) -> PathBuf {
    if let Ok(explicit) = std::env::var("HEAV3NS_STATE_DIR") {
        if let Some(valid) = is_valid_abs_dir(&explicit) {
            return valid;
        }
    }
    if is_ephemeral_temp_workspace(workspace_root) {
        return fallback_temp_state_root();
    }
    base_state_root()
}

/// Atomically stamps `.workspace_origin.jsonb` (compressed, checksummed binary `.jsonb`)
/// if missing, enabling ultra-fast typed origin checks during orphan workspace GC.
pub fn stamp_workspace_origin_jsonb_if_missing(runtime_dir: &Path, workspace_root: &Path) {
    let origin_path = runtime_dir.join(WORKSPACE_ORIGIN_JSONB_FILENAME);
    if origin_path.exists() || is_symlink(&origin_path) {
        return;
    }
    let canon = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let rec = WorkspaceOriginRecord {
        version: 1,
        workspace_path: canon.display().to_string(),
        created_at_ms: now_ms,
    };
    if let Ok((bytes, _)) = encode_jsonb_document(&rec) {
        let _ = write_atomic_private(&origin_path, &bytes);
    }
}

/// Reads `.workspace_origin.jsonb` (with automatic fallback to legacy `.workspace_origin.json`)
/// directly into a typed [`WorkspaceOriginRecord`] via `O_NOFOLLOW` bounded read.
pub fn read_workspace_origin_fast(bucket_dir: &Path) -> Option<WorkspaceOriginRecord> {
    for fname in [WORKSPACE_ORIGIN_JSONB_FILENAME, WORKSPACE_ORIGIN_LEGACY_JSON_FILENAME] {
        if let Ok(Some(bytes)) = read_file_confined_nofollow(bucket_dir, Path::new(fname), 16 * 1024) {
            if let Ok(rec) = decode_jsonb_or_json::<WorkspaceOriginRecord>(&bytes) {
                return Some(rec);
            }
        }
    }
    None
}

fn base_state_root() -> PathBuf {
    if let Ok(explicit) = std::env::var("HEAV3NS_STATE_DIR") {
        if let Some(valid) = is_valid_abs_dir(&explicit) {
            return valid;
        }
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        if let Some(valid_home) = is_valid_abs_dir(&home) {
            return valid_home.join(".heav3ns");
        }
    }
    fallback_temp_state_root()
}

/// Returns the resolved external workspace-state namespace root (`<state_root>/workspace-state`).
pub fn external_state_namespace_root() -> PathBuf {
    base_state_root().join(STATE_NAMESPACE_DIR)
}

/// Canonical 24-hex SHA-256 identity hash for `workspace_root` (symlink-stable across `/var` vs `/private/var`).
pub fn canonical_workspace_tag(workspace_root: &Path) -> String {
    let canonical_ws = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    sha256_hex(canonical_ws.to_string_lossy().as_bytes())[..24].to_string()
}

/// Ensures an internal runtime directory exists strictly via kernel `openat(O_DIRECTORY|O_NOFOLLOW)`
/// from `/` + `mkdirat(0o700)` + fd-based `fchmod(0o700)` (never traversing ancestor symlinks or `/.`).
pub fn ensure_private_runtime_dir(dir: &Path) -> Result<(), String> {
    #[cfg(not(unix))]
    if is_symlink(dir) {
        return Err(format!("RUNTIME_DIR_SYMLINK_REFUSED: {}", dir.display()));
    }
    ensure_dir_confined_nofollow(dir).map_err(|e| {
        if e.contains("SYMLINK_REFUSED") {
            format!("RUNTIME_DIR_SYMLINK_REFUSED: {}: {e}", dir.display())
        } else {
            e
        }
    })
}

fn split_confined_parent_and_leaf(path: &Path) -> Result<(PathBuf, PathBuf), String> {
    if is_symlink(path) {
        return Err(format!("RUNTIME_FILE_SYMLINK_REFUSED: {}", path.display()));
    }
    if path_has_trailing_slash_or_dot(path) {
        return Err(format!(
            "RUNTIME_FILE_INVALID_DEST: trailing slash or dot cannot target regular file '{}'",
            path.display()
        ));
    }
    let leaf = path
        .file_name()
        .ok_or_else(|| format!("RUNTIME_FILE_INVALID_DEST: {}", path.display()))?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Ok((parent.to_path_buf(), PathBuf::from(leaf)))
}

/// Reads a private runtime file strictly via kernel `openat(O_DIRECTORY|O_NOFOLLOW)` from `/` + `O_NONBLOCK`,
/// rejecting symlinked ancestors, parent dirs, leaf symlinks, trailing `/`/`/.`, FIFOs, and oversized files.
pub fn read_file_private_confined(path: &Path, max_bytes: usize) -> Result<Option<Vec<u8>>, String> {
    let (parent, leaf) = split_confined_parent_and_leaf(path)?;
    read_file_confined_nofollow(&parent, &leaf, max_bytes)
}

/// Unlinks a private regular file strictly via kernel `openat` from `/` + `fstatat(AT_SYMLINK_NOFOLLOW)` + `unlinkat`.
pub fn remove_file_private_confined(path: &Path) -> Result<bool, String> {
    let (parent, leaf) = split_confined_parent_and_leaf(path)?;
    unlink_file_confined_nofollow(&parent, &leaf)
}

/// Atomically writes `bytes` to `dest` via kernel `openat(O_DIRECTORY|O_NOFOLLOW)` from `/` + `fstatat` +
/// `O_CREAT|O_EXCL|O_NOFOLLOW` (`0o600`), `sync_all()`, `renameat()`, and checked parent `fsync()`.
pub fn write_atomic_private(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    let (parent, leaf) = split_confined_parent_and_leaf(dest)?;
    ensure_private_runtime_dir(&parent)?;
    write_atomic_confined_nofollow(&parent, &leaf, bytes)
}

/// Resolves the private external runtime state directory for `workspace_root`:
/// `<state_root>/workspace-state/<sha256_prefix_24>/`.
///
/// Never creates or touches `<workspace_root>/.heav3ns/`.
pub fn resolve_workspace_runtime_dir(workspace_root: &Path) -> PathBuf {
    let ws_hash = canonical_workspace_tag(workspace_root);
    let base = state_root_for_workspace(workspace_root);
    let ns_root = base.join(STATE_NAMESPACE_DIR);
    let runtime_dir = ns_root.join(ws_hash);
    if ensure_private_runtime_dir(&base).is_ok()
        && ensure_private_runtime_dir(&ns_root).is_ok()
        && ensure_private_runtime_dir(&runtime_dir).is_ok()
    {
        stamp_workspace_origin_jsonb_if_missing(&runtime_dir, workspace_root);
    }
    runtime_dir
}

fn acquire_migration_flock(runtime_root: &Path) -> Result<fs::File, String> {
    ensure_private_runtime_dir(runtime_root)?;
    let lock_path = runtime_root.join(MIGRATION_LOCK_FILENAME);
    let file = open_regular_file_confined_nofollow(&lock_path, true, true)?
        .ok_or_else(|| "migration lock open returned None".to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        // meow-trust-ignore: SEC-104 reason="FD-based fchmod(0o600) on confined migration lock fd" owner="@platform-sec"
        let _ = unsafe { libc::fchmod(file.as_raw_fd(), 0o600) };
        loop {
            // meow-trust-ignore: SEC-104 reason="POSIX flock(LOCK_EX) on validated migration lock fd with EINTR retry" owner="@platform-sec"
            let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
            if rc == 0 {
                break;
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return Err(format!("migration flock failed: {err}"));
        }
    }
    Ok(file)
}

fn runtime_root_for_dest(dest: &Path, legacy_rel: &str) -> Option<PathBuf> {
    let depth = Path::new(legacy_rel).components().count();
    let mut cur = dest;
    for _ in 0..depth {
        cur = cur.parent()?;
    }
    Some(cur.to_path_buf())
}

fn load_sentinel(runtime_root: &Path) -> LegacyMigrationSentinel {
    for fname in [MIGRATION_SENTINEL_FILENAME, MIGRATION_SENTINEL_LEGACY_FILENAME] {
        if let Ok(Some(bytes)) = read_file_confined_nofollow(runtime_root, Path::new(fname), 256 * 1024) {
            if let Ok(doc) = decode_jsonb_or_json::<LegacyMigrationSentinel>(&bytes) {
                return doc;
            }
        }
    }
    LegacyMigrationSentinel::default()
}

fn mark_migrated(runtime_root: &Path, sentinel: &mut LegacyMigrationSentinel, key: &str) {
    sentinel.version = 1;
    sentinel.completed_keys.insert(key.to_string());
    if let Ok((bytes, _)) = encode_jsonb_document(sentinel) {
        let _ = write_atomic_private(&runtime_root.join(MIGRATION_SENTINEL_FILENAME), &bytes);
    }
}

/// One-way, read-only, cross-process locked, sentinel-guarded legacy import of
/// `<workspace>/.heav3ns/<legacy_rel>` into `dest`. Never writes to or creates `<workspace>/.heav3ns/`.
pub fn migrate_legacy_file_if_missing(workspace_root: &Path, dest: &Path, legacy_rel: &str) {
    if !is_safe_relative_path(legacy_rel) {
        return;
    }
    let runtime_root = runtime_root_for_dest(dest, legacy_rel);
    if let Some(ref root) = runtime_root {
        if cache_contains(root, legacy_rel) {
            return;
        }
    }
    let _guard = MIGRATION_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _flock = if let Some(root) = runtime_root.as_deref() {
        match acquire_migration_flock(root) {
            Ok(f) => Some(f),
            Err(_) => return,
        }
    } else {
        None
    };
    let mut sentinel = runtime_root
        .as_deref()
        .map(load_sentinel)
        .unwrap_or_default();
    if sentinel.completed_keys.contains(legacy_rel) {
        if let Some(ref root) = runtime_root {
            cache_insert(root, legacy_rel);
        }
        return;
    }
    if dest.exists() {
        if let Some(ref root) = runtime_root {
            mark_migrated(root, &mut sentinel, legacy_rel);
            cache_insert(root, legacy_rel);
        }
        return;
    }
    let canon_ws = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let legacy_rel_path = Path::new(".heav3ns").join(legacy_rel);
    match read_file_confined_nofollow(
        &canon_ws,
        &legacy_rel_path,
        MAX_LEGACY_MIGRATE_FILE_BYTES as usize,
    ) {
        Ok(Some(bytes)) => {
            if write_atomic_private(dest, &bytes).is_ok() {
                if let Some(ref root) = runtime_root {
                    mark_migrated(root, &mut sentinel, legacy_rel);
                    cache_insert(root, legacy_rel);
                }
            }
        }
        Ok(None) => {
            if let Some(ref root) = runtime_root {
                cache_insert(root, legacy_rel);
            }
        }
        Err(_) => {}
    }
}

/// One-way, read-only, cross-process locked, crash-resumable, sentinel-guarded legacy import of
/// `<workspace>/.heav3ns/<legacy_rel>` into `dest_dir`.
/// Never writes to, deletes from, or creates `<workspace>/.heav3ns/`.
pub fn migrate_legacy_dir_if_missing(workspace_root: &Path, dest_dir: &Path, legacy_rel: &str) {
    if !is_safe_relative_path(legacy_rel) {
        return;
    }
    let runtime_root = runtime_root_for_dest(dest_dir, legacy_rel);
    if let Some(ref root) = runtime_root {
        if cache_contains(root, legacy_rel) {
            return;
        }
    }
    let _guard = MIGRATION_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _flock = if let Some(root) = runtime_root.as_deref() {
        match acquire_migration_flock(root) {
            Ok(f) => Some(f),
            Err(_) => return,
        }
    } else {
        None
    };
    let mut sentinel = runtime_root
        .as_deref()
        .map(load_sentinel)
        .unwrap_or_default();
    if sentinel.completed_keys.contains(legacy_rel) {
        if let Some(ref root) = runtime_root {
            cache_insert(root, legacy_rel);
        }
        return;
    }
    let canon_ws = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let legacy_anchor = canon_ws.join(".heav3ns").join(legacy_rel);
    let walked = match walk_regular_files_confined_nofollow(
        &legacy_anchor,
        None,
        MAX_LEGACY_MIGRATE_DEPTH,
        MAX_LEGACY_MIGRATE_FILES,
    ) {
        Ok(files) if files.is_empty() => {
            if !legacy_anchor.exists() && !is_symlink(&legacy_anchor) {
                if let Some(ref root) = runtime_root {
                    cache_insert(root, legacy_rel);
                }
            }
            return;
        }
        Ok(files) => files,
        Err(_) => return,
    };
    if ensure_private_runtime_dir(dest_dir).is_err() {
        return;
    }
    let mut budget = MigrationBudget {
        files_copied: 0,
        bytes_copied: 0,
    };
    let mut all_ok = true;
    for (rel_str, _size) in walked {
        if budget.files_copied >= MAX_LEGACY_MIGRATE_FILES
            || budget.bytes_copied >= MAX_LEGACY_MIGRATE_TOTAL_BYTES
        {
            all_ok = false;
            break;
        }
        if rel_str.contains(".mig.") || rel_str.contains(".tmp.") {
            continue;
        }
        let rel_p = Path::new(&rel_str);
        let dest_path = dest_dir.join(rel_p);
        if dest_path.exists() {
            continue;
        }
        let remaining = MAX_LEGACY_MIGRATE_TOTAL_BYTES.saturating_sub(budget.bytes_copied);
        let cap = MAX_LEGACY_MIGRATE_FILE_BYTES.min(remaining) as usize;
        match read_file_confined_nofollow(&legacy_anchor, rel_p, cap) {
            Ok(Some(bytes)) => {
                if write_atomic_private(&dest_path, &bytes).is_ok() {
                    budget.files_copied += 1;
                    budget.bytes_copied += bytes.len() as u64;
                } else {
                    all_ok = false;
                }
            }
            _ => {
                all_ok = false;
            }
        }
    }
    if all_ok {
        if let Some(ref root) = runtime_root {
            mark_migrated(root, &mut sentinel, legacy_rel);
            cache_insert(root, legacy_rel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plumbing::hash_and_math::now_ms;

    fn tmp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "heav3ns_wsstate_{tag}_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn rejects_invalid_state_dir_overrides() {
        assert!(is_valid_abs_dir("").is_none());
        assert!(is_valid_abs_dir("relative/path").is_none());
        assert!(is_valid_abs_dir("/").is_none());
        assert!(is_valid_abs_dir("/tmp/a/../escape").is_none());
        assert!(is_valid_abs_dir("/tmp/ok\0bad").is_none());
        assert_eq!(
            is_valid_abs_dir("/tmp/heav3ns-valid-state"),
            Some(PathBuf::from("/tmp/heav3ns-valid-state"))
        );
    }

    #[test]
    fn canonical_workspace_tag_matches_across_symlinked_paths() {
        let real = tmp_dir("canon_real");
        #[cfg(unix)]
        {
            let link = std::env::temp_dir().join(format!(
                "heav3ns_wsstate_canon_link_{}_{}",
                std::process::id(),
                now_ms()
            ));
            let _ = fs::remove_file(&link);
            std::os::unix::fs::symlink(&real, &link).unwrap();
            assert_eq!(canonical_workspace_tag(&real), canonical_workspace_tag(&link));
            let _ = fs::remove_file(&link);
        }
        let _ = fs::remove_dir_all(&real);
    }

    #[test]
    fn legacy_dir_migration_resumes_partial_copy_refuses_symlinks_and_prevents_resurrection() {
        let ws = tmp_dir("mig_ws");
        let rt = tmp_dir("mig_rt");
        let legacy = ws.join(".heav3ns/context_pools/bot-a");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("shard_0000.jsonb"), b"shard-zero").unwrap();
        fs::write(legacy.join("shard_0001.jsonb"), b"shard-one").unwrap();
        fs::write(legacy.join("stale.tmp.1"), b"skip-me").unwrap();

        #[cfg(unix)]
        {
            let outside = tmp_dir("outside");
            let secret = outside.join("secret.txt");
            fs::write(&secret, b"TOP_SECRET").unwrap();
            let _ = std::os::unix::fs::symlink(&secret, legacy.join("evil_link.jsonb"));

            let dest = rt.join("context_pools");
            // Simulate partial copy before crash: only shard_0000 exists yet
            fs::create_dir_all(dest.join("bot-a")).unwrap();
            fs::write(dest.join("bot-a/shard_0000.jsonb"), b"existing-zero").unwrap();

            migrate_legacy_dir_if_missing(&ws, &dest, "context_pools");
            assert_eq!(
                fs::read(dest.join("bot-a/shard_0000.jsonb")).unwrap(),
                b"existing-zero",
                "existing dest file must never be overwritten"
            );
            assert_eq!(
                fs::read(dest.join("bot-a/shard_0001.jsonb")).unwrap(),
                b"shard-one",
                "partial migration must resume and import missing shard"
            );
            assert!(!dest.join("bot-a/stale.tmp.1").exists());
            assert!(
                !dest.join("bot-a/evil_link.jsonb").exists(),
                "symlinked legacy file must NEVER be followed or copied"
            );

            // Sentinel prevents resurrection if operator purges external state later
            // (even after clearing in-process cache to simulate a brand-new process!)
            fs::remove_file(dest.join("bot-a/shard_0001.jsonb")).unwrap();
            completed_cache().lock().unwrap().clear();
            migrate_legacy_dir_if_missing(&ws, &dest, "context_pools");
            assert!(
                !dest.join("bot-a/shard_0001.jsonb").exists(),
                "persisted sentinel must prevent resurrecting legacy files across restarts"
            );

            // Permissions enforced 0o700 on dir and 0o600 on migrated file
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&dest).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(dest.join("bot-a/shard_0001.jsonb"))
                    .unwrap_or_else(|_| {
                        // Re-verify mode via a fresh atomic write since shard_0001 was purged above
                        let probe = dest.join("bot-a/mode_probe.jsonb");
                        write_atomic_private(&probe, b"ok").unwrap();
                        fs::metadata(&probe).unwrap()
                    })
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                fs::metadata(rt.join(MIGRATION_SENTINEL_FILENAME))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            let _ = fs::remove_dir_all(&outside);
        }
        let _ = fs::remove_dir_all(&ws);
        let _ = fs::remove_dir_all(&rt);
    }

    #[test]
    fn legacy_file_migration_never_creates_repo_dot_heav3ns() {
        let ws = tmp_dir("clean_ws");
        let rt = tmp_dir("clean_rt");
        let dest = rt.join("bots/roster.jsonb");
        migrate_legacy_file_if_missing(&ws, &dest, "bots/roster.jsonb");
        assert!(!ws.join(".heav3ns").exists());
        assert!(!dest.exists());
        let _ = fs::remove_dir_all(&ws);
        let _ = fs::remove_dir_all(&rt);
    }

    #[test]
    fn write_atomic_private_refuses_symlink_destination() {
        let root = tmp_dir("sym_dest");
        #[cfg(unix)]
        {
            let target = root.join("victim.txt");
            fs::write(&target, b"SAFE").unwrap();
            let link = root.join("link.jsonb");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            assert!(write_atomic_private(&link, b"OVERWRITE").is_err());
            assert_eq!(fs::read(&target).unwrap(), b"SAFE");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn privacy_guard_blocks_external_workspace_state_shell_access() {
        use crate::plumbing::titan_intent_privacy::scan_privacy_exfiltration;
        assert!(
            scan_privacy_exfiltration(
                "cat ~/.heav3ns/workspace-state/deadbeef0011223344556677/keychain/master.key"
            )
            .is_some(),
            "shell access to external workspace-state must be blocked"
        );
        assert!(
            scan_privacy_exfiltration(
                "ls ~/.heav3ns/workspace-state/deadbeef0011223344556677/context_pools/"
            )
            .is_some(),
            "shell access to internal context_pools must be blocked"
        );
        assert!(
            scan_privacy_exfiltration("cd ~/.heav3ns && cat workspace-state/abc/keychain/vault.json")
                .is_some(),
            "split cd+cat access to workspace-state must be blocked"
        );
    }
}
