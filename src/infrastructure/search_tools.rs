// [LAYER: INFRASTRUCTURE]
//! Thin adapter re-exporting workspace confinement, bounded readers, and search/navigation
//! utilities from `meow_joy::infrastructure::{workspace_fs, workspace_search}`, bridging
//! `HEAV3NS-MICRO`'s `CancellationToken` and `TransactionJournal` locally.

use crate::domain::types::runtime::CancellationToken;
use crate::domain::interfaces::ITransactionJournal;
use crate::infrastructure::workspace_index::invalidate_workspace_index_for_path;
use crate::plumbing::traversal_guard::is_ignored_workspace_dir;
pub use meow_joy::infrastructure::workspace_fs::{
    canonicalize_best_effort, read_searchable_text_file_bounded, read_text_file_bounded,
    resolve_and_verify_workspace_path, resolve_workspace_path, suggest_nearby_files,
    verify_canonical_non_symlink_access, verify_model_path_access,
};
pub use meow_joy::infrastructure::workspace_search::{
    build_directory_tree, collect_source_files, collect_workspace_file_map, execute_grep_search,
    extract_workspace_symbols, walk_find_files,
};
use regex::RegexBuilder;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_BATCH_REGEX_BYTES: usize = 2 * 1024 * 1024;

/// Writes bytes atomically via `meow-joy`'s atomic writer and invalidates both local and L1 scan caches.
pub fn atomic_write_file(target: &Path, bytes: &[u8]) -> Result<(), String> {
    meow_joy::infrastructure::workspace_fs::atomic_write_file_raw(target, bytes)?;
    crate::infrastructure::joy_engine_adapter::shared_joy_engine().evict_path(target);
    invalidate_workspace_index_for_path(target);
    Ok(())
}

pub fn is_ignored_dir(name: &str) -> bool {
    is_ignored_workspace_dir(name)
}

pub fn walk_find_files_cancellable(
    root: &Path,
    current: &Path,
    query: &str,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<String>,
    cancel: Option<&CancellationToken>,
) {
    meow_joy::infrastructure::workspace_search::walk_find_files_with_cancel(
        root,
        current,
        query,
        depth,
        max_depth,
        out,
        || cancel.is_some_and(CancellationToken::is_cancelled),
    );
}

pub fn build_directory_tree_cancellable(
    dir: &Path,
    prefix: &str,
    depth: usize,
    max_depth: usize,
    lines: &mut Vec<String>,
    cancel: Option<&CancellationToken>,
) {
    meow_joy::infrastructure::workspace_search::build_directory_tree_with_cancel(
        dir,
        prefix,
        depth,
        max_depth,
        lines,
        &|| cancel.is_some_and(CancellationToken::is_cancelled),
    );
}

pub fn extract_workspace_symbols_cancellable(
    target: &Path,
    cwd: &Path,
    query: &str,
    kind_filter: Option<&str>,
    limit: usize,
    cancel: Option<&CancellationToken>,
) -> Vec<Value> {
    meow_joy::infrastructure::workspace_search::extract_workspace_symbols_with_cancel(
        target,
        cwd,
        query,
        kind_filter,
        limit,
        &|| cancel.is_some_and(CancellationToken::is_cancelled),
    )
}

pub fn execute_grep_search_cancellable(
    root: &Path,
    query: &str,
    case_insensitive: bool,
    max_results: usize,
    cancel: Option<&CancellationToken>,
) -> Result<Vec<Value>, String> {
    let raw = meow_joy::infrastructure::workspace_search::execute_grep_search_with_cancel(
        root,
        query,
        case_insensitive,
        max_results,
        &|| cancel.is_some_and(CancellationToken::is_cancelled),
    )?;
    // Defense-in-depth: never let grep_search act as a regex oracle against `.env*`, `.heav3ns/keychain`, or external `workspace-state`.
    let ext_state_prefix = crate::infrastructure::workspace_state_dir::external_state_namespace_root()
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let filtered = raw
        .into_iter()
        .filter(|entry| {
            let p = entry
                .get("file")
                .or_else(|| entry.get("path"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let norm = p.replace('\\', "/").to_ascii_lowercase();
            !crate::plumbing::secret_envelope::is_secret_env_path(&norm)
                && !norm.contains(".heav3ns/keychain")
                && !norm.contains(".heav3ns/workspace-state")
                && !norm.starts_with(&ext_state_prefix)
        })
        .collect();
    Ok(filtered)
}

pub fn batch_replace_regex_files<J: ITransactionJournal + ?Sized>(
    cwd: &Path,
    resolved: &Path,
    find_pat: &str,
    replace_with: &str,
    dry_run: bool,
    journal: &Mutex<J>,
) -> Result<(Value, bool), String> {
    let re = RegexBuilder::new(find_pat)
        .size_limit(MAX_BATCH_REGEX_BYTES)
        .dfa_size_limit(MAX_BATCH_REGEX_BYTES)
        .build()
        .map_err(|e| format!("Invalid regex '{find_pat}': {e}"))?;
    let canon_cwd = canonicalize_best_effort(cwd);
    let mut files: Vec<PathBuf> = Vec::new();
    collect_source_files(resolved, &mut files);
    let mut modified = Vec::new();
    let mut errors = Vec::new();
    let mut total_replacements = 0usize;
    for file in files {
        if verify_model_path_access(&file).is_err() {
            continue;
        }
        if let Ok(content) = read_text_file_bounded(&file, 2 * 1024 * 1024) {
            let count = re.find_iter(&content).count();
            if count > 0 {
                let rel = file
                    .strip_prefix(&canon_cwd)
                    .or_else(|_| file.strip_prefix(cwd))
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .into_owned();
                if !dry_run {
                    let updated = re.replace_all(&content, replace_with).into_owned();
                    if updated == content {
                        continue;
                    }
                    if let Ok(mut j) = journal.lock() {
                        j.record_mutation("batch_replace_regex", &file);
                    }
                    if let Err(e) = atomic_write_file(&file, updated.as_bytes()) {
                        errors.push(format!("Failed writing '{rel}': {e}"));
                        continue;
                    }
                }
                total_replacements += count;
                modified.push(json!({ "path": rel, "matches": count }));
            }
        }
    }
    Ok((
        json!({
            "success": errors.is_empty(),
            "dryRun": dry_run,
            "filesMatched": modified.len(),
            "errors": errors,
            "totalReplacements": total_replacements,
            "files": modified
        }),
        false,
    ))
}
