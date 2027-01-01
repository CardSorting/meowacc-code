// [LAYER: INFRASTRUCTURE]
//! Stream TTL compaction, orphan `.tmp.*` reaping, and cold-segment expiration helpers
//! used by [`crate::infrastructure::storage_sweeper::TelemetryStorageSweeper`].

use crate::domain::storage_policy_types::StorageRetentionPolicy;
use crate::domain::storage_report_types::StorageSweepReport;
use crate::infrastructure::vault_io::{read_text_bounded, reject_symlink};
use crate::infrastructure::vault_streaming::stream_filter_jsonl;
use crate::plumbing::io_loop_guard::IoCycleGuard;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn reap_orphan_tmp_files(
    root_dir: &Path,
    now_ms: u64,
    orphan_ttl_ms: u64,
    report: &mut StorageSweepReport,
) {
    let Ok(rd) = fs::read_dir(root_dir) else {
        return;
    };
    let wall_now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(now_ms);
    let ref_now = now_ms.max(wall_now_ms);

    for entry in rd.flatten() {
        let p = entry.path();
        let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !fname.contains(".tmp.") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        if orphan_ttl_ms == 0 || ref_now.saturating_sub(mtime_ms) >= orphan_ttl_ms {
            let len = meta.len();
            if fs::remove_file(&p).is_ok() {
                report.orphan_tmps_removed = report.orphan_tmps_removed.saturating_add(1);
                report.bytes_reclaimed = report.bytes_reclaimed.saturating_add(len);
            }
        }
    }
}

/// O(1)-RAM streaming TTL, stale-epoch, and oldest-first FIFO stream compactor!
pub(crate) fn compact_stream_file(
    path: &Path,
    now_ms: u64,
    ttl_ms: u64,
    policy: &StorageRetentionPolicy,
    guard: &mut IoCycleGuard,
    report: &mut StorageSweepReport,
) -> Result<(), String> {
    if reject_symlink(path).is_err() {
        return Ok(());
    }
    let max_read = policy.max_sweep_read_bytes.max(1024 * 1024);
    let mut expired = 0usize;
    let mut stale_ep = 0usize;

    let st = stream_filter_jsonl(path, max_read, |line| {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return false;
        };
        if policy.min_retained_epoch_id.is_some_and(|min_ep| {
            v.get("privacyEpochId")
                .and_then(Value::as_u64)
                .is_some_and(|ep| ep < min_ep)
        }) {
            stale_ep += 1;
            return false;
        }
        if is_record_expired(&v, now_ms, ttl_ms) {
            expired += 1;
            return false;
        }
        true
    })?;

    report.expired_records_evicted += expired;
    report.stale_epoch_records_evicted += stale_ep;
    if st.modified {
        let _ = guard.try_record_write(st.kept_bytes, st.orig_bytes.max(1));
        report.streams_compacted += 1;
        report.bytes_reclaimed = report
            .bytes_reclaimed
            .saturating_add(st.orig_bytes.saturating_sub(st.kept_bytes));
    }

    // Second streaming pass ONLY if the retained stream STILL exceeds `max_stream_bytes` (oldest-first FIFO).
    let cur_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if cur_len > policy.max_stream_bytes && !guard.is_tripped() {
        let mut to_drop = cur_len.saturating_sub((policy.max_stream_bytes * 3) / 4);
        let fifo_st = stream_filter_jsonl(path, max_read, |line| {
            let b = (line.len() + 1) as u64;
            if to_drop > 0 {
                to_drop = to_drop.saturating_sub(b);
                false
            } else {
                true
            }
        })?;
        if fifo_st.modified {
            let _ = guard.try_record_write(fifo_st.kept_bytes, cur_len.max(1));
            report.fifo_records_evicted += fifo_st.removed_lines;
            report.bytes_reclaimed = report
                .bytes_reclaimed
                .saturating_add(fifo_st.orig_bytes.saturating_sub(fifo_st.kept_bytes));
        }
    }
    Ok(())
}

pub(crate) fn is_segment_fully_expired(
    path: &Path,
    now_ms: u64,
    ttl_ms: u64,
    min_epoch: Option<u64>,
) -> bool {
    let Ok(raw) = read_text_bounded(path, 8 * 1024 * 1024) else {
        return false;
    };
    let mut saw_record = false;
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        saw_record = true;
        let stale_ep = min_epoch.is_some_and(|m| {
            v.get("privacyEpochId")
                .and_then(Value::as_u64)
                .is_some_and(|e| e < m)
        });
        if !stale_ep && !is_record_expired(&v, now_ms, ttl_ms) {
            return false;
        }
    }
    saw_record
}

fn is_record_expired(v: &Value, now_ms: u64, ttl_ms: u64) -> bool {
    if ttl_ms == 0 {
        return false;
    }
    let rec_ts = v
        .get("coarsenedTimestampMs")
        .or_else(|| v.get("timestampMs"))
        .or_else(|| v.get("erasedAtMs"))
        .and_then(Value::as_u64)
        .or_else(|| {
            v.get("attestations")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|a| a.get("attestedAtMs"))
                .and_then(Value::as_u64)
        });
    rec_ts.is_some_and(|ts| ts > 0 && now_ms.saturating_sub(ts) > ttl_ms)
}
