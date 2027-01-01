// [LAYER: INFRASTRUCTURE]
//! Concrete filesystem adapters for PRESSURE-COOKER (HEAV3NS Adversarial Engineering Skill):
//! - `FsPressureStore`: Concurrency-safe (`fs2` advisory locked) external atomic JSON session store
//!   under `~/.local/state/meow-joy/pressure/` (never pollutes target repositories).
//! - `FsPressureProbe`: Real static workspace reality probe collecting Stage 0–3/6 facts from
//!   `FsTrustScanner` and `DocsCheck` (without importing `core` or `ui`).

use crate::domain::interfaces::{IPressureProbe, IPressureStore, ITrustScanner};
use crate::domain::pressure_models::{PressureSession, PressureWorkspaceEvidence};
use crate::domain::trust_models::TrustMode;
use crate::domain::trust_rules::build_trust_scan_report;
use crate::infrastructure::docs_scanner::run_docs_check;
use crate::infrastructure::state_io::{
    default_state_subdir, locked_read_json, locked_update_optional_json, locked_write_json,
    write_bytes_atomic,
};
use crate::infrastructure::trust_store::FsTrustScanner;
use crate::plumbing::security_scanner::DiscoveredAssetKind;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_RETAINED_PRESSURE_SESSIONS: usize = 64;

fn validate_session_id(session_id: &str) -> Result<String, String> {
    let trimmed = session_id.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "Invalid pressure session ID `{session_id}` (allowed: ASCII alphanumeric, `-`, `_`)"
        ));
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Clone)]
pub struct FsPressureStore {
    state_root: PathBuf,
}

impl FsPressureStore {
    pub fn new(state_dir: Option<PathBuf>) -> Self {
        Self {
            state_root: state_dir.unwrap_or_else(|| default_state_subdir("pressure")),
        }
    }

    fn session_paths(&self, session_id: &str) -> Result<(PathBuf, PathBuf), String> {
        let clean = validate_session_id(session_id)?;
        let json_path = self.state_root.join(format!("{clean}.json"));
        // Single shared lock file eliminates infinite per-session `.lock` file accumulation.
        let lock_path = self.state_root.join("pressure.lock");
        Ok((json_path, lock_path))
    }

    fn prune_old_sessions(&self, keep_session_id: &str) {
        let Ok(rd) = fs::read_dir(&self.state_root) else {
            return;
        };
        let mut sessions: Vec<(u128, String, PathBuf)> = Vec::new();
        let mut legacy_locks: Vec<(String, PathBuf)> = Vec::new();
        for entry in rd.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if s.ends_with(".lock") && s != "pressure.lock" {
                if let Some(stem) = s.strip_suffix(".lock") {
                    legacy_locks.push((stem.to_string(), path));
                }
                continue;
            }
            if !s.ends_with(".jsonb") && !s.ends_with(".json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|st| st.to_str()) else {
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

        // Remove obsolete per-session `.lock` files from older versions.
        for (_, lock_path) in legacy_locks {
            let _ = fs::remove_file(&lock_path);
        }

        if sessions.len() <= MAX_RETAINED_PRESSURE_SESSIONS {
            return;
        }
        sessions.sort_by_key(|(mtime, _, _)| *mtime);
        let excess = sessions.len() - MAX_RETAINED_PRESSURE_SESSIONS;
        for (_, stem, old_path) in sessions.into_iter().take(excess) {
            if stem == keep_session_id {
                continue;
            }
            let _ = fs::remove_file(&old_path);
            let bak = PathBuf::from(format!("{}.bak", old_path.display()));
            let _ = fs::remove_file(&bak);
        }
    }
}

impl IPressureStore for FsPressureStore {
    fn load_session(&self, session_id: &str) -> Result<Option<PressureSession>, String> {
        let (path, lock) = self.session_paths(session_id)?;
        locked_read_json(&path, &lock)
    }

    fn save_session(&self, session: &PressureSession) -> Result<(), String> {
        let (path, lock) = self.session_paths(&session.session_id)?;
        locked_write_json(&path, &lock, session)?;
        self.prune_old_sessions(&session.session_id);
        Ok(())
    }

    fn update_session(
        &self,
        session_id: &str,
        mutate: &mut dyn FnMut(Option<PressureSession>) -> Result<PressureSession, String>,
    ) -> Result<PressureSession, String> {
        let (path, lock) = self.session_paths(session_id)?;
        let updated = locked_update_optional_json(&path, &lock, mutate)?;
        self.prune_old_sessions(&updated.session_id);
        Ok(updated)
    }

    fn list_sessions(&self) -> Result<Vec<PressureSession>, String> {
        if !self.state_root.exists() {
            return Ok(Vec::new());
        }
        let entries = fs::read_dir(&self.state_root)
            .map_err(|e| format!("Failed to read pressure state dir {:?}: {e}", self.state_root))?;
        let mut seen = std::collections::HashSet::new();
        let mut sessions = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if !matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("jsonb" | "json")
            ) {
                continue;
            }
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !seen.insert(stem.to_string()) {
                continue;
            }
            if let Ok(Some(sess)) = self.load_session(stem) {
                sessions.push(sess);
            }
        }
        sessions.sort_by(|a, b| {
            b.updated_at_ms
                .cmp(&a.updated_at_ms)
                .then_with(|| a.session_id.cmp(&b.session_id))
        });
        Ok(sessions)
    }
}

