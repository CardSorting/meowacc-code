// [LAYER: CORE]
//! Pure acyclic leaf helpers for outcome-aware, stale-`som_id`-safe multi-step CUA batch execution.
//! Zero dependency on `cua_operation_factory` (`SPI-201` cycle-free).

use serde_json::{json, Map, Value};

#[derive(Debug, Default)]
pub(crate) struct BatchOutcomeAccumulator {
    pub useful_steps: usize,
    pub neutral_steps: usize,
    pub wasteful_steps: usize,
    pub verified_transitions: usize,
    pub som_ids_invalidated: bool,
    pub latest_snapshot: Option<Value>,
}

pub(crate) fn step_targets_raw_som_id_only(step: &Map<String, Value>) -> bool {
    let has_ephemeral_ref = step
        .get("som_id")
        .or_else(|| step.get("somId"))
        .and_then(Value::as_u64)
        .is_some_and(|id| id > 0)
        || step
            .get("a11y_ref")
            .or_else(|| step.get("a11yRef"))
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
    if !has_ephemeral_ref {
        return false;
    }
    let has_semantic = step
        .get("role")
        .or_else(|| step.get("name"))
        .or_else(|| step.get("label"))
        .or_else(|| step.get("selector"))
        .or_else(|| step.get("field_label"))
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    !has_semantic
}

fn payload_invalidated_som_ids(payload: &Value) -> bool {
    payload
        .get("transitionVerdict")
        .and_then(|v| v.get("signals"))
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter().filter_map(Value::as_str).any(|s| {
                matches!(
                    s,
                    "url_changed" | "navigation_committed" | "dialog_changed" | "viewport_scrolled"
                )
            })
        })
}

impl BatchOutcomeAccumulator {
    /// Records one step payload and returns `Some(halt_reason)` when fail-fast invariants trip.
    pub(crate) fn record_step_and_check_halt(
        &mut self,
        idx: usize,
        payload: &Value,
        stop_on_missing: bool,
        stop_on_noop: bool,
    ) -> Option<String> {
        let status = payload.get("status").and_then(Value::as_str).unwrap_or("");
        let is_missing = status == "MISSING_FIELD_DATA_REQUIRED"
            || status == "MISSING_FIELD_USER_INPUT_REQUIRED";

        if let Some(ps) = payload.get("postSnapshot") {
            if !ps.is_null() {
                self.latest_snapshot = Some(ps.clone());
            }
        } else if payload.get("interactiveElements").is_some() {
            self.latest_snapshot = Some(payload.clone());
        }

        let verdict = payload.get("transitionVerdict");
        let outcome_class = verdict.and_then(|v| v.get("outcomeClass")).and_then(Value::as_str);
        let v_status = verdict.and_then(|v| v.get("verificationStatus")).and_then(Value::as_str);
        let no_op_streak = verdict.and_then(|v| v.get("noOpStreak")).and_then(Value::as_u64).unwrap_or(0);
        let oscillation = verdict.and_then(|v| v.get("oscillationDetected")).and_then(Value::as_bool).unwrap_or(false);
        let state_changed = verdict.and_then(|v| v.get("stateChanged")).and_then(Value::as_bool).unwrap_or(false);

        match outcome_class {
            Some("useful") => self.useful_steps += 1,
            Some("wasteful") => self.wasteful_steps += 1,
            Some("neutral") => self.neutral_steps += 1,
            _ => {}
        }
        if state_changed {
            self.verified_transitions += 1;
        }
        if payload_invalidated_som_ids(payload) {
            self.som_ids_invalidated = true;
        }

        if is_missing && stop_on_missing {
            return Some(format!("step {idx} requires missing user field input"));
        }
        if oscillation {
            return Some(format!("CUA_BATCH_OSCILLATION_HALT: step {idx} triggered OSCILLATION_GUARD"));
        }
        if no_op_streak >= 2 {
            return Some(format!("CUA_BATCH_STUCK_GUARD_HALT: step {idx} reached noOpStreak={no_op_streak}"));
        }
        if stop_on_noop && v_status == Some("verified_no_op") {
            return Some(format!("CUA_BATCH_NOOP_HALT: step {idx} verified zero UI state change"));
        }
        None
    }

    pub(crate) fn summary_json(&self) -> Value {
        json!({
            "usefulSteps": self.useful_steps,
            "neutralSteps": self.neutral_steps,
            "wastefulSteps": self.wasteful_steps,
            "verifiedTransitions": self.verified_transitions,
            "somIdsInvalidated": self.som_ids_invalidated,
        })
    }
}
