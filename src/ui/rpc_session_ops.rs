// [LAYER: UI]
//! Task lifecycle, history, conversation, activity, and checkpoint JSON-RPC handlers
//! extracted from [`stdio_worker`](crate::ui::stdio_worker) for Tier-1 module sovereignty.

use crate::core::capability_adapter::CapabilityIsolationAdapter;
use crate::core::engine::AgentEngine;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::ui::rpc_dispatch::sha256_hex;
use crate::ui::rpc_lanes::{
    spawn_checkpoint_preview_on_lane, spawn_checkpoint_restore_on_lane,
};
use crate::ui::worker_handlers::{
    emit_jsonl_line, resolve_worker_run, switch_worker_conversation, WorkerSharedState,
};
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::task::JoinHandle;

/// Shared references passed into session/history/checkpoint RPC dispatch.
pub(crate) struct SessionOpsCtx<'a> {
    pub req_id: &'a str,
    pub sess_id: &'a str,
    pub is_rpc: bool,
    pub engine: &'a Arc<AgentEngine>,
    pub state: &'a Arc<Mutex<WorkerSharedState>>,
    pub stdout_lock: &'a Arc<Mutex<io::Stdout>>,
    pub pending_submits: &'a Arc<AtomicUsize>,
    pub legacy_turn_gate: &'a Arc<tokio::sync::Mutex<()>>,
    pub capability_adapter: &'a Arc<CapabilityIsolationAdapter>,
    pub spawned_turns: &'a mut Vec<JoinHandle<()>>,
}

