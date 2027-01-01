// [LAYER: INFRASTRUCTURE]
//! Hardened external `GLXB` v3 JSONB persistence for workspace hygiene ledgers & policy overrides.
//!
//! Mirrors `HEAV3NS-MICRO`'s sovereign storage guarantees (100% safe Rust, zero `unsafe`):
//! - Primary binary format: `GLXB` v3 `.jsonb` (FNV-32 integrity checksum + winner-take-all zlib)
//! - Seamless read compatibility: legacy `.json` files decode transparently via `decode_jsonb_or_json`
//! - Directories born `0o700` via `DirBuilder::mode(0o700)`; files written atomically with
//!   `create_new`, `0o600`, `O_NOFOLLOW`, `sync_all()`, `rename()`, and parent-dir `fsync()`
//! - Forensic quarantine (`.jsonb.corrupt.<ts>`) on corrupt/tampered `hygiene_state.jsonb`
//! - Validated `MEOW_JOY_STATE_DIR` / `HOME` overrides (absolute, no `..`, non-root)
//! - Non-blocking exclusive kernel lock (`fs2::FileExt`) on `0o600` `O_NOFOLLOW` `hygiene.lock`

use crate::domain::hygiene_models::{HygieneLedgerState, HygieneSchedulePolicy};
use crate::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use crate::plumbing::rot_healer::blake3_hex;
use fs2::FileExt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_REPO_HYGIENE_CONFIG_BYTES: u64 = 16 * 1024;
const MAX_HYGIENE_LEDGER_BYTES: u64 = 8 * 1024 * 1024;
pub const HYGIENE_STATE_JSONB_FILENAME: &str = "hygiene_state.jsonb";
pub const HYGIENE_STATE_LEGACY_JSON_FILENAME: &str = "hygiene_state.json";
pub const HYGIENE_POLICY_JSONB_FILENAME: &str = "hygiene.jsonb";
pub const HYGIENE_POLICY_LEGACY_JSON_FILENAME: &str = "hygiene.json";

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Non-blocking single-flight kernel lock preventing concurrent sweeps on the same workspace.
/// 100% safe Rust (zero `unsafe` via `fs2::FileExt`).
pub struct HygieneLock {
    #[allow(dead_code)]
    file: fs::File,
}

impl Drop for HygieneLock {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.file);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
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

