// [LAYER: CORE]
//! Live resilience enforcement helpers for `ToolRegistry`:
//! - Viewport coordinate guard (`INVALID_COORD`) for spatial/computer-use tools.
//! - Live execution telemetry loop: `ActionBudgetGuard` failure-streak auto-trip feedback,
//!   off-lock IEEE CRC32 WAL event append, structured `ObservabilityHub` emission, and
//!   zero-clone `StripedSessionBus` fanout.

use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::IObservabilityHub;
use crate::domain::types::journal_types::ActionEventRecord;
use crate::domain::types::observability_types::ObsSeverity;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering as AtomicOrdering;
use std::sync::Arc;

/// Validates spatial/GUI coordinate parameters (`x`, `y`, `to_x`, `to_y`, `from`, `to`, `path[]`,
/// `strokes[]`, and nested `actions[]`/`steps[]`) via the single-source-of-truth CUA plumbing guard.
pub(crate) fn check_spatial_coordinates(
    canonical: &str,
    prepared_args: &Map<String, Value>,
) -> Result<(), String> {
    if !matches!(canonical, "computer_use" | "spatial_interact" | "browser_use") {
        return Ok(());
    }
    crate::plumbing::cua_factory::validate_cua_action_coordinates(canonical, prepared_args)
}

impl ToolRegistry {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_live_tool_telemetry(
        &self,
        canonical: &str,
        call_id: &str,
        is_mutating: bool,
        success: bool,
        denied: bool,
        count_for_circuit_streak: bool,
        duration_ms: u64,
        reason: Option<&str>,
    ) {
        let mut circuit_tripped_now = false;
        if is_mutating && count_for_circuit_streak {
            circuit_tripped_now = self
                .action_budget
                .record_execution_outcome(canonical, success && !denied);
        }

        let outcome_slug = if denied {
            "denied"
        } else if success {
            "ok"
        } else {
            "error"
        };
        let severity = if circuit_tripped_now {
            ObsSeverity::Critical
        } else if denied {
            ObsSeverity::Warn
        } else if !success {
            ObsSeverity::Error
        } else {
            ObsSeverity::Info
        };
        let mut attrs = BTreeMap::new();
        attrs.insert("tool".to_string(), canonical.to_string());
        attrs.insert("callId".to_string(), call_id.to_string());
        attrs.insert("mutating".to_string(), is_mutating.to_string());
        attrs.insert("durationMs".to_string(), duration_ms.to_string());
        if let Some(r) = reason {
            let truncated: String = r.chars().take(160).collect();
            attrs.insert("reason".to_string(), truncated);
        }
        self.observability.emit(
            severity,
            "tool_dispatch",
            if is_mutating { "mutation" } else { "guard" },
            if denied {
                "tool_denied"
            } else if circuit_tripped_now {
                "circuit_auto_tripped"
            } else {
                "tool_executed"
            },
            outcome_slug,
            attrs,
        );

        let bus_payload = Arc::new(json!({
            "topic": if denied { "tool.denied" } else { "tool.mutation" },
            "tool": canonical,
            "callId": call_id,
            "mutating": is_mutating,
            "success": success,
            "denied": denied,
            "circuitTrippedNow": circuit_tripped_now,
            "durationMs": duration_ms,
            "atMs": now_ms(),
        }));
        let _ = self.session_bus.broadcast_arc(&bus_payload);

        if is_mutating || denied {
            let journal_opt = lock_unpoison(&self.action_journal).clone();
            if let Some(journal) = journal_opt {
                let seq = self.journal_seq.fetch_add(1, AtomicOrdering::SeqCst);
                let _ = journal.append_event_async(ActionEventRecord {
                    stream_id: "tool_exec".to_string(),
                    seq,
                    at_ms: now_ms(),
                    category: if denied {
                        "tool_denied".to_string()
                    } else {
                        "tool_mutation".to_string()
                    },
                    action: canonical.to_string(),
                    payload: json!({
                        "callId": call_id,
                        "success": success,
                        "denied": denied,
                        "durationMs": duration_ms,
                        "circuitTrippedNow": circuit_tripped_now,
                        "reason": reason.map(|r| r.chars().take(160).collect::<String>()),
                    }),
                });
            }
        }
    }
}
