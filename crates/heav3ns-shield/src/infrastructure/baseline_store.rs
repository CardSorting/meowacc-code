// [LAYER: INFRASTRUCTURE]
//! External-state atomic, concurrency-safe (`PID+ns` temp file), `0o600`-permissioned,
//! BLAKE3 tamper-evident JSON baseline store (`~/.local/state/heav3ns-shield` by default)
//! guaranteeing zero target-repository pollution.

use crate::domain::interfaces::IBaselineStore;
use crate::domain::models::ShieldBaseline;
use crate::domain::repo_invariants::verify_baseline_integrity;
use crate::plumbing::hashing::blake3_hex;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct FsBaselineStore {
    state_dir: PathBuf,
}

impl FsBaselineStore {
    pub fn new(state_dir: Option<PathBuf>) -> Self {
        let dir = state_dir.unwrap_or_else(default_state_dir);
        Self { state_dir: dir }
    }

    fn baseline_path(&self, repo_root: &str) -> PathBuf {
        let key = blake3_hex(repo_root.as_bytes());
        self.state_dir.join(format!("baseline_{}.json", &key[..16]))
    }
}

pub fn default_state_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg).join("heav3ns-shield");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home).join(".local/state/heav3ns-shield");
    }
    std::env::temp_dir().join("heav3ns-shield-state")
}

impl IBaselineStore for FsBaselineStore {
    fn load_latest(&self, repo_root: &str) -> Result<Option<ShieldBaseline>, String> {
        let path = self.baseline_path(repo_root);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return Ok(None);
        };
        if meta.file_type().is_symlink() {
            return Err(format!(
                "BASELINE_SYMLINK_REFUSED: refusing to read symlink baseline '{}'",
                path.display()
            ));
        }
        let raw = fs::read_to_string(&path)
            .map_err(|e| format!("failed to read baseline '{}': {e}", path.display()))?;
        let parsed: ShieldBaseline = serde_json::from_str(&raw)
            .map_err(|e| format!("corrupt baseline json '{}': {e}", path.display()))?;
        verify_baseline_integrity(&parsed)?;
        Ok(Some(parsed))
    }

    fn save_baseline(&self, baseline: &ShieldBaseline) -> Result<String, String> {
        fs::create_dir_all(&self.state_dir).map_err(|e| {
            format!(
                "failed to create state dir '{}': {e}",
                self.state_dir.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.state_dir, fs::Permissions::from_mode(0o700));
        }
        let path = self.baseline_path(&baseline.repo_root);
        if let Ok(meta) = fs::symlink_metadata(&path)
            && meta.file_type().is_symlink()
        {
            return Err(format!(
                "BASELINE_SYMLINK_REFUSED: refusing to overwrite symlink baseline '{}'",
                path.display()
            ));
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = self
            .state_dir
            .join(format!(".baseline_{}_{}.tmp", std::process::id(), nonce));
        let json = serde_json::to_string_pretty(baseline)
            .map_err(|e| format!("failed to serialize baseline: {e}"))?;
        fs::write(&tmp, json)
            .map_err(|e| format!("failed to write temp baseline '{}': {e}", tmp.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp, &path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!(
                "failed to atomically replace baseline '{}': {e}",
                path.display()
            )
        })?;
        Ok(path.to_string_lossy().to_string())
    }
}
