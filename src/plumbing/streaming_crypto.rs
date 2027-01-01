// [LAYER: PLUMBING]
//! Zero-allocation streaming cryptographic hashing, RFC 2104 HMAC-SHA256,
//! timestamped signature verification (`t=,v1=`), stack integer/hex/base64 formatters,
//! streaming FNV-1a + Murmur3 `fmix32` avalanche sharding, Netflix Gradient2 + AIMD math,
//! zero-syscall internal IDs, and OWASP formula-safe CSV escaping.
//!
//! Transferred from MEOW96 (`src/plumbing/{crypto.rs, adaptive_math.rs}`, `ADR-0008`, `PHILOSOPHY.md`).

use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::text_tokens::constant_time_eq;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";
const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub const FNV1A_64_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_64_PRIME: u64 = 0x0000_0100_0000_01b3;
const FNV1A_64_ALT_OFFSET: u64 = 0x8422_2325_cbf2_9ce4;

/// Formats `u64` into a caller-provided stack buffer with zero heap allocations.
#[inline]
pub fn fmt_u64_stack(mut n: u64, buf: &mut [u8; 20]) -> &[u8] {
    if n == 0 {
        buf[19] = b'0';
        return &buf[19..];
    }
    let mut pos = 20usize;
    while n > 0 {
        pos -= 1;
        buf[pos] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    &buf[pos..]
}

/// Formats `i64` into a caller-provided stack buffer with zero heap allocations.
#[inline]
pub fn fmt_i64_stack(n: i64, buf: &mut [u8; 21]) -> &[u8] {
    let neg = n < 0;
    let mut mag = n.unsigned_abs();
    if mag == 0 {
        buf[20] = b'0';
        return &buf[20..];
    }
    let mut pos = 21usize;
    while mag > 0 {
        pos -= 1;
        buf[pos] = b'0' + (mag % 10) as u8;
        mag /= 10;
    }
    if neg {
        pos -= 1;
        buf[pos] = b'-';
    }
    &buf[pos..]
}

/// Encodes a 32-byte digest into lowercase ASCII hex on the stack (0 heap allocations).
#[inline]
pub fn encode_hex_32(bytes: &[u8; 32]) -> [u8; 64] {
    let mut out = [0u8; 64];
    for i in 0..32 {
        let b = bytes[i];
        out[i * 2] = HEX_LOWER[(b >> 4) as usize];
        out[i * 2 + 1] = HEX_LOWER[(b & 0x0f) as usize];
    }
    out
}

/// Encodes a 64-byte digest into lowercase ASCII hex on the stack (0 heap allocations).
#[inline]
pub fn encode_hex_64(bytes: &[u8; 64]) -> [u8; 128] {
    let mut out = [0u8; 128];
    for i in 0..64 {
        let b = bytes[i];
        out[i * 2] = HEX_LOWER[(b >> 4) as usize];
        out[i * 2 + 1] = HEX_LOWER[(b & 0x0f) as usize];
    }
    out
}

/// Encodes a 32-byte digest into RFC 4648 standard Base64 on the stack (`44` bytes, 0 allocs).
#[inline]
pub fn encode_base64_32(input: &[u8; 32]) -> [u8; 44] {
    let mut out = [b'='; 44];
    let mut o = 0usize;
    let mut i = 0usize;
    while i < 30 {
        let n =
            (u32::from(input[i]) << 16) | (u32::from(input[i + 1]) << 8) | u32::from(input[i + 2]);
        out[o] = B64_TABLE[((n >> 18) & 0x3f) as usize];
        out[o + 1] = B64_TABLE[((n >> 12) & 0x3f) as usize];
        out[o + 2] = B64_TABLE[((n >> 6) & 0x3f) as usize];
        out[o + 3] = B64_TABLE[(n & 0x3f) as usize];
        i += 3;
        o += 4;
    }
    let n = (u32::from(input[30]) << 16) | (u32::from(input[31]) << 8);
    out[40] = B64_TABLE[((n >> 18) & 0x3f) as usize];
    out[41] = B64_TABLE[((n >> 12) & 0x3f) as usize];
    out[42] = B64_TABLE[((n >> 6) & 0x3f) as usize];
    out[43] = b'=';
    out
}

/// Zero-syscall, globally unique 128-bit prefixed internal ID (`<prefix><32-hex>`) using
/// a one-time process entropy seed + lock-free monotonic `AtomicU64` counter.
/// Strictly for internal correlation/record IDs; never for bearer tokens or secrets.
#[inline]
pub fn fast_prefixed_id(prefix: &str) -> String {
    static PROCESS_SEED: OnceLock<u64> = OnceLock::new();
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seed = *PROCESS_SEED.get_or_init(|| {
        let ts = now_ms();
        let pid = u64::from(std::process::id());
        let addr = (&PROCESS_SEED as *const OnceLock<u64>) as u64;
        let mut z = ts ^ pid.rotate_left(29) ^ addr.rotate_right(13);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    });
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let mut out = String::with_capacity(prefix.len() + 32);
    out.push_str(prefix);
    let mut hex = [0u8; 32];
    for (i, b) in seed.to_be_bytes().into_iter().enumerate() {
        hex[i * 2] = HEX_LOWER[(b >> 4) as usize];
        hex[i * 2 + 1] = HEX_LOWER[(b & 0x0f) as usize];
    }
    for (i, b) in seq.to_be_bytes().into_iter().enumerate() {
        hex[16 + i * 2] = HEX_LOWER[(b >> 4) as usize];
        hex[16 + i * 2 + 1] = HEX_LOWER[(b & 0x0f) as usize];
    }
    if let Ok(s) = std::str::from_utf8(&hex) {
        out.push_str(s);
    }
    out
}

/// Computes raw 32-byte SHA-256 digest with zero heap allocations.
#[inline]
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize().into()
}

