// [LAYER: PLUMBING]
//! Pure, stateless Sovereign Agent Keychain primitives (`0% I/O`):
//! - `ZeroizingSecretBytes`: RAII secret buffer wiped with `write_volatile` + compiler fence on drop
//! - `PaddedSecretEnvelope`: isolated per-secret zlib compression -> fixed-bucket CSPRNG-padded frame ->
//!   HKDF-style domain-separated HMAC-SHA256-CTR Encrypt-then-MAC (defeats length-oracle & CRIME/BREACH)
//! - Shape-only blind inspection (`compute_secret_shape`) using keyed HMAC-truncated fingerprints
//!   (never raw SHA-256, never random prefix/suffix leakage)
//! - Seamless `.env` parsing & pasted-secret auto-vaulting detectors
//! - Multi-encoding reflection scrubber (raw, base64, hex lower/upper, URL-encoded, reversed).

use crate::plumbing::compression::{
    compress_winner_take_all, decompress_checked_with_budget, DecompressionBudget, ENCODING_RAW,
};
use crate::plumbing::text_tokens::encode_base64;
use crate::plumbing::titan_firewall::{ct_eq_bytes, hmac_sha256_hex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ops::Deref;
use std::sync::atomic::{compiler_fence, Ordering};

const ENVELOPE_MAGIC: &[u8; 4] = b"HKC1";
const ENVELOPE_HEADER_LEN: usize = 4 + 1 + 4 + 4; // magic(4) + encoding(1) + orig_len(4) + comp_len(4)
const MAX_ENVELOPE_BYTES: usize = 65_536;
const BUCKET_SIZES: &[usize] = &[256, 512, 1024, 2048, 4096, 8192, 16_384, 65_536];

/// Memory-safe secret byte buffer that explicitly overwrites its backing memory with zeros on drop.
pub struct ZeroizingSecretBytes(Vec<u8>);

impl ZeroizingSecretBytes {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn from_string(mut s: String) -> Self {
        let bytes = s.as_bytes().to_vec();
        // Zero original String backing storage before dropping it.
        unsafe {
            let raw = s.as_bytes_mut();
            for b in raw.iter_mut() {
                std::ptr::write_volatile(b, 0);
            }
        }
        compiler_fence(Ordering::SeqCst);
        Self(bytes)
    }

    pub fn as_str_lossy(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.0)
    }

    pub fn as_utf8(&self) -> Result<&str, &'static str> {
        std::str::from_utf8(&self.0).map_err(|_| "SECRET_NOT_VALID_UTF8")
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Deref for ZeroizingSecretBytes {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for ZeroizingSecretBytes {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.0);
    }
}

impl std::fmt::Debug for ZeroizingSecretBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ZeroizingSecretBytes([REDACTED; len={}])", self.0.len())
    }
}

/// Explicitly wipes a mutable byte slice so optimizing compilers cannot elide clearing secret material.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid, exclusively borrowed mutable byte.
        unsafe {
            std::ptr::write_volatile(b, 0);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

/// Authenticated, fixed-bucket padded, individually compressed secret envelope.
/// Ciphertext reveals ONLY the bucket size (`256`, `512`, `1024`, ...), never exact secret length.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaddedSecretEnvelope {
    pub version: u8,
    pub bucket_size: usize,
    pub nonce_hex: String,
    pub ciphertext_b64: String,
    pub mac_hex: String,
}

/// Computes two independent 32-byte subkeys via HMAC-SHA256 domain separation (HKDF-style).
fn derive_slot_keys(master_key: &[u8; 32], slot_id: &str) -> ([u8; 32], [u8; 32]) {
    let enc_hex = hmac_sha256_hex(master_key, format!("heav3ns-kch-enc-v1|{slot_id}").as_bytes());
    let mac_hex = hmac_sha256_hex(master_key, format!("heav3ns-kch-mac-v1|{slot_id}").as_bytes());
    (hex32_to_bytes(&enc_hex), hex32_to_bytes(&mac_hex))
}

