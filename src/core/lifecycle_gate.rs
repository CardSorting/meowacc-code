// [LAYER: CORE]
//! 5-phase live operational maintenance lifecycle gate with strict flush-before-mark semantics
//! (ported from `HEAV3NS-OVER` ADR-0022).

use crate::domain::interfaces::ILifecycleGate;
use crate::domain::types::equilibrium_types::WorkloadClass;
use crate::domain::types::lifecycle_types::{
    LifecycleAdmissionVerdict, LifecycleSnapshot, LifecycleTransitionRecord, RuntimeLifecycleMode,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const MAX_LIFECYCLE_AUDIT_RECORDS: usize = 64;

/// Strict flush outcome distinguishing `ok: true, applied: 0` (clean no-op) from `ok: false` (error).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrictFlushResult {
    pub ok: bool,
    pub applied: usize,
    pub error: Option<String>,
}

impl StrictFlushResult {
    pub fn success(applied: usize) -> Self {
        Self {
            ok: true,
            applied,
            error: None,
        }
    }

    pub fn failure(err: impl Into<String>) -> Self {
        Self {
            ok: false,
            applied: 0,
            error: Some(err.into()),
        }
    }
}

pub type StrictFlushHook = Arc<dyn Fn() -> StrictFlushResult + Send + Sync>;

/// RAII tracker for an in-flight turn/operation during `Draining` transitions.
pub struct LifecycleInFlightGuard {
    counter: Arc<AtomicUsize>,
    released: bool,
}

