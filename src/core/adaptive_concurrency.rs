// [LAYER: CORE]
//! Evidence-driven Netflix Gradient2 + AIMD Adaptive Concurrency Governor
//! (`AdaptiveConcurrencyGovernor`) coupling `EquilibriumController`, queue wait latency,
//! runner latency inflation (baseline EMA vs rolling p95), failure/throttle rates,
//! cooldown dwell hysteresis, and downstream integration/verification backlogs into dynamic,
//! lock-free-across-await worker permits.

use crate::core::equilibrium_controller::EquilibriumController;
use crate::domain::interfaces::IEquilibriumController;
use crate::domain::types::equilibrium_types::LoadShedState;
use crate::domain::types::worker_pool_types::AdaptiveConcurrencySnapshot;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::work_dag_math::{
    compute_aimd_concurrency_step, rolling_p95_ms, AimdSignals,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::Notify;

const MAX_LATENCY_WINDOW: usize = 64;
const MAX_OUTCOME_WINDOW: usize = 32;
const DEFAULT_MIN_INCREASE_DWELL_MS: u64 = 0;

struct GovernorInner {
    current_limit: usize,
    min_limit: usize,
    max_limit: usize,
    fixed_mode: bool,
    queue_wait_ms: VecDeque<u64>,
    run_latency_ms: VecDeque<u64>,
    baseline_run_ms: u64,
    recent_outcomes_ok: VecDeque<bool>,
    clean_since_adjust: u32,
    recent_throttles: u32,
    integration_backlog: usize,
    verification_backlog: usize,
    last_increase_at_ms: u64,
    min_increase_dwell_ms: u64,
    consecutive_failures: u32,
    breaker_threshold: u32,
    breaker_cooldown_ms: u64,
    breaker_open_until_ms: Option<u64>,
    half_open_probe_in_flight: bool,
    last_reason: String,
    adjustments_total: u64,
}

/// Panic-safe RAII worker permit that releases its concurrency slot on drop and notifies waiters.
pub struct AdaptiveWorkerPermit {
    in_flight: Arc<AtomicUsize>,
    notify: Arc<Notify>,
    waited_ms: u64,
}

impl AdaptiveWorkerPermit {
    pub fn waited_ms(&self) -> u64 {
        self.waited_ms
    }
}

impl Drop for AdaptiveWorkerPermit {
    fn drop(&mut self) {
        self.in_flight.fetch_sub(1, Ordering::AcqRel);
        self.notify.notify_waiters();
    }
}

/// Dynamic concurrency controller supporting both fixed and Gradient2 + AIMD adaptive pools.
pub struct AdaptiveConcurrencyGovernor {
    pool_name: String,
    inner: Mutex<GovernorInner>,
    in_flight: Arc<AtomicUsize>,
    peak_in_flight: AtomicUsize,
    notify: Arc<Notify>,
    equilibrium: Option<Arc<EquilibriumController>>,
}

impl AdaptiveConcurrencyGovernor {
    pub fn adaptive(
        pool_name: impl Into<String>,
        min_limit: usize,
        initial_limit: usize,
        max_limit: usize,
        equilibrium: Option<Arc<EquilibriumController>>,
    ) -> Self {
        let min_l = min_limit.max(1);
        let max_l = max_limit.max(min_l);
        let init = initial_limit.clamp(min_l, max_l);
        Self {
            pool_name: pool_name.into(),
            inner: Mutex::new(GovernorInner {
                current_limit: init,
                min_limit: min_l,
                max_limit: max_l,
                fixed_mode: false,
                queue_wait_ms: VecDeque::with_capacity(MAX_LATENCY_WINDOW),
                run_latency_ms: VecDeque::with_capacity(MAX_LATENCY_WINDOW),
                baseline_run_ms: 0,
                recent_outcomes_ok: VecDeque::with_capacity(MAX_OUTCOME_WINDOW),
                clean_since_adjust: 0,
                recent_throttles: 0,
                integration_backlog: 0,
                verification_backlog: 0,
                last_increase_at_ms: 0,
                min_increase_dwell_ms: DEFAULT_MIN_INCREASE_DWELL_MS,
                consecutive_failures: 0,
                breaker_threshold: 5,
                breaker_cooldown_ms: 500,
                breaker_open_until_ms: None,
                half_open_probe_in_flight: false,
                last_reason: "initialized_adaptive_gradient2".to_string(),
                adjustments_total: 0,
            }),
            in_flight: Arc::new(AtomicUsize::new(0)),
            peak_in_flight: AtomicUsize::new(0),
            notify: Arc::new(Notify::new()),
            equilibrium,
        }
    }

    pub fn fixed(
        pool_name: impl Into<String>,
        limit: usize,
        equilibrium: Option<Arc<EquilibriumController>>,
    ) -> Self {
        let cap = limit.max(1);
        let gov = Self::adaptive(pool_name, cap, cap, cap, equilibrium);
        {
            let mut st = lock_unpoison(&gov.inner);
            st.fixed_mode = true;
            st.last_reason = "fixed_concurrency_mode".to_string();
        }
        gov
    }

    pub fn with_increase_dwell_ms(self, dwell_ms: u64) -> Self {
        lock_unpoison(&self.inner).min_increase_dwell_ms = dwell_ms;
        self
    }

    pub fn with_circuit_breaker(self, threshold: u32, cooldown_ms: u64) -> Self {
        {
            let mut st = lock_unpoison(&self.inner);
            st.breaker_threshold = threshold.max(1);
            st.breaker_cooldown_ms = cooldown_ms.max(10);
        }
        self
    }

    pub fn is_circuit_open(&self) -> bool {
        let now = now_ms();
        lock_unpoison(&self.inner)
            .breaker_open_until_ms
            .is_some_and(|until| now < until)
    }

    pub fn circuit_remaining_ms(&self) -> Option<u64> {
        let now = now_ms();
        lock_unpoison(&self.inner)
            .breaker_open_until_ms
            .and_then(|until| (now < until).then(|| until.saturating_sub(now)))
    }

    pub fn current_limit(&self) -> usize {
        lock_unpoison(&self.inner).current_limit
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }

    pub fn peak_in_flight(&self) -> usize {
        self.peak_in_flight.load(Ordering::Relaxed)
    }

    /// Non-blocking slot acquisition respecting the live dynamic limit and half-open circuit breaker.
    pub fn try_acquire(&self) -> Option<AdaptiveWorkerPermit> {
        let now = now_ms();
        let limit = {
            let mut st = lock_unpoison(&self.inner);
            if let Some(until) = st.breaker_open_until_ms {
                if now < until {
                    return None;
                }
                // Cooldown elapsed: admit exactly ONE Half-Open probe permit.
                if st.half_open_probe_in_flight {
                    return None;
                }
                st.half_open_probe_in_flight = true;
                1
            } else {
                st.current_limit
            }
        };
        let mut cur = self.in_flight.load(Ordering::Acquire);
        loop {
            if cur >= limit {
                return None;
            }
            match self.in_flight.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    self.peak_in_flight.fetch_max(cur + 1, Ordering::Relaxed);
                    return Some(AdaptiveWorkerPermit {
                        in_flight: Arc::clone(&self.in_flight),
                        notify: Arc::clone(&self.notify),
                        waited_ms: 0,
                    });
                }
                Err(next) => cur = next,
            }
        }
    }

    /// Async slot acquisition without holding any mutex across `.await`.
    pub async fn acquire(&self) -> AdaptiveWorkerPermit {
        let started = Instant::now();
        loop {
            let notified = self.notify.notified();
            if let Some(mut permit) = self.try_acquire() {
                let waited = started.elapsed().as_millis() as u64;
                permit.waited_ms = waited;
                self.record_queue_wait(waited);
                return permit;
            }
            notified.await;
        }
    }

    pub fn record_queue_wait(&self, wait_ms: u64) {
        let mut st = lock_unpoison(&self.inner);
        if st.queue_wait_ms.len() >= MAX_LATENCY_WINDOW {
            st.queue_wait_ms.pop_front();
        }
        st.queue_wait_ms.push_back(wait_ms);
    }

    pub fn update_pipeline_backlogs(&self, integration_backlog: usize, verification_backlog: usize) {
        let mut st = lock_unpoison(&self.inner);
        st.integration_backlog = integration_backlog;
        st.verification_backlog = verification_backlog;
    }

    /// Records a runner outcome without an explicit run-duration sample.
    pub fn record_outcome(&self, succeeded: bool, throttled: bool) -> AdaptiveConcurrencySnapshot {
        self.record_outcome_with_latency(succeeded, throttled, None)
    }

    /// Records outcome + run-latency sample (enabling Netflix Gradient2 latency-inflation detection).
    pub fn record_outcome_with_latency(
        &self,
        succeeded: bool,
        throttled: bool,
        run_duration_ms: Option<u64>,
    ) -> AdaptiveConcurrencySnapshot {
        let now = now_ms();
        let eq_state = self
            .equilibrium
            .as_ref()
            .map(|e| e.state())
            .unwrap_or(LoadShedState::Normal);
        let mut st = lock_unpoison(&self.inner);
        if st.recent_outcomes_ok.len() >= MAX_OUTCOME_WINDOW {
            st.recent_outcomes_ok.pop_front();
        }
        st.recent_outcomes_ok.push_back(succeeded && !throttled);
        if let Some(lat) = run_duration_ms {
            if st.run_latency_ms.len() >= MAX_LATENCY_WINDOW {
                st.run_latency_ms.pop_front();
            }
            st.run_latency_ms.push_back(lat);
            if succeeded && !throttled && lat > 0 {
                if st.baseline_run_ms == 0 {
                    st.baseline_run_ms = lat;
                } else if lat < st.baseline_run_ms {
                    // Fast downward tracking of true unloaded baseline RTT.
                    st.baseline_run_ms = (st.baseline_run_ms * 3 + lat) / 4;
                } else {
                    // Slow upward drift so transient congestion spikes are detected instead of normalized.
                    st.baseline_run_ms = (st.baseline_run_ms * 19 + lat) / 20;
                }
            }
        }
        if throttled {
            st.recent_throttles = st.recent_throttles.saturating_add(1);
            st.clean_since_adjust = 0;
            st.consecutive_failures = st.consecutive_failures.saturating_add(1);
        } else if succeeded {
            st.clean_since_adjust = st.clean_since_adjust.saturating_add(1);
            st.consecutive_failures = 0;
            st.breaker_open_until_ms = None;
            st.half_open_probe_in_flight = false;
        } else {
            st.clean_since_adjust = 0;
            st.consecutive_failures = st.consecutive_failures.saturating_add(1);
        }
        if !succeeded || throttled {
            let was_half_open = st.half_open_probe_in_flight;
            st.half_open_probe_in_flight = false;
            if was_half_open || st.consecutive_failures >= st.breaker_threshold {
                st.breaker_open_until_ms = Some(now.saturating_add(st.breaker_cooldown_ms));
                st.last_reason = "circuit_breaker_opened".to_string();
            }
        }

        let failures = st.recent_outcomes_ok.iter().filter(|&&ok| !ok).count();
        let total = st.recent_outcomes_ok.len().max(1);
        let failure_rate_pct = ((failures * 100) / total).min(100) as u8;
        let wait_p95 = rolling_p95_ms(&st.queue_wait_ms);
        let run_p95 = rolling_p95_ms(&st.run_latency_ms);

        let mut woke = false;
        if !st.fixed_mode {
            let ms_since_inc = if st.last_increase_at_ms == 0 {
                u64::MAX
            } else {
                now.saturating_sub(st.last_increase_at_ms)
            };
            let decision = compute_aimd_concurrency_step(AimdSignals {
                current_limit: st.current_limit,
                min_limit: st.min_limit,
                max_limit: st.max_limit,
                observed_throttle_events: st.recent_throttles,
                observed_failure_rate_pct: failure_rate_pct,
                queue_wait_p95_ms: wait_p95,
                baseline_run_latency_ms: st.baseline_run_ms,
                current_run_p95_ms: run_p95,
                integration_backlog: st.integration_backlog,
                verification_backlog: st.verification_backlog,
                equilibrium_saturated: eq_state == LoadShedState::Saturated,
                equilibrium_protected: eq_state == LoadShedState::Protected,
                clean_completions_since_adjust: st.clean_since_adjust,
                ms_since_last_increase: ms_since_inc,
                min_increase_dwell_ms: st.min_increase_dwell_ms,
            });
            if decision.next_limit != st.current_limit {
                if decision.next_limit > st.current_limit {
                    woke = true;
                    st.last_increase_at_ms = now;
                }
                st.current_limit = decision.next_limit;
                st.last_reason = decision.reason.to_string();
                st.adjustments_total = st.adjustments_total.saturating_add(1);
                st.clean_since_adjust = 0;
                st.recent_throttles = 0;
            }
        }
        let snap = self.snapshot_locked(&st, eq_state, failure_rate_pct, wait_p95);
        drop(st);
        if woke {
            self.notify.notify_waiters();
        }
        snap
    }

    pub fn snapshot(&self) -> AdaptiveConcurrencySnapshot {
        let eq_state = self
            .equilibrium
            .as_ref()
            .map(|e| e.state())
            .unwrap_or(LoadShedState::Normal);
        let st = lock_unpoison(&self.inner);
        let failures = st.recent_outcomes_ok.iter().filter(|&&ok| !ok).count();
        let total = st.recent_outcomes_ok.len().max(1);
        let failure_rate_pct = ((failures * 100) / total).min(100) as u8;
        let wait_p95 = rolling_p95_ms(&st.queue_wait_ms);
        self.snapshot_locked(&st, eq_state, failure_rate_pct, wait_p95)
    }

    fn snapshot_locked(
        &self,
        st: &GovernorInner,
        eq_state: LoadShedState,
        failure_rate_pct: u8,
        wait_p95: u64,
    ) -> AdaptiveConcurrencySnapshot {
        AdaptiveConcurrencySnapshot {
            pool_name: self.pool_name.clone(),
            current_limit: st.current_limit,
            min_limit: st.min_limit,
            max_limit: st.max_limit,
            in_flight: self.in_flight.load(Ordering::Acquire),
            queue_wait_p95_ms: wait_p95,
            integration_backlog: st.integration_backlog,
            verification_backlog: st.verification_backlog,
            failure_rate_pct,
            recent_throttle_events: st.recent_throttles,
            equilibrium_state: eq_state.slug().to_string(),
            last_adjustment_reason: st.last_reason.clone(),
            adjustments_total: st.adjustments_total,
        }
    }
}
