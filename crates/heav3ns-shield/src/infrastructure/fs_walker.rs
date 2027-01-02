// [LAYER: INFRASTRUCTURE]
//! Parallel `ignore` + `rayon` filesystem walker, `.heav3ns-shield.toml` / `heav3ns-shield.json`
//! config auto-discovery, git-changed-file scoping, bounded file-size limits, binary NUL-byte
//! filtering, per-file `catch_unwind` panic isolation, and deterministic BLAKE3 Merkle roots.

use crate::domain::interfaces::{IRepoWalker, ScannedRepoSnapshot};
use crate::domain::models::ScanOptions;
use crate::plumbing::code_scanner::{
    FileDefenseSignals, RawCodeSignal, SuppressionRecord, scan_file_content,
};
use crate::plumbing::config_parser::{RawShieldConfig, parse_shield_config};
use crate::plumbing::hashing::blake3_hex;
use ignore::WalkBuilder;
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default)]
pub struct FsRepoWalker;

struct FileScanOutcome {
    rel_path: String,
    file_hash: String,
    lines: usize,
    signals: Vec<RawCodeSignal>,
    suppressions: Vec<SuppressionRecord>,
    defense: FileDefenseSignals,
    ast_parsed: bool,
    skipped_binary_or_large: bool,
    inaccessible: bool,
}

fn is_excluded(rel: &str, excludes: &[String]) -> bool {
    let norm = rel.replace('\\', "/");
    excludes.iter().any(|ex| {
        let e = ex.trim_matches('/');
        !e.is_empty()
            && (norm == e || norm.starts_with(&format!("{e}/")) || norm.contains(&format!("/{e}/")))
    })
}

/// Auto-discovers `.heav3ns-shield.toml`, `heav3ns-shield.toml`, or `heav3ns-shield.json`
/// in `target` unless an explicit config path is provided.
pub fn load_repo_config(
    target: &Path,
    explicit: Option<&Path>,
) -> Result<Option<(PathBuf, RawShieldConfig)>, String> {
    if let Some(p) = explicit {
        let raw = fs::read_to_string(p)
            .map_err(|e| format!("failed to read config '{}': {e}", p.display()))?;
        let is_json = p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        let parsed = parse_shield_config(&raw, is_json)?;
        return Ok(Some((p.to_path_buf(), parsed)));
    }
    for candidate in [
        ".heav3ns-shield.toml",
        "heav3ns-shield.toml",
        "heav3ns-shield.json",
    ] {
        let p = target.join(candidate);
        if p.is_file() {
            let raw = fs::read_to_string(&p)
                .map_err(|e| format!("failed to read config '{}': {e}", p.display()))?;
            let parsed = parse_shield_config(&raw, candidate.ends_with(".json"))?;
            return Ok(Some((p, parsed)));
        }
    }
    Ok(None)
}

