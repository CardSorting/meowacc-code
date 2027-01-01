// [LAYER: CORE]
//! 16-Shard Cache-Line-Padded O(1)-Memory Multi-Layer Sliding-Window Action Circuit Breaker &
//! Constant-Time 4-State Tx Idempotency Guard (`IActionBudgetGuard`).
//!
//! Upgraded with MEOW96 `ADR-0008` / `PM-004` patterns:
//! - Replaces single-Mutex `HashMap<String, VecDeque<u64>>` (O(R) per-scope RAM & single lock)
//!   with 16 `CachePadded` shards + `AtomicU64` active-shard bitmask + 128-bit streaming FNV-1a
//!   keys + O(1) inline `Copy` `DeterministicWindowBucket` (zero `VecDeque` memory amplification,
//!   zero `String` map key allocations).
//! - Decouples idempotent tx commit ledger into its own padded shard with `constant_time_eq`
//!   payload hash verification and bounded FIFO eviction (`MAX_COMMITTED_TX_ENTRIES = 8_192`).

use crate::domain::interfaces::IActionBudgetGuard;
use crate::domain::types::budget_types::{
    ActionBudgetPolicy, ActionBudgetSnapshot, ActionBudgetVerdict, DurableCommitOutcome,
};
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::streaming_crypto::fnv1a_128_parts;
use crate::plumbing::striped_sync::{CachePadded, DeterministicWindowBucket};
use crate::plumbing::text_tokens::constant_time_eq;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

const SCOPE_SHARDS: usize = 16;
const MAX_COMMITTED_TX_ENTRIES: usize = 8_192;
const DEFAULT_AUTO_TRIP_FAILURE_STREAK: u64 = 8;

#[derive(Default)]
struct ScopeShard {
    buckets: HashMap<u128, DeterministicWindowBucket>,
}

struct TxLedger {
    committed_tx: HashMap<String, (u64, String)>,
    committed_tx_order: VecDeque<String>,
    next_tx_seq: u64,
}

impl Default for TxLedger {
    fn default() -> Self {
        Self {
            committed_tx: HashMap::new(),
            committed_tx_order: VecDeque::new(),
            next_tx_seq: 1,
        }
    }
}

/// Multi-layer 16-shard O(1)-RAM sliding-window action circuit breaker & constant-time
/// idempotency guard implementing [`IActionBudgetGuard`].
pub struct ActionBudgetGuard {
    policy: ActionBudgetPolicy,
    scope_shards: Box<[CachePadded<Mutex<ScopeShard>>]>,
    active_shard_mask: AtomicU64,
    tracked_scopes: AtomicUsize,
    global_window: CachePadded<Mutex<DeterministicWindowBucket>>,
    tx_ledger: CachePadded<Mutex<TxLedger>>,
    manual_trip_reason: Mutex<String>,
    manual_circuit_tripped: AtomicBool,
    total_allowed: AtomicU64,
    total_denied_scope: AtomicU64,
    total_denied_global: AtomicU64,
    total_deduplicated_tx: AtomicU64,
    total_conflicting_tx: AtomicU64,
    consecutive_failures: AtomicU64,
    auto_trip_failure_streak: u64,
}

impl Default for ActionBudgetGuard {
    fn default() -> Self {
        Self::new(ActionBudgetPolicy::default())
    }
}

impl ActionBudgetGuard {
    pub fn new(policy: ActionBudgetPolicy) -> Self {
        let global_win_secs = policy.global_window_secs.max(1);
        let mut shards = Vec::with_capacity(SCOPE_SHARDS);
        for _ in 0..SCOPE_SHARDS {
            shards.push(CachePadded(Mutex::new(ScopeShard::default())));
        }
        Self {
            policy,
            scope_shards: shards.into_boxed_slice(),
            active_shard_mask: AtomicU64::new(0),
            tracked_scopes: AtomicUsize::new(0),
            global_window: CachePadded(Mutex::new(DeterministicWindowBucket::new(
                0,
                global_win_secs,
            ))),
            tx_ledger: CachePadded(Mutex::new(TxLedger::default())),
            manual_trip_reason: Mutex::new(String::new()),
            manual_circuit_tripped: AtomicBool::new(false),
            total_allowed: AtomicU64::new(0),
            total_denied_scope: AtomicU64::new(0),
            total_denied_global: AtomicU64::new(0),
            total_deduplicated_tx: AtomicU64::new(0),
            total_conflicting_tx: AtomicU64::new(0),
            consecutive_failures: AtomicU64::new(0),
            auto_trip_failure_streak: DEFAULT_AUTO_TRIP_FAILURE_STREAK,
        }
    }

