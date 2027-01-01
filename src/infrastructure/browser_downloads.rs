// [LAYER: INFRASTRUCTURE]
//! Secure browser download discovery and workspace collection (`list_downloads` & `collect_download`).
//! Bridges Chrome's default `~/Downloads` folder into the active project workspace without shell
//! workarounds, enforcing strict symlink, traversal, in-progress (`.crdownload`/`.part`), and
//! credential-store protection.

use crate::plumbing::secret_redactor::{CredentialDenyScope, DeterministicSecretRedactor};
use serde_json::{json, Value};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

const IN_PROGRESS_EXTS: &[&str] = &["crdownload", "download", "part", "tmp"];

fn resolve_downloads_dir() -> Result<PathBuf, String> {
    if let Ok(override_dir) = std::env::var("HEAV3NS_DOWNLOADS_DIR") {
        let p = PathBuf::from(override_dir.trim());
        if p.is_dir() {
            return Ok(p);
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map_err(|_| "DOWNLOADS_DIR_UNAVAILABLE: HOME not set".to_string())?;
    let p = PathBuf::from(home).join("Downloads");
    if !p.is_dir() {
        return Err(format!("DOWNLOADS_DIR_NOT_FOUND: '{}'", p.display()));
    }
    Ok(p)
}

fn is_in_progress_download(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    IN_PROGRESS_EXTS
        .iter()
        .any(|ext| lower.ends_with(&format!(".{ext}")))
}

fn is_safe_download_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !is_in_progress_download(name)
        && DeterministicSecretRedactor::classify_sensitive_path(name, CredentialDenyScope::ModelContext).is_none()
}

fn list_completed_downloads(dir: &Path, ext_filter: Option<&str>, name_contains: Option<&str>, limit: usize) -> Result<Vec<(PathBuf, String, u64, u64)>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("DOWNLOADS_READ_FAILED: {e}"))?;
    let ext_lc = ext_filter.map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase()).filter(|s| !s.is_empty());
    let needle_lc = name_contains.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let mut found: Vec<(PathBuf, String, u64, u64)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if !meta.file_type().is_file() { continue; }
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        if !is_safe_download_filename(&name) { continue; }
        if let Some(ref ext) = ext_lc {
            let file_ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if &file_ext != ext { continue; }
        }
        if let Some(ref needle) = needle_lc {
            if !name.to_ascii_lowercase().contains(needle) { continue; }
        }
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        found.push((path, name, meta.len(), mtime_ms));
    }
    found.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.1.cmp(&b.1)));
    found.truncate(limit.clamp(1, 50));
    Ok(found)
}

