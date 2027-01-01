// [LAYER: INFRASTRUCTURE]
//! Concrete filesystem adapters for TRUST & INTEGRITY:
//! - `FsTrustScanner`: Universal repo discovery + parallel static security scanner with explicit
//!   excluded/binary/oversized/symlink/inaccessible coverage accounting, `CODEOWNERS` resolution,
//!   `.gitignore` credential tracking awareness, symlink-escape detection (`SEC-106`), governed
//!   inline suppression extraction, and zero raw secret file reads.
//! - `FsTrustStore`: Concurrency-safe (`fs2` advisory locked) external atomic JSON ledger store
//!   under `~/.local/state/meow-joy/trust/` (never pollutes target git repositories).

use crate::domain::interfaces::{ITrustScanner, ITrustStore};
use crate::domain::trust_models::{AssetInventoryEntry, TrustLedger, TrustWorkspaceSnapshot};
use crate::infrastructure::hygiene_ops::batch_tracked_git_paths;
use crate::infrastructure::state_io::{
    default_state_subdir, locked_read_json, locked_update_optional_json, locked_write_json,
    write_bytes_atomic,
};
use crate::infrastructure::workspace_fs::{read_bytes_bounded, read_text_file_bounded};
use crate::plumbing::path_utils::{matches_glob_pattern, normalize_slashes};
use crate::plumbing::rot_healer::blake3_hex;
use crate::plumbing::secret_redactor::{CredentialDenyScope, DeterministicSecretRedactor};
use crate::plumbing::security_scanner::{
    DiscoveredAssetKind, FileSurfaceSignals, RawSecuritySignal, classify_asset_kind,
    detect_ecosystem, extract_surface_signals, scan_file_security, scan_sensitive_path_signal,
};
use crate::plumbing::traversal_guard::{is_ignored_workspace_dir, is_likely_binary_extension};
use crate::plumbing::trust_manifests::{
    CodeOwnerRule, InlineSuppression, extract_inline_suppressions, parse_codeowners,
    resolve_codeowner, scan_manifest_and_ci_security,
};
use ignore::WalkBuilder;
#[cfg(feature = "parallel")]
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_TRUST_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_TRUST_WALK_ENTRIES: usize = 100_000;

#[inline]
fn is_trust_excluded_dir(name: &str) -> bool {
    is_ignored_workspace_dir(name) || matches!(name, ".swiftpm" | ".meow-joy-archive")
}

#[derive(Debug, Default, Clone)]
pub struct FsTrustScanner;

impl FsTrustScanner {
    pub fn new() -> Self {
        Self
    }
}

struct WalkSummary {
    candidates: Vec<(PathBuf, String, u64)>,
    symlink_escapes: Vec<RawSecuritySignal>,
    skipped_excluded: usize,
    skipped_oversized: usize,
    skipped_symlinks: usize,
    inaccessible: usize,
}

struct PerFileResult {
    asset: AssetInventoryEntry,
    surface: Option<(String, FileSurfaceSignals)>,
    signals: Vec<RawSecuritySignal>,
    suppressions: Vec<InlineSuppression>,
}

fn is_excluded_rel(rel: &str) -> bool {
    rel.split('/').any(is_trust_excluded_dir)
}

fn load_codeowners(canon_root: &Path) -> (Option<String>, Vec<CodeOwnerRule>) {
    for rel in [".github/CODEOWNERS", "CODEOWNERS", "docs/CODEOWNERS"] {
        let p = canon_root.join(rel);
        if let Ok(raw) = read_text_file_bounded(&p, 1024 * 1024) {
            return (Some(rel.to_string()), parse_codeowners(&raw));
        }
    }
    (None, Vec::new())
}

fn load_gitignore_patterns(canon_root: &Path) -> Vec<String> {
    let Ok(raw) = read_text_file_bounded(&canon_root.join(".gitignore"), 1024 * 1024) else {
        return Vec::new();
    };
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!'))
        .map(|l| l.trim_start_matches('/').to_string())
        .collect()
}

