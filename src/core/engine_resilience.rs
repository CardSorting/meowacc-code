// [LAYER: CORE]
//! `AgentEngine` live-service resilience accessors & unified non-blocking forensic pathway:
//! Project Equilibrium, 64-shard Zero-Clone `StripedSessionBus`, 5-phase `RuntimeLifecycleGate`,
//! `DecisionLivenessGuard`, `ActionBudgetGuard`, `ActionSequenceGuard`, Off-Lock Group-Commit
//! CRC32 `IActionEventJournal`, bounded ring-buffer `ObservabilityHub`, and HS-25 Air-Gap Egress
//! (ported from `HEAV3NS-OVER` ADR-0022/0023).

use crate::core::action_budget_guard::ActionBudgetGuard;
use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::EquilibriumController;
use crate::core::lifecycle_gate::RuntimeLifecycleGate;
use crate::core::observability_hub::ObservabilityHub;
use crate::core::striped_session_bus::StripedSessionBus;
use crate::domain::interfaces::{
    IActionBudgetGuard, IActionEventJournal, IEquilibriumController, ILifecycleGate,
    IObservabilityHub, ISessionEventBus, IStorageDrManager,
};
use crate::domain::types::journal_types::ActionEventRecord;
use crate::domain::types::observability_types::ObsSeverity;
use crate::plumbing::egress_guard::is_local_only_egress_locked;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::liveness_guard::{
    DecisionLivenessGuard, LivenessStats, LivenessStepInput, LivenessVerdict,
};
use crate::plumbing::sequence_guard::{
    ActionFrameEnvelope, ActionGuardVerdict, ActionSequenceGuard, SequenceGuardStats,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

impl AgentEngine {
    pub fn equilibrium(&self) -> Arc<EquilibriumController> {
        Arc::clone(&self.equilibrium)
    }

    pub fn lifecycle_gate(&self) -> Arc<RuntimeLifecycleGate> {
        Arc::clone(&self.lifecycle_gate)
    }

    pub fn session_bus(&self) -> Arc<StripedSessionBus> {
        Arc::clone(&self.session_bus)
    }

    pub fn observability(&self) -> Arc<ObservabilityHub> {
        Arc::clone(&self.observability)
    }

    pub fn liveness_guard(&self) -> &Mutex<DecisionLivenessGuard> {
        &self.liveness_guard
    }

    pub fn liveness_stats(&self) -> LivenessStats {
        lock_unpoison(&self.liveness_guard).stats()
    }

    pub fn action_budget(&self) -> Arc<ActionBudgetGuard> {
        Arc::clone(&self.action_budget)
    }

    pub fn action_sequence_guard(&self) -> &Mutex<ActionSequenceGuard> {
        &self.action_sequence_guard
    }

    pub fn validate_action_frame(&self, frame: &ActionFrameEnvelope) -> ActionGuardVerdict {
        lock_unpoison(&self.action_sequence_guard).validate(frame)
    }

    pub fn action_guard_stats(&self) -> SequenceGuardStats {
        lock_unpoison(&self.action_sequence_guard).stats()
    }

    pub fn action_journal(&self) -> Arc<dyn IActionEventJournal> {
        Arc::clone(&self.action_journal)
    }

    pub fn storage_dr(&self) -> Arc<dyn IStorageDrManager> {
        Arc::clone(&self.storage_dr)
    }

    pub fn job_queue(&self) -> Arc<dyn crate::domain::interfaces::IJobQueue> {
        Arc::clone(&self.job_queue)
    }

    /// Evaluates live computer-use/browser tool rounds against `DecisionLivenessGuard`.
    pub(crate) fn evaluate_tool_round_liveness(
        &self,
        round: usize,
        recent_records: &[crate::domain::types::progress::ToolExecutionRecord],
    ) -> Option<String> {
        let mut hints: Vec<String> = Vec::new();
        for rec in recent_records {
            let name = rec.name.as_str();
            let is_ui_tool = matches!(
                name,
                "computer_use"
                    | "spatial_interact"
                    | "browser_use"
                    | "computer"
                    | "desktop_click"
                    | "desktop_type"
                    | "desktop_press_keys"
                    | "desktop_scroll"
                    | "desktop_drag"
                    | "spatial_click"
                    | "browser_click"
                    | "browser_type"
                    | "click"
                    | "type"
            );
            if !is_ui_tool {
                continue;
            }
            let x = rec
                .args
                .as_ref()
                .and_then(|a| a.get("x"))
                .and_then(Value::as_f64);
            let y = rec
                .args
                .as_ref()
                .and_then(|a| a.get("y"))
                .and_then(Value::as_f64);
            let app = rec
                .output
                .get("appName")
                .or_else(|| rec.output.get("app"))
                .and_then(Value::as_str)
                .unwrap_or("desktop")
                .to_string();
            let window = rec
                .output
                .get("windowTitle")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let action = rec
                .args
                .as_ref()
                .and_then(|a| a.get("action").and_then(Value::as_str))
                .unwrap_or(name)
                .to_string();
            let screen_hash =
                crate::plumbing::cua_context_budget::extract_deterministic_cua_screen_hash(
                    &rec.output,
                );
            let step = LivenessStepInput {
                app: app.clone(),
                window,
                action,
                x,
                y,
                screen_hash,
                tick: (round as u64).saturating_add(1),
            };
            let verdict = lock_unpoison(&self.liveness_guard).record_step(&step);
            if let LivenessVerdict::CycleDetected {
                repeat_count,
                remediation_hint,
            } = verdict
            {
                let mut attrs = BTreeMap::new();
                attrs.insert("tool".to_string(), name.to_string());
                attrs.insert("app".to_string(), app);
                attrs.insert("repeatCount".to_string(), repeat_count.to_string());
                let _ = self.observability.emit(
                    ObsSeverity::Warn,
                    "liveness",
                    "orchestration",
                    "dead_cycle_detected",
                    "intervened",
                    attrs,
                );
                hints.push(remediation_hint);
            }
        }
        if hints.is_empty() {
            None
        } else {
            Some(format!(
                "[DECISION LIVENESS CYCLE DETECTED — break out of repeated non-progressing UI loop]\n{}",
                hints.join("\n")
            ))
        }
    }

    /// Hot-path unified forensic pathway (`< 5 µs` off-lock group-commit CRC32 WAL + bounded
    /// ring-buffer `ObservabilityHub` + zero-clone 64-shard `StripedSessionBus`).
    pub fn record_resilience_event(
        &self,
        severity: ObsSeverity,
        subsystem: &str,
        category: &str,
        event: &str,
        outcome: &str,
        attrs: BTreeMap<String, String>,
    ) {
        self.record_resilience_event_inner(severity, subsystem, category, event, outcome, attrs, false);
    }

    /// Tier-1 crash-proof synchronous `fsync` forensic pathway for security-critical mutations.
    pub fn record_forensic_event_durable(
        &self,
        severity: ObsSeverity,
        subsystem: &str,
        category: &str,
        event: &str,
        outcome: &str,
        attrs: BTreeMap<String, String>,
    ) {
        self.record_resilience_event_inner(severity, subsystem, category, event, outcome, attrs, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn record_resilience_event_inner(
        &self,
        severity: ObsSeverity,
        subsystem: &str,
        category: &str,
        event: &str,
        outcome: &str,
        attrs: BTreeMap<String, String>,
        sync_durable: bool,
    ) {
        let seq = self.journal_seq.fetch_add(1, Ordering::Relaxed);
        let at_ms = now_ms();
        let rec = ActionEventRecord {
            stream_id: subsystem.to_string(),
            seq,
            at_ms,
            category: category.to_string(),
            action: event.to_string(),
            payload: json!({
                "severity": severity.slug(),
                "outcome": outcome,
                "attrs": attrs,
            }),
        };
        let wal_res = if sync_durable {
            self.action_journal.append_event(rec)
        } else {
            self.action_journal.append_event_async(rec)
        };
        if let Err(err) = wal_res {
            let mut err_attrs = BTreeMap::new();
            err_attrs.insert("stream".to_string(), subsystem.to_string());
            err_attrs.insert("seq".to_string(), seq.to_string());
            err_attrs.insert("error".to_string(), err);
            let _ = self.observability.emit(
                ObsSeverity::Error,
                "action_journal",
                "durability",
                "wal_write_failed",
                "error",
                err_attrs,
            );
        }
        let entry = self
            .observability
            .emit(severity, subsystem, category, event, outcome, attrs);
        let shared = Arc::new(json!({
            "kind": "resilience.event",
            "atMs": at_ms,
            "seq": seq,
            "event": entry,
        }));
        let _ = self.session_bus.broadcast_arc(&shared);
    }

    /// Builds a unified JSON overview across all live-service resilience adapters.
    pub fn resilience_overview_json(&self) -> Value {
        json!({
            "airGapLocalOnly": is_local_only_egress_locked(),
            "equilibrium": self.equilibrium.snapshot(),
            "lifecycle": self.lifecycle_gate.snapshot(),
            "liveness": self.liveness_stats(),
            "actionBudget": self.action_budget.snapshot(),
            "sequenceGuard": self.action_guard_stats(),
            "journal": {
                "highestSeq": self.action_journal.highest_seq(),
                "recovery": self.action_journal.recovery_report(),
            },
            "storageDr": self.storage_dr.containment_posture(),
            "jobQueue": self.job_queue.overview(),
            "sessionBus": self.session_bus.snapshot(),
            "observability": self.observability.summary(),
            "queue": self.queue.snapshot(),
        })
    }
}
