// [LAYER: INFRASTRUCTURE]
//! Deterministic, deadline-bounded, lock-free adaptive settlement & outcome verification
//! shared by Tier-1 Chrome CDP (`chrome_cdp_bridge.rs`) and Tier-2 macOS AX (`chrome_macos_fallback.rs`).
//!
//! Replaces blind fixed sleeps (`45ms`, `6ms`, `40ms`, `900ms`) with monotonic-deadline adaptive
//! polling that short-circuits on the first verified UI transition while respecting `CancellationToken`
//! and `HumanOverride` at every 12ms slice.

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::cua_live_presence::is_external_human_override_active;
use crate::infrastructure::macos_subprocess_guard::sleep_interruptible;
use crate::plumbing::cua_outcome_telemetry::{
    extract_fingerprint_from_snapshot, CuaEfficiencyLedger, StateFingerprint,
};
use crate::plumbing::hash_and_math::lock_unpoison;
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Strictly bounded timing & probe budget for post-action UI settlement verification.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SettlementBudget {
    pub initial_delay_ms: u64,
    pub poll_interval_ms: u64,
    pub max_wait_ms: u64,
    pub max_probes: u32,
}

impl SettlementBudget {
    pub const fn for_click() -> Self {
        Self { initial_delay_ms: 10, poll_interval_ms: 35, max_wait_ms: 160, max_probes: 3 }
    }

    pub const fn for_fill() -> Self {
        Self { initial_delay_ms: 8, poll_interval_ms: 20, max_wait_ms: 120, max_probes: 4 }
    }

    pub const fn for_scroll() -> Self {
        Self { initial_delay_ms: 15, poll_interval_ms: 35, max_wait_ms: 150, max_probes: 3 }
    }

    #[allow(dead_code)]
    pub const fn for_navigation() -> Self {
        Self { initial_delay_ms: 80, poll_interval_ms: 120, max_wait_ms: 1_500, max_probes: 10 }
    }

    #[allow(dead_code)]
    pub const fn for_menu_open() -> Self {
        Self { initial_delay_ms: 35, poll_interval_ms: 50, max_wait_ms: 240, max_probes: 4 }
    }

    pub const fn for_key_press() -> Self {
        Self { initial_delay_ms: 12, poll_interval_ms: 30, max_wait_ms: 130, max_probes: 3 }
    }
}

/// Deterministic outcome of an adaptive settlement probe loop.
#[derive(Debug, Clone)]
pub(crate) struct SettlementResult<T> {
    pub value: Option<T>,
    #[allow(dead_code)]
    pub settled: bool,
    pub attempts: u32,
    pub elapsed_ms: u64,
    pub aborted_reason: Option<String>,
}

impl<T> SettlementResult<T> {
    #[inline]
    #[allow(dead_code)]
    pub(crate) fn did_settle(&self) -> bool {
        self.settled && self.aborted_reason.is_none()
    }
}

fn efficiency_ledger_lock() -> &'static Mutex<CuaEfficiencyLedger> {
    static LEDGER: OnceLock<Mutex<CuaEfficiencyLedger>> = OnceLock::new();
    LEDGER.get_or_init(|| Mutex::new(CuaEfficiencyLedger::default()))
}

/// Resets the shared CUA efficiency ledger when a new autonomous GUI session starts so stale
/// `noOpStreak` or `last_state_hash` values never bleed across sessions.
pub(crate) fn reset_cua_efficiency_ledger() {
    lock_unpoison(efficiency_ledger_lock()).reset();
}

/// Executes a pure outcome evaluation against the shared ledger with zero I/O held under the lock.
pub(crate) fn evaluate_with_efficiency_ledger<R, F>(f: F) -> (R, Value)
where
    F: FnOnce(&mut CuaEfficiencyLedger) -> R,
{
    let mut g = lock_unpoison(efficiency_ledger_lock());
    let out = f(&mut g);
    let summary = g.summary_json();
    (out, summary)
}

