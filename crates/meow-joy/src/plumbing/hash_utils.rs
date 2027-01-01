// [LAYER: PLUMBING]
//! Zero-dependency deterministic hashing, timestamp, edit-distance, and mutex utilities.

use std::time::{SystemTime, UNIX_EPOCH};

pub type EpochTimestampMs = u64;
pub type Fnv1aHash32 = u32;

/// Returns the current Unix epoch timestamp in milliseconds.
#[inline]
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Fast FNV-1a 32-bit hash for deterministic revision keys, write deduplication, and line anchoring.
#[inline]
pub fn fnv1a_32(data: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c9dc5;
    for &b in data {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x01000193);
    }
    hash
}

/// Computes the Levenshtein edit distance between two UTF-8 byte slices in `O(min(|a|, |b|))` space.
#[inline]
pub fn levenshtein(a: &str, b: &str) -> usize {
    let (long, short) = if a.len() >= b.len() {
        (a.as_bytes(), b.as_bytes())
    } else {
        (b.as_bytes(), a.as_bytes())
    };
    if short.is_empty() {
        return long.len();
    }
    let mut prev: Vec<usize> = (0..=short.len()).collect();
    let mut curr = vec![0; short.len() + 1];
    for (i, &ca) in long.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in short.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[short.len()]
}

/// Acquires a `std::sync::Mutex`, recovering the inner value if a prior holder panicked.
#[inline]
pub fn lock_unpoison<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
