// [LAYER: CORE]
//! Project Equilibrium — 3-state adaptive load-shedding controller with asymmetric hysteresis,
//! minimum dwell time, Class A p99 latency tracking, and bounded Class C concurrency permits
//! (ported from `HEAV3NS-OVER` ADR-0022).

use crate::domain::interfaces::IEquilibriumController;
use crate::domain::types::equilibrium_types::{
    EquilibriumConfig, EquilibriumSnapshot, LoadShedState, LoadShedTransition, WorkloadClass,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::latency_window::StaticLatencyWindow;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const MAX_RECENT_TRANSITIONS: usize = 32;

/// Classifies an RPC or runtime operation into Class A (never starved), Class B, or Class C.
pub fn classify_rpc_method(method: &str) -> WorkloadClass {
    let m = method.trim();
    if m.starts_with("approval.")
        || m.starts_with("equilibrium.")
        || m.starts_with("lifecycle.")
        || m.starts_with("liveness.")
        || m.starts_with("resilience.")
        || m.starts_with("budget.")
        || m.starts_with("vault.")
        || m.starts_with("dr.")
        || m.starts_with("journal.")
        || m.starts_with("egress.")
        || m.starts_with("guard.")
        || m.starts_with("joy.cache")
        || matches!(
            m,
            "hello"
                | "snapshot"
                | "cancel"
                | "stop"
                | "shutdown"
                | "task.cancel"
                | "task.cancelAll"
                | "workspace.stop"
                | "overlay.humanOverride"
                | "overlay.detachHost"
                | "overlay.directCommand"
                | "voice.control"
                | "desktop.result"
                | "kanban.takeOver"
                | "kanban.resumeGui"
                | "autopilot.pause"
                | "autopilot.abort"
                | "autopilot.resolveEscalation"
                | "firewall.status"
                | "firewall.unfreezeBot"
                | "firewall.listBypasses"
                | "firewall.approveBypass"
                | "firewall.denyBypass"
                | "sandbox.status"
                | "sandbox.quarantine"
                | "sandbox.releaseQuarantine"
                | "sandbox.setTier"
                | "sandbox.updatePolicy"
                | "sandbox.purgeScratch"
                | "sandbox.setAirGap"
                | "keychain.status"
                | "keychain.store"
                | "keychain.ingestEnv"
                | "keychain.grantLease"
                | "keychain.revokeLease"
                | "keychain.expireSession"
                | "keychain.deleteSecret"
                | "keychain.previewEnvMerge"
                | "keychain.mergeEnv"
                | "keychain.restoreEnvBackup"
                | "keychain.grantAutofill"
                | "keychain.revokeAutofillGrant"
                | "keychain.executeBlindFill"
                | "keychain.storeProfile"
                | "keychain.storeDocument"
                | "keychain.stageDocumentUpload"
                | "keychain.claimStartOrResume"
                | "keychain.claimSweepDocs"
                | "keychain.claimDeferField"
                | "keychain.claimRecordStaged"
                | "rewind.status"
                | "rewind.undo"
                | "rewind.redo"
                | "rewind.checkpoint"
                | "rewind.restoreCheckpoint"
                | "rewind.prune"
                | "context.sweepPools"
                | "looping.evaluateConvergence"
                | "looping.reopen"
                | "looping.verifyCycle"
                | "orchestration.reconcile"
                | "orchestration.sweepZombies"
                | "orchestration.terminateJob"
                | "orchestration.resetBotBreaker"
        )
    {
        WorkloadClass::ClassACritical
    } else if m.starts_with("files.")
        || m.starts_with("git.")
        || m.starts_with("queue.")
        || m.starts_with("bus.")
        || m.starts_with("obs.")
        || m == "autopilot.status"
        || m == "autopilot.docsBrief"
        || m == "autopilot.ledger"
        || m == "autopilot.phases"
        || m == "autopilot.verifyPhaseGate"
        || m == "autopilot.arbiter"
        || m == "firewall.inspect"
        || m == "sandbox.inspect"
        || m == "keychain.list"
        || m == "keychain.inspectShape"
        || m == "keychain.checkOrigin"
        || m == "keychain.listAutofillGrants"
        || m == "keychain.planFormFill"
        || m == "keychain.claimReadiness"
        || m == "keychain.claimStatus"
        || m == "keychain.claimCheckNoRepeat"
        || m.starts_with("context.")
        || m.starts_with("looping.")
        || m.starts_with("orchestration.")
        || m.starts_with("work.")
        || m.starts_with("receipts.")
        || m.starts_with("state.")
        || m.starts_with("models.")
        || m.starts_with("kanban.")
        || m.starts_with("blackboard.")
        || m.starts_with("overlay.")
        || m.starts_with("project.tasks.")
        || matches!(m, "bots.list" | "bots.thread" | "projects.list" | "projects.thread" | "projects.bridge" | "projects.reconcile" | "direct.list" | "direct.thread" | "desktop.capabilities" | "storage.status")
        || m == "joy.pressure"
    {
        WorkloadClass::ClassBNonCritical
    } else {
        WorkloadClass::ClassCBackground
    }
}

#[derive(Debug)]
struct InnerState {
    state: LoadShedState,
    last_transition_ms: u64,
    class_a_latencies_us: StaticLatencyWindow<256>,
    recent_transitions: VecDeque<LoadShedTransition>,
    transitions_count: u64,
}

/// RAII concurrency permit for a Class C background operation.
pub struct EquilibriumClassCPermit {
    active_class_c: Arc<AtomicUsize>,
    released: bool,
}

impl Drop for EquilibriumClassCPermit {
    fn drop(&mut self) {
        if !self.released {
            self.released = true;
            self.active_class_c.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// Concrete Project Equilibrium controller implementing [`IEquilibriumController`].
pub struct EquilibriumController {
    config: EquilibriumConfig,
    inner: Mutex<InnerState>,
    active_class_c: Arc<AtomicUsize>,
    queued_class_c: AtomicUsize,
    shed_count: AtomicU64,
    queue_cap_shed_count: AtomicU64,
    timeout_shed_count: AtomicU64,
    saturated_shed_count: AtomicU64,
    total_admitted_a: AtomicU64,
    total_admitted_b: AtomicU64,
    total_admitted_c: AtomicU64,
}

impl Default for EquilibriumController {
    fn default() -> Self {
        Self::new(EquilibriumConfig::default())
    }
}

impl EquilibriumController {
    pub fn new(config: EquilibriumConfig) -> Self {
        Self {
            config,
            inner: Mutex::new(InnerState {
                state: LoadShedState::Normal,
                last_transition_ms: 0,
                class_a_latencies_us: StaticLatencyWindow::new(),
                recent_transitions: VecDeque::with_capacity(MAX_RECENT_TRANSITIONS),
                transitions_count: 0,
            }),
            active_class_c: Arc::new(AtomicUsize::new(0)),
            queued_class_c: AtomicUsize::new(0),
            shed_count: AtomicU64::new(0),
            queue_cap_shed_count: AtomicU64::new(0),
            timeout_shed_count: AtomicU64::new(0),
            saturated_shed_count: AtomicU64::new(0),
            total_admitted_a: AtomicU64::new(0),
            total_admitted_b: AtomicU64::new(0),
            total_admitted_c: AtomicU64::new(0),
        }
    }

    pub fn config(&self) -> &EquilibriumConfig {
        &self.config
    }

    pub fn admit_class_a(&self) {
        self.total_admitted_a.fetch_add(1, Ordering::Relaxed);
    }

    pub fn admit_class_b(&self) {
        self.total_admitted_b.fetch_add(1, Ordering::Relaxed);
    }

    pub fn try_acquire_class_c(&self) -> Result<EquilibriumClassCPermit, String> {
        self.try_acquire_class_c_at(now_ms())
    }

    pub fn try_acquire_class_c_at(&self, ts_ms: u64) -> Result<EquilibriumClassCPermit, String> {
        let current_state = self.evaluate_at(ts_ms);
        if current_state == LoadShedState::Saturated {
            self.shed_count.fetch_add(1, Ordering::Relaxed);
            self.saturated_shed_count.fetch_add(1, Ordering::Relaxed);
            return Err(
                "Equilibrium SATURATED: Class C background workload shed to protect interactive Class A latency."
                    .to_string(),
            );
        }

        let effective_cap = if current_state == LoadShedState::Protected {
            (self.config.class_c_concurrency / 2).max(1)
        } else {
            self.config.class_c_concurrency.max(1)
        };

        let mut cur = self.active_class_c.load(Ordering::Acquire);
        loop {
            if cur >= effective_cap {
                self.shed_count.fetch_add(1, Ordering::Relaxed);
                self.queue_cap_shed_count.fetch_add(1, Ordering::Relaxed);
                return Err(format!(
                    "Equilibrium {}: Class C concurrency cap ({effective_cap}) reached.",
                    current_state.slug()
                ));
            }
            match self.active_class_c.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    self.total_admitted_c.fetch_add(1, Ordering::Relaxed);
                    return Ok(EquilibriumClassCPermit {
                        active_class_c: Arc::clone(&self.active_class_c),
                        released: false,
                    });
                }
                Err(next) => cur = next,
            }
        }
    }

    pub fn set_queued_class_c(&self, depth: usize) {
        self.queued_class_c.store(depth, Ordering::Release);
    }

    pub fn record_timeout_shed(&self) {
        self.shed_count.fetch_add(1, Ordering::Relaxed);
        self.timeout_shed_count.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_class_a_latency_at(&self, latency_us: u64, ts_ms: u64) -> LoadShedState {
        let queued = self.queued_class_c.load(Ordering::Acquire);
        let mut st = lock_unpoison(&self.inner);
        st.class_a_latencies_us.record(latency_us);
        self.evaluate_locked(&mut st, queued, ts_ms)
    }

    pub fn evaluate_at(&self, ts_ms: u64) -> LoadShedState {
        let queued = self.queued_class_c.load(Ordering::Acquire);
        let mut st = lock_unpoison(&self.inner);
        self.evaluate_locked(&mut st, queued, ts_ms)
    }

    fn evaluate_locked(&self, st: &mut InnerState, queued: usize, ts_ms: u64) -> LoadShedState {
        // Mathematically exact O(1) fast path: if already Normal, queue depth is below
        // protect_queue_depth, and max(window) < protect_p99_us, then p99 < protect_p99_us
        // is guaranteed without running select_nth_unstable.
        if st.state == LoadShedState::Normal
            && queued < self.config.protect_queue_depth
            && st
                .class_a_latencies_us
                .is_guaranteed_below(self.config.protect_p99_us)
        {
            return LoadShedState::Normal;
        }
        let p99 = st.class_a_latencies_us.p99_us();

        let desired = if p99 >= self.config.saturate_p99_us
            || queued >= self.config.saturate_queue_depth
        {
            LoadShedState::Saturated
        } else if p99 >= self.config.protect_p99_us || queued >= self.config.protect_queue_depth {
            LoadShedState::Protected
        } else if p99 <= self.config.recover_p99_us
            && queued < self.config.protect_queue_depth.saturating_sub(2).max(1)
        {
            LoadShedState::Normal
        } else {
            st.state
        };

        if desired == st.state {
            return st.state;
        }

        let is_escalating = matches!(
            (st.state, desired),
            (
                LoadShedState::Normal,
                LoadShedState::Protected | LoadShedState::Saturated
            ) | (LoadShedState::Protected, LoadShedState::Saturated)
        );
        let elapsed_ms = ts_ms.saturating_sub(st.last_transition_ms);
        if !is_escalating && st.last_transition_ms > 0 && elapsed_ms < self.config.min_dwell_ms {
            return st.state;
        }

        let from = st.state;
        let next_state = match (from, desired) {
            (LoadShedState::Saturated, LoadShedState::Normal)
                if p99 > self.config.recover_p99_us / 2 =>
            {
                LoadShedState::Protected
            }
            _ => desired,
        };
        let reason = if is_escalating {
            format!("escalated(p99_us={p99}, queued_c={queued})")
        } else {
            format!("recovered(p99_us={p99}, queued_c={queued}, dwell_ms={elapsed_ms})")
        };

        st.state = next_state;
        st.last_transition_ms = ts_ms;
        st.transitions_count += 1;
        if st.recent_transitions.len() >= MAX_RECENT_TRANSITIONS {
            st.recent_transitions.pop_front();
        }
        st.recent_transitions.push_back(LoadShedTransition {
            at_ms: ts_ms,
            from,
            to: next_state,
            reason,
            class_a_p99_us: p99,
            queued_class_c: queued,
        });
        next_state
    }
}

impl IEquilibriumController for EquilibriumController {
    fn classify_method(&self, method: &str) -> WorkloadClass {
        classify_rpc_method(method)
    }

    fn record_class_a_latency_us(&self, latency_us: u64) {
        self.record_class_a_latency_at(latency_us, now_ms());
    }

    fn state(&self) -> LoadShedState {
        lock_unpoison(&self.inner).state
    }

    fn snapshot(&self) -> EquilibriumSnapshot {
        let mut st = lock_unpoison(&self.inner);
        EquilibriumSnapshot {
            state: st.state,
            class_a_p99_us: st.class_a_latencies_us.p99_us(),
            class_a_samples: st.class_a_latencies_us.len(),
            active_class_c: self.active_class_c.load(Ordering::Acquire),
            queued_class_c: self.queued_class_c.load(Ordering::Acquire),
            shed_count: self.shed_count.load(Ordering::Relaxed),
            queue_cap_shed_count: self.queue_cap_shed_count.load(Ordering::Relaxed),
            timeout_shed_count: self.timeout_shed_count.load(Ordering::Relaxed),
            saturated_shed_count: self.saturated_shed_count.load(Ordering::Relaxed),
            total_admitted_a: self.total_admitted_a.load(Ordering::Relaxed),
            total_admitted_b: self.total_admitted_b.load(Ordering::Relaxed),
            total_admitted_c: self.total_admitted_c.load(Ordering::Relaxed),
            transitions_count: st.transitions_count,
            recent_transitions: st.recent_transitions.iter().cloned().collect(),
        }
    }

    fn reset(&self) {
        let mut st = lock_unpoison(&self.inner);
        st.state = LoadShedState::Normal;
        st.last_transition_ms = 0;
        st.class_a_latencies_us.clear();
        st.recent_transitions.clear();
        st.transitions_count = 0;
        self.queued_class_c.store(0, Ordering::Release);
        self.shed_count.store(0, Ordering::Relaxed);
        self.queue_cap_shed_count.store(0, Ordering::Relaxed);
        self.timeout_shed_count.store(0, Ordering::Relaxed);
        self.saturated_shed_count.store(0, Ordering::Relaxed);
        self.total_admitted_a.store(0, Ordering::Relaxed);
        self.total_admitted_b.store(0, Ordering::Relaxed);
        self.total_admitted_c.store(0, Ordering::Relaxed);
    }
}
