// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::ITransactionJournal;
use crate::infrastructure::search_tools::{
    atomic_write_file, read_text_file_bounded, resolve_and_verify_workspace_path,
};
use crate::infrastructure::workspace_index::invalidate_workspace_index_for_path;
use crate::plumbing::fuzzy_patch::{
    heal_fuzzy_patch, maybe_correct_escape_drift, DeterministicPatchEngine,
};
use crate::plumbing::hash_and_math::fnv1a_32;
use crate::plumbing::secret_redactor::SafetyPolicy;
use crate::plumbing::text_tokens::{render_unified_diff_with_stats, safe_utf8_prefix};
use crate::plumbing::traversal_guard::find_closest_patch_anchor;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

const MAX_FS_TEXT_READ_BYTES: usize = 8 * 1024 * 1024;
const MAX_STREAM_DIFF_BYTES: usize = 3_072;

fn build_diff_stats_and_preview(
    cwd: &Path,
    resolved: &Path,
    before: &str,
    after: &str,
) -> (String, String, usize, usize, bool) {
    let canon_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let rel = resolved
        .strip_prefix(&canon_cwd)
        .or_else(|_| resolved.strip_prefix(cwd))
        .unwrap_or(resolved)
        .to_string_lossy()
        .replace('\\', "/");
    let (full, added, removed) = render_unified_diff_with_stats(&rel, before, after);
    let truncated = full.len() > MAX_STREAM_DIFF_BYTES;
    let preview = if truncated {
        format!(
            "{}\n...[diff truncated]",
            safe_utf8_prefix(&full, MAX_STREAM_DIFF_BYTES)
        )
    } else {
        full
    };
    (rel, preview, added, removed, truncated)
}

pub(crate) fn dispatch_fs_write_tool<J: ITransactionJournal + ?Sized>(
    canonical: &str,
    args: &Map<String, Value>,
    cwd: &Path,
    journal: &Mutex<J>,
) -> Option<Result<(Value, bool), String>> {
    Some(match canonical {
        "write_file" => handle_write_file(args, cwd, journal),
        "replace_file_content" => handle_replace_file_content(args, cwd, journal),
        "multi_replace_file_content" => handle_multi_replace_file_content(args, cwd, journal),
        "edit_file_anchored" => handle_edit_file_anchored(args, cwd, journal),
        "apply_unified_diff" => handle_apply_unified_diff(args, cwd, journal),
        "delete_file" => handle_delete_file(args, cwd, journal),
        "move_file" => handle_move_file(args, cwd, journal),
        _ => return None,
    })
}

fn handle_write_file<J: ITransactionJournal + ?Sized>(
    args: &Map<String, Value>,
    cwd: &Path,
    journal: &Mutex<J>,
) -> Result<(Value, bool), String> {
    let raw_path = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or("Missing 'path'")?;
    let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
    let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
    let existed = resolved.is_file();
    let before = read_text_file_bounded(&resolved, MAX_FS_TEXT_READ_BYTES).unwrap_or_default();
    if existed && before == content {
        let canon_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let rel = resolved
            .strip_prefix(&canon_cwd)
            .or_else(|_| resolved.strip_prefix(cwd))
            .unwrap_or(&resolved)
            .to_string_lossy()
            .replace('\\', "/");
        return Ok((
            json!({
                "success": true,
                "unchanged": true,
                "noOpElided": true,
                "path": resolved.to_string_lossy(),
                "relativePath": rel,
                "bytesWritten": 0,
                "linesAdded": 0,
                "linesRemoved": 0,
                "diffTruncated": false
            }),
            false,
        ));
    }
    if let Ok(mut j) = journal.lock() {
        j.record_mutation("write_file", &resolved);
    }
    atomic_write_file(&resolved, content.as_bytes())?;
    let (rel, diff_text, lines_added, lines_removed, diff_truncated) =
        build_diff_stats_and_preview(cwd, &resolved, &before, content);
    let mut out = json!({
        "success": true,
        "path": resolved.to_string_lossy(),
        "relativePath": rel,
        "bytesWritten": content.len(),
        "diff": diff_text,
        "linesAdded": lines_added,
        "linesRemoved": lines_removed,
        "diffTruncated": diff_truncated
    });
    if let Some(adv) = SafetyPolicy::check_protected_instruction_write(&resolved) {
        out["governanceAdvisory"] = Value::String(adv);
    }
    Ok((out, false))
}

