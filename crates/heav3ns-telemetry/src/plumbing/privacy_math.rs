// [LAYER: PLUMBING]
//! Pure stateless privacy-preserving mathematical transforms (0% I/O):
//! - Timestamp coarsening (eliminates millisecond correlation side-channels)
//! - Quantized / bucketed scalar release
//! - Deterministic keyed discrete-Laplace noise for differential privacy (`epsilon > 0`)
//! - k-Anonymity cohort floor enforcement.

use crate::plumbing::crypto_hash::hmac_sha256;

/// Default timestamp coarsening granularity for remote structural telemetry (15 minutes).
pub const DEFAULT_TIMESTAMP_BUCKET_MS: u64 = 15 * 60 * 1000;

/// Default k-anonymity minimum cohort size for aggregate/dataset release.
pub const DEFAULT_K_ANONYMITY_FLOOR: usize = 5;

/// Floors `timestamp_ms` to the nearest `bucket_ms` boundary to defeat timing correlation.
pub fn coarsen_timestamp_ms(timestamp_ms: u64, bucket_ms: u64) -> u64 {
    let b = bucket_ms.max(1);
    (timestamp_ms / b) * b
}

/// Derives the numeric privacy rotation epoch ID (e.g., 24-hour epoch by default).
pub fn privacy_epoch_id(timestamp_ms: u64, epoch_duration_ms: u64) -> u64 {
    timestamp_ms / epoch_duration_ms.max(60_000)
}

/// Quantizes a non-negative integer into powers-of-two / step bands to limit fingerprinting.
pub fn quantize_u64(value: u64, step: u64) -> u64 {
    if value == 0 {
        return 0;
    }
    let s = step.max(1);
    ((value + s / 2) / s).saturating_mul(s)
}

/// Applies deterministic keyed Laplace noise (`scale = sensitivity / epsilon`) to a clamped
/// non-negative count, returning a non-negative perturbed integer.
///
/// Using keyed HMAC-derived uniform variates guarantees deterministic auditability for the
/// same `(key, record_nonce)` while preventing repeated-query averaging attacks when a fresh
/// per-export key is rotated.
pub fn apply_laplace_dp_u64(
    value: u64,
    sensitivity: f64,
    epsilon: f64,
    key: &[u8],
    nonce: &str,
) -> u64 {
    if !epsilon.is_finite() || epsilon <= 0.0 || !sensitivity.is_finite() || sensitivity <= 0.0 {
        return value;
    }
    let mac = hmac_sha256(key, nonce.as_bytes());
    let raw_u64 = u64::from_le_bytes([
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], mac[6], mac[7],
    ]);
    // Map to open interval (-0.5, 0.5) avoiding log(0) singularities.
    let u = ((raw_u64 as f64) + 0.5) / ((u64::MAX as f64) + 1.0) - 0.5;
    let scale = (sensitivity / epsilon).clamp(0.0, 10_000.0);
    let abs_term = (1.0 - 2.0 * u.abs()).max(1e-12);
    let noise = -scale * u.signum() * abs_term.ln();
    let perturbed = (value as f64 + noise).round();
    if !perturbed.is_finite() || perturbed <= 0.0 {
        0
    } else if perturbed >= u64::MAX as f64 {
        u64::MAX
    } else {
        perturbed as u64
    }
}

/// Checks whether a cohort count meets the configured k-anonymity floor.
pub fn satisfies_k_anonymity(cohort_size: usize, k_floor: usize) -> bool {
    cohort_size >= k_floor.max(1)
}
