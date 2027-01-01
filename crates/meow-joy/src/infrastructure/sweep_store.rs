// [LAYER: INFRASTRUCTURE]
//! Atomic JSON persistence for Test Suite Sweeper knowledge corpus and rollback snapshots,
//! stored strictly outside target repositories (`~/.local/state/meow-joy/sweep`).

use crate::domain::interfaces::ISweepStore;
use crate::domain::sweep_models::{SweepKnowledgeBase, SweepRollbackSnapshot};
use crate::infrastructure::state_io::{default_state_subdir, locked_read_json, locked_write_json};
use crate::plumbing::rot_healer::blake3_hex;
use crate::plumbing::secret_redactor::{DeterministicSecretRedactor, SafetyPolicy};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_KB_DECISIONS: usize = 500;
const MAX_KB_SNAPSHOT_RECORDS: usize = 32;
const MAX_SWEEP_SNAPSHOT_FILES: usize = 64;

#[derive(Debug, Clone)]
pub struct FsSweepStore {
    state_root: PathBuf,
}

impl FsSweepStore {
    pub fn new(state_root: Option<PathBuf>) -> Self {
        Self {
            state_root: state_root.unwrap_or_else(default_external_sweep_dir),
        }
    }

    fn workspace_key(root_dir: &str) -> String {
        let canonical = fs::canonicalize(root_dir)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| root_dir.to_string());
        blake3_hex(canonical.as_bytes())[..16].to_string()
    }

    fn knowledge_path(&self, root_dir: &str) -> PathBuf {
        self.state_root
            .join(format!("kb-{}.json", Self::workspace_key(root_dir)))
    }

    fn snapshot_path(&self, snapshot_id: &str) -> Result<PathBuf, String> {
        let safe = sanitize_id(snapshot_id)?;
        Ok(self
            .state_root
            .join("snapshots")
            .join(format!("{safe}.json")))
    }

    fn atomic_write_json<T: serde::Serialize>(
        &self,
        target: &Path,
        value: &T,
    ) -> Result<(), String> {
        locked_write_json(target, &self.state_root.join("sweep.lock"), value)
    }
    fn prune_old_snapshots(&self) {
        let snap_dir = self.state_root.join("snapshots");
        let Ok(rd) = fs::read_dir(&snap_dir) else {
            return;
        };
        let mut primaries: Vec<(u128, PathBuf)> = Vec::new();
        for entry in rd.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if s.contains(".tmp.") || s.ends_with(".bak") {
                continue;
            }
            if !s.ends_with(".jsonb") && !s.ends_with(".json") {
                continue;
            }
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            primaries.push((mtime, path));
        }
        if primaries.len() <= MAX_SWEEP_SNAPSHOT_FILES {
            return;
        }
        primaries.sort_by_key(|(mtime, _)| *mtime);
        let excess = primaries.len() - MAX_SWEEP_SNAPSHOT_FILES;
        for (_, old_path) in primaries.into_iter().take(excess) {
            let _ = fs::remove_file(&old_path);
            let bak = PathBuf::from(format!("{}.bak", old_path.display()));
            let _ = fs::remove_file(&bak);
        }
    }
}

impl ISweepStore for FsSweepStore {
    fn load_knowledge(&self, root_dir: &str) -> Result<SweepKnowledgeBase, String> {
        let path = self.knowledge_path(root_dir);
        Ok(
            locked_read_json(&path, &self.state_root.join("sweep.lock"))?.unwrap_or(
                SweepKnowledgeBase {
                    root_dir: root_dir.to_string(),
                    decisions: Vec::new(),
                    snapshots: Vec::new(),
                },
            ),
        )
    }

    fn save_knowledge(&self, root_dir: &str, kb: &SweepKnowledgeBase) -> Result<(), String> {
        let path = self.knowledge_path(root_dir);
        let mut bounded = kb.clone();
        if bounded.decisions.len() > MAX_KB_DECISIONS {
            let drop_n = bounded.decisions.len() - MAX_KB_DECISIONS;
            bounded.decisions.drain(0..drop_n);
        }
        if bounded.snapshots.len() > MAX_KB_SNAPSHOT_RECORDS {
            let drop_n = bounded.snapshots.len() - MAX_KB_SNAPSHOT_RECORDS;
            bounded.snapshots.drain(0..drop_n);
        }
        self.atomic_write_json(&path, &bounded)
    }

