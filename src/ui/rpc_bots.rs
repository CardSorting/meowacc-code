// [LAYER: UI]
//! JSON-RPC dispatch for the Shared-Computer Bot Studio (`bots.*`, `kanban.*`) and real
//! `BroccoliJobQueue`-backed `project.tasks.*` Kanban projections (`G1`, `G4`, `G5`, `G7`, `G8`, `G9`).

use crate::core::bot_coordinate_tool::dispatch_bot_coordinate_tool;
use crate::core::bot_kanban::kanban_snapshot_to_project_tasks_json;
use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::bot_kanban_types::BotKanbanColumn;
use crate::domain::types::bot_types::{
    BotHierarchyTier, BotJobPayload, BotProfile, BotRoutineSpec, BOT_GUI_LOCK_RESOURCE,
    DEFAULT_ROUTINE_CIRCUIT_BREAKER_LIMIT,
};
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::runtime::{CancellationToken, EngineTickInput, ExecutionPosture};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::tenant_stream_seal::{segregated_job_thread_key, TenantStreamLane};
use crate::ui::worker_handlers::{emit_jsonl_line, emit_seq_event};
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex};

fn ok_resp(out: &Arc<Mutex<io::Stdout>>, id: &str, result: Value) {
    emit_jsonl_line(out, &json!({ "v": 1, "kind": "response", "id": id, "result": result }));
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_bots_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    ws_id: &str,
    sess_id: &str,
    engine: &Arc<AgentEngine>,
    bot_pool: &Arc<BotRuntimePool>,
    overlay_state: &Arc<Mutex<OverlaySessionState>>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    event_seq: &Arc<AtomicI64>,
    worker_wake: &Arc<tokio::sync::Notify>,
) -> bool {
    let dispatcher = engine.bot_dispatcher();
    let roster = engine.bot_roster();

    match method {
        "bots.list" => {
            let bots = roster.list_bots();
            let locks = engine.job_queue().list_locks();
            let snap = dispatcher.kanban_snapshot(
                None,
                0,
                200,
                lock_unpoison(overlay_state).human_override_active,
            );
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "bots": bots,
                    "locks": locks,
                    "guiLockHolder": snap.gui_lock_holder,
                    "humanOverrideActive": snap.human_override_active,
                    "kanbanRevision": snap.revision
                }),
            );
            true
        }
        "bots.create" | "bots.update" => {
            let id = params
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("bot-{}", now_ms()));
            let existing = roster.get_bot(&id);
            let raw_name = params.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
            let name = match raw_name.map(str::to_string).or_else(|| existing.as_ref().map(|b| b.name.clone())) {
                Some(n) => n,
                None => { err_resp(stdout_lock, req_id, "BOT_NAME_REQUIRED: bot name cannot be empty"); return true; }
            };
            let role = params.get("role").and_then(Value::as_str).map(str::to_string).or_else(|| existing.as_ref().map(|b| b.role.clone())).unwrap_or_else(|| "Shared-computer autonomous teammate".to_string());
            let system_prompt = params.get("systemPrompt").and_then(Value::as_str).map(str::to_string).or_else(|| existing.as_ref().map(|b| b.system_prompt.clone())).unwrap_or_else(|| format!("You are {name}, a local teammate bot sharing this Mac."));
            let posture = params.get("posture").and_then(Value::as_str).and_then(ExecutionPosture::parse_label).or_else(|| existing.as_ref().map(|b| b.default_posture)).unwrap_or(ExecutionPosture::AutoReview);
            let tier = existing.as_ref().map(|b| b.tier).unwrap_or(BotHierarchyTier::Specialist);
            let profile = BotProfile {
                id: id.clone(),
                name,
                role,
                system_prompt,
                tier,
                reports_to: params
                    .get("reportsTo")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.as_ref().and_then(|b| b.reports_to.clone())),
                hired_by: params
                    .get("hiredBy")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.as_ref().and_then(|b| b.hired_by.clone())),
                mission_id: params
                    .get("missionId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.as_ref().and_then(|b| b.mission_id.clone())),
                avatar_symbol: params
                    .get("avatarSymbol")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.as_ref().map(|b| b.avatar_symbol.clone()))
                    .unwrap_or_else(|| "cpu".to_string()),
                accent_hex: params
                    .get("accentHex")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.as_ref().map(|b| b.accent_hex.clone()))
                    .unwrap_or_else(|| "#F0AD92".to_string()),
                profile_id: params
                    .get("profileId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.as_ref().map(|b| b.profile_id.clone()))
                    .unwrap_or_else(|| "joyzoning-architect".to_string()),
                default_posture: posture,
                model_override: params
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.as_ref().and_then(|b| b.model_override.clone())),
                provider_override: params
                    .get("provider")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.as_ref().and_then(|b| b.provider_override.clone())),
                workspace_path: params
                    .get("workspacePath")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.as_ref().and_then(|b| b.workspace_path.clone())),
                skills: params
                    .get("skills")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .or_else(|| existing.as_ref().map(|b| b.skills.clone()))
                    .unwrap_or_default(),
                allow_gui_control: params
                    .get("allowGuiControl")
                    .and_then(Value::as_bool)
                    .or_else(|| existing.as_ref().map(|b| b.allow_gui_control))
                    .unwrap_or(false),
                paused: params
                    .get("paused")
                    .and_then(Value::as_bool)
                    .or_else(|| existing.as_ref().map(|b| b.paused))
                    .unwrap_or(false),
                built_in: existing.as_ref().is_some_and(|b| b.built_in),
                created_at_ms: existing.as_ref().map(|b| b.created_at_ms).unwrap_or(0),
                updated_at_ms: now_ms(),
                routines: existing.map(|b| b.routines).unwrap_or_default(),
            };
            match roster.upsert_bot(profile) {
                Ok(saved) => {
                    bot_pool.invalidate(&saved.id);
                    emit_seq_event(
                        stdout_lock,
                        event_seq,
                        json!({
                            "v": 1,
                            "kind": "event",
                            "workspace": ws_id,
                            "session": sess_id,
                            "runtime": "heav3ns-micro",
                            "type": "bot.statusChanged",
                            "payload": { "bot": saved }
                        }),
                    );
                    ok_resp(stdout_lock, req_id, json!({ "bot": saved }))
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "bots.delete" => {
            let bot_id = params.get("botId").or_else(|| params.get("id")).and_then(Value::as_str).unwrap_or("");
            match roster.delete_bot(bot_id) {
                Ok(deleted) => {
                    bot_pool.invalidate(bot_id);
                    if deleted {
                        emit_seq_event(stdout_lock, event_seq, json!({ "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id, "runtime": "heav3ns-micro", "type": "bot.statusChanged", "payload": { "deletedBotId": bot_id } }));
                    }
                    ok_resp(stdout_lock, req_id, json!({ "deleted": deleted, "botId": bot_id }))
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "bots.thread" => {
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("general-operator");
            let lane = params
                .get("lane")
                .and_then(Value::as_str)
                .unwrap_or("interactive");
            let key = if lane == "jobs" {
                segregated_job_thread_key(bot_id)
            } else {
                bot_id.to_string()
            };
            let messages = roster.load_thread(&key);
            ok_resp(
                stdout_lock,
                req_id,
                json!({ "botId": bot_id, "lane": lane, "messages": messages }),
            );
            true
        }
        "bots.enqueueJob" => {
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("general-operator")
                .to_string();
            let prompt = params
                .get("prompt")
                .or_else(|| params.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if prompt.is_empty() {
                err_resp(stdout_lock, req_id, "bots.enqueueJob requires non-empty 'prompt'");
                return true;
            }
            let title = params
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| prompt.lines().next().unwrap_or(&prompt).chars().take(72).collect());
            let requires_gui = params.get("requiresGui").and_then(Value::as_bool).unwrap_or(false);
            let Some(target_bot) = roster.get_bot(&bot_id) else {
                err_resp(stdout_lock, req_id, &format!("BOT_NOT_FOUND: '{bot_id}'"));
                return true;
            };
            if requires_gui && !target_bot.allow_gui_control {
                err_resp(stdout_lock, req_id, &format!("GUI_CONTROL_DENIED: bot '{bot_id}' does not have allowGuiControl enabled"));
                return true;
            }
            let priority = params.get("priority").and_then(Value::as_i64).unwrap_or(0) as i32;
            let delay_ms = params.get("delayMs").and_then(Value::as_u64).unwrap_or(0);
            let max_attempts = params.get("attempts").and_then(Value::as_u64).unwrap_or(2) as u32;
            let idemp = params
                .get("idempotencyKey")
                .and_then(Value::as_str)
                .map(str::to_string);
            let tags = params
                .get("tags")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            let payload = BotJobPayload {
                bot_id: bot_id.clone(),
                title,
                prompt,
                thread_id: format!("bot:{bot_id}"),
                requires_gui,
                workspace_path: params
                    .get("workspacePath")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                tags,
                routine_id: None,
                repeat_interval_ms: None,
                handed_off_from_bot_id: params
                    .get("handedOffFromBotId")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                mission_id: params
                    .get("missionId")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                delegation_depth: params
                    .get("delegationDepth")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as u32,
                is_ceo_closeout: false,
                owned_files: params
                    .get("ownedFiles")
                    .or_else(|| params.get("files"))
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default(),
                depends_on_job_ids: params
                    .get("dependsOnJobIds")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default(),
                ..Default::default()
            };
            match dispatcher.enqueue_bot_job(payload, priority, delay_ms, max_attempts, idemp) {
                Ok(job) => {
                    worker_wake.notify_one();
                    let snap = dispatcher.kanban_snapshot(
                        None,
                        0,
                        100,
                        lock_unpoison(overlay_state).human_override_active,
                    );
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
                            "payload": snap
                        }),
                    );
                    ok_resp(stdout_lock, req_id, json!({ "job": job, "kanbanRevision": snap.revision }))
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "bots.createRoutine" => {
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("ops-watchdog")
                .to_string();
            let title = params
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Scheduled Routine")
                .to_string();
            let prompt = params
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let interval_ms = match params.get("intervalMs").or_else(|| params.get("intervalSeconds")) {
                Some(v) => {
                    let mult = if params.get("intervalMs").is_some() { 1 } else { 1_000 };
                    match v.as_i64() {
                        Some(n) if n > 0 => (n as u64).saturating_mul(mult),
                        _ => { err_resp(stdout_lock, req_id, "ROUTINE_INTERVAL_INVALID: interval must be a positive number >= 5000ms (5s)"); return true; }
                    }
                }
                None => 300_000,
            };
            let requires_gui = params.get("requiresGui").and_then(Value::as_bool).unwrap_or(false);
            if let Some(bot) = roster.get_bot(&bot_id) {
                if requires_gui && !bot.allow_gui_control {
                    err_resp(stdout_lock, req_id, &format!("GUI_CONTROL_DENIED: bot '{bot_id}' does not have allowGuiControl enabled"));
                    return true;
                }
            }
            if prompt.is_empty() {
                err_resp(stdout_lock, req_id, "bots.createRoutine requires non-empty 'prompt'");
                return true;
            }
            let routine = BotRoutineSpec {
                id: params
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("routine-{}", now_ms())),
                bot_id,
                title,
                prompt,
                interval_ms,
                requires_gui,
                paused: false,
                consecutive_failures: 0,
                max_consecutive_failures: DEFAULT_ROUTINE_CIRCUIT_BREAKER_LIMIT,
                run_sequence: 0,
                next_run_at_ms: Some(now_ms().saturating_add(interval_ms)),
                last_error: None,
            };
            match roster.upsert_routine(routine) {
                Ok(saved) => {
                    let scheduled = dispatcher.schedule_routine_next_tick(&saved, false).ok().flatten();
                    worker_wake.notify_one();
                    ok_resp(stdout_lock, req_id, json!({ "routine": saved, "scheduledJob": scheduled }))
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "bots.chat" => {
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("general-operator")
                .to_string();
            let prompt = params
                .get("prompt")
                .or_else(|| params.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if prompt.is_empty() {
                err_resp(stdout_lock, req_id, "bots.chat requires non-empty 'prompt'");
                return true;
            }
            let Some(raw_bot) = roster.get_bot(&bot_id) else {
                err_resp(stdout_lock, req_id, &format!("Unknown bot '{bot_id}'"));
                return true;
            };
            let conversational_only = params.get("conversationalOnly").and_then(Value::as_bool).unwrap_or(bot_id == "ceo-parent");
            let bot = if conversational_only { crate::domain::types::studio_project_types::direct_conversational_majo_profile_for_session(&raw_bot, &raw_bot.id, &engine.studio_projects().direct_chat_workspace_dir()) } else { raw_bot };
            let turn_lock = bot_pool.interactive_turn_lock(&bot.id);
            let pool_bg = Arc::clone(bot_pool);
            let out_bg = Arc::clone(stdout_lock);
            let seq_bg = Arc::clone(event_seq);
            let roster_bg = Arc::clone(roster);
            let engine_bg = Arc::clone(engine);
            let overlay_bg = Arc::clone(overlay_state);
            let wake_bg = Arc::clone(worker_wake);
            let ws_bg = ws_id.to_string();
            let sess_bg = sess_id.to_string();
            let bot_id_bg = bot.id.clone();
            let req_id_bg = req_id.to_string();
            let posture = bot.default_posture;
            ok_resp(
                stdout_lock,
                req_id,
                json!({ "accepted": true, "botId": bot.id, "threadId": format!("bot:{}", bot.id) }),
            );
            tokio::spawn(async move {
                // G177: Serialize interactive turns per tenant bot so rapid user chats never race mid-turn.
                let _turn_guard = turn_lock.lock_owned().await;
                let isolated_engine = pool_bg.engine_for_bot(&bot);
                let _ = roster_bg.append_thread_message(&bot_id_bg, SessionMessage::new(Role::User, prompt.clone()));
                let pre_bb_epoch = engine_bg.blackboard().current_epoch();
                let pre_kanban_rev = engine_bg.bot_dispatcher().current_revision();
                let token = CancellationToken::new();
                let res = isolated_engine
                    .tick(EngineTickInput {
                        prompt,
                        posture: Some(posture),
                        cancel_token: Some(token),
                        ..Default::default()
                    })
                    .await;
                let _ = roster_bg.append_thread_message(
                    &bot_id_bg,
                    SessionMessage::new(Role::Assistant, res.response.clone()),
                );
                let stream_env = engine_bg.bot_dispatcher().stream_guard().seal_event(
                    &bot_id_bg,
                    TenantStreamLane::Interactive,
                    None,
                    "interactive.turn",
                    &res.response,
                );
                emit_seq_event(
                    &out_bg,
                    &seq_bg,
                    json!({
                        "v": 1,
                        "kind": "event",
                        "workspace": ws_bg,
                        "session": sess_bg,
                        "runtime": "heav3ns-micro",
                        "type": "bot.threadUpdated",
                        "payload": {
                            "requestId": req_id_bg,
                            "botId": bot_id_bg,
                            "streamLane": "interactive",
                            "tenantStream": stream_env,
                            "reply": res.response,
                            "outcome": format!("{:?}", res.outcome),
                            "durationMs": res.duration_ms
                        }
                    }),
                );
                // Sync Blackboard, Kanban, and Worker Loop if the direct chat mutated shared orchestration state (`G146`).
                if engine_bg.blackboard().current_epoch() > pre_bb_epoch {
                    let bb_snap = engine_bg.blackboard().snapshot();
                    emit_seq_event(
                        &out_bg,
                        &seq_bg,
                        json!({
                            "v": 1,
                            "kind": "event",
                            "workspace": ws_bg,
                            "session": sess_bg,
                            "runtime": "heav3ns-micro",
                            "type": "blackboard.changed",
                            "payload": bb_snap
                        }),
                    );
                }
                if engine_bg.bot_dispatcher().current_revision() > pre_kanban_rev {
                    wake_bg.notify_one();
                    let ov_active = lock_unpoison(&overlay_bg).human_override_active;
                    let k_snap = engine_bg
                        .bot_dispatcher()
                        .kanban_snapshot(None, 0, 100, ov_active);
                    emit_seq_event(
                        &out_bg,
                        &seq_bg,
                        json!({
                            "v": 1,
                            "kind": "event",
                            "workspace": ws_bg,
                            "session": sess_bg,
                            "runtime": "heav3ns-micro",
                            "type": "kanban.changed",
                            "payload": k_snap
                        }),
                    );
                }
            });
            true
        }
        "kanban.snapshot" => {
            let bot_filter = params.get("botId").and_then(Value::as_str);
            let offset = params.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let limit = params.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
            let snap = dispatcher.kanban_snapshot(
                bot_filter,
                offset,
                limit,
                lock_unpoison(overlay_state).human_override_active,
            );
            ok_resp(stdout_lock, req_id, serde_json::to_value(snap).unwrap_or(json!({})));
            true
        }
        "kanban.move" => {
            let job_id = params
                .get("jobId")
                .or_else(|| params.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let col_raw = params
                .get("column")
                .or_else(|| params.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let Some(col) = BotKanbanColumn::from_slug(col_raw) else {
                err_resp(stdout_lock, req_id, &format!("Invalid kanban column '{col_raw}'"));
                return true;
            };
            match dispatcher.move_kanban_card(job_id, col) {
                Ok(moved) => {
                    worker_wake.notify_one();
                    let snap = dispatcher.kanban_snapshot(
                        None,
                        0,
                        100,
                        lock_unpoison(overlay_state).human_override_active,
                    );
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
                            "payload": snap
                        }),
                    );
                    ok_resp(stdout_lock, req_id, json!({ "moved": moved, "revision": snap.revision }))
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "kanban.locks" => {
            let locks = engine.job_queue().list_locks();
            let gui_holder = locks
                .iter()
                .find(|l| l.resource == BOT_GUI_LOCK_RESOURCE)
                .cloned();
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "locks": locks,
                    "guiLockHolder": gui_holder,
                    "humanOverrideActive": dispatcher.is_human_override_active()
                }),
            );
            true
        }
        "kanban.takeOver" => {
            let reason = params
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("user_studio_take_over");
            match dispatcher.human_take_over_gui(reason) {
                Ok(_) => {
                    lock_unpoison(overlay_state).human_override_active = true;
                    let snap = dispatcher.kanban_snapshot(None, 0, 100, true);
                    emit_seq_event(
                        stdout_lock,
                        event_seq,
                        json!({
                            "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id,
                            "runtime": "heav3ns-micro", "type": "kanban.changed", "payload": snap
                        }),
                    );
                    ok_resp(stdout_lock, req_id, json!({ "takenOver": true, "humanOverrideActive": true }))
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "kanban.resumeGui" => {
            match dispatcher.resume_gui_lane() {
                Ok(resumed) => {
                    lock_unpoison(overlay_state).human_override_active = false;
                    worker_wake.notify_one();
                    let snap = dispatcher.kanban_snapshot(None, 0, 100, false);
                    emit_seq_event(
                        stdout_lock,
                        event_seq,
                        json!({
                            "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id,
                            "runtime": "heav3ns-micro", "type": "kanban.changed", "payload": snap
                        }),
                    );
                    ok_resp(stdout_lock, req_id, json!({ "resumed": resumed, "humanOverrideActive": false }))
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "blackboard.snapshot" => {
            let snap = engine.blackboard().snapshot();
            let locks = engine.job_queue().list_locks();
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "blackboard": snap,
                    "activeLocks": locks,
                    "codeMutationsSinceDocSync": snap.code_mutations_since_doc_sync,
                    "dirtyCodePaths": snap.dirty_code_paths
                }),
            );
            true
        }
        "blackboard.post" => {
            let bot_id = params.get("botId").and_then(Value::as_str).unwrap_or("studio-main");
            let category = params.get("category").and_then(Value::as_str).unwrap_or("architecture");
            let title = params.get("title").and_then(Value::as_str).unwrap_or("");
            let summary = params.get("summary").and_then(Value::as_str).unwrap_or("");
            let files: Vec<String> = params
                .get("files")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            match engine.blackboard().post_contract(bot_id, category, title, summary, files) {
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
                    ok_resp(stdout_lock, req_id, json!({ "contract": contract, "epoch": snap.epoch }))
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "blackboard.claimFiles" | "blackboard.releaseFiles" | "blackboard.markDocsSynced" => {
            let bot_id = params.get("botId").and_then(Value::as_str).unwrap_or("studio-main");
            let action = match method {
                "blackboard.claimFiles" => "claim_files",
                "blackboard.releaseFiles" => "release_files",
                _ => "mark_docs_synced",
            };
            let mut args_map = params.as_object().cloned().unwrap_or_default();
            args_map.insert("action".to_string(), Value::String(action.to_string()));
            let q = engine.job_queue();
            let bb = engine.blackboard();
            match dispatch_bot_coordinate_tool(
                &args_map,
                bot_id,
                engine.workspace_root(),
                &q,
                bb,
                Some(dispatcher),
                Some(engine.autopilot()),
            ) {
                Ok((val, _)) => {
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
                    ok_resp(stdout_lock, req_id, val)
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "project.tasks.list" => {
            let offset = params.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let limit = params.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
            let snap = dispatcher.kanban_snapshot(
                None,
                offset,
                limit,
                lock_unpoison(overlay_state).human_override_active,
            );
            ok_resp(stdout_lock, req_id, kanban_snapshot_to_project_tasks_json(&snap));
            true
        }
        "project.tasks.move" => {
            let id = params.get("id").and_then(Value::as_str).unwrap_or("");
            let status = params.get("status").and_then(Value::as_str).unwrap_or("");
            let col = BotKanbanColumn::from_slug(status).unwrap_or(BotKanbanColumn::Backlog);
            match dispatcher.move_kanban_card(id, col) {
                Ok(updated) => {
                    worker_wake.notify_one();
                    let snap = dispatcher.kanban_snapshot(
                        None,
                        0,
                        100,
                        lock_unpoison(overlay_state).human_override_active,
                    );
                    emit_seq_event(
                        stdout_lock,
                        event_seq,
                        json!({
                            "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id,
                            "runtime": "heav3ns-micro", "type": "kanban.changed", "payload": snap
                        }),
                    );
                    ok_resp(
                        stdout_lock,
                        req_id,
                        json!({ "updated": updated, "revision": snap.revision }),
                    )
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        _ => false,
    }
}
