// [LAYER: INFRASTRUCTURE]
//! Bounded, symlink-safe, `.gitignore`-aware, credential-filtered workspace search & navigation:
//! file finding, directory trees, CamelCase-safe symbol extraction, and memory-bounded regex grep.

use crate::infrastructure::workspace_fs::{
    verify_canonical_non_symlink_access, verify_model_path_access,
};
use crate::infrastructure::workspace_index::{
    get_or_build_workspace_index_with_cancel, read_text_cached_bounded,
};
use crate::plumbing::text_diff::safe_utf8_prefix;
use crate::plumbing::traversal_guard::{TraversalBudget, is_ignored_workspace_dir};
use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const MAX_GREP_REGEX_BYTES: usize = 2 * 1024 * 1024;

pub fn walk_find_files(
    root: &Path,
    current: &Path,
    query: &str,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<String>,
) {
    walk_find_files_with_cancel(root, current, query, depth, max_depth, out, || false);
}

pub fn walk_find_files_with_cancel<F>(
    root: &Path,
    current: &Path,
    query: &str,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<String>,
    is_cancelled: F,
) where
    F: Fn() -> bool,
{
    if depth > max_depth || out.len() >= 500 || is_cancelled() {
        return;
    }
    let clean_query = query.trim_matches('*').to_lowercase();
    let (index, _) = get_or_build_workspace_index_with_cancel(current, &is_cancelled);
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    for entry in &index.entries {
        if out.len() >= 500 || is_cancelled() {
            break;
        }
        if depth.saturating_add(entry.depth) > max_depth {
            continue;
        }
        if clean_query.is_empty()
            || entry.lower_name.contains(&clean_query)
            || entry.lower_rel.contains(&clean_query)
        {
            let rel = entry
                .abs_path
                .strip_prefix(&canon_root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| entry.rel_path.clone());
            out.push(rel);
        }
    }
}

pub fn build_directory_tree(
    dir: &Path,
    prefix: &str,
    depth: usize,
    max_depth: usize,
    lines: &mut Vec<String>,
) {
    build_directory_tree_with_cancel(dir, prefix, depth, max_depth, lines, &|| false);
}

pub fn build_directory_tree_with_cancel<F>(
    dir: &Path,
    prefix: &str,
    depth: usize,
    max_depth: usize,
    lines: &mut Vec<String>,
    is_cancelled: &F,
) where
    F: Fn() -> bool,
{
    if depth >= max_depth || lines.len() >= 400 || is_cancelled() {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut filtered: Vec<(PathBuf, String, bool)> = Vec::new();
    for e in rd.flatten() {
        if is_cancelled() {
            return;
        }
        let Ok(ft) = e.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let name_os = e.file_name();
        let name_cow = name_os.to_string_lossy();
        if is_ignored_workspace_dir(name_cow.as_ref()) {
            continue;
        }
        let p = e.path();
        if verify_canonical_non_symlink_access(&p).is_ok() {
            filtered.push((p, name_cow.into_owned(), ft.is_dir()));
        }
    }
    filtered.sort_by(|a, b| match (a.2, b.2) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.1.cmp(&b.1),
    });
    let count = filtered.len();
    for (idx, (path, name, is_dir)) in filtered.into_iter().enumerate() {
        if lines.len() >= 400 || is_cancelled() {
            break;
        }
        let is_last = idx + 1 == count;
        let connector = if is_last { "└── " } else { "├── " };
        let child_prefix = format!("{prefix}{}", if is_last { "    " } else { "│   " });
        lines.push(format!(
            "{prefix}{connector}{name}{}",
            if is_dir { "/" } else { "" }
        ));
        if is_dir {
            build_directory_tree_with_cancel(
                &path,
                &child_prefix,
                depth + 1,
                max_depth,
                lines,
                is_cancelled,
            );
        }
    }
}

pub fn collect_source_files(target: &Path, out: &mut Vec<PathBuf>) {
    collect_source_files_with_cancel(target, out, &|| false);
}

pub fn collect_source_files_with_cancel<F>(target: &Path, out: &mut Vec<PathBuf>, is_cancelled: &F)
where
    F: Fn() -> bool,
{
    if out.len() >= 1_500 || is_cancelled() {
        return;
    }
    let Ok(meta) = fs::symlink_metadata(target) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    if meta.is_file() {
        if verify_model_path_access(target).is_ok() {
            out.push(target.to_path_buf());
        }
        return;
    }
    let (index, _) = get_or_build_workspace_index_with_cancel(target, is_cancelled);
    for entry in &index.entries {
        if out.len() >= 1_500 || is_cancelled() {
            break;
        }
        if entry.likely_binary || entry.rel_path.split('/').any(|seg| seg.starts_with('.')) {
            continue;
        }
        out.push(entry.abs_path.clone());
    }
}