/// Derives a deterministic 32-byte stream block for HMAC-SHA256-CTR.
fn hmac_sha256_raw(key: &[u8], msg: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut k_block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(key);
        k_block[..32].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_out = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_out);
    let out = outer.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

fn ctr_xor_in_place(enc_key: &[u8; 32], nonce: &[u8; 16], data: &mut [u8]) {
    let mut counter: u64 = 0;
    let mut offset = 0usize;
    let mut input = [0u8; 24];
    input[..16].copy_from_slice(nonce);
    while offset < data.len() {
        input[16..24].copy_from_slice(&counter.to_be_bytes());
        let mut keystream = hmac_sha256_raw(enc_key, &input);
        let take = (data.len() - offset).min(32);
        for i in 0..take {
            data[offset + i] ^= keystream[i];
        }
        zeroize_bytes(&mut keystream);
        offset += take;
        counter = counter.wrapping_add(1);
    }
}

/// Seals a single secret inside a standalone compressed, fixed-bucket padded, Encrypt-then-MAC envelope.
/// `nonce` (16 bytes) and `pad_bytes` (arbitrary entropy stream) are supplied by the caller's CSPRNG
/// so this plumbing module performs zero I/O.
pub fn seal_secret_envelope(
    master_key: &[u8; 32],
    slot_id: &str,
    plaintext: &[u8],
    nonce: [u8; 16],
    pad_bytes: &[u8],
) -> Result<PaddedSecretEnvelope, String> {
    if plaintext.is_empty() {
        return Err("KEYCHAIN_EMPTY_SECRET: Refusing to seal empty secret".to_string());
    }
    if plaintext.len() > MAX_ENVELOPE_BYTES - ENVELOPE_HEADER_LEN {
        return Err("KEYCHAIN_SECRET_TOO_LARGE: Secret exceeds 64 KiB envelope ceiling".to_string());
    }
    let (encoding, mut comp_bytes) = compress_winner_take_all(plaintext)?;
    let raw_frame_len = ENVELOPE_HEADER_LEN + comp_bytes.len();
    let Some(&bucket_size) = BUCKET_SIZES.iter().find(|&&b| b >= raw_frame_len) else {
        zeroize_bytes(&mut comp_bytes);
        return Err("KEYCHAIN_SECRET_TOO_LARGE: Compressed frame exceeds 64 KiB bucket".to_string());
    };

    let mut frame = Vec::with_capacity(bucket_size);
    frame.extend_from_slice(ENVELOPE_MAGIC);
    frame.push(encoding);
    frame.extend_from_slice(&(plaintext.len() as u32).to_be_bytes());
    frame.extend_from_slice(&(comp_bytes.len() as u32).to_be_bytes());
    frame.extend_from_slice(&comp_bytes);
    zeroize_bytes(&mut comp_bytes);

    // Pad remaining bucket bytes with caller-supplied entropy (falling back to keyed stream if shorter).
    let needed = bucket_size - frame.len();
    if needed > 0 {
        let copy_len = needed.min(pad_bytes.len());
        frame.extend_from_slice(&pad_bytes[..copy_len]);
        let mut extra_counter = 0u64;
        while frame.len() < bucket_size {
            let mut pad_in = [0u8; 24];
            pad_in[..16].copy_from_slice(&nonce);
            pad_in[16..24].copy_from_slice(&extra_counter.to_be_bytes());
            let mut blk = hmac_sha256_raw(master_key, &pad_in);
            let rem = (bucket_size - frame.len()).min(32);
            frame.extend_from_slice(&blk[..rem]);
            zeroize_bytes(&mut blk);
            extra_counter += 1;
        }
    }

    let (mut enc_key, mut mac_key) = derive_slot_keys(master_key, slot_id);
    ctr_xor_in_place(&enc_key, &nonce, &mut frame);
    let mac_hex = compute_envelope_mac(&mac_key, slot_id, &nonce, bucket_size, &frame);
    let ciphertext_b64 = encode_base64(&frame);
    zeroize_bytes(&mut frame);
    zeroize_bytes(&mut enc_key);
    zeroize_bytes(&mut mac_key);

    Ok(PaddedSecretEnvelope {
        version: 1,
        bucket_size,
        nonce_hex: bytes_to_hex(&nonce),
        ciphertext_b64,
        mac_hex,
    })
}

