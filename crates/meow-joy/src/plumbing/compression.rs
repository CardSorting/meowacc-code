// [LAYER: PLUMBING]
//! Pure-Rust winner-take-all zlib compression (`flate2` `rust_backend`, zero unsafe)
//! with bomb-protected checked decompression (`DecompressionBudget`) and direct-into-frame
//! compression to avoid intermediate buffer allocations on hot GLXB v3 writes.
//! Wire-compatible with `HEAV3NS-OVER` `GLXB` v2/v3 JSONB framing.

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use std::io::{Read, Write};

pub const ENCODING_RAW: u8 = 0;
pub const ENCODING_ZLIB: u8 = 1;
pub const ENCODING_ZLIB_BALANCED: u8 = 2;

pub const DEFAULT_MAX_DECOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
pub const DEFAULT_MAX_EXPANSION_RATIO: usize = 128;
const INITIAL_ALLOC_CAP: usize = 64 * 1024;
const DECOMPRESS_RESERVE_CAP: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionProfile {
    Fast,
    Balanced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecompressionBudget {
    pub max_uncompressed_bytes: usize,
    pub max_expansion_ratio: usize,
}

impl Default for DecompressionBudget {
    fn default() -> Self {
        Self {
            max_uncompressed_bytes: DEFAULT_MAX_DECOMPRESSED_BYTES,
            max_expansion_ratio: DEFAULT_MAX_EXPANSION_RATIO,
        }
    }
}

impl DecompressionBudget {
    pub fn validate(&self, compressed_len: usize, expected_raw_len: usize) -> Result<(), String> {
        if expected_raw_len > self.max_uncompressed_bytes {
            return Err(format!(
                "DECOMPRESS_BUDGET_EXCEEDED: expected_raw_len ({expected_raw_len}) > limit ({})",
                self.max_uncompressed_bytes
            ));
        }
        if expected_raw_len > 16 * 1024 {
            let denom = compressed_len.max(1);
            let max_allowed = denom.saturating_mul(self.max_expansion_ratio);
            if expected_raw_len > max_allowed {
                return Err(format!(
                    "DECOMPRESS_BOMB_REJECTED: ratio {}x exceeds cap {}x ({compressed_len}B -> {expected_raw_len}B)",
                    expected_raw_len / denom,
                    self.max_expansion_ratio
                ));
            }
        }
        Ok(())
    }
}

/// Winner-take-all zlib compression (keeps raw bytes if compressed output is not smaller).
pub fn compress_winner_take_all(raw: &[u8]) -> Result<(u8, Vec<u8>), String> {
    compress_adaptive(raw, CompressionProfile::Fast)
}

/// Winner-take-all adaptive compression directly into a buffer prefixed with `header_len`
/// reserved zero bytes, eliminating the intermediate compressed `Vec` allocation and memcpy.
pub fn compress_winner_take_all_with_prefix(
    raw: &[u8],
    header_len: usize,
    profile: CompressionProfile,
) -> Result<(u8, Vec<u8>), String> {
    if raw.len() <= 16 {
        let mut out = Vec::with_capacity(header_len + raw.len());
        out.resize(header_len, 0);
        out.extend_from_slice(raw);
        return Ok((ENCODING_RAW, out));
    }
    let (level, encoding) = match profile {
        CompressionProfile::Fast => (Compression::fast(), ENCODING_ZLIB),
        CompressionProfile::Balanced => (Compression::default(), ENCODING_ZLIB_BALANCED),
    };
    let mut buf = Vec::with_capacity(header_len + raw.len().min(INITIAL_ALLOC_CAP));
    buf.resize(header_len, 0);
    let mut enc = ZlibEncoder::new(buf, level);
    enc.write_all(raw)
        .map_err(|e| format!("ZLIB_WRITE_FAILED: {e}"))?;
    let mut finished = enc
        .finish()
        .map_err(|e| format!("ZLIB_FINALIZE_FAILED: {e}"))?;
    let compressed_len = finished.len().saturating_sub(header_len);
    if compressed_len < raw.len() {
        Ok((encoding, finished))
    } else {
        finished.truncate(header_len);
        finished.extend_from_slice(raw);
        Ok((ENCODING_RAW, finished))
    }
}

/// Winner-take-all adaptive compression supporting both `Fast` and `Balanced` profiles.
pub fn compress_adaptive(raw: &[u8], profile: CompressionProfile) -> Result<(u8, Vec<u8>), String> {
    compress_winner_take_all_with_prefix(raw, 0, profile)
}

/// Checked decompression with default bomb-protection budget, exact length check, and zero trailing bytes.
pub fn decompress_checked(
    encoding: u8,
    expected_raw_len: usize,
    payload: &[u8],
) -> Result<Vec<u8>, String> {
    decompress_checked_with_budget(
        encoding,
        expected_raw_len,
        payload,
        DecompressionBudget::default(),
    )
}

/// Checked decompression enforcing explicit `DecompressionBudget` before allocating output memory.
pub fn decompress_checked_with_budget(
    encoding: u8,
    expected_raw_len: usize,
    payload: &[u8],
    budget: DecompressionBudget,
) -> Result<Vec<u8>, String> {
    match encoding {
        ENCODING_RAW => {
            if expected_raw_len > budget.max_uncompressed_bytes {
                return Err(format!(
                    "DECOMPRESS_BUDGET_EXCEEDED: raw length ({expected_raw_len}) > limit ({})",
                    budget.max_uncompressed_bytes
                ));
            }
            if payload.len() != expected_raw_len {
                return Err(format!(
                    "RAW_LENGTH_MISMATCH: expected {expected_raw_len}, got {}",
                    payload.len()
                ));
            }
            Ok(payload.to_vec())
        }
        ENCODING_ZLIB | ENCODING_ZLIB_BALANCED => {
            budget.validate(payload.len(), expected_raw_len)?;
            let mut decoder = ZlibDecoder::new(payload);
            let mut out = Vec::with_capacity(expected_raw_len.min(DECOMPRESS_RESERVE_CAP));
            let mut buf = [0u8; 8192];
            loop {
                let n = decoder
                    .read(&mut buf)
                    .map_err(|e| format!("ZLIB_DECODE_FAILED: {e}"))?;
                if n == 0 {
                    break;
                }
                if out.len().saturating_add(n) > expected_raw_len {
                    return Err(
                        "ZLIB_LENGTH_EXCEEDED: decompressed bytes exceed expected_raw_len"
                            .to_string(),
                    );
                }
                out.extend_from_slice(&buf[..n]);
            }
            if out.len() != expected_raw_len {
                return Err(format!(
                    "ZLIB_TRUNCATED: decoded {} != expected {expected_raw_len}",
                    out.len()
                ));
            }
            if decoder.total_in() as usize != payload.len() {
                return Err(
                    "ZLIB_TRAILING_DATA: unexpected trailing bytes after zlib stream".to_string(),
                );
            }
            Ok(out)
        }
        other => Err(format!("UNSUPPORTED_ENCODING: {other}")),
    }
}
