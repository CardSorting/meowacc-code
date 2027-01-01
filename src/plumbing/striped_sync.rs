// [LAYER: PLUMBING]
//! Cache-line-aligned `CachePadded<T>` (`#[repr(align(64))]`), deadlock-free `StripedLocks<N>`
//! (`lock_pair_parts` zero-alloc ascending pair lock + `lock_keys_ordered`), and 16-shard
//! `AtomicU64`-bitmask `SlidingWindowRateLimiter` with O(1)-memory inline `Copy` two-window
//! counters (`0` heap allocations on warm hits, immune to key-spray and `VecDeque` OOM).
//!
//! Transferred from MEOW96 (`src/plumbing/sync.rs`, `ADR-0007`, `ADR-0008`, `PM-004`).

use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::streaming_crypto::{fnv1a_128_parts, fnv1a_64, fnv1a_64_delimited};
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// 64-byte cache-line-padded wrapper eliminating multicore false sharing on dense lock/atomic arrays.
#[repr(align(64))]
#[derive(Debug, Default)]
pub struct CachePadded<T>(pub T);

impl<T> Deref for CachePadded<T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> DerefMut for CachePadded<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

// Tier-4 compile-time cache-line alignment proof.
const _: () = assert!(std::mem::align_of::<CachePadded<Mutex<()>>>() == 64);
const _: () = assert!(std::mem::size_of::<CachePadded<Mutex<()>>>() >= 64);

/// Stack-allocated RAII guard pair for deadlock-free 2-stripe locking (`0` heap allocations).
pub struct PairStripeGuards<'a> {
    _first: MutexGuard<'a, ()>,
    _second: Option<MutexGuard<'a, ()>>,
}

/// Fixed-size, 64-byte cache-line-padded striped mutex table indexed by streaming FNV-1a hash.
/// Enforces ascending deduplicated lock ordering to make AB-BA deadlocks and `1/N` same-stripe
/// self-deadlocks structurally impossible (`MEOW96 PM-004`).
#[derive(Debug)]
pub struct StripedLocks<const N: usize> {
    stripes: Box<[CachePadded<Mutex<()>>]>,
}

impl<const N: usize> Default for StripedLocks<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> StripedLocks<N> {
    pub fn new() -> Self {
        let count = N.max(1);
        let mut stripes = Vec::with_capacity(count);
        for _ in 0..count {
            let m = Mutex::new(());
            // Pre-initialize lazy OS mutex storage (e.g. macOS os_unfair_lock Box) at construction
            // so even first-ever cold-stripe locks execute with 0 runtime heap allocations.
            drop(m.lock());
            stripes.push(CachePadded(m));
        }
        Self {
            stripes: stripes.into_boxed_slice(),
        }
    }

    #[inline]
    fn bucket_of_hash(&self, hash: u64) -> usize {
        let len = self.stripes.len();
        if len.is_power_of_two() {
            (hash as usize) & (len - 1)
        } else {
            (hash as usize) % len
        }
    }

    #[inline]
    pub fn stripe_index(&self, key: &str) -> usize {
        self.bucket_of_hash(fnv1a_64(key.as_bytes()))
    }

    #[inline]
    pub fn stripe_index_parts(&self, parts: &[&[u8]]) -> usize {
        self.bucket_of_hash(fnv1a_64_delimited(b':', parts))
    }

