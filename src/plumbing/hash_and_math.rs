// [LAYER: PLUMBING]
//! Thin adapter re-exporting zero-dependency hash/time/math primitives from `meow-joy`
//! while retaining `sha2`-backed `sha256_hex` for the agent CAS runtime.

pub use meow_joy::plumbing::hash_utils::*;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io;

/// Zero-allocation streaming FNV-1a 32-bit hash & byte counter implementing `std::io::Write`.
/// Eliminates intermediate `serde_json::to_string` + concatenated buffer allocations when hashing
/// wire prefixes or estimating JSON token counts on every LLM round.
#[derive(Debug, Clone, Copy)]
pub struct Fnv1aStreamWriter {
    hash: u32,
    bytes: usize,
}

impl Default for Fnv1aStreamWriter {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1aStreamWriter {
    pub const OFFSET_BASIS: u32 = 0x811c_9dc5;
    pub const PRIME: u32 = 0x0100_0193;

    #[inline]
    pub const fn new() -> Self {
        Self {
            hash: Self::OFFSET_BASIS,
            bytes: 0,
        }
    }

    #[inline]
    pub const fn with_seed(hash: u32) -> Self {
        Self { hash, bytes: 0 }
    }

    #[inline]
    pub fn update(&mut self, data: &[u8]) {
        let mut h = self.hash;
        for &b in data {
            h ^= b as u32;
            h = h.wrapping_mul(Self::PRIME);
        }
        self.hash = h;
        self.bytes = self.bytes.saturating_add(data.len());
    }

    #[inline]
    pub const fn finish_hash(&self) -> u32 {
        self.hash
    }

    #[inline]
    pub const fn byte_count(&self) -> usize {
        self.bytes
    }
}

impl io::Write for Fnv1aStreamWriter {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.update(buf);
        Ok(buf.len())
    }

    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Estimates token count for a serialized JSON slice (e.g. OpenAI tool definitions) with
/// **0 heap allocations** (no `Value::Array(tools.clone())` and no intermediate `String`!).
#[inline]
pub fn estimate_json_slice_tokens<T: serde::Serialize>(items: &[T]) -> usize {
    let mut w = Fnv1aStreamWriter::new();
    let _ = serde_json::to_writer(&mut w, items);
    let bytes = w.byte_count();
    if bytes == 0 {
        0
    } else {
        bytes.div_ceil(4)
    }
}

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
