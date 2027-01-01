// [LAYER: INFRASTRUCTURE]
//! Bounded workspace hygiene candidate discovery, classification, and runaway-bloat probing.

use crate::domain::hygiene_models::{
    DiskPressureLevel, HygieneArtifactCandidate, HygieneArtifactKind, HygieneCandidateAction,
    HygieneSchedulePolicy,
};
use crate::infrastructure::hygiene_ops::{
    batch_tracked_git_paths, current_unix_secs, is_build_dir_actively_locked, is_git_index_locked,
    is_git_repo, measure_path_bounded, probe_dir_size_du_sk, probe_git_objects,
};
use crate::infrastructure::hygiene_surgical::surgical_rust_target_pass;
use crate::plumbing::hygiene_utils::{
    format_bytes_human, is_known_cache_dir_name, is_known_cache_file_name, is_path_protected,
    is_protected_dev_dir_name, is_safe_relative_sweep_path, is_sweep_trash_dir_name,
    required_project_markers_for_cache_dir,
};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_DISCOVERY_DEPTH: usize = 5;

struct DiscoveredRaw {
    full_path: PathBuf,
    rel_path: String,
    name: String,
    is_dir: bool,
    kind: HygieneArtifactKind,
    size_bytes: u64,
    file_count: usize,
    age_secs: u64,
    size_estimated: bool,
    mtime_incomplete: bool,
    is_trash_recovery: bool,
    is_protected_dev: bool,
}

#[inline]
fn normalize_rel_slashes(rel: &Path) -> String {
    let s = rel.to_string_lossy();
    if s.contains('\\') {
        s.replace('\\', "/")
    } else {
        s.into_owned()
    }
}

fn classify_dir_kind(dir_name: &str) -> HygieneArtifactKind {
    if is_sweep_trash_dir_name(dir_name) {
        return HygieneArtifactKind::StaleTrashRecovery;
    }
    match dir_name {
        "target" => HygieneArtifactKind::RustTarget,
        ".build" => HygieneArtifactKind::SwiftBuild,
        "dist" | "build" | ".next" | ".nuxt" | ".svelte-kit" | ".turbo" | ".parcel-cache"
        | ".vite" | ".astro" => HygieneArtifactKind::FrontendBuild,
        ".wrangler" => HygieneArtifactKind::WranglerCache,
        "__pycache__" | ".pytest_cache" | ".mypy_cache" | ".ruff_cache" | ".tox" => {
            HygieneArtifactKind::PythonCache
        }
        "node_modules" | ".venv" | "venv" => HygieneArtifactKind::ProtectedDependency,
        ".galxai-local" | ".local-state" | ".direnv" => HygieneArtifactKind::ProtectedLocalState,
        _ => HygieneArtifactKind::OtherCache,
    }
}

fn classify_file_kind(file_name: &str) -> HygieneArtifactKind {
    if file_name.ends_with(".tsbuildinfo") {
        HygieneArtifactKind::TypeScriptIncremental
    } else if matches!(file_name, ".DS_Store" | "Thumbs.db") {
        HygieneArtifactKind::OsMetadata
    } else {
        HygieneArtifactKind::OtherCache
    }
}

fn parent_has_project_marker(parent_dir: &Path, dir_name: &str, candidate_dir: &Path) -> bool {
    let markers = required_project_markers_for_cache_dir(dir_name);
    if markers.is_empty() || markers.iter().any(|m| parent_dir.join(m).exists()) {
        return true;
    }
    dir_name == "target"
        && (candidate_dir.join("CACHEDIR.TAG").is_file()
            || candidate_dir.join(".rustc_info.json").is_file())
}

fn sample_top_level_mtime(path: &Path, mut newest: u64) -> u64 {
    if let Ok(rd) = fs::read_dir(path) {
        for entry in rd.flatten().take(64) {
            if let Ok(meta) = entry.metadata() {
                if let Some(secs) = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                {
                    if secs > newest {
                        newest = secs;
                    }
                }
            }
        }
    }
    newest
}