/// Verifies MAC in constant time, binds `slot_id` AAD, decrypts, and bounded-decompresses a sealed envelope.
pub fn unseal_secret_envelope(
    master_key: &[u8; 32],
    slot_id: &str,
    env: &PaddedSecretEnvelope,
) -> Result<ZeroizingSecretBytes, String> {
    if env.version != 1 {
        return Err(format!("KEYCHAIN_UNSUPPORTED_VERSION: {}", env.version));
    }
    let nonce_vec = hex_to_bytes(&env.nonce_hex)?;
    if nonce_vec.len() != 16 {
        return Err("KEYCHAIN_INVALID_NONCE: Expected 16-byte nonce".to_string());
    }
    let mut nonce = [0u8; 16];
    nonce.copy_from_slice(&nonce_vec);

    let mut frame = decode_base64(&env.ciphertext_b64)?;
    if frame.len() != env.bucket_size || !BUCKET_SIZES.contains(&env.bucket_size) {
        zeroize_bytes(&mut frame);
        return Err("KEYCHAIN_INVALID_BUCKET_SIZE: Ciphertext length mismatch".to_string());
    }

    let (mut enc_key, mut mac_key) = derive_slot_keys(master_key, slot_id);
    let expected_mac = compute_envelope_mac(&mac_key, slot_id, &nonce, env.bucket_size, &frame);
    if !ct_eq_bytes(expected_mac.as_bytes(), env.mac_hex.as_bytes()) {
        zeroize_bytes(&mut frame);
        zeroize_bytes(&mut enc_key);
        zeroize_bytes(&mut mac_key);
        return Err("KEYCHAIN_MAC_VERIFICATION_FAILED: Envelope tampered or wrong slot/key".to_string());
    }

    ctr_xor_in_place(&enc_key, &nonce, &mut frame);
    zeroize_bytes(&mut enc_key);
    zeroize_bytes(&mut mac_key);

    if frame.len() < ENVELOPE_HEADER_LEN || &frame[..4] != ENVELOPE_MAGIC {
        zeroize_bytes(&mut frame);
        return Err("KEYCHAIN_CORRUPT_HEADER: Invalid HKC1 envelope magic".to_string());
    }
    let encoding = frame[4];
    let orig_len = u32::from_be_bytes([frame[5], frame[6], frame[7], frame[8]]) as usize;
    let comp_len = u32::from_be_bytes([frame[9], frame[10], frame[11], frame[12]]) as usize;
    if orig_len == 0
        || orig_len > MAX_ENVELOPE_BYTES
        || ENVELOPE_HEADER_LEN + comp_len > frame.len()
    {
        zeroize_bytes(&mut frame);
        return Err("KEYCHAIN_CORRUPT_LENGTHS: Frame length bounds invalid".to_string());
    }
    let payload = &frame[ENVELOPE_HEADER_LEN..ENVELOPE_HEADER_LEN + comp_len];
    let plain = if encoding == ENCODING_RAW {
        if comp_len != orig_len {
            zeroize_bytes(&mut frame);
            return Err("KEYCHAIN_CORRUPT_RAW_LEN: Raw payload size mismatch".to_string());
        }
        payload.to_vec()
    } else {
        let budget = DecompressionBudget {
            max_uncompressed_bytes: MAX_ENVELOPE_BYTES,
            // Hard output ceiling is 64 KiB (zero OOM/bomb risk), while allowing real-world
            // repetitive PDF/text chunks that compress > 100x with zlib.
            max_expansion_ratio: 1024,
        };
        match decompress_checked_with_budget(encoding, orig_len, payload, budget) {
            Ok(out) => out,
            Err(e) => {
                zeroize_bytes(&mut frame);
                return Err(format!("KEYCHAIN_DECOMPRESS_FAILED: {e}"));
            }
        }
    };
    zeroize_bytes(&mut frame);
    Ok(ZeroizingSecretBytes::new(plain))
}

