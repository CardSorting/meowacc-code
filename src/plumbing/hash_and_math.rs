// [LAYER: PLUMBING]
//! Thin adapter re-exporting zero-dependency hash/time/math primitives from `meow-joy`
//! while retaining `sha2`-backed `sha256_hex` for the agent CAS runtime.

pub use meow_joy::plumbing::hash_utils::*;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

/// Returns the lowercase 64-character hex SHA-256 digest of `data`.
#[inline]
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}
