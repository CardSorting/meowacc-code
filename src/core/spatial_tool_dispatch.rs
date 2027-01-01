// [LAYER: CORE]
//! Unified `spatial_interact` dispatcher enforcing CUA guardrails, sensitive-surface checks,
//! RAII anti-duplicate CUA Session Bridge admission, live `IDesktopBridge` routing, and settlement.

use crate::core::cua_factory::SpatialCuaFactory;
use crate::core::spatial_engine::SpatialInteractionEngine;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::types::spatial_types::SpatialActionContract;
use crate::plumbing::computer_safety::is_spatial_action_mutating;
use serde_json::{json, Map, Value};

impl ToolRegistry {
    pub(crate) fn dispatch_spatial_tool(
        &self,
        args: &Map<String, Value>,
    ) -> Result<(Value, bool), String> {
        let mut clean_args = args.clone();
        let action = clean_args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("execute")
            .to_string();
        let target_act = clean_args
            .get("target_action")
            .or_else(|| clean_args.get("sub_action"))
            .and_then(|v| v.as_str())
            .unwrap_or("click")
            .to_string();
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
                let guard = match self.claim_cua_mutating_action("execute_plan", args) {
                    Ok(g) => g,
                    Err(dedup) => return Ok((dedup, false)),
                };
                let claim_id = guard.claim().claim_id.clone();
                let mut v = self.spatial_engine.execute_plan(&contract)?;
                let ok = v.get("success").and_then(Value::as_bool).unwrap_or(true);
                guard.settle(ok, usize::from(ok), ok, "spatial_plan");
                if let Some(o) = v.as_object_mut() {
                    o.insert("settlementClaimId".to_string(), json!(claim_id));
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
                Ok((
                    serde_json::to_value(self.spatial_engine.reconcile_dom_and_visual(&dom_els))
                        .unwrap_or(Value::Null),
                    false,
                ))
            }
            "audit" => Ok((self.spatial_engine.audit_health(), false)),
            "orchestrate" | "closed_loop" => {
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
                let bridge = self.desktop_bridge().filter(|b| b.is_connected());
                let (tok, ep) = match self.active_gui_lock_token() {
                    Some((t, e)) => (Some(t), Some(e)),
                    None => (None, None),
                };
                let mut v = self.computer_orchestrator.execute_closed_loop_cycle_with_bridge(
                    goal, &contract, bridge.as_ref(), tok, ep, None,
                )?;
                let ok = v.get("success").and_then(Value::as_bool).unwrap_or(false);
                guard.settle(ok, usize::from(ok), ok, goal);
                if let Some(o) = v.as_object_mut() {
                    o.insert("settlementClaimId".to_string(), json!(claim_id));
                }
                Ok((v, false))
            }
            _ => {
                let guard = match self.claim_cua_mutating_action(&contract.action_name, args) {
                    Ok(g) => g,
                    Err(dedup) => return Ok((dedup, false)),
                };
                let claim_id = guard.claim().claim_id.clone();
                let bridge = self.desktop_bridge().filter(|b| b.is_connected());
                let (tok, ep) = match self.active_gui_lock_token() {
                    Some((t, e)) => (Some(t), Some(e)),
                    None => (None, None),
                };
                let mut v = self.spatial_engine.execute_spatially_grounded_with_bridge(
                    &contract, bridge.as_ref(), tok, ep, None,
                )?;
                let ok = v.get("success").and_then(Value::as_bool).unwrap_or(false);
                guard.settle(ok, usize::from(ok), ok, "spatial");
                if let Some(o) = v.as_object_mut() {
                    o.insert("settlementClaimId".to_string(), json!(claim_id));
                }
                Ok((v, false))
            }
        }
    }
}
