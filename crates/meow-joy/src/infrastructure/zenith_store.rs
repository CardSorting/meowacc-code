// [LAYER: INFRASTRUCTURE]
//! Atomic JSON persistence for Zenith convergence sessions stored outside target repositories.

use crate::domain::interfaces::{IZenithStore, ZenithSession};
use crate::infrastructure::state_io::{default_state_subdir, locked_read_json, locked_write_json};
use std::fs;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

const MAX_RETAINED_ZENITH_SESSIONS: usize = 64;

#[derive(Debug, Clone)]
pub struct FsZenithStore {
    state_root: PathBuf,
}

impl FsZenithStore {
    pub fn new(state_root: Option<PathBuf>) -> Self {
        let resolved = state_root.unwrap_or_else(default_external_state_dir);
        Self {
            state_root: resolved,
        }
    }

    fn session_file(&self, session_id: &str) -> Result<PathBuf, String> {
        let safe = sanitize_session_id(session_id)?;
        Ok(self.state_root.join(format!("{safe}.json")))
    }
    fn prune_old_sessions(&self, keep_id: &str) {
        let Ok(rd) = fs::read_dir(&self.state_root) else {
            return;
        };
        let mut sessions: Vec<(u128, String, PathBuf)> = Vec::new();
        for entry in rd.flatten() {
            let path = entry.path();
            if !matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("jsonb" | "json")
            ) {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            sessions.push((mtime, stem.to_string(), path));
        }
        if sessions.len() <= MAX_RETAINED_ZENITH_SESSIONS {
            return;
        }
        sessions.sort_by_key(|(mtime, _, _)| *mtime);
        let excess = sessions.len() - MAX_RETAINED_ZENITH_SESSIONS;
        for (_, stem, old_path) in sessions.into_iter().take(excess) {
            if stem == keep_id {
                continue;
            }
            let _ = fs::remove_file(&old_path);
            let bak = PathBuf::from(format!("{}.bak", old_path.display()));
            let _ = fs::remove_file(&bak);
        }
    }
}

impl IZenithStore for FsZenithStore {
    fn load_session(&self, session_id: &str) -> Result<Option<ZenithSession>, String> {
        let path = self.session_file(session_id)?;
        locked_read_json(&path, &self.state_root.join("zenith.lock"))
    }

    fn save_session(&self, session: &ZenithSession) -> Result<(), String> {
        let path = self.session_file(&session.id)?;
        locked_write_json(&path, &self.state_root.join("zenith.lock"), session)?;
        self.prune_old_sessions(&session.id);
        Ok(())
    }

    fn list_sessions(&self) -> Result<Vec<ZenithSession>, String> {
        if !self.state_root.exists() {
            return Ok(Vec::new());
        }
        let mut seen = std::collections::HashSet::new();
        let mut sessions = Vec::new();
        let entries =
            fs::read_dir(&self.state_root).map_err(|e| format!("Failed to read state dir: {e}"))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("jsonb" | "json")
            ) {
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if !seen.insert(stem.to_string()) {
                    continue;
                }
                if let Ok(Some(session)) = self.load_session(stem) {
                    sessions.push(session);
                }
            }
        }
        sessions.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(sessions)
    }
}

fn sanitize_session_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "Invalid zenith session id `{raw}`: use 1-64 alphanumeric, `-`, or `_` characters."
        ));
    }
    Ok(trimmed.to_string())
}

pub fn default_external_state_dir() -> PathBuf {
    default_state_subdir("zenith")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::models::ZenithPolicy;
    use std::collections::HashMap;
    use tempfile::TempDir;

    #[test]
    fn rejects_path_traversal_and_corrupt_json_and_handles_concurrent_saves() {
        let dir = TempDir::new().unwrap();
        let store = FsZenithStore::new(Some(dir.path().to_path_buf()));

        assert!(store.load_session("../evil").is_err());
        assert!(store.load_session("").is_err());
        assert!(store.load_session("valid_id-1").unwrap().is_none());

        fs::write(dir.path().join("broken.json"), "{not-json").unwrap();
        assert!(store.load_session("broken").is_err());

        let sample = ZenithSession {
            id: "s1".into(),
            root_dir: ".".into(),
            status: "active".into(),
            policy: ZenithPolicy::default(),
            current_tier_index: 0,
            regression_streak: 0,
            plateau_streak: 0,
            passes: Vec::new(),
            next_directive: None,
            metadata: HashMap::new(),
        };
        std::thread::scope(|s| {
            for _ in 0..4 {
                let st = &store;
                let sess = &sample;
                s.spawn(move || {
                    st.save_session(sess).unwrap();
                });
            }
        });
        assert_eq!(store.list_sessions().unwrap().len(), 1);
    }
}
