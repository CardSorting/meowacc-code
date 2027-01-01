// [LAYER: INFRASTRUCTURE]
//! Atomic `0o600` file I/O, `0o700` vault directory hardening, cross-process `flock(2)`,
//! symlink-refused bounded streaming readers, O(1) append-only coalesced batch writes,
//! and 75%-hysteresis oldest-first FIFO compaction helpers.

use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const DEFAULT_MAX_READ_BYTES: u64 = 16 * 1024 * 1024;
pub(crate) const MAX_RECORDS_PER_READ: usize = 50_000;
const MAX_LINE_BYTES: usize = 1024 * 1024;

static VAULT_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(unix)]
pub(crate) struct VaultFileLock {
    file: File,
}

#[cfg(unix)]
impl VaultFileLock {
    pub(crate) fn acquire(path: &Path) -> Result<Self, String> {
        reject_symlink(path)?;
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)
            .map_err(|e| format!("failed to open vault lock: {e}"))?;
        let rc = unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&file), libc::LOCK_EX) };
        if rc != 0 {
            return Err("failed to acquire exclusive flock on telemetry vault".to_string());
        }
        Ok(Self { file })
    }
}

#[cfg(unix)]
impl Drop for VaultFileLock {
    fn drop(&mut self) {
        unsafe {
            let _ = libc::flock(std::os::fd::AsRawFd::as_raw_fd(&self.file), libc::LOCK_UN);
        }
    }
}

#[cfg(not(unix))]
pub(crate) struct VaultFileLock;

#[cfg(not(unix))]
impl VaultFileLock {
    pub(crate) fn acquire(_path: &Path) -> Result<Self, String> {
        Ok(Self)
    }
}

pub(crate) fn reject_symlink(path: &Path) -> Result<(), String> {
    if fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(format!("refusing symlink telemetry vault target '{}'", path.display()));
    }
    Ok(())
}

pub(crate) fn ensure_private_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("failed to create vault directory: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

pub(crate) fn write_atomic_0600(path: &Path, bytes: &[u8]) -> Result<(), String> {
    reject_symlink(path)?;
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let seq = VAULT_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("vault.jsonl");
    let tmp = path.with_file_name(format!("{name}.tmp.{pid}.{seq}"));

    let write_res = open_private_tmp(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_data()
    });
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("atomic vault write failed: {e}"));
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("atomic vault rename failed: {e}")
    })
}

/// O(1) coalesced append-only write (`O_APPEND | O_NOFOLLOW`, `0o600`). When `do_fsync` is
/// `true`, issues `sync_data()` immediately; when `false`, caller enforces a unified anchor barrier.
pub(crate) fn append_bytes_o1_with_sync(
    path: &Path,
    payload: &[u8],
    do_fsync: bool,
) -> Result<u64, String> {
    if payload.is_empty() {
        return Ok(0);
    }
    reject_symlink(path)?;
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let mut f = open_private_append(path)
        .map_err(|e| format!("O(1) append open failed: {e}"))?;
    f.write_all(payload)
        .map_err(|e| format!("O(1) append write failed: {e}"))?;
    if do_fsync {
        f.sync_data()
            .map_err(|e| format!("O(1) append sync_data failed: {e}"))?;
    }
    Ok(payload.len() as u64)
}

/// O(1) coalesced append-only write with immediate `sync_data()`.
pub(crate) fn append_bytes_o1(path: &Path, payload: &[u8]) -> Result<u64, String> {
    append_bytes_o1_with_sync(path, payload, true)
}

/// Fast-path O(1) append when under `max_stream_bytes`; compacts oldest-first with 75% low-watermark
/// hysteresis ONLY when the stream overflows — eliminating O(N^2) steady-state write amplification!
pub(crate) fn append_jsonl_fifo<T: Serialize>(
    path: &Path,
    record: &T,
    max_stream_bytes: u64,
) -> Result<(), String> {
    let mut line = serde_json::to_string(record)
        .map_err(|e| format!("failed to serialize telemetry record: {e}"))?;
    line.push('\n');
    append_raw_jsonl_fifo(path, line.as_bytes(), max_stream_bytes)?;
    Ok(())
}