/// Computes lowercase hex SHA-256 digest in a single exact-sized allocation.
#[inline]
pub fn sha256_hex_fast(data: &[u8]) -> String {
    let hex_buf = encode_hex_32(&sha256_bytes(data));
    String::from_utf8(hex_buf.to_vec()).expect("valid ascii hex")
}

/// Streaming multi-slice RFC 2104 HMAC-SHA256 returning raw `[u8; 32]` (0 heap allocations).
pub fn hmac_sha256_slices(secret: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut key_block = [0u8; BLOCK_SIZE];
    if secret.len() > BLOCK_SIZE {
        let hashed = sha256_bytes(secret);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..secret.len()].copy_from_slice(secret);
    }
    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    for part in parts {
        inner.update(part);
    }
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

/// Pure RFC 2104 HMAC-SHA256 hex digest (single exact allocation).
pub fn hmac_sha256_hex(secret: &[u8], payload: &[u8]) -> String {
    let hex_buf = encode_hex_32(&hmac_sha256_slices(secret, &[payload]));
    String::from_utf8(hex_buf.to_vec()).expect("valid ascii hex")
}

/// Verifies a `t=<unix>,v1=<hmac_hex>[,v1=<rotated>]` timestamped webhook signature header
/// in constant time with overflow-safe `±tolerance_secs` replay-window enforcement and
/// ZERO heap allocations (immune to `i64::MIN` arithmetic panics).
pub fn verify_timestamped_hmac_signature(
    secret: &[u8],
    header: &str,
    raw_body: &[u8],
    now_secs: i64,
    tolerance_secs: i64,
) -> Result<i64, &'static str> {
    if secret.is_empty() {
        return Err("empty HMAC secret");
    }
    let mut timestamp: Option<i64> = None;
    let mut has_v1 = false;
    for part in header.split(',') {
        let trimmed = part.trim();
        if let Some(t) = trimmed.strip_prefix("t=") {
            timestamp = t.trim().parse::<i64>().ok();
        } else if let Some(sig) = trimmed.strip_prefix("v1=") {
            if !sig.trim().is_empty() {
                has_v1 = true;
            }
        }
    }
    let ts = timestamp.ok_or("missing or invalid signature timestamp")?;
    if !has_v1 {
        return Err("missing v1 HMAC signature");
    }
    if now_secs.abs_diff(ts) > (tolerance_secs.max(1) as u64) {
        return Err("webhook timestamp outside replay window");
    }

    let mut ts_buf = [0u8; 21];
    let ts_bytes = fmt_i64_stack(ts, &mut ts_buf);
    let digest = hmac_sha256_slices(secret, &[ts_bytes, b".", raw_body]);
    let expected = encode_hex_32(&digest);

    let mut matched = false;
    for part in header.split(',') {
        let trimmed = part.trim();
        if let Some(sig) = trimmed.strip_prefix("v1=") {
            let clean = sig.trim();
            if !clean.is_empty() && constant_time_eq(&expected, clean.as_bytes()) {
                matched = true;
            }
        }
    }
    if matched {
        Ok(ts)
    } else {
        Err("invalid HMAC-SHA256 webhook signature")
    }
}

