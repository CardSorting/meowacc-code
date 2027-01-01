// [LAYER: PLUMBING]
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::{Read, Write};

pub const ENCODING_RAW: u8 = 0;
pub const ENCODING_ZLIB: u8 = 1;
pub const ENCODING_ZLIB_BALANCED: u8 = 2;

pub const DEFAULT_MAX_DECOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
pub const DEFAULT_MAX_EXPANSION_RATIO: usize = 128;
const INITIAL_ALLOC_CAP: usize = 64 * 1024;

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

/// Winner-take-all zlib compression (exact parity with `dreambees-alpha::plumbing::compression`).
pub fn compress_winner_take_all(raw: &[u8]) -> Result<(u8, Vec<u8>), String> {
    compress_adaptive(raw, CompressionProfile::Fast)
}

/// Winner-take-all adaptive compression supporting both `Fast` and `Balanced` profiles.
pub fn compress_adaptive(raw: &[u8], profile: CompressionProfile) -> Result<(u8, Vec<u8>), String> {
    if raw.len() <= 16 {
        return Ok((ENCODING_RAW, raw.to_vec()));
    }
    let (level, encoding) = match profile {
        CompressionProfile::Fast => (Compression::fast(), ENCODING_ZLIB),
        CompressionProfile::Balanced => (Compression::default(), ENCODING_ZLIB_BALANCED),
    };
    let mut enc = ZlibEncoder::new(Vec::with_capacity(raw.len().min(INITIAL_ALLOC_CAP)), level);
    enc.write_all(raw)
        .map_err(|e| format!("ZLIB_WRITE_FAILED: {e}"))?;
    let compressed = enc
        .finish()
        .map_err(|e| format!("ZLIB_FINALIZE_FAILED: {e}"))?;
    if compressed.len() < raw.len() {
        Ok((encoding, compressed))
    } else {
        Ok((ENCODING_RAW, raw.to_vec()))
    }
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
            let mut out = Vec::with_capacity(expected_raw_len.min(INITIAL_ALLOC_CAP));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winner_take_all_roundtrip_and_trailing_byte_rejection() {
        let raw = "heav3ns-micro telemetry compression payload ".repeat(64);
        let (enc, comp) = compress_winner_take_all(raw.as_bytes()).unwrap();
        assert_eq!(enc, ENCODING_ZLIB);
        assert!(comp.len() < raw.len());
        let decoded = decompress_checked(enc, raw.len(), &comp).unwrap();
        assert_eq!(decoded, raw.as_bytes());

        let mut trailing = comp.clone();
        trailing.push(0xAA);
        assert!(decompress_checked(enc, raw.len(), &trailing).is_err());

        // Tiny inputs stay raw
        let (tiny_enc, tiny_bytes) = compress_winner_take_all(b"tiny").unwrap();
        assert_eq!(tiny_enc, ENCODING_RAW);
        assert_eq!(
            decompress_checked(tiny_enc, 4, &tiny_bytes).unwrap(),
            b"tiny"
        );
    }
}