fn matches_gitignore(rel: &str, patterns: &[String]) -> bool {
    let file_name = rel.rsplit('/').next().unwrap_or(rel);
    patterns.iter().any(|p| {
        rel == p
            || file_name == p
            || matches_glob_pattern(rel, p)
            || matches_glob_pattern(file_name, p)
    })
}

fn check_symlink_escape(canon_root: &Path, path: &Path, rel: &str) -> Option<RawSecuritySignal> {
    let target = fs::canonicalize(path).ok()?;
    if target.starts_with(canon_root) {
        return None;
    }
    Some(RawSecuritySignal {
        rule_id: "SEC-106".to_string(),
        category: "injection_and_execution".to_string(),
        root_cause_class: "UntrustedExecutionBoundary".to_string(),
        severity: "high".to_string(),
        confidence: "high".to_string(),
        file: rel.to_string(),
        line: 1,
        title: "Symlink resolves outside canonical workspace boundary".to_string(),
        message: format!(
            "Symlink `{rel}` escapes workspace root (target path withheld to avoid host path leakage)."
        ),
        redacted_snippet: format!("[SYMLINK_ESCAPE: {rel} -> <outside_workspace>]"),
        detection_limitation: "Symlink target contents were intentionally not read.".to_string(),
        remediation_hint:
            "Remove external symlinks or replace them with explicit in-workspace files.".to_string(),
    })
}

fn collect_walk_candidates(canon_root: &Path) -> WalkSummary {
    let mut builder = WalkBuilder::new(canon_root);
    builder
        .follow_links(false)
        .hidden(false)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .filter_entry(|e| {
            e.depth() == 0 || !is_trust_excluded_dir(&e.file_name().to_string_lossy())
        });

    let mut summary = WalkSummary {
        candidates: Vec::new(),
        symlink_escapes: Vec::new(),
        skipped_excluded: 0,
        skipped_oversized: 0,
        skipped_symlinks: 0,
        inaccessible: 0,
    };
    for entry_res in builder.build().take(MAX_TRUST_WALK_ENTRIES) {
        let Ok(entry) = entry_res else {
            summary.inaccessible += 1;
            continue;
        };
        let path = entry.path();
        let Ok(rel_os) = path.strip_prefix(canon_root) else {
            continue;
        };
        let rel = normalize_slashes(&rel_os.to_string_lossy());
        if rel.is_empty() {
            continue;
        }
        if entry.path_is_symlink() {
            summary.skipped_symlinks += 1;
            if let Some(sig) = check_symlink_escape(canon_root, path, &rel) {
                summary.symlink_escapes.push(sig);
            }
            continue;
        }
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        if is_excluded_rel(&rel) {
            summary.skipped_excluded += 1;
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            summary.inaccessible += 1;
            continue;
        };
        if meta.len() > MAX_TRUST_FILE_BYTES {
            summary.skipped_oversized += 1;
            continue;
        }
        summary
            .candidates
            .push((path.to_path_buf(), rel, meta.len()));
    }
    summary
}

struct ScanCtx<'a> {
    codeowners: &'a [CodeOwnerRule],
    gitignore: &'a [String],
    tracked_sensitive: &'a HashSet<String>,
    skipped_binary: &'a AtomicUsize,
    read_errors: &'a AtomicUsize,
}

