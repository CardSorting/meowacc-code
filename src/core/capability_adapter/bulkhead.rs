// [LAYER: CORE]
//! Bounded `CapabilityBulkhead` upgraded with MEOW96 `LaneBulkhead` (`ADR-0002`, `ADR-0008`,
//! `reap_zero_alloc_gate.rs`) guarantees:
//! - Cancellation-safe RAII `PendingWaitGuard` tracking `queued_depth()` (async drop leaks 0 slots).
//! - Half-Open Circuit Breaker separating caller `4xx` validation errors from `5xx`/provider faults.
//! - Netflix Gradient2 + AIMD RTT observability (`effective_limit`, `baseline_rtt_ms`, `short_rtt_ms`).

use crate::domain::types::capability_admission::CapabilityAdmissionError;
use crate::domain::types::capability_lane::{
    CapabilityLane, CapabilityLanePolicy, CapabilityLaneSnapshot,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::streaming_crypto::{compute_gradient2_aimd, Gradient2StepInput};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

const DEFAULT_BREAKER_THRESHOLD: u32 = 5;
const DEFAULT_BREAKER_COOLDOWN_MS: u64 = 5_000;

struct AdaptiveBreakerState {
    effective_limit: usize,
    baseline_rtt_ms: f64,
    short_rtt_ms: f64,
    consecutive_failures: u32,
    breaker_threshold: u32,
    breaker_cooldown_ms: u64,
    breaker_open_until_ms: Option<u64>,
    half_open_probe_in_flight: bool,
    circuit_trips_total: u64,
    last_adjustment_reason: &'static str,
}

struct BulkheadState {
    lane: CapabilityLane,
    policy: CapabilityLanePolicy,
    semaphore: Arc<Semaphore>,
    slot_released: Notify,
    adaptive: Mutex<AdaptiveBreakerState>,
    effective_limit_atomic: AtomicUsize,
    in_flight: AtomicUsize,
    queued: AtomicUsize,
    peak_in_flight: AtomicUsize,
    admitted_total: AtomicU64,
    shed_total: AtomicU64,
    max_wait_ms: AtomicU64,
}

impl BulkheadState {
    fn record_outcome(&self, succeeded: bool, throttled: bool, latency_ms: f64, is_probe: bool) {
        let now = now_ms();
        let queued = self.queued.load(Ordering::Acquire);
        let mut st = lock_unpoison(&self.adaptive);
        if is_probe {
            st.half_open_probe_in_flight = false;
            if succeeded && !throttled {
                st.breaker_open_until_ms = None;
                st.consecutive_failures = 0;
                st.last_adjustment_reason = "half_open_probe_closed";
            } else {
                st.breaker_open_until_ms = Some(now.saturating_add(st.breaker_cooldown_ms));
                st.circuit_trips_total = st.circuit_trips_total.saturating_add(1);
                st.last_adjustment_reason = "half_open_probe_reopened";
            }
        } else if succeeded && !throttled {
            st.consecutive_failures = 0;
            let sample = latency_ms.max(0.5);
            if st.baseline_rtt_ms <= 0.0 {
                st.baseline_rtt_ms = sample;
                st.short_rtt_ms = sample;
            } else {
                st.baseline_rtt_ms = st.baseline_rtt_ms * 0.95 + sample * 0.05;
                st.short_rtt_ms = st.short_rtt_ms * 0.70 + sample * 0.30;
            }
        } else {
            st.consecutive_failures = st.consecutive_failures.saturating_add(1);
            if st.consecutive_failures >= st.breaker_threshold.max(1) {
                st.breaker_open_until_ms = Some(now.saturating_add(st.breaker_cooldown_ms));
                st.circuit_trips_total = st.circuit_trips_total.saturating_add(1);
                st.last_adjustment_reason = "circuit_breaker_tripped";
            }
        }

        let step = compute_gradient2_aimd(Gradient2StepInput {
            current_limit: st.effective_limit,
            min_limit: 1,
            max_limit: self.policy.max_in_flight.max(1),
            baseline_rtt_ms: st.baseline_rtt_ms,
            short_rtt_ms: st.short_rtt_ms,
            queued_waiters: queued,
            throttled,
            succeeded,
        });
        st.effective_limit = step.next_limit;
        self.effective_limit_atomic
            .store(step.next_limit, Ordering::Release);
        if !is_probe && st.breaker_open_until_ms.is_none() {
            st.last_adjustment_reason = step.reason;
        }
    }

    /// Linearizable atomic CAS reservation guaranteeing concurrent callers can NEVER
    /// transiently overshoot `effective_limit_atomic` (re-reading the live limit inside the CAS loop).
    fn try_reserve_in_flight(&self, is_probe: bool) -> bool {
        let max_cap = self.policy.max_in_flight.max(1);
        match self
            .in_flight
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
                let cap = if is_probe {
                    max_cap
                } else {
                    self.effective_limit_atomic
                        .load(Ordering::Acquire)
                        .clamp(1, max_cap)
                };
                (cur < cap).then_some(cur + 1)
            }) {
            Ok(prev) => {
                self.peak_in_flight.fetch_max(prev + 1, Ordering::Relaxed);
                self.admitted_total.fetch_add(1, Ordering::Relaxed);
                true
            }
            Err(_) => false,
        }
    }

    fn is_probe_still_eligible(&self) -> bool {
        let now = now_ms();
        let st = lock_unpoison(&self.adaptive);
        st.breaker_open_until_ms.is_none_or(|until| now >= until)
    }

    fn check_breaker_before_acquire(&self) -> Result<bool, u64> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.adaptive);
        if let Some(until) = st.breaker_open_until_ms {
            if now < until {
                return Err(until.saturating_sub(now).max(50));
            }
            if st.half_open_probe_in_flight {
                return Err(200);
            }
            st.half_open_probe_in_flight = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn release_half_open_probe_if_aborted(&self, is_probe: bool) {
        if is_probe {
            lock_unpoison(&self.adaptive).half_open_probe_in_flight = false;
        }
    }
}

