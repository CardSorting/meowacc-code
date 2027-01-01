// [LAYER: UI]
//! Unified Orchestration Cohesion JSON-RPC handlers (`orchestration.*`, `blackboard.resolve`)
//! providing a single atomic view across Kanban, Blackboard, Fenced Locks, Auto-Pilot/Arbiter,
//! `TITAN-FIREWALL`, and the Looping Engineer, plus self-healing reconciliation (`G145`–`G152`).

use crate::core::engine::AgentEngine;
use crate::core::orchestration_cohesion::{
    build_orchestration_snapshot, reconcile_orchestration_state,
};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::bot_types::BOT_GUI_LOCK_RESOURCE;
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::tenant_stream_seal::TenantStreamLane;
use crate::ui::worker_handlers::{emit_jsonl_line, emit_seq_event, stdout_transport_health};
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex};

fn ok_resp(out: &Arc<Mutex<io::Stdout>>, id: &str, result: Value) {
    emit_jsonl_line(
        out,
        &json!({ "v": 1, "kind": "response", "id": id, "result": result }),
    );
}

fn err_resp(out: &Arc<Mutex<io::Stdout>>, id: &str, message: &str) {
    emit_jsonl_line(
        out,
        &json!({
            "v": 1,
            "kind": "response",
            "id": id,
            "error": { "code": -32000, "message": message }
        }),
    );
}

