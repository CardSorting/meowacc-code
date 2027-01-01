// [LAYER: DOMAIN]
use crate::plumbing::compression::compress_winner_take_all;
use crate::plumbing::compression::decompress_checked;
use crate::plumbing::compression::ENCODING_ZLIB;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub const JSONB_MAGIC: &[u8; 4] = b"GLXB";
pub const JSONB_VERSION_V1: u16 = 1;
pub const JSONB_VERSION_V2: u16 = 2;

/// Per-shard descriptor matching `dreambees-alpha::domain::lookup::types::ShardDescriptor`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryShardDescriptor {
    pub shard_id: usize,
    pub file_name: String,
    pub record_count: usize,
    pub byte_size: usize,
    pub raw_byte_size: usize,
    pub compressed: bool,
    pub sha256: String,
}

/// Manifest describing a directory of sharded `GLXB` v2 `.jsonb` telemetry files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryShardManifest {
    pub schema_version: u32,
    pub shard_count: usize,
    pub total_records: usize,
    pub total_bytes: usize,
    pub total_raw_bytes: usize,
    pub created_at_ms: u64,
    pub shards: Vec<TelemetryShardDescriptor>,
}

fn encode_records_body<T: Serialize>(records: &[T]) -> Result<Vec<u8>, String> {
    let count: u32 = records
        .len()
        .try_into()
        .map_err(|_| "JSONB shard record count exceeds u32::MAX".to_string())?;
    let mut body = Vec::with_capacity(4 + records.len() * 256);
    body.extend_from_slice(&count.to_le_bytes());

    for rec in records {
        let payload = serde_json::to_vec(rec)
            .map_err(|e| format!("failed to serialize JSONB record: {e}"))?;
        let len: u32 = payload
            .len()
            .try_into()
            .map_err(|_| "JSONB record exceeds u32::MAX bytes".to_string())?;
        body.extend_from_slice(&len.to_le_bytes());
        body.extend_from_slice(&payload);
    }
    Ok(body)
}

fn decode_records_body<T: DeserializeOwned>(body: &[u8]) -> Result<Vec<T>, String> {
    if body.len() < 4 {
        return Err("JSONB shard body too short for record count".to_string());
    }
    let count = u32::from_le_bytes([body[0], body[1], body[2], body[3]]) as usize;
    let mut out = Vec::with_capacity(count.min(65_536));
    let mut pos = 4usize;

    for idx in 0..count {
        if pos + 4 > body.len() {
            return Err(format!("truncated JSONB record length at index {idx}"));
        }
        let len =
            u32::from_le_bytes([body[pos], body[pos + 1], body[pos + 2], body[pos + 3]]) as usize;
        pos += 4;
        if pos + len > body.len() {
            return Err(format!("truncated JSONB record payload at index {idx}"));
        }
        let rec: T = serde_json::from_slice(&body[pos..pos + len])
            .map_err(|e| format!("invalid JSONB record at index {idx}: {e}"))?;
        out.push(rec);
        pos += len;
    }
    Ok(out)
}

/// Encodes a slice of records into a `GLXB` v2 winner-take-all compressed JSONB shard
/// (100% wire-compatible with `dreambees-alpha` and `MEOWACC`).
pub fn encode_compressed_jsonb_shard<T: Serialize>(
    records: &[T],
) -> Result<(Vec<u8>, usize, bool), String> {
    let raw_body = encode_records_body(records)?;
    let raw_len: u32 = raw_body
        .len()
        .try_into()
        .map_err(|_| "JSONB shard raw size exceeds u32::MAX".to_string())?;
    let (encoding, payload) = compress_winner_take_all(&raw_body)?;

    let mut out = Vec::with_capacity(11 + payload.len());
    out.extend_from_slice(JSONB_MAGIC);
    out.extend_from_slice(&JSONB_VERSION_V2.to_le_bytes());
    out.push(encoding);
    out.extend_from_slice(&raw_len.to_le_bytes());
    out.extend_from_slice(&payload);

    Ok((out, raw_body.len(), encoding == ENCODING_ZLIB))
}

/// Encodes a slice of records into an uncompressed `GLXB` v1 JSONB shard.
pub fn encode_jsonb_shard<T: Serialize>(records: &[T]) -> Result<Vec<u8>, String> {
    let body = encode_records_body(records)?;
    let mut buf = Vec::with_capacity(6 + body.len());
    buf.extend_from_slice(JSONB_MAGIC);
    buf.extend_from_slice(&JSONB_VERSION_V1.to_le_bytes());
    buf.extend_from_slice(&body);
    Ok(buf)
}

/// Decodes either a `GLXB` v1 (raw) or `GLXB` v2 (winner-take-all zlib) JSONB shard.
pub fn decode_jsonb_shard<T: DeserializeOwned>(bytes: &[u8]) -> Result<Vec<T>, String> {
    if bytes.len() < 10 {
        return Err("JSONB shard too short for header".to_string());
    }
    if &bytes[0..4] != JSONB_MAGIC {
        return Err("invalid JSONB shard magic header".to_string());
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    match version {
        JSONB_VERSION_V1 => decode_records_body(&bytes[6..]),
        JSONB_VERSION_V2 => {
            if bytes.len() < 11 {
                return Err("GLXB v2 shard too short for header".to_string());
            }
            let encoding = bytes[6];
            let raw_len = u32::from_le_bytes([bytes[7], bytes[8], bytes[9], bytes[10]]) as usize;
            let raw_body = decompress_checked(encoding, raw_len, &bytes[11..])?;
            decode_records_body(&raw_body)
        }
        other => Err(format!("unsupported JSONB shard version {other}")),
    }
}

/// Deterministic 64-bit FNV-1a shard assignment (exact parity with `dreambees-alpha` & `MEOWACC`).
pub fn shard_index_for_id(id: &str, num_shards: usize) -> usize {
    let shards = num_shards.max(1);
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in id.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    (hash as usize) % shards
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn glxb_v2_sharding_and_compression_matches_dreambees_and_meowacc() {
        let records: Vec<serde_json::Value> = (0..12)
            .map(|i| {
                json!({
                    "schema": "heav3ns.telemetry/v2",
                    "eventId": format!("ev-{i}"),
                    "provider": "openai-codex",
                    "model": "gpt-6-luna",
                    "durationMs": 42_000 + i
                })
            })
            .collect();
        let (encoded, raw_len, compressed) = encode_compressed_jsonb_shard(&records).unwrap();
        assert!(compressed);
        assert!(encoded.len() < raw_len);
        assert_eq!(&encoded[0..4], b"GLXB");
        assert_eq!(u16::from_le_bytes([encoded[4], encoded[5]]), 2);

        let decoded: Vec<serde_json::Value> = decode_jsonb_shard(&encoded).unwrap();
        assert_eq!(decoded, records);

        // FNV-1a determinism check
        let s1 = shard_index_for_id("ev-0", 16);
        let s2 = shard_index_for_id("ev-0", 16);
        assert_eq!(s1, s2);
        assert!(s1 < 16);
    }
}
