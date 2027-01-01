// [LAYER: INFRASTRUCTURE]
//! Hardened workspace path confinement, 16-hop symlink resolution, TOCTOU-resistant FD-checked
//! bounded UTF-8 & binary-safe file readers, atomic sibling-rename file writes, and bounded
//! Levenshtein ENOENT filename suggestions.

use crate::plumbing::hash_utils::{levenshtein, now_ms};
use crate::plumbing::secret_redactor::{CredentialDenyScope, SafetyPolicy};
use crate::plumbing::traversal_guard::{buffer_looks_binary, is_likely_binary_extension};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_SUGGEST_DIR_ENTRIES: usize = 2_048;
static FS_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Resolves `raw` relative to `cwd` without touching the filesystem.
pub fn resolve_workspace_path(cwd: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw.trim());
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

/// Lexically normalizes `.` and `..` path components without filesystem syscalls.
pub fn normalize_lexical_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Best-effort canonicalization supporting non-existent leaf targets and up to 16 symlink hops.
pub fn canonicalize_best_effort(path: &Path) -> PathBuf {
    canonicalize_best_effort_checked(path).unwrap_or_else(|_| normalize_lexical_path(path))
}

/// Checked canonicalization with explicit 16-hop symlink loop protection.
pub fn canonicalize_best_effort_checked(path: &Path) -> Result<PathBuf, String> {
    if let Ok(c) = path.canonicalize() {
        return Ok(c);
    }
    let mut current = normalize_lexical_path(path);
    for _ in 0..16 {
        let mut suffix: Vec<std::ffi::OsString> = Vec::new();
        let mut cursor = current.as_path();
        while fs::symlink_metadata(cursor).is_err() {
            if let Some(name) = cursor.file_name() {
                suffix.push(name.to_os_string());
            } else {
                break;
            }
            match cursor.parent() {
                Some(p) => cursor = p,
                None => break,
            }
        }
        if let Ok(c) = cursor.canonicalize() {
            let mut base = c;
            for seg in suffix.into_iter().rev() {
                base.push(seg);
            }
            return Ok(normalize_lexical_path(&base));
        }
        if let Ok(meta) = fs::symlink_metadata(cursor) {
            if meta.file_type().is_symlink() {
                if let Ok(target) = fs::read_link(cursor) {
                    let resolved = if target.is_absolute() {
                        target
                    } else {
                        cursor
                            .parent()
                            .unwrap_or_else(|| Path::new(""))
                            .join(target)
                    };
                    let mut next = normalize_lexical_path(&resolved);
                    for seg in suffix.into_iter().rev() {
                        next.push(seg);
                    }
                    current = next;
                    continue;
                }
            }
        }
        let mut base = normalize_lexical_path(cursor);
        for seg in suffix.into_iter().rev() {
            base.push(seg);
        }
        return Ok(normalize_lexical_path(&base));
    }
    Err(format!(
        "Symlink resolution exceeded 16-hop limit for '{}'",
        path.display()
    ))
}

/// Checks a path and its canonicalized symlink target against `CredentialDenyScope::ModelContext`
/// without leaking symlink destination paths on refusal.
pub fn verify_model_path_access(path: &Path) -> Result<(), String> {
    let canon = path.canonicalize().ok();
    SafetyPolicy::check_credential_path_with_target(
        path,
        canon.as_deref(),
        CredentialDenyScope::ModelContext,
    )
}

/// Zero-syscall credential check for entries already verified to be non-symlinks under a canonicalized root.
#[inline]
pub fn verify_canonical_non_symlink_access(path: &Path) -> Result<(), String> {
    SafetyPolicy::check_credential_path_with_target(
        path,
        Some(path),
        CredentialDenyScope::ModelContext,
    )
}

/// Resolves `raw` relative to `cwd`, enforces workspace containment (blocking `..` and symlink
/// escapes outside `cwd`), and verifies `CredentialDenyScope::ModelContext`.
pub fn resolve_and_verify_workspace_path(cwd: &Path, raw: &str) -> Result<PathBuf, String> {
    let candidate = resolve_workspace_path(cwd, raw);
    let canon_cwd = canonicalize_best_effort_checked(cwd)?;
    let canon_target = canonicalize_best_effort_checked(&candidate)?;
    if !canon_target.starts_with(&canon_cwd) {
        return Err(format!(
            "Access denied: path '{}' escapes workspace root '{}'",
            raw.trim(),
            cwd.display()
        ));
    }
    verify_model_path_access(&canon_target)?;
    Ok(canon_target)
}