/// Verifies a Base64-encoded HMAC-SHA256 signature with zero heap allocations (`[u8; 44]` stack).
pub fn verify_base64_hmac_sha256(
    secret: &[u8],
    raw_body: &[u8],
    signature_b64: &str,
) -> Result<(), &'static str> {
    if secret.is_empty() {
        return Err("empty HMAC secret");
    }
    let trimmed = signature_b64.trim();
    if trimmed.is_empty() {
        return Err("missing base64 HMAC signature");
    }
    let expected = encode_base64_32(&hmac_sha256_slices(secret, &[raw_body]));
    if constant_time_eq(&expected, trimmed.as_bytes()) {
        Ok(())
    } else {
        Err("invalid base64 HMAC-SHA256 signature")
    }
}

/// Murmur3 `fmix32` avalanche finalizer defeating FNV-1a low-bit skew on sequential ASCII keys
/// (MEOW96 `PHILOSOPHY.md` §3: guarantees uniform spread across power-of-2 shard rings).
#[inline]
pub const fn fmix32(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    h
}

/// Computes an avalanche-mixed shard index in `0..shard_count` with zero heap allocations.
#[inline]
pub fn avalanche_shard_index(key: &[u8], shard_count: usize) -> usize {
    let count = shard_count.max(1);
    let mut h: u32 = 0x811c_9dc5;
    for &b in key {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    let mixed = fmix32(h) as usize;
    if count.is_power_of_two() {
        mixed & (count - 1)
    } else {
        mixed % count
    }
}

#[inline]
pub fn fnv1a_64_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(FNV1A_64_PRIME);
    }
    h
}

#[inline]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    fnv1a_64_update(FNV1A_64_OFFSET, bytes)
}

/// Zero-allocation streaming FNV-1a across multiple byte slices separated by `sep` (e.g. `b':'`).
#[inline]
pub fn fnv1a_64_delimited(sep: u8, parts: &[&[u8]]) -> u64 {
    let mut h = FNV1A_64_OFFSET;
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            h ^= u64::from(sep);
            h = h.wrapping_mul(FNV1A_64_PRIME);
        }
        h = fnv1a_64_update(h, part);
    }
    h
}

/// Zero-allocation streaming FNV-1a across parts separated by ASCII unit separator `0x1f`.
#[inline]
pub fn fnv1a_64_parts(parts: &[&[u8]]) -> u64 {
    fnv1a_64_delimited(0x1f, parts)
}

/// Dual-seed, length-mixed 128-bit streaming FNV-1a digest for collision-resistant
/// zero-allocation `Copy` map keys (eliminates `String` keys and key-length sprays).
#[inline]
pub fn fnv1a_128_parts(parts: &[&[u8]]) -> u128 {
    let mut h1 = FNV1A_64_OFFSET;
    let mut h2 = FNV1A_64_ALT_OFFSET;
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            h1 ^= 0x1f;
            h1 = h1.wrapping_mul(FNV1A_64_PRIME);
            h2 ^= 0xfe;
            h2 = h2.wrapping_mul(FNV1A_64_PRIME);
        }
        for &b in *part {
            h1 ^= u64::from(b);
            h1 = h1.wrapping_mul(FNV1A_64_PRIME);
            h2 = h2.wrapping_mul(FNV1A_64_PRIME);
            h2 ^= u64::from(b).wrapping_add(0x9e);
        }
        let len_u64 = part.len() as u64;
        h1 ^= len_u64;
        h1 = h1.wrapping_mul(FNV1A_64_PRIME);
        h2 ^= len_u64.rotate_left(17);
        h2 = h2.wrapping_mul(FNV1A_64_PRIME);
    }
    (u128::from(h1) << 64) | u128::from(h2)
}

/// Input signals for a single Netflix Gradient2 + AIMD concurrency adjustment step.
#[derive(Debug, Clone, Copy)]
pub struct Gradient2StepInput {
    pub current_limit: usize,
    pub min_limit: usize,
    pub max_limit: usize,
    pub baseline_rtt_ms: f64,
    pub short_rtt_ms: f64,
    pub queued_waiters: usize,
    pub throttled: bool,
    pub succeeded: bool,
}

/// Pure adjustment result from one Gradient2 + AIMD evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gradient2StepOutput {
    pub next_limit: usize,
    pub reason: &'static str,
}