/// Appends pre-serialized newline-terminated JSONL bytes using O(1) fast-path append, falling back
/// to 75%-hysteresis oldest-first FIFO trimming ONLY on cap overflow. Returns physical bytes written.
pub(crate) fn append_raw_jsonl_fifo(
    path: &Path,
    batch_bytes: &[u8],
    max_stream_bytes: u64,
) -> Result<u64, String> {
    if batch_bytes.is_empty() {
        return Ok(0);
    }
    let cur_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if cur_len.saturating_add(batch_bytes.len() as u64) <= max_stream_bytes {
        return append_bytes_o1(path, batch_bytes);
    }
    let mut lines: Vec<String> = if path.exists() {
        read_text_bounded(path, max_stream_bytes.max(DEFAULT_MAX_READ_BYTES))
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(ToString::to_string)
            .collect()
    } else {
        Vec::new()
    };
    for l in std::str::from_utf8(batch_bytes)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
    {
        lines.push(l.to_string());
    }
    // Trim down to 75% low-watermark hysteresis (or max_stream_bytes if single batch exceeds 75%)
    // so steady-state streams do NOT rewrite on every subsequent append!
    let target_bytes = ((max_stream_bytes * 3) / 4).max(batch_bytes.len() as u64).min(max_stream_bytes);
    let mut total_bytes: u64 = lines.iter().map(|l| (l.len() + 1) as u64).sum();
    let mut drop_n = 0usize;
    while total_bytes > target_bytes && drop_n + 1 < lines.len() {
        total_bytes = total_bytes.saturating_sub((lines[drop_n].len() + 1) as u64);
        drop_n += 1;
    }
    if drop_n > 0 {
        lines.drain(0..drop_n);
    }
    let mut payload = String::with_capacity(total_bytes as usize);
    for l in &lines {
        payload.push_str(l);
        payload.push('\n');
    }
    write_atomic_0600(path, payload.as_bytes())?;
    Ok(payload.len() as u64)
}

/// Symlink-refused, hard-capped file reader preventing OOM and infinite read storms.
pub(crate) fn read_text_bounded(path: &Path, max_bytes: u64) -> Result<String, String> {
    if !path.exists() {
        return Ok(String::new());
    }
    reject_symlink(path)?;
    let file = File::open(path).map_err(|e| format!("failed to open stream: {e}"))?;
    let mut buf = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed to read bounded stream: {e}"))?;
    if (buf.len() as u64) > max_bytes {
        return Err(format!(
            "BOUNDED_READ_EXCEEDED: '{}' exceeded {} byte cap",
            path.display(),
            max_bytes
        ));
    }
    String::from_utf8(buf).map_err(|e| format!("invalid UTF-8 in telemetry stream: {e}"))
}

pub(crate) fn read_jsonl_records<T: DeserializeOwned>(path: &Path) -> Result<Vec<T>, String> {
    read_jsonl_records_bounded(path, DEFAULT_MAX_READ_BYTES, MAX_RECORDS_PER_READ)
}

pub(crate) fn read_jsonl_records_bounded<T: DeserializeOwned>(
    path: &Path,
    max_bytes: u64,
    max_records: usize,
) -> Result<Vec<T>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = read_text_bounded(path, max_bytes)?;
    let mut out = Vec::new();
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        if out.len() >= max_records {
            break;
        }
        if line.len() > MAX_LINE_BYTES {
            continue;
        }
        if let Ok(item) = serde_json::from_str::<T>(line) {
            out.push(item);
        }
    }
    Ok(out)
}

/// Strict fail-closed bounded JSONL reader for tamper-evident streams: fails on ANY corrupt line.
pub(crate) fn read_jsonl_records_strict<T: DeserializeOwned>(
    path: &Path,
) -> Result<Vec<T>, (usize, String)> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = read_text_bounded(path, DEFAULT_MAX_READ_BYTES).map_err(|e| (0, e))?;
    let mut out = Vec::new();
    for (idx, line) in raw.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        if out.len() >= MAX_RECORDS_PER_READ {
            return Err((idx + 1, "strict stream exceeded max record bound".to_string()));
        }
        match serde_json::from_str::<T>(line) {
            Ok(item) => out.push(item),
            Err(e) => return Err((idx + 1, format!("corrupt JSONL line {}: {e}", idx + 1))),
        }
    }
    Ok(out)
}

#[cfg(unix)]
fn open_private_tmp(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn open_private_tmp(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

#[cfg(unix)]
fn open_private_append(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

#[cfg(not(unix))]
fn open_private_append(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}
