// [LAYER: INFRASTRUCTURE]
//! O(1) batched tamper-evident SHA-256 hash-chained audit ledger (`audit_chain.jsonl` +
//! `audit_anchor.json`). Reads chain head from `audit_anchor.json` in O(1) (zero O(N) full-chain
//! re-scans on every append!), writes batched entries via O(1) `O_APPEND` + 75% FIFO hysteresis,
//! and verifies head truncation, tail deletion, corrupt lines, and mid-chain edits fail-closed.

use crate::domain::audit_prm_types::{AuditChainEntry, AuditChainVerification};
use crate::infrastructure::vault_io::{
    append_raw_jsonl_fifo, read_jsonl_records, read_jsonl_records_strict, write_atomic_0600,
};
use crate::plumbing::crypto_hash::sha256_hex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuditChainAnchor {
    first_seq: u64,
    anchor_prev_hash: String,
    head_seq: u64,
    head_hash: String,
}

/// Appends a single SHA-256 hash-chained entry in O(1) and updates `audit_anchor.json`.
pub(crate) fn append_audit_chain_entry(
    chain_path: &Path,
    event_kind: &str,
    payload_sha256: &str,
    timestamp_ms: u64,
    max_bytes: u64,
) -> Result<AuditChainEntry, String> {
    let items = [(event_kind, payload_sha256, timestamp_ms)];
    let mut entries = append_audit_chain_batch(chain_path, &items, max_bytes)?;
    entries
        .pop()
        .ok_or_else(|| "audit batch unexpectedly empty".to_string())
}

/// Appends `1..=K` chained audit entries in ONE coalesced O(1) write + ONE anchor update!
pub(crate) fn append_audit_chain_batch(
    chain_path: &Path,
    events: &[(&str, &str, u64)],
    max_bytes: u64,
) -> Result<Vec<AuditChainEntry>, String> {
    if events.is_empty() {
        return Ok(Vec::new());
    }
    let anchor_opt = load_anchor(&anchor_path_for(chain_path));
    let (mut first_seq, mut anchor_prev_hash, mut next_seq, mut prev_hash) = match anchor_opt {
        Some(a) if chain_path.exists() => (
            a.first_seq,
            a.anchor_prev_hash,
            a.head_seq.saturating_add(1),
            a.head_hash,
        ),
        _ => {
            let existing: Vec<AuditChainEntry> = read_jsonl_records(chain_path)?;
            match (existing.first(), existing.last()) {
                (Some(f), Some(l)) => (
                    f.seq,
                    f.prev_hash.clone(),
                    l.seq.saturating_add(1),
                    l.entry_hash.clone(),
                ),
                _ => (1, GENESIS_HASH.to_string(), 1, GENESIS_HASH.to_string()),
            }
        }
    };

    let mut out_entries = Vec::with_capacity(events.len());
    let mut batch_buf = String::with_capacity(events.len() * 220);
    for &(event_kind, payload_sha256, ts) in events {
        let entry_hash = compute_entry_hash(next_seq, ts, event_kind, payload_sha256, &prev_hash);
        let entry = AuditChainEntry {
            seq: next_seq,
            timestamp_ms: ts,
            event_kind: event_kind.to_string(),
            payload_sha256: payload_sha256.to_string(),
            prev_hash: prev_hash.clone(),
            entry_hash: entry_hash.clone(),
        };
        let line = serde_json::to_string(&entry)
            .map_err(|e| format!("failed to serialize audit entry: {e}"))?;
        batch_buf.push_str(&line);
        batch_buf.push('\n');
        prev_hash = entry_hash;
        next_seq = next_seq.saturating_add(1);
        out_entries.push(entry);
    }

    let before_len = fs::metadata(chain_path).map(|m| m.len()).unwrap_or(0);
    let did_overflow = before_len.saturating_add(batch_buf.len() as u64) > max_bytes;
    append_raw_jsonl_fifo(chain_path, batch_buf.as_bytes(), max_bytes)?;

    // Only re-read retained head/tail if FIFO compaction trimmed the oldest entries;
    // in the O(1) common path, update `audit_anchor.json` directly from RAM with ZERO disk reads!
    if did_overflow {
        let retained: Vec<AuditChainEntry> = read_jsonl_records(chain_path)?;
        if let (Some(f), Some(l)) = (retained.first(), retained.last()) {
            first_seq = f.seq;
            anchor_prev_hash = f.prev_hash.clone();
            prev_hash = l.entry_hash.clone();
            next_seq = l.seq.saturating_add(1);
        }
    }
    let anchor = AuditChainAnchor {
        first_seq,
        anchor_prev_hash,
        head_seq: next_seq.saturating_sub(1),
        head_hash: prev_hash,
    };
    let bytes = serde_json::to_vec_pretty(&anchor)
        .map_err(|e| format!("failed to serialize audit anchor: {e}"))?;
    write_atomic_0600(&anchor_path_for(chain_path), &bytes)?;
    Ok(out_entries)
}