    #[inline]
    pub fn lock_key(&self, key: &str) -> MutexGuard<'_, ()> {
        lock_unpoison(&self.stripes[self.stripe_index(key)].0)
    }

    /// Zero-allocation composite stripe lock (streams `parts` separated by `:` into FNV-1a).
    #[inline]
    pub fn lock_parts(&self, parts: &[&[u8]]) -> MutexGuard<'_, ()> {
        lock_unpoison(&self.stripes[self.stripe_index_parts(parts)].0)
    }

    /// Zero-allocation deterministic ascending 2-stripe lock preventing AB-BA deadlocks
    /// and same-stripe `1/N` self-deadlocks (deduplicates when both keys hash to one stripe).
    #[inline]
    pub fn lock_pair_parts(&self, a: &[&[u8]], b: &[&[u8]]) -> PairStripeGuards<'_> {
        let ia = self.stripe_index_parts(a);
        let ib = self.stripe_index_parts(b);
        if ia == ib {
            PairStripeGuards {
                _first: lock_unpoison(&self.stripes[ia].0),
                _second: None,
            }
        } else {
            let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
            PairStripeGuards {
                _first: lock_unpoison(&self.stripes[lo].0),
                _second: Some(lock_unpoison(&self.stripes[hi].0)),
            }
        }
    }

    /// Acquires distinct stripe locks in deterministic ascending stripe index order
    /// (stack-sorted fast path for `<= 16` keys), making AB-BA and self-deadlocks impossible.
    pub fn lock_keys_ordered(&self, keys: &[String]) -> Vec<MutexGuard<'_, ()>> {
        if keys.len() <= 16 {
            let mut stack_idx = [0usize; 16];
            let len = keys.len();
            for (slot, key) in stack_idx[..len].iter_mut().zip(keys.iter()) {
                *slot = self.stripe_index(key);
            }
            stack_idx[..len].sort_unstable();
            let mut guards = Vec::with_capacity(len);
            let mut prev = usize::MAX;
            for &idx in &stack_idx[..len] {
                if idx != prev {
                    guards.push(lock_unpoison(&self.stripes[idx].0));
                    prev = idx;
                }
            }
            return guards;
        }
        let mut indices: Vec<usize> = keys.iter().map(|k| self.stripe_index(k)).collect();
        indices.sort_unstable();
        indices.dedup();
        indices
            .into_iter()
            .map(|idx| lock_unpoison(&self.stripes[idx].0))
            .collect()
    }
}

const RL_SHARDS: usize = 16;

/// O(1)-memory inline `Copy` sliding-window counter (Cloudflare / Stripe two-window estimator).
/// Eliminates unbounded per-key `VecDeque<(Instant, u32)>` heap growth completely.
#[derive(Debug, Clone, Copy)]
struct SlidingCounterBucket {
    window_start: Instant,
    window: Duration,
    prev_cost: u32,
    curr_cost: u32,
    last_seen: Instant,
}

impl SlidingCounterBucket {
    #[inline]
    fn new(now: Instant, window: Duration) -> Self {
        Self {
            window_start: now,
            window,
            prev_cost: 0,
            curr_cost: 0,
            last_seen: now,
        }
    }

    #[inline]
    fn advance(&mut self, now: Instant, window: Duration) {
        self.window = window;
        let elapsed = now.saturating_duration_since(self.window_start);
        if elapsed >= window {
            let win_ns = window.as_nanos().max(1);
            let windows_passed = elapsed.as_nanos() / win_ns;
            if windows_passed == 1 {
                self.prev_cost = self.curr_cost;
                self.curr_cost = 0;
                self.window_start += window;
            } else {
                self.prev_cost = 0;
                self.curr_cost = 0;
                self.window_start = now;
            }
        }
    }

    #[inline]
    fn effective_cost(&self, now: Instant) -> u32 {
        if self.prev_cost == 0 {
            return self.curr_cost;
        }
        let elapsed_ms = now.saturating_duration_since(self.window_start).as_millis();
        let win_ms = self.window.as_millis().max(1);
        if elapsed_ms >= win_ms {
            return self.curr_cost;
        }
        let remaining_ms = win_ms - elapsed_ms;
        let weighted_prev = (u128::from(self.prev_cost) * remaining_ms).div_ceil(win_ms);
        self.curr_cost
            .saturating_add(weighted_prev.min(u128::from(u32::MAX)) as u32)
    }

    #[inline]
    fn is_expired(&self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.window_start);
        (self.curr_cost == 0 && self.prev_cost == 0) || elapsed >= self.window.saturating_mul(2)
    }
}

#[derive(Debug, Default)]
struct LimiterShard {
    buckets: HashMap<u128, SlidingCounterBucket>,
    last_sweep: Option<Instant>,
}

/// 16-shard cache-line-padded, `AtomicU64`-bitmask, O(1)-memory sliding-window rate limiter.
/// - Zero heap allocations on warm hits (and zero `String` allocations even on cold keys).
/// - Immune to high-RPS per-key `VecDeque` memory amplification and key-spray eviction of throttled keys.
#[derive(Debug)]
pub struct SlidingWindowRateLimiter {
    shards: Box<[CachePadded<Mutex<LimiterShard>>]>,
    active_shard_mask: AtomicU64,
    max_keys_per_shard: usize,
}

impl Default for SlidingWindowRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl SlidingWindowRateLimiter {
    pub const MAX_KEYS: usize = 16_384;
    const SWEEP_COOLDOWN: Duration = Duration::from_secs(5);

    pub fn new() -> Self {
        Self::with_max_keys(Self::MAX_KEYS)
    }

