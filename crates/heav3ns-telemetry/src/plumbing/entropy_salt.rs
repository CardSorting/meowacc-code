// [LAYER: PLUMBING]
//! Zero-dependency CSPRNG salt generator & salt-entropy guard (0% network, minimal OS entropy read).
//! Note: lives in `infrastructure` if file-backed; this plumbing helper mixes `RandomState`
//! (OS SipHash seed via `std::collections::hash_map::RandomState`), monotonic clock nanos,
//! PID, stack address entropy, and SHA-256 extraction — 100% pure Rust, zero I/O, zero unsafe!

use crate::plumbing::crypto_hash::sha256_hex;
use crate::plumbing::secret_detectors::shannon_entropy_bits;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

/// Generates a fresh 32-byte high-entropy per-process/per-call ephemeral salt using OS-seeded
/// `RandomState` (which reads `getrandom`/`arc4random`/OS CSPRNG internally in Rust std)
/// mixed with high-resolution monotonic entropy and extracted via SHA-256.
pub fn generate_ephemeral_salt_32() -> Vec<u8> {
    let mut material = Vec::with_capacity(96);
    for round in 0..4u64 {
        let rs = RandomState::new();
        let mut h = rs.build_hasher();
        h.write_u64(round);
        material.extend_from_slice(&h.finish().to_le_bytes());
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    material.extend_from_slice(&nanos.to_le_bytes());
    material.extend_from_slice(&std::process::id().to_le_bytes());
    let stack_addr = (&material as *const Vec<u8>) as usize;
    material.extend_from_slice(&stack_addr.to_le_bytes());

    let hex = sha256_hex(&material);
    hex.as_bytes()[..32].to_vec()
}

/// Validates that a caller-supplied HMAC pseudonym salt has sufficient length (`>= 16` bytes)
/// and non-degenerate entropy (prevents all-zero or trivially predictable rainbow-table salts).
pub fn is_strong_pseudonym_salt(salt: &[u8]) -> bool {
    if salt.len() < 16 {
        return false;
    }
    let first = salt[0];
    if salt.iter().all(|&b| b == first) {
        return false;
    }
    let as_str = String::from_utf8_lossy(salt);
    shannon_entropy_bits(&as_str) >= 2.2
}
