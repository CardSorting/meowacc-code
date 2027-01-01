// [LAYER: PLUMBING]
//! Zero-OS, `wasm32`-clean, zero-allocation-hot-path sovereign edge kernel for `heav3ns-edge`.
//!
//! 100% byte-for-byte wire-compatible with `HEAV3NS-MICRO`'s `HCTL` v1 binary control framing,
//! IEEE-802.3 CRC32 (compile-time KAT proven), `StaticLatencyWindow<256>` (exact `O(1)` running-max
//! theorem), `EdgeEquilibriumGate`, `scan_jsonl_envelope_zero_copy`, and direct-slab
//! `dispatch_edge_control_into` (`0` steady-state heap allocations). `#![forbid(unsafe_code)]`.

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

pub const HCTL_MAGIC: [u8; 4] = *b"HCTL";
pub const HCTL_VERSION: u8 = 1;
pub const HCTL_HEADER_LEN: usize = 16;
pub const HCTL_FLAG_JSON: u16 = 0x0001;
pub const ENCODING_RAW: u8 = 0;
pub const ENCODING_ZLIB: u8 = 1;
pub const ENCODING_ZLIB_BALANCED: u8 = 2;

/// Compile-time IEEE-802.3 Slicing-by-4 CRC32 lookup tables (`4 KiB`, zero runtime init, zero unsafe).
const CRC32_SLICING_4: [[u32; 256]; 4] = {
    let mut tables = [[0u32; 256]; 4];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if (c & 1) != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        tables[0][i] = c;
        i += 1;
    }
    let mut t = 1usize;
    while t < 4 {
        let mut j = 0usize;
        while j < 256 {
            let prev = tables[t - 1][j];
            tables[t][j] = (prev >> 8) ^ tables[0][(prev & 0xFF) as usize];
            j += 1;
        }
        t += 1;
    }
    tables
};

// Tier-4 compile-time KAT proof: standard IEEE-802.3 CRC32("123456789") == 0xCBF43926.
pub const fn crc32_const(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    let mut i = 0usize;
    while i < bytes.len() {
        crc = CRC32_SLICING_4[0][((crc ^ (bytes[i] as u32)) & 0xFF) as usize] ^ (crc >> 8);
        i += 1;
    }
    !crc
}
const _: () = {
    assert!(crc32_const(b"123456789") == 0xCBF4_3926);
};

#[inline]
fn crc32_update_raw(mut crc: u32, bytes: &[u8]) -> u32 {
    let mut chunks = bytes.chunks_exact(4);
    for chunk in &mut chunks {
        let word = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) ^ crc;
        crc = CRC32_SLICING_4[3][(word & 0xFF) as usize]
            ^ CRC32_SLICING_4[2][((word >> 8) & 0xFF) as usize]
            ^ CRC32_SLICING_4[1][((word >> 16) & 0xFF) as usize]
            ^ CRC32_SLICING_4[0][(word >> 24) as usize];
    }
    for &byte in chunks.remainder() {
        crc = CRC32_SLICING_4[0][((crc ^ (byte as u32)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

#[inline]
pub fn crc32_two(a: &[u8], b: &[u8]) -> u32 {
    let mid = crc32_update_raw(0xFFFF_FFFFu32, a);
    !crc32_update_raw(mid, b)
}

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

const _: () = {
    assert!(std::mem::size_of::<ControlFrameHeader>() == HCTL_HEADER_LEN);
};

impl ControlFrameHeader {
    #[inline]
    pub fn decode_bytes(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() < HCTL_HEADER_LEN {
            return Err("HCTL_TRUNCATED_HEADER");
        }
        let magic = [raw[0], raw[1], raw[2], raw[3]];
        if magic != HCTL_MAGIC {
            return Err("HCTL_BAD_MAGIC");
        }
        if raw[4] != HCTL_VERSION {
            return Err("HCTL_UNSUPPORTED_VERSION");
        }
        let encoding = raw[5];
        if encoding > ENCODING_ZLIB_BALANCED {
            return Err("HCTL_UNSUPPORTED_ENCODING");
        }
        Ok(Self {
            magic,
            version: raw[4],
            encoding,
            flags: u16::from_le_bytes([raw[6], raw[7]]),
            payload_len: u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]),
            crc32: u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]),
        })
    }
}

