// [LAYER: INFRASTRUCTURE]
//! Sharded GLXB v2 offline spool, cross-process `flock(2)` coordination, durable atomic writes,
//! and deterministic richness-preserving event deduplication for `TelemetryShipper`.

use crate::domain::interfaces::{
    decode_jsonb_shard, encode_compressed_jsonb_shard, shard_index_for_id,
    TelemetryShardDescriptor, TelemetryShardManifest,
};
use crate::plumbing::hash_and_math::{now_ms, sha256_hex};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const OFFLINE_SHARD_COUNT: usize = 8;
const MAX_SHARD_DIR_BYTES: u64 = 4 * 1024 * 1024;

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(unix)]
mod unix_flock {
    use std::fs::File;
    use std::os::fd::AsRawFd;

    const LOCK_EX: std::os::raw::c_int = 2;
    const LOCK_UN: std::os::raw::c_int = 8;

    extern "C" {
        fn flock(fd: std::os::raw::c_int, operation: std::os::raw::c_int) -> std::os::raw::c_int;
    }

    pub(super) struct SpoolFileLock {
        file: File,
    }

    impl SpoolFileLock {
        pub(super) fn acquire(lock_path: &std::path::Path) -> Option<Self> {
            let file = std::fs::OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .open(lock_path)
                .ok()?;
            let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX) };
            (rc == 0).then_some(Self { file })
        }
    }

    impl Drop for SpoolFileLock {
        fn drop(&mut self) {
            unsafe {
                let _ = flock(self.file.as_raw_fd(), LOCK_UN);
            }
        }
    }
}

#[cfg(not(unix))]
mod unix_flock {
    pub(super) struct SpoolFileLock;
    impl SpoolFileLock {
        pub(super) fn acquire(_lock_path: &std::path::Path) -> Option<Self> {
            Some(Self)
        }
    }
}

fn acquire_spool_lock(dir: &Path) -> Option<unix_flock::SpoolFileLock> {
    let _ = fs::create_dir_all(dir);
    unix_flock::SpoolFileLock::acquire(&dir.join(".telemetry_shards.lock"))
}

fn write_atomic_durable(path: &Path, bytes: &[u8]) -> bool {
    let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("shard.jsonb");
    let tmp = path.with_file_name(format!("{file_name}.tmp.{pid}.{seq}"));
    let ok = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&tmp)
        .and_then(|mut f: File| {
            f.write_all(bytes)?;
            f.sync_data()
        })
        .is_ok();
    if !ok {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}

