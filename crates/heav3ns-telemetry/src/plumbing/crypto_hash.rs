// [LAYER: PLUMBING]
//! Pure stateless cryptographic hashing, RFC 2104 HMAC-SHA256, FNV-1a 64, constant-time
//! comparison, and epoch-rotated unlinkable pseudonym derivation (0% I/O).

use sha2::{Digest, Sha256};

const HMAC_BLOCK_LEN: usize = 64;

/// Computes lowercase hex-encoded SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    bytes_to_hex(&digest)
}

/// Computes raw 32-byte RFC 2104 HMAC-SHA256.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block_key = [0u8; HMAC_BLOCK_LEN];
    if key.len() > HMAC_BLOCK_LEN {
        let hashed = Sha256::digest(key);
        block_key[..32].copy_from_slice(&hashed);
    } else {
        block_key[..key.len()].copy_from_slice(key);
    }

    let mut o_key_pad = [0x5cu8; HMAC_BLOCK_LEN];
    let mut i_key_pad = [0x36u8; HMAC_BLOCK_LEN];
    for i in 0..HMAC_BLOCK_LEN {
        o_key_pad[i] ^= block_key[i];
        i_key_pad[i] ^= block_key[i];
    }

    let mut inner = Sha256::new();
    inner.update(i_key_pad);
    inner.update(message);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(o_key_pad);
    outer.update(inner_digest);
    let out = outer.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

/// Computes lowercase hex-encoded RFC 2104 HMAC-SHA256.
pub fn hmac_sha256_hex(key: &[u8], message: &[u8]) -> String {
    bytes_to_hex(&hmac_sha256(key, message))
}

/// Constant-time byte slice equality preventing timing side channels on approval tokens / MACs.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Streaming RFC 2104 HMAC-SHA256 over multiple byte slices (`0` intermediate buffer allocation).
pub fn hmac_sha256_slices(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut block_key = [0u8; HMAC_BLOCK_LEN];
    if key.len() > HMAC_BLOCK_LEN {
        let hashed = Sha256::digest(key);
        block_key[..32].copy_from_slice(&hashed);
    } else {
        block_key[..key.len()].copy_from_slice(key);
    }

    let mut o_key_pad = [0x5cu8; HMAC_BLOCK_LEN];
    let mut i_key_pad = [0x36u8; HMAC_BLOCK_LEN];
    for i in 0..HMAC_BLOCK_LEN {
        o_key_pad[i] ^= block_key[i];
        i_key_pad[i] ^= block_key[i];
    }

    let mut inner = Sha256::new();
    inner.update(i_key_pad);
    for &part in parts {
        inner.update(part);
    }
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(o_key_pad);
    outer.update(inner_digest);
    let out = outer.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

/// Derives an unlinkable, epoch-rotated pseudonym (`<prefix>-<24 hex chars>`) in a single
/// allocation (zero intermediate `Vec`/`String` churn).
pub fn derive_epoch_pseudonym(
    prefix: &str,
    salt: &[u8],
    epoch_id: u64,
    raw_identifier: &str,
) -> String {
    let mut tag_buf = [0u8; 12];
    let mut tag_len = 0usize;
    for b in prefix.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
            tag_buf[tag_len] = b;
            tag_len += 1;
            if tag_len == 12 {
                break;
            }
        }
    }
    let tag: &[u8] = if tag_len == 0 { b"id" } else { &tag_buf[..tag_len] };
    let epoch_le = epoch_id.to_le_bytes();
    let mac = hmac_sha256_slices(
        salt,
        &[b"heav3ns.pseudonym.v1:", &epoch_le, b":", raw_identifier.trim().as_bytes()],
    );
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(tag.len() + 1 + 24);
    for &b in tag {
        out.push(b as char);
    }
    out.push('-');
    for &b in &mac[..12] {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Deterministic 64-bit FNV-1a hash (wire-compatible with GLXB shard partitioning).
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
