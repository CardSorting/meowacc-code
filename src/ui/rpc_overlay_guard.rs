// [LAYER: UI]
//! Guarded `desktop.exec` host transport callback builder enforcing:
//! - `HS-27`: structural approval-HUD self-click & synthetic confirmation blocking
//! - `G5`: live `computer:gui` fencing-token & Human-Override verification before emitting clicks
//! - `G6`: `< 1ms` synthetic resolution on `ActionGuardVerdict::IdempotentDrop` (eliminates 30s hang)
//! - `PC-02`: live `ActionSequenceGuard` monotonic/replay/coordinate validation
//! - `ActionBudgetGuard` sliding-window circuit breaker + `P-01` durable forensic journaling

use crate::core::engine::AgentEngine;
use crate::domain::interfaces::{IActionBudgetGuard, IBotJobDispatcher, IDesktopBridge};
use crate::domain::types::observability_types::ObsSeverity;
use crate::domain::types::overlay_types::{
    DesktopBridgeResponse, OverlayPresentationMode, OverlaySessionState,
};
use crate::plumbing::computer_safety::{
    check_overlay_self_click_guard, is_computer_use_action_mutating,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::sequence_guard::{ActionFrameEnvelope, ActionGuardVerdict};
use crate::ui::worker_handlers::emit_seq_event;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

fn attrs_map(pairs: &[(&str, String)]) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for (k, v) in pairs {
        m.insert((*k).to_string(), v.clone());
    }
    m
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn attach_guarded_desktop_host_callback(
    desktop_bridge: &Arc<dyn IDesktopBridge>,
    engine: &Arc<AgentEngine>,
    overlay_state: &Arc<Mutex<OverlaySessionState>>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    event_seq: &Arc<AtomicI64>,
    ws_id: &str,
    sess_id: &str,
) {
    let out_cb = Arc::clone(stdout_lock);
    let seq_cb = Arc::clone(event_seq);
    let ws_cb = ws_id.to_string();
    let sess_cb = sess_id.to_string();
    let eng_cb = Arc::clone(engine);
    let ov_cb = Arc::clone(overlay_state);
    let bridge_cb = Arc::clone(desktop_bridge);
    let seq_gen = Arc::new(AtomicU32::new(1));

    desktop_bridge.attach_host_callback(Arc::new(move |req| {
        let mutating = is_computer_use_action_mutating(&req.action);
        let (target_scope, overlay_bounds, approval_modal_open, human_override) = {
            let ov = lock_unpoison(&ov_cb);
            let scope = if ov.active_target_app.trim().is_empty() {
                "desktop".to_string()
            } else {
                ov.active_target_app.clone()
            };
            (
                scope,
                ov.overlay_bounds,
                ov.approval_modal_open || ov.mode == OverlayPresentationMode::AwaitingApproval,
                ov.human_override_active,
            )
        };

        // G5: Human Override and fenced `computer:gui` token verification before any mutating click.
        if mutating && (human_override || eng_cb.bot_dispatcher().is_human_override_active()) {
            let reason = "human_override_active: Desktop mutation blocked while human has control";
            eng_cb.record_forensic_event_durable(
                ObsSeverity::Warn,
                &sess_cb,
                "gui_fence_guard",
                "desktop_exec_blocked",
                "blocked",
                attrs_map(&[
                    ("action", req.action.clone()),
                    ("scope", target_scope),
                    ("reason", reason.to_string()),
                ]),
            );
            return Err(reason.to_string());
        }
        if mutating {
            match req.gui_lock_token {
                Some(ref tok) => {
                    if !eng_cb.bot_dispatcher().verify_gui_lock_token_and_epoch(tok, req.fencing_epoch) {
                        let reason = format!(
                            "gui_fencing_token_stale: Lock token/epoch rejected for '{}' (epoch={:?})",
                            req.action, req.fencing_epoch
                        );
                        eng_cb.record_forensic_event_durable(
                            ObsSeverity::Warn,
                            &sess_cb,
                            "gui_fence_guard",
                            "desktop_exec_blocked",
                            "blocked",
                            attrs_map(&[
                                ("action", req.action.clone()),
                                ("scope", target_scope),
                                ("reason", reason.clone()),
                            ]),
                        );
                        return Err(reason);
                    }
                }
                None => {
                    // Close the None-token bypass: if ANY agent currently holds the exclusive
                    // `computer:gui` lease, unleased callers MUST NOT mutate the physical desktop!
                    if let Some((holder, cur_ep)) = eng_cb.bot_dispatcher().active_gui_lock_owner() {
                        let reason = format!(
                            "gui_lock_contested_unleased: Refused unleased '{}' while '{}' holds exclusive computer:gui ownership (epoch={cur_ep})",
                            req.action, holder
                        );
                        eng_cb.record_forensic_event_durable(
                            ObsSeverity::Warn,
                            &sess_cb,
                            "gui_fence_guard",
                            "desktop_exec_blocked",
                            "blocked",
                            attrs_map(&[
                                ("action", req.action.clone()),
                                ("scope", target_scope),
                                ("holder", holder),
                                ("reason", reason.clone()),
                            ]),
                        );
                        return Err(reason);
                    }
                }
            }
        }

        if let Err(reason) = check_overlay_self_click_guard(
            &req.action,
            &req.params,
            overlay_bounds,
            approval_modal_open,
        ) {
            eng_cb.record_forensic_event_durable(
                ObsSeverity::Warn,
                &sess_cb,
                "overlay_self_click_guard",
                "desktop_exec_blocked",
                "blocked",
                attrs_map(&[
                    ("action", req.action.clone()),
                    ("scope", target_scope),
                    ("reason", reason.clone()),
                ]),
            );
            return Err(reason);
        }

        let explicit_seq = req
            .params
            .get("seq")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        let frame_seq = explicit_seq.unwrap_or_else(|| seq_gen.fetch_add(1, Ordering::Relaxed));
        let x = req.params.get("x").and_then(Value::as_f64);
        let y = req.params.get("y").and_then(Value::as_f64);
        match eng_cb.validate_action_frame(&ActionFrameEnvelope {
            seq: frame_seq,
            timestamp_ms: now_ms(),
            action_kind: req.action.clone(),
            x,
            y,
            mutating,
        }) {
            ActionGuardVerdict::Accepted { .. } => {}
            ActionGuardVerdict::IdempotentDrop { seq } => {
                eng_cb.record_resilience_event(
                    ObsSeverity::Info,
                    &sess_cb,
                    "sequence_guard",
                    "desktop_exec_idempotent_drop",
                    "deduplicated",
                    attrs_map(&[("action", req.action.clone()), ("seq", seq.to_string())]),
                );
                // G6: Resolve pending bridge slot immediately (< 1ms) instead of hanging 30s!
                let _ = bridge_cb.resolve_response(DesktopBridgeResponse {
                    request_id: req.request_id.clone(),
                    ok: true,
                    payload: json!({
                        "deduplicated": true,
                        "idempotentDrop": true,
                        "seq": seq,
                        "action": req.action
                    }),
                    error: None,
                    duration_ms: 0,
                    observed_app: Some(target_scope),
                    observed_window: None,
                });
                return Ok(());
            }
            ActionGuardVerdict::Rejected { code, reason } => {
                eng_cb.record_forensic_event_durable(
                    ObsSeverity::Warn,
                    &sess_cb,
                    "sequence_guard",
                    "desktop_exec_blocked",
                    "blocked",
                    attrs_map(&[
                        ("action", req.action.clone()),
                        ("code", code.to_string()),
                        ("reason", reason.clone()),
                    ]),
                );
                return Err(format!(
                    "Action sequence guard blocked '{}' [{code}]: {reason}",
                    req.action
                ));
            }
        }

        if mutating {
            // Charge action budget proportionally for execute_batch sub-actions (prevents 32x rate-limit bypass)
            let batch_mutating_units = req
                .params
                .get("actions")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter(|step| {
                            step.get("type")
                                .or_else(|| step.get("action"))
                                .and_then(Value::as_str)
                                .is_some_and(is_computer_use_action_mutating)
                        })
                        .count()
                        .clamp(1, 32)
                })
                .unwrap_or(1);
            let now_s = now_ms() / 1_000;
            for _ in 0..batch_mutating_units {
                let verdict = eng_cb
                    .action_budget()
                    .check_and_consume(&target_scope, true, now_s);
                if !verdict.allowed {
                    eng_cb.record_forensic_event_durable(
                        ObsSeverity::Warn,
                        &sess_cb,
                        "budget_guard",
                        "desktop_exec_blocked",
                        "blocked",
                        attrs_map(&[
                            ("action", req.action.clone()),
                            ("scope", target_scope.clone()),
                            ("batchUnits", batch_mutating_units.to_string()),
                            ("reason", verdict.reason.clone()),
                        ]),
                    );
                    return Err(format!(
                        "Action budget circuit breaker blocked '{}' on '{}': {}",
                        req.action, target_scope, verdict.reason
                    ));
                }
            }
        }

        let payload = serde_json::to_value(req).map_err(|e| e.to_string())?;
        let ev_attrs = attrs_map(&[
            ("requestId", req.request_id.clone()),
            ("scope", target_scope),
            ("mutating", mutating.to_string()),
            ("seq", frame_seq.to_string()),
        ]);
        if mutating {
            eng_cb.record_forensic_event_durable(
                ObsSeverity::Info,
                &sess_cb,
                "desktop_exec",
                &req.action,
                "dispatched",
                ev_attrs,
            );
        } else {
            eng_cb.record_resilience_event(
                ObsSeverity::Info,
                &sess_cb,
                "desktop_exec",
                &req.action,
                "dispatched",
                ev_attrs,
            );
        }
        emit_seq_event(
            &out_cb,
            &seq_cb,
            json!({
                "v": 1,
                "kind": "event",
                "workspace": ws_cb,
                "session": sess_cb,
                "runtime": "heav3ns-micro",
                "type": "desktop.exec",
                "payload": payload
            }),
        );
        Ok(())
    }));
}

