// [LAYER: CORE]
//! Unified `spatial_interact` dispatcher enforcing CUA guardrails, focus-trap containment,
//! cross-tool signature parity with `computer_use`, RAII anti-duplicate CUA Session Bridge
//! admission, timeout ambiguity fencing, snapshot ledger revision sync, and unified reconciliation.

use crate::core::cua_factory::SpatialCuaFactory;
use crate::core::spatial_engine::SpatialInteractionEngine;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::try_core_runtime;
use crate::domain::types::spatial_types::SpatialActionContract;
use crate::plumbing::computer_safety::is_spatial_action_mutating;
use crate::plumbing::cua_focus_trap::is_point_outside_focus_trap;
use crate::plumbing::hash_and_math::lock_unpoison;
use serde_json::{json, Map, Value};

fn is_ambiguous_transport_err(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("timeout") || lower.contains("timed out") || lower.contains("eof")
}

impl ToolRegistry {
    fn check_spatial_focus_trap(&self, act: &str, args: &Map<String, Value>, coords: Option<[f64; 2]>) -> Option<Value> {
        let allow_outside = args
            .get("allowOutsideFocusTrap")
            .or_else(|| args.get("allow_outside_focus_trap"))
            .and_then(Value::as_bool)
            == Some(true);
        if allow_outside || matches!(act, "key" | "keypress" | "hotkey") {
            return None;
        }
        let [px, py] = coords?;
        let scope_key = self.cua_scope_key();
        let blocked_trap = {
            let mut ledger = lock_unpoison(&self.cua_snapshot_ledger);
            let outside = ledger
                .active_focus_trap(&scope_key)
                .is_some_and(|t| is_point_outside_focus_trap(t, px, py));
            if outside {
                ledger.record_focus_trap_blocked_attempt(&scope_key)
            } else {
                None
            }
        }?;
        if let Some(rt) = try_core_runtime() {
            rt.publish_cua_guard_presence(
                "focus_trapped",
                act,
                &format!("Spatial Focus Trap Blocked ({px:.0},{py:.0}) outside '{}'", blocked_trap.label),
                &blocked_trap.escape_hint,
                Some(blocked_trap.clone()),
                Some(&format!("{scope_key} · trap×{}", blocked_trap.blocked_attempts)),
            );
        }
        Some(json!({
            "ok": false,
            "effect": "focus_trap_blocked",
            "scopeKey": scope_key,
            "blockedPoint": [px, py],
            "blockedAttempts": blocked_trap.blocked_attempts,
            "focusTrap": blocked_trap,
            "recommendedEscape": blocked_trap.escape_hint,
            "message": format!(
                "FOCUS_TRAP_CONTAINMENT_BLOCKED: ({px:.0}, {py:.0}) lies outside active {} '{}'.",
                blocked_trap.kind.as_str(), blocked_trap.label
            )
        }))
    }