/// Reads raw bytes from a regular file up to `max_bytes`, verifying regular-file type & size on
/// BOTH path metadata and the opened file descriptor (`f.metadata()`) to prevent TOCTOU FIFO/OOM reads.
pub fn read_bytes_bounded(path: &Path, max_bytes: usize) -> Result<Vec<u8>, String> {
    let meta =
        fs::metadata(path).map_err(|e| format!("Failed to stat '{}': {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("'{}' is not a regular file", path.display()));
    }
    if meta.len() > max_bytes as u64 {
        return Err(format!(
            "File '{}' is too large ({} bytes > {} byte limit)",
            path.display(),
            meta.len(),
            max_bytes
        ));
    }
    let f =
        fs::File::open(path).map_err(|e| format!("Failed to open '{}': {e}", path.display()))?;
    let fd_meta = f
        .metadata()
        .map_err(|e| format!("Failed to fstat '{}': {e}", path.display()))?;
    if !fd_meta.is_file() {
        return Err(format!("'{}' is not a regular file", path.display()));
    }
    if fd_meta.len() > max_bytes as u64 {
        return Err(format!(
            "File '{}' is too large ({} bytes > {} byte limit)",
            path.display(),
            fd_meta.len(),
            max_bytes
        ));
    }
    let mut buf = Vec::with_capacity((fd_meta.len() as usize).min(max_bytes));
    f.take(max_bytes as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;
    if buf.len() > max_bytes {
        return Err(format!(
            "File '{}' is too large (> {} byte limit)",
            path.display(),
            max_bytes
        ));
    }
    Ok(buf)
}

/// Reads a UTF-8 text file up to `max_bytes`, verifying regular-file type & size on BOTH the path
/// metadata and the opened file descriptor (`f.metadata()`) to prevent TOCTOU FIFO/device reads.
pub fn read_text_file_bounded(path: &Path, max_bytes: usize) -> Result<String, String> {
    let buf = read_bytes_bounded(path, max_bytes)?;
    String::from_utf8(buf).map_err(|e| format!("Failed to read '{}' as UTF-8: {e}", path.display()))
}

/// Fast binary-safe text reader for grep/symbol scans: rejects binary extensions, checks FD
/// metadata after open, and inspects a 512-byte NUL header before allocating full file buffers.
pub fn read_searchable_text_file_bounded(path: &Path, max_bytes: usize) -> Result<String, String> {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if is_likely_binary_extension(name) {
            return Err("binary extension skipped".to_string());
        }
    }
    let meta = fs::metadata(path).map_err(|e| format!("stat failed: {e}"))?;
    if !meta.is_file() || meta.len() > max_bytes as u64 {
        return Err("not a bounded regular file".to_string());
    }
    let mut f = fs::File::open(path).map_err(|e| format!("open failed: {e}"))?;
    let fd_meta = f.metadata().map_err(|e| format!("fstat failed: {e}"))?;
    if !fd_meta.is_file() || fd_meta.len() > max_bytes as u64 {
        return Err("not a bounded regular file".to_string());
    }
    let mut head = [0u8; 512];
    let n = f.read(&mut head).map_err(|e| format!("read failed: {e}"))?;
    if buffer_looks_binary(&head[..n]) {
        return Err("binary content skipped".to_string());
    }
    let mut buf = Vec::with_capacity((fd_meta.len() as usize).min(max_bytes));
    buf.extend_from_slice(&head[..n]);
    if n == head.len() {
        let rem = max_bytes.saturating_sub(n) as u64 + 1;
        f.take(rem)
            .read_to_end(&mut buf)
            .map_err(|e| format!("read failed: {e}"))?;
        if buf.len() > max_bytes {
            return Err("exceeds max bytes".to_string());
        }
    }
    String::from_utf8(buf).map_err(|_| "non-utf8 skipped".to_string())
}

struct AtomicTempGuard {
    path: Option<PathBuf>,
}

impl AtomicTempGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for AtomicTempGuard {
    fn drop(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = fs::remove_file(p);
        }
    }
}

/// Writes bytes atomically via a unique PID+timestamp+sequence sibling temp file + `sync_all` +
/// `fs::rename`, preserving existing file permissions and cleaning up temp files on error or panic.
pub fn atomic_write_file_raw(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create parent dirs: {e}"))?;
    }
    let existing_perms = fs::metadata(target).ok().map(|m| m.permissions());
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let seq = FS_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = target.with_file_name(format!(
        ".{file_name}.meow-tmp-{}-{}-{}",
        std::process::id(),
        now_ms(),
        seq
    ));
    let mut guard = AtomicTempGuard::new(tmp_path.clone());
    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = write_res {
        return Err(format!(
            "Failed to write temp file for '{}': {e}",
            target.display()
        ));
    }
    if let Some(perms) = existing_perms {
        let _ = fs::set_permissions(&tmp_path, perms);
    }
    fs::rename(&tmp_path, target)
        .map_err(|e| format!("Failed to commit '{}' atomically: {e}", target.display()))?;
    guard.disarm();
    Ok(())
}

/// Suggests nearby filenames in the same parent directory when a path lookup fails with ENOENT.
/// Bounded to `MAX_SUGGEST_DIR_ENTRIES` so massive directories cannot stall edit/search recovery.
pub fn suggest_nearby_files(missing_path: &Path) -> Vec<String> {
    let Some(parent) = missing_path.parent() else {
        return Vec::new();
    };
    let target_name = missing_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();
    let Ok(rd) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut candidates: Vec<(usize, String)> = rd
        .flatten()
        .take(MAX_SUGGEST_DIR_ENTRIES)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if verify_model_path_access(&e.path()).is_err() {
                return None;
            }
            let dist = levenshtein(&name.to_lowercase(), &target_name);
            if dist <= 4 || name.to_lowercase().contains(&target_name) {
                Some((dist, name))
            } else {
                None
            }
        })
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidates.into_iter().take(4).map(|(_, n)| n).collect()
}
