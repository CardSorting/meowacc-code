// [LAYER: INFRASTRUCTURE]
//! Nanosecond-precision, cohort-safe surgical Rust `target/` pruning across default profiles,
//! custom profiles, cross-compilation target triples, and synchronized `.fingerprint/` cleanup.
//! Raises the ceiling over seconds-truncated mtimes by ordering versions with `u128` nanoseconds.

use crate::infrastructure::hygiene_ops::{
    current_unix_nanos, measure_path_bounded_nanos, remove_dir_all_confined_healing,
    try_acquire_build_dir_locks,
};
use crate::plumbing::hygiene_utils::{parse_cargo_hash_u64, parse_rust_hashed_artifact_stem};
use rustc_hash::{FxHashMap, FxHashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const COHORT_WINDOW_SECS: u64 = 600;
const MAX_DISCOVERED_PROFILES: usize = 24;
const MAX_PROFILE_SCAN_ENTRIES: usize = 256;
const NANOS_PER_SEC: u128 = 1_000_000_000;

struct HashedDepArtifact {
    file_name: OsString,
    cargo_hash: Option<u64>,
    len: u64,
    mtime_nanos: u128,
}

fn is_cargo_profile_dir(dir: &Path) -> bool {
    let has_deps = fs::symlink_metadata(dir.join("deps"))
        .map(|m| !m.file_type().is_symlink() && m.is_dir())
        .unwrap_or(false);
    let has_inc = fs::symlink_metadata(dir.join("incremental"))
        .map(|m| !m.file_type().is_symlink() && m.is_dir())
        .unwrap_or(false);
    has_deps || has_inc
}

fn discover_cargo_profile_dirs(target_dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(top_entries) = fs::read_dir(target_dir) else {
        return found;
    };
    let mut top_dirs: Vec<PathBuf> = top_entries
        .flatten()
        .take(MAX_PROFILE_SCAN_ENTRIES)
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            if ft.is_symlink() || !ft.is_dir() {
                return None;
            }
            let name_os = e.file_name();
            let name = name_os.to_string_lossy();
            if name.starts_with('.') || name == "doc" || name == "tmp" || name == "package" {
                return None;
            }
            Some(e.path())
        })
        .collect();
    top_dirs.sort();
    for dir in top_dirs {
        if found.len() >= MAX_DISCOVERED_PROFILES {
            break;
        }
        if is_cargo_profile_dir(&dir) {
            found.push(dir);
            continue;
        }
        if let Ok(sub_entries) = fs::read_dir(&dir) {
            let mut sub_dirs: Vec<PathBuf> = sub_entries
                .flatten()
                .take(MAX_PROFILE_SCAN_ENTRIES)
                .filter_map(|e| {
                    let ft = e.file_type().ok()?;
                    if ft.is_symlink() || !ft.is_dir() {
                        return None;
                    }
                    let name_os = e.file_name();
                    let name = name_os.to_string_lossy();
                    if name.starts_with('.') || name == "doc" {
                        return None;
                    }
                    Some(e.path())
                })
                .collect();
            sub_dirs.sort();
            for sub in sub_dirs {
                if found.len() >= MAX_DISCOVERED_PROFILES {
                    break;
                }
                if is_cargo_profile_dir(&sub) {
                    found.push(sub);
                }
            }
        }
    }
    found
}

