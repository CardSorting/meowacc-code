// [LAYER: PLUMBING]
//! Sharded binary JSONB (`GLXB` v1 raw / v2 winner-take-all zlib-compressed) framing and
//! deterministic FNV-1a shard partitioning ported & hardened from `dreambees-alpha` (`G119`–`G126`).
//! Pure, stateless leaf codec with strict raw-length & zero-trailing-byte decompression checks.

use crate::plumbing::compression::{
    compress_winner_take_all, decompress_checked_with_budget, DecompressionBudget, ENCODING_ZLIB,
};
use serde::{de::DeserializeOwned, Serialize};

pub const JSONB_SHARD_MAGIC: &[u8; 4] = b"GLXB";
pub const JSONB_SHARD_VERSION_V1: u16 = 1;
pub const JSONB_SHARD_VERSION_V2: u16 = 2;
pub const MAX_JSONB_SHARD_RECORDS: usize = 65_536;
pub const MAX_JSONB_SHARD_RAW_BYTES: usize = 32 * 1024 * 1024;

fn encode_records_body<T: Serialize>(records: &[T]) -> Result<Vec<u8>, String> {
    let count: u32 = records
        .len()
        .try_into()
        .map_err(|_| "JSONB_SHARD_COUNT_OVERFLOW".to_string())?;
    let mut body = Vec::with_capacity(4 + records.len().saturating_mul(256));
    body.extend_from_slice(&count.to_le_bytes());
    for rec in records {
        let payload = serde_json::to_vec(rec)
            .map_err(|e| format!("JSONB_SHARD_SERIALIZE_FAILED: {e}"))?;
        let len: u32 = payload
            .len()
            .try_into()
            .map_err(|_| "JSONB_RECORD_SIZE_OVERFLOW".to_string())?;
        body.extend_from_slice(&len.to_le_bytes());
        body.extend_from_slice(&payload);
    }
    Ok(body)
}

fn decode_records_body<T: DeserializeOwned>(body: &[u8]) -> Result<Vec<T>, String> {
    if body.len() < 4 {
        return Err("JSONB_SHARD_SHORT_BODY: too short for record count".to_string());
    }
    let count = u32::from_le_bytes([body[0], body[1], body[2], body[3]]) as usize;
    if count > MAX_JSONB_SHARD_RECORDS {
        return Err(format!(
            "JSONB_SHARD_TOO_MANY_RECORDS: {count} exceeds cap {MAX_JSONB_SHARD_RECORDS}"
        ));
    }
    let mut out = Vec::with_capacity(count.min(1024));
    let mut pos = 4usize;
    for idx in 0..count {
        if pos + 4 > body.len() {
            return Err(format!("JSONB_SHARD_TRUNCATED_LEN at record {idx}"));
        }
        let len =
            u32::from_le_bytes([body[pos], body[pos + 1], body[pos + 2], body[pos + 3]]) as usize;
        pos += 4;
        if pos + len > body.len() {
            return Err(format!("JSONB_SHARD_TRUNCATED_PAYLOAD at record {idx}"));
        }
        let rec: T = serde_json::from_slice(&body[pos..pos + len])
            .map_err(|e| format!("JSONB_SHARD_DECODE_RECORD_FAILED at {idx}: {e}"))?;
        out.push(rec);
        pos += len;
    }
    if pos != body.len() {
        return Err("JSONB_SHARD_TRAILING_BYTES: unexpected trailing bytes in shard body".to_string());
    }
    Ok(out)
}

/// Encodes `records` into a `GLXB` v2 winner-take-all zlib-compressed JSONB shard (`dreambees-alpha`).
/// Returns `(encoded_bytes, raw_body_bytes, is_compressed)`.
pub fn encode_compressed_jsonb_shard<T: Serialize>(
    records: &[T],
) -> Result<(Vec<u8>, usize, bool), String> {
    let raw_body = encode_records_body(records)?;
    if raw_body.len() > MAX_JSONB_SHARD_RAW_BYTES {
        return Err(format!(
            "JSONB_SHARD_RAW_TOO_LARGE: {} > {}",
            raw_body.len(),
            MAX_JSONB_SHARD_RAW_BYTES
        ));
    }
    let raw_len: u32 = raw_body
        .len()
        .try_into()
        .map_err(|_| "JSONB_SHARD_RAW_OVERFLOW".to_string())?;
    let (encoding, payload) = compress_winner_take_all(&raw_body)?;
    let mut out = Vec::with_capacity(11 + payload.len());
    out.extend_from_slice(JSONB_SHARD_MAGIC);
    out.extend_from_slice(&JSONB_SHARD_VERSION_V2.to_le_bytes());
    out.push(encoding);
    out.extend_from_slice(&raw_len.to_le_bytes());
    out.extend_from_slice(&payload);
    Ok((out, raw_body.len(), encoding == ENCODING_ZLIB))
}

/// Encodes `records` into an uncompressed `GLXB` v1 JSONB shard (used under DR safe-mode fallback).
pub fn encode_raw_jsonb_shard<T: Serialize>(records: &[T]) -> Result<(Vec<u8>, usize, bool), String> {
    let body = encode_records_body(records)?;
    let mut buf = Vec::with_capacity(6 + body.len());
    buf.extend_from_slice(JSONB_SHARD_MAGIC);
    buf.extend_from_slice(&JSONB_SHARD_VERSION_V1.to_le_bytes());
    buf.extend_from_slice(&body);
    Ok((buf, body.len(), false))
}

/// Decodes either a `GLXB` v1 (raw) or `GLXB` v2 (winner-take-all zlib) JSONB shard with
/// bounded decompression budget to prevent zip-bomb expansion.
pub fn decode_jsonb_shard<T: DeserializeOwned>(bytes: &[u8]) -> Result<Vec<T>, String> {
    if bytes.len() < 10 {
        return Err("JSONB_SHARD_SHORT_HEADER".to_string());
    }
    if &bytes[0..4] != JSONB_SHARD_MAGIC {
        return Err("JSONB_SHARD_BAD_MAGIC".to_string());
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    match version {
        JSONB_SHARD_VERSION_V1 => decode_records_body(&bytes[6..]),
        JSONB_SHARD_VERSION_V2 => {
            if bytes.len() < 11 {
                return Err("JSONB_SHARD_V2_SHORT_HEADER".to_string());
            }
            let encoding = bytes[6];
            let raw_len = u32::from_le_bytes([bytes[7], bytes[8], bytes[9], bytes[10]]) as usize;
            if raw_len > MAX_JSONB_SHARD_RAW_BYTES {
                return Err(format!(
                    "JSONB_SHARD_BOMB_REJECTED: raw_len {raw_len} exceeds {MAX_JSONB_SHARD_RAW_BYTES}"
                ));
            }
            let budget = DecompressionBudget {
                max_uncompressed_bytes: MAX_JSONB_SHARD_RAW_BYTES,
                max_expansion_ratio: 64,
            };
            let raw_body =
                decompress_checked_with_budget(encoding, raw_len, &bytes[11..], budget)?;
            decode_records_body(&raw_body)
        }
        other => Err(format!("JSONB_SHARD_UNSUPPORTED_VERSION: {other}")),
    }
}

/// Deterministic 64-bit FNV-1a shard assignment matching `dreambees-alpha::shard_index_for_id`.
pub fn shard_index_for_batch_id(batch_id: &str, num_shards: usize) -> usize {
    let shards = num_shards.max(1);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in batch_id.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    (hash as usize) % shards
}
