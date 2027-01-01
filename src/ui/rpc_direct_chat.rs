// [LAYER: UI]
//! JSON-RPC dispatch for touchless multi-session Direct Chat (`direct.*`):
//! - Zero folder setup, zero git exposure, auto-titled sessions stored invisibly in `<runtime_dir>`.
//! - Shared user-visible deliverables folder (`~/Desktop/MAJO/Direct Chat/` or `~/MAJO/Direct Chat/`).
//! - Powered by MAJO Direct Chat with all 33/33 single-agent native internal tools (`computer_use`,
//!   `browser_use`, `vision_inspect`, `spatial_interact`, workspace skills/code/audit) and hard-banned
//!   orchestration/swarming (`bot_coordinate`, `queue_control`, `engage_swarm`).

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::runtime::{CancellationToken, EngineTickInput, ExecutionPosture};
use crate::domain::types::studio_project_types::direct_conversational_majo_profile_for_session;
use crate::plumbing::project_classifier::derive_project_title;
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

fn emit_direct_event(
    out: &Arc<Mutex<io::Stdout>>,
    seq: &Arc<AtomicI64>,
    ws_id: &str,
    sess_id: &str,
    event_type: &str,
    payload: Value,
) {
    emit_seq_event(
        out,
        seq,
        json!({
            "v": 1,
            "kind": "event",
            "workspace": ws_id,
            "session": sess_id,
            "runtime": "heav3ns-micro",
            "type": event_type,
            "payload": payload
        }),
    );
}

/// Shared references passed into `direct.*` JSON-RPC dispatch.
pub(crate) struct DirectChatRpcCtx<'a> {
    pub req_id: &'a str,
    pub ws_id: &'a str,
    pub sess_id: &'a str,
    pub engine: &'a Arc<AgentEngine>,
    pub bot_pool: &'a Arc<BotRuntimePool>,
    pub stdout_lock: &'a Arc<Mutex<io::Stdout>>,
    pub event_seq: &'a Arc<AtomicI64>,
}