fn inspect_single_file(
    abs_path: &Path,
    rel: String,
    len: u64,
    ctx: &ScanCtx<'_>,
) -> Option<PerFileResult> {
    let kind = classify_asset_kind(&rel);
    let eco = detect_ecosystem(&rel).map(String::from);
    let owner = resolve_codeowner(&rel, ctx.codeowners).unwrap_or_else(|| "Unknown".to_string());

    // A file is considered safely local-ignored ONLY if it is in .gitignore AND NOT tracked in Git!
    let is_safely_ignored =
        matches_gitignore(&rel, ctx.gitignore) && !ctx.tracked_sensitive.contains(&rel);
    if let Some(sens_sig) = scan_sensitive_path_signal(&rel, is_safely_ignored) {
        let meta_hash = blake3_hex(format!("sensitive:{rel}:{len}").as_bytes());
        return Some(PerFileResult {
            asset: AssetInventoryEntry {
                path: rel,
                kind,
                ecosystem: eco,
                bytes: len,
                blake3_hash: meta_hash,
                owner,
                verification_status: "metadata_only_content_withheld".to_string(),
            },
            surface: None,
            signals: vec![sens_sig],
            suppressions: Vec::new(),
        });
    }

    if is_likely_binary_extension(&rel) {
        ctx.skipped_binary.fetch_add(1, Ordering::Relaxed);
        return None;
    }

    let Ok(bytes) = read_bytes_bounded(abs_path, MAX_TRUST_FILE_BYTES as usize) else {
        ctx.read_errors.fetch_add(1, Ordering::Relaxed);
        return None;
    };
    if bytes.iter().take(1024).any(|&b| b == 0) {
        ctx.skipped_binary.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let Ok(content) = String::from_utf8(bytes) else {
        ctx.skipped_binary.fetch_add(1, Ordering::Relaxed);
        return None;
    };

    let hash = blake3_hex(content.as_bytes());
    let surface = if matches!(
        kind,
        DiscoveredAssetKind::SourceCode
            | DiscoveredAssetKind::Script
            | DiscoveredAssetKind::AgentConfig
            | DiscoveredAssetKind::RecoveryOrRunbook
            | DiscoveredAssetKind::ContainerOrIac
            | DiscoveredAssetKind::CiWorkflow
    ) {
        Some((rel.clone(), extract_surface_signals(&rel, &content)))
    } else {
        None
    };
    let suppressions = extract_inline_suppressions(&rel, &content, kind);
    let mut signals = scan_file_security(&rel, &content, kind);
    signals.extend(scan_manifest_and_ci_security(&rel, &content, kind));
    Some(PerFileResult {
        asset: AssetInventoryEntry {
            path: rel,
            kind,
            ecosystem: eco,
            bytes: len,
            blake3_hash: hash,
            owner,
            verification_status: "observed_static".to_string(),
        },
        surface,
        signals,
        suppressions,
    })
}

impl ITrustScanner for FsTrustScanner {
    fn scan_trust_workspace(&self, root_dir: &str) -> Result<TrustWorkspaceSnapshot, String> {
        let root = Path::new(root_dir);
        if !root.exists() {
            return Err(format!("Target directory does not exist: {root_dir}"));
        }
        if !root.is_dir() {
            return Err(format!("Target path is not a directory: {root_dir}"));
        }
        let canon_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let (codeowners_source, codeowners) = load_codeowners(&canon_root);
        let gitignore = load_gitignore_patterns(&canon_root);
        let walk = collect_walk_candidates(&canon_root);
        // Zero-overhead git ls-files check ONLY when sensitive credential paths actually exist
        let sensitive_candidates: Vec<String> = walk
            .candidates
            .iter()
            .filter(|(_, rel, _)| {
                DeterministicSecretRedactor::classify_sensitive_path(
                    rel,
                    CredentialDenyScope::ModelContext,
                )
                .is_some()
            })
            .map(|(_, rel, _)| rel.clone())
            .collect();
        let tracked_sensitive = if sensitive_candidates.is_empty() {
            HashSet::new()
        } else {
            batch_tracked_git_paths(&canon_root, &sensitive_candidates)
        };
        let skipped_binary = AtomicUsize::new(0);
        let read_errors = AtomicUsize::new(0);
        let ctx = ScanCtx {
            codeowners: &codeowners,
            gitignore: &gitignore,
            tracked_sensitive: &tracked_sensitive,
            skipped_binary: &skipped_binary,
            read_errors: &read_errors,
        };

        #[cfg(feature = "parallel")]
        let mut per_file: Vec<PerFileResult> = walk
            .candidates
            .into_par_iter()
            .filter_map(|(abs, rel, len)| inspect_single_file(&abs, rel, len, &ctx))
            .collect();
        #[cfg(not(feature = "parallel"))]
        let mut per_file: Vec<PerFileResult> = walk
            .candidates
            .into_iter()
            .filter_map(|(abs, rel, len)| inspect_single_file(&abs, rel, len, &ctx))
            .collect();
        per_file.sort_by(|a, b| a.asset.path.cmp(&b.asset.path));

        let mut merkle_hasher = blake3::Hasher::new();
        let mut asset_entries = Vec::with_capacity(per_file.len());
        let mut surface_signals = Vec::new();
        let mut raw_signals = walk.symlink_escapes;
        let mut inline_suppressions = Vec::new();
        for item in per_file {
            merkle_hasher.update(item.asset.path.as_bytes());
            merkle_hasher.update(b":");
            merkle_hasher.update(item.asset.blake3_hash.as_bytes());
            merkle_hasher.update(b"\n");
            asset_entries.push(item.asset);
            if let Some(s) = item.surface {
                surface_signals.push(s);
            }
            raw_signals.extend(item.signals);
            inline_suppressions.extend(item.suppressions);
        }

        let scanned_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        Ok(TrustWorkspaceSnapshot {
            root_dir: canon_root.to_string_lossy().to_string(),
            merkle_root: merkle_hasher.finalize().to_hex().to_string(),
            scanned_at_ms,
            files_inspected: asset_entries.len(),
            files_skipped_excluded: walk.skipped_excluded,
            files_skipped_binary: skipped_binary.load(Ordering::Relaxed),
            files_skipped_oversized: walk.skipped_oversized,
            files_skipped_symlinks: walk.skipped_symlinks,
            files_inaccessible: walk.inaccessible + read_errors.load(Ordering::Relaxed),
            codeowners_source,
            asset_entries,
            surface_signals,
            raw_signals,
            inline_suppressions,
        })
    }
}

#[derive(Debug, Clone)]
pub struct FsTrustStore {
    state_root: PathBuf,
}

impl FsTrustStore {
    pub fn new(state_dir: Option<PathBuf>) -> Self {
        Self {
            state_root: state_dir.unwrap_or_else(|| default_state_subdir("trust")),
        }
    }

    fn repo_dir(&self, root_dir: &str) -> PathBuf {
        let canonical = fs::canonicalize(root_dir)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| root_dir.to_string());
        let repo_key = blake3_hex(canonical.as_bytes());
        self.state_root.join(format!("repo-{}", &repo_key[..16]))
    }
}

impl ITrustStore for FsTrustStore {
    fn load_ledger(&self, root_dir: &str) -> Result<Option<TrustLedger>, String> {
        let dir = self.repo_dir(root_dir);
        locked_read_json(&dir.join("ledger.json"), &dir.join("ledger.lock"))
    }

    fn save_ledger(&self, root_dir: &str, ledger: &TrustLedger) -> Result<(), String> {
        let dir = self.repo_dir(root_dir);
        locked_write_json(&dir.join("ledger.json"), &dir.join("ledger.lock"), ledger)
    }

    fn update_ledger(
        &self,
        root_dir: &str,
        mutate: &mut dyn FnMut(Option<TrustLedger>) -> Result<TrustLedger, String>,
    ) -> Result<TrustLedger, String> {
        let dir = self.repo_dir(root_dir);
        locked_update_optional_json(&dir.join("ledger.json"), &dir.join("ledger.lock"), mutate)
    }
}

/// Atomically writes a rendered Markdown trust report to disk.
pub fn write_trust_report_atomic(path: &Path, content: &str) -> Result<(), String> {
    write_bytes_atomic(path, content.as_bytes())
}