    pub fn policy(&self) -> &ActionBudgetPolicy {
        &self.policy
    }

    /// Records the live execution outcome of a mutating tool call.
    /// Resets the consecutive failure streak on success; automatically trips the circuit
    /// breaker when `auto_trip_failure_streak` consecutive failures occur. Returns `true`
    /// if this failure just tripped the circuit breaker.
    pub fn record_execution_outcome(&self, scope: &str, succeeded: bool) -> bool {
        if succeeded {
            self.consecutive_failures.store(0, Ordering::Release);
            return false;
        }
        let streak = self.consecutive_failures.fetch_add(1, Ordering::AcqRel) + 1;
        if self.auto_trip_failure_streak > 0 && streak >= self.auto_trip_failure_streak {
            let reason = format!(
                "consecutive_mutating_failures:{}:{streak}",
                scope.trim().to_ascii_lowercase()
            );
            self.set_circuit_tripped(true, &reason);
            return true;
        }
        false
    }

    pub fn consecutive_failures(&self) -> u64 {
        self.consecutive_failures.load(Ordering::Acquire)
    }

    fn prune_expired_all_shards(&self, now_secs: u64) -> usize {
        let mut mask = self.active_shard_mask.load(Ordering::Acquire);
        let mut total_pruned = 0usize;
        while mask != 0 {
            let idx = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let mut shard = lock_unpoison(&self.scope_shards[idx].0);
            let before = shard.buckets.len();
            shard.buckets.retain(|_, b| !b.is_expired(now_secs));
            let removed = before.saturating_sub(shard.buckets.len());
            total_pruned += removed;
            if removed > 0 {
                self.tracked_scopes.fetch_sub(removed, Ordering::AcqRel);
            }
            if shard.buckets.is_empty() {
                self.active_shard_mask
                    .fetch_and(!(1u64 << idx), Ordering::Release);
            }
        }
        total_pruned
    }
}

impl IActionBudgetGuard for ActionBudgetGuard {
    fn check_and_consume(&self, scope: &str, destructive: bool, now_secs: u64) -> ActionBudgetVerdict {
        // Zero-alloc stack ASCII lowercase normalization for scopes <= 64 bytes (99.9% hot path).
        let trimmed = scope.trim();
        let mut stack_scope = [0u8; 64];
        let norm_cow: std::borrow::Cow<'_, str> = if trimmed.is_empty() {
            std::borrow::Cow::Borrowed("global")
        } else if !trimmed.bytes().any(|b| b.is_ascii_uppercase()) {
            std::borrow::Cow::Borrowed(trimmed)
        } else if trimmed.len() <= stack_scope.len() && trimmed.is_ascii() {
            for (dst, &b) in stack_scope.iter_mut().zip(trimmed.as_bytes()) {
                *dst = b.to_ascii_lowercase();
            }
            std::borrow::Cow::Borrowed(
                std::str::from_utf8(&stack_scope[..trimmed.len()]).unwrap_or("global"),
            )
        } else {
            std::borrow::Cow::Owned(trimmed.to_ascii_lowercase())
        };

        // 1. Manual / auto-tripped circuit breaker fast-fail.
        if self.manual_circuit_tripped.load(Ordering::Acquire) {
            let reason_txt = lock_unpoison(&self.manual_trip_reason).clone();
            let global_cnt = {
                let mut g = lock_unpoison(&self.global_window.0);
                g.advance(now_secs, self.policy.global_window_secs.max(1));
                g.effective_count(now_secs) as usize
            };
            self.total_denied_global.fetch_add(1, Ordering::Relaxed);
            return ActionBudgetVerdict {
                allowed: false,
                scope: norm_cow.into_owned(),
                reason: format!("manual_circuit_tripped: {reason_txt}"),
                scope_count_in_window: 0,
                global_count_in_window: global_cnt,
                circuit_tripped: true,
            };
        }

        // 2. Global destructive O(1) sliding window check (does not consume until per-scope passes).
        let global_win_secs = self.policy.global_window_secs.max(1);
        let global_before = {
            let mut g = lock_unpoison(&self.global_window.0);
            g.advance(now_secs, global_win_secs);
            g.effective_count(now_secs) as usize
        };
        if destructive
            && self.policy.max_global_destructive_actions > 0
            && global_before >= self.policy.max_global_destructive_actions
        {
            self.total_denied_global.fetch_add(1, Ordering::Relaxed);
            return ActionBudgetVerdict {
                allowed: false,
                scope: norm_cow.into_owned(),
                reason: format!(
                    "global_destructive_circuit_breaker ({global_before}/{})",
                    self.policy.max_global_destructive_actions
                ),
                scope_count_in_window: 0,
                global_count_in_window: global_before,
                circuit_tripped: true,
            };
        }