fn handle_replace_file_content<J: ITransactionJournal + ?Sized>(
    args: &Map<String, Value>,
    cwd: &Path,
    journal: &Mutex<J>,
) -> Result<(Value, bool), String> {
    let raw_path = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or("Missing 'path'")?;
    let target = args
        .get("target")
        .and_then(|v| v.as_str())
        .ok_or("Missing 'target'")?;
    let replacement = args
        .get("replacement")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
    let original = read_text_file_bounded(&resolved, MAX_FS_TEXT_READ_BYTES)?;
    let (eff_target, eff_replacement, drift_kind) =
        maybe_correct_escape_drift(target, replacement, &original)?;
    let (matched_target, confidence) = heal_fuzzy_patch(&original, &eff_target).ok_or_else(|| {
        if let Some(hint) = find_closest_patch_anchor(&original, &eff_target) {
            format!(
                "Target content not found in '{raw_path}' (even with whitespace-tolerant fuzzy matching).\n{hint}"
            )
        } else {
            format!(
                "Target content not found in '{raw_path}' (even with whitespace-tolerant fuzzy matching)"
            )
        }
    })?;
    let updated = original.replacen(&matched_target, &eff_replacement, 1);
    if updated == original {
        let canon_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let rel = resolved
            .strip_prefix(&canon_cwd)
            .or_else(|_| resolved.strip_prefix(cwd))
            .unwrap_or(&resolved)
            .to_string_lossy()
            .replace('\\', "/");
        return Ok((
            json!({
                "success": true,
                "unchanged": true,
                "noOpElided": true,
                "path": resolved.to_string_lossy(),
                "relativePath": rel,
                "confidence": confidence,
                "linesAdded": 0,
                "linesRemoved": 0,
                "diffTruncated": false
            }),
            false,
        ));
    }
    if let Ok(mut j) = journal.lock() {
        j.record_mutation("replace_file_content", &resolved);
    }
    atomic_write_file(&resolved, updated.as_bytes())?;
    let (rel, diff_text, lines_added, lines_removed, diff_truncated) =
        build_diff_stats_and_preview(cwd, &resolved, &original, &updated);
    Ok((
        json!({
            "success": true,
            "path": resolved.to_string_lossy(),
            "relativePath": rel,
            "confidence": confidence,
            "autoHealed": confidence < 1.0 || drift_kind.is_some(),
            "escapeDriftCorrected": drift_kind,
            "diff": diff_text,
            "linesAdded": lines_added,
            "linesRemoved": lines_removed,
            "diffTruncated": diff_truncated
        }),
        false,
    ))
}