fn compute_envelope_mac(
    mac_key: &[u8; 32],
    slot_id: &str,
    nonce: &[u8; 16],
    bucket_size: usize,
    ciphertext: &[u8],
) -> String {
    let mut msg = Vec::with_capacity(64 + slot_id.len() + ciphertext.len());
    msg.extend_from_slice(ENVELOPE_MAGIC);
    msg.extend_from_slice(slot_id.as_bytes());
    msg.push(b'|');
    msg.extend_from_slice(nonce);
    msg.extend_from_slice(&(bucket_size as u32).to_be_bytes());
    msg.extend_from_slice(ciphertext);
    hmac_sha256_hex(mac_key, &msg)
}

/// Pure structural shape summary returned to agents instead of secret plaintext.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawSecretShape {
    pub format_kind: String,
    pub pattern_mask: String,
    pub length: usize,
    pub bucket_size: usize,
    pub entropy_bucket_bits: u32,
    pub charset_summary: String,
    pub keyed_fingerprint: String,
}

/// Classifies the shape of a secret without exposing random body characters or raw SHA-256 digests.
pub fn compute_secret_shape(
    plaintext: &str,
    shape_mac_key: &[u8; 32],
    bucket_size: usize,
) -> RawSecretShape {
    let trimmed = plaintext.trim();
    let len = trimmed.len();
    let (kind, mask) = classify_secret_format(trimmed);
    let has_upper = trimmed.chars().any(|c| c.is_ascii_uppercase());
    let has_lower = trimmed.chars().any(|c| c.is_ascii_lowercase());
    let has_digit = trimmed.chars().any(|c| c.is_ascii_digit());
    let has_punct = trimmed.chars().any(|c| !c.is_ascii_alphanumeric());
    let mut classes = Vec::new();
    if has_upper {
        classes.push("upper");
    }
    if has_lower {
        classes.push("lower");
    }
    if has_digit {
        classes.push("digit");
    }
    if has_punct {
        classes.push("symbol");
    }
    let raw_entropy = shannon_entropy_bits(trimmed);
    // Quantize entropy to 4-bit buckets so shape stays useful without leaking exact secret traits.
    let entropy_bucket_bits = ((raw_entropy / 4.0).round() * 4.0).clamp(0.0, 256.0) as u32;
    let fp_full = hmac_sha256_hex(shape_mac_key, trimmed.as_bytes());
    RawSecretShape {
        format_kind: kind.to_string(),
        pattern_mask: mask,
        length: len,
        bucket_size,
        entropy_bucket_bits,
        charset_summary: if classes.is_empty() {
            "empty".to_string()
        } else {
            classes.join("+")
        },
        keyed_fingerprint: fp_full[..8].to_string(),
    }
}

