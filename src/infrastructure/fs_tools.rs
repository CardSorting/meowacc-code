// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::ITransactionJournal;
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::skill_types::{builtin_skill_scripts, merge_builtin_skills};
use crate::infrastructure::fs_tools_write::dispatch_fs_write_tool;
use crate::infrastructure::search_tools::{
    atomic_write_file, batch_replace_regex_files, build_directory_tree_cancellable,
    collect_workspace_file_map, execute_grep_search_cancellable,
    extract_workspace_symbols_cancellable, resolve_and_verify_workspace_path, suggest_nearby_files,
    verify_canonical_non_symlink_access, walk_find_files_cancellable,
};
use crate::infrastructure::vfs_store::SkillsIngestor;
use crate::infrastructure::workspace_index::read_text_cached_bounded;
use crate::plumbing::text_tokens::safe_utf8_slice;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

const MAX_FS_TEXT_READ_BYTES: usize = 8 * 1024 * 1024;
const MAX_LIST_DIR_ENTRIES: usize = 500;

/// Dispatches native filesystem, diff, symbol, grep, and skill tools against the workspace
/// with dual-scope credential checks, UTF-8 safe offsets, atomic file writes, and complete journaling.
pub fn dispatch_fs_tool<J: ITransactionJournal + ?Sized>(
    canonical: &str,
    args: &Map<String, Value>,
    cwd: &Path,
    journal: &Mutex<J>,
) -> Result<(Value, bool), String> {
    dispatch_fs_tool_cancellable(canonical, args, cwd, journal, None)
}