pub(crate) fn event_id_of(v: &Value) -> &str {
    v.get("eventId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("ev-default")
}

fn richness_score(v: &Value) -> usize {
    let tools = v
        .get("dag")
        .and_then(|d| d.get("toolSummaries"))
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    let exec = v.get("execution");
    let has_ttft = usize::from(
        exec.and_then(|e| e.get("ttftMs"))
            .and_then(Value::as_u64)
            .is_some(),
    );
    let has_waterfall = usize::from(
        exec.and_then(|e| e.get("orchestrationMs"))
            .and_then(Value::as_u64)
            .is_some()
            || exec
                .and_then(|e| e.get("dispatchMs"))
                .and_then(Value::as_u64)
                .is_some(),
    );
    let has_provider_credit = usize::from(v.get("providerCredit").is_some_and(Value::is_object));
    let has_diagnostics = usize::from(v.get("diagnostics").is_some_and(|d| {
        d.get("crash").is_some_and(Value::is_object)
            || d.get("errorCodes")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
            || d.get("sessionActiveMs")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                > 0
    }));
    let has_reasoning = usize::from(
        v.get("tokens")
            .and_then(|t| t.get("reasoningTokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
            > 0,
    );
    let has_exact_tokens = usize::from(
        v.get("tokens")
            .and_then(|t| t.get("tokensExact"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    );
    tools * 4
        + has_waterfall * 8
        + has_provider_credit * 8
        + has_diagnostics * 16
        + has_reasoning * 4
        + has_exact_tokens * 2
        + has_ttft
}

fn deduplicate_events(events: Vec<Value>) -> Vec<Value> {
    let mut by_id: BTreeMap<String, Value> = BTreeMap::new();
    for ev in events {
        let id = event_id_of(&ev).to_string();
        match by_id.get(&id) {
            Some(existing) if richness_score(existing) >= richness_score(&ev) => {}
            _ => {
                by_id.insert(id, ev);
            }
        }
    }
    let mut out: Vec<Value> = by_id.into_values().collect();
    out.sort_by_key(|v| v.get("timestampMs").and_then(Value::as_u64).unwrap_or(0));
    out
}

fn peek_sharded_spool_unlocked(spool_path: &Path) -> (Vec<Value>, usize) {
    let mut out = Vec::new();
    let mut quarantined = 0usize;

    if spool_path.is_file() {
        if let Ok(raw) = fs::read_to_string(spool_path) {
            out.extend(
                raw.lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok()),
            );
        }
        return (deduplicate_events(out), quarantined);
    }

    if !spool_path.is_dir() {
        return (out, quarantined);
    }

    let mut expected_hashes: BTreeMap<String, String> = BTreeMap::new();
    let manifest_path = spool_path.join("manifest.jsonb");
    if let Ok(m_bytes) = fs::read(&manifest_path) {
        if let Ok(manifests) = decode_jsonb_shard::<TelemetryShardManifest>(&m_bytes) {
            if let Some(m) = manifests.into_iter().next() {
                for desc in m.shards {
                    expected_hashes.insert(desc.file_name, desc.sha256);
                }
            }
        }
    }

    let Ok(entries) = fs::read_dir(spool_path) else {
        return (out, quarantined);
    };
    let mut shard_files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|ext| ext.to_str()) == Some("jsonb")
                && p.file_name().and_then(|n| n.to_str()) != Some("manifest.jsonb")
        })
        .collect();
    shard_files.sort();

    for path in shard_files {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        match fs::read(&path) {
            Ok(bytes) => {
                if let Some(expected_sha) = expected_hashes.get(&file_name) {
                    if &sha256_hex(&bytes) != expected_sha {
                        let _ = fs::remove_file(&path);
                        quarantined += 1;
                        continue;
                    }
                }
                match decode_jsonb_shard::<Value>(&bytes) {
                    Ok(records) => out.extend(records),
                    Err(_) => {
                        let _ = fs::remove_file(&path);
                        quarantined += 1;
                    }
                }
            }
            Err(_) => {
                quarantined += 1;
            }
        }
    }

    (deduplicate_events(out), quarantined)
}

pub(crate) fn peek_sharded_spool(spool_path: &Path) -> (Vec<Value>, usize) {
    let _lock = spool_path.is_dir().then(|| acquire_spool_lock(spool_path));
    peek_sharded_spool_unlocked(spool_path)
}

fn write_sharded_spool_unlocked(dir: &Path, events: &[Value]) -> usize {
    if events.is_empty() || fs::create_dir_all(dir).is_err() {
        return 0;
    }

    let (mut existing, _) = peek_sharded_spool_unlocked(dir);
    let before_len = existing.len();
    existing.extend(events.iter().cloned());
    let mut merged = deduplicate_events(existing);
    let newly_added = merged.len().saturating_sub(before_len);

    // Deterministic oldest-first ring eviction (never cliff-wipes the newest telemetry!).
    let current_bytes: u64 = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok().map(|m| m.len()))
        .sum();
    if current_bytes >= MAX_SHARD_DIR_BYTES && merged.len() > 1 {
        let drop_count = (merged.len() / 4).max(1).min(merged.len() - 1);
        merged.drain(0..drop_count);
    }

    let mut buckets: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    for ev in merged {
        let sid = shard_index_for_id(event_id_of(&ev), OFFLINE_SHARD_COUNT);
        buckets.entry(sid).or_default().push(ev);
    }

    let mut descriptors = Vec::with_capacity(buckets.len());
    let mut total_records = 0usize;
    let mut total_bytes = 0usize;
    let mut total_raw_bytes = 0usize;

    for (sid, recs) in buckets {
        let file_name = format!("shard_{sid:04}.jsonb");
        let path = dir.join(&file_name);
        if let Ok((encoded, raw_byte_size, compressed)) = encode_compressed_jsonb_shard(&recs) {
            if write_atomic_durable(&path, &encoded) {
                let byte_size = encoded.len();
                total_records += recs.len();
                total_bytes += byte_size;
                total_raw_bytes += raw_byte_size;
                descriptors.push(TelemetryShardDescriptor {
                    shard_id: sid,
                    file_name,
                    record_count: recs.len(),
                    byte_size,
                    raw_byte_size,
                    compressed,
                    sha256: sha256_hex(&encoded),
                });
            }
        }
    }

    if !descriptors.is_empty() {
        let manifest = TelemetryShardManifest {
            schema_version: 2,
            shard_count: OFFLINE_SHARD_COUNT,
            total_records,
            total_bytes,
            total_raw_bytes,
            created_at_ms: now_ms(),
            shards: descriptors,
        };
        if let Ok((encoded, _, _)) = encode_compressed_jsonb_shard(&[manifest]) {
            let _ = write_atomic_durable(&dir.join("manifest.jsonb"), &encoded);
        }
    }
    newly_added
}