    pub(crate) fn dispatch_spatial_tool(
        &self,
        args: &Map<String, Value>,
    ) -> Result<(Value, bool), String> {
        let mut clean_args = args.clone();
        let action = clean_args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("execute")
            .trim()
            .to_ascii_lowercase();
        let target_act = clean_args
            .get("target_action")
            .or_else(|| clean_args.get("sub_action"))
            .and_then(|v| v.as_str())
            .unwrap_or("click")
            .trim()
            .to_ascii_lowercase();
        if is_spatial_action_mutating(&action) {
            if let Some(refusal) = self.preprocess_cua_request(&target_act, &mut clean_args)? {
                return Ok((refusal, false));
            }
        }
        let _ = SpatialCuaFactory::validate_action(&action, &target_act, &clean_args)?;
        let args = &clean_args;
        let contract = SpatialActionContract {
            action_name: target_act,
            target_selector: args
                .get("target_id")
                .or_else(|| args.get("element_id"))
                .or_else(|| args.get("selector"))
                .or_else(|| args.get("ref"))
                .and_then(|v| v.as_str())
                .map(String::from),
            som_id: args.get("som_id").and_then(|v| v.as_u64()).map(|n| n as u32),
            coordinates: if args.get("x").is_some() && args.get("y").is_some() {
                Some([
                    args.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    args.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0),
                ])
            } else {
                None
            },
            coordinate_space: args
                .get("coordinate_space")
                .and_then(|v| v.as_str())
                .unwrap_or("screen")
                .to_string(),
            delivery_mode: args
                .get("delivery_mode")
                .and_then(|v| v.as_str())
                .unwrap_or("background")
                .to_string(),
            required_confidence: args
                .get("required_confidence")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.50) as f32,
            max_occlusion: args
                .get("max_occlusion")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.60),
            expected_epoch: args.get("expected_epoch").and_then(|v| v.as_u64()),
            payload_text: args
                .get("text")
                .or_else(|| args.get("value"))
                .and_then(|v| v.as_str())
                .map(String::from),
            keys: args
                .get("keys")
                .or_else(|| args.get("key"))
                .and_then(|v| v.as_str())
                .map(String::from),
            to_coordinates: None,
            exclusion_zones: Vec::new(),
            auto_scroll_if_needed: true,
        };
        match action.as_str() {
            "ground" | "plan" => {
                let disp = self
                    .display_state
                    .lock()
                    .map_err(|_| "Display lock poisoned")?;
                let fresh = SpatialInteractionEngine::extract_scene_from_display(&disp);
                let mut med = self
                    .spatial_engine
                    .mediator
                    .lock()
                    .map_err(|_| "Mediator lock poisoned")?;
                if med.layout_epoch == 0
                    || med.active_scene.frame_seq != fresh.frame_seq
                    || med.active_scene.targets.is_empty()
                {
                    med.update_scene(fresh);
                }
                let out = if action == "ground" {
                    serde_json::to_value(med.ground_action(&contract)).unwrap_or(Value::Null)
                } else {
                    serde_json::to_value(med.plan_action(&contract)).unwrap_or(Value::Null)
                };
                Ok((out, false))
            }
            "execute_plan" | "run_plan" => {
                if let Some(blocked) = self.check_spatial_focus_trap(&contract.action_name, args, contract.coordinates) {
                    return Ok((blocked, false));
                }
                // Cross-tool signature parity: claim under `&contract.action_name` (identical to
                // `computer_use`) so `computer_use(click)` and `spatial_interact(execute_plan, click)`
                // deduplicate deterministically!
                let guard = match self.claim_cua_mutating_action(&contract.action_name, args) {
                    Ok(g) => g,
                    Err(dedup) => return Ok((dedup, false)),
                };
                let claim_id = guard.claim().claim_id.clone();
                let scope_key = guard.claim().scope_key.clone();
                let mut v = match self.spatial_engine.execute_plan(&contract) {
                    Ok(res) => res,
                    Err(err) => {
                        if is_ambiguous_transport_err(&err) {
                            guard.settle_ambiguous(&format!("spatial_plan_timeout: {err}"));
                        }
                        return Err(err);
                    }
                };
                let post_rev = self.sync_display_snapshot_revision();
                let finality = self.settle_cua_guard_from_payload(guard, &v, true, "spatial_plan");
                if let Some(o) = v.as_object_mut() {
                    o.insert("settlementClaimId".to_string(), json!(claim_id));
                    o.insert("cuaSettlement".to_string(), json!({
                        "scopeKey": scope_key, "claimId": claim_id, "finality": finality, "uiTreeRevision": post_rev
                    }));
                }
                Ok((v, false))
            }
            "query" => {
                let origin = args
                    .get("origin_id")
                    .or_else(|| args.get("target_id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let dir = args
                    .get("direction")
                    .and_then(|v| v.as_str())
                    .unwrap_or("right");
                Ok((
                    json!({ "origin": origin, "direction": dir, "matched": self.spatial_engine.query_directional(origin, dir) }),
                    false,
                ))
            }
            "reconcile" => {
                let dom_els = args
                    .get("interactiveElements")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let mut spatial_val =
                    serde_json::to_value(self.spatial_engine.reconcile_dom_and_visual(&dom_els))
                        .unwrap_or(Value::Null);
                let _ = self.sync_display_snapshot_revision();
                let bridge_report = self.reconcile_cua_session(false);
                if let Some(o) = spatial_val.as_object_mut() {
                    o.insert(
                        "bridgeReconciliation".to_string(),
                        serde_json::to_value(bridge_report).unwrap_or(Value::Null),
                    );
                }
                Ok((spatial_val, false))
            }
            "audit" => Ok((self.spatial_engine.audit_health(), false)),
            "orchestrate" | "closed_loop" => {
                if let Some(blocked) = self.check_spatial_focus_trap(&contract.action_name, args, contract.coordinates) {
                    return Ok((blocked, false));
                }
                let goal = args
                    .get("goal")
                    .or_else(|| args.get("objective"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Spatial closed-loop execution");
                let guard = match self.claim_cua_mutating_action(&contract.action_name, args) {
                    Ok(g) => g,
                    Err(dedup) => return Ok((dedup, false)),
                };
                let claim_id = guard.claim().claim_id.clone();
                let scope_key = guard.claim().scope_key.clone();
                let bridge = self.desktop_bridge().filter(|b| b.is_connected());
                let (tok, ep) = match self.active_gui_lock_token() {
                    Some((t, e)) => (Some(t), Some(e)),
                    None => (None, None),
                };
                let mut v = match self.computer_orchestrator.execute_closed_loop_cycle_with_bridge(
                    goal, &contract, bridge.as_ref(), tok, ep, None,
                ) {
                    Ok(res) => res,
                    Err(err) => {
                        if is_ambiguous_transport_err(&err) {
                            guard.settle_ambiguous(&format!("spatial_orchestrate_timeout: {err}"));
                        }
                        return Err(err);
                    }
                };
                let post_rev = self.sync_display_snapshot_revision();
                let finality = self.settle_cua_guard_from_payload(guard, &v, false, goal);
                if let Some(o) = v.as_object_mut() {
                    o.insert("settlementClaimId".to_string(), json!(claim_id));
                    o.insert("cuaSettlement".to_string(), json!({
                        "scopeKey": scope_key, "claimId": claim_id, "finality": finality, "uiTreeRevision": post_rev
                    }));
                }
                Ok((v, false))
            }
            _ => {
                if let Some(blocked) = self.check_spatial_focus_trap(&contract.action_name, args, contract.coordinates) {
                    return Ok((blocked, false));
                }
                let guard = match self.claim_cua_mutating_action(&contract.action_name, args) {
                    Ok(g) => g,
                    Err(dedup) => return Ok((dedup, false)),
                };
                let claim_id = guard.claim().claim_id.clone();
                let scope_key = guard.claim().scope_key.clone();
                let bridge = self.desktop_bridge().filter(|b| b.is_connected());
                let (tok, ep) = match self.active_gui_lock_token() {
                    Some((t, e)) => (Some(t), Some(e)),
                    None => (None, None),
                };
                let mut v = match self.spatial_engine.execute_spatially_grounded_with_bridge(
                    &contract, bridge.as_ref(), tok, ep, None,
                ) {
                    Ok(res) => res,
                    Err(err) => {
                        if is_ambiguous_transport_err(&err) {
                            guard.settle_ambiguous(&format!("spatial_exec_timeout: {err}"));
                        }
                        return Err(err);
                    }
                };
                let post_rev = self.sync_display_snapshot_revision();
                let finality = self.settle_cua_guard_from_payload(guard, &v, false, "spatial");
                if let Some(o) = v.as_object_mut() {
                    o.insert("settlementClaimId".to_string(), json!(claim_id));
                    o.insert("cuaSettlement".to_string(), json!({
                        "scopeKey": scope_key, "claimId": claim_id, "finality": finality, "uiTreeRevision": post_rev
                    }));
                }
                Ok((v, false))
            }
        }
    }
}