pub fn dispatch_fs_tool_cancellable<J: ITransactionJournal + ?Sized>(
    canonical: &str,
    args: &Map<String, Value>,
    cwd: &Path,
    journal: &Mutex<J>,
    cancel: Option<&CancellationToken>,
) -> Result<(Value, bool), String> {
    if cancel.is_some_and(CancellationToken::is_cancelled) {
        return Err("Tool execution cancelled by user".to_string());
    }
    if let Some(res) = dispatch_fs_write_tool(canonical, args, cwd, journal) {
        return res;
    }
    match canonical {
        "view_file" => {
            let raw_path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("Missing 'path'")?;
            let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
            let (content, served_from_cache) =
                read_text_cached_bounded(&resolved, MAX_FS_TEXT_READ_BYTES, false).map_err(|e| {
                    let nearby = suggest_nearby_files(&resolved);
                    if nearby.is_empty() {
                        e
                    } else {
                        format!("{e}. Nearby files: {nearby:?}")
                    }
                })?;
            let offset = args
                .get("contentOffset")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
            let sliced = if offset >= content.len() && offset > 0 {
                ""
            } else if offset > 0 {
                safe_utf8_slice(&content, offset, content.len())
            } else {
                content.as_str()
            };
            let lines: Vec<&str> = sliced.lines().collect();
            let total_lines = lines.len();
            let explicit_slice = args.get("startLine").is_some()
                || args.get("endLine").is_some()
                || args.get("contentOffset").is_some();
            const DEFAULT_VIEW_FILE_AUTO_CAP_LINES: usize = 300;
            let start_line = args
                .get("startLine")
                .and_then(|v| v.as_u64())
                .unwrap_or(1)
                .max(1) as usize;
            let auto_capped = !explicit_slice && total_lines > DEFAULT_VIEW_FILE_AUTO_CAP_LINES;
            let end_line = args
                .get("endLine")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or_else(|| {
                    if auto_capped {
                        DEFAULT_VIEW_FILE_AUTO_CAP_LINES
                    } else {
                        total_lines
                    }
                })
                .min(total_lines);
            let out_content = if total_lines == 0 || start_line > end_line {
                String::new()
            } else {
                lines[start_line - 1..end_line].join("\n")
            };
            let mut payload = json!({
                "path": resolved.to_string_lossy(),
                "content": out_content,
                "startLine": start_line,
                "endLine": end_line,
                "totalLines": total_lines,
                "servedFromMemory": served_from_cache
            });
            if auto_capped {
                payload["truncated"] = json!(true);
                payload["nextStartLine"] = json!(end_line + 1);
            }
            Ok((payload, false))
        }
        "list_dir" => {
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let recursive = args
                .get("recursive")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let max_depth = args
                .get("maxDepth")
                .and_then(Value::as_u64)
                .unwrap_or(3)
                .clamp(1, 4) as usize;
            let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
            if recursive {
                let (files, truncated) = collect_workspace_file_map(&resolved, max_depth, 200);
                return Ok((
                    json!({ "path": resolved.to_string_lossy(), "recursive": true, "files": files, "truncated": truncated }),
                    false,
                ));
            }
            let rd = fs::read_dir(&resolved)
                .map_err(|e| format!("Failed to list '{}': {e}", resolved.display()))?;
            let mut entries = Vec::new();
            let mut total_seen = 0usize;
            let mut truncated = false;
            for entry in rd.flatten() {
                if cancel.is_some_and(CancellationToken::is_cancelled) {
                    return Err("Tool execution cancelled by user".to_string());
                }
                total_seen += 1;
                if total_seen > MAX_LIST_DIR_ENTRIES * 8 {
                    truncated = true;
                    break;
                }
                if entries.len() >= MAX_LIST_DIR_ENTRIES {
                    truncated = true;
                    continue;
                }
                let ep = entry.path();
                let Ok(meta) = fs::symlink_metadata(&ep) else {
                    continue;
                };
                if meta.file_type().is_symlink()
                    || verify_canonical_non_symlink_access(&ep).is_err()
                {
                    continue;
                }
                entries.push(json!({
                    "name": entry.file_name().to_string_lossy(),
                    "isDir": meta.is_dir(),
                    "size": meta.len(),
                }));
            }
            entries.sort_by(|a, b| {
                a["name"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["name"].as_str().unwrap_or(""))
            });
            Ok((
                json!({
                    "path": resolved.to_string_lossy(),
                    "entries": entries,
                    "truncated": truncated,
                    "totalSeen": total_seen
                }),
                false,
            ))
        }
        "find_files" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let max_depth = args.get("maxDepth").and_then(|v| v.as_u64()).unwrap_or(10) as usize;
            let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
            let mut matches = Vec::new();
            walk_find_files_cancellable(
                &resolved,
                &resolved,
                &query,
                0,
                max_depth,
                &mut matches,
                cancel,
            );
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return Err("Search cancelled by user".to_string());
            }
            matches.sort();
            Ok((
                json!({ "query": query, "count": matches.len(), "files": matches }),
                false,
            ))
        }
        "file_info" => {
            let raw_path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("Missing 'path'")?;
            let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
            if !resolved.exists() {
                return Ok((
                    json!({ "exists": false, "path": resolved.to_string_lossy() }),
                    false,
                ));
            }
            let meta = fs::metadata(&resolved).map_err(|e| format!("Stat failed: {e}"))?;
            let mut sha256_hex = None;
            let mut lines_count = None;
            if meta.is_file() && meta.len() <= 10 * 1024 * 1024 {
                if let Ok(file) = fs::File::open(&resolved) {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    if file
                        .take(10 * 1024 * 1024 + 1)
                        .read_to_end(&mut bytes)
                        .is_ok()
                        && bytes.len() <= 10 * 1024 * 1024
                    {
                        let mut hasher = Sha256::new();
                        hasher.update(&bytes);
                        sha256_hex = Some(format!("{:x}", hasher.finalize()));
                        lines_count = Some(if bytes.is_empty() {
                            0
                        } else {
                            let mut c = bytes.iter().filter(|&&b| b == b'\n').count();
                            if bytes.last() != Some(&b'\n') {
                                c += 1;
                            }
                            c
                        });
                    }
                }
            }
            Ok((
                json!({
                    "exists": true,
                    "path": resolved.to_string_lossy(),
                    "isDir": meta.is_dir(),
                    "sizeBytes": meta.len(),
                    "lines": lines_count,
                    "sha256": sha256_hex
                }),
                false,
            ))
        }
        "directory_tree" => {
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let max_depth = args.get("maxDepth").and_then(|v| v.as_u64()).unwrap_or(3) as usize;
            let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
            let mut lines = vec![resolved
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| resolved.to_string_lossy().into_owned())];
            build_directory_tree_cancellable(&resolved, "", 0, max_depth, &mut lines, cancel);
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return Err("Search cancelled by user".to_string());
            }
            Ok((json!({ "tree": lines.join("\n") }), false))
        }
        "grep_search" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or("Missing 'query'")?;
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let case_insensitive = args
                .get("caseInsensitive")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let max_results = args
                .get("maxResults")
                .and_then(|v| v.as_u64())
                .unwrap_or(100) as usize;
            let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
            let hits = execute_grep_search_cancellable(
                &resolved,
                query,
                case_insensitive,
                max_results,
                cancel,
            )?;
            Ok((
                json!({ "query": query, "count": hits.len(), "matches": hits }),
                false,
            ))
        }
        "search_symbols" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let kind_filter = args
                .get("kind")
                .and_then(|v| v.as_str())
                .map(|s| s.to_lowercase());
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(60) as usize;
            let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
            let symbols = extract_workspace_symbols_cancellable(
                &resolved,
                cwd,
                &query,
                kind_filter.as_deref(),
                limit,
                cancel,
            );
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return Err("Search cancelled by user".to_string());
            }
            Ok((json!({ "count": symbols.len(), "symbols": symbols }), false))
        }
        "batch_replace_regex" => {
            let find_pat = args
                .get("target")
                .and_then(|v| v.as_str())
                .ok_or("Missing 'target'")?;
            let replace_with = args
                .get("replacement")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let dry_run = args
                .get("dryRun")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
            batch_replace_regex_files(cwd, &resolved, find_pat, replace_with, dry_run, journal)
        }
        "list_skills" => {
            let manifests = merge_builtin_skills(SkillsIngestor::discover(cwd));
            let list: Vec<Value> = manifests
                .into_iter()
                .map(|m| json!({ "name": m.name, "description": m.description, "path": m.path }))
                .collect();
            Ok((json!({ "count": list.len(), "skills": list }), false))
        }
        "use_skill" => {
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or("Missing 'name'")?
                .trim();
            let materialize = args
                .get("materialize")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let manifests = merge_builtin_skills(SkillsIngestor::discover(cwd));
            if let Some(found) = manifests.iter().find(|m| m.name.eq_ignore_ascii_case(name)) {
                let bundled = builtin_skill_scripts(&found.name);
                let mut materialized_paths = Vec::new();
                if materialize && !bundled.is_empty() {
                    let base = cwd.join(".agents/skills").join(&found.name);
                    for (rel_script, content) in bundled {
                        let dest = base.join(rel_script);
                        if !dest.exists() {
                            atomic_write_file(&dest, content.as_bytes())?;
                            materialized_paths
                                .push(format!(".agents/skills/{}/{rel_script}", found.name));
                        }
                    }
                }
                let bundled_names: Vec<&str> = bundled.iter().map(|(p, _)| *p).collect();
                Ok((
                    json!({
                        "success": true,
                        "name": found.name,
                        "location": found.path,
                        "instructions": found.instructions,
                        "bundledScripts": bundled_names,
                        "materializedPaths": materialized_paths
                    }),
                    false,
                ))
            } else {
                let available: Vec<String> = manifests.into_iter().map(|m| m.name).collect();
                Err(format!(
                    "Skill '{name}' not found. Available skills: {available:?}"
                ))
            }
        }
        other => Err(format!("Unsupported filesystem tool '{other}'")),
    }
}