/// Dispatches `task.*` (non-submit), `history.*`, `conversation.*`, `activity.*`, and
/// `checkpoint.*` JSON-RPC methods. Returns `true` if `method` was handled.
pub(crate) fn dispatch_session_ops_rpc(
    method: &str,
    params: &Value,
    ctx: &mut SessionOpsCtx<'_>,
) -> bool {
    match method {
        "task.cancel" | "task.cancelAll" => {
            let target_run = params
                .get("run")
                .or_else(|| params.get("id"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let guard = lock_unpoison(ctx.state);
            if method == "task.cancel" {
                if let Some(id) = target_run {
                    if let Some(tok) = guard.active_cancels.get(id) {
                        tok.cancel();
                    }
                } else {
                    for tok in guard.active_cancels.values() {
                        tok.cancel();
                    }
                }
            } else {
                for tok in guard.active_cancels.values() {
                    tok.cancel();
                }
            }
            if ctx.is_rpc {
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "requested": true } }),
                );
            } else {
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "id": ctx.req_id, "type": "result", "cancelled": true }),
                );
            }
            true
        }
        "task.edit" => {
            let edit_id = params
                .get("run")
                .or_else(|| params.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let mut st = lock_unpoison(ctx.state);
            if let Some(r) = st
                .session_runs
                .iter_mut()
                .find(|r| r.get("id").and_then(|s| s.as_str()) == Some(edit_id))
            {
                if let Some(nt) = params.get("text").and_then(|v| v.as_str()) {
                    r["text"] = json!(nt);
                }
                let rev = r.get("revision").and_then(|v| v.as_i64()).unwrap_or(1) + 1;
                r["revision"] = json!(rev);
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "updated": true, "run": r } }),
                );
            } else {
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "updated": false } }),
                );
            }
            true
        }
        "task.remove" => {
            let rm_id = params
                .get("run")
                .or_else(|| params.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let mut st = lock_unpoison(ctx.state);
            let before = st.session_runs.len();
            st.session_runs
                .retain(|r| r.get("id").and_then(|s| s.as_str()) != Some(rm_id));
            emit_jsonl_line(
                ctx.stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "removed": st.session_runs.len() < before } }),
            );
            true
        }
        "task.lookup" => {
            let lookup_id = params
                .get("id")
                .or_else(|| params.get("request"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let st = lock_unpoison(ctx.state);
            let found_run = st.session_runs.iter().find(|r| {
                r.get("id").and_then(|s| s.as_str()) == Some(lookup_id)
                    || r.get("requestId").and_then(|s| s.as_str()) == Some(lookup_id)
            });
            if let Some(r) = found_run {
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "found": true, "run": r } }),
                );
            } else {
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "found": false } }),
                );
            }
            true
        }
        "task.defer" | "task.deferStatus" | "task.resume" => {
            let deferred = method == "task.defer"
                && params
                    .get("enabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
            emit_jsonl_line(
                ctx.stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "enabled": true, "deferred": deferred, "queued": 0 } }),
            );
            true
        }
        "history.list" => {
            let runs = lock_unpoison(ctx.state).session_runs.clone();
            emit_jsonl_line(
                ctx.stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "runs": runs } }),
            );
            true
        }
        "history.read" => {
            let h_id = params
                .get("id")
                .or_else(|| params.get("run"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let st = lock_unpoison(ctx.state);
            if let Some(r) = resolve_worker_run(&st.session_runs, h_id) {
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "run": r, "outputAvailable": true } }),
                );
            } else {
                let fallback = json!({
                    "id": if h_id.is_empty() { "run_0" } else { h_id },
                    "text": "",
                    "session": ctx.sess_id,
                    "state": "completed",
                    "createdAt": now_ms() as f64
                });
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "run": fallback, "outputAvailable": false } }),
                );
            }
            true
        }
        "conversation.list" => {
            let convs = lock_unpoison(ctx.state).conversations.clone();
            emit_jsonl_line(
                ctx.stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "conversations": convs } }),
            );
            true
        }
        "conversation.select" | "conversation.create" => {
            if ctx.pending_submits.load(Ordering::SeqCst) > 0
                || ctx.legacy_turn_gate.try_lock().is_err()
            {
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "error": { "code": "TURN_IN_PROGRESS", "message": "Cannot switch conversations while a turn is active." } }),
                );
                return true;
            }
            let cid = params
                .get("id")
                .or_else(|| params.get("conversation"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("conv-{}", now_ms()));
            let title = params
                .get("title")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from);
            let mut st = lock_unpoison(ctx.state);
            if !st
                .conversations
                .iter()
                .any(|c| c.get("id").and_then(|v| v.as_str()) == Some(&cid))
            {
                let t = title.unwrap_or_else(|| format!("Session {}", st.conversations.len() + 1));
                let now = now_ms() as f64;
                st.conversations.push(json!({
                    "id": cid,
                    "title": t,
                    "createdAt": now,
                    "updatedAt": now
                }));
            }
            switch_worker_conversation(&mut st, ctx.engine, &cid);
            emit_jsonl_line(
                ctx.stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "id": st.current_conversation, "conversation": st.current_conversation } }),
            );
            true
        }
        "conversation.delete" => {
            if ctx.pending_submits.load(Ordering::SeqCst) > 0
                || ctx.legacy_turn_gate.try_lock().is_err()
            {
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "error": { "code": "TURN_IN_PROGRESS", "message": "Cannot delete conversations while a turn is active." } }),
                );
                return true;
            }
            let del_opt = params
                .get("id")
                .or_else(|| params.get("conversation"))
                .and_then(|v| v.as_str())
                .map(String::from);
            let mut st = lock_unpoison(ctx.state);
            if let Some(ref del_id) = del_opt {
                st.conversations
                    .retain(|c| c.get("id").and_then(|v| v.as_str()) != Some(del_id.as_str()));
                st.conversation_messages.remove(del_id);
                st.conversation_cache_keys.remove(del_id);
            }
            if st.conversations.is_empty() {
                let now = now_ms() as f64;
                st.conversations.push(json!({
                    "id": "default-conv",
                    "title": "Main Session",
                    "createdAt": now,
                    "updatedAt": now
                }));
            }
            let next_conv = st.conversations[0]
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("default-conv")
                .to_string();
            if del_opt.as_deref() == Some(st.current_conversation.as_str())
                && next_conv == st.current_conversation
            {
                st.current_conversation.clear();
            }
            switch_worker_conversation(&mut st, ctx.engine, &next_conv);
            emit_jsonl_line(
                ctx.stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "id": st.current_conversation, "conversation": st.current_conversation } }),
            );
            true
        }
        "activity.list" => {
            let run_arg = params.get("run").and_then(|v| v.as_str()).unwrap_or("");
            let st = lock_unpoison(ctx.state);
            if let Some(r) = st
                .session_runs
                .iter()
                .find(|r| r.get("id").and_then(|s| s.as_str()) == Some(run_arg))
            {
                let acts = r.get("activities").cloned().unwrap_or_else(|| json!([]));
                let a_seq = r
                    .get("activitySequence")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let a_cnt = r.get("activityCount").and_then(|v| v.as_i64()).unwrap_or(0);
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "run": run_arg, "activities": acts, "activitySequence": a_seq, "activityCount": a_cnt } }),
                );
            } else {
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "run": run_arg, "activities": [], "activitySequence": 0, "activityCount": 0 } }),
                );
            }
            true
        }
        "checkpoint.list" => {
            let snaps = ctx.engine.snapshots_list();
            let flagged = lock_unpoison(ctx.state).flagged_checkpoints.clone();
            let cps: Vec<Value> = snaps
                .iter()
                .rev()
                .enumerate()
                .map(|(i, s)| {
                    json!({
                        "id": s.snapshot_id,
                        "label": format!("Checkpoint #{} (Frame {})", snaps.len() - i, s.frame_index),
                        "moment": if i % 2 == 0 { "after" } else { "before" },
                        "createdAt": s.timestamp as f64,
                        "files": s.staged_files.len(),
                        "commit": sha256_hex(&s.snapshot_id),
                        "flagged": flagged.contains(&s.snapshot_id)
                    })
                })
                .collect();
            emit_jsonl_line(
                ctx.stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "checkpoints": cps, "offset": 0, "total": cps.len(), "more": false } }),
            );
            true
        }
        "checkpoint.preview" => {
            let cid = params
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("cp-0")
                .to_string();
            spawn_checkpoint_preview_on_lane(
                cid,
                ctx.req_id.to_string(),
                ctx.engine,
                ctx.stdout_lock,
                ctx.capability_adapter,
                ctx.spawned_turns,
            );
            true
        }
        "checkpoint.restore" => {
            if ctx.pending_submits.load(Ordering::SeqCst) > 0
                || ctx.legacy_turn_gate.try_lock().is_err()
            {
                emit_jsonl_line(
                    ctx.stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "error": { "code": "TURN_IN_PROGRESS", "message": "Cannot restore checkpoint while a turn is active." } }),
                );
                return true;
            }
            let cid = params
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            spawn_checkpoint_restore_on_lane(
                cid,
                ctx.req_id.to_string(),
                ctx.engine,
                ctx.state,
                ctx.stdout_lock,
                ctx.capability_adapter,
                ctx.spawned_turns,
            );
            true
        }
        "checkpoint.flag" => {
            let flagged = params
                .get("flagged")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            if let Some(cid) = params.get("id").and_then(|v| v.as_str()) {
                let mut st = lock_unpoison(ctx.state);
                if flagged {
                    st.flagged_checkpoints.insert(cid.to_string());
                } else {
                    st.flagged_checkpoints.remove(cid);
                }
            }
            emit_jsonl_line(
                ctx.stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": ctx.req_id, "result": { "flagged": flagged } }),
            );
            true
        }
        _ => false,
    }
}