fn handle_multi_replace_file_content<J: ITransactionJournal + ?Sized>(
    args: &Map<String, Value>,
    cwd: &Path,
    journal: &Mutex<J>,
) -> Result<(Value, bool), String> {
    let raw_path = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or("Missing 'path'")?;
    let chunks = args
        .get("chunks")
        .and_then(|v| v.as_array())
        .ok_or("Missing 'chunks' array")?;
    if chunks.is_empty() {
        return Err("No replacement chunks provided".to_string());
    }
    let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
    let original = read_text_file_bounded(&resolved, MAX_FS_TEXT_READ_BYTES)?;
    let mut current = original.clone();
    let mut applied = 0usize;
    for (idx, chunk) in chunks.iter().enumerate() {
        let obj = chunk
            .as_object()
            .ok_or_else(|| format!("Chunk #{idx} is not an object"))?;
        let target = obj
            .get("target")
            .or_else(|| obj.get("targetContent"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("Chunk #{idx} missing 'target'"))?;
        let replacement = obj
            .get("replacement")
            .or_else(|| obj.get("replacementContent"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let (matched, _) = heal_fuzzy_patch(&current, target).ok_or_else(|| {
            if let Some(hint) = find_closest_patch_anchor(&current, target) {
                format!("Chunk #{idx} target content not found in '{raw_path}'.\n{hint}")
            } else {
                format!("Chunk #{idx} target content not found in '{raw_path}'")
            }
        })?;
        current = current.replacen(&matched, replacement, 1);
        applied += 1;
    }
    if current == original {
        let canon_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let rel = resolved
            .strip_prefix(&canon_cwd)
            .or_else(|_| resolved.strip_prefix(cwd))
            .unwrap_or(&resolved)
            .to_string_lossy()
            .replace('\\', "/");
        return Ok((
            json!({
                "success": true,
                "unchanged": true,
                "noOpElided": true,
                "path": resolved.to_string_lossy(),
                "relativePath": rel,
                "replacementsApplied": 0,
                "linesAdded": 0,
                "linesRemoved": 0,
                "diffTruncated": false
            }),
            false,
        ));
    }
    if let Ok(mut j) = journal.lock() {
        j.record_mutation("multi_replace_file_content", &resolved);
    }
    atomic_write_file(&resolved, current.as_bytes())?;
    let (rel, diff_text, lines_added, lines_removed, diff_truncated) =
        build_diff_stats_and_preview(cwd, &resolved, &original, &current);
    Ok((
        json!({
            "success": true,
            "path": resolved.to_string_lossy(),
            "relativePath": rel,
            "replacementsApplied": applied,
            "diff": diff_text,
            "linesAdded": lines_added,
            "linesRemoved": lines_removed,
            "diffTruncated": diff_truncated
        }),
        false,
    ))
}

fn handle_edit_file_anchored<J: ITransactionJournal + ?Sized>(
    args: &Map<String, Value>,
    cwd: &Path,
    journal: &Mutex<J>,
) -> Result<(Value, bool), String> {
    let raw_path = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or("Missing 'path'")?;
    let line_num = args
        .get("line")
        .and_then(|v| v.as_u64())
        .ok_or("Missing 'line'")? as usize;
    let expected_anchor = args
        .get("expectedAnchor")
        .and_then(|v| v.as_str())
        .ok_or("Missing 'expectedAnchor'")?;
    let replacement = args
        .get("replacement")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
    let original = read_text_file_bounded(&resolved, MAX_FS_TEXT_READ_BYTES)?;
    let mut lines: Vec<String> = original.lines().map(|s| s.to_string()).collect();
    if line_num == 0 || line_num > lines.len() {
        return Err(format!(
            "Line {line_num} out of bounds (file has {} lines)",
            lines.len()
        ));
    }
    let actual_hash = format!("{:08x}", fnv1a_32(lines[line_num - 1].trim().as_bytes()));
    if !actual_hash.eq_ignore_ascii_case(expected_anchor.trim()) {
        return Err(format!(
            "Anchor mismatch at line {line_num}: expected '{expected_anchor}', got '{actual_hash}'"
        ));
    }
    lines[line_num - 1] = replacement.to_string();
    let mut updated = lines.join("\n");
    if original.ends_with('\n') {
        updated.push('\n');
    }
    if updated == original {
        let canon_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let rel = resolved
            .strip_prefix(&canon_cwd)
            .or_else(|_| resolved.strip_prefix(cwd))
            .unwrap_or(&resolved)
            .to_string_lossy()
            .replace('\\', "/");
        return Ok((
            json!({
                "success": true,
                "unchanged": true,
                "noOpElided": true,
                "path": resolved.to_string_lossy(),
                "relativePath": rel,
                "line": line_num,
                "linesAdded": 0,
                "linesRemoved": 0,
                "diffTruncated": false
            }),
            false,
        ));
    }
    if let Ok(mut j) = journal.lock() {
        j.record_mutation("edit_file_anchored", &resolved);
    }
    atomic_write_file(&resolved, updated.as_bytes())?;
    let (rel, diff_text, lines_added, lines_removed, diff_truncated) =
        build_diff_stats_and_preview(cwd, &resolved, &original, &updated);
    Ok((
        json!({
            "success": true,
            "path": resolved.to_string_lossy(),
            "relativePath": rel,
            "line": line_num,
            "diff": diff_text,
            "linesAdded": lines_added,
            "linesRemoved": lines_removed,
            "diffTruncated": diff_truncated
        }),
        false,
    ))
}

fn handle_apply_unified_diff<J: ITransactionJournal + ?Sized>(
    args: &Map<String, Value>,
    cwd: &Path,
    journal: &Mutex<J>,
) -> Result<(Value, bool), String> {
    let diff_text = args
        .get("diff")
        .and_then(|v| v.as_str())
        .ok_or("Missing 'diff'")?;
    let ops = DeterministicPatchEngine::parse(diff_text);
    if ops.is_empty() {
        return Err("No valid Unified Diff or V4A patch operations found".to_string());
    }
    let (mut modified, mut errors) = (Vec::new(), Vec::new());
    let mut diff_chunks = Vec::new();
    let mut total_added = 0usize;
    let mut total_removed = 0usize;
    let mut any_truncated = false;
    let patch_group_id = if ops.len() > 1 {
        journal.lock().ok().map(|mut j| j.next_group_id())
    } else {
        None
    };
    let record_patch = |resolved: &Path| {
        journal.lock().ok().map(|mut j| match patch_group_id {
            Some(g) => j.record_grouped_mutation(g, "apply_unified_diff", resolved),
            None => j.record_mutation("apply_unified_diff", resolved),
        })
    };
    for op in &ops {
        let resolved = match resolve_and_verify_workspace_path(cwd, &op.file_path) {
            Ok(p) => p,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        match op.op_type {
            "delete" => {
                let before =
                    read_text_file_bounded(&resolved, MAX_FS_TEXT_READ_BYTES).unwrap_or_default();
                let tx = record_patch(&resolved);
                match fs::remove_file(&resolved) {
                    Ok(_) => {
                        let (rel, d, a, r, tr) =
                            build_diff_stats_and_preview(cwd, &resolved, &before, "");
                        total_added += a;
                        total_removed += r;
                        any_truncated |= tr;
                        diff_chunks.push(d);
                        modified.push(rel);
                    }
                    Err(e) => {
                        if let (Some(id), Ok(mut j)) = (tx, journal.lock()) {
                            j.discard_tx(&id);
                        }
                        errors.push(format!("Failed to delete '{}': {e}", op.file_path));
                    }
                }
            }
            "add" => {
                let content = op.add_content.clone().unwrap_or_default();
                let tx = record_patch(&resolved);
                match atomic_write_file(&resolved, content.as_bytes()) {
                    Ok(_) => {
                        let (rel, d, a, r, tr) =
                            build_diff_stats_and_preview(cwd, &resolved, "", &content);
                        total_added += a;
                        total_removed += r;
                        any_truncated |= tr;
                        diff_chunks.push(d);
                        modified.push(rel);
                    }
                    Err(e) => {
                        if let (Some(id), Ok(mut j)) = (tx, journal.lock()) {
                            j.discard_tx(&id);
                        }
                        errors.push(format!("Failed to add '{}': {e}", op.file_path));
                    }
                }
            }
            _ => match read_text_file_bounded(&resolved, MAX_FS_TEXT_READ_BYTES) {
                Ok(orig) => match DeterministicPatchEngine::apply_hunks(&orig, &op.hunks) {
                    Ok(updated) => {
                        if updated == orig {
                            continue;
                        }
                        let tx = record_patch(&resolved);
                        match atomic_write_file(&resolved, updated.as_bytes()) {
                            Ok(_) => {
                                let (rel, d, a, r, tr) =
                                    build_diff_stats_and_preview(cwd, &resolved, &orig, &updated);
                                total_added += a;
                                total_removed += r;
                                any_truncated |= tr;
                                diff_chunks.push(d);
                                modified.push(rel);
                            }
                            Err(e) => {
                                if let (Some(id), Ok(mut j)) = (tx, journal.lock()) {
                                    j.discard_tx(&id);
                                }
                                errors.push(format!("Failed to write '{}': {e}", op.file_path));
                            }
                        }
                    }
                    Err(e) => errors.push(format!("Patch mismatch in '{}': {e}", op.file_path)),
                },
                Err(e) => errors.push(format!("Failed to read '{}': {e}", op.file_path)),
            },
        }
    }
    if !errors.is_empty() && modified.is_empty() {
        return Err(errors.join("; "));
    }
    let combined = diff_chunks.join("\n");
    let diff_truncated = any_truncated || combined.len() > MAX_STREAM_DIFF_BYTES;
    let diff_preview = if combined.len() > MAX_STREAM_DIFF_BYTES {
        format!(
            "{}\n...[diff truncated]",
            safe_utf8_prefix(&combined, MAX_STREAM_DIFF_BYTES)
        )
    } else {
        combined
    };
    Ok((
        json!({
            "success": errors.is_empty(),
            "modifiedFiles": modified,
            "relativePath": modified.first().cloned().unwrap_or_default(),
            "errors": errors,
            "diff": diff_preview,
            "linesAdded": total_added,
            "linesRemoved": total_removed,
            "diffTruncated": diff_truncated
        }),
        false,
    ))
}

fn handle_delete_file<J: ITransactionJournal + ?Sized>(
    args: &Map<String, Value>,
    cwd: &Path,
    journal: &Mutex<J>,
) -> Result<(Value, bool), String> {
    let raw_path = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or("Missing 'path'")?;
    let resolved = resolve_and_verify_workspace_path(cwd, raw_path)?;
    let canon_cwd = cwd
        .canonicalize()
        .map_err(|e| format!("Failed to resolve workspace root: {e}"))?;
    if resolved == canon_cwd {
        return Err("Access denied: cannot delete workspace root directory".to_string());
    }
    if !resolved.exists() {
        return Err(format!("File '{}' does not exist", resolved.display()));
    }
    if resolved.is_dir() {
        let mut child_files = Vec::new();
        collect_all_files_for_delete(&resolved, &mut child_files, 0, 1500)?;
        if let Ok(mut j) = journal.lock() {
            for f in &child_files {
                j.record_mutation("delete_file", f);
            }
        }
        fs::remove_dir_all(&resolved).map_err(|e| format!("Failed to remove directory: {e}"))?;
        invalidate_workspace_index_for_path(&resolved);
        Ok((
            json!({ "success": true, "path": resolved.to_string_lossy() }),
            false,
        ))
    } else {
        let before = read_text_file_bounded(&resolved, MAX_FS_TEXT_READ_BYTES).unwrap_or_default();
        let tx = journal
            .lock()
            .ok()
            .map(|mut j| j.record_mutation("delete_file", &resolved));
        if let Err(e) = fs::remove_file(&resolved) {
            if let (Some(id), Ok(mut j)) = (tx, journal.lock()) {
                j.discard_tx(&id);
            }
            return Err(format!("Failed to delete file: {e}"));
        }
        invalidate_workspace_index_for_path(&resolved);
        let (rel, diff_text, lines_added, lines_removed, diff_truncated) =
            build_diff_stats_and_preview(cwd, &resolved, &before, "");
        Ok((
            json!({
                "success": true,
                "path": resolved.to_string_lossy(),
                "relativePath": rel,
                "diff": diff_text,
                "linesAdded": lines_added,
                "linesRemoved": lines_removed,
                "diffTruncated": diff_truncated
            }),
            false,
        ))
    }
}

fn handle_move_file<J: ITransactionJournal + ?Sized>(
    args: &Map<String, Value>,
    cwd: &Path,
    journal: &Mutex<J>,
) -> Result<(Value, bool), String> {
    let src_raw = args
        .get("source")
        .and_then(|v| v.as_str())
        .ok_or("Missing 'source'")?;
    let dst_raw = args
        .get("target")
        .and_then(|v| v.as_str())
        .ok_or("Missing 'target'")?;
    let src = resolve_and_verify_workspace_path(cwd, src_raw)?;
    let dst = resolve_and_verify_workspace_path(cwd, dst_raw)?;
    if let Ok(canon_cwd) = cwd.canonicalize() {
        if src == canon_cwd {
            return Err("Cannot move the workspace root directory".to_string());
        }
    }
    if src == dst {
        return Ok((
            json!({
                "success": true,
                "unchanged": true,
                "noOpElided": true,
                "source": src.to_string_lossy(),
                "target": dst.to_string_lossy()
            }),
            false,
        ));
    }
    if src.is_dir() {
        return Err(format!("Refusing move_file on directory '{}' because directory renames cannot be atomically journaled", src.display()));
    }
    let txs = journal.lock().ok().map(|mut j| {
        let gid = j.next_group_id();
        (
            j.record_grouped_mutation(gid, "move_file", &src),
            j.record_grouped_mutation(gid, "move_file", &dst),
        )
    });
    if let Some(parent) = dst.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(e) = fs::rename(&src, &dst) {
        if let (Some((id1, id2)), Ok(mut j)) = (txs, journal.lock()) {
            j.discard_tx(&id2);
            j.discard_tx(&id1);
        }
        return Err(format!(
            "Failed to move '{}' -> '{}': {e}",
            src.display(),
            dst.display()
        ));
    }
    invalidate_workspace_index_for_path(&src);
    invalidate_workspace_index_for_path(&dst);
    Ok((
        json!({
            "success": true,
            "source": src.to_string_lossy(),
            "target": dst.to_string_lossy()
        }),
        false,
    ))
}

fn collect_all_files_for_delete(
    dir: &Path,
    out: &mut Vec<std::path::PathBuf>,
    depth: usize,
    cap: usize,
) -> Result<(), String> {
    if depth > 32 {
        return Err("Directory nesting exceeds safe delete journaling depth".to_string());
    }
    for entry in fs::read_dir(dir)
        .map_err(|e| format!("Failed reading directory '{}': {e}", dir.display()))?
        .flatten()
    {
        let p = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&p) {
            if meta.is_dir() && !meta.file_type().is_symlink() {
                collect_all_files_for_delete(&p, out, depth + 1, cap)?;
            } else {
                if out.len() >= cap {
                    return Err(format!(
                        "Refusing recursive delete exceeding {cap} journaled files"
                    ));
                }
                out.push(p);
            }
        }
    }
    Ok(())
}
