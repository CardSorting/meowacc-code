// [LAYER: PLUMBING]
//! Zero-copy wire cursor, pre-dispatch JSONL envelope scanner, and compact `HCTL` binary
//! control-plane frame codec adapted from `reap-case-study` (`KSerializer::from_view`).
//!
//! Enables:
//! 1. **Zero-Allocation Pre-Dispatch Classification**: Extracts `method`, `id`, and `v` directly
//!    from raw `&[u8]` JSONL slices BEFORE constructing `serde_json::Value` DOM trees, allowing
//!    `EquilibriumController` to shed overloaded Class-C traffic with `0` heap allocations.
//! 2. **Compact Binary Control Frames (`HCTL` v1)**: 16-byte fixed header + IEEE-802.3 CRC32 +
//!    winner-take-all `flate2` compression for ultra-constrained edge links (`glxb-bin` mode).

use crate::plumbing::compression::{
    compress_winner_take_all, decompress_checked_with_budget, DecompressionBudget, ENCODING_RAW,
    ENCODING_ZLIB, ENCODING_ZLIB_BALANCED,
};
use crate::plumbing::crc32::crc32_two;

pub const HCTL_MAGIC: [u8; 4] = *b"HCTL";
pub const HCTL_VERSION: u8 = 1;
pub const HCTL_HEADER_LEN: usize = 16;
pub const DEFAULT_MAX_HCTL_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;

/// Fixed 16-byte binary control-plane frame header (`HCTL` v1).
/// Wire layout (little-endian):
///   `[0..4]`   magic = `b"HCTL"`
///   `[4]`      version = `1`
///   `[5]`      encoding = `0` (raw) | `1` (zlib fast) | `2` (zlib balanced)
///   `[6..8]`   flags (`u16` LE: bit 0 = JSON payload, bit 1 = binary GLXB payload)
///   `[8..12]`  wire_payload_len (`u32` LE)
///   `[12..16]` ieee_crc32 (`u32` LE over header `[0..12]` + wire payload)
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlFrameHeader {
    pub magic: [u8; 4],
    pub version: u8,
    pub encoding: u8,
    pub flags: u16,
    pub payload_len: u32,
    pub crc32: u32,
}

pub const HCTL_FLAG_JSON: u16 = 0x0001;
pub const HCTL_FLAG_BINARY: u16 = 0x0002;

// Tier-4 compile-time proof: exact 16-byte wire header layout.
const _: () = {
    assert!(std::mem::size_of::<ControlFrameHeader>() == HCTL_HEADER_LEN);
};

impl ControlFrameHeader {
    #[inline]
    pub fn encode_bytes(&self) -> [u8; HCTL_HEADER_LEN] {
        let mut out = [0u8; HCTL_HEADER_LEN];
        out[0..4].copy_from_slice(&self.magic);
        out[4] = self.version;
        out[5] = self.encoding;
        out[6..8].copy_from_slice(&self.flags.to_le_bytes());
        out[8..12].copy_from_slice(&self.payload_len.to_le_bytes());
        out[12..16].copy_from_slice(&self.crc32.to_le_bytes());
        out
    }

    #[inline]
    pub fn decode_bytes(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() < HCTL_HEADER_LEN {
            return Err("HCTL_TRUNCATED_HEADER");
        }
        let magic = [raw[0], raw[1], raw[2], raw[3]];
        if magic != HCTL_MAGIC {
            return Err("HCTL_BAD_MAGIC");
        }
        let version = raw[4];
        if version != HCTL_VERSION {
            return Err("HCTL_UNSUPPORTED_VERSION");
        }
        let encoding = raw[5];
        if encoding != ENCODING_RAW
            && encoding != ENCODING_ZLIB
            && encoding != ENCODING_ZLIB_BALANCED
        {
            return Err("HCTL_UNSUPPORTED_ENCODING");
        }
        let flags = u16::from_le_bytes([raw[6], raw[7]]);
        let payload_len = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
        let crc32 = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
        Ok(Self {
            magic,
            version,
            encoding,
            flags,
            payload_len,
            crc32,
        })
    }
}

