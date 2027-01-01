// [LAYER: INFRASTRUCTURE]
//! Cold-segment discovery, O(1) rotation, and oldest-first quota pruning for segmented
//! telemetry JSONL streams (`<stream>.seg.<seq>.jsonl`).

use crate::infrastructure::vault_io::{
    read_jsonl_records_bounded, reject_symlink, DEFAULT_MAX_READ_BYTES, MAX_RECORDS_PER_READ,
};
use crate::infrastructure::vault_streaming::stream_filter_jsonl;
use serde::de::DeserializeOwned;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static SEG_ROTATE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Returns sorted `(seq, path, byte_len)` of all non-symlink rotated cold segments for `stream_name`.
pub(crate) fn list_cold_segments(root_dir: &Path, stream_name: &str) -> Vec<(u64, PathBuf, u64)> {
    let stem = stream_name.strip_suffix(".jsonl").unwrap_or(stream_name);
    let prefix = format!("{stem}.seg.");
    let Ok(rd) = fs::read_dir(root_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if reject_symlink(&path).is_err() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(rest) = fname
            .strip_prefix(&prefix)
            .and_then(|s| s.strip_suffix(".jsonl"))
        {
            if let Ok(seq) = rest.parse::<u64>() {
                let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                out.push((seq, path, len));
            }
        }
    }
    out.sort_by_key(|(seq, _, _)| *seq);
    out
}

/// Rotates an active JSONL stream into an immutable cold segment via O(1) `rename`,
/// then prunes oldest cold segments exceeding `max_cold_segments`. Returns `(rotated, pruned_count, bytes_reclaimed)`.
pub(crate) fn rotate_and_prune_segments(
    active_path: &Path,
    max_segment_bytes: u64,
    max_cold_segments: usize,
) -> Result<(bool, usize, u64), String> {
    let cur_len = fs::metadata(active_path).map(|m| m.len()).unwrap_or(0);
    if cur_len < max_segment_bytes.max(4096) {
        return Ok((false, 0, 0));
    }
    let Some(root_dir) = active_path.parent() else {
        return Ok((false, 0, 0));
    };
    let Some(stream_name) = active_path.file_name().and_then(|n| n.to_str()) else {
        return Ok((false, 0, 0));
    };
    let stem = stream_name.strip_suffix(".jsonl").unwrap_or(stream_name);
    let existing = list_cold_segments(root_dir, stream_name);
    let next_seq = existing
        .last()
        .map(|(s, _, _)| s.saturating_add(1))
        .unwrap_or_else(|| SEG_ROTATE_SEQ.fetch_add(1, Ordering::Relaxed));
    let cold_path = root_dir.join(format!("{stem}.seg.{next_seq:08}.jsonl"));
    fs::rename(active_path, &cold_path)
        .map_err(|e| format!("failed to rotate telemetry segment: {e}"))?;

    let mut pruned = 0usize;
    let mut reclaimed = 0u64;
    let all_cold = list_cold_segments(root_dir, stream_name);
    if all_cold.len() > max_cold_segments {
        let to_drop = all_cold.len() - max_cold_segments;
        for (_, p, len) in all_cold.into_iter().take(to_drop) {
            if fs::remove_file(&p).is_ok() {
                pruned += 1;
                reclaimed = reclaimed.saturating_add(len);
            }
        }
    }
    Ok((true, pruned, reclaimed))
}

/// Computes total disk usage (bytes) of all JSONL active & cold segments under `root_dir`.
pub(crate) fn total_vault_jsonl_bytes(root_dir: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(root_dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        let is_jsonl = p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jsonl"));
        if is_jsonl {
            total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
        }
    }
    total
}

/// Reads records chronologically across all rotated cold segments + active stream, strictly bounded.
pub(crate) fn read_segmented_jsonl<T: DeserializeOwned>(
    root_dir: &Path,
    stream_name: &str,
) -> Result<Vec<T>, String> {
    let mut out = Vec::new();
    for (_, seg_path, _) in list_cold_segments(root_dir, stream_name) {
        let rem = MAX_RECORDS_PER_READ.saturating_sub(out.len());
        if rem == 0 {
            break;
        }
        let mut part: Vec<T> = read_jsonl_records_bounded(&seg_path, DEFAULT_MAX_READ_BYTES, rem)?;
        out.append(&mut part);
    }
    let rem = MAX_RECORDS_PER_READ.saturating_sub(out.len());
    if rem > 0 {
        let mut active: Vec<T> =
            read_jsonl_records_bounded(&root_dir.join(stream_name), DEFAULT_MAX_READ_BYTES, rem)?;
        out.append(&mut active);
    }
    Ok(out)
}

/// Purges matching records across BOTH active stream AND all rotated cold segments (GDPR completeness).
pub(crate) fn purge_segmented_jsonl<F>(
    root_dir: &Path,
    stream_name: &str,
    pred: &F,
) -> Result<usize, String>
where
    F: Fn(&serde_json::Value) -> bool,
{
    let mut removed = purge_single_jsonl(&root_dir.join(stream_name), pred)?;
    for (_, seg_path, _) in list_cold_segments(root_dir, stream_name) {
        removed = removed.saturating_add(purge_single_jsonl(&seg_path, pred)?);
    }
    Ok(removed)
}

fn purge_single_jsonl<F>(path: &Path, pred: &F) -> Result<usize, String>
where
    F: Fn(&serde_json::Value) -> bool,
{
    let stats = stream_filter_jsonl(path, DEFAULT_MAX_READ_BYTES, |line| {
        !serde_json::from_str::<serde_json::Value>(line)
            .ok()
            .is_some_and(|v| pred(&v))
    })?;
    Ok(stats.removed_lines)
}