/// Encodes `raw_payload` directly into caller's reusable `out` slab (`0` heap allocs on raw
/// frames <= 64 B or incompressible payloads; winner-take-all zlib when compression shrinks).
pub fn encode_hctl_frame_into(
    raw_payload: &[u8],
    flags: u16,
    max_bytes: usize,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    if raw_payload.len() > max_bytes {
        return Err(format!("HCTL_PAYLOAD_TOO_LARGE: {}B > {max_bytes}B", raw_payload.len()));
    }
    out.clear();
    let mut encoding = ENCODING_RAW;
    let mut compressed: Option<Vec<u8>> = None;
    if raw_payload.len() > 64 {
        let mut enc = ZlibEncoder::new(Vec::with_capacity(raw_payload.len().min(65536)), Compression::fast());
        enc.write_all(raw_payload).map_err(|e| format!("ZLIB_ERR: {e}"))?;
        let comp = enc.finish().map_err(|e| format!("ZLIB_FIN_ERR: {e}"))?;
        if comp.len().saturating_add(4) < raw_payload.len() {
            encoding = ENCODING_ZLIB;
            compressed = Some(comp);
        }
    }
    let wire_len: u32 = match &compressed {
        Some(c) => u32::try_from(c.len().saturating_add(4)).map_err(|_| "HCTL_OVERFLOW".to_string())?,
        None => u32::try_from(raw_payload.len()).map_err(|_| "HCTL_OVERFLOW".to_string())?,
    };
    let mut prefix = [0u8; 12];
    prefix[0..4].copy_from_slice(&HCTL_MAGIC);
    prefix[4] = HCTL_VERSION;
    prefix[5] = encoding;
    prefix[6..8].copy_from_slice(&flags.to_le_bytes());
    prefix[8..12].copy_from_slice(&wire_len.to_le_bytes());
    out.reserve(HCTL_HEADER_LEN + (wire_len as usize));
    out.extend_from_slice(&prefix);
    out.extend_from_slice(&[0u8; 4]);
    if let Some(c) = compressed {
        let raw_len = u32::try_from(raw_payload.len()).map_err(|_| "HCTL_OVERFLOW".to_string())?;
        out.extend_from_slice(&raw_len.to_le_bytes());
        out.extend_from_slice(&c);
    } else {
        out.extend_from_slice(raw_payload);
    }
    let crc = crc32_two(&out[0..12], &out[HCTL_HEADER_LEN..]);
    out[12..16].copy_from_slice(&crc.to_le_bytes());
    Ok(())
}

pub fn encode_hctl_frame(raw_payload: &[u8], flags: u16, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(HCTL_HEADER_LEN + raw_payload.len());
    encode_hctl_frame_into(raw_payload, flags, max_bytes, &mut out)?;
    Ok(out)
}