/// Dispatches `orchestration.*` and `blackboard.resolve` JSON-RPC methods.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_orchestration_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    ws_id: &str,
    sess_id: &str,
    engine: &Arc<AgentEngine>,
    overlay_state: &Arc<Mutex<OverlaySessionState>>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    event_seq: &Arc<AtomicI64>,
) -> bool {
    match method {
        "orchestration.snapshot" => {
            let override_active = lock_unpoison(overlay_state).human_override_active;
            let snap = build_orchestration_snapshot(engine, override_active);
            ok_resp(stdout_lock, req_id, snap);
            true
        }
        "orchestration.reconcile" => {
            let report = reconcile_orchestration_state(engine);
            let override_active = lock_unpoison(overlay_state).human_override_active;
            if report.changed {
                let kanban = engine
                    .bot_dispatcher()
                    .kanban_snapshot(None, 0, 100, override_active);
                emit_seq_event(
                    stdout_lock,
                    event_seq,
                    json!({
                        "v": 1,
                        "kind": "event",
                        "workspace": ws_id,
                        "session": sess_id,
                        "runtime": "heav3ns-micro",
                        "type": "kanban.changed",
                        "payload": kanban
                    }),
                );
                let locks = engine.job_queue().list_locks();
                let gui_holder = locks
                    .iter()
                    .find(|l| l.resource == BOT_GUI_LOCK_RESOURCE)
                    .cloned();
                emit_seq_event(
                    stdout_lock,
                    event_seq,
                    json!({
                        "v": 1,
                        "kind": "event",
                        "workspace": ws_id,
                        "session": sess_id,
                        "runtime": "heav3ns-micro",
                        "type": "locks.changed",
                        "payload": {
                            "locks": locks,
                            "guiLockHolder": gui_holder,
                            "humanOverrideActive": engine.bot_dispatcher().is_human_override_active()
                        }
                    }),
                );
            }
            let snap = build_orchestration_snapshot(engine, override_active);
            ok_resp(
                stdout_lock,
                req_id,
                json!({ "report": report, "snapshot": snap }),
            );
            true
        }
        "orchestration.sweepZombies" => {
            let sweep = engine.bot_dispatcher().governor().sweep_zombies_and_runaways(
                engine.job_queue().as_ref(),
                engine.blackboard().as_ref(),
            );
            let stale_reviews = engine.bot_dispatcher().prune_stale_reviews();
            let override_active = lock_unpoison(overlay_state).human_override_active;
            if sweep.changed || stale_reviews > 0 {
                let kanban = engine
                    .bot_dispatcher()
                    .kanban_snapshot(None, 0, 100, override_active);
                emit_seq_event(
                    stdout_lock,
                    event_seq,
                    json!({
                        "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id,
                        "runtime": "heav3ns-micro", "type": "kanban.changed", "payload": kanban
                    }),
                );
                let bb = engine.blackboard().snapshot();
                emit_seq_event(
                    stdout_lock,
                    event_seq,
                    json!({
                        "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id,
                        "runtime": "heav3ns-micro", "type": "blackboard.changed", "payload": bb
                    }),
                );
            }
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "sweep": sweep,
                    "staleReviewsPruned": stale_reviews,
                    "governor": engine.bot_dispatcher().governor().snapshot(),
                }),
            );
            true
        }
        "orchestration.terminateJob" => {
            let job_id = params
                .get("jobId")
                .or_else(|| params.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if job_id.trim().is_empty() {
                err_resp(stdout_lock, req_id, "orchestration.terminateJob requires 'jobId'");
            } else {
                let terminated = engine.bot_dispatcher().cancel_job(job_id);
                let override_active = lock_unpoison(overlay_state).human_override_active;
                let kanban = engine
                    .bot_dispatcher()
                    .kanban_snapshot(None, 0, 100, override_active);
                emit_seq_event(
                    stdout_lock,
                    event_seq,
                    json!({
                        "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id,
                        "runtime": "heav3ns-micro", "type": "kanban.changed", "payload": kanban
                    }),
                );
                ok_resp(
                    stdout_lock,
                    req_id,
                    json!({
                        "terminated": terminated,
                        "jobId": job_id,
                        "governor": engine.bot_dispatcher().governor().snapshot(),
                    }),
                );
            }
            true
        }
        "orchestration.resetBotBreaker" => {
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("");
            if bot_id.trim().is_empty() {
                err_resp(stdout_lock, req_id, "orchestration.resetBotBreaker requires 'botId'");
            } else {
                let reset = engine.bot_dispatcher().governor().reset_bot_breaker(bot_id);
                ok_resp(
                    stdout_lock,
                    req_id,
                    json!({
                        "reset": reset,
                        "botId": bot_id,
                        "governor": engine.bot_dispatcher().governor().snapshot(),
                    }),
                );
            }
            true
        }
        "orchestration.streamIntegrity" => {
            let mut report = engine.bot_dispatcher().stream_guard().verify_all_streams();
            if let Some(obj) = report.as_object_mut() {
                obj.insert("stdoutTransport".to_string(), stdout_transport_health());
            }
            ok_resp(stdout_lock, req_id, report);
            true
        }
        "orchestration.replayStream" => {
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("general-operator");
            let lane_raw = params
                .get("lane")
                .or_else(|| params.get("streamLane"))
                .and_then(Value::as_str)
                .unwrap_or("interactive");
            let after_seq = params.get("afterSeq").and_then(Value::as_u64).unwrap_or(0);
            let Some(lane) = TenantStreamLane::from_slug(lane_raw) else {
                err_resp(stdout_lock, req_id, &format!("Invalid stream lane '{lane_raw}'"));
                return true;
            };
            let replay = engine
                .bot_dispatcher()
                .stream_guard()
                .replay_since(bot_id, lane, after_seq);
            ok_resp(stdout_lock, req_id, replay);
            true
        }
        "blackboard.resolve" => {
            let target = params
                .get("id")
                .or_else(|| params.get("contractId"))
                .or_else(|| params.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("studio-main");
            let resolution = params
                .get("resolution")
                .or_else(|| params.get("summary"))
                .or_else(|| params.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("Resolved");
            match engine.blackboard().resolve_contract(target, bot_id, resolution) {
                Ok(contract) => {
                    let snap = engine.blackboard().snapshot();
                    emit_seq_event(
                        stdout_lock,
                        event_seq,
                        json!({
                            "v": 1,
                            "kind": "event",
                            "workspace": ws_id,
                            "session": sess_id,
                            "runtime": "heav3ns-micro",
                            "type": "blackboard.changed",
                            "payload": snap
                        }),
                    );
                    ok_resp(
                        stdout_lock,
                        req_id,
                        json!({ "contract": contract, "epoch": snap.epoch }),
                    );
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        _ => false,
    }
}