fn measure_dir_accurate(
    path: &Path,
    cap: usize,
    budget: &mut usize,
) -> (u64, usize, u64, bool, bool) {
    let slice = (*budget).min(cap);
    let mut sub_budget = slice;
    let (walk_bytes, file_count, mut newest_mtime, hit_cap) =
        measure_path_bounded(path, &mut sub_budget);
    *budget = budget.saturating_sub(slice.saturating_sub(sub_budget));
    if hit_cap {
        newest_mtime = sample_top_level_mtime(path, newest_mtime);
        if let Some(du_bytes) = probe_dir_size_du_sk(path) {
            return (du_bytes.max(walk_bytes), file_count, newest_mtime, false, true);
        }
        return (walk_bytes, file_count, newest_mtime, true, true);
    }
    (walk_bytes, file_count, newest_mtime, false, false)
}

#[allow(clippy::too_many_arguments)]
fn build_dir_raw(
    full_path: PathBuf,
    rel_str: &str,
    name: String,
    kind: HygieneArtifactKind,
    measure_cap: usize,
    budget: &mut usize,
    now_secs: u64,
    is_trash_recovery: bool,
    is_protected_dev: bool,
) -> DiscoveredRaw {
    let (size_bytes, file_count, newest_mtime, size_estimated, mtime_incomplete) =
        measure_dir_accurate(&full_path, measure_cap, budget);
    DiscoveredRaw {
        full_path,
        rel_path: format!("{rel_str}/"),
        name,
        is_dir: true,
        kind,
        size_bytes,
        file_count,
        age_secs: now_secs.saturating_sub(newest_mtime),
        size_estimated,
        mtime_incomplete,
        is_trash_recovery,
        is_protected_dev,
    }
}