/// Cryptographically verifies every link, corrupt-line absence, AND head/tail anchor invariants.
pub(crate) fn verify_audit_chain_file(chain_path: &Path) -> Result<AuditChainVerification, String> {
    let entries: Vec<AuditChainEntry> = match read_jsonl_records_strict(chain_path) {
        Ok(list) => list,
        Err((bad_line, _)) => {
            return Ok(AuditChainVerification {
                intact: false,
                entries_verified: bad_line.saturating_sub(1),
                first_broken_seq: Some(bad_line as u64),
                head_hash: GENESIS_HASH.to_string(),
            });
        }
    };
    let anchor = load_anchor(&anchor_path_for(chain_path));

    if entries.is_empty() {
        if let Some(a) = anchor {
            return Ok(AuditChainVerification {
                intact: false,
                entries_verified: 0,
                first_broken_seq: Some(a.first_seq),
                head_hash: GENESIS_HASH.to_string(),
            });
        }
        return Ok(AuditChainVerification {
            intact: true,
            entries_verified: 0,
            first_broken_seq: None,
            head_hash: GENESIS_HASH.to_string(),
        });
    }

    let (expected_first_seq, mut expected_prev) = match &anchor {
        Some(a) => (a.first_seq, a.anchor_prev_hash.clone()),
        None => (1, GENESIS_HASH.to_string()),
    };

    if entries[0].seq != expected_first_seq || entries[0].prev_hash != expected_prev {
        return Ok(AuditChainVerification {
            intact: false,
            entries_verified: 0,
            first_broken_seq: Some(entries[0].seq),
            head_hash: GENESIS_HASH.to_string(),
        });
    }

    let mut head_hash = GENESIS_HASH.to_string();
    let mut prev_seq = expected_first_seq.saturating_sub(1);
    for (idx, entry) in entries.iter().enumerate() {
        let seq_ok = entry.seq == prev_seq.saturating_add(1);
        let recomputed = compute_entry_hash(
            entry.seq,
            entry.timestamp_ms,
            &entry.event_kind,
            &entry.payload_sha256,
            &entry.prev_hash,
        );
        if !seq_ok || entry.prev_hash != expected_prev || recomputed != entry.entry_hash {
            return Ok(AuditChainVerification {
                intact: false,
                entries_verified: idx,
                first_broken_seq: Some(entry.seq),
                head_hash,
            });
        }
        expected_prev = entry.entry_hash.clone();
        head_hash = entry.entry_hash.clone();
        prev_seq = entry.seq;
    }

    if let Some(a) = anchor {
        if prev_seq != a.head_seq || head_hash != a.head_hash {
            return Ok(AuditChainVerification {
                intact: false,
                entries_verified: entries.len(),
                first_broken_seq: Some(a.head_seq),
                head_hash,
            });
        }
    }

    Ok(AuditChainVerification {
        intact: true,
        entries_verified: entries.len(),
        first_broken_seq: None,
        head_hash,
    })
}

fn anchor_path_for(chain_path: &Path) -> std::path::PathBuf {
    chain_path.with_file_name("audit_anchor.json")
}

fn load_anchor(path: &Path) -> Option<AuditChainAnchor> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<AuditChainAnchor>(&s).ok())
}

fn compute_entry_hash(
    seq: u64,
    timestamp_ms: u64,
    event_kind: &str,
    payload_sha256: &str,
    prev_hash: &str,
) -> String {
    let preimage = format!("heav3ns.audit.v1:{seq}:{timestamp_ms}:{event_kind}:{payload_sha256}:{prev_hash}");
    sha256_hex(preimage.as_bytes())
}