    pub fn with_max_keys(max_keys: usize) -> Self {
        let per_shard = (max_keys.max(RL_SHARDS) / RL_SHARDS).max(16);
        let mut shards = Vec::with_capacity(RL_SHARDS);
        for _ in 0..RL_SHARDS {
            let m = Mutex::new(LimiterShard::default());
            drop(m.lock());
            shards.push(CachePadded(m));
        }
        Self {
            shards: shards.into_boxed_slice(),
            active_shard_mask: AtomicU64::new(0),
            max_keys_per_shard: per_shard,
        }
    }

    #[inline]
    pub fn check_and_record(
        &self,
        key: &str,
        max_requests: u32,
        window_secs: u64,
    ) -> Result<(), u64> {
        self.check_and_record_cost(key, max_requests, window_secs, 1)
    }

    /// Zero-allocation composite key check (streams parts into 128-bit digest; zero `format!`).
    #[inline]
    pub fn check_and_record_parts(
        &self,
        parts: &[&[u8]],
        max_requests: u32,
        window_secs: u64,
    ) -> Result<(), u64> {
        self.check_and_record_digest(fnv1a_128_parts(parts), max_requests, window_secs, 1)
    }

    #[inline]
    pub fn check_and_record_cost(
        &self,
        key: &str,
        max_requests: u32,
        window_secs: u64,
        cost: u32,
    ) -> Result<(), u64> {
        self.check_and_record_digest(
            fnv1a_128_parts(&[key.as_bytes()]),
            max_requests,
            window_secs,
            cost,
        )
    }

    fn check_and_record_digest(
        &self,
        digest: u128,
        max_requests: u32,
        window_secs: u64,
        cost: u32,
    ) -> Result<(), u64> {
        if max_requests == 0 || window_secs == 0 || cost == 0 {
            return Ok(());
        }
        let effective_cost = cost.max(1);
        let now = Instant::now();
        let window = Duration::from_secs(window_secs);
        let shard_idx = ((digest >> 64) as usize) & (RL_SHARDS - 1);
        let mut guard = lock_unpoison(&self.shards[shard_idx].0);

        if let Some(bucket) = guard.buckets.get_mut(&digest) {
            return Self::evaluate_bucket(bucket, now, window, max_requests, effective_cost);
        }

        if guard.buckets.len() >= self.max_keys_per_shard {
            let should_sweep = guard
                .last_sweep
                .is_none_or(|last| now.saturating_duration_since(last) >= Self::SWEEP_COOLDOWN);
            if should_sweep {
                guard.last_sweep = Some(now);
                Self::prune_expired_locked(&mut guard.buckets, now);
            }
            if guard.buckets.len() >= self.max_keys_per_shard {
                // Evict lowest-cost / oldest-idle probe so key-spray attacks cannot clear throttled keys.
                if let Some(&evict) = guard
                    .buckets
                    .iter()
                    .min_by_key(|(_, b)| (b.curr_cost.saturating_add(b.prev_cost), b.last_seen))
                    .map(|(k, _)| k)
                {
                    guard.buckets.remove(&evict);
                }
            }
        }

        let was_empty = guard.buckets.is_empty();
        let mut bucket = SlidingCounterBucket::new(now, window);
        let res = Self::evaluate_bucket(&mut bucket, now, window, max_requests, effective_cost);
        guard.buckets.insert(digest, bucket);
        if was_empty {
            self.active_shard_mask
                .fetch_or(1u64 << shard_idx, Ordering::Release);
        }
        res
    }

    #[inline]
    fn evaluate_bucket(
        bucket: &mut SlidingCounterBucket,
        now: Instant,
        window: Duration,
        max_requests: u32,
        effective_cost: u32,
    ) -> Result<(), u64> {
        bucket.advance(now, window);
        bucket.last_seen = now;
        let current = bucket.effective_cost(now);
        if current.saturating_add(effective_cost) > max_requests {
            let elapsed = now.saturating_duration_since(bucket.window_start);
            let retry_after = window.saturating_sub(elapsed).as_secs().max(1);
            return Err(retry_after);
        }
        bucket.curr_cost = bucket.curr_cost.saturating_add(effective_cost);
        Ok(())
    }

    pub fn sweep_expired(&self) -> usize {
        let now = Instant::now();
        let mut mask = self.active_shard_mask.load(Ordering::Acquire);
        let mut total_pruned = 0usize;
        while mask != 0 {
            let idx = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let mut guard = lock_unpoison(&self.shards[idx].0);
            let before = guard.buckets.len();
            Self::prune_expired_locked(&mut guard.buckets, now);
            total_pruned += before.saturating_sub(guard.buckets.len());
            if guard.buckets.is_empty() {
                self.active_shard_mask
                    .fetch_and(!(1u64 << idx), Ordering::Release);
            }
        }
        total_pruned
    }

