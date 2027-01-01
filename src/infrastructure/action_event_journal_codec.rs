// [LAYER: INFRASTRUCTURE]
//! Binary `HOEJ` IEEE-802.3 CRC32 frame encoder, non-destructive offline auditor, and crash-safe
//! torn-tail recovery codec for [`crate::infrastructure::action_event_journal::FileActionEventJournal`].

use crate::domain::types::journal_types::{ActionEventRecord, JournalAuditReport, JournalRecoveryReport};
use crate::infrastructure::confined_fs_openat::open_regular_file_confined_nofollow;
use crate::plumbing::crc32::crc32_two;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub(crate) const FRAME_MAGIC: [u8; 4] = *b"HOEJ";
pub(crate) const FORMAT_VERSION: u8 = 1;
pub(crate) const RECORD_KIND_EVENT: u8 = 1;
pub(crate) const RECORD_KIND_FINALIZED: u8 = 2;
pub(crate) const SCHEMA_VERSION: u16 = 1;
pub(crate) const HEADER_LEN: usize = 16;
pub(crate) const MAX_FRAME_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const MAX_RAM_EVENTS_PER_STREAM: usize = 4_096;
pub(crate) const MAX_RAM_SEQ_HASHES: usize = 16_384;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct FinalizedMarker {
    pub(crate) stream_id: String,
}

#[derive(Default)]
pub(crate) struct ReplayState {
    pub(crate) streams: HashMap<String, VecDeque<ActionEventRecord>>,
    pub(crate) seq_hashes: HashMap<(String, u64), [u8; 32]>,
    pub(crate) seq_hash_order: VecDeque<(String, u64)>,
    pub(crate) finalized: HashSet<String>,
    pub(crate) ram_evicted_events: u64,
    pub(crate) highest_seq: u64,
    pub(crate) recovery: JournalRecoveryReport,
}

#[inline]
pub(crate) fn sha256_raw_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().into()
}

/// Reads `len` bytes from `file` into a reusable `scratch` slab without zero-initializing
/// or allocating a new `Vec` per frame (REAP Pattern 2 zero-`memset` slab discipline).
pub(crate) fn read_bounded_into_slab(
    file: &mut File,
    len: usize,
    cap: usize,
    label: &str,
    scratch: &mut Vec<u8>,
) -> Result<(), String> {
    if len > cap {
        return Err(format!("{label} length {len} exceeds cap {cap}"));
    }
    scratch.clear();
    if scratch.capacity() < len {
        scratch
            .try_reserve_exact(len - scratch.len())
            .map_err(|e| format!("{label} allocation failed ({len}B): {e}"))?;
    }
    let mut chunk = [0u8; 4096];
    let mut remaining = len;
    while remaining > 0 {
        let want = remaining.min(chunk.len());
        file.read_exact(&mut chunk[..want])
            .map_err(|e| format!("{label} read failed: {e}"))?;
        scratch.extend_from_slice(&chunk[..want]);
        remaining -= want;
    }
    Ok(())
}

pub(crate) fn encode_frame(record_kind: u8, payload: &[u8]) -> Result<Vec<u8>, String> {
    if payload.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(format!(
            "journal payload {} bytes exceeds max {MAX_FRAME_PAYLOAD_BYTES}",
            payload.len()
        ));
    }
    let mut hdr = [0u8; HEADER_LEN];
    hdr[0..4].copy_from_slice(&FRAME_MAGIC);
    hdr[4] = FORMAT_VERSION;
    hdr[5] = record_kind;
    hdr[6..8].copy_from_slice(&SCHEMA_VERSION.to_le_bytes());
    hdr[8..12].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    let crc = crc32_two(&hdr[0..12], payload);
    hdr[12..16].copy_from_slice(&crc.to_le_bytes());
    let mut frame = Vec::with_capacity(HEADER_LEN + payload.len());
    frame.extend_from_slice(&hdr);
    frame.extend_from_slice(payload);
    Ok(frame)
}

/// Opens a WAL file once strictly via kernel `openat(O_DIRECTORY|O_NOFOLLOW)` from `/`,
/// rejecting dangling/trailing-slash/ancestor symlinks and FIFOs, and clearing `O_NONBLOCK`.
pub(crate) fn open_wal_regular_nofollow(
    path: &Path,
    write: bool,
    create: bool,
    context: &str,
) -> Result<Option<File>, String> {
    open_regular_file_confined_nofollow(path, write, create)
        .map_err(|e| format!("{context}: {e}"))
}

/// Non-destructively audits `path` for valid frames, corrupt offsets, and torn trailing bytes.
/// Opens directly via kernel-confined `openat` (never calling `Path::exists()`) so dangling,
/// trailing-slash, and ancestor symlinks as well as FIFOs fail closed.
pub(crate) fn audit_wal_file(path: &Path) -> Result<JournalAuditReport, String> {
    let mut report = JournalAuditReport::default();
    let Some(mut file) = open_wal_regular_nofollow(path, false, false, "open journal audit")? else {
        return Ok(report);
    };
    let file_len = file
        .metadata()
        .map_err(|e| format!("stat journal audit: {e}"))?
        .len();
    let mut offset = 0u64;
    let mut hdr = [0u8; HEADER_LEN];
    let mut payload_slab = Vec::with_capacity(4096);
    while offset < file_len {
        let remaining = file_len - offset;
        if remaining < HEADER_LEN as u64 || file.read_exact(&mut hdr).is_err() {
            report.torn_tail_bytes = remaining;
            break;
        }
        if hdr[0..4] != FRAME_MAGIC || hdr[4] != FORMAT_VERSION {
            report.corrupt_frame_offsets.push(offset);
            break;
        }
        let kind = hdr[5];
        let payload_len = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;
        let expected_crc = u32::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15]]);
        if payload_len > MAX_FRAME_PAYLOAD_BYTES {
            report.corrupt_frame_offsets.push(offset);
            break;
        }
        let frame_end = offset
            .saturating_add(HEADER_LEN as u64)
            .saturating_add(payload_len as u64);
        if frame_end > file_len {
            report.torn_tail_bytes = remaining;
            break;
        }
        if read_bounded_into_slab(
            &mut file,
            payload_len,
            MAX_FRAME_PAYLOAD_BYTES,
            "journal audit frame",
            &mut payload_slab,
        )
        .is_err()
        {
            report.torn_tail_bytes = remaining;
            break;
        }
        if crc32_two(&hdr[0..12], &payload_slab) != expected_crc {
            report.corrupt_frame_offsets.push(offset);
        } else if kind == RECORD_KIND_EVENT {
            report.valid_event_frames += 1;
        } else if kind == RECORD_KIND_FINALIZED {
            report.valid_finalized_frames += 1;
        } else {
            report.corrupt_frame_offsets.push(offset);
        }
        offset = frame_end;
    }
    Ok(report)
}