    fn save_snapshot(&self, snapshot: &SweepRollbackSnapshot) -> Result<(), String> {
        let path = self.snapshot_path(&snapshot.snapshot_id)?;
        self.atomic_write_json(&path, snapshot)?;
        self.prune_old_snapshots();
        Ok(())
    }

    fn load_snapshot(&self, snapshot_id: &str) -> Result<Option<SweepRollbackSnapshot>, String> {
        let path = self.snapshot_path(snapshot_id)?;
        locked_read_json(&path, &self.state_root.join("sweep.lock"))
    }

    fn discover_ci_workflows(&self, root_dir: &str) -> Vec<(String, String)> {
        discover_ci_workflows(root_dir)
    }

    fn run_verification(&self, root_dir: &str) -> (bool, String) {
        run_workspace_verification(root_dir)
    }
}

fn sanitize_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "Invalid sweep snapshot id `{raw}`: use 1-64 alphanumeric, `-`, or `_` characters."
        ));
    }
    Ok(trimmed.to_string())
}

pub fn default_external_sweep_dir() -> PathBuf {
    default_state_subdir("sweep")
}

/// Discovers CI workflow files (e.g. `.github/workflows/*.yml`, `.gitlab-ci.yml`) and their contents
/// for workspace-aware CI blast-radius analysis without mutating target repositories.
pub fn discover_ci_workflows(root_dir: &str) -> Vec<(String, String)> {
    let root = Path::new(root_dir);
    let mut found = Vec::new();
    let gh_dir = root.join(".github").join("workflows");
    if let Ok(entries) = fs::read_dir(&gh_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Ok(raw) = fs::read_to_string(&p) {
                    if let Ok(rel) = p.strip_prefix(root) {
                        found.push((rel.to_string_lossy().replace('\\', "/"), raw));
                    }
                }
            }
        }
    }
    for single in [".gitlab-ci.yml", "Jenkinsfile", ".circleci/config.yml"] {
        let p = root.join(single);
        if p.is_file() {
            if let Ok(raw) = fs::read_to_string(&p) {
                found.push((single.to_string(), raw));
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// Executes an optional workspace-native verification command after Mode B consolidation.
pub fn run_workspace_verification(root_dir: &str) -> (bool, String) {
    let root = Path::new(root_dir);
    let (program, args): (&str, &[&str]) = if root.join("Cargo.toml").exists() {
        ("cargo", &["test", "--quiet"])
    } else if root.join("go.mod").exists() {
        ("go", &["test", "./..."])
    } else if root.join("pyproject.toml").exists() || root.join("pytest.ini").exists() {
        ("pytest", &["-q"])
    } else if root.join("package.json").exists() {
        ("npm", &["test", "--silent"])
    } else {
        return (
            true,
            "No recognized test runner manifest (Cargo.toml/package.json/go.mod/pytest) found; skipped command verification."
                .to_string(),
        );
    };

    let mut cmd = std::process::Command::new(program);
    cmd.args(args).current_dir(root);
    // Scrub host provider API keys, tokens, and credential env vars before running untrusted repo tests.
    for sensitive_key in SafetyPolicy::sensitive_env_vars() {
        cmd.env_remove(sensitive_key);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => {
            (true, format!("`{} {}` exited 0", program, args.join(" ")))
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let raw_tail: String = stderr
                .lines()
                .rev()
                .take(6)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join(" | ");
            let tail = DeterministicSecretRedactor::redact(&raw_tail);
            (
                false,
                format!(
                    "`{} {}` failed (exit {:?}): {tail}",
                    program,
                    args.join(" "),
                    out.status.code()
                ),
            )
        }
        Err(e) => (
            false,
            format!("Failed to invoke `{program}` for verification: {e}"),
        ),
    }
}