/// Zero-copy borrowed slice cursor over wire frames (zero heap allocations).
#[derive(Debug, Clone, Copy)]
pub struct WireCursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> WireCursor<'a> {
    #[inline]
    pub const fn from_slice(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    #[inline]
    pub const fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    #[inline]
    pub fn take_bytes(&mut self, len: usize) -> Result<&'a [u8], &'static str> {
        let end = self.pos.checked_add(len).ok_or("WIRE_CURSOR_OVERFLOW")?;
        if end > self.buf.len() {
            return Err("WIRE_CURSOR_EOF");
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    #[inline]
    pub fn take_u32_le(&mut self) -> Result<u32, &'static str> {
        let b = self.take_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// Encodes `raw_payload` directly into caller's reusable `out` slab (`0` heap allocs on raw
/// steady-state frames; winner-take-all zlib compression when shrinking saves bytes).
pub fn encode_hctl_frame_into(
    raw_payload: &[u8],
    flags: u16,
    max_bytes: usize,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    if raw_payload.len() > max_bytes {
        return Err(format!(
            "HCTL_PAYLOAD_TOO_LARGE: {}B exceeds cap {}B",
            raw_payload.len(),
            max_bytes
        ));
    }
    out.clear();
    let mut encoding = ENCODING_RAW;
    let mut compressed_body: Option<Vec<u8>> = None;
    if raw_payload.len() > 64 {
        let (enc, body) = compress_winner_take_all(raw_payload)?;
        if enc != ENCODING_RAW && body.len().saturating_add(4) < raw_payload.len() {
            encoding = enc;
            compressed_body = Some(body);
        }
    }
    let wire_len: u32 = match &compressed_body {
        Some(body) => u32::try_from(body.len().saturating_add(4))
            .map_err(|_| "HCTL_WIRE_LEN_OVERFLOW".to_string())?,
        None => u32::try_from(raw_payload.len())
            .map_err(|_| "HCTL_WIRE_LEN_OVERFLOW".to_string())?,
    };
    let mut hdr_prefix = [0u8; 12];
    hdr_prefix[0..4].copy_from_slice(&HCTL_MAGIC);
    hdr_prefix[4] = HCTL_VERSION;
    hdr_prefix[5] = encoding;
    hdr_prefix[6..8].copy_from_slice(&flags.to_le_bytes());
    hdr_prefix[8..12].copy_from_slice(&wire_len.to_le_bytes());

    out.reserve(HCTL_HEADER_LEN + (wire_len as usize));
    out.extend_from_slice(&hdr_prefix);
    out.extend_from_slice(&[0u8; 4]); // placeholder for CRC32
    if let Some(body) = compressed_body {
        let raw_len = u32::try_from(raw_payload.len())
            .map_err(|_| "HCTL_RAW_LEN_OVERFLOW".to_string())?;
        out.extend_from_slice(&raw_len.to_le_bytes());
        out.extend_from_slice(&body);
    } else {
        out.extend_from_slice(raw_payload);
    }
    let crc = crc32_two(&out[0..12], &out[HCTL_HEADER_LEN..]);
    out[12..16].copy_from_slice(&crc.to_le_bytes());
    Ok(())
}

/// Encodes `raw_payload` into a compact `HCTL` v1 binary frame with winner-take-all compression
/// and IEEE-802.3 CRC32 integrity protection.
pub fn encode_hctl_frame(raw_payload: &[u8], flags: u16, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(HCTL_HEADER_LEN + raw_payload.len());
    encode_hctl_frame_into(raw_payload, flags, max_bytes, &mut out)?;
    Ok(out)
}

/// Decodes and CRC32-verifies one `HCTL` v1 binary frame directly into caller's reusable `out` slab.
/// Performs **0 heap allocations** on steady-state raw frames.
pub fn decode_hctl_frame_into(
    raw: &[u8],
    max_uncompressed_bytes: usize,
    out: &mut Vec<u8>,
) -> Result<ControlFrameHeader, String> {
    out.clear();
    let hdr = ControlFrameHeader::decode_bytes(raw).map_err(str::to_string)?;
    let wire_len = hdr.payload_len as usize;
    if wire_len > max_uncompressed_bytes.saturating_add(64) {
        return Err(format!(
            "HCTL_WIRE_LEN_EXCEEDED: {wire_len}B > cap {max_uncompressed_bytes}B"
        ));
    }
    let total_len = HCTL_HEADER_LEN
        .checked_add(wire_len)
        .ok_or_else(|| "HCTL_LENGTH_OVERFLOW".to_string())?;
    if raw.len() < total_len {
        return Err("HCTL_TRUNCATED_PAYLOAD".to_string());
    }
    let payload_slice = &raw[HCTL_HEADER_LEN..total_len];
    let actual_crc = crc32_two(&raw[0..12], payload_slice);
    if actual_crc != hdr.crc32 {
        return Err(format!(
            "HCTL_CRC32_MISMATCH: expected {:#010x}, got {:#010x}",
            hdr.crc32, actual_crc
        ));
    }
    if hdr.encoding == ENCODING_RAW {
        if payload_slice.len() > max_uncompressed_bytes {
            return Err("HCTL_RAW_CAP_EXCEEDED".to_string());
        }
        out.extend_from_slice(payload_slice);
        return Ok(hdr);
    }
    if payload_slice.len() < 4 {
        return Err("HCTL_COMPRESSED_TRUNCATED".to_string());
    }
    let expected_raw = u32::from_le_bytes([
        payload_slice[0],
        payload_slice[1],
        payload_slice[2],
        payload_slice[3],
    ]) as usize;
    let budget = DecompressionBudget {
        max_uncompressed_bytes,
        max_expansion_ratio: 64,
    };
    let decoded =
        decompress_checked_with_budget(hdr.encoding, expected_raw, &payload_slice[4..], budget)?;
    out.extend_from_slice(&decoded);
    Ok(hdr)
}

/// Decodes and CRC32-verifies one `HCTL` v1 binary frame with bomb-protected decompression.
pub fn decode_hctl_frame(raw: &[u8], max_uncompressed_bytes: usize) -> Result<(ControlFrameHeader, Vec<u8>), String> {
    let mut out = Vec::new();
    let hdr = decode_hctl_frame_into(raw, max_uncompressed_bytes, &mut out)?;
    Ok((hdr, out))
}

/// Zero-copy borrowed metadata extracted from a JSONL control-plane frame BEFORE full JSON DOM parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZeroCopyJsonlEnvelope<'a> {
    pub method: Option<&'a str>,
    pub id: Option<&'a str>,
}

/// Scans top-level JSON object string fields (`"method"` / `"type"` and `"id"`) directly over a
/// UTF-8 `&str` slice with **0 heap allocations**.
///
/// Only scans simple unescaped JSON string literals at object depth 1; falls back cleanly to
/// `None` on escaped/exotic strings so the caller proceeds to standard `serde_json::from_str`.
pub fn scan_jsonl_envelope_zero_copy(line: &str) -> ZeroCopyJsonlEnvelope<'_> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= bytes.len() || bytes[i] != b'{' {
        return ZeroCopyJsonlEnvelope {
            method: None,
            id: None,
        };
    }
    i += 1;
    let mut depth = 1usize;
    let mut method: Option<&str> = None;
    let mut kind: Option<&str> = None;
    let mut id: Option<&str> = None;

    while i < bytes.len() && depth > 0 {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        match bytes[i] {
            b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
                continue;
            }
            b'{' | b'[' => {
                depth += 1;
                i += 1;
                continue;
            }
            b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
                continue;
            }
            b'"' if depth == 1 => {
                let Some((key, next_i)) = scan_plain_json_string(line, i) else {
                    break;
                };
                i = next_i;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i >= bytes.len() || bytes[i] != b':' {
                    continue;
                }
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b'"' {
                    if let Some((val, after_val)) = scan_plain_json_string(line, i) {
                        match key {
                            "method" if method.is_none() => method = Some(val),
                            "type" if kind.is_none() => kind = Some(val),
                            "id" if id.is_none() => id = Some(val),
                            _ => {}
                        }
                        i = after_val;
                        if method.is_some() && id.is_some() {
                            break;
                        }
                        continue;
                    }
                }
            }
            b'"' => {
                // Skip string inside nested depth
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i = i.saturating_add(2);
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            _ => {
                i += 1;
            }
        }
    }

    ZeroCopyJsonlEnvelope {
        method: method.or(kind),
        id,
    }
}