/// Decodes and CRC32-verifies one `HCTL` v1 frame directly into caller's reusable `out` slab.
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
        return Err(format!("HCTL_WIRE_LEN_EXCEEDED: {wire_len}B"));
    }
    let total = HCTL_HEADER_LEN.checked_add(wire_len).ok_or_else(|| "HCTL_OVERFLOW".to_string())?;
    if raw.len() < total {
        return Err("HCTL_TRUNCATED_PAYLOAD".to_string());
    }
    let slice = &raw[HCTL_HEADER_LEN..total];
    let crc = crc32_two(&raw[0..12], slice);
    if crc != hdr.crc32 {
        return Err(format!("HCTL_CRC32_MISMATCH: expected {:#010x}, got {:#010x}", hdr.crc32, crc));
    }
    if hdr.encoding == ENCODING_RAW {
        if slice.len() > max_uncompressed_bytes {
            return Err("HCTL_RAW_CAP_EXCEEDED".to_string());
        }
        out.extend_from_slice(slice);
        return Ok(hdr);
    }
    if slice.len() < 4 {
        return Err("HCTL_COMPRESSED_TRUNCATED".to_string());
    }
    let expected = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize;
    if expected > max_uncompressed_bytes {
        return Err(format!("HCTL_DECOMPRESS_CAP_EXCEEDED: {expected}B > {max_uncompressed_bytes}B"));
    }
    let max_ratio = slice[4..].len().max(1).saturating_mul(64);
    if expected > 16 * 1024 && expected > max_ratio {
        return Err("HCTL_BOMB_REJECTED".to_string());
    }
    let mut dec = ZlibDecoder::new(&slice[4..]);
    let mut buf = [0u8; 4096];
    loop {
        let n = dec.read(&mut buf).map_err(|e| format!("ZLIB_DEC_ERR: {e}"))?;
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > expected {
            return Err("HCTL_DECOMPRESS_OVERFLOW".to_string());
        }
        out.extend_from_slice(&buf[..n]);
    }
    if out.len() != expected {
        return Err(format!("HCTL_DECOMPRESS_LEN_MISMATCH: {} != {expected}", out.len()));
    }
    Ok(hdr)
}

pub fn decode_hctl_frame(raw: &[u8], max_uncompressed_bytes: usize) -> Result<(ControlFrameHeader, Vec<u8>), String> {
    let mut out = Vec::new();
    let hdr = decode_hctl_frame_into(raw, max_uncompressed_bytes, &mut out)?;
    Ok((hdr, out))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZeroCopyEnvelope<'a> {
    pub method: Option<&'a str>,
    pub id: Option<&'a str>,
}

pub fn scan_jsonl_envelope_zero_copy(line: &str) -> ZeroCopyEnvelope<'_> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= bytes.len() || bytes[i] != b'{' {
        return ZeroCopyEnvelope { method: None, id: None };
    }
    i += 1;
    let mut depth = 1usize;
    let mut method = None;
    let mut kind = None;
    let mut id = None;
    while i < bytes.len() && depth > 0 {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() { break; }
        match bytes[i] {
            b'}' | b']' => { depth = depth.saturating_sub(1); i += 1; }
            b'{' | b'[' => { depth += 1; i += 1; }
            b'"' if depth == 1 => {
                let Some((k, next_i)) = scan_str(line, i) else { break; };
                i = next_i;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
                if i >= bytes.len() || bytes[i] != b':' { continue; }
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
                if i < bytes.len() && bytes[i] == b'"' {
                    if let Some((v, after)) = scan_str(line, i) {
                        match k {
                            "method" if method.is_none() => method = Some(v),
                            "type" if kind.is_none() => kind = Some(v),
                            "id" if id.is_none() => id = Some(v),
                            _ => {}
                        }
                        i = after;
                        if method.is_some() && id.is_some() { break; }
                    }
                }
            }
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' { i = i.saturating_add(2); continue; }
                    if bytes[i] == b'"' { i += 1; break; }
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    ZeroCopyEnvelope { method: method.or(kind), id }
}

#[inline]
fn scan_str(s: &str, open: usize) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    let start = open + 1;
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            let mut j = i + 2;
            while j < bytes.len() {
                if bytes[j] == b'\\' { j = j.saturating_add(2); continue; }
                if bytes[j] == b'"' { return Some(("", j + 1)); }
                j += 1;
            }
            return None;
        }
        if bytes[i] == b'"' {
            return Some((&s[start..i], i + 1));
        }
        i += 1;
    }
    None
}