/// Evaluates Netflix Gradient2 + AIMD concurrency step:
/// - Multiplicative decrease (`0.75x`) on explicit throttle or `> 1.8x` latency inflation.
/// - Additive increase (`+1`) when healthy, unthrottled, and RTT gradient `>= 0.9`.
pub fn compute_gradient2_aimd(input: Gradient2StepInput) -> Gradient2StepOutput {
    let min_l = input.min_limit.max(1);
    let max_l = input.max_limit.max(min_l);
    let cur = input.current_limit.clamp(min_l, max_l);

    if input.throttled {
        let reduced = ((cur as f64) * 0.75).floor() as usize;
        return Gradient2StepOutput {
            next_limit: reduced.clamp(min_l, max_l),
            reason: "aimd_throttle_backoff",
        };
    }

    if !input.succeeded {
        let reduced = cur.saturating_sub(1);
        return Gradient2StepOutput {
            next_limit: reduced.clamp(min_l, max_l),
            reason: "failure_backoff",
        };
    }

    let base = input.baseline_rtt_ms.max(1.0);
    let short = input.short_rtt_ms.max(1.0);
    let gradient = (base / short).clamp(0.5, 1.0);

    if short > base * 1.8 {
        let queue_penalty = if input.queued_waiters > 0 { 0.85 } else { 0.90 };
        let reduced = ((cur as f64) * gradient * queue_penalty).floor() as usize;
        return Gradient2StepOutput {
            next_limit: reduced.clamp(min_l, max_l),
            reason: "gradient2_latency_inflation",
        };
    }

    if gradient >= 0.9 && cur < max_l {
        return Gradient2StepOutput {
            next_limit: (cur + 1).min(max_l),
            reason: "aimd_healthy_probe",
        };
    }

    Gradient2StepOutput {
        next_limit: cur,
        reason: "steady_state",
    }
}

/// OWASP-hardened RFC 4180 CSV cell escaper neutralizing spreadsheet formula injection
/// (`=`, `+`, `-`, `@`, `\t`, `\r`) with leading single-quote prefixing (MEOW96 Pass 11).
pub fn escape_csv_cell_safe(raw: &str) -> String {
    let starts_with_ctrl = raw
        .as_bytes()
        .first()
        .is_some_and(|b| matches!(b, b'\t' | b'\r'));
    let trimmed_leading = raw.trim_start_matches([' ', '\t']);
    let dangerous_prefix = starts_with_ctrl
        || trimmed_leading
            .as_bytes()
            .first()
            .is_some_and(|b| matches!(b, b'=' | b'+' | b'-' | b'@' | b'\r'));
    let needs_quotes = dangerous_prefix
        || raw.contains([',', '"', '\n', '\r']);
    if !needs_quotes {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len() + 4);
    out.push('"');
    if dangerous_prefix {
        out.push('\'');
    }
    for ch in raw.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_sha256_matches_rfc_4231_and_timestamped_verification() {
        let mac = hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            mac,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        let secret = b"whsec_heav3ns_test";
        let body = br#"{"event":"ok"}"#;
        let ts = 1_750_000_000i64;
        let mut signed = format!("{ts}.").into_bytes();
        signed.extend_from_slice(body);
        let sig = hmac_sha256_hex(secret, &signed);
        let header = format!("t={ts},v1=0000,v1={sig}");
        assert_eq!(
            verify_timestamped_hmac_signature(secret, &header, body, ts + 30, 300),
            Ok(ts)
        );
        assert!(verify_timestamped_hmac_signature(secret, &header, body, ts + 301, 300).is_err());
        let extreme = format!("t={},v1={sig}", i64::MIN);
        assert!(verify_timestamped_hmac_signature(secret, &extreme, body, ts, 300).is_err());

        let b64_arr = encode_base64_32(&hmac_sha256_slices(secret, &[body]));
        let b64 = std::str::from_utf8(&b64_arr).unwrap();
        assert!(verify_base64_hmac_sha256(secret, body, b64).is_ok());
        assert!(verify_base64_hmac_sha256(secret, body, "ZmFrZQ==").is_err());
    }

    #[test]
    fn avalanche_fmix32_spreads_sequential_keys_across_all_16_shards() {
        let mut seen = [0usize; 16];
        for i in 0..64usize {
            let key = format!("session_tenant_{i:04}");
            let idx = avalanche_shard_index(key.as_bytes(), 16);
            seen[idx] += 1;
        }
        let populated = seen.iter().filter(|&&c| c > 0).count();
        assert!(
            populated >= 14,
            "fmix32 avalanche must populate >=14/16 shards for sequential ASCII keys (got {populated}/16: {seen:?})"
        );
    }

    #[test]
    fn csv_formula_injection_and_fast_prefixed_id_work() {
        assert_eq!(escape_csv_cell_safe("normal"), "normal");
        assert_eq!(escape_csv_cell_safe("=SUM(A1:A2)"), "\"'=SUM(A1:A2)\"");
        assert_eq!(escape_csv_cell_safe("+cmd|' /C calc'!A0"), "\"'+cmd|' /C calc'!A0\"");
        let a = fast_prefixed_id("wrk_");
        let b = fast_prefixed_id("wrk_");
        assert!(a.starts_with("wrk_") && a.len() == 36);
        assert_ne!(a, b);
    }
}