impl Drop for LifecycleInFlightGuard {
    fn drop(&mut self) {
        if !self.released {
            self.released = true;
            self.counter.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

struct GateState {
    mode: RuntimeLifecycleMode,
    updated_at_ms: u64,
    reason: String,
    canary_allowlist: Vec<String>,
    drain_deadline_ms: Option<u64>,
    seq: u64,
    recent_transitions: VecDeque<LifecycleTransitionRecord>,
}

/// Concrete 5-phase operational lifecycle gate implementing [`ILifecycleGate`].
pub struct RuntimeLifecycleGate {
    state: Mutex<GateState>,
    flush_hook: Mutex<StrictFlushHook>,
    active_in_flight: Arc<AtomicUsize>,
    total_rejected: AtomicU64,
    total_bypassed: AtomicU64,
    strict_flush_failures: AtomicU64,
}

impl Default for RuntimeLifecycleGate {
    fn default() -> Self {
        Self::new(Arc::new(|| {
            if meow_joy::flush_persistence_queue() {
                StrictFlushResult::success(1)
            } else {
                StrictFlushResult::failure("meow_joy_wal_flush_failed")
            }
        }))
    }
}

impl RuntimeLifecycleGate {
    pub fn new(flush_hook: StrictFlushHook) -> Self {
        Self {
            state: Mutex::new(GateState {
                mode: RuntimeLifecycleMode::Active,
                updated_at_ms: now_ms(),
                reason: "runtime_ready".to_string(),
                canary_allowlist: vec!["operator".to_string(), "canary".to_string()],
                drain_deadline_ms: None,
                seq: 0,
                recent_transitions: VecDeque::with_capacity(MAX_LIFECYCLE_AUDIT_RECORDS),
            }),
            flush_hook: Mutex::new(flush_hook),
            active_in_flight: Arc::new(AtomicUsize::new(0)),
            total_rejected: AtomicU64::new(0),
            total_bypassed: AtomicU64::new(0),
            strict_flush_failures: AtomicU64::new(0),
        }
    }

    pub fn set_flush_hook(&self, hook: StrictFlushHook) {
        *lock_unpoison(&self.flush_hook) = hook;
    }

    pub fn track_in_flight(&self) -> LifecycleInFlightGuard {
        self.active_in_flight.fetch_add(1, Ordering::AcqRel);
        LifecycleInFlightGuard {
            counter: Arc::clone(&self.active_in_flight),
            released: false,
        }
    }

    pub fn active_in_flight(&self) -> usize {
        self.active_in_flight.load(Ordering::Acquire)
    }
}

impl ILifecycleGate for RuntimeLifecycleGate {
    fn mode(&self) -> RuntimeLifecycleMode {
        lock_unpoison(&self.state).mode
    }

    fn check_admission(&self, actor: &str, class: WorkloadClass) -> LifecycleAdmissionVerdict {
        let st = lock_unpoison(&self.state);
        let norm_actor = actor.trim().to_ascii_lowercase();
        let is_allowlisted = st
            .canary_allowlist
            .iter()
            .any(|a| a.eq_ignore_ascii_case(&norm_actor))
            || norm_actor == "system";

        match st.mode {
            RuntimeLifecycleMode::Active => LifecycleAdmissionVerdict {
                allowed: true,
                mode: st.mode,
                bypassed: false,
                retry_after_secs: None,
                reason: "active".to_string(),
            },
            RuntimeLifecycleMode::Announcing => LifecycleAdmissionVerdict {
                allowed: true,
                mode: st.mode,
                bypassed: false,
                retry_after_secs: None,
                reason: format!("maintenance_announced: {}", st.reason),
            },
            RuntimeLifecycleMode::Draining => {
                if class == WorkloadClass::ClassACritical || is_allowlisted {
                    if is_allowlisted && class != WorkloadClass::ClassACritical {
                        self.total_bypassed.fetch_add(1, Ordering::Relaxed);
                    }
                    LifecycleAdmissionVerdict {
                        allowed: true,
                        mode: st.mode,
                        bypassed: is_allowlisted && class != WorkloadClass::ClassACritical,
                        retry_after_secs: None,
                        reason: "draining_critical_or_bypass_allowed".to_string(),
                    }
                } else {
                    self.total_rejected.fetch_add(1, Ordering::Relaxed);
                    let remaining_secs = st
                        .drain_deadline_ms
                        .map(|dl| dl.saturating_sub(now_ms()).div_ceil(1_000).max(1))
                        .unwrap_or(15);
                    LifecycleAdmissionVerdict {
                        allowed: false,
                        mode: st.mode,
                        bypassed: false,
                        retry_after_secs: Some(remaining_secs),
                        reason: format!("runtime_draining: {}", st.reason),
                    }
                }
            }
            RuntimeLifecycleMode::Maintenance => {
                if class == WorkloadClass::ClassACritical || is_allowlisted {
                    self.total_bypassed.fetch_add(1, Ordering::Relaxed);
                    LifecycleAdmissionVerdict {
                        allowed: true,
                        mode: st.mode,
                        bypassed: true,
                        retry_after_secs: None,
                        reason: "maintenance_operator_or_critical_bypass".to_string(),
                    }
                } else {
                    self.total_rejected.fetch_add(1, Ordering::Relaxed);
                    LifecycleAdmissionVerdict {
                        allowed: false,
                        mode: st.mode,
                        bypassed: false,
                        retry_after_secs: Some(30),
                        reason: format!("runtime_in_maintenance: {}", st.reason),
                    }
                }
            }
            RuntimeLifecycleMode::Canary => {
                if class == WorkloadClass::ClassACritical || is_allowlisted {
                    self.total_bypassed.fetch_add(1, Ordering::Relaxed);
                    LifecycleAdmissionVerdict {
                        allowed: true,
                        mode: st.mode,
                        bypassed: true,
                        retry_after_secs: None,
                        reason: "canary_allowlist_admitted".to_string(),
                    }
                } else {
                    self.total_rejected.fetch_add(1, Ordering::Relaxed);
                    LifecycleAdmissionVerdict {
                        allowed: false,
                        mode: st.mode,
                        bypassed: false,
                        retry_after_secs: Some(10),
                        reason: format!("canary_verification_only: {}", st.reason),
                    }
                }
            }
        }
    }

    fn transition(
        &self,
        target: RuntimeLifecycleMode,
        actor: &str,
        reason: &str,
        canary_allowlist: Option<Vec<String>>,
        drain_timeout_ms: Option<u64>,
    ) -> Result<LifecycleTransitionRecord, String> {
        let requires_flush = matches!(
            target,
            RuntimeLifecycleMode::Draining
                | RuntimeLifecycleMode::Maintenance
                | RuntimeLifecycleMode::Canary
                | RuntimeLifecycleMode::Active
        );
        let flush_res = if requires_flush {
            let hook = Arc::clone(&lock_unpoison(&self.flush_hook));
            hook()
        } else {
            StrictFlushResult::success(0)
        };

        if !flush_res.ok {
            self.strict_flush_failures.fetch_add(1, Ordering::Relaxed);
            return Err(format!(
                "Strict flush-before-mark aborted transition to '{}': {}",
                target.slug(),
                flush_res
                    .error
                    .unwrap_or_else(|| "durable flush returned ok=false".to_string())
            ));
        }

        let ts = now_ms();
        let mut st = lock_unpoison(&self.state);
        let from = st.mode;
        st.mode = target;
        st.updated_at_ms = ts;
        st.reason = if reason.trim().is_empty() {
            format!("transition_to_{}", target.slug())
        } else {
            reason.trim().to_string()
        };
        if let Some(allow) = canary_allowlist {
            st.canary_allowlist = allow;
        }
        st.drain_deadline_ms = if target == RuntimeLifecycleMode::Draining {
            Some(ts.saturating_add(drain_timeout_ms.unwrap_or(15_000)))
        } else {
            None
        };
        st.seq += 1;
        let record = LifecycleTransitionRecord {
            seq: st.seq,
            at_ms: ts,
            from,
            to: target,
            actor: if actor.trim().is_empty() {
                "operator".to_string()
            } else {
                actor.trim().to_string()
            },
            reason: st.reason.clone(),
            flush_ok: flush_res.ok,
            flushed_count: flush_res.applied,
        };
        if st.recent_transitions.len() >= MAX_LIFECYCLE_AUDIT_RECORDS {
            st.recent_transitions.pop_front();
        }
        st.recent_transitions.push_back(record.clone());
        Ok(record)
    }

    fn snapshot(&self) -> LifecycleSnapshot {
        let st = lock_unpoison(&self.state);
        LifecycleSnapshot {
            mode: st.mode,
            updated_at_ms: st.updated_at_ms,
            reason: st.reason.clone(),
            canary_allowlist: st.canary_allowlist.clone(),
            drain_deadline_ms: st.drain_deadline_ms,
            active_in_flight: self.active_in_flight.load(Ordering::Acquire),
            total_rejected: self.total_rejected.load(Ordering::Relaxed),
            total_bypassed: self.total_bypassed.load(Ordering::Relaxed),
            strict_flush_failures: self.strict_flush_failures.load(Ordering::Relaxed),
            recent_transitions: st.recent_transitions.iter().cloned().collect(),
        }
    }
}