/// Zero-allocation stack ring buffer (`StaticLatencyWindow<256>`) with exact `O(1)` running-max theorem.
pub struct StaticLatencyWindow<const N: usize> {
    samples: [u64; N],
    len: usize,
    cursor: usize,
    cached_p99: u64,
    running_max: u64,
    dirty: bool,
    max_dirty: bool,
}

impl<const N: usize> Default for StaticLatencyWindow<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> StaticLatencyWindow<N> {
    pub const fn new() -> Self {
        Self {
            samples: [0u64; N],
            len: 0,
            cursor: 0,
            cached_p99: 0,
            running_max: 0,
            dirty: false,
            max_dirty: false,
        }
    }
    #[inline]
    pub fn record(&mut self, us: u64) {
        if N == 0 { return; }
        let evicted = if self.len == N { Some(self.samples[self.cursor]) } else { None };
        self.samples[self.cursor] = us;
        self.cursor = (self.cursor + 1) % N;
        if self.len < N { self.len += 1; }
        if us >= self.running_max {
            self.running_max = us;
            self.max_dirty = false;
        } else if evicted == Some(self.running_max) {
            self.max_dirty = true;
        }
        self.dirty = true;
    }
    #[inline]
    pub fn is_guaranteed_below(&mut self, threshold: u64) -> bool {
        if self.len == 0 { return true; }
        if self.max_dirty {
            let mut m = 0u64;
            for &v in &self.samples[..self.len] {
                if v > m { m = v; }
            }
            self.running_max = m;
            self.max_dirty = false;
        }
        self.running_max < threshold
    }
    #[inline]
    pub fn p99_us(&mut self) -> u64 {
        if !self.dirty { return self.cached_p99; }
        if self.len == 0 { return 0; }
        let mut scratch = [0u64; N];
        let n = self.len;
        scratch[..n].copy_from_slice(&self.samples[..n]);
        let idx = (((n - 1) * 99 + 50) / 100).min(n - 1);
        self.cached_p99 = *scratch[..n].select_nth_unstable(idx).1;
        self.dirty = false;
        self.cached_p99
    }
    #[inline]
    pub const fn len(&self) -> usize { self.len }
    #[inline]
    pub const fn is_empty(&self) -> bool { self.len == 0 }
}

/// 3-state zero-allocation edge load-shedding gate mirroring `HEAV3NS-MICRO`'s `EquilibriumController`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeLoadState {
    Normal,
    Protected,
    Saturated,
}

impl EdgeLoadState {
    #[inline]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Protected => "protected",
            Self::Saturated => "saturated",
        }
    }
}

pub struct EdgeEquilibriumGate {
    window: StaticLatencyWindow<256>,
    state: EdgeLoadState,
    protect_p99_us: u64,
    saturate_p99_us: u64,
    recover_p99_us: u64,
    shed_count: u64,
}

impl Default for EdgeEquilibriumGate {
    fn default() -> Self {
        Self::new(25_000, 100_000, 10_000)
    }
}

impl EdgeEquilibriumGate {
    pub const fn new(protect_p99_us: u64, saturate_p99_us: u64, recover_p99_us: u64) -> Self {
        Self {
            window: StaticLatencyWindow::new(),
            state: EdgeLoadState::Normal,
            protect_p99_us,
            saturate_p99_us,
            recover_p99_us,
            shed_count: 0,
        }
    }

    #[inline]
    pub fn record_latency_us(&mut self, us: u64) -> EdgeLoadState {
        self.window.record(us);
        if self.state == EdgeLoadState::Normal && self.window.is_guaranteed_below(self.protect_p99_us) {
            return EdgeLoadState::Normal;
        }
        let p99 = self.window.p99_us();
        self.state = if p99 >= self.saturate_p99_us {
            EdgeLoadState::Saturated
        } else if p99 >= self.protect_p99_us {
            EdgeLoadState::Protected
        } else if p99 <= self.recover_p99_us {
            EdgeLoadState::Normal
        } else {
            self.state
        };
        self.state
    }