/// Dispatches `direct.*` JSON-RPC methods. Returns `true` if handled.
pub(crate) fn dispatch_direct_chat_rpc(
    method: &str,
    params: &Value,
    ctx: &DirectChatRpcCtx<'_>,
) -> bool {
    let store = ctx.engine.studio_projects();
    let roster = ctx.engine.bot_roster();

    match method {
        "direct.list" => {
            let sessions = store.list_direct_sessions();
            let workspace_path = store.direct_chat_workspace_dir();
            let (file_count, recent_files) = store.visible_deliverables_summary(&workspace_path, 12);
            let (deliverables_root, location_label) = store.deliverables_root_info();
            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({
                    "sessions": sessions,
                    "workspacePath": workspace_path,
                    "fileCount": file_count,
                    "recentFiles": recent_files,
                    "deliverablesRoot": deliverables_root,
                    "locationLabel": location_label
                }),
            );
            true
        }
        "direct.create" => {
            let raw_title = params
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("New Chat");
            match store.create_direct_session(raw_title) {
                Ok(session) => {
                    emit_direct_event(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        "direct.updated",
                        json!({ "session": session, "created": true }),
                    );
                    ok_resp(ctx.stdout_lock, ctx.req_id, json!({ "session": session }));
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "direct.thread" => {
            let session_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let Some(session) = store.get_direct_session(session_id) else {
                err_resp(
                    ctx.stdout_lock,
                    ctx.req_id,
                    &format!("DIRECT_SESSION_NOT_FOUND: '{session_id}'"),
                );
                return true;
            };
            let messages = roster.load_thread(&session.thread_key);
            let (file_count, recent_files) =
                store.visible_deliverables_summary(&session.workspace_path, 12);
            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({
                    "session": session,
                    "threadKey": session.thread_key,
                    "fileCount": file_count,
                    "recentFiles": recent_files,
                    "messages": messages
                }),
            );
            true
        }
        "direct.rename" => {
            let session_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let title = params
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            match store.rename_direct_session(session_id, title) {
                Ok(updated) => {
                    emit_direct_event(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        "direct.updated",
                        json!({ "session": updated, "created": false }),
                    );
                    ok_resp(ctx.stdout_lock, ctx.req_id, json!({ "session": updated }));
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "direct.archive" => {
            let session_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            match store.archive_direct_session(session_id) {
                Ok(archived) => {
                    ctx.bot_pool.invalidate(&format!("direct-{session_id}"));
                    emit_direct_event(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        "direct.archived",
                        json!({ "sessionId": session_id, "archived": archived }),
                    );
                    ok_resp(
                        ctx.stdout_lock,
                        ctx.req_id,
                        json!({ "sessionId": session_id, "archived": archived }),
                    );
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "direct.chat" => {
            let prompt = params
                .get("prompt")
                .or_else(|| params.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if prompt.is_empty() {
                err_resp(ctx.stdout_lock, ctx.req_id, "direct.chat requires non-empty 'prompt'");
                return true;
            }
            let requested_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let (session, emit_updated, was_created) = if let Some(sid) = requested_id {
                match store.get_direct_session(sid) {
                    Some(existing) if !existing.archived => {
                        if existing.title.eq_ignore_ascii_case("New Chat") {
                            let derived = derive_project_title(&prompt);
                            let mut titled = existing;
                            titled.title = derived;
                            let saved = store.update_direct_session(titled.clone()).unwrap_or(titled);
                            (saved, true, false)
                        } else {
                            (existing, false, false)
                        }
                    }
                    Some(_) => {
                        err_resp(
                            ctx.stdout_lock,
                            ctx.req_id,
                            "DIRECT_SESSION_ARCHIVED: Cannot send messages to an archived chat.",
                        );
                        return true;
                    }
                    None => {
                        err_resp(
                            ctx.stdout_lock,
                            ctx.req_id,
                            &format!("DIRECT_SESSION_NOT_FOUND: '{sid}'"),
                        );
                        return true;
                    }
                }
            } else {
                let title = derive_project_title(&prompt);
                match store.create_direct_session(&title) {
                    Ok(created) => (created, true, true),
                    Err(msg) => {
                        err_resp(ctx.stdout_lock, ctx.req_id, &msg);
                        return true;
                    }
                }
            };

            let Some(base_ceo) = roster.get_bot("ceo-parent") else {
                err_resp(ctx.stdout_lock, ctx.req_id, "Default MAJO profile unavailable");
                return true;
            };

            let (turn_lock, turn_permit) = match ctx.bot_pool.try_admit_interactive_turn(&session.thread_key) {
                Ok(admitted) => admitted,
                Err(msg) => {
                    err_resp(ctx.stdout_lock, ctx.req_id, &msg);
                    return true;
                }
            };
            if emit_updated {
                emit_direct_event(
                    ctx.stdout_lock,
                    ctx.event_seq,
                    ctx.ws_id,
                    ctx.sess_id,
                    "direct.updated",
                    json!({ "session": session, "created": was_created }),
                );
            }
            let pool_bg = Arc::clone(ctx.bot_pool);
            let out_bg = Arc::clone(ctx.stdout_lock);
            let seq_bg = Arc::clone(ctx.event_seq);
            let engine_bg = Arc::clone(ctx.engine);
            let ws_bg = ctx.ws_id.to_string();
            let sess_bg = ctx.sess_id.to_string();
            let req_id_bg = ctx.req_id.to_string();
            let session_bg = session.clone();

            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({ "accepted": true, "session": session }),
            );

            tokio::spawn(async move {
                let _permit = turn_permit;
                let _turn_guard = turn_lock.lock_owned().await;
                let direct_ws = engine_bg.studio_projects().direct_chat_workspace_dir();
                let profile = direct_conversational_majo_profile_for_session(
                    &base_ceo,
                    &session_bg.thread_key,
                    &direct_ws,
                );
                // Warm fingerprint-checked engine reuse: preserves KV-cache prefix, compaction
                // checkpoints, FileReadTracker, and MemoryStore across turns while auto-reforking
                // cleanly if workspace/profile/model changed (always BEFORE appending current turn).
                let isolated_engine = pool_bg.engine_for_bot(&profile);
                let _ = engine_bg.bot_roster().append_thread_message(
                    &session_bg.thread_key,
                    SessionMessage::new(Role::User, prompt.clone()),
                );
                let token = CancellationToken::new();
                let res = isolated_engine
                    .tick(EngineTickInput {
                        prompt,
                        posture: Some(ExecutionPosture::AutoReview),
                        cancel_token: Some(token),
                        ..Default::default()
                    })
                    .await;
                if !res.response.trim().is_empty() {
                    let _ = engine_bg.bot_roster().append_thread_message(
                        &session_bg.thread_key,
                        SessionMessage::new(Role::Assistant, res.response.clone()),
                    );
                }
                // Re-fetch latest record so concurrent renames/archives are NEVER clobbered by stale `session_bg`!
                if let Some(mut latest) = engine_bg.studio_projects().get_direct_session(&session_bg.id) {
                    latest.workspace_path = direct_ws.clone();
                    if let Ok(saved) = engine_bg.studio_projects().update_direct_session(latest) {
                        emit_direct_event(
                            &out_bg,
                            &seq_bg,
                            &ws_bg,
                            &sess_bg,
                            "direct.updated",
                            json!({ "session": saved, "created": false }),
                        );
                    }
                }
                let (file_count, recent_files) = engine_bg
                    .studio_projects()
                    .visible_deliverables_summary(&direct_ws, 12);
                let receipt_summary = res.receipt.as_ref().map(|rc| json!({
                    "turnId": rc.turn_id, "filesChanged": rc.file_changes.len(), "prefixStatus": rc.prefix_status, "verified": true
                }));
                emit_direct_event(
                    &out_bg,
                    &seq_bg,
                    &ws_bg,
                    &sess_bg,
                    "direct.threadUpdated",
                    json!({
                        "requestId": req_id_bg,
                        "sessionId": session_bg.id,
                        "reply": res.response,
                        "outcome": format!("{:?}", res.outcome),
                        "durationMs": res.duration_ms,
                        "fileCount": file_count,
                        "recentFiles": recent_files,
                        "receiptSummary": receipt_summary
                    }),
                );
            });
            true
        }
        _ => false,
    }
}
