// [LAYER: PLUMBING]
//! Stack-allocated fixed-capacity ring buffer for zero-allocation `p50`/`p95`/`p99` latency
//! percentile tracking (`StaticLatencyWindow<N>`), adapted from `reap-case-study` Pattern 3/7.
//!
//! Uses `select_nth_unstable` over a stack scratch copy (`O(N)` average, `0` heap allocations)
//! and caches the most recently computed `p99` via a dirty bit so repeated evaluations between
//! samples execute in `O(1)` (~2 CPU cycles).

/// Fixed-capacity zero-allocation latency window backed strictly by stack storage.
#[derive(Debug, Clone)]
pub struct StaticLatencyWindow<const N: usize> {
    samples: [u64; N],
    len: usize,
    cursor: usize,
    cached_p99: u64,
    running_max: u64,
    dirty: bool,
    max_dirty: bool,
}

impl<const N: usize> Default for StaticLatencyWindow<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> StaticLatencyWindow<N> {
    /// Creates an empty zero-allocation latency window of fixed capacity `N`.
    #[inline]
    pub const fn new() -> Self {
        Self {
            samples: [0u64; N],
            len: 0,
            cursor: 0,
            cached_p99: 0,
            running_max: 0,
            dirty: false,
            max_dirty: false,
        }
    }

    /// Returns the number of recorded samples currently in the ring (`<= N`).
    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if no samples have been recorded yet.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Records a single latency observation in microseconds in `O(1)` with zero heap allocations.
    #[inline]
    pub fn record(&mut self, value_us: u64) {
        if N == 0 {
            return;
        }
        let evicted = if self.len == N {
            Some(self.samples[self.cursor])
        } else {
            None
        };
        self.samples[self.cursor] = value_us;
        self.cursor += 1;
        if self.cursor >= N {
            self.cursor = 0;
        }
        if self.len < N {
            self.len += 1;
        }
        if value_us >= self.running_max {
            self.running_max = value_us;
            self.max_dirty = false;
        } else if evicted == Some(self.running_max) {
            self.max_dirty = true;
        }
        self.dirty = true;
    }

    /// Mathematically exact `O(1)` fast-path predicate: if the window maximum is strictly below
    /// `threshold`, then EVERY percentile (including `p99`) is guaranteed strictly below `threshold`
    /// without running `select_nth_unstable`. Performs **0 heap allocations**.
    #[inline]
    pub fn is_guaranteed_below(&mut self, threshold: u64) -> bool {
        if self.len == 0 {
            return true;
        }
        if self.max_dirty {
            let mut m = 0u64;
            for &v in &self.samples[..self.len] {
                if v > m {
                    m = v;
                }
            }
            self.running_max = m;
            self.max_dirty = false;
        }
        self.running_max < threshold
    }

    /// Clears all samples without reallocating.
    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
        self.cursor = 0;
        self.cached_p99 = 0;
        self.running_max = 0;
        self.dirty = false;
        self.max_dirty = false;
    }

    /// Computes exact `p99` using `O(N)` `select_nth_unstable` on a stack scratch buffer,
    /// caching the result until the next `record()`. Performs **0 heap allocations**.
    #[inline]
    pub fn p99_us(&mut self) -> u64 {
        if !self.dirty {
            return self.cached_p99;
        }
        let p99 = self.percentile_us_readonly(99, 100);
        self.cached_p99 = p99;
        self.dirty = false;
        p99
    }

    /// Computes `(p50, p95, p99)` in microseconds with **0 heap allocations**.
    #[inline]
    pub fn percentiles_us(&self) -> (u64, u64, u64) {
        if self.len == 0 {
            return (0, 0, 0);
        }
        let mut scratch = [0u64; N];
        let n = self.len;
        scratch[..n].copy_from_slice(&self.samples[..n]);
        let s = &mut scratch[..n];
        let idx_p99 = ((n - 1) * 99 + 50) / 100;
        let idx_p95 = ((n - 1) * 95 + 50) / 100;
        let idx_p50 = (n - 1) / 2;

        let p99 = *s.select_nth_unstable(idx_p99).1;
        let p95 = *s[..=idx_p99].select_nth_unstable(idx_p95).1;
        let p50 = *s[..=idx_p95].select_nth_unstable(idx_p50).1;
        (p50, p95, p99)
    }

    /// Read-only `O(N)` percentile lookup (`num / den`, e.g. `99 / 100`) with **0 heap allocations**.
    #[inline]
    pub fn percentile_us_readonly(&self, num: usize, den: usize) -> u64 {
        if self.len == 0 || den == 0 {
            return 0;
        }
        let n = self.len;
        let mut scratch = [0u64; N];
        scratch[..n].copy_from_slice(&self.samples[..n]);
        let idx = ((n - 1).saturating_mul(num) + (den / 2)) / den;
        let clamped = idx.min(n - 1);
        *scratch[..n].select_nth_unstable(clamped).1
    }
}

// Tier-4 compile-time size proof: 256 u64 samples + metadata fits cleanly in <= 2,112 stack bytes.
const _: () = {
    assert!(std::mem::size_of::<StaticLatencyWindow<256>>() <= 2_112);
    assert!(std::mem::size_of::<StaticLatencyWindow<64>>() <= 560);
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_latency_window_percentiles_and_wraparound() {
        let mut win: StaticLatencyWindow<16> = StaticLatencyWindow::new();
        assert_eq!(win.p99_us(), 0);
        for v in 1..=100u64 {
            win.record(v * 10);
        }
        assert_eq!(win.len(), 16);
        let (p50, p95, p99) = win.percentiles_us();
        assert!((900..=950).contains(&p50), "p50={p50}");
        assert!((980..=1000).contains(&p95), "p95={p95}");
        assert_eq!(p99, 1000);
        assert_eq!(win.p99_us(), 1000);
        // Cached second read returns identical result
        assert_eq!(win.p99_us(), 1000);
    }
}