fn classify_secret_format(s: &str) -> (&'static str, String) {
    let len = s.len();
    if s.contains("BEGIN RSA PRIVATE KEY")
        || s.contains("BEGIN OPENSSH PRIVATE KEY")
        || s.contains("BEGIN EC PRIVATE KEY")
        || s.contains("BEGIN PRIVATE KEY")
    {
        return ("pem_private_key", format!("-----BEGIN ... PRIVATE KEY----- ({len} chars)"));
    }
    if s.starts_with("sk-proj-") {
        return ("openai_project_api_key", format!("sk-proj-<{} chars>", len.saturating_sub(8)));
    }
    if s.starts_with("sk-ant-") {
        return ("anthropic_api_key", format!("sk-ant-<{} chars>", len.saturating_sub(7)));
    }
    if s.starts_with("sk_live_") || s.starts_with("sk_test_") {
        let p = &s[..8];
        return ("stripe_secret_key", format!("{p}<{} chars>", len.saturating_sub(8)));
    }
    if s.starts_with("sk-") && len >= 20 {
        return ("openai_api_key", format!("sk-<{} chars>", len.saturating_sub(3)));
    }
    if s.starts_with("ghp_") || s.starts_with("gho_") || s.starts_with("github_pat_") {
        let p = s.split('_').next().unwrap_or("gh");
        return ("github_token", format!("{p}_<{} chars>", len.saturating_sub(p.len() + 1)));
    }
    if s.starts_with("AKIA") && len >= 16 {
        return ("aws_access_key_id", format!("AKIA<{} chars>", len.saturating_sub(4)));
    }
    if s.starts_with("xoxb-") || s.starts_with("xoxp-") {
        let p = &s[..5];
        return ("slack_token", format!("{p}<{} chars>", len.saturating_sub(5)));
    }
    if s.starts_with("AIzaSy") && len >= 30 {
        return ("google_api_key", format!("AIzaSy<{} chars>", len.saturating_sub(6)));
    }
    if s.starts_with("eyJ") && s.matches('.').count() == 2 {
        return ("jwt_bearer", format!("jwt:<header.payload.sig; {len} chars>"));
    }
    for scheme in ["postgres://", "postgresql://", "mysql://", "redis://", "mongodb://", "mongodb+srv://"] {
        if s.starts_with(scheme) {
            return ("database_connection_uri", format!("{scheme}<credentials@host; {len} chars>"));
        }
    }
    if s.contains('@') && !s.contains(' ') && s.contains('.') && !s.contains("://") {
        return ("email_address", format!("<local>@<domain> ({len} chars)"));
    }
    ("opaque_secret", format!("<redacted; {len} chars>"))
}

fn shannon_entropy_bits(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let mut counts = [0usize; 256];
    let bytes = s.as_bytes();
    for &b in bytes {
        counts[b as usize] += 1;
    }
    let total = bytes.len() as f64;
    let mut h = 0.0;
    for c in counts {
        if c > 0 {
            let p = c as f64 / total;
            h -= p * p.log2();
        }
    }
    h * total
}

/// Returns `true` when `path` targets a secret `.env` file (excluding safe templates like `.env.example`).
pub fn is_secret_env_path(path: &str) -> bool {
    let norm = path.trim().replace('\\', "/").to_ascii_lowercase();
    let base = norm.rsplit('/').next().unwrap_or(&norm);
    if matches!(
        base,
        ".env.example" | ".env.sample" | ".env.template" | ".env.dist" | "env.example"
    ) {
        return false;
    }
    base == ".env"
        || base.starts_with(".env.")
        || base.ends_with(".env")
        || matches!(base, ".npmrc" | ".pypirc" | ".netrc" | ".git-credentials")
}

/// Parses non-empty `KEY=VALUE` pairs from `.env` text (handling optional `export ` and quotes).
pub fn parse_env_secret_entries(content: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let stripped = trimmed
            .strip_prefix("export ")
            .unwrap_or(trimmed)
            .trim();
        let Some((raw_k, raw_v)) = stripped.split_once('=') else {
            continue;
        };
        let key = raw_k.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let mut val = raw_v.trim().to_string();
        if val.len() >= 2
            && ((val.starts_with('"') && val.ends_with('"'))
                || (val.starts_with('\'') && val.ends_with('\'')))
        {
            val = val[1..val.len() - 1].to_string();
        }
        if !val.is_empty() {
            out.push((key.to_string(), val));
        }
    }
    out
}

/// Candidate pasted secret span found in user chat text for seamless auto-vaulting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedPastedSecret {
    pub start: usize,
    pub end: usize,
    pub suggested_name: String,
    pub value: String,
}

