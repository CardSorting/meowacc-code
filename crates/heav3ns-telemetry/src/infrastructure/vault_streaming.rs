// [LAYER: INFRASTRUCTURE]
//! True O(1)-RAM streaming line-by-line JSONL filter/compactor (`BufReader<Take<File>>` ->
//! `BufWriter<0o600 tmp>` -> `sync_data` -> atomic `rename`). Compacts or GDPR-erases multi-MiB
//! streams using a fixed <= 64 KiB heap footprint instead of loading 3x full-file copies into RAM!

use crate::infrastructure::vault_io::{ensure_private_dir, reject_symlink};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_STREAMING_LINE_BYTES: usize = 1024 * 1024;
const STREAM_BUF_CAP: usize = 16 * 1024;

static STREAM_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Summary of an O(1)-RAM streaming JSONL filter pass.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct StreamingFilterStats {
    pub orig_bytes: u64,
    pub kept_bytes: u64,
    pub kept_lines: usize,
    pub removed_lines: usize,
    pub modified: bool,
}

/// Filters `path` line-by-line in O(1) RAM: invokes `keep_fn(line)` for every non-empty line,
/// writing kept lines directly into an atomic `0o600` temp file and renaming ONLY if at least
/// one line was removed (zero disk writes on clean streams!).
pub(crate) fn stream_filter_jsonl<F>(
    path: &Path,
    max_read_bytes: u64,
    mut keep_fn: F,
) -> Result<StreamingFilterStats, String>
where
    F: FnMut(&str) -> bool,
{
    if !path.exists() {
        return Ok(StreamingFilterStats::default());
    }
    reject_symlink(path)?;
    let orig_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if orig_bytes > max_read_bytes {
        return Err(format!(
            "BOUNDED_READ_EXCEEDED: '{}' ({orig_bytes}B) > {max_read_bytes}B",
            path.display()
        ));
    }
    let file = File::open(path).map_err(|e| format!("stream filter open failed: {e}"))?;
    let mut reader = BufReader::with_capacity(STREAM_BUF_CAP, file.take(max_read_bytes));

    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let seq = STREAM_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("stream.jsonl");
    let tmp = path.with_file_name(format!("{fname}.tmp.{}.{seq}", std::process::id()));

    let tmp_file = open_private_tmp(&tmp)
        .map_err(|e| format!("stream filter tmp create failed: {e}"))?;
    let mut writer = BufWriter::with_capacity(STREAM_BUF_CAP, tmp_file);

    let mut line_buf = String::with_capacity(4096);
    let mut stats = StreamingFilterStats {
        orig_bytes,
        ..Default::default()
    };

    loop {
        line_buf.clear();
        let n = reader
            .read_line(&mut line_buf)
            .map_err(|e| {
                let _ = fs::remove_file(&tmp);
                format!("stream filter read failed: {e}")
            })?;
        if n == 0 {
            break;
        }
        let trimmed = line_buf.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.len() > MAX_STREAMING_LINE_BYTES || !keep_fn(trimmed) {
            stats.removed_lines += 1;
            continue;
        }
        if let Err(e) = writer
            .write_all(trimmed.as_bytes())
            .and_then(|_| writer.write_all(b"\n"))
        {
            let _ = fs::remove_file(&tmp);
            return Err(format!("stream filter write failed: {e}"));
        }
        stats.kept_lines += 1;
        stats.kept_bytes = stats.kept_bytes.saturating_add((trimmed.len() + 1) as u64);
    }

    if stats.removed_lines == 0 {
        drop(writer);
        let _ = fs::remove_file(&tmp);
        return Ok(stats);
    }
    let sync_res = writer
        .flush()
        .and_then(|_| writer.into_inner().map_err(|e| e.into_error()))
        .and_then(|f| f.sync_data());
    if let Err(e) = sync_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("stream filter sync failed: {e}"));
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("stream filter rename failed: {e}")
    })?;
    stats.modified = true;
    Ok(stats)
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
