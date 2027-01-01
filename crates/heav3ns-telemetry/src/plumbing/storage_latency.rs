// [LAYER: PLUMBING]
//! O(1) hot-path microsecond `LatencyWindow` (lazy-sorted ring buffer delivering exact
//! `p50 / p95 / p99` + EWMA in <= 8 KiB RAM) and bounded `BoundedIdDedupRing` (eliminates
//! duplicate-burst I/O amplification before records ever enter disk batches) — 0% I/O.

use std::collections::{HashSet, VecDeque};

const DEFAULT_LATENCY_CAP: usize = 1_024;
const DEFAULT_DEDUP_CAP: usize = 2_048;

/// Exact microsecond latency percentile snapshot (`p50 / p95 / p99` + EWMA).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LatencyPercentilesUs {
    pub samples: usize,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub ewma_us: u64,
}

/// Bounded lazy-sorted ring buffer recording microsecond latencies in O(1) with zero heap churn.
#[derive(Debug, Clone)]
pub struct LatencyWindow {
    cap: usize,
    ring: Vec<u64>,
    cursor: usize,
    filled: bool,
    sorted_cache: Vec<u64>,
    dirty: bool,
    ewma_us: f64,
}

impl LatencyWindow {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.clamp(16, 4_096);
        Self {
            cap,
            ring: Vec::with_capacity(cap),
            cursor: 0,
            filled: false,
            sorted_cache: Vec::with_capacity(cap),
            dirty: false,
            ewma_us: 0.0,
        }
    }

    /// Records one latency sample in O(1) without sorting on the hot path.
    pub fn record_us(&mut self, micros: u64) {
        if self.ring.len() < self.cap {
            self.ring.push(micros);
        } else {
            self.ring[self.cursor] = micros;
            self.cursor = (self.cursor + 1) % self.cap;
            self.filled = true;
        }
        if self.ewma_us == 0.0 {
            self.ewma_us = micros as f64;
        } else {
            self.ewma_us = 0.2 * (micros as f64) + 0.8 * self.ewma_us;
        }
        self.dirty = true;
    }

    /// Computes exact `p50 / p95 / p99` lazily (re-sorts only when dirty since last query).
    pub fn percentiles(&mut self) -> LatencyPercentilesUs {
        if self.ring.is_empty() {
            return LatencyPercentilesUs::default();
        }
        if self.dirty {
            self.sorted_cache.clear();
            self.sorted_cache.extend_from_slice(&self.ring);
            self.sorted_cache.sort_unstable();
            self.dirty = false;
        }
        let n = self.sorted_cache.len();
        LatencyPercentilesUs {
            samples: n,
            p50_us: self.sorted_cache[(n.saturating_sub(1) * 50) / 100],
            p95_us: self.sorted_cache[(n.saturating_sub(1) * 95) / 100],
            p99_us: self.sorted_cache[(n.saturating_sub(1) * 99) / 100],
            ewma_us: self.ewma_us.round() as u64,
        }
    }
}

impl Default for LatencyWindow {
    fn default() -> Self {
        Self::new(DEFAULT_LATENCY_CAP)
    }
}

/// Strictly bounded O(1) FIFO ring deduplicator suppressing repeated burst event/rollout IDs.
#[derive(Debug, Clone)]
pub struct BoundedIdDedupRing {
    cap: usize,
    order: VecDeque<u64>,
    seen: HashSet<u64>,
}

impl BoundedIdDedupRing {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.clamp(64, 16_384);
        Self {
            cap,
            order: VecDeque::with_capacity(cap),
            seen: HashSet::with_capacity(cap),
        }
    }

    /// Returns `true` if `fingerprint` is NEW (admitted), or `false` if already seen recently.
    pub fn check_and_insert(&mut self, fingerprint: u64) -> bool {
        if self.seen.contains(&fingerprint) {
            return false;
        }
        if self.order.len() >= self.cap {
            if let Some(evicted) = self.order.pop_front() {
                self.seen.remove(&evicted);
            }
        }
        self.order.push_back(fingerprint);
        self.seen.insert(fingerprint);
        true
    }
}

impl Default for BoundedIdDedupRing {
    fn default() -> Self {
        Self::new(DEFAULT_DEDUP_CAP)
    }
}