pub(crate) fn write_sharded_spool(spool_dir: &Path, events: &[Value]) -> usize {
    if events.is_empty() {
        return 0;
    }
    let dir = if spool_dir.extension().and_then(|e| e.to_str()) == Some("jsonl") {
        spool_dir
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("telemetry_shards")
    } else {
        spool_dir.to_path_buf()
    };
    let _lock = acquire_spool_lock(&dir);
    write_sharded_spool_unlocked(&dir, events)
}

pub(crate) fn remove_acked_from_spool(spool_path: &Path, acked: &HashSet<String>) {
    if acked.is_empty() {
        return;
    }
    if spool_path.is_file() {
        if let Ok(raw) = fs::read_to_string(spool_path) {
            let kept: Vec<&str> = raw
                .lines()
                .filter(|line| {
                    serde_json::from_str::<Value>(line)
                        .ok()
                        .is_none_or(|v| !acked.contains(event_id_of(&v)))
                })
                .collect();
            if kept.is_empty() {
                let _ = fs::remove_file(spool_path);
            } else {
                let mut body = kept.join("\n");
                body.push('\n');
                let _ = write_atomic_durable(spool_path, body.as_bytes());
            }
        }
        return;
    }
    if !spool_path.is_dir() {
        return;
    }
    let _lock = acquire_spool_lock(spool_path);
    let (all, _) = peek_sharded_spool_unlocked(spool_path);
    let remaining: Vec<Value> = all
        .into_iter()
        .filter(|ev| !acked.contains(event_id_of(ev)))
        .collect();

    if let Ok(entries) = fs::read_dir(spool_path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("jsonb") {
                let _ = fs::remove_file(&p);
            }
        }
    }
    if !remaining.is_empty() {
        let _ = write_sharded_spool_unlocked(spool_path, &remaining);
    }
}

/// Persists privacy-safe metadata for permanently rejected (HTTP 413/422) poison-pill events
/// into a bounded `quarantine.jsonl` dead-letter file (never drops diagnostic context silently).
pub(crate) fn quarantine_poison_events(spool_dir: &Path, events: &[Value], reason: &str) {
    if events.is_empty() || fs::create_dir_all(spool_dir).is_err() {
        return;
    }
    let _lock = acquire_spool_lock(spool_dir);
    let q_path = spool_dir.join("quarantine.jsonl");
    let mut lines: Vec<String> = fs::read_to_string(&q_path)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(ToString::to_string)
        .collect();
    for ev in events {
        let entry = serde_json::json!({
            "eventId": event_id_of(ev),
            "quarantinedAtMs": now_ms(),
            "reason": reason,
            "schema": ev.get("schema").and_then(Value::as_str).unwrap_or("unknown"),
        });
        if let Ok(line) = serde_json::to_string(&entry) {
            lines.push(line);
        }
    }
    if lines.len() > 256 {
        let drop_n = lines.len() - 256;
        lines.drain(0..drop_n);
    }
    let mut body = lines.join("\n");
    body.push('\n');
    let _ = write_atomic_durable(&q_path, body.as_bytes());
}