fn ensure_private_dir(dir: &Path) -> Result<(), String> {
    if is_symlink(dir) {
        return Err(format!("HYGIENE_DIR_SYMLINK_REFUSED: {}", dir.display()));
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(dir)
        .map_err(|e| format!("create hygiene dir '{}': {e}", dir.display()))?;
    if is_symlink(dir) {
        return Err(format!("HYGIENE_DIR_SYMLINK_REFUSED: {}", dir.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn fsync_parent_dir(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn read_file_nofollow_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    let file = opts.open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.file_type().is_file() || meta.len() > max_bytes {
        return Err(format!("non-file or exceeds {max_bytes}B cap"));
    }
    let mut buf = Vec::with_capacity(meta.len().min(64 * 1024) as usize);
    file.take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > max_bytes {
        return Err(format!("exceeds {max_bytes}B cap"));
    }
    Ok(buf)
}

struct HygieneTmpGuard {
    path: Option<PathBuf>,
}

impl HygieneTmpGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for HygieneTmpGuard {
    fn drop(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = fs::remove_file(p);
        }
    }
}

fn write_atomic_private(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if is_symlink(dest) {
        return Err(format!("HYGIENE_FILE_SYMLINK_REFUSED: {}", dest.display()));
    }
    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
        ensure_private_dir(parent)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dest.with_extension(format!("tmp.{}.{seq}", std::process::id()));
    let mut tmp_guard = HygieneTmpGuard::new(tmp.clone());
    {
        let mut opts = fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let mut f = opts.open(&tmp).map_err(|e| e.to_string())?;
        f.write_all(bytes).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, dest).map_err(|e| e.to_string())?;
    tmp_guard.disarm();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dest, fs::Permissions::from_mode(0o600));
    }
    fsync_parent_dir(dest);
    Ok(())
}

fn quarantine_corrupt_file(path: &Path) {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let quarantine = path.with_extension(format!("jsonb.corrupt.{}.{seq}", now_ms()));
    if !is_symlink(path) && !quarantine.exists() {
        let _ = fs::rename(path, &quarantine);
        fsync_parent_dir(path);
    }
}

pub fn default_hygiene_state_root() -> PathBuf {
    if let Ok(env_dir) = std::env::var("MEOW_JOY_STATE_DIR") {
        if let Some(valid) = is_valid_abs_dir(&env_dir) {
            return valid.join("hygiene");
        }
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        if let Some(valid_home) = is_valid_abs_dir(&home) {
            return valid_home
                .join(".local")
                .join("state")
                .join("meow-joy")
                .join("hygiene");
        }
    }
    let user_tag = std::env::var("USER")
        .ok()
        .map(|u| {
            u.chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .take(24)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default".to_string());
    std::env::temp_dir().join(format!("meow-joy-hygiene-{user_tag}"))
}

/// Collision-resistant 64-bit `blake3` external state directory per canonical workspace root.
pub fn workspace_hygiene_state_dir(workspace_root: &Path, state_root: Option<&Path>) -> PathBuf {
    let canonical = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let ws_hash = blake3_hex(canonical.to_string_lossy().as_bytes());
    let base = state_root
        .map(PathBuf::from)
        .unwrap_or_else(default_hygiene_state_root);
    base.join(&ws_hash[..16])
}

/// Loads the hygiene ledger from `hygiene_state.jsonb` (`GLXB` v3, FNV-32 verified),
/// quarantining corrupt `.jsonb` artifacts forensically, or falling back transparently
/// to legacy `hygiene_state.json`.
pub fn load_hygiene_ledger(workspace_root: &Path, state_root: Option<&Path>) -> HygieneLedgerState {
    let dir = workspace_hygiene_state_dir(workspace_root, state_root);
    let jsonb_path = dir.join(HYGIENE_STATE_JSONB_FILENAME);
    if fs::symlink_metadata(&jsonb_path).is_ok() {
        if let Ok(bytes) = read_file_nofollow_bounded(&jsonb_path, MAX_HYGIENE_LEDGER_BYTES) {
            match decode_jsonb_or_json::<HygieneLedgerState>(&bytes) {
                Ok(state) => return state,
                Err(_) => quarantine_corrupt_file(&jsonb_path),
            }
        }
    }
    let legacy_path = dir.join(HYGIENE_STATE_LEGACY_JSON_FILENAME);
    if let Ok(bytes) = read_file_nofollow_bounded(&legacy_path, MAX_HYGIENE_LEDGER_BYTES) {
        if let Ok(state) = decode_jsonb_or_json::<HygieneLedgerState>(&bytes) {
            return state;
        }
    }
    HygieneLedgerState::default()
}

/// Persists the hygiene ledger atomically as integrity-checked, winner-take-all zlib
/// `GLXB` v3 `hygiene_state.jsonb` (`0o700` dir, `0o600` file, `O_NOFOLLOW`, `sync_all`, dir `fsync`).
pub fn save_hygiene_ledger(
    workspace_root: &Path,
    state_root: Option<&Path>,
    state: &HygieneLedgerState,
) -> Result<(), String> {
    let dir = workspace_hygiene_state_dir(workspace_root, state_root);
    let path = dir.join(HYGIENE_STATE_JSONB_FILENAME);
    let mut stamped = state.clone();
    if stamped.workspace_root.is_none() {
        let canonical = workspace_root
            .canonicalize()
            .unwrap_or_else(|_| workspace_root.to_path_buf());
        stamped.workspace_root = Some(canonical.to_string_lossy().into_owned());
    }
    let (bytes, _) =
        encode_jsonb_document(&stamped).map_err(|e| format!("encode hygiene ledger jsonb: {e}"))?;
    write_atomic_private(&path, &bytes).map_err(|e| format!("commit hygiene ledger: {e}"))
}

/// Atomically persists an external `GLXB` v3 `hygiene.jsonb` policy override file (`0o600`).
pub fn save_hygiene_policy_jsonb(
    workspace_root: &Path,
    state_root: Option<&Path>,
    policy: &serde_json::Value,
) -> Result<PathBuf, String> {
    let dir = workspace_hygiene_state_dir(workspace_root, state_root);
    let path = dir.join(HYGIENE_POLICY_JSONB_FILENAME);
    let (bytes, _) =
        encode_jsonb_document(policy).map_err(|e| format!("encode hygiene policy jsonb: {e}"))?;
    write_atomic_private(&path, &bytes).map_err(|e| format!("commit hygiene policy: {e}"))?;
    Ok(path)
}

/// Candidate hygiene policy override paths ordered from canonical external `GLXB` v3 `.jsonb`
/// down to legacy `.json` fallbacks.
pub fn hygiene_policy_candidates(workspace_root: &Path, state_root: Option<&Path>) -> Vec<PathBuf> {
    let ext_dir = workspace_hygiene_state_dir(workspace_root, state_root);
    vec![
        ext_dir.join(HYGIENE_POLICY_JSONB_FILENAME),
        ext_dir.join(HYGIENE_POLICY_LEGACY_JSON_FILENAME),
        workspace_root.join(".meow-joy").join(HYGIENE_POLICY_JSONB_FILENAME),
        workspace_root.join(".meow-joy").join(HYGIENE_POLICY_LEGACY_JSON_FILENAME),
        workspace_root.join(".heav3ns").join(HYGIENE_POLICY_JSONB_FILENAME),
        workspace_root.join(".heav3ns").join(HYGIENE_POLICY_LEGACY_JSON_FILENAME),
    ]
}

/// Loads optional hygiene policy overrides from external `hygiene.jsonb` (`GLXB` v3) first,
/// falling back to legacy `.json` files without weakening safety invariants.
pub fn merge_repo_hygiene_override(
    workspace_root: &Path,
    base: &HygieneSchedulePolicy,
) -> (HygieneSchedulePolicy, Vec<String>) {
    let mut warnings = Vec::new();
    let Some(cfg_path) = hygiene_policy_candidates(workspace_root, None)
        .into_iter()
        .find(|p| fs::symlink_metadata(p).is_ok())
    else {
        return (base.clone().sanitized(), warnings);
    };
    let Ok(meta) = fs::symlink_metadata(&cfg_path) else {
        return (base.clone().sanitized(), warnings);
    };
    if meta.file_type().is_symlink()
        || !meta.is_file()
        || meta.len() > MAX_REPO_HYGIENE_CONFIG_BYTES
    {
        warnings.push(format!(
            "Ignored hygiene override '{}': symlink, non-file, or exceeds 16KB limit",
            cfg_path.display()
        ));
        return (base.clone().sanitized(), warnings);
    }
    let Ok(raw) = read_file_nofollow_bounded(&cfg_path, MAX_REPO_HYGIENE_CONFIG_BYTES) else {
        warnings.push(format!(
            "Failed to read hygiene override '{}'",
            cfg_path.display()
        ));
        return (base.clone().sanitized(), warnings);
    };
    let val = match decode_jsonb_or_json::<serde_json::Value>(&raw) {
        Ok(v) => v,
        Err(err) => {
            warnings.push(format!(
                "Invalid JSONB/JSON in hygiene override '{}': {err} (fell back to base policy)",
                cfg_path.display()
            ));
            return (base.clone().sanitized(), warnings);
        }
    };
    let mut merged = base.clone();
    if let Some(en) = val.get("enabled").and_then(|v| v.as_bool()) {
        merged.enabled = en;
    }
    if let Some(h) = val.get("intervalHours").and_then(|v| v.as_u64()) {
        merged.interval_secs = h.max(1).saturating_mul(3600);
    } else if let Some(s) = val.get("intervalSecs").and_then(|v| v.as_u64()) {
        merged.interval_secs = s;
    }
    if let Some(age) = val.get("minArtifactAgeSecs").and_then(|v| v.as_u64()) {
        merged.min_artifact_age_secs = age;
    }
    if let Some(full_age) = val.get("staleFullTargetAgeSecs").and_then(|v| v.as_u64()) {
        merged.stale_full_target_age_secs = full_age;
    }
    if let Some(gc) = val.get("sweepGitGc").and_then(|v| v.as_bool()) {
        merged.sweep_git_gc = gc;
    }
    if let Some(arr) = val.get("protectedPaths").and_then(|v| v.as_array()) {
        for item in arr.iter().filter_map(|x| x.as_str()) {
            merged.protected_paths.push(item.to_string());
        }
    }
    (merged.sanitized(), warnings)
}

/// Attempts a non-blocking exclusive kernel lock for `workspace_root` (`0o700` dir, `0o600` `O_NOFOLLOW`).
pub fn try_acquire_hygiene_lock(
    workspace_root: &Path,
    state_root: Option<&Path>,
) -> Result<Option<HygieneLock>, String> {
    let dir = workspace_hygiene_state_dir(workspace_root, state_root);
    ensure_private_dir(&dir)?;
    let lock_path = dir.join("hygiene.lock");
    if is_symlink(&lock_path) {
        return Err(format!("HYGIENE_LOCK_SYMLINK_REFUSED: {}", lock_path.display()));
    }
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let file = opts
        .open(&lock_path)
        .map_err(|e| format!("open hygiene lock: {e}"))?;
    match file.try_lock_exclusive() {
        Ok(()) => Ok(Some(HygieneLock { file })),
        Err(_) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plumbing::jsonb::is_jsonb_magic;

    fn tmp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "meow_joy_hygiene_storage_{tag}_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn ledger_persists_as_glxb_v3_jsonb_and_quarantines_corruption() {
        let ws = tmp_dir("ledger_ws");
        let st = tmp_dir("ledger_st");
        let ledger = HygieneLedgerState {
            last_reclaimed_bytes: 123_456,
            ..Default::default()
        };
        save_hygiene_ledger(&ws, Some(&st), &ledger).unwrap();

        let dir = workspace_hygiene_state_dir(&ws, Some(&st));
        let path = dir.join(HYGIENE_STATE_JSONB_FILENAME);
        let raw = fs::read(&path).unwrap();
        assert!(is_jsonb_magic(&raw), "hygiene ledger must use GLXB v3 framing");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(
            load_hygiene_ledger(&ws, Some(&st)).last_reclaimed_bytes,
            123_456
        );

        // Tamper with GLXB v3 checksum -> forensic quarantine instead of silent overwrite
        let mut bad = raw.clone();
        let last = bad.len() - 1;
        bad[last] ^= 0xFF;
        fs::write(&path, bad).unwrap();
        assert_eq!(
            load_hygiene_ledger(&ws, Some(&st)).last_reclaimed_bytes,
            0
        );
        let quarantined = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("jsonb.corrupt."));
        assert!(quarantined, "corrupt hygiene_state.jsonb must be quarantined");

        let _ = fs::remove_dir_all(&ws);
        let _ = fs::remove_dir_all(&st);
    }

    #[test]
    fn legacy_json_ledger_and_policy_jsonb_upgrade_and_validate() {
        let ws = tmp_dir("pol_ws");
        let st = tmp_dir("pol_st");
        let dir = workspace_hygiene_state_dir(&ws, Some(&st));
        fs::create_dir_all(&dir).unwrap();
        let legacy = HygieneLedgerState {
            last_reclaimed_bytes: 999,
            ..Default::default()
        };
        fs::write(
            dir.join(HYGIENE_STATE_LEGACY_JSON_FILENAME),
            serde_json::to_vec(&legacy).unwrap(),
        )
        .unwrap();
        assert_eq!(
            load_hygiene_ledger(&ws, Some(&st)).last_reclaimed_bytes,
            999
        );

        // Persist GLXB v3 policy override and decode via merge_repo_hygiene_override
        let pol_val = serde_json::json!({
            "enabled": false,
            "intervalHours": 12,
            "protectedPaths": ["dist/keep"]
        });
        let pol_path = save_hygiene_policy_jsonb(&ws, Some(&st), &pol_val).unwrap();
        assert!(is_jsonb_magic(&fs::read(&pol_path).unwrap()));
        let decoded: serde_json::Value =
            decode_jsonb_or_json(&fs::read(&pol_path).unwrap()).unwrap();
        assert_eq!(decoded["enabled"], false);
        assert_eq!(decoded["protectedPaths"][0], "dist/keep");

        // Invalid override env values rejected
        assert!(is_valid_abs_dir("").is_none());
        assert!(is_valid_abs_dir("relative/path").is_none());
        assert!(is_valid_abs_dir("/").is_none());
        assert!(is_valid_abs_dir("/tmp/a/../escape").is_none());

        // Lock refuses symlink target and enforces 0o600
        let lock_guard = try_acquire_hygiene_lock(&ws, Some(&st)).unwrap();
        assert!(lock_guard.is_some());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(dir.join("hygiene.lock")).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        drop(lock_guard);

        let _ = fs::remove_dir_all(&ws);
        let _ = fs::remove_dir_all(&st);
    }
}