/// Replays valid frames directly from an already-opened confined WAL `file` (single-FD, zero TOCTOU),
/// truncating torn trailing frames and failing closed on mid-file corruption.
pub(crate) fn replay_wal_file(
    file: &mut File,
    fsync_enabled: bool,
    out: &mut ReplayState,
) -> Result<u64, String> {
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("rewind WAL for replay: {e}"))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("stat WAL for replay: {e}"))?
        .len();
    let mut offset = 0u64;
    let mut hdr = [0u8; HEADER_LEN];
    let mut payload_slab = Vec::with_capacity(4096);
    let mut truncate_to: Option<u64> = None;

    while offset < file_len {
        let remaining = file_len - offset;
        if remaining < HEADER_LEN as u64 {
            truncate_to = Some(offset);
            out.recovery.truncated_torn_tail_bytes = remaining;
            break;
        }
        file.read_exact(&mut hdr)
            .map_err(|e| format!("read WAL header at {offset}: {e}"))?;
        if hdr[0..4] != FRAME_MAGIC || hdr[4] != FORMAT_VERSION {
            return Err(format!("corrupt WAL frame magic/version at byte offset {offset}"));
        }
        let kind = hdr[5];
        let payload_len = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;
        let expected_crc = u32::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15]]);
        if payload_len > MAX_FRAME_PAYLOAD_BYTES {
            return Err(format!(
                "corrupt WAL payload length {payload_len} at byte offset {offset}"
            ));
        }
        let frame_end = offset
            .saturating_add(HEADER_LEN as u64)
            .saturating_add(payload_len as u64);
        if frame_end > file_len {
            truncate_to = Some(offset);
            out.recovery.truncated_torn_tail_bytes = remaining;
            break;
        }
        read_bounded_into_slab(
            file,
            payload_len,
            MAX_FRAME_PAYLOAD_BYTES,
            "journal replay frame",
            &mut payload_slab,
        )
        .map_err(|e| format!("WAL read at {offset}: {e}"))?;
        if crc32_two(&hdr[0..12], &payload_slab) != expected_crc {
            return Err(format!("corrupt WAL frame CRC32 mismatch at byte offset {offset}"));
        }
        replay_verified_frame(kind, &payload_slab, offset, out)?;
        offset = frame_end;
    }

    if let Some(valid_len) = truncate_to {
        file.set_len(valid_len)
            .map_err(|e| format!("truncate torn WAL tail to {valid_len}: {e}"))?;
        if fsync_enabled {
            file.sync_all()
                .map_err(|e| format!("sync truncated WAL: {e}"))?;
        }
        return Ok(valid_len);
    }
    Ok(offset)
}

fn replay_verified_frame(
    kind: u8,
    payload: &[u8],
    offset: u64,
    out: &mut ReplayState,
) -> Result<(), String> {
    match kind {
        RECORD_KIND_EVENT => {
            let ev: ActionEventRecord = serde_json::from_slice(payload)
                .map_err(|e| format!("corrupt WAL event JSON at {offset}: {e}"))?;
            let hash = sha256_raw_bytes(payload);
            let key = (ev.stream_id.clone(), ev.seq);
            if let Some(prev) = out.seq_hashes.get(&key) {
                if prev == &hash {
                    out.recovery.replayed_duplicates_ignored += 1;
                    return Ok(());
                }
                return Err(format!(
                    "corrupt WAL conflicting duplicate for ({}, {}) at {offset}",
                    ev.stream_id, ev.seq
                ));
            }
            out.seq_hashes.insert(key.clone(), hash);
            out.seq_hash_order.push_back(key);
            while out.seq_hash_order.len() > MAX_RAM_SEQ_HASHES {
                if let Some(oldest) = out.seq_hash_order.pop_front() {
                    out.seq_hashes.remove(&oldest);
                }
            }
            out.highest_seq = out.highest_seq.max(ev.seq);
            let stream_buf = out.streams.entry(ev.stream_id.clone()).or_default();
            stream_buf.push_back(ev);
            while stream_buf.len() > MAX_RAM_EVENTS_PER_STREAM {
                let _ = stream_buf.pop_front();
                out.ram_evicted_events += 1;
            }
            out.recovery.replayed_events += 1;
            Ok(())
        }
        RECORD_KIND_FINALIZED => {
            let mk: FinalizedMarker = serde_json::from_slice(payload)
                .map_err(|e| format!("corrupt WAL finalized JSON at {offset}: {e}"))?;
            out.finalized.insert(mk.stream_id);
            out.recovery.replayed_finalized_markers += 1;
            Ok(())
        }
        other => Err(format!("unknown WAL record kind {other} at offset {offset}")),
    }
}