/// Summarizes or executes nanosecond-ordered, cohort-safe surgical pruning inside a warm Rust `target/`:
/// 1. Prunes stale `incremental/` sessions strictly outside both `min_age_secs` and the active cohort,
///    failing closed if the bounded walk was truncated (never deleting an unverified active session).
/// 2. Deduplicates `deps/` hashed Cargo artifacts using full `u128` nanosecond mtimes (never inverting
///    newer vs older hashes created within the same second!) while protecting the co-active build cohort.
/// 3. Synchronizes orphan `.fingerprint/<crate>-<hash>/` cleanup using zero-alloc `u64` Cargo hashes.
pub fn surgical_rust_target_pass(
    target_dir: &Path,
    min_age_secs: u64,
    dry_run: bool,
    max_entries: usize,
) -> (u64, usize) {
    let _build_locks = if !dry_run {
        match try_acquire_build_dir_locks(target_dir, "target") {
            Some(guards) => Some(guards),
            None => return (0, 0),
        }
    } else {
        None
    };

    let now_nanos = current_unix_nanos();
    let min_age_nanos = (min_age_secs as u128).saturating_mul(NANOS_PER_SEC);
    let cohort_window_nanos = if min_age_secs == 0 {
        0u128
    } else {
        (COHORT_WINDOW_SECS.min(min_age_secs) as u128).saturating_mul(NANOS_PER_SEC)
    };

    let mut reclaimed_bytes = 0u64;
    let mut removed_files = 0usize;
    let mut budget = max_entries.clamp(2_000, 40_000);
    let mut path_scratch = PathBuf::with_capacity(256);

    let profile_dirs = discover_cargo_profile_dirs(target_dir);
    for prof_dir in profile_dirs {
        if budget == 0 {
            break;
        }

        let deps_dir = prof_dir.join("deps");
        let mut newest_profile_nanos = 0u128;
        let mut groups: FxHashMap<(String, String), Vec<HashedDepArtifact>> =
            FxHashMap::with_capacity_and_hasher(256, Default::default());
        if let Ok(deps_meta) = fs::symlink_metadata(&deps_dir) {
            if !deps_meta.file_type().is_symlink() && deps_meta.is_dir() {
                if let Ok(entries) = fs::read_dir(&deps_dir) {
                    for entry in entries.flatten() {
                        if budget == 0 {
                            break;
                        }
                        budget = budget.saturating_sub(1);
                        let Ok(ft) = entry.file_type() else {
                            continue;
                        };
                        if ft.is_symlink() || !ft.is_file() {
                            continue;
                        }
                        let Ok(m) = entry.metadata() else {
                            continue;
                        };
                        let mtime_nanos = m
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_nanos())
                            .unwrap_or(0);
                        if mtime_nanos > newest_profile_nanos {
                            newest_profile_nanos = mtime_nanos;
                        }
                        let name_os = entry.file_name();
                        let (key, cargo_hash) = {
                            let name = name_os.to_string_lossy();
                            let Some(k) = parse_rust_hashed_artifact_stem(&name) else {
                                continue;
                            };
                            (k, parse_cargo_hash_u64(&name))
                        };
                        groups.entry(key).or_default().push(HashedDepArtifact {
                            file_name: name_os,
                            cargo_hash,
                            len: m.len(),
                            mtime_nanos,
                        });
                    }
                }
            }
        }
        let cohort_cutoff_nanos = newest_profile_nanos.saturating_sub(cohort_window_nanos);

        // 1. Prune stale incremental session directories (fail-closed if measurement was truncated!)
        let inc_dir = prof_dir.join("incremental");
        if let Ok(inc_meta) = fs::symlink_metadata(&inc_dir) {
            if !inc_meta.file_type().is_symlink() && inc_meta.is_dir() {
                if let Ok(crate_dirs) = fs::read_dir(&inc_dir) {
                    for crate_entry in crate_dirs.flatten() {
                        if budget == 0 {
                            break;
                        }
                        budget = budget.saturating_sub(1);
                        let Ok(ft) = crate_entry.file_type() else {
                            continue;
                        };
                        if ft.is_symlink() || !ft.is_dir() {
                            continue;
                        }
                        let crate_path = crate_entry.path();
                        let (bytes, files, newest_nanos, truncated) =
                            measure_path_bounded_nanos(&crate_path, &mut budget);
                        if truncated {
                            continue;
                        }
                        let age_nanos = now_nanos.saturating_sub(newest_nanos);
                        let outside_cohort =
                            cohort_window_nanos == 0 || newest_nanos < cohort_cutoff_nanos;
                        if age_nanos >= min_age_nanos
                            && outside_cohort
                            && (dry_run || remove_dir_all_confined_healing(&crate_path).is_ok())
                        {
                            reclaimed_bytes = reclaimed_bytes.saturating_add(bytes);
                            removed_files = removed_files.saturating_add(files);
                        }
                    }
                }
            }
        }

        // 2. Prune superseded `deps/` artifacts ordered by full nanosecond timestamps
        let mut live_hashes: FxHashSet<u64> = FxHashSet::default();
        let mut pruned_hashes: FxHashSet<u64> = FxHashSet::default();
        path_scratch.clear();
        path_scratch.push(&deps_dir);
        for (_key, mut versions) in groups {
            versions.sort_unstable_by(|a, b| {
                b.mtime_nanos
                    .cmp(&a.mtime_nanos)
                    .then_with(|| b.file_name.cmp(&a.file_name))
            });
            if let Some(newest) = versions.first() {
                if let Some(h) = newest.cargo_hash {
                    live_hashes.insert(h);
                }
            }
            if versions.len() <= 1 {
                continue;
            }
            for old in versions.into_iter().skip(1) {
                let age_nanos = now_nanos.saturating_sub(old.mtime_nanos);
                let in_active_cohort =
                    cohort_window_nanos > 0 && old.mtime_nanos >= cohort_cutoff_nanos;
                if age_nanos < min_age_nanos || in_active_cohort {
                    if let Some(h) = old.cargo_hash {
                        live_hashes.insert(h);
                    }
                    continue;
                }
                let removed = if dry_run {
                    true
                } else {
                    path_scratch.push(&old.file_name);
                    let ok = fs::remove_file(&path_scratch).is_ok();
                    path_scratch.pop();
                    ok
                };
                if removed {
                    reclaimed_bytes = reclaimed_bytes.saturating_add(old.len);
                    removed_files = removed_files.saturating_add(1);
                    if let Some(h) = old.cargo_hash {
                        pruned_hashes.insert(h);
                    }
                }
            }
        }

        // 3. Synchronize orphan `.fingerprint/` cleanup for dead hashes
        pruned_hashes.retain(|h| !live_hashes.contains(h));
        if !pruned_hashes.is_empty() {
            let fp_dir = prof_dir.join(".fingerprint");
            if let Ok(fp_meta) = fs::symlink_metadata(&fp_dir) {
                if !fp_meta.file_type().is_symlink() && fp_meta.is_dir() {
                    if let Ok(fp_entries) = fs::read_dir(&fp_dir) {
                        for fp_entry in fp_entries.flatten() {
                            if budget == 0 {
                                break;
                            }
                            budget = budget.saturating_sub(1);
                            let Ok(ft) = fp_entry.file_type() else {
                                continue;
                            };
                            if ft.is_symlink() || !ft.is_dir() {
                                continue;
                            }
                            let name_os = fp_entry.file_name();
                            let name = name_os.to_string_lossy();
                            let Some(h) = parse_cargo_hash_u64(&name) else {
                                continue;
                            };
                            if !pruned_hashes.contains(&h) {
                                continue;
                            }
                            let fp_path = fp_entry.path();
                            let (bytes, files, _, _) =
                                measure_path_bounded_nanos(&fp_path, &mut budget);
                            if dry_run || remove_dir_all_confined_healing(&fp_path).is_ok() {
                                reclaimed_bytes = reclaimed_bytes.saturating_add(bytes);
                                removed_files = removed_files.saturating_add(files);
                            }
                        }
                    }
                }
            }
        }
    }

    (reclaimed_bytes, removed_files)
}
