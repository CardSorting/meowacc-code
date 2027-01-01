// [LAYER: PLUMBING]
//! Pure stateless trajectory diversity, structural SimHash, and anti-feedback-loop-collapse
//! information-theoretic primitives (0% I/O).

use crate::plumbing::crypto_hash::fnv1a_64;
use std::collections::BTreeMap;

/// Computes normalized Shannon entropy in `[0.0, 1.0]` over a sequence of categorical tokens.
/// Returns `0.0` for empty or single-unique-symbol sequences; `1.0` for uniform distribution.
pub fn normalized_sequence_entropy(tokens: &[&str]) -> f64 {
    if tokens.len() < 2 {
        return 0.0;
    }
    let mut freq: BTreeMap<&str, usize> = BTreeMap::new();
    for &t in tokens {
        *freq.entry(t).or_insert(0) += 1;
    }
    if freq.len() <= 1 {
        return 0.0;
    }
    let n = tokens.len() as f64;
    let mut h = 0.0f64;
    for &c in freq.values() {
        let p = c as f64 / n;
        h -= p * p.log2();
    }
    let max_h = (freq.len() as f64).log2();
    if max_h <= 0.0 {
        0.0
    } else {
        (h / max_h).clamp(0.0, 1.0)
    }
}

/// Computes a 64-bit Charikar SimHash fingerprint over weighted feature tokens (e.g., tool
/// bigrams, error transitions, and edit signatures) for near-duplicate collapse detection.
pub fn simhash_64(features: &[String]) -> u64 {
    if features.is_empty() {
        return 0;
    }
    let mut accum = [0i64; 64];
    for feat in features {
        let h = fnv1a_64(feat.as_bytes());
        for (bit, slot) in accum.iter_mut().enumerate() {
            if ((h >> bit) & 1) == 1 {
                *slot += 1;
            } else {
                *slot -= 1;
            }
        }
    }
    let mut out = 0u64;
    for (bit, &val) in accum.iter().enumerate() {
        if val > 0 {
            out |= 1u64 << bit;
        }
    }
    out
}

/// Computes Hamming distance between two 64-bit SimHash fingerprints (`0..=64`).
pub fn hamming_distance_64(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Builds canonical transition bigrams (`"a->b"`) from an ordered slice of step labels.
pub fn transition_bigrams(steps: &[String]) -> Vec<String> {
    if steps.is_empty() {
        return Vec::new();
    }
    if steps.len() == 1 {
        return vec![format!("start->{}", steps[0])];
    }
    steps
        .windows(2)
        .map(|w| format!("{}->{}", w[0], w[1]))
        .collect()
}