/// Detects pasted secrets (API keys, PEM blocks, JWTs, credentialed DB URIs, `SECRET_KEY=...`)
/// inside a user prompt so they can be auto-vaulted transparently without treating user pastes as incidents.
pub fn scan_pasted_secrets(text: &str) -> Vec<DetectedPastedSecret> {
    let mut found = Vec::new();

    // 1. Multi-line PEM private key blocks
    for marker in [
        // meow-trust-ignore: SEC-001 reason="PEM header detector marker literal, not a private key" owner="heav3ns-team"
        "-----BEGIN RSA PRIVATE KEY-----",
        // meow-trust-ignore: SEC-001 reason="PEM header detector marker literal, not a private key" owner="heav3ns-team"
        "-----BEGIN OPENSSH PRIVATE KEY-----",
        // meow-trust-ignore: SEC-001 reason="PEM header detector marker literal, not a private key" owner="heav3ns-team"
        "-----BEGIN EC PRIVATE KEY-----",
        // meow-trust-ignore: SEC-001 reason="PEM header detector marker literal, not a private key" owner="heav3ns-team"
        "-----BEGIN PRIVATE KEY-----",
    ] {
        let end_marker = marker.replace("BEGIN", "END");
        let mut from = 0usize;
        while let Some(rel_s) = text[from..].find(marker) {
            let start = from + rel_s;
            if let Some(rel_e) = text[start..].find(&end_marker) {
                let end = start + rel_e + end_marker.len();
                found.push(DetectedPastedSecret {
                    start,
                    end,
                    suggested_name: "PEM_PRIVATE_KEY".to_string(),
                    value: text[start..end].to_string(),
                });
                from = end;
            } else {
                break;
            }
        }
    }

    // 2. Token prefixes & JWTs & credentialed DB URIs (token-level scan preserving byte offsets)
    let mut idx = 0usize;
    let bytes = text.as_bytes();
    while idx < bytes.len() {
        if bytes[idx].is_ascii_whitespace()
            || matches!(
                bytes[idx],
                b'"' | b'\'' | b'`' | b'<' | b'>' | b',' | b';' | b')' | b'('
            )
        {
            idx += 1;
            continue;
        }
        let start = idx;
        while idx < bytes.len()
            && !bytes[idx].is_ascii_whitespace()
            && !matches!(
                bytes[idx],
                b'"' | b'\'' | b'`' | b',' | b';' | b')' | b'(' | b'>' | b'<'
            )
        {
            idx += 1;
        }
        let end = idx;
        if end == start {
            idx += 1;
            continue;
        }
        if overlaps_any(&found, start, end) {
            continue;
        }
        let tok = &text[start..end];
        // Handle inline `KEY=SECRET` form
        if let Some((k, v)) = tok.split_once('=') {
            let k_up = k.to_ascii_uppercase();
            if is_secret_env_key_name(&k_up) && v.len() >= 8 && !v.starts_with("kch://") {
                let v_start = start + k.len() + 1;
                found.push(DetectedPastedSecret {
                    start: v_start,
                    end,
                    suggested_name: k_up,
                    value: v.to_string(),
                });
                continue;
            }
        }
        if is_high_confidence_secret_token(tok) {
            let (kind, _) = classify_secret_format(tok);
            found.push(DetectedPastedSecret {
                start,
                end,
                suggested_name: kind.to_ascii_uppercase(),
                value: tok.to_string(),
            });
        }
    }

    found.sort_by_key(|d| d.start);
    found
}

fn is_secret_env_key_name(k_up: &str) -> bool {
    [
        "API_KEY",
        "SECRET",
        "TOKEN",
        "PASSWORD",
        "PASSWD",
        "PRIVATE_KEY",
        "ACCESS_KEY",
        "CLIENT_SECRET",
        "AUTH_TOKEN",
        "DATABASE_URL",
        "WEBHOOK_SECRET",
        "SIGNING_KEY",
    ]
    .iter()
    .any(|frag| k_up.contains(frag))
}

