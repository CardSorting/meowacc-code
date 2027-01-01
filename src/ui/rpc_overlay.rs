// [LAYER: UI]
//! Nested `HEAV3NS-OVER` JSON-RPC handler (`overlay.*`, `desktop.*`, `voice.control`,
//! `task.steer`, `phase.*`, `media.*`, and `storage.status` bridged onto `SovereignDrManager`).
//! All emitted events use the single consolidated production identity `"runtime": "heav3ns-micro"`.

use crate::core::engine::AgentEngine;
use crate::domain::interfaces::{IBotJobDispatcher, IDesktopBridge};
use crate::domain::types::annotation_types::OverlaySpeedTier;
use crate::domain::types::overlay_types::{
    DesktopBridgeResponse, OverlayPresentationMode, OverlaySessionState,
};
use crate::domain::types::runtime::UserApprovalChoice;
use crate::plumbing::computer_safety::{parse_local_voice_control_intent, VoiceControlIntent};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::ui::rpc_overlay_guard::attach_guarded_desktop_host_callback;
use crate::ui::worker_handlers::{emit_jsonl_line, emit_seq_event, WorkerSharedState};
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex};

#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_overlay_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    ws_id: &str,
    sess_id: &str,
    engine: &Arc<AgentEngine>,
    state: &Arc<Mutex<WorkerSharedState>>,
    overlay_state: &Arc<Mutex<OverlaySessionState>>,
    desktop_bridge: &Arc<dyn IDesktopBridge>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    event_seq: &Arc<AtomicI64>,
) -> bool {
    match method {
        "overlay.attachHost" => {
            attach_guarded_desktop_host_callback(
                desktop_bridge,
                engine,
                overlay_state,
                stdout_lock,
                event_seq,
                ws_id,
                sess_id,
            );
            engine.set_desktop_bridge(Some(Arc::clone(desktop_bridge)));
            if let Some(prof) = params
                .get("profile")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                let _ = engine.set_profile(prof);
            }
            let snap = {
                let mut ov = lock_unpoison(overlay_state);
                ov.desktop_bridge_connected = true;
                ov.updated_at_ms = now_ms();
                ov.clone()
            };
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": {
                        "attached": true,
                        "activeProfile": engine.active_profile().id,
                        "posture": engine.current_posture().slug(),
                        "overlay": snap
                    }
                }),
            );
            true
        }
        "overlay.detachHost" => {
            let reason = params
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("host_detached");
            desktop_bridge.detach_host(reason);
            engine.set_desktop_bridge(None);
            let snap = {
                let mut ov = lock_unpoison(overlay_state);
                ov.desktop_bridge_connected = false;
                ov.updated_at_ms = now_ms();
                ov.clone()
            };
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": { "detached": true, "overlay": snap }
                }),
            );
            true
        }
        "overlay.state" => {
            let snap = {
                let mut ov = lock_unpoison(overlay_state);
                if let Some(mode_raw) = params.get("mode").and_then(Value::as_str) {
                    if let Some(mode) = OverlayPresentationMode::parse_label(mode_raw) {
                        ov.mode = mode;
                    }
                }
                if let Some(hf) = params.get("handsFreeActive").and_then(Value::as_bool) {
                    ov.hands_free_active = hf;
                }
                if let Some(app) = params.get("activeTargetApp").and_then(Value::as_str) {
                    ov.active_target_app = app.to_string();
                }
                if let Some(win) = params.get("activeWindowTitle").and_then(Value::as_str) {
                    ov.active_window_title = win.to_string();
                }
                if let Some(vs) = params.get("voiceState").and_then(Value::as_str) {
                    ov.voice_state = vs.to_string();
                }
                if let Some(tts) = params.get("ttsEnabled").and_then(Value::as_bool) {
                    ov.tts_enabled = tts;
                }
                if let Some(guard) = params.get("sensitiveSurfaceGuard").and_then(Value::as_bool) {
                    ov.sensitive_surface_guard = guard;
                }
                if let Some(reticle) = params.get("reticleEnabled").and_then(Value::as_bool) {
                    ov.reticle_enabled = reticle;
                }
                if let Some(bounds) = params.get("overlayBounds").and_then(Value::as_array) {
                    if bounds.len() == 4 {
                        if let (Some(x), Some(y), Some(w), Some(h)) = (
                            bounds[0].as_f64(),
                            bounds[1].as_f64(),
                            bounds[2].as_f64(),
                            bounds[3].as_f64(),
                        ) {
                            ov.overlay_bounds = Some([x, y, w, h]);
                        }
                    }
                } else if params.get("overlayBounds").is_some_and(Value::is_null) {
                    ov.overlay_bounds = None;
                }
                if let Some(modal) = params.get("approvalModalOpen").and_then(Value::as_bool) {
                    ov.approval_modal_open = modal;
                }
                if let Some(dm) = params.get("deliveryMode").and_then(Value::as_str) {
                    ov.delivery_mode = dm.to_string();
                }
                if let Some(cm) = params.get("cursorMotionStyle").and_then(Value::as_str) {
                    ov.cursor_motion_style = cm.to_string();
                }
                ov.desktop_bridge_connected = desktop_bridge.is_connected();
                ov.updated_at_ms = now_ms();
                ov.clone()
            };
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": {
                        "overlay": snap,
                        "posture": engine.current_posture().slug(),
                        "activeProfile": engine.active_profile().id,
                        "pendingDesktopActions": desktop_bridge.pending_count()
                    }
                }),
            );
            true
        }
        "overlay.humanOverride" => {
            let active = params
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let reason = params
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or(if active {
                    "human_input_detected"
                } else {
                    "human_resumed_agent"
                });
            let cancel_active = params
                .get("cancelActiveRuns")
                .or_else(|| params.get("cancelActiveTurns"))
                .and_then(Value::as_bool)
                .unwrap_or(active);
            let snap = {
                let mut ov = lock_unpoison(overlay_state);
                ov.human_override_active = active;
                ov.human_override_reason = if active {
                    Some(reason.to_string())
                } else {
                    None
                };
                ov.mode = if active {
                    OverlayPresentationMode::HumanOverridePaused
                } else if ov.hands_free_active {
                    OverlayPresentationMode::HandsFreeVoice
                } else {
                    OverlayPresentationMode::AmbientPill
                };
                ov.updated_at_ms = now_ms();
                ov.clone()
            };
            if active {
                // G5: Atomically pause `computer.gui`, revoke `computer:gui` lock, abort in-flight CUA
                // claims & mark active desktop knowledge `UserOverridden`, and cancel pending bridge calls.
                let _ = engine.bot_dispatcher().human_take_over_gui(reason);
                let _ = engine.notify_cua_human_override(reason);
                desktop_bridge.cancel_all_pending(reason);
                if cancel_active {
                    let guard = lock_unpoison(state);
                    for tok in guard.active_cancels.values() {
                        tok.cancel();
                    }
                }
            } else {
                let _ = engine.bot_dispatcher().resume_gui_lane();
            }
            emit_seq_event(
                stdout_lock,
                event_seq,
                json!({
                    "v": 1,
                    "kind": "event",
                    "workspace": ws_id,
                    "session": sess_id,
                    "runtime": "heav3ns-micro",
                    "type": "overlay.humanOverrideChanged",
                    "payload": {
                        "active": active,
                        "reason": reason,
                        "overlay": snap
                    }
                }),
            );
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": { "ok": true, "overlay": snap }
                }),
            );
            true
        }
        "desktop.result" => {
            let parsed = serde_json::from_value::<DesktopBridgeResponse>(params.clone());
            match parsed {
                Ok(resp) => {
                    let resolved = desktop_bridge.resolve_response(resp);
                    emit_jsonl_line(
                        stdout_lock,
                        &json!({
                            "v": 1,
                            "kind": "response",
                            "id": req_id,
                            "result": { "resolved": resolved }
                        }),
                    );
                }
                Err(e) => {
                    emit_jsonl_line(
                        stdout_lock,
                        &json!({
                            "v": 1,
                            "kind": "response",
                            "id": req_id,
                            "error": { "code": -32602, "message": format!("Invalid desktop.result payload: {e}") }
                        }),
                    );
                }
            }
            true
        }
        "desktop.syncObservation" => {
            engine.sync_native_desktop_observation(params);
            if let Some(app) = params
                .get("app")
                .or_else(|| params.get("targetApp"))
                .and_then(Value::as_str)
            {
                let mut ov = lock_unpoison(overlay_state);
                ov.active_target_app = app.to_string();
                if let Some(win) = params
                    .get("windowTitle")
                    .or_else(|| params.get("title"))
                    .and_then(Value::as_str)
                {
                    ov.active_window_title = win.to_string();
                }
                ov.updated_at_ms = now_ms();
            }
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": { "synced": true }
                }),
            );
            true
        }
        "task.steer" => {
            let instruction = params
                .get("instruction")
                .or_else(|| params.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let queued_count = engine.push_live_steering(instruction);
            emit_seq_event(
                stdout_lock,
                event_seq,
                json!({
                    "v": 1,
                    "kind": "event",
                    "workspace": ws_id,
                    "session": sess_id,
                    "runtime": "heav3ns-micro",
                    "type": "task.steered",
                    "payload": {
                        "instruction": instruction,
                        "queuedCount": queued_count,
                        "deliveredToEngine": !instruction.is_empty(),
                        "timestampMs": now_ms()
                    }
                }),
            );
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": {
                        "steered": !instruction.is_empty(),
                        "queuedCount": queued_count,
                        "instruction": instruction
                    }
                }),
            );
            true
        }
        "overlay.speedTier" => {
            let tier_raw = params
                .get("tier")
                .and_then(Value::as_str)
                .unwrap_or("balanced");
            let tier = OverlaySpeedTier::parse_label(tier_raw).unwrap_or(OverlaySpeedTier::Balanced);
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": {
                        "tier": tier.as_str(),
                        "recommendedReasoningEffort": tier.recommended_reasoning_effort(),
                        "recommendedVisionDetail": tier.recommended_vision_detail(),
                        "supportsVision": true
                    }
                }),
            );
            true
        }
        "phase.plan" | "phase.status" | "phase.verifyPass" | "phase.advance" | "phase.retry"
        | "phase.skip" | "phase.rollback" | "phase.reset" => {
            let mut map = params.as_object().cloned().unwrap_or_default();
            let action = match method {
                "phase.plan" => "create",
                "phase.verifyPass" => "verify_pass",
                "phase.advance" => "advance",
                "phase.retry" => "retry",
                "phase.skip" => "skip",
                "phase.rollback" => "rollback",
                "phase.reset" => "reset",
                _ => "status",
            };
            map.insert("action".to_string(), Value::String(action.to_string()));
            match engine.execute_phase_action(&map) {
                Ok(res) => {
                    if method != "phase.status" {
                        emit_seq_event(
                            stdout_lock,
                            event_seq,
                            json!({
                                "v": 1,
                                "kind": "event",
                                "workspace": ws_id,
                                "session": sess_id,
                                "runtime": "heav3ns-micro",
                                "type": "phase.updated",
                                "payload": res.clone()
                            }),
                        );
                    }
                    emit_jsonl_line(
                        stdout_lock,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "result": res }),
                    );
                }
                Err(msg) => emit_jsonl_line(
                    stdout_lock,
                    &json!({
                        "v": 1,
                        "kind": "response",
                        "id": req_id,
                        "error": { "code": -32000, "message": msg }
                    }),
                ),
            }
            true
        }
        "storage.status" => {
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": engine.storage_capacity_summary()
                }),
            );
            true
        }
        "cua.context" => {
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": engine.cua_context_packet()
                }),
            );
            true
        }
        "cua.reconcile" => {
            let force_abort = params
                .get("forceAbort")
                .or_else(|| params.get("force_abort"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let report = engine.reconcile_cua_session(force_abort);
            let payload = serde_json::to_value(&report).unwrap_or(Value::Null);
            emit_seq_event(
                stdout_lock,
                event_seq,
                json!({
                    "v": 1,
                    "kind": "event",
                    "workspace": ws_id,
                    "session": sess_id,
                    "runtime": "heav3ns-micro",
                    "type": "cua.reconciled",
                    "payload": payload.clone()
                }),
            );
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": payload }),
            );
            true
        }
        "cua.finalize" => {
            let summary = params
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("Overlay session finalized");
            let report = engine.finalize_cua_session(summary);
            let payload = serde_json::to_value(&report).unwrap_or(Value::Null);
            emit_seq_event(
                stdout_lock,
                event_seq,
                json!({
                    "v": 1,
                    "kind": "event",
                    "workspace": ws_id,
                    "session": sess_id,
                    "runtime": "heav3ns-micro",
                    "type": "cua.finalized",
                    "payload": payload.clone()
                }),
            );
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": payload }),
            );
            true
        }
        "media.probe" | "media.status" | "media.screenshot" | "media.recordStart"
        | "media.recordStop" | "media.recordStatus" | "media.extractKeyframes"
        | "media.contactSheet" | "media.probeVideo" | "media.prune" => {
            let mut map = params.as_object().cloned().unwrap_or_default();
            let action = match method {
                "media.probe" | "media.status" | "media.recordStatus" => "probe",
                "media.screenshot" => "screenshot",
                "media.recordStart" => "start_recording",
                "media.recordStop" => "stop_recording",
                "media.extractKeyframes" => "extract_keyframes",
                "media.contactSheet" => "contact_sheet",
                "media.probeVideo" => "probe_video",
                "media.prune" => "prune",
                _ => "probe",
            };
            map.insert("action".to_string(), Value::String(action.to_string()));
            match engine.execute_media_action(&map) {
                Ok(res) => {
                    let silent = params
                        .get("silent")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if !silent && matches!(method, "media.recordStart" | "media.recordStop") {
                        emit_seq_event(
                            stdout_lock,
                            event_seq,
                            json!({
                                "v": 1,
                                "kind": "event",
                                "workspace": ws_id,
                                "session": sess_id,
                                "runtime": "heav3ns-micro",
                                "type": "media.recordingChanged",
                                "payload": res.clone()
                            }),
                        );
                    }
                    emit_jsonl_line(
                        stdout_lock,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "result": res }),
                    );
                }
                Err(msg) => emit_jsonl_line(
                    stdout_lock,
                    &json!({
                        "v": 1,
                        "kind": "response",
                        "id": req_id,
                        "error": { "code": -32000, "message": msg }
                    }),
                ),
            }
            true
        }
        "desktop.capabilities" => {
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": engine.probe_os_desktop_capabilities()
                }),
            );
            true
        }
        "desktop.attachLocalOs" => {
            let caps = engine.attach_local_os_desktop_bridge();
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": { "attached": true, "capabilities": caps }
                }),
            );
            true
        }
        "overlay.directCommand" => {
            let text = params
                .get("text")
                .or_else(|| params.get("command"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let posture = engine.current_posture();
            let outcome = engine.try_execute_direct_hud_command_sync(text, posture, None, true, 0);
            let result = match outcome {
                Some(d) => json!({
                    "handled": true,
                    "executed": d.executed,
                    "safetyRefused": d.safety_refused,
                    "command": d.command_label,
                    "response": d.response_text,
                    "modelCalls": 0,
                    "durationMs": d.duration_ms,
                    "payload": d.payload
                }),
                None => json!({ "handled": false, "executed": false, "modelCalls": 0 }),
            };
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": result }),
            );
            true
        }
        "voice.control" => {
            let transcript = params
                .get("transcript")
                .or_else(|| params.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let res = handle_local_voice_control(
                transcript,
                engine,
                state,
                overlay_state,
                desktop_bridge.as_ref(),
            );
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": res }),
            );
            true
        }
        _ => false,
    }
}

