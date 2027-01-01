// [LAYER: INFRASTRUCTURE]
//! Atomic `0o600` JSONB persistence adapter for Self-Driving Auto-Pilot missions & escalations
//! (external workspace runtime directory `bots/autopilot.jsonb`) respecting `IStorageDrManager` containment (`G24`).

use crate::domain::interfaces::{IAutopilotStore, IFileAutopilotStore, IStorageDrManager};
use crate::domain::types::autopilot_types::AutopilotSnapshot;
use crate::infrastructure::workspace_state_dir::{ensure_private_runtime_dir, migrate_legacy_file_if_missing, resolve_workspace_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::lock_unpoison;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const AUTOPILOT_FILENAME: &str = "autopilot.jsonb";
const ROADMAP_FILENAME: &str = "PROJECT_ROADMAP.md";
const MAX_AUTOPILOT_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Durable atomic JSONB store for Auto-Pilot missions and CEO-to-User escalation gates.
pub struct FileAutopilotStore {
    file_path: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
    io_lock: Mutex<()>,
}

impl FileAutopilotStore {
    pub fn open_for_workspace(
        workspace_root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Self {
        let dir = resolve_workspace_runtime_dir(workspace_root).join("bots");
        let _ = ensure_private_runtime_dir(&dir);
        let file_path = dir.join(AUTOPILOT_FILENAME);
        migrate_legacy_file_if_missing(workspace_root, &file_path, "bots/autopilot.jsonb");
        Self {
            file_path,
            dr,
            io_lock: Mutex::new(()),
        }
    }

    fn write_atomic(&self, bytes: &[u8]) -> Result<(), String> {
        if let Some(ref dr) = self.dr {
            if dr.containment_posture().safe_mode_active {
                return Err("AUTOPILOT_SAFE_MODE_READONLY: Storage DR safe mode is active".to_string());
            }
        }
        write_atomic_private(&self.file_path, bytes)
    }
}

impl IAutopilotStore for FileAutopilotStore {
    fn load_snapshot(&self) -> AutopilotSnapshot {
        let _guard = lock_unpoison(&self.io_lock);
        let Ok(meta) = fs::symlink_metadata(&self.file_path) else {
            return AutopilotSnapshot::default();
        };
        if meta.file_type().is_symlink() || meta.len() > MAX_AUTOPILOT_FILE_BYTES {
            return AutopilotSnapshot::default();
        }
        let Ok(bytes) = fs::read(&self.file_path) else {
            return AutopilotSnapshot::default();
        };
        serde_json::from_slice::<AutopilotSnapshot>(&bytes).unwrap_or_default()
    }

    fn save_snapshot(&self, snapshot: &AutopilotSnapshot) -> Result<(), String> {
        let _guard = lock_unpoison(&self.io_lock);
        let bytes =
            serde_json::to_vec(snapshot).map_err(|e| format!("serialize autopilot state: {e}"))?;
        self.write_atomic(&bytes)
    }

    fn save_roadmap_markdown(&self, markdown: &str) -> Result<(), String> {
        let _guard = lock_unpoison(&self.io_lock);
        if let Some(ref dr) = self.dr {
            if dr.containment_posture().safe_mode_active {
                return Err(
                    "AUTOPILOT_SAFE_MODE_READONLY: Storage DR safe mode is active".to_string(),
                );
            }
        }
        let dir = self
            .file_path
            .parent()
            .ok_or_else(|| "missing autopilot dir".to_string())?;
        fs::create_dir_all(dir).map_err(|e| format!("create autopilot dir: {e}"))?;
        let target = dir.join(ROADMAP_FILENAME);
        write_atomic_private(&target, markdown.as_bytes())
            .map_err(|e| format!("write roadmap file: {e}"))
    }
}

impl IFileAutopilotStore for FileAutopilotStore {}