fn is_high_confidence_secret_token(tok: &str) -> bool {
    if tok.starts_with("kch://") {
        return false;
    }
    for prefix in [
        "sk-proj-",
        "sk-ant-",
        "sk_live_",
        "sk_test_",
        "sk-",
        "ghp_",
        "gho_",
        "github_pat_",
        "AKIA",
        "xoxb-",
        "xoxp-",
        "AIzaSy",
    ] {
        if let Some(tail) = tok.strip_prefix(prefix) {
            let min_len = if prefix == "AKIA" { 16 } else { 14 };
            if tail.len() >= min_len
                && tail
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return true;
            }
        }
    }
    if tok.starts_with("eyJ") && tok.matches('.').count() == 2 && tok.len() >= 40 {
        return true;
    }
    for scheme in ["postgres://", "postgresql://", "mysql://", "redis://", "mongodb://", "mongodb+srv://"] {
        if let Some(rest) = tok.strip_prefix(scheme) {
            if let Some((userinfo, _)) = rest.split_once('@') {
                if userinfo.contains(':') && !userinfo.ends_with(":<redacted>") {
                    return true;
                }
            }
        }
    }
    false
}

fn overlaps_any(list: &[DetectedPastedSecret], start: usize, end: usize) -> bool {
    list.iter().any(|d| start < d.end && end > d.start)
}

/// Scrubs raw, base64, hex (lower/upper), URL-encoded, and reversed reflections of active secrets
/// from tool stdout/stderr/logs before anything reaches an LLM or session history.
pub fn scrub_secret_reflections(input: &str, secrets: &[(String, String, String)]) -> String {
    if input.is_empty() || secrets.is_empty() {
        return input.to_string();
    }
    let mut out = input.to_string();
    for (handle, shape_kind, plain) in secrets {
        if plain.len() < 8 {
            continue;
        }
        let replacement = format!("[VAULTED: {handle} shape={shape_kind} len={}]", plain.len());
        if out.contains(plain.as_str()) {
            out = out.replace(plain.as_str(), &replacement);
        }
        let b64 = encode_base64(plain.as_bytes());
        if b64.len() >= 12 && out.contains(&b64) {
            out = out.replace(&b64, &replacement);
        }
        let hex_l = bytes_to_hex(plain.as_bytes());
        if hex_l.len() >= 16 && out.contains(&hex_l) {
            out = out.replace(&hex_l, &replacement);
        }
        let hex_u = hex_l.to_ascii_uppercase();
        if hex_u.len() >= 16 && out.contains(&hex_u) {
            out = out.replace(&hex_u, &replacement);
        }
        let url_enc = url_encode_minimal(plain);
        if url_enc != *plain && url_enc.len() >= 10 && out.contains(&url_enc) {
            out = out.replace(&url_enc, &replacement);
        }
        let rev: String = plain.chars().rev().collect();
        if rev.len() >= 10 && rev != *plain && out.contains(&rev) {
            out = out.replace(&rev, &replacement);
        }
    }
    out
}

fn url_encode_minimal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX_UPPER[(b >> 4) as usize] as char);
            out.push(HEX_UPPER[(b & 0x0f) as usize] as char);
        }
    }
    out
}

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";
const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX_LOWER[(b >> 4) as usize] as char);
        out.push(HEX_LOWER[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_to_bytes(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("KEYCHAIN_INVALID_HEX".to_string());
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    for pair in hex.as_bytes().chunks(2) {
        let s = std::str::from_utf8(pair).map_err(|_| "KEYCHAIN_INVALID_HEX")?;
        let b = u8::from_str_radix(s, 16).map_err(|_| "KEYCHAIN_INVALID_HEX")?;
        out.push(b);
    }
    Ok(out)
}

fn hex32_to_bytes(hex: &str) -> [u8; 32] {
    let mut arr = [0u8; 32];
    if let Ok(v) = hex_to_bytes(hex) {
        let take = v.len().min(32);
        arr[..take].copy_from_slice(&v[..take]);
    }
    arr
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err("KEYCHAIN_INVALID_BASE64".to_string());
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.chunks(4) {
        let a = b64_val(chunk[0])?;
        let b = b64_val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = b64_val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = b64_val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

fn b64_val(b: u8) -> Result<u8, String> {
    match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err("KEYCHAIN_INVALID_BASE64_CHAR".to_string()),
    }
}