/// Cancellation-safe RAII guard ensuring async task drop during semaphore wait NEVER leaks
/// `queued` depth or leaves `half_open_probe_in_flight` wedged (`MEOW96 LaneBulkhead`).
struct PendingWaitGuard<'a> {
    state: &'a BulkheadState,
    queued_armed: bool,
    probe_armed: bool,
}

impl<'a> PendingWaitGuard<'a> {
    fn new(state: &'a BulkheadState, is_probe: bool) -> Self {
        Self {
            state,
            queued_armed: false,
            probe_armed: is_probe,
        }
    }

    fn enter_queue(&mut self) {
        self.state.queued.fetch_add(1, Ordering::AcqRel);
        self.queued_armed = true;
    }

    fn disarm(mut self) {
        if self.queued_armed {
            self.queued_armed = false;
            self.state.queued.fetch_sub(1, Ordering::AcqRel);
        }
        self.probe_armed = false;
    }
}

impl Drop for PendingWaitGuard<'_> {
    fn drop(&mut self) {
        if self.queued_armed {
            self.queued_armed = false;
            self.state.queued.fetch_sub(1, Ordering::AcqRel);
        }
        if self.probe_armed {
            self.probe_armed = false;
            self.state.release_half_open_probe_if_aborted(true);
        }
    }
}

/// Panic-safe RAII lease on a `CapabilityLane` with explicit 4xx-vs-5xx outcome reporting.
pub struct CapabilityPermit {
    state: Arc<BulkheadState>,
    permit: Option<OwnedSemaphorePermit>,
    started_at: Instant,
    is_probe: bool,
    recorded: AtomicBool,
}

impl CapabilityPermit {
    pub fn lane(&self) -> CapabilityLane {
        self.state.lane
    }

    /// Records healthy execution (also used for `4xx` caller validation errors so bad user
    /// arguments never trip the infrastructure circuit breaker).
    pub fn mark_success(&self) {
        if !self.recorded.swap(true, Ordering::AcqRel) {
            let ms = self.started_at.elapsed().as_secs_f64() * 1_000.0;
            self.state.record_outcome(true, false, ms, self.is_probe);
        }
    }

    /// Records an infrastructure/provider failure or upstream `429/503` throttle.
    pub fn mark_failure(&self, throttled: bool) {
        if !self.recorded.swap(true, Ordering::AcqRel) {
            let ms = self.started_at.elapsed().as_secs_f64() * 1_000.0;
            self.state
                .record_outcome(false, throttled, ms, self.is_probe);
        }
    }

    /// Classifies an HTTP status code so caller `4xx` (except `429`) never opens the breaker,
    /// while `429` signals throttling and `5xx` signals infrastructure failure.
    pub fn record_http_status(&self, status_code: u16) {
        if status_code == 429 {
            self.mark_failure(true);
        } else if status_code >= 500 {
            self.mark_failure(false);
        } else {
            self.mark_success();
        }
    }
}

impl Drop for CapabilityPermit {
    fn drop(&mut self) {
        if !self.recorded.swap(true, Ordering::AcqRel) {
            let ms = self.started_at.elapsed().as_secs_f64() * 1_000.0;
            // Fail-safe: an unmarked Half-Open probe or panicking task MUST NEVER falsely close an open breaker!
            let implicit_ok = !self.is_probe && !std::thread::panicking();
            self.state
                .record_outcome(implicit_ok, false, ms, self.is_probe);
        }
        // Release semaphore permit BEFORE decrementing in_flight & notifying waiters so woken
        // callers immediately observe both the freed semaphore permit and freed CAS slot.
        drop(self.permit.take());
        self.state.in_flight.fetch_sub(1, Ordering::AcqRel);
        self.state.slot_released.notify_waiters();
    }
}