#[inline]
fn line_may_declare_symbol(trimmed: &str) -> bool {
    if trimmed.len() < 4 {
        return false;
    }
    let first = trimmed.as_bytes()[0];
    if !first.is_ascii_alphabetic() {
        return false;
    }
    trimmed.contains("fn ")
        || trimmed.contains("struct ")
        || trimmed.contains("enum ")
        || trimmed.contains("trait ")
        || trimmed.contains("class ")
        || trimmed.contains("interface ")
        || trimmed.contains("type ")
        || trimmed.contains("function ")
        || trimmed.contains("def ")
        || trimmed.contains("func ")
}

#[inline]
fn contains_ascii_case_insensitive(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if !haystack.is_ascii() || !needle_lower.is_ascii() {
        return haystack.to_lowercase().contains(needle_lower);
    }
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len())
        .any(|w| w.iter().zip(n).all(|(&a, &b)| a.to_ascii_lowercase() == b))
}
pub fn extract_workspace_symbols(
    target: &Path,
    cwd: &Path,
    query: &str,
    kind_filter: Option<&str>,
    limit: usize,
) -> Vec<Value> {
    extract_workspace_symbols_with_cancel(target, cwd, query, kind_filter, limit, &|| false)
}

/// Extracts polyglot top-level symbols across source files with case-insensitive query matching
/// (fixes uppercase/CamelCase query mismatches).
pub fn extract_workspace_symbols_with_cancel<F>(
    target: &Path,
    cwd: &Path,
    query: &str,
    kind_filter: Option<&str>,
    limit: usize,
    is_cancelled: &F,
) -> Vec<Value>
where
    F: Fn() -> bool,
{
    static SYM_RE: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    let patterns = SYM_RE.get_or_init(|| {
        vec![
            (
                "function",
                Regex::new(r"^\s*(?:pub(?:\([^)]+\))?\s+)?(?:async\s+)?(?:fn|function|def|func)\s+([A-Za-z_][A-Za-z0-9_]*)")
                    .unwrap(),
            ),
            (
                "struct",
                Regex::new(r"^\s*(?:pub(?:\([^)]+\))?\s+)?struct\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap(),
            ),
            (
                "enum",
                Regex::new(r"^\s*(?:pub(?:\([^)]+\))?\s+)?(?:export\s+)?enum\s+([A-Za-z_][A-Za-z0-9_]*)")
                    .unwrap(),
            ),
            (
                "trait",
                Regex::new(r"^\s*(?:pub(?:\([^)]+\))?\s+)?trait\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap(),
            ),
            (
                "class",
                Regex::new(r"^\s*(?:export\s+)?(?:abstract\s+)?class\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap(),
            ),
            (
                "interface",
                Regex::new(r"^\s*(?:export\s+)?interface\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap(),
            ),
            (
                "type",
                Regex::new(r"^\s*(?:pub(?:\([^)]+\))?\s+)?(?:export\s+)?type\s+([A-Za-z_][A-Za-z0-9_]*)")
                    .unwrap(),
            ),
        ]
    });

    let lower_query = query.to_lowercase();
    let mut files = Vec::new();
    collect_source_files_with_cancel(target, &mut files, is_cancelled);
    if is_cancelled() {
        return Vec::new();
    }
    let canon_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let mut results = Vec::new();

    for file in files {
        if is_cancelled() {
            break;
        }
        let Ok((content, _)) = read_text_cached_bounded(&file, 2 * 1024 * 1024, true) else {
            continue;
        };
        let rel = file
            .strip_prefix(&canon_cwd)
            .or_else(|_| file.strip_prefix(cwd))
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        for (line_idx, line) in content.lines().enumerate() {
            if line_idx & 0xFF == 0 && is_cancelled() {
                return results;
            }
            let trimmed = line.trim_start();
            if !line_may_declare_symbol(trimmed) {
                continue;
            }
            for &(kind, ref re) in patterns {
                if let Some(kf) = kind_filter {
                    if kf != kind {
                        continue;
                    }
                }
                if let Some(caps) = re.captures(line) {
                    let sym_name = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                    if contains_ascii_case_insensitive(sym_name, &lower_query) {
                        results.push(json!({
                            "name": sym_name,
                            "kind": kind,
                            "file": rel,
                            "line": line_idx + 1,
                            "signature": safe_utf8_prefix(line.trim(), 240),
                        }));
                        if results.len() >= limit {
                            return results;
                        }
                    }
                    break;
                }
            }
        }
    }
    results
}

pub fn execute_grep_search(
    root: &Path,
    query: &str,
    case_insensitive: bool,
    max_results: usize,
) -> Result<Vec<Value>, String> {
    execute_grep_search_with_cancel(root, query, case_insensitive, max_results, &|| false)
}

/// Executes a bounded, credential-filtered, NFA/DFA-memory-capped regex search across `root`.
pub fn execute_grep_search_with_cancel<F>(
    root: &Path,
    query: &str,
    case_insensitive: bool,
    max_results: usize,
    is_cancelled: &F,
) -> Result<Vec<Value>, String>
where
    F: Fn() -> bool,
{
    verify_model_path_access(root)?;
    if is_cancelled() {
        return Err("Search cancelled by user".to_string());
    }
    let re = RegexBuilder::new(query)
        .case_insensitive(case_insensitive)
        .size_limit(MAX_GREP_REGEX_BYTES)
        .dfa_size_limit(MAX_GREP_REGEX_BYTES)
        .build()
        .or_else(|_| {
            RegexBuilder::new(&regex::escape(query))
                .case_insensitive(case_insensitive)
                .size_limit(MAX_GREP_REGEX_BYTES)
                .dfa_size_limit(MAX_GREP_REGEX_BYTES)
                .build()
        })
        .map_err(|e| format!("Invalid regex pattern: {e}"))?;

    let mut hits = Vec::new();
    let mut budget = TraversalBudget::for_grep();
    if root.is_file() {
        search_file_lines(
            root,
            root.parent().unwrap_or(root),
            &re,
            max_results,
            &mut hits,
            is_cancelled,
            &mut budget,
        );
    } else {
        let (index, _) = get_or_build_workspace_index_with_cancel(root, is_cancelled);
        let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        for entry in &index.entries {
            if hits.len() >= max_results || budget.is_exhausted() || is_cancelled() {
                break;
            }
            // Do NOT skip on cached `entry.size_bytes > 2 MiB`: an externally shrunk file keeps
            // parent dir mtime unchanged, so `search_file_lines` validates live `fs::metadata().len()`.
            if entry.depth > 12 || entry.likely_binary {
                continue;
            }
            search_file_lines(
                &entry.abs_path,
                &canon_root,
                &re,
                max_results,
                &mut hits,
                is_cancelled,
                &mut budget,
            );
        }
    }
    if is_cancelled() {
        return Err("Search cancelled by user".to_string());
    }
    Ok(hits)
}

fn search_file_lines<F>(
    file: &Path,
    root: &Path,
    re: &Regex,
    max_results: usize,
    hits: &mut Vec<Value>,
    is_cancelled: &F,
    budget: &mut TraversalBudget,
) where
    F: Fn() -> bool,
{
    if budget.is_exhausted() || is_cancelled() || verify_canonical_non_symlink_access(file).is_err()
    {
        return;
    }
    let Ok(meta) = fs::metadata(file) else { return };
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 || !budget.try_read_file(meta.len()) {
        return;
    }
    let Ok((content, _)) = read_text_cached_bounded(file, 2 * 1024 * 1024, true) else {
        return;
    };
    let rel = file
        .strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .into_owned();
    for (idx, line) in content.lines().enumerate() {
        if hits.len() >= max_results || (idx & 0xFF == 0 && is_cancelled()) {
            break;
        }
        if re.is_match(line) {
            hits.push(json!({
                "file": rel,
                "line": idx + 1,
                "content": safe_utf8_prefix(line, 300),
            }));
        }
    }
}

/// Deterministic, symlink-safe, `.gitignore`-aware, credential-filtered bounded workspace file map
/// backed by the kernel-mtime-verified `WorkspaceFileIndex`.
pub fn collect_workspace_file_map(
    root: &Path,
    max_depth: usize,
    max_files: usize,
) -> (Vec<String>, usize) {
    let (index, _) = get_or_build_workspace_index_with_cancel(root, || false);
    let mut files = Vec::with_capacity(max_files.min(index.entries.len()));
    let mut overflow = usize::from(index.truncated);
    for entry in &index.entries {
        if entry.depth > max_depth || entry.rel_path.split('/').any(|seg| seg.starts_with('.')) {
            continue;
        }
        if files.len() < max_files {
            files.push(entry.rel_path.clone());
        } else {
            overflow = overflow.saturating_add(1);
        }
    }
    (files, overflow)
}