#[inline]
fn scan_plain_json_string(s: &str, open_quote: usize) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    let start = open_quote + 1;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            // Skip escaped string safely without allocating
            let mut j = i + 2;
            while j < bytes.len() {
                if bytes[j] == b'\\' {
                    j = j.saturating_add(2);
                    continue;
                }
                if bytes[j] == b'"' {
                    return Some(("", j + 1));
                }
                j += 1;
            }
            return None;
        }
        if b == b'"' {
            return Some((&s[start..i], i + 1));
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hctl_roundtrip_compressed_and_raw() {
        let small = br#"{"v":1,"method":"hello"}"#;
        let frame = encode_hctl_frame(small, HCTL_FLAG_JSON, 64 * 1024).unwrap();
        let (hdr, decoded) = decode_hctl_frame(&frame, 64 * 1024).unwrap();
        assert_eq!(hdr.flags, HCTL_FLAG_JSON);
        assert_eq!(decoded, small);

        let large = "heav3ns-micro-constrained-edge-payload-".repeat(64);
        let frame2 = encode_hctl_frame(large.as_bytes(), HCTL_FLAG_JSON, 64 * 1024).unwrap();
        assert!(frame2.len() < large.len());
        let (_, decoded2) = decode_hctl_frame(&frame2, 64 * 1024).unwrap();
        assert_eq!(decoded2, large.as_bytes());
    }

    #[test]
    fn zero_copy_jsonl_envelope_extracts_method_and_id() {
        let line = r#"{"v":1,"id":"req-42","method":"files.read","params":{"nested":{"method":"ignored"}}}"#;
        let env = scan_jsonl_envelope_zero_copy(line);
        assert_eq!(env.method, Some("files.read"));
        assert_eq!(env.id, Some("req-42"));
    }
}