/// Bounded adaptive bulkhead protecting a single `CapabilityLane`.
#[derive(Clone)]
pub struct CapabilityBulkhead {
    state: Arc<BulkheadState>,
}

impl CapabilityBulkhead {
    pub fn new(lane: CapabilityLane, policy: CapabilityLanePolicy) -> Self {
        Self::with_breaker(
            lane,
            policy,
            DEFAULT_BREAKER_THRESHOLD,
            DEFAULT_BREAKER_COOLDOWN_MS,
        )
    }

    pub fn with_breaker(
        lane: CapabilityLane,
        policy: CapabilityLanePolicy,
        breaker_threshold: u32,
        breaker_cooldown_ms: u64,
    ) -> Self {
        let max_in_flight = policy.max_in_flight.max(1);
        let normalized = CapabilityLanePolicy {
            max_in_flight,
            queue_wait_ms: policy.queue_wait_ms,
            retry_after_ms: policy.retry_after_ms.max(50),
        };
        Self {
            state: Arc::new(BulkheadState {
                lane,
                policy: normalized,
                semaphore: Arc::new(Semaphore::new(max_in_flight)),
                slot_released: Notify::new(),
                adaptive: Mutex::new(AdaptiveBreakerState {
                    effective_limit: max_in_flight,
                    baseline_rtt_ms: 0.0,
                    short_rtt_ms: 0.0,
                    consecutive_failures: 0,
                    breaker_threshold: breaker_threshold.max(1),
                    breaker_cooldown_ms: breaker_cooldown_ms.max(50),
                    breaker_open_until_ms: None,
                    half_open_probe_in_flight: false,
                    circuit_trips_total: 0,
                    last_adjustment_reason: "initialized",
                }),
                effective_limit_atomic: AtomicUsize::new(max_in_flight),
                in_flight: AtomicUsize::new(0),
                queued: AtomicUsize::new(0),
                peak_in_flight: AtomicUsize::new(0),
                admitted_total: AtomicU64::new(0),
                shed_total: AtomicU64::new(0),
                max_wait_ms: AtomicU64::new(0),
            }),
        }
    }

    pub fn policy(&self) -> CapabilityLanePolicy {
        self.state.policy
    }

    pub fn queued_depth(&self) -> usize {
        self.state.queued.load(Ordering::Acquire)
    }

    pub fn circuit_trips_total(&self) -> u64 {
        lock_unpoison(&self.state.adaptive).circuit_trips_total
    }

    pub fn effective_limit(&self) -> usize {
        lock_unpoison(&self.state.adaptive).effective_limit
    }

    fn try_admit(
        &self,
        permit: OwnedSemaphorePermit,
        is_probe: bool,
    ) -> Result<CapabilityPermit, CapabilityAdmissionError> {
        if is_probe && !self.state.is_probe_still_eligible() {
            drop(permit);
            self.state.release_half_open_probe_if_aborted(true);
            self.state.shed_total.fetch_add(1, Ordering::Relaxed);
            return Err(CapabilityAdmissionError::LaneSaturated {
                lane: self.state.lane,
                max_in_flight: self.state.effective_limit_atomic.load(Ordering::Acquire),
                retry_after_ms: self.state.policy.retry_after_ms,
            });
        }
        if !self.state.try_reserve_in_flight(is_probe) {
            drop(permit);
            self.state.release_half_open_probe_if_aborted(is_probe);
            self.state.shed_total.fetch_add(1, Ordering::Relaxed);
            return Err(CapabilityAdmissionError::LaneSaturated {
                lane: self.state.lane,
                max_in_flight: self.state.effective_limit_atomic.load(Ordering::Acquire),
                retry_after_ms: self.state.policy.retry_after_ms,
            });
        }
        Ok(CapabilityPermit {
            state: Arc::clone(&self.state),
            permit: Some(permit),
            started_at: Instant::now(),
            is_probe,
            recorded: AtomicBool::new(false),
        })
    }