        // 3. 16-shard lock-striped O(1)-RAM per-scope check (0 `String` map keys, 0 `VecDeque`).
        let scope_win_secs = self.policy.per_scope_window_secs.max(1);
        let digest = fnv1a_128_parts(&[norm_cow.as_bytes()]);
        let shard_idx = ((digest >> 64) as usize) & (SCOPE_SHARDS - 1);

        let scope_cnt = {
            let mut shard = lock_unpoison(&self.scope_shards[shard_idx].0);
            if !shard.buckets.contains_key(&digest)
                && self.tracked_scopes.load(Ordering::Acquire) >= self.policy.max_tracked_scopes
            {
                drop(shard);
                let _ = self.prune_expired_all_shards(now_secs);
                shard = lock_unpoison(&self.scope_shards[shard_idx].0);
            }
            // Always re-check after any lock drop so concurrent cold insertions are NEVER overwritten!
            if let Some(bucket) = shard.buckets.get_mut(&digest) {
                bucket.advance(now_secs, scope_win_secs);
                let cur = bucket.effective_count(now_secs) as usize;
                if self.policy.max_actions_per_scope > 0
                    && cur >= self.policy.max_actions_per_scope
                {
                    self.total_denied_scope.fetch_add(1, Ordering::Relaxed);
                    return ActionBudgetVerdict {
                        allowed: false,
                        scope: norm_cow.into_owned(),
                        reason: format!(
                            "per_scope_quota_exceeded ({cur}/{})",
                            self.policy.max_actions_per_scope
                        ),
                        scope_count_in_window: cur,
                        global_count_in_window: global_before,
                        circuit_tripped: false,
                    };
                }
                bucket.record(now_secs) as usize
            } else {
                // Atomic CAS reservation prevents multi-shard overshoot past `max_tracked_scopes`.
                if self
                    .tracked_scopes
                    .fetch_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
                        (cur < self.policy.max_tracked_scopes).then_some(cur + 1)
                    })
                    .is_err()
                {
                    self.total_denied_scope.fetch_add(1, Ordering::Relaxed);
                    return ActionBudgetVerdict {
                        allowed: false,
                        scope: norm_cow.into_owned(),
                        reason: "scope_budget_table_saturated".to_string(),
                        scope_count_in_window: 0,
                        global_count_in_window: global_before,
                        circuit_tripped: true,
                    };
                }
                let was_empty = shard.buckets.is_empty();
                let mut bucket = DeterministicWindowBucket::new(now_secs, scope_win_secs);
                let cnt = bucket.record(now_secs) as usize;
                shard.buckets.insert(digest, bucket);
                if was_empty {
                    self.active_shard_mask
                        .fetch_or(1u64 << shard_idx, Ordering::Release);
                }
                cnt
            }
        };

        // 4. Commit destructive global count atomically under global_window guard; if rejected on
        //    concurrent race, roll back the per-scope burn so denied calls never consume scope quota.
        let global_cnt = if destructive {
            let mut g = lock_unpoison(&self.global_window.0);
            g.advance(now_secs, global_win_secs);
            let cur = g.effective_count(now_secs) as usize;
            if self.policy.max_global_destructive_actions > 0
                && cur >= self.policy.max_global_destructive_actions
            {
                drop(g);
                {
                    let mut shard = lock_unpoison(&self.scope_shards[shard_idx].0);
                    if let Some(bucket) = shard.buckets.get_mut(&digest) {
                        bucket.undo_last();
                    }
                }
                self.total_denied_global.fetch_add(1, Ordering::Relaxed);
                return ActionBudgetVerdict {
                    allowed: false,
                    scope: norm_cow.into_owned(),
                    reason: format!(
                        "global_destructive_circuit_breaker ({cur}/{})",
                        self.policy.max_global_destructive_actions
                    ),
                    scope_count_in_window: scope_cnt.saturating_sub(1),
                    global_count_in_window: cur,
                    circuit_tripped: true,
                };
            }
            g.record(now_secs) as usize
        } else {
            global_before
        };

        self.total_allowed.fetch_add(1, Ordering::Relaxed);
        ActionBudgetVerdict {
            allowed: true,
            scope: norm_cow.into_owned(),
            reason: "allowed".to_string(),
            scope_count_in_window: scope_cnt,
            global_count_in_window: global_cnt,
            circuit_tripped: false,
        }
    }

    fn record_idempotent_tx(&self, tx_id: &str, payload_hash: &str) -> DurableCommitOutcome {
        let clean_id = tx_id.trim();
        if clean_id.is_empty() {
            return DurableCommitOutcome::Rejected {
                tx_id: String::new(),
                reason: "empty_tx_id".to_string(),
            };
        }
        let mut ledger = lock_unpoison(&self.tx_ledger.0);
        if let Some((seq, existing_hash)) = ledger.committed_tx.get(clean_id) {
            if constant_time_eq(existing_hash.as_bytes(), payload_hash.as_bytes()) {
                self.total_deduplicated_tx.fetch_add(1, Ordering::Relaxed);
                return DurableCommitOutcome::Committed {
                    seq: *seq,
                    tx_id: clean_id.to_string(),
                    deduplicated: true,
                };
            }
            self.total_conflicting_tx.fetch_add(1, Ordering::Relaxed);
            return DurableCommitOutcome::Rejected {
                tx_id: clean_id.to_string(),
                reason: "idempotency_payload_conflict".to_string(),
            };
        }

        if ledger.committed_tx.len() >= MAX_COMMITTED_TX_ENTRIES {
            if let Some(oldest) = ledger.committed_tx_order.pop_front() {
                ledger.committed_tx.remove(&oldest);
            }
        }
        let seq = ledger.next_tx_seq;
        ledger.next_tx_seq = ledger.next_tx_seq.saturating_add(1);
        ledger
            .committed_tx
            .insert(clean_id.to_string(), (seq, payload_hash.to_string()));
        ledger.committed_tx_order.push_back(clean_id.to_string());

        DurableCommitOutcome::Committed {
            seq,
            tx_id: clean_id.to_string(),
            deduplicated: false,
        }
    }

    fn set_circuit_tripped(&self, tripped: bool, reason: &str) {
        let mut reason_guard = lock_unpoison(&self.manual_trip_reason);
        *reason_guard = if tripped {
            reason.trim().to_string()
        } else {
            self.consecutive_failures.store(0, Ordering::Release);
            String::new()
        };
        self.manual_circuit_tripped.store(tripped, Ordering::SeqCst);
    }

    fn snapshot(&self) -> ActionBudgetSnapshot {
        let now_secs = crate::plumbing::hash_and_math::now_ms() / 1_000;
        let global_in_window = {
            let mut g = lock_unpoison(&self.global_window.0);
            g.advance(now_secs, self.policy.global_window_secs.max(1));
            g.effective_count(now_secs) as usize
        };
        ActionBudgetSnapshot {
            tracked_scopes: self.tracked_scopes.load(Ordering::Acquire),
            global_in_window,
            total_allowed: self.total_allowed.load(Ordering::Relaxed),
            total_denied_scope: self.total_denied_scope.load(Ordering::Relaxed),
            total_denied_global: self.total_denied_global.load(Ordering::Relaxed),
            total_deduplicated_tx: self.total_deduplicated_tx.load(Ordering::Relaxed),
            total_conflicting_tx: self.total_conflicting_tx.load(Ordering::Relaxed),
            manual_circuit_tripped: self.manual_circuit_tripped.load(Ordering::Acquire),
        }
    }

    fn reset(&self) {
        for shard in self.scope_shards.iter() {
            lock_unpoison(&shard.0).buckets.clear();
        }
        self.active_shard_mask.store(0, Ordering::SeqCst);
        self.tracked_scopes.store(0, Ordering::SeqCst);
        *lock_unpoison(&self.global_window.0) =
            DeterministicWindowBucket::new(0, self.policy.global_window_secs.max(1));
        {
            let mut ledger = lock_unpoison(&self.tx_ledger.0);
            ledger.committed_tx.clear();
            ledger.committed_tx_order.clear();
        }
        lock_unpoison(&self.manual_trip_reason).clear();
        self.manual_circuit_tripped.store(false, Ordering::SeqCst);
        self.total_allowed.store(0, Ordering::Relaxed);
        self.total_denied_scope.store(0, Ordering::Relaxed);
        self.total_denied_global.store(0, Ordering::Relaxed);
        self.total_deduplicated_tx.store(0, Ordering::Relaxed);
        self.total_conflicting_tx.store(0, Ordering::Relaxed);
        self.consecutive_failures.store(0, Ordering::Release);
    }
}
