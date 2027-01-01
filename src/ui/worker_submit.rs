// [LAYER: UI]
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::IProjectRunner;
use crate::domain::pricing_and_taxonomy::CREDENTIAL_REJECTED_UNSENT_CODE;
use crate::domain::types::provider_registry::canonicalize_provider_id;
use crate::domain::types::provider_registry::lookup_provider_descriptor;
use crate::domain::types::runtime::{
    CancellationToken, EngineTickInput, EngineTickOutcome, ExecutionAuthorityLevel,
    ExecutionPosture, UserApprovalChoice,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
pub use crate::ui::provider_rpc::{
    build_sovereign_model_catalog, build_sovereign_model_catalog_with_oauth_state,
    build_sovereign_model_catalog_with_recent, build_sovereign_model_catalog_with_state,
    build_sovereign_model_discovery, handle_provider_credential_rpc,
};
use serde_json::{json, Value};
use std::io::{self};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::ui::worker_handlers::{
    emit_jsonl_line, emit_seq_event, progress_to_walkthrough_activity, WorkerSharedState,
};

fn build_structured_run_failure(
    engine: &AgentEngine,
    result: &crate::domain::types::tick_result::EngineTickResult,
    final_state: &str,
    err_txt: Option<&str>,
) -> Option<Value> {
    if !matches!(final_state, "failed" | "timed_out") {
        return None;
    }
    let cfg = engine.config_snapshot();
    let orch = result.receipt.as_ref().and_then(|r| r.orchestration.as_ref());
    let prov_raw = result
        .receipt
        .as_ref()
        .map(|r| r.provider.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.provider);
    let canon_prov = canonicalize_provider_id(prov_raw);
    let display_prov = lookup_provider_descriptor(&canon_prov)
        .map(|d| d.display_name)
        .unwrap_or(&canon_prov);
    let model = result
        .receipt
        .as_ref()
        .map(|r| r.model.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.model_name);
    let raw_msg = err_txt.unwrap_or(&result.response);
    let low = raw_msg.to_ascii_lowercase();

    let mut category = orch
        .and_then(|o| o.last_error_category.as_deref())
        .unwrap_or("")
        .to_string();
    if category.is_empty() {
        category = if low.contains("spent_balance_or_quota")
            || low.contains("insufficient_quota")
            || low.contains("quota")
            || low.contains("credit")
            || low.contains("402")
            || low.contains("billing")
            || low.contains("spending limit")
        {
            "budget".to_string()
        } else if low.contains("rate_limited") || low.contains("429") || low.contains("rate limit")
        {
            "rate_limit".to_string()
        } else if low.contains("llm_auth_rejected_unsent")
            || low.contains("401")
            || low.contains("unauthorized")
            || low.contains("api key")
        {
            "authentication".to_string()
        } else if low.contains("403") || low.contains("forbidden") || low.contains("model_not_found")
        {
            "authorization".to_string()
        } else if low.contains("context_window") || low.contains("too many tokens") {
            "context_overflow".to_string()
        } else if final_state == "timed_out" || low.contains("timed out") || low.contains("timeout")
        {
            "timeout".to_string()
        } else {
            "provider_error".to_string()
        };
    }

    let (title, remediation, retryable) = match category.as_str() {
        "budget" => (
            format!("Out of Quota on {display_prov}"),
            "Switch to xAI Grok (OAuth), ChatGPT Codex, or local Ollama, or top up billing credits in Settings.",
            false,
        ),
        "rate_limit" => (
            format!("Rate-Limited on {display_prov}"),
            "Wait a moment and retry, or switch to another connected OAuth / local provider.",
            true,
        ),
        "authentication" | "authorization" => (
            format!("Authentication Required for {display_prov}"),
            "Open Settings to sign in with OAuth or update the API key / model.",
            false,
        ),
        "context_overflow" => (
            format!("Context Limit Exceeded on {model}"),
            "Compact history (/compact) or switch to a larger-context model.",
            true,
        ),
        "timeout" => (
            format!("Provider Timeout on {display_prov}"),
            "Check network connectivity or retry the request.",
            true,
        ),
        _ => (
            format!("Run Failed on {display_prov}"),
            "Inspect the error details or switch providers in Settings.",
            true,
        ),
    };

    Some(json!({
        "category": category,
        "code": orch.and_then(|o| o.last_error_code.as_deref()),
        "httpStatus": orch.and_then(|o| o.last_http_status),
        "provider": canon_prov,
        "providerLabel": display_prov,
        "model": model,
        "title": title,
        "message": raw_msg,
        "remediation": remediation,
        "retryable": retryable,
        "failoverAttempted": orch.is_some_and(|o| o.provider_failover_triggered),
        "failedPrimaryProvider": orch.and_then(|o| o.failed_primary_provider.as_deref())
    }))
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_multiplexed_submit(
    engine: Arc<AgentEngine>,
    state: Arc<Mutex<WorkerSharedState>>,
    stdout_lock: Arc<Mutex<io::Stdout>>,
    event_seq: Arc<AtomicI64>,
    req_id: String,
    ws_id: String,
    sess_id: String,
    is_rpc: bool,
    prompt: String,
    posture_override: Option<ExecutionPosture>,
    interactive_approval: bool,
    turn_gate: Arc<tokio::sync::Mutex<()>>,
    repair_ctx: Option<(Arc<dyn IProjectRunner>, String)>,
) {
    let effective_posture = posture_override.unwrap_or_else(|| engine.current_posture());
    let submitted_at_ms = now_ms();
    let seq_start = event_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let run_id = format!("run_{submitted_at_ms}_{seq_start}");
    let token = CancellationToken::new();
    let conv_id = {
        let mut guard = lock_unpoison(&state);
        guard.active_cancels.insert(run_id.clone(), token.clone());
        guard.current_conversation.clone()
    };

    let run_rev = Arc::new(AtomicI64::new(1));
    let mut queued_emitted = false;
    let _turn_guard = match turn_gate.try_lock() {
        Ok(guard) => guard,
        Err(_) => {
            queued_emitted = true;
            let queued_run = json!({
                "id": run_id,
                "requestId": req_id,
                "text": prompt,
                "session": sess_id,
                "conversation": conv_id,
                "posture": effective_posture.slug(),
                "state": "queued",
                "revision": 1,
                "createdAt": submitted_at_ms as f64,
                "submittedAt": submitted_at_ms as f64,
                "dispatchedAt": null,
                "startedAt": null,
                "finishedAt": null,
                "queueMs": null,
                "lastMeaningfulActivityAt": submitted_at_ms as f64,
                "timing": {
                    "submittedAtMs": submitted_at_ms,
                    "dispatchedAtMs": null,
                    "finishedAtMs": null,
                    "queueMs": null,
                    "processingMs": 0,
                    "toolExecMs": 0,
                    "externalWaitMs": 0,
                    "approvalWaitMs": 0,
                    "totalElapsedMs": 0,
                    "lastMeaningfulActivityAtMs": submitted_at_ms
                },
                "activities": [],
                "activitySequence": 0,
                "activityCount": 0
            });
            {
                let mut guard = lock_unpoison(&state);
                guard
                    .session_runs
                    .retain(|r| r.get("id").and_then(|v| v.as_str()) != Some(&run_id));
                guard.session_runs.push(queued_run.clone());
                while guard.session_runs.len() > 64 {
                    guard.session_runs.remove(0);
                }
            }
            if is_rpc {
                emit_jsonl_line(
                    &stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "accepted": true, "run": queued_run } }),
                );
                emit_seq_event(
                    &stdout_lock,
                    &event_seq,
                    json!({ "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id, "runtime": "heav3ns-micro", "type": "run.state", "payload": queued_run }),
                );
            }
            turn_gate.lock().await
        }
    };
    let is_slash_prompt = prompt.trim_start().starts_with('/');
    let before_snap = if is_slash_prompt {
        engine
            .snapshots_list()
            .last()
            .cloned()
            .unwrap_or_else(|| engine.create_snapshot())
    } else {
        engine.create_snapshot()
    };
    let dispatched_at_ms = now_ms();
    let queue_ms = dispatched_at_ms.saturating_sub(submitted_at_ms);
    let now = dispatched_at_ms as f64;
    let initial_rev = if queued_emitted {
        run_rev.fetch_add(1, Ordering::SeqCst) + 1
    } else {
        1
    };
    let mut run_obj = json!({
        "id": run_id,
        "requestId": req_id,
        "text": prompt,
        "session": sess_id,
        "conversation": conv_id,
        "posture": effective_posture.slug(),
        "state": "running",
        "revision": initial_rev,
        "createdAt": submitted_at_ms as f64,
        "submittedAt": submitted_at_ms as f64,
        "dispatchedAt": now,
        "startedAt": now,
        "finishedAt": null,
        "queueMs": queue_ms as f64,
        "lastMeaningfulActivityAt": now,
        "timing": {
            "submittedAtMs": submitted_at_ms,
            "dispatchedAtMs": dispatched_at_ms,
            "finishedAtMs": null,
            "queueMs": queue_ms,
            "processingMs": 0,
            "toolExecMs": 0,
            "externalWaitMs": 0,
            "approvalWaitMs": 0,
            "totalElapsedMs": queue_ms,
            "lastMeaningfulActivityAtMs": dispatched_at_ms
        },
        "checkpointBefore": before_snap.snapshot_id,
        "activities": [],
        "activitySequence": 0,
        "activityCount": 0
    });

    {
        let mut guard = lock_unpoison(&state);
        guard
            .session_runs
            .retain(|r| r.get("id").and_then(|v| v.as_str()) != Some(&run_id));
        guard.session_runs.push(run_obj.clone());
        while guard.session_runs.len() > 64 {
            guard.session_runs.remove(0);
        }
        if let Some(conv) = guard
            .conversations
            .iter_mut()
            .find(|c| c.get("id").and_then(|v| v.as_str()) == Some(&conv_id))
        {
            if let Some(obj) = conv.as_object_mut() {
                obj.entry("createdAt").or_insert_with(|| json!(now));
                obj.insert("updatedAt".to_string(), json!(now));
                let existing_title = obj.get("title").and_then(|v| v.as_str()).unwrap_or("");
                if existing_title.is_empty()
                    || existing_title == "Main Session"
                    || existing_title.starts_with("Session ")
                {
                    let first_line = prompt.lines().next().unwrap_or("").trim();
                    if !first_line.is_empty() {
                        let derived: String = first_line.chars().take(48).collect();
                        obj.insert("title".to_string(), json!(derived));
                    }
                }
            }
        }
    }

    if let Some((ref runner, ref launch_id)) = repair_ctx {
        runner.record_repair(Some(launch_id.as_str()), &conv_id, &run_id, "running");
    }

    if is_rpc {
        if !queued_emitted {
            emit_jsonl_line(
                &stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "accepted": true, "run": run_obj } }),
            );
        }
        emit_seq_event(
            &stdout_lock,
            &event_seq,
            json!({ "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id, "runtime": "heav3ns-micro", "type": "run.state", "payload": run_obj }),
        );
    }

    let mut input = EngineTickInput::new(prompt.clone());
    input.execution_authority = Some(ExecutionAuthorityLevel::Autonomous);
    input.posture = posture_override;
    input.cancel_token = Some(token.clone());
    if !is_slash_prompt {
        input.pre_captured_cas_snapshot = engine.cas_id_for_snapshot(&before_snap.snapshot_id);
    }

    if is_rpc && interactive_approval {
        let st_approve = Arc::clone(&state);
        let out_approve = Arc::clone(&stdout_lock);
        let seq_approve = Arc::clone(&event_seq);
        let rev_approve = Arc::clone(&run_rev);
        let (ws_a, sess_a, run_a) = (ws_id.clone(), sess_id.clone(), run_id.clone());
        let ws_scope = engine.workspace_root().to_string_lossy().to_string();
        let base_run = run_obj.clone();
        let tok_a = token.clone();
        input.approval_callback = Some(Arc::new(
            move |tool_name: &str, summary: &str, risk_reason: &str| {
                let approval_id = format!(
                    "apr_{}_{}",
                    now_ms(),
                    seq_approve.fetch_add(1, Ordering::SeqCst) + 1
                );
                let (tx, rx) = mpsc::channel();
                let waiting_rev = rev_approve.fetch_add(1, Ordering::SeqCst) + 1;
                let mut waiting_run = base_run.clone();
                waiting_run["state"] = json!("awaiting_approval");
                waiting_run["revision"] = json!(waiting_rev);
                waiting_run["approval"] = json!({
                    "id": approval_id,
                    "operation": approval_id,
                    "tool": tool_name,
                    "args": summary,
                    "scope": ws_scope,
                    "reason": risk_reason,
                    "choices": ["allow_once", "allow_session", "deny"]
                });
                {
                    let mut guard = lock_unpoison(&st_approve);
                    guard.pending_approvals.insert(approval_id.clone(), tx);
                    if let Some(existing) = guard
                        .session_runs
                        .iter_mut()
                        .find(|r| r.get("id").and_then(|v| v.as_str()) == Some(&run_a))
                    {
                        *existing = waiting_run.clone();
                    }
                }
                emit_seq_event(
                    &out_approve,
                    &seq_approve,
                    json!({
                        "v": 1,
                        "kind": "event",
                        "workspace": ws_a,
                        "session": sess_a,
                        "runtime": "heav3ns-micro",
                        "type": "approval.requested",
                        "run": run_a,
                        "payload": waiting_run
                    }),
                );
                let deadline = Instant::now() + Duration::from_secs(120);
                let tok_wait = tok_a.clone();
                let wait_decision = move || loop {
                    if tok_wait.is_cancelled() || Instant::now() >= deadline {
                        break UserApprovalChoice::Deny;
                    }
                    match rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(choice) => break choice,
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => break UserApprovalChoice::Deny,
                    }
                };
                #[cfg(feature = "runtime-mt")]
                let decision = if tokio::runtime::Handle::try_current()
                    .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
                {
                    tokio::task::block_in_place(wait_decision)
                } else {
                    std::thread::spawn(wait_decision)
                        .join()
                        .unwrap_or(UserApprovalChoice::Deny)
                };
                #[cfg(not(feature = "runtime-mt"))]
                let decision = std::thread::spawn(wait_decision)
                    .join()
                    .unwrap_or(UserApprovalChoice::Deny);
                let resumed_rev = rev_approve.fetch_add(1, Ordering::SeqCst) + 1;
                let mut resumed_run = waiting_run;
                resumed_run["state"] = json!("running");
                resumed_run["revision"] = json!(resumed_rev);
                resumed_run["approval"]["decision"] =
                    json!(format!("{decision:?}").to_ascii_lowercase());
                {
                    let mut guard = lock_unpoison(&st_approve);
                    guard.pending_approvals.remove(&approval_id);
                    if let Some(existing) = guard
                        .session_runs
                        .iter_mut()
                        .find(|r| r.get("id").and_then(|v| v.as_str()) == Some(&run_a))
                    {
                        *existing = resumed_run.clone();
                    }
                }
                emit_seq_event(
                    &out_approve,
                    &seq_approve,
                    json!({
                        "v": 1,
                        "kind": "event",
                        "workspace": ws_a,
                        "session": sess_a,
                        "runtime": "heav3ns-micro",
                        "type": "approval.resolved",
                        "run": run_a,
                        "payload": resumed_run
                    }),
                );
                decision
            },
        ));
    }

    let live_acts = Arc::new(Mutex::new(Vec::<Value>::new()));
    let live_acts_cb = Arc::clone(&live_acts);
    let seq_cb = Arc::clone(&event_seq);
    let out_prog = Arc::clone(&stdout_lock);
    let (req_id_prog, ws_p, sess_p, run_p) = (
        req_id.clone(),
        ws_id.clone(),
        sess_id.clone(),
        run_id.clone(),
    );
    input.on_progress = Some(Arc::new(move |ev| {
        let act = progress_to_walkthrough_activity(&ev);
        {
            let mut guard = lock_unpoison(&live_acts_cb);
            if let Some(existing) = guard
                .iter_mut()
                .find(|a| a.get("activityId") == act.get("activityId"))
            {
                *existing = act.clone();
            } else if guard.len() < 120 {
                guard.push(act.clone());
            }
        }
        if is_rpc {
            emit_seq_event(
                &out_prog,
                &seq_cb,
                json!({ "v": 1, "kind": "event", "workspace": ws_p, "session": sess_p, "runtime": "heav3ns-micro", "type": "activity", "run": run_p, "payload": act }),
            );
        } else {
            emit_jsonl_line(
                &out_prog,
                &json!({ "v": 1, "id": req_id_prog, "type": "progress", "event": ev }),
            );
        }
    }));

    let result = engine.tick(input).await;
    let after_snap = if result.is_slash_command
        || (result.outcome == EngineTickOutcome::Failed && result.receipt.is_none())
    {
        before_snap.clone()
    } else {
        engine.create_snapshot_with_cas(
            result
                .receipt
                .as_ref()
                .and_then(|r| r.snapshot_after.clone()),
        )
    };
    let finish_ms = now_ms();
    let finish_now = finish_ms as f64;
    let unsent_auth = result.outcome == EngineTickOutcome::Failed
        && result.response.contains(CREDENTIAL_REJECTED_UNSENT_CODE);
    let (final_state, resp_txt, err_txt) = match result.outcome {
        EngineTickOutcome::Completed => ("completed", Some(result.response.clone()), None),
        EngineTickOutcome::Deferred => ("awaiting_approval", Some(result.response.clone()), None),
        EngineTickOutcome::Cancelled => (
            "cancelled",
            None,
            Some("Execution was cancelled".to_string()),
        ),
        EngineTickOutcome::Failed => ("failed", None, Some(result.response.clone())),
    };

    let acts = lock_unpoison(&live_acts).clone();
    let max_act_seq = acts
        .iter()
        .filter_map(|a| a.get("sequence").and_then(|v| v.as_i64()))
        .max()
        .unwrap_or(0);
    let last_activity_ms = acts
        .iter()
        .filter_map(|a| a.get("timestamp").and_then(|v| v.as_f64()))
        .map(|ts| ts as u64)
        .max()
        .unwrap_or(finish_ms);
    let (processing_ms, tool_exec_ms, external_wait_ms, approval_wait_ms) = result
        .receipt
        .as_ref()
        .and_then(|r| r.orchestration.as_ref())
        .map(|o| {
            let disp = o.dispatch_ms.unwrap_or(0);
            let proc_ms = o
                .orchestration_ms
                .unwrap_or_else(|| disp.saturating_add(o.cas_ms));
            (proc_ms, o.tool_exec_ms, o.llm_wait_ms, o.approval_wait_ms)
        })
        .unwrap_or((0, 0, 0, 0));
    let total_elapsed_ms = finish_ms.saturating_sub(submitted_at_ms);
    let final_rev = run_rev.fetch_add(1, Ordering::SeqCst) + 1;
    run_obj["state"] = json!(final_state);
    run_obj["revision"] = json!(final_rev);
    run_obj["finishedAt"] = json!(finish_now);
    run_obj["lastMeaningfulActivityAt"] = json!(last_activity_ms as f64);
    run_obj["timing"] = json!({
        "submittedAtMs": submitted_at_ms,
        "dispatchedAtMs": dispatched_at_ms,
        "finishedAtMs": finish_ms,
        "queueMs": queue_ms,
        "processingMs": processing_ms,
        "toolExecMs": tool_exec_ms,
        "externalWaitMs": external_wait_ms,
        "approvalWaitMs": approval_wait_ms,
        "totalElapsedMs": total_elapsed_ms,
        "lastMeaningfulActivityAtMs": last_activity_ms
    });
    run_obj["checkpointAfter"] = json!(after_snap.snapshot_id);
    run_obj["activities"] = json!(acts);
    run_obj["activitySequence"] = json!(max_act_seq);
    run_obj["activityCount"] = json!(acts.len());
    run_obj["unsentAuthRejected"] = json!(unsent_auth);
    if final_state == "awaiting_approval" && !run_obj.get("approval").is_some_and(Value::is_object)
    {
        run_obj["approval"] = json!({
            "operation": format!("defer_{run_id}"),
            "tool": "approval_gate",
            "args": prompt,
            "scope": engine.workspace_root().to_string_lossy().to_string(),
            "reason": result.response.clone()
        });
    }
    if let Some(ref rec) = result.receipt {
        run_obj["receipt"] = serde_json::to_value(rec).unwrap_or(Value::Null);
    }
    if let Some(r) = resp_txt {
        run_obj["response"] = json!(r);
    }
    if let Some(ref e) = err_txt {
        run_obj["error"] = json!(e);
    }
    if let Some(failure_val) = build_structured_run_failure(&engine, &result, final_state, err_txt.as_deref()) {
        run_obj["failure"] = failure_val;
    }

    let changed_catalog = {
        let mut guard = lock_unpoison(&state);
        guard.active_cancels.remove(&run_id);
        let mut cat_ev = None;
        let snap = engine.config_snapshot();
        let next_prov = canonicalize_provider_id(&snap.provider);
        let next_reas = snap
            .reasoning_effort
            .clone()
            .unwrap_or_else(|| "default".to_string());
        let route_changed = (!next_prov.is_empty()
            && next_prov != "scripted"
            && next_prov != guard.active_provider)
            || (!snap.model_name.is_empty() && snap.model_name != guard.active_model)
            || (result.is_slash_command && next_reas != guard.active_reasoning);
        if route_changed {
                if !next_prov.is_empty() && next_prov != "scripted" {
                    guard.active_provider = next_prov;
                }
                if !snap.model_name.is_empty() {
                    guard.active_model = snap.model_name;
                }
                guard.active_reasoning = next_reas;
                let p_copy = guard.active_provider.clone();
                let m_copy = guard.active_model.clone();
                let r_copy = guard.active_reasoning.clone();
                guard.record_recent(&p_copy, &m_copy, &r_copy);
                guard.model_revision += 1;
                let has_codex_oauth = AgentEngine::default_account_store().has_active_account();
                let has_xai_oauth = AgentEngine::default_xai_account_store().has_active_account();
                cat_ev = Some(build_sovereign_model_catalog_with_oauth_state(
                    &guard.active_provider,
                    &guard.active_model,
                    &guard.active_reasoning,
                    guard.model_revision,
                    &[],
                    &guard.recent_selections,
                    &guard.provider_keys,
                    has_codex_oauth,
                    has_xai_oauth,
                ));
            }
        if let Some(existing) = guard
            .session_runs
            .iter_mut()
            .find(|r| r.get("id").and_then(|v| v.as_str()) == Some(&run_id))
        {
            *existing = run_obj.clone();
        } else {
            guard.session_runs.push(run_obj.clone());
        }
        while guard.session_runs.len() > 64 {
            guard.session_runs.remove(0);
        }
        cat_ev
    };

    if let Some((ref runner, ref launch_id)) = repair_ctx {
        runner.record_repair(Some(launch_id.as_str()), &conv_id, &run_id, final_state);
    }

    if is_rpc {
        if let Some(cat_payload) = changed_catalog {
            emit_seq_event(
                &stdout_lock,
                &event_seq,
                json!({ "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id, "runtime": "heav3ns-micro", "type": "models.changed", "payload": cat_payload }),
            );
        }
        emit_seq_event(
            &stdout_lock,
            &event_seq,
            json!({ "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id, "runtime": "heav3ns-micro", "type": "run.state", "payload": run_obj }),
        );
    } else {
        emit_jsonl_line(
            &stdout_lock,
            &json!({ "v": 1, "id": req_id, "type": "result", "result": result }),
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::types::progress::{
        EngineProgressEvent, EngineProgressMetadata, EngineProgressPhase, EngineProgressStatus,
    };
    use crate::ui::worker_handlers::progress_to_walkthrough_activity;

    #[test]
    fn test_progress_activity_distinguishes_inspecting_verifying_writing_and_connecting() {
        let make = |phase, item_type: &str, msg: &str| {
            progress_to_walkthrough_activity(&EngineProgressEvent {
                activity_id: format!("act-{item_type}"),
                phase,
                status: EngineProgressStatus::InProgress,
                message: msg.to_string(),
                detail: None,
                timestamp: 10_000,
                elapsed_ms: Some(12),
                sequence: 1,
                metadata: Some(EngineProgressMetadata {
                    item_type: Some(item_type.to_string()),
                    ..Default::default()
                }),
            })
        };

        let read_act = make(EngineProgressPhase::Tool, "read_file", "read_file src/lib.rs");
        assert_eq!(read_act["phase"], "inspecting");
        assert_eq!(read_act["metadata"]["operation"], "read");

        let verify_act = make(EngineProgressPhase::Tool, "workspace_check", "workspace_check");
        assert_eq!(verify_act["phase"], "verifying");
        assert_eq!(verify_act["metadata"]["operation"], "verify");

        let write_act = make(EngineProgressPhase::Tool, "edit_file", "edit_file src/lib.rs");
        assert_eq!(write_act["phase"], "writing");
        assert_eq!(write_act["metadata"]["operation"], "write");

        let conn_act = make(EngineProgressPhase::Connecting, "provider", "Requesting completion");
        assert_eq!(conn_act["phase"], "connecting");
    }
}