    /// Non-blocking admission attempt (zero wait, CAS-linearizable against Gradient2 limit).
    pub fn try_acquire(&self) -> Result<CapabilityPermit, CapabilityAdmissionError> {
        let is_probe = match self.state.check_breaker_before_acquire() {
            Ok(p) => p,
            Err(retry_ms) => {
                self.state.shed_total.fetch_add(1, Ordering::Relaxed);
                return Err(CapabilityAdmissionError::LaneSaturated {
                    lane: self.state.lane,
                    max_in_flight: self.state.policy.max_in_flight,
                    retry_after_ms: retry_ms,
                });
            }
        };
        match Arc::clone(&self.state.semaphore).try_acquire_owned() {
            Ok(permit) => self.try_admit(permit, is_probe),
            Err(_) => {
                self.state.release_half_open_probe_if_aborted(is_probe);
                self.state.shed_total.fetch_add(1, Ordering::Relaxed);
                Err(CapabilityAdmissionError::LaneSaturated {
                    lane: self.state.lane,
                    max_in_flight: self.state.policy.max_in_flight,
                    retry_after_ms: self.state.policy.retry_after_ms,
                })
            }
        }
    }

    /// Cancellation-safe async admission with bounded queue wait across BOTH semaphore saturation
    /// AND Gradient2 adaptive shrinkage (`effective_limit < max_in_flight`).
    pub async fn acquire(&self) -> Result<CapabilityPermit, CapabilityAdmissionError> {
        let is_probe = match self.state.check_breaker_before_acquire() {
            Ok(p) => p,
            Err(retry_ms) => {
                self.state.shed_total.fetch_add(1, Ordering::Relaxed);
                return Err(CapabilityAdmissionError::LaneSaturated {
                    lane: self.state.lane,
                    max_in_flight: self.state.effective_limit_atomic.load(Ordering::Acquire),
                    retry_after_ms: retry_ms,
                });
            }
        };
        let mut wait_guard = PendingWaitGuard::new(&self.state, is_probe);
        let started = Instant::now();
        let deadline = started + Duration::from_millis(self.state.policy.queue_wait_ms);
        let mut entered_queue = false;

        loop {
            // Register Notify listener BEFORE probing slots so no concurrent permit drop can slip past.
            let notified = self.state.slot_released.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            if is_probe && !self.state.is_probe_still_eligible() {
                drop(wait_guard);
                self.state.shed_total.fetch_add(1, Ordering::Relaxed);
                return Err(CapabilityAdmissionError::LaneSaturated {
                    lane: self.state.lane,
                    max_in_flight: self.state.effective_limit_atomic.load(Ordering::Acquire),
                    retry_after_ms: self.state.policy.retry_after_ms,
                });
            }

            if let Ok(permit) = Arc::clone(&self.state.semaphore).try_acquire_owned() {
                if self.state.try_reserve_in_flight(is_probe) {
                    wait_guard.disarm();
                    if entered_queue {
                        let waited = started.elapsed().as_millis() as u64;
                        self.state.max_wait_ms.fetch_max(waited, Ordering::Relaxed);
                    }
                    return Ok(CapabilityPermit {
                        state: Arc::clone(&self.state),
                        permit: Some(permit),
                        started_at: Instant::now(),
                        is_probe,
                        recorded: AtomicBool::new(false),
                    });
                }
                // Gradient2 effective_limit < max_in_flight: release semaphore permit before waiting.
                drop(permit);
            } else if self.state.semaphore.is_closed() {
                drop(wait_guard);
                self.state.shed_total.fetch_add(1, Ordering::Relaxed);
                return Err(CapabilityAdmissionError::Closed {
                    lane: self.state.lane,
                });
            }

            if self.state.policy.queue_wait_ms == 0 {
                drop(wait_guard);
                self.state.shed_total.fetch_add(1, Ordering::Relaxed);
                return Err(CapabilityAdmissionError::LaneSaturated {
                    lane: self.state.lane,
                    max_in_flight: self.state.effective_limit_atomic.load(Ordering::Acquire),
                    retry_after_ms: self.state.policy.retry_after_ms,
                });
            }
            if !entered_queue {
                wait_guard.enter_queue();
                entered_queue = true;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() || tokio::time::timeout(remaining, notified).await.is_err() {
                drop(wait_guard);
                let waited = started.elapsed().as_millis() as u64;
                self.state.max_wait_ms.fetch_max(waited, Ordering::Relaxed);
                self.state.shed_total.fetch_add(1, Ordering::Relaxed);
                return Err(CapabilityAdmissionError::QueueTimeout {
                    lane: self.state.lane,
                    waited_ms: waited,
                    retry_after_ms: self.state.policy.retry_after_ms,
                });
            }
        }
    }

    pub fn snapshot(&self) -> CapabilityLaneSnapshot {
        CapabilityLaneSnapshot {
            lane: self.state.lane,
            max_in_flight: self.state.policy.max_in_flight,
            in_flight: self.state.in_flight.load(Ordering::Acquire),
            peak_in_flight: self.state.peak_in_flight.load(Ordering::Relaxed),
            admitted_total: self.state.admitted_total.load(Ordering::Relaxed),
            shed_total: self.state.shed_total.load(Ordering::Relaxed),
            max_wait_ms: self.state.max_wait_ms.load(Ordering::Relaxed),
        }
    }
}