/// Discovers and classifies all hygiene candidates under `workspace_root` within `policy.max_walk_entries`.
/// When `defer_surgical_preview` is `true` (non-audit sweep), skips the dry-run surgical walk so
/// `execute_pass` performs `surgical_rust_target_pass` exactly once under `.cargo-lock`.
pub(crate) fn discover_candidates(
    workspace_root: &Path,
    policy: &HygieneSchedulePolicy,
    force: bool,
    disk_pressure: DiskPressureLevel,
    defer_surgical_preview: bool,
) -> (Vec<HygieneArtifactCandidate>, bool) {
    let mut raw_items: Vec<DiscoveredRaw> = Vec::new();
    let mut budget = policy.max_walk_entries;
    let now_secs = current_unix_secs();
    let mut stack: Vec<(PathBuf, usize)> = vec![(workspace_root.to_path_buf(), 0)];

    // Priority pass at depth 0: always discover legacy `.meow-sweep-trash-*` / `.heav3ns-sweep-trash-*`
    // before deep directory scans can consume the walk budget.
    if let Ok(rd) = fs::read_dir(workspace_root) {
        for entry in rd.flatten() {
            let name_os = entry.file_name();
            let Some(name_s) = name_os.to_str() else {
                continue;
            };
            if !is_sweep_trash_dir_name(name_s) {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_dir() {
                continue;
            }
            if is_safe_relative_sweep_path(name_s) {
                raw_items.push(build_dir_raw(
                    entry.path(),
                    name_s,
                    name_s.to_string(),
                    HygieneArtifactKind::StaleTrashRecovery,
                    8_000,
                    &mut budget,
                    now_secs,
                    true,
                    false,
                ));
            }
        }
    }

    while let Some((dir, depth)) = stack.pop() {
        if budget == 0 {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            if budget == 0 {
                break;
            }
            budget = budget.saturating_sub(1);
            let name_os = entry.file_name();
            let name_cow = name_os.to_string_lossy();
            if matches!(
                name_cow.as_ref(),
                ".git"
                    | ".heav3ns"
                    | ".meow-joy"
                    | ".meow-cache"
                    | ".meow-state"
                    | ".agents"
                    | ".github"
            ) {
                continue;
            }
            // Depth-0 legacy trash dirs were already captured in the priority pass above.
            if depth == 0 && is_sweep_trash_dir_name(name_cow.as_ref()) {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                let path = entry.path();
                let Ok(rel_buf) = path.strip_prefix(workspace_root) else {
                    continue;
                };
                let rel_str = normalize_rel_slashes(rel_buf);
                let safe = is_safe_relative_sweep_path(&rel_str);
                if safe && is_sweep_trash_dir_name(name_cow.as_ref()) {
                    raw_items.push(build_dir_raw(
                        path,
                        &rel_str,
                        name_cow.into_owned(),
                        HygieneArtifactKind::StaleTrashRecovery,
                        8_000,
                        &mut budget,
                        now_secs,
                        true,
                        false,
                    ));
                    continue;
                }
                if safe && is_protected_dev_dir_name(name_cow.as_ref()) {
                    let kind = classify_dir_kind(name_cow.as_ref());
                    raw_items.push(build_dir_raw(
                        path,
                        &rel_str,
                        name_cow.into_owned(),
                        kind,
                        6_000,
                        &mut budget,
                        now_secs,
                        false,
                        true,
                    ));
                    continue;
                }
                if safe
                    && is_known_cache_dir_name(name_cow.as_ref())
                    && parent_has_project_marker(&dir, name_cow.as_ref(), &path)
                {
                    let kind = classify_dir_kind(name_cow.as_ref());
                    raw_items.push(build_dir_raw(
                        path,
                        &rel_str,
                        name_cow.into_owned(),
                        kind,
                        12_000,
                        &mut budget,
                        now_secs,
                        false,
                        false,
                    ));
                    continue;
                }
                if depth < MAX_DISCOVERY_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if ft.is_file() && is_known_cache_file_name(name_cow.as_ref()) {
                let path = entry.path();
                let Ok(rel_buf) = path.strip_prefix(workspace_root) else {
                    continue;
                };
                let rel_str = normalize_rel_slashes(rel_buf);
                if !is_safe_relative_sweep_path(&rel_str) {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                let newest_mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let kind = classify_file_kind(name_cow.as_ref());
                raw_items.push(DiscoveredRaw {
                    full_path: path,
                    rel_path: rel_str,
                    kind,
                    name: name_cow.into_owned(),
                    is_dir: false,
                    size_bytes: meta.len(),
                    file_count: 1,
                    age_secs: now_secs.saturating_sub(newest_mtime),
                    size_estimated: false,
                    mtime_incomplete: false,
                    is_trash_recovery: false,
                    is_protected_dev: false,
                });
            }
        }
    }

    let git_check_paths: Vec<String> = raw_items
        .iter()
        .filter(|r| !r.is_protected_dev && !r.is_trash_recovery)
        .map(|r| r.rel_path.trim_end_matches('/').to_string())
        .collect();
    let tracked_set = batch_tracked_git_paths(workspace_root, &git_check_paths);

    let mut candidates = Vec::with_capacity(raw_items.len());
    for raw in raw_items {
        let clean_rel = raw.rel_path.trim_end_matches('/');
        let (action, reason, effective_size, effective_files) = evaluate_candidate(
            &raw,
            clean_rel,
            &tracked_set,
            policy,
            force,
            disk_pressure,
            defer_surgical_preview,
        );
        candidates.push(HygieneArtifactCandidate {
            relative_path: raw.rel_path,
            kind: raw.kind,
            size_bytes: effective_size,
            file_count: effective_files,
            age_secs: raw.age_secs,
            action,
            reason,
            size_estimated: raw.size_estimated,
        });
    }

    candidates.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });

    (candidates, budget == 0)
}

fn evaluate_candidate(
    raw: &DiscoveredRaw,
    clean_rel: &str,
    tracked_set: &HashSet<String>,
    policy: &HygieneSchedulePolicy,
    force: bool,
    disk_pressure: DiskPressureLevel,
    defer_surgical_preview: bool,
) -> (HygieneCandidateAction, String, u64, usize) {
    if raw.is_trash_recovery {
        return (
            HygieneCandidateAction::Sweep,
            "Completing interrupted sweep cleanup".into(),
            raw.size_bytes,
            raw.file_count,
        );
    }
    if is_path_protected(clean_rel, &policy.protected_paths) {
        return (
            HygieneCandidateAction::KeepProtected,
            "Protected by workspace hygiene policy".into(),
            raw.size_bytes,
            raw.file_count,
        );
    }
    if raw.is_protected_dev {
        let (act, msg) = if raw.name == "node_modules" && policy.include_node_modules {
            (
                HygieneCandidateAction::Sweep,
                "Explicitly opted into node_modules cleanup",
            )
        } else if raw.name == "node_modules" {
            (
                HygieneCandidateAction::KeepProtected,
                "Kept so builds and tests work without reinstalling",
            )
        } else {
            (
                HygieneCandidateAction::KeepProtected,
                "Local development state preserved by default",
            )
        };
        return (act, msg.into(), raw.size_bytes, raw.file_count);
    }
    if raw.is_dir && is_build_dir_actively_locked(&raw.full_path, &raw.name) {
        return (
            HygieneCandidateAction::SkipActive,
            "Active compiler lockfile detected".into(),
            raw.size_bytes,
            raw.file_count,
        );
    }
    if tracked_set.contains(clean_rel) {
        return (
            HygieneCandidateAction::SkipTracked,
            "Contains Git-tracked files; preserved".into(),
            raw.size_bytes,
            raw.file_count,
        );
    }
    if raw.kind == HygieneArtifactKind::RustTarget {
        let urgent = disk_pressure.is_urgent();
        let oversized = raw.size_bytes >= policy.max_target_cache_bytes;
        // Fail closed on age-based full wipes if bounded walk truncated mtime sampling;
        // oversized / urgent / force / surgical pruning still operate normally.
        let stale_full =
            !raw.mtime_incomplete && raw.age_secs >= policy.stale_full_target_age_secs;
        if force || urgent || oversized || stale_full {
            let why = if oversized {
                format!(
                    "Exceeds {} target cache ceiling",
                    format_bytes_human(policy.max_target_cache_bytes)
                )
            } else if urgent {
                "Disk space pressure triggered full cleanup".to_string()
            } else if force {
                "Manual forced build-cache sweep".to_string()
            } else {
                "Stale Rust build cache past full-sweep age".to_string()
            };
            return (
                HygieneCandidateAction::Sweep,
                why,
                raw.size_bytes,
                raw.file_count,
            );
        }
        if raw.size_bytes >= policy.surgical_prune_threshold_bytes
            || raw.age_secs >= policy.min_artifact_age_secs
        {
            if defer_surgical_preview {
                return (
                    HygieneCandidateAction::PruneSurgical,
                    "Surgical prune of stale incremental & superseded deps".to_string(),
                    raw.size_bytes,
                    raw.file_count,
                );
            }
            let (prunable_bytes, prunable_files) = surgical_rust_target_pass(
                &raw.full_path,
                policy.min_artifact_age_secs,
                true,
                policy.max_walk_entries / 2,
            );
            if prunable_bytes > 0 {
                return (
                    HygieneCandidateAction::PruneSurgical,
                    format!(
                        "Surgical prune of stale incremental & superseded deps ({} reclaimable while keeping warm build)",
                        format_bytes_human(prunable_bytes)
                    ),
                    prunable_bytes,
                    prunable_files,
                );
            }
            return (
                HygieneCandidateAction::SkipFresh,
                format!(
                    "Warm Rust cache ({}s old; no superseded deps/incremental to prune)",
                    raw.age_secs
                ),
                raw.size_bytes,
                raw.file_count,
            );
        }
        return (
            HygieneCandidateAction::SkipFresh,
            format!(
                "Modified {}s ago (within {}s active build grace window)",
                raw.age_secs, policy.min_artifact_age_secs
            ),
            raw.size_bytes,
            raw.file_count,
        );
    }

    let is_oversized_swift = raw.kind == HygieneArtifactKind::SwiftBuild
        && raw.size_bytes >= policy.max_target_cache_bytes;
    let urgent = disk_pressure.is_urgent();
    let exempt_grace = raw.kind == HygieneArtifactKind::OsMetadata;
    if !force
        && !is_oversized_swift
        && !urgent
        && !exempt_grace
        && policy.min_artifact_age_secs > 0
        && raw.age_secs < policy.min_artifact_age_secs
    {
        return (
            HygieneCandidateAction::SkipFresh,
            format!(
                "Modified {}s ago (within {}s active build grace window)",
                raw.age_secs, policy.min_artifact_age_secs
            ),
            raw.size_bytes,
            raw.file_count,
        );
    }
    let why = if is_oversized_swift {
        format!(
            "Exceeds {} cache ceiling",
            format_bytes_human(policy.max_target_cache_bytes)
        )
    } else if urgent {
        "Disk space pressure triggered early cleanup".to_string()
    } else if raw.is_dir {
        "Stale ephemeral build cache".to_string()
    } else {
        "Ephemeral incremental/OS metadata file".to_string()
    };
    (
        HygieneCandidateAction::Sweep,
        why,
        raw.size_bytes,
        raw.file_count,
    )
}

/// Fast bounded check for runaway cache bloat or loose Git objects triggering early scheduled sweeps.
pub(crate) fn has_runaway_cache_bloat(
    workspace_root: &Path,
    policy: &HygieneSchedulePolicy,
) -> bool {
    let mut budget = 4_000usize;
    let now_secs = current_unix_secs();
    let mut eligible: Vec<(String, u64, bool)> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(workspace_root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if budget == 0 {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            if budget == 0 {
                break;
            }
            budget = budget.saturating_sub(1);
            let name_os = entry.file_name();
            let name_cow = name_os.to_string_lossy();
            if matches!(
                name_cow.as_ref(),
                ".git"
                    | ".heav3ns"
                    | ".meow-joy"
                    | ".meow-cache"
                    | ".meow-state"
                    | ".agents"
                    | ".github"
                    | "node_modules"
                    | ".venv"
                    | "venv"
            ) {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_dir() {
                continue;
            }
            let path = entry.path();
            let Ok(rel_buf) = path.strip_prefix(workspace_root) else {
                continue;
            };
            let rel_str = normalize_rel_slashes(rel_buf);
            if is_sweep_trash_dir_name(name_cow.as_ref()) && is_safe_relative_sweep_path(&rel_str) {
                return true;
            }
            if is_known_cache_dir_name(name_cow.as_ref())
                && is_safe_relative_sweep_path(&rel_str)
                && !is_path_protected(&rel_str, &policy.protected_paths)
                && parent_has_project_marker(&dir, name_cow.as_ref(), &path)
            {
                if is_build_dir_actively_locked(&path, name_cow.as_ref()) {
                    continue;
                }
                let (sz, _, newest_mtime, _, _) = measure_dir_accurate(&path, 1_500, &mut budget);
                let age_secs = now_secs.saturating_sub(newest_mtime);
                let oversized = sz >= policy.max_target_cache_bytes;
                if oversized || age_secs >= policy.min_artifact_age_secs {
                    eligible.push((rel_str, sz, oversized));
                }
                continue;
            }
            if depth < 3 {
                stack.push((path, depth + 1));
            }
        }
    }
    if !eligible.is_empty() {
        let check_paths: Vec<String> = eligible.iter().map(|(r, _, _)| r.clone()).collect();
        let tracked = batch_tracked_git_paths(workspace_root, &check_paths);
        let mut total_untracked_bytes = 0u64;
        for (rel, sz, oversized) in eligible {
            if tracked.contains(&rel) {
                continue;
            }
            if oversized {
                return true;
            }
            total_untracked_bytes = total_untracked_bytes.saturating_add(sz);
            if total_untracked_bytes >= policy.reclaim_threshold_bytes {
                return true;
            }
        }
    }
    if policy.sweep_git_gc && is_git_repo(workspace_root) && !is_git_index_locked(workspace_root) {
        let (_, loose) = probe_git_objects(workspace_root, 4_000);
        if loose >= policy.git_gc_loose_threshold.saturating_mul(2) {
            return true;
        }
    }
    false
}