#[cfg(test)]
mod guard_zenith_tests {
    use super::*;
    use crate::core::tool_registry::ToolRegistry;
    use crate::domain::interfaces::runtime_port::core_runtime;
    use crate::domain::memory::MemoryStore;
    use crate::domain::types::overlay_types::DesktopBridgeRequest;
    use crate::domain::types::runtime::AgentConfig;
    use std::time::{Duration, Instant};

    fn make_ui_test_engine(tag: &str) -> (std::path::PathBuf, Arc<AgentEngine>) {
        crate::ensure_core_runtime();
        let dir = std::env::temp_dir().join(format!(
            "heav3ns_guard_zenith_{tag}_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let rt = core_runtime();
        let provider = rt.create_scripted_provider(vec![]).as_llm_provider();
        let memory = Arc::new(Mutex::new(MemoryStore::new()));
        let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
        let eng = Arc::new(AgentEngine::with_shared_substrate(
            dir.clone(),
            AgentConfig::default(),
            provider,
            memory,
            tools,
        ));
        (dir, eng)
    }

    #[test]
    fn g5_stale_fencing_token_and_human_override_block_desktop_exec() {
        let (dir, engine) = make_ui_test_engine("g5");
        let bridge = AgentEngine::create_desktop_bridge();
        let overlay_state = Arc::new(Mutex::new(OverlaySessionState::default()));
        let stdout_lock = Arc::new(Mutex::new(io::stdout()));
        let event_seq = Arc::new(AtomicI64::new(0));
        attach_guarded_desktop_host_callback(
            &bridge,
            &engine,
            &overlay_state,
            &stdout_lock,
            &event_seq,
            "ws-g5",
            "sess-g5",
        );

        let err = bridge
            .execute_native(
                DesktopBridgeRequest {
                    request_id: "stale-1".to_string(),
                    action: "click".to_string(),
                    params: json!({ "x": 100, "y": 200, "seq": 1 }),
                    timeout_ms: 2_000,
                    exclude_overlay_self: true,
                    gui_lock_token: Some("forged-or-stale-token".to_string()),
                    fencing_epoch: Some(99),
                },
                None,
            )
            .expect_err("stale gui_lock_token must fail closed");
        assert!(err.contains("gui_fencing_token_stale"), "got: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn g6_idempotent_drop_resolves_instantly_without_30s_hang() {
        let (dir, engine) = make_ui_test_engine("g6");
        let bridge = AgentEngine::create_desktop_bridge();
        let overlay_state = Arc::new(Mutex::new(OverlaySessionState::default()));
        let stdout_lock = Arc::new(Mutex::new(io::stdout()));
        let event_seq = Arc::new(AtomicI64::new(0));
        attach_guarded_desktop_host_callback(
            &bridge,
            &engine,
            &overlay_state,
            &stdout_lock,
            &event_seq,
            "ws-g6",
            "sess-g6",
        );

        let _ = engine.validate_action_frame(&ActionFrameEnvelope {
            seq: 42,
            timestamp_ms: now_ms(),
            action_kind: "observe".to_string(),
            x: None,
            y: None,
            mutating: false,
        });

        let t0 = Instant::now();
        let resp = bridge
            .execute_native(
                DesktopBridgeRequest {
                    request_id: "dup-42".to_string(),
                    action: "observe".to_string(),
                    params: json!({ "seq": 42 }),
                    timeout_ms: 10_000,
                    exclude_overlay_self: true,
                    gui_lock_token: None,
                    fencing_epoch: None,
                },
                None,
            )
            .expect("IdempotentDrop must resolve immediately");
        assert!(resp.ok);
        assert_eq!(resp.payload["idempotentDrop"], json!(true));
        assert!(
            t0.elapsed() < Duration::from_millis(250),
            "IdempotentDrop hung for {:?}",
            t0.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