fn handle_local_voice_control(
    transcript: &str,
    engine: &Arc<AgentEngine>,
    state: &Arc<Mutex<WorkerSharedState>>,
    overlay_state: &Arc<Mutex<OverlaySessionState>>,
    desktop_bridge: &dyn IDesktopBridge,
) -> Value {
    match parse_local_voice_control_intent(transcript) {
        Some(VoiceControlIntent::EmergencyStop) => {
            let _ = engine.bot_dispatcher().human_take_over_gui("voice_emergency_stop");
            let _ = engine.notify_cua_human_override("voice_emergency_stop");
            desktop_bridge.cancel_all_pending("voice_emergency_stop");
            let guard = lock_unpoison(state);
            for tok in guard.active_cancels.values() {
                tok.cancel();
            }
            let mut ov = lock_unpoison(overlay_state);
            ov.human_override_active = true;
            ov.human_override_reason = Some("voice_emergency_stop".to_string());
            ov.mode = OverlayPresentationMode::HumanOverridePaused;
            json!({ "intercepted": true, "intent": "emergency_stop" })
        }
        Some(VoiceControlIntent::HumanTakeOver) => {
            let _ = engine.bot_dispatcher().human_take_over_gui("voice_take_over");
            let _ = engine.notify_cua_human_override("voice_take_over");
            desktop_bridge.cancel_all_pending("voice_take_over");
            let mut ov = lock_unpoison(overlay_state);
            ov.human_override_active = true;
            ov.human_override_reason = Some("voice_take_over".to_string());
            ov.mode = OverlayPresentationMode::HumanOverridePaused;
            json!({ "intercepted": true, "intent": "pause" })
        }
        Some(VoiceControlIntent::ResumeAgent) => {
            let _ = engine.bot_dispatcher().resume_gui_lane();
            let mut ov = lock_unpoison(overlay_state);
            ov.human_override_active = false;
            ov.human_override_reason = None;
            ov.mode = OverlayPresentationMode::HandsFreeVoice;
            json!({ "intercepted": true, "intent": "resume" })
        }
        Some(VoiceControlIntent::ApprovePending) => {
            let mut resolved = 0usize;
            let pending = std::mem::take(&mut lock_unpoison(state).pending_approvals);
            for (_, tx) in pending {
                if tx.send(UserApprovalChoice::AllowOnce).is_ok() {
                    resolved += 1;
                }
            }
            json!({ "intercepted": true, "intent": "approve_once", "resolved": resolved })
        }
        Some(VoiceControlIntent::DenyPending) => {
            let mut resolved = 0usize;
            let pending = std::mem::take(&mut lock_unpoison(state).pending_approvals);
            for (_, tx) in pending {
                if tx.send(UserApprovalChoice::Deny).is_ok() {
                    resolved += 1;
                }
            }
            json!({ "intercepted": true, "intent": "deny", "resolved": resolved })
        }
        Some(VoiceControlIntent::UndoLast) => match engine.undo_last_turn(false) {
            Ok(val) => json!({ "intercepted": true, "intent": "undo_last", "undo": val }),
            Err(err) => json!({ "intercepted": true, "intent": "undo_last", "error": err }),
        },
        Some(VoiceControlIntent::VerifyPhase) => {
            let mut map = serde_json::Map::new();
            map.insert("action".to_string(), Value::String("verify_pass".to_string()));
            match engine.execute_phase_action(&map) {
                Ok(val) => json!({ "intercepted": true, "intent": "verify_phase", "phase": val }),
                Err(err) => json!({ "intercepted": true, "intent": "verify_phase", "error": err }),
            }
        }
        Some(VoiceControlIntent::ExpandOverlay) => {
            lock_unpoison(overlay_state).mode = OverlayPresentationMode::CommandHud;
            json!({ "intercepted": true, "intent": "expand_overlay" })
        }
        Some(VoiceControlIntent::CollapseOverlay) => {
            lock_unpoison(overlay_state).mode = OverlayPresentationMode::AmbientPill;
            json!({ "intercepted": true, "intent": "collapse_overlay" })
        }
        None => {
            let posture = engine.current_posture();
            if let Some(d) = engine.try_execute_direct_hud_command_sync(transcript, posture, None, true, 0) {
                return json!({
                    "intercepted": true,
                    "intent": d.command_label,
                    "executed": d.executed,
                    "safetyRefused": d.safety_refused,
                    "modelCalls": 0,
                    "response": d.response_text,
                    "payload": d.payload
                });
            }
            json!({ "intercepted": false, "intent": "forward", "transcript": transcript.trim() })
        }
    }
}