/// Queries `git diff --name-only --diff-filter=ACMR <git_ref>` for fast PR-scoped scanning.
pub fn list_git_changed_paths(target: &Path, git_ref: &str) -> Result<Vec<String>, String> {
    let out = Command::new("git")
        .args(["diff", "--name-only", "--diff-filter=ACMR", git_ref])
        .current_dir(target)
        .output()
        .map_err(|e| format!("failed to execute git diff: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git diff against '{}' failed: {}",
            git_ref,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let paths: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim().replace('\\', "/"))
        .filter(|l| !l.is_empty())
        .collect();
    Ok(paths)
}

fn collect_candidate_files(root: &Path, options: &ScanOptions) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let allow_set: Option<HashSet<String>> = if options.only_paths.is_empty() {
        None
    } else {
        Some(
            options
                .only_paths
                .iter()
                .map(|p| p.replace('\\', "/").trim_start_matches("./").to_string())
                .collect(),
        )
    };
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .build();

    for entry in walker.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if is_excluded(&rel_str, &options.exclude_paths) {
            continue;
        }
        if let Some(ref allowed) = allow_set
            && !allowed.contains(&rel_str)
        {
            continue;
        }
        out.push((rel_str, path.to_path_buf()));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn pick_anchor_file(root: &Path, files: &[(String, PathBuf)]) -> String {
    for preferred in [
        "Cargo.toml",
        "AGENTS.md",
        "package.json",
        "pyproject.toml",
        "README.md",
    ] {
        if root.join(preferred).is_file() {
            return preferred.to_string();
        }
    }
    files
        .first()
        .map(|(rel, _)| rel.clone())
        .unwrap_or_else(|| ".".to_string())
}

fn scan_one_file(rel: &str, abs: &Path, options: &ScanOptions) -> FileScanOutcome {
    let Ok(meta) = fs::metadata(abs) else {
        return FileScanOutcome {
            rel_path: rel.to_string(),
            file_hash: String::new(),
            lines: 0,
            signals: Vec::new(),
            suppressions: Vec::new(),
            defense: FileDefenseSignals::default(),
            ast_parsed: false,
            skipped_binary_or_large: false,
            inaccessible: true,
        };
    };
    if meta.len() as usize > options.max_file_bytes {
        return FileScanOutcome {
            rel_path: rel.to_string(),
            file_hash: String::new(),
            lines: 0,
            signals: Vec::new(),
            suppressions: Vec::new(),
            defense: FileDefenseSignals::default(),
            ast_parsed: false,
            skipped_binary_or_large: true,
            inaccessible: false,
        };
    }
    let Ok(bytes) = fs::read(abs) else {
        return FileScanOutcome {
            rel_path: rel.to_string(),
            file_hash: String::new(),
            lines: 0,
            signals: Vec::new(),
            suppressions: Vec::new(),
            defense: FileDefenseSignals::default(),
            ast_parsed: false,
            skipped_binary_or_large: false,
            inaccessible: true,
        };
    };
    let probe_len = bytes.len().min(8192);
    if bytes[..probe_len].contains(&0) {
        return FileScanOutcome {
            rel_path: rel.to_string(),
            file_hash: String::new(),
            lines: 0,
            signals: Vec::new(),
            suppressions: Vec::new(),
            defense: FileDefenseSignals::default(),
            ast_parsed: false,
            skipped_binary_or_large: true,
            inaccessible: false,
        };
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return FileScanOutcome {
            rel_path: rel.to_string(),
            file_hash: String::new(),
            lines: 0,
            signals: Vec::new(),
            suppressions: Vec::new(),
            defense: FileDefenseSignals::default(),
            ast_parsed: false,
            skipped_binary_or_large: true,
            inaccessible: false,
        };
    };
    let file_hash = blake3_hex(text.as_bytes());
    let lines = text.lines().count();
    let res = catch_unwind(|| scan_file_content(rel, &text, options.include_tests));
    let (signals, suppressions, defense, ast_parsed) = match res {
        Ok(r) => (r.signals, r.suppressions, r.defense, r.ast_parsed),
        Err(_) => (Vec::new(), Vec::new(), FileDefenseSignals::default(), false),
    };
    FileScanOutcome {
        rel_path: rel.to_string(),
        file_hash,
        lines,
        signals,
        suppressions,
        defense,
        ast_parsed,
        skipped_binary_or_large: false,
        inaccessible: false,
    }
}

impl IRepoWalker for FsRepoWalker {
    fn walk_and_scan(
        &self,
        target: &Path,
        options: &ScanOptions,
    ) -> Result<ScannedRepoSnapshot, String> {
        let canonical = fs::canonicalize(target).map_err(|e| {
            format!(
                "unable to resolve target directory '{}': {e}",
                target.display()
            )
        })?;
        if !canonical.is_dir() {
            return Err(format!(
                "target path '{}' is not a directory",
                canonical.display()
            ));
        }

        let files = collect_candidate_files(&canonical, options);
        let anchor_file = pick_anchor_file(&canonical, &files);
        let outcomes: Vec<FileScanOutcome> = files
            .par_iter()
            .map(|(rel, abs)| scan_one_file(rel, abs, options))
            .collect();

        let mut snap = ScannedRepoSnapshot {
            repo_root: canonical.to_string_lossy().to_string(),
            anchor_file,
            ..Default::default()
        };
        let mut merkle_acc = String::new();
        for o in outcomes {
            if o.inaccessible {
                snap.files_inaccessible += 1;
                continue;
            }
            if o.skipped_binary_or_large {
                snap.files_skipped_binary_or_large += 1;
                continue;
            }
            snap.files_inspected += 1;
            if o.ast_parsed {
                snap.ast_files_parsed += 1;
            } else {
                snap.regex_fallback_files += 1;
            }
            snap.total_lines += o.lines;
            snap.raw_signals.extend(o.signals);
            snap.suppressions.extend(o.suppressions);
            snap.defense.merge_from(&o.defense);
            merkle_acc.push_str(&o.rel_path);
            merkle_acc.push(':');
            merkle_acc.push_str(&o.file_hash);
            merkle_acc.push('\n');
        }
        snap.content_merkle = blake3_hex(merkle_acc.as_bytes());
        Ok(snap)
    }
}