/// Runs a strictly deadline-bounded, cancellation- and override-aware settlement probe loop.
/// Short-circuits immediately the first time `is_satisfied(&observed)` returns `true`.
pub(crate) fn settle_until_predicate<T, Probe, Pred>(
    budget: SettlementBudget,
    cancel: Option<&CancellationToken>,
    check_override: bool,
    mut probe: Probe,
    mut is_satisfied: Pred,
) -> SettlementResult<T>
where
    Probe: FnMut(u32) -> Option<T>,
    Pred: FnMut(&T) -> bool,
{
    let started = Instant::now();
    let deadline = started + Duration::from_millis(budget.max_wait_ms.max(1));
    let max_probes = budget.max_probes.max(1);

    if budget.initial_delay_ms > 0 {
        let wait = Duration::from_millis(budget.initial_delay_ms).min(deadline.saturating_duration_since(Instant::now()));
        if let Err(reason) = sleep_interruptible(wait, cancel, check_override) {
            return SettlementResult {
                value: None,
                settled: false,
                attempts: 0,
                elapsed_ms: started.elapsed().as_millis() as u64,
                aborted_reason: Some(reason),
            };
        }
    }

    let mut attempts = 0u32;
    let mut last_value: Option<T> = None;

    while attempts < max_probes {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return SettlementResult {
                value: last_value,
                settled: false,
                attempts,
                elapsed_ms: started.elapsed().as_millis() as u64,
                aborted_reason: Some("OPERATION_CANCELLED: cancelled during settlement verification".to_string()),
            };
        }
        if check_override {
            if let Some(reason) = is_external_human_override_active() {
                return SettlementResult {
                    value: last_value,
                    settled: false,
                    attempts,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    aborted_reason: Some(format!("human_has_control: Human Override is active ({reason}).")),
                };
            }
        }

        attempts = attempts.saturating_add(1);
        if let Some(val) = probe(attempts) {
            if is_satisfied(&val) {
                return SettlementResult {
                    value: Some(val),
                    settled: true,
                    attempts,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    aborted_reason: None,
                };
            }
            last_value = Some(val);
        }

        if attempts >= max_probes {
            break;
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let step_ms = budget.poll_interval_ms.saturating_add((attempts.saturating_sub(1) as u64) * 10);
        let wait = Duration::from_millis(step_ms).min(deadline.saturating_duration_since(now));
        if let Err(reason) = sleep_interruptible(wait, cancel, check_override) {
            return SettlementResult {
                value: last_value,
                settled: false,
                attempts,
                elapsed_ms: started.elapsed().as_millis() as u64,
                aborted_reason: Some(reason),
            };
        }
    }

    SettlementResult {
        value: last_value,
        settled: false,
        attempts,
        elapsed_ms: started.elapsed().as_millis() as u64,
        aborted_reason: None,
    }
}

/// Computes and attaches `stateHash` + `stateFingerprint` to any AX or CDP snapshot JSON object.
pub(crate) fn attach_fingerprint_to_snapshot(snap: &mut Value) -> StateFingerprint {
    let fp = extract_fingerprint_from_snapshot(snap);
    if let Some(obj) = snap.as_object_mut() {
        obj.insert("stateHash".into(), json!(fp.combined_hash));
        obj.insert(
            "stateFingerprint".into(),
            serde_json::to_value(&fp).unwrap_or_else(|_| json!({})),
        );
    }
    fp
}

/// Patches a toggled control's `checked` bit inside a cached snapshot and recomputes its
/// [`StateFingerprint`] in-memory (<0.05ms) so fast-path toggles preserve an accurate baseline
/// for the immediately following action instead of wiping the cache.
#[allow(dead_code)]
pub(crate) fn patch_snapshot_checked_state(
    snap: &Value,
    som_id: u64,
    new_checked: bool,
) -> (Value, StateFingerprint) {
    let mut updated = snap.clone();
    if let Some(arr) = updated.get_mut("interactiveElements").and_then(Value::as_array_mut) {
        if let Some(el) = arr
            .iter_mut()
            .find(|e| e.get("somId").and_then(Value::as_u64) == Some(som_id))
        {
            if let Some(m) = el.as_object_mut() {
                m.insert("checked".into(), json!(new_checked));
            }
        }
    }
    let fp = attach_fingerprint_to_snapshot(&mut updated);
    (updated, fp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_settlement_short_circuits_fast_and_handles_delayed_spa_renders() {
        let fast_budget = SettlementBudget {
            initial_delay_ms: 0,
            poll_interval_ms: 5,
            max_wait_ms: 150,
            max_probes: 5,
        };
        // Immediate transition finishes on attempt 1!
        let r1 = settle_until_predicate(fast_budget, None, false, |_| Some(true), |&v| v);
        assert!(r1.settled);
        assert_eq!(r1.attempts, 1);
        assert!(r1.aborted_reason.is_none());

        // Delayed async SPA transition settling on attempt 3 succeeds without false no-op!
        let r2 = settle_until_predicate(fast_budget, None, false, |n| Some(n >= 3), |&v| v);
        assert!(r2.settled);
        assert_eq!(r2.attempts, 3);

        // Genuine no-op terminates strictly within max_probes without stalling.
        let r3 = settle_until_predicate(fast_budget, None, false, |_| Some(false), |&v| v);
        assert!(!r3.settled);
        assert_eq!(r3.attempts, 5);
        assert_eq!(r3.value, Some(false));
    }

    #[test]
    fn adaptive_settlement_aborts_immediately_on_cancellation() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let budget = SettlementBudget {
            initial_delay_ms: 50,
            poll_interval_ms: 50,
            max_wait_ms: 5_000,
            max_probes: 10,
        };
        let started = Instant::now();
        let res = settle_until_predicate(budget, Some(&cancel), false, |_| Some(false), |&v| v);
        assert!(!res.settled);
        assert!(res.aborted_reason.as_deref().unwrap_or("").contains("OPERATION_CANCELLED"));
        assert!(started.elapsed() < Duration::from_millis(100));
    }

    #[test]
    fn patch_snapshot_checked_state_updates_hash_in_place() {
        let snap = json!({
            "url": "https://play.google.com/console",
            "interactiveElements": [
                {"somId": 1, "role": "radiobutton", "label": "No", "checked": false}
            ],
            "textDigest": "Advertising ID"
        });
        let fp_before = extract_fingerprint_from_snapshot(&snap);
        let (patched, fp_after) = patch_snapshot_checked_state(&snap, 1, true);
        assert_eq!(patched["interactiveElements"][0]["checked"], true);
        assert_ne!(fp_before.combined_hash, fp_after.combined_hash);
        assert_eq!(patched["stateHash"], fp_after.combined_hash);
    }
}
