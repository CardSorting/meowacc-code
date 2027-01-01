// [LAYER: INFRASTRUCTURE]
//! External filesystem store for Architectural Baselines (`FsArchBaselineStore`).
//! Persists baselines under `~/.local/state/meow-joy/arch/<repo-hash>/` with atomic writes
//! and path-traversal validation, never polluting target repositories.

use crate::domain::arch_models::{ArchitecturalBaseline, RemediationDecision};
use crate::domain::interfaces::IArchBaselineStore;
use crate::infrastructure::state_io::{
    default_state_subdir, locked_read_json, locked_update_json, locked_write_json,
};
use crate::plumbing::rot_healer::blake3_hex;
use std::fs;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

const MAX_RETAINED_AUTO_BASELINES: usize = 16;
const MAX_RETAINED_DECISIONS: usize = 500;

#[derive(Debug, Clone)]
pub struct FsArchBaselineStore {
    state_root: PathBuf,
}

impl FsArchBaselineStore {
    pub fn new(state_dir: Option<PathBuf>) -> Self {
        let resolved = state_dir.unwrap_or_else(default_external_arch_dir);
        Self {
            state_root: resolved,
        }
    }

    fn repo_dir(&self, root_dir: &str) -> PathBuf {
        let canonical = fs::canonicalize(root_dir)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| root_dir.to_string());
        let repo_key = blake3_hex(canonical.as_bytes());
        self.state_root.join(format!("repo-{}", &repo_key[..16]))
    }

    fn validate_id(id: &str) -> Result<(), String> {
        if id.is_empty()
            || id.contains("..")
            || id.contains('/')
            || id.contains('\\')
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(format!("Invalid baseline id `{id}`"));
        }
        Ok(())
    }
}

impl IArchBaselineStore for FsArchBaselineStore {
    fn save_baseline(&self, baseline: &ArchitecturalBaseline) -> Result<String, String> {
        Self::validate_id(&baseline.baseline_id)?;
        let dir = self.repo_dir(&baseline.root_dir);
        let target = dir.join(format!("{}.json", baseline.baseline_id));
        locked_write_json(&target, &dir.join("arch.lock"), baseline)?;
        self.prune_old_auto_baselines(&baseline.root_dir);
        Ok(baseline.baseline_id.clone())
    }

    fn load_baseline(
        &self,
        root_dir: &str,
        baseline_id: &str,
    ) -> Result<Option<ArchitecturalBaseline>, String> {
        Self::validate_id(baseline_id)?;
        let dir = self.repo_dir(root_dir);
        locked_read_json(
            &dir.join(format!("{baseline_id}.json")),
            &dir.join("arch.lock"),
        )
    }

    fn load_latest_baseline(
        &self,
        root_dir: &str,
    ) -> Result<Option<ArchitecturalBaseline>, String> {
        let ids = self.list_baselines(root_dir)?;
        let Some(latest_id) = ids.last() else {
            return Ok(None);
        };
        self.load_baseline(root_dir, latest_id)
    }

    fn list_baselines(&self, root_dir: &str) -> Result<Vec<String>, String> {
        let dir = self.repo_dir(root_dir);
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut seen = std::collections::HashSet::new();
        let mut entries: Vec<(u64, String)> = Vec::new();
        let read_dir = fs::read_dir(&dir)
            .map_err(|e| format!("Failed to read arch baseline dir {dir:?}: {e}"))?;
        for item in read_dir.flatten() {
            let p = item.path();
            if matches!(p.extension().and_then(|e| e.to_str()), Some("jsonb" | "json")) {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if stem == "decisions"
                        || stem == "index"
                        || Self::validate_id(stem).is_err()
                        || !seen.insert(stem.to_string())
                    {
                        continue;
                    }
                    let ts = parse_base_epoch_ms(stem).unwrap_or_else(|| {
                        item.metadata()
                            .ok()
                            .and_then(|m| m.modified().ok())
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0)
                    });
                    entries.push((ts, stem.to_string()));
                }
            }
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        Ok(entries.into_iter().map(|(_, id)| id).collect())
    }

    fn record_decision(
        &self,
        root_dir: &str,
        decision: &RemediationDecision,
    ) -> Result<(), String> {
        Self::validate_id(&decision.proposal_id)?;
        let dir = self.repo_dir(root_dir);
        let path = dir.join("decisions.json");
        let lock = dir.join("decisions.lock");
        locked_update_json::<Vec<RemediationDecision>, _>(&path, &lock, Vec::new, |all| {
            all.push(decision.clone());
            if all.len() > MAX_RETAINED_DECISIONS {
                let drop_n = all.len() - MAX_RETAINED_DECISIONS;
                all.drain(0..drop_n);
            }
            Ok(())
        })?;
        Ok(())
    }

    fn load_decisions(&self, root_dir: &str) -> Result<Vec<RemediationDecision>, String> {
        let dir = self.repo_dir(root_dir);
        Ok(
            locked_read_json(&dir.join("decisions.json"), &dir.join("decisions.lock"))?
                .unwrap_or_default(),
        )
    }
}

impl FsArchBaselineStore {
    fn prune_old_auto_baselines(&self, root_dir: &str) {
        let Ok(ids) = self.list_baselines(root_dir) else {
            return;
        };
        let auto_ids: Vec<String> = ids
            .into_iter()
            .filter(|id| id.starts_with("base_"))
            .collect();
        if auto_ids.len() <= MAX_RETAINED_AUTO_BASELINES {
            return;
        }
        let dir = self.repo_dir(root_dir);
        let to_remove = auto_ids.len() - MAX_RETAINED_AUTO_BASELINES;
        for old_id in auto_ids.into_iter().take(to_remove) {
            let _ = fs::remove_file(dir.join(format!("{old_id}.jsonb")));
            let _ = fs::remove_file(dir.join(format!("{old_id}.jsonb.bak")));
            let _ = fs::remove_file(dir.join(format!("{old_id}.json")));
        }
    }
}

fn parse_base_epoch_ms(stem: &str) -> Option<u64> {
    let rest = stem.strip_prefix("base_")?;
    let ts_str = rest.split('_').next()?;
    ts_str.parse::<u64>().ok()
}

pub fn default_external_arch_dir() -> PathBuf {
    default_state_subdir("arch")
}
