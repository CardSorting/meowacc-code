// [LAYER: CORE]
//! Multi-phase auto-roll orchestration (`phase.*` RPCs & `phase_plan` tool).

use crate::domain::types::phase_types::{AutoRollOutcome, AutoRollPlan};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::sync::{Arc, Mutex};

/// Executes a `phase.*` / `phase_plan` action against the live `AutoRollPlan` state.
pub fn dispatch_phase_plan_action(
    plan_lock: &Arc<Mutex<Option<AutoRollPlan>>>,
    args: &Map<String, Value>,
) -> Result<(Value, bool), String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status")
        .trim()
        .to_ascii_lowercase();
    let mut guard = lock_unpoison(plan_lock);
    match action.as_str() {
        "status" => Ok((
            guard
                .as_ref()
                .map(|p| serde_json::to_value(p).unwrap_or(json!({})))
                .unwrap_or_else(|| json!({ "active": false, "phases": [] })),
            false,
        )),
        "create" | "plan" => {
            let goal = args
                .get("goal")
                .or_else(|| args.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("Automated Multi-Phase Plan")
                .to_string();
            let auto_roll = args
                .get("autoRollEnabled")
                .or_else(|| args.get("autoRoll"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let mut specs: Vec<(String, String, String, u32)> = args
                .get("phases")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .enumerate()
                        .map(|(i, item)| {
                            if let Some(s) = item.as_str() {
                                (s.to_string(), s.to_string(), String::new(), 3)
                            } else {
                                let title = item
                                    .get("title")
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                                    .unwrap_or_else(|| format!("Phase {}", i + 1));
                                let obj = item
                                    .get("description")
                                    .or_else(|| item.get("objective"))
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                                    .unwrap_or_else(|| title.clone());
                                let verify = item
                                    .get("verification")
                                    .or_else(|| item.get("verificationCriteria"))
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                                    .unwrap_or_default();
                                let max_p = item
                                    .get("maxPasses")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(3) as u32;
                                (title, obj, verify, max_p)
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            let allow_scaffold = args
                .get("autoScaffold")
                .and_then(Value::as_bool)
                .unwrap_or(args.get("phases").is_none());
            if specs.is_empty() && allow_scaffold && !goal.trim().is_empty() {
                specs = vec![
                    (
                        "Observe & Ground".to_string(),
                        format!("Capture live accessibility & visual state for '{goal}'."),
                        "Snapshot token and target elements grounded with zero staleness.".to_string(),
                        2,
                    ),
                    (
                        "Execute Action".to_string(),
                        format!("Apply bounded desktop/UI mutations for '{goal}'."),
                        "Action confirmed with background-first delivery and safety gates.".to_string(),
                        3,
                    ),
                    (
                        "Verify & Settle".to_string(),
                        format!("Confirm post-action state invariants for '{goal}'."),
                        "verify_state predicates satisfied across consecutive stable samples.".to_string(),
                        2,
                    ),
                ];
            }
            if specs.is_empty() {
                return Err("phase.plan requires at least one phase item".to_string());
            }
            let plan = AutoRollPlan::create(goal, specs, auto_roll, now_ms());
            let out = serde_json::to_value(&plan).unwrap_or(json!({}));
            *guard = Some(plan);
            Ok((out, true))
        }
        "verify_pass" | "advance" => {
            let plan = guard
                .as_mut()
                .ok_or_else(|| "No active phase plan".to_string())?;
            let notes = args
                .get("notes")
                .or_else(|| args.get("evidence"))
                .and_then(Value::as_str)
                .unwrap_or("Verified");
            let passed = args.get("passed").and_then(Value::as_bool).unwrap_or(true);
            let outcome = plan.record_verification(passed, notes, now_ms());
            let outcome_slug = match outcome {
                AutoRollOutcome::AdvancedToNextPhase { .. } => "advanced",
                AutoRollOutcome::PlanCompleted { .. } => "completed",
                AutoRollOutcome::RolledRemediationPass { .. } => "retrying",
                AutoRollOutcome::ExhaustedPasses { .. } => "exhausted",
                AutoRollOutcome::NoActivePhase => "none",
            };
            Ok((json!({ "outcome": outcome_slug, "plan": plan }), true))
        }
        "retry" => {
            let plan = guard
                .as_mut()
                .ok_or_else(|| "No active phase plan".to_string())?;
            let retried = plan.retry_current_or_failed(now_ms());
            Ok((json!({ "retried": retried, "plan": plan }), retried))
        }
        "skip" => {
            let plan = guard
                .as_mut()
                .ok_or_else(|| "No active phase plan".to_string())?;
            let outcome = plan.skip_active(now_ms());
            Ok((json!({ "outcome": outcome, "plan": plan }), true))
        }
        "rollback" => {
            let plan = guard
                .as_mut()
                .ok_or_else(|| "No active phase plan".to_string())?;
            let target_id = args.get("phaseId").and_then(Value::as_str);
            let rolled = plan.rollback_to_phase(target_id, now_ms());
            Ok((json!({ "rolledBackTo": rolled, "plan": plan }), rolled.is_some()))
        }
        "reset" => {
            *guard = None;
            Ok((json!({ "reset": true, "active": false }), true))
        }
        other => Err(format!("Unsupported phase action '{other}'")),
    }
}