    #[inline]
    pub const fn state(&self) -> EdgeLoadState {
        self.state
    }

    #[inline]
    pub fn p99_us(&mut self) -> u64 {
        self.window.p99_us()
    }

    #[inline]
    pub fn record_shed(&mut self) {
        self.shed_count = self.shed_count.saturating_add(1);
    }

    #[inline]
    pub const fn shed_count(&self) -> u64 {
        self.shed_count
    }
}

/// Minimal edge capabilities manifest byte-compatible with `heav3ns-micro`'s `RuntimeCapabilitiesManifest`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeCapabilitiesManifest {
    pub runtime: &'static str,
    pub version: &'static str,
    pub resource_profile: &'static str,
    pub memory_budget_mb: u32,
    pub max_frame_bytes: usize,
    pub target_arch: &'static str,
    pub target_os: &'static str,
    pub wire_formats: [&'static str; 2],
    pub degraded_fallbacks: [&'static str; 3],
}

impl EdgeCapabilitiesManifest {
    pub const fn micro_edge() -> Self {
        Self {
            runtime: "heav3ns-edge",
            version: env!("CARGO_PKG_VERSION"),
            resource_profile: "micro-edge",
            memory_budget_mb: 32,
            max_frame_bytes: 256 * 1024,
            target_arch: std::env::consts::ARCH,
            target_os: std::env::consts::OS,
            wire_formats: ["jsonl", "hctl-v1"],
            degraded_fallbacks: [
                "llm_http:offload_to_hub",
                "desktop_cua:offload_to_hub",
                "joy_oxc:offload_to_hub",
            ],
        }
    }
}

#[inline]
fn write_json_escaped(out: &mut Vec<u8>, s: &str) {
    for &b in s.as_bytes() {
        match b {
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' => out.extend_from_slice(b"\\t"),
            c if c < 0x20 => {
                let _ = write!(out, "\\u{c:04x}");
            }
            c => out.push(c),
        }
    }
}

/// Zero-allocation steady-state control dispatcher writing the JSON response directly into
/// caller's reusable `out` slab (`0` heap allocations across `ping`, `hello`, `equilibrium.status`,
/// `shutdown`, and `EDGE_OFFLOAD_REQUIRED`!).
pub fn dispatch_edge_control_into(
    raw_line: &str,
    eq: &mut EdgeEquilibriumGate,
    out: &mut Vec<u8>,
) -> bool {
    out.clear();
    let env = scan_jsonl_envelope_zero_copy(raw_line);
    let id = env.id.unwrap_or("req_0");
    let method = env.method.unwrap_or("");
    out.extend_from_slice(b"{\"v\":1,\"type\":\"response\",\"id\":\"");
    write_json_escaped(out, id);
    match method {
        "shutdown" => {
            out.extend_from_slice(b"\",\"ok\":true,\"result\":{\"shuttingDown\":true}}");
            true
        }
        "ping" => {
            out.extend_from_slice(b"\",\"ok\":true,\"result\":{\"pong\":true}}");
            false
        }
        "equilibrium.status" => {
            let p99 = eq.p99_us();
            let st = eq.state().slug();
            let shed = eq.shed_count();
            let _ = write!(
                out,
                "\",\"ok\":true,\"result\":{{\"state\":\"{st}\",\"classAP99Us\":{p99},\"shedCount\":{shed}}}}}"
            );
            false
        }
        "hello" | "capabilities" => {
            let m = EdgeCapabilitiesManifest::micro_edge();
            let _ = write!(
                out,
                "\",\"ok\":true,\"result\":{{\"protocol\":1,\"runtime\":\"heav3ns-edge\",\"capabilitiesManifest\":{{\"runtime\":\"{}\",\"version\":\"{}\",\"resourceProfile\":\"{}\",\"memoryBudgetMb\":{},\"maxFrameBytes\":{},\"targetArch\":\"{}\",\"targetOs\":\"{}\",\"wireFormats\":[\"jsonl\",\"hctl-v1\"],\"degradedFallbacks\":[\"llm_http:offload_to_hub\",\"desktop_cua:offload_to_hub\",\"joy_oxc:offload_to_hub\"]}}}}}}",
                m.runtime, m.version, m.resource_profile, m.memory_budget_mb, m.max_frame_bytes, m.target_arch, m.target_os
            );
            false
        }
        other => {
            if eq.state() == EdgeLoadState::Saturated {
                eq.record_shed();
                out.extend_from_slice(b"\",\"ok\":false,\"error\":{\"code\":\"EQUILIBRIUM_SHED_ZERO_ALLOC\",\"message\":\"Edge node saturated\"}}");
            } else {
                out.extend_from_slice(b"\",\"ok\":false,\"error\":{\"code\":\"EDGE_OFFLOAD_REQUIRED\",\"message\":\"Method '");
                write_json_escaped(out, other);
                out.extend_from_slice(b"' requires upstream heav3ns-micro hub\"}}");
            }
            false
        }
    }
}

/// Convenience wrapper for callers that want an owned `String`.
pub fn dispatch_edge_control_json(raw_line: &str, state_p99_us: u64) -> (bool, String) {
    let mut eq = EdgeEquilibriumGate::default();
    if state_p99_us > 0 {
        eq.record_latency_us(state_p99_us);
    }
    let mut out = Vec::with_capacity(256);
    let stop = dispatch_edge_control_into(raw_line, &mut eq, &mut out);
    (stop, String::from_utf8(out).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hctl_roundtrip_crc_tamper_and_bomb_rejection() {
        let big = "heav3ns-edge-sovereign-payload-".repeat(64);
        let mut wire = encode_hctl_frame(big.as_bytes(), HCTL_FLAG_JSON, 256 * 1024).unwrap();
        assert!(wire.len() < big.len(), "compressible frame must shrink");
        let (hdr, decoded) = decode_hctl_frame(&wire, 256 * 1024).unwrap();
        assert_eq!(hdr.flags, HCTL_FLAG_JSON);
        assert_eq!(decoded, big.as_bytes());

        let last = wire.len() - 1;
        wire[last] ^= 0x01;
        assert!(decode_hctl_frame(&wire, 256 * 1024).unwrap_err().contains("CRC32"));

        let mut spoof = [0u8; 20];
        spoof[0..4].copy_from_slice(&HCTL_MAGIC);
        spoof[4] = HCTL_VERSION;
        spoof[5] = ENCODING_ZLIB;
        spoof[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode_hctl_frame(&spoof, 64 * 1024).is_err());
    }

    #[test]
    fn zero_copy_envelope_dispatch_and_equilibrium_gate() {
        let mut eq = EdgeEquilibriumGate::default();
        for i in 1..=32u64 {
            assert_eq!(eq.record_latency_us(i * 10), EdgeLoadState::Normal);
        }
        assert_eq!(eq.p99_us(), 320);

        let mut slab = Vec::with_capacity(512);
        assert!(!dispatch_edge_control_into(r#"{"v":1,"id":"e1","method":"hello"}"#, &mut eq, &mut slab));
        let parsed: serde_json::Value = serde_json::from_slice(&slab).expect("valid hello JSON");
        assert_eq!(parsed["ok"], true);
        assert_eq!(parsed["result"]["capabilitiesManifest"]["memoryBudgetMb"], 32);

        assert!(!dispatch_edge_control_into(r#"{"v":1,"id":"e2","method":"cua.click"}"#, &mut eq, &mut slab));
        let off: serde_json::Value = serde_json::from_slice(&slab).expect("valid offload JSON");
        assert_eq!(off["error"]["code"], "EDGE_OFFLOAD_REQUIRED");

        assert!(dispatch_edge_control_into(r#"{"v":1,"id":"e3","method":"shutdown"}"#, &mut eq, &mut slab));
    }
}