fn resolve_workspace_destination(workspace_root: &Path, raw_dest: &str) -> Result<(PathBuf, String), String> {
    let trimmed = raw_dest.trim();
    if trimmed.is_empty() {
        return Err("COLLECT_DOWNLOAD_MISSING_TARGET: provide 'file_path' (workspace-relative destination path)".to_string());
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute() || trimmed.starts_with('~') {
        return Err(format!("COLLECT_DOWNLOAD_OUTSIDE_WORKSPACE: destination must be workspace-relative, got '{trimmed}'"));
    }
    for comp in rel.components() {
        if matches!(comp, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return Err(format!("COLLECT_DOWNLOAD_TRAVERSAL_BLOCKED: '{trimmed}'"));
        }
    }
    let norm = trimmed.replace('\\', "/").to_ascii_lowercase();
    if norm.contains(".git/hooks") || norm.ends_with(".git/config") {
        return Err(format!("COLLECT_DOWNLOAD_PROTECTED_PATH: '{trimmed}'"));
    }
    if let Some(label) = DeterministicSecretRedactor::classify_sensitive_path(trimmed, CredentialDenyScope::ModelContext) {
        return Err(format!("COLLECT_DOWNLOAD_SENSITIVE_BLOCKED: refused destination matching {label}"));
    }
    let canon_ws = fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let dest = canon_ws.join(rel);
    if !dest.starts_with(&canon_ws) {
        return Err(format!("COLLECT_DOWNLOAD_OUTSIDE_WORKSPACE: '{trimmed}'"));
    }
    Ok((dest, trimmed.to_string()))
}

/// Dispatches `browser_use(action="list_downloads" | "collect_download")` directly against
/// `~/Downloads` and the active workspace root (works in both Tier-1 CDP and Tier-2 macOS modes).
pub fn dispatch_download_action(workspace_root: &Path, action: &str, args: &Value) -> Result<Value, String> {
    let downloads_dir = resolve_downloads_dir()?;
    let ext = args.get("extension").and_then(Value::as_str);
    let name_contains = args.get("name_contains").or_else(|| args.get("nameContains")).and_then(Value::as_str);
    match action {
        "list_downloads" => {
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(15) as usize;
            let items = list_completed_downloads(&downloads_dir, ext, name_contains, limit)?;
            let rows: Vec<Value> = items
                .into_iter()
                .map(|(_, name, size, mtime_ms)| {
                    json!({ "filename": name, "sizeBytes": size, "modifiedMs": mtime_ms })
                })
                .collect();
            Ok(json!({
                "ok": true,
                "action": "list_downloads",
                "downloadsDir": downloads_dir.display().to_string(),
                "count": rows.len(),
                "downloads": rows,
            }))
        }
        "collect_download" => {
            let raw_dest = args
                .get("file_path")
                .or_else(|| args.get("filePath"))
                .or_else(|| args.get("target_path"))
                .or_else(|| args.get("targetPath"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let (dest, rel_display) = resolve_workspace_destination(workspace_root, raw_dest)?;
            let req_name = args.get("filename").or_else(|| args.get("name")).and_then(Value::as_str).unwrap_or("latest").trim();
            let (src_path, src_name, size_bytes) = if req_name.is_empty() || req_name.eq_ignore_ascii_case("latest") {
                let items = list_completed_downloads(&downloads_dir, ext, name_contains, 1)?;
                let Some((p, n, sz, _)) = items.into_iter().next() else {
                    return Err("COLLECT_DOWNLOAD_NONE_FOUND: no completed matching download found in Downloads".to_string());
                };
                (p, n, sz)
            } else {
                if !is_safe_download_filename(req_name) {
                    return Err(format!("COLLECT_DOWNLOAD_INVALID_FILENAME: '{req_name}'"));
                }
                let p = downloads_dir.join(req_name);
                let meta = fs::symlink_metadata(&p)
                    .map_err(|_| format!("COLLECT_DOWNLOAD_NOT_FOUND: '{req_name}' not found in Downloads"))?;
                if !meta.file_type().is_file() {
                    return Err(format!("COLLECT_DOWNLOAD_NOT_REGULAR_FILE: '{req_name}'"));
                }
                (p, req_name.to_string(), meta.len())
            };

            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("COLLECT_DOWNLOAD_MKDIR_FAILED: {e}"))?;
            }
            let move_file = args.get("move_file").or_else(|| args.get("moveFile")).and_then(Value::as_bool).unwrap_or(false);
            if move_file {
                if fs::rename(&src_path, &dest).is_err() {
                    fs::copy(&src_path, &dest).map_err(|e| format!("COLLECT_DOWNLOAD_COPY_FAILED: {e}"))?;
                    let _ = fs::remove_file(&src_path);
                }
            } else {
                fs::copy(&src_path, &dest).map_err(|e| format!("COLLECT_DOWNLOAD_COPY_FAILED: {e}"))?;
            }
            Ok(json!({
                "ok": true,
                "action": "collect_download",
                "sourceFilename": src_name,
                "workspacePath": rel_display,
                "absolutePath": dest.display().to_string(),
                "sizeBytes": size_bytes,
                "moved": move_file,
            }))
        }
        _ => Err(format!("Unsupported download action: '{action}'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plumbing::hash_and_math::now_ms;

    #[test]
    fn list_and_collect_downloads_bridges_to_workspace_and_blocks_escapes() {
        let base = std::env::temp_dir().join(format!("heav3ns_dl_test_{}", now_ms()));
        let dl = base.join("downloads");
        let ws = base.join("workspace");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&dl).unwrap();
        fs::create_dir_all(&ws).unwrap();

        fs::write(dl.join("in_progress.png.crdownload"), b"partial").unwrap();
        fs::write(dl.join(".env"), b"SECRET=1").unwrap();
        fs::write(dl.join("cookie_spice.jpg"), b"\xff\xd8\xff\xe0cookie-image").unwrap();

        let prev = std::env::var("HEAV3NS_DOWNLOADS_DIR").ok();
        std::env::set_var("HEAV3NS_DOWNLOADS_DIR", &dl);

        let listed = dispatch_download_action(&ws, "list_downloads", &json!({})).unwrap();
        assert_eq!(listed["count"], json!(1));
        assert_eq!(listed["downloads"][0]["filename"], json!("cookie_spice.jpg"));

        let collected = dispatch_download_action(
            &ws,
            "collect_download",
            &json!({ "filename": "latest", "file_path": "assets/chapters/ch1_spice.jpg" }),
        )
        .unwrap();
        assert_eq!(collected["ok"], json!(true));
        assert_eq!(collected["sourceFilename"], json!("cookie_spice.jpg"));
        assert!(ws.join("assets/chapters/ch1_spice.jpg").is_file());

        let esc = dispatch_download_action(
            &ws,
            "collect_download",
            &json!({ "filename": "latest", "file_path": "../escape.jpg" }),
        );
        assert!(esc.is_err());
        let env_dest = dispatch_download_action(
            &ws,
            "collect_download",
            &json!({ "filename": "latest", "file_path": ".env" }),
        );
        assert!(env_dest.is_err());

        if let Some(v) = prev { std::env::set_var("HEAV3NS_DOWNLOADS_DIR", v); } else { std::env::remove_var("HEAV3NS_DOWNLOADS_DIR"); }
        let _ = fs::remove_dir_all(&base);
    }
}