#[derive(Debug, Default, Clone)]
pub struct FsPressureProbe;

impl FsPressureProbe {
    pub fn new() -> Self {
        Self
    }
}

fn is_test_path(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.contains("/__tests__/")
        || lower.contains("_test.")
        || lower.contains(".test.")
        || lower.contains(".spec.")
        || lower.ends_with("_tests.rs")
}

fn is_benchmark_path(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    lower.starts_with("benches/")
        || lower.contains("/benches/")
        || lower.contains("benchmark")
        || lower.contains("_bench.")
}

fn extract_component_name(rel: &str) -> String {
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.len() >= 2 && (parts[0] == "src" || parts[0] == "crates" || parts[0] == "packages") {
        format!("{}/{}", parts[0], parts[1])
    } else if !parts.is_empty() {
        parts[0].to_string()
    } else {
        "root".to_string()
    }
}

impl IPressureProbe for FsPressureProbe {
    fn probe_workspace(&self, root_dir: &str) -> Result<PressureWorkspaceEvidence, String> {
        let trust_scanner = FsTrustScanner::new();
        let snapshot = trust_scanner.scan_trust_workspace(root_dir)?;
        let trust_report = build_trust_scan_report(
            &snapshot,
            TrustMode::FullAudit,
            format!("pressure-probe-{}", snapshot.scanned_at_ms),
            &[],
            None,
            env!("CARGO_PKG_VERSION"),
            0.0,
            false,
        );

        let mut test_files = Vec::new();
        let mut benchmark_files = Vec::new();
        let mut external_manifests = Vec::new();
        let mut ci_workflows = Vec::new();
        let mut agent_configs = Vec::new();
        let mut component_set = BTreeSet::new();

        for asset in &snapshot.asset_entries {
            let p = &asset.path;
            component_set.insert(extract_component_name(p));
            if is_test_path(p) {
                test_files.push(p.clone());
            }
            if is_benchmark_path(p) {
                benchmark_files.push(p.clone());
            }
            match asset.kind {
                DiscoveredAssetKind::Manifest | DiscoveredAssetKind::Lockfile => {
                    external_manifests.push(p.clone())
                }
                DiscoveredAssetKind::CiWorkflow => ci_workflows.push(p.clone()),
                DiscoveredAssetKind::AgentConfig => agent_configs.push(p.clone()),
                _ => {}
            }
        }

        let mut probe_warnings = Vec::new();
        let (docs_passed, docs_issue_count) = match run_docs_check(root_dir, None) {
            Ok(doc) => {
                let issues = doc.missing_docs.len()
                    + doc.missing_headers.len()
                    + doc.missing_sections.len()
                    + doc.broken_links.len();
                (Some(doc.passed), issues)
            }
            Err(e) => {
                probe_warnings.push(format!("docs-check skipped: {e}"));
                (None, 0)
            }
        };

        let mut security_critical_count = 0usize;
        let mut security_high_count = 0usize;
        let mut security_findings_sample = Vec::new();
        for f in &trust_report.findings {
            match f.severity.as_str() {
                "critical" => security_critical_count += 1,
                "high" => security_high_count += 1,
                _ => {}
            }
            if security_findings_sample.len() < 15 {
                security_findings_sample.push((
                    f.rule_id.clone(),
                    f.severity.as_str().to_string(),
                    f.component.clone(),
                    f.title.clone(),
                    f.message.clone(),
                    f.remediation_hint.clone(),
                ));
            }
        }

        let trust_files_skipped = snapshot.files_skipped_excluded
            + snapshot.files_skipped_binary
            + snapshot.files_skipped_oversized
            + snapshot.files_skipped_symlinks
            + snapshot.files_inaccessible;

        Ok(PressureWorkspaceEvidence {
            root_dir: snapshot.root_dir,
            probed_at_ms: snapshot.scanned_at_ms,
            merkle_root: snapshot.merkle_root,
            total_files: snapshot.files_inspected,
            total_edges: 0,
            stability_score: 0.0,
            rot_index: 0.0,
            arch_passed: true,
            arch_violation_count: 0,
            arch_advisory_count: 0,
            arch_violations_sample: Vec::new(),
            zone_distribution: BTreeMap::new(),
            components: component_set.into_iter().take(40).collect(),
            security_findings_sample,
            security_critical_count,
            security_high_count,
            trust_files_inspected: snapshot.files_inspected,
            trust_files_skipped,
            docs_passed,
            docs_issue_count,
            test_files,
            benchmark_files,
            external_manifests,
            ci_workflows,
            agent_configs,
            probe_warnings,
        })
    }
}

/// Atomically writes a rendered 14-section PRESSURE-COOKER Final Dossier to disk.
pub fn write_pressure_dossier_atomic(path: &Path, content: &str) -> Result<(), String> {
    write_bytes_atomic(path, content.as_bytes())
}