    pub fn len(&self) -> usize {
        let mut mask = self.active_shard_mask.load(Ordering::Acquire);
        let mut total = 0usize;
        while mask != 0 {
            let idx = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            total += lock_unpoison(&self.shards[idx].0).buckets.len();
        }
        total
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn prune_expired_locked(buckets: &mut HashMap<u128, SlidingCounterBucket>, now: Instant) {
        buckets.retain(|_, b| !b.is_expired(now));
    }
}

/// Deterministic epoch-second two-window counter (`Copy`, O(1) RAM) enabling exact unit testing
/// and 16-shard lock-striped `ActionBudgetGuard` enforcement without per-event `VecDeque<u64>`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeterministicWindowBucket {
    window_start_secs: u64,
    window_secs: u64,
    prev_count: u64,
    curr_count: u64,
    last_seen_secs: u64,
}

impl DeterministicWindowBucket {
    #[inline]
    pub const fn new(now_secs: u64, window_secs: u64) -> Self {
        Self {
            window_start_secs: now_secs,
            window_secs: if window_secs == 0 { 1 } else { window_secs },
            prev_count: 0,
            curr_count: 0,
            last_seen_secs: now_secs,
        }
    }

    #[inline]
    pub fn advance(&mut self, now_secs: u64, window_secs: u64) {
        let win = window_secs.max(1);
        self.window_secs = win;
        let elapsed = now_secs.saturating_sub(self.window_start_secs);
        if elapsed >= win {
            let windows_passed = elapsed / win;
            if windows_passed == 1 {
                self.prev_count = self.curr_count;
                self.curr_count = 0;
                self.window_start_secs = self.window_start_secs.saturating_add(win);
            } else {
                self.prev_count = 0;
                self.curr_count = 0;
                self.window_start_secs = now_secs;
            }
        }
    }

    /// Weighted sliding count across active + decaying prior window (ceiling-weighted so rate caps
    /// never under-count across window boundaries).
    #[inline]
    pub fn effective_count(&self, now_secs: u64) -> u64 {
        if self.prev_count == 0 {
            return self.curr_count;
        }
        let win = self.window_secs.max(1);
        let elapsed = now_secs.saturating_sub(self.window_start_secs);
        if elapsed >= win {
            return self.curr_count;
        }
        let remaining = win - elapsed;
        let weighted_prev = (u128::from(self.prev_count) * u128::from(remaining))
            .div_ceil(u128::from(win)) as u64;
        self.curr_count.saturating_add(weighted_prev)
    }

    #[inline]
    pub fn record(&mut self, now_secs: u64) -> u64 {
        self.last_seen_secs = now_secs;
        self.curr_count = self.curr_count.saturating_add(1);
        self.effective_count(now_secs)
    }

    #[inline]
    pub fn undo_last(&mut self) {
        self.curr_count = self.curr_count.saturating_sub(1);
    }

    #[inline]
    pub fn is_expired(&self, now_secs: u64) -> bool {
        let elapsed = now_secs.saturating_sub(self.window_start_secs);
        (self.curr_count == 0 && self.prev_count == 0) || elapsed >= self.window_secs.saturating_mul(2)
    }

    #[inline]
    pub fn sort_eviction_key(&self) -> (u64, u64) {
        (
            self.curr_count.saturating_add(self.prev_count),
            self.last_seen_secs,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn striped_locks_deduplicate_same_stripe_without_self_deadlock() {
        let locks = StripedLocks::<64>::new();
        let _same = locks.lock_pair_parts(&[b"scope", b"alpha"], &[b"scope", b"alpha"]);
        drop(_same);
        let ordered = locks.lock_keys_ordered(&[
            "k_z".to_string(),
            "k_a".to_string(),
            "k_a".to_string(),
            "k_m".to_string(),
        ]);
        assert!(!ordered.is_empty() && ordered.len() <= 3);
    }

    #[test]
    fn sliding_window_rate_limiter_enforces_cap_and_tracks_active_mask() {
        let rl = SlidingWindowRateLimiter::with_max_keys(256);
        assert!(rl.is_empty());
        for _ in 0..5 {
            assert!(rl.check_and_record_parts(&[b"rpc", b"tool_a"], 5, 60).is_ok());
        }
        assert!(rl.check_and_record_parts(&[b"rpc", b"tool_a"], 5, 60).is_err());
        assert_eq!(rl.len(), 1);
    }
}
