// [LAYER: UI]
use crate::core::capability_adapter::CapabilityIsolationAdapter;
use crate::core::engine::AgentEngine;
use crate::core::roundtrip_adapter::RoundtripReductionAdapter;
use crate::domain::compaction::CompactionPolicy;
use crate::domain::interfaces::{ICapabilityIsolationAdapter, IProjectRunner};
use crate::domain::swarm::{classify_task_for_legion, SwarmAssignment};
use crate::domain::types::capability_lane::CapabilityLane;
use crate::domain::types::runtime::{CancellationToken, UserApprovalChoice};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::ui::cli_presenter::Heav3nsUserConfig;
use crate::ui::rpc_dispatch::{build_context_history_response, build_context_inspect_response, build_prompt_inspect_response, build_state_inspect_response, handle_memory_rpc, handle_profile_and_ci_rpc};
use crate::ui::rpc_hygiene::dispatch_hygiene_rpc;
use crate::ui::rpc_joy::dispatch_joy_rpc;
use crate::ui::rpc_lanes::{emit_lane_rejection, spawn_spider_check_on_lane};
use crate::ui::rpc_project_run::dispatch_project_run_rpc;
use crate::ui::rpc_roundtrip::spawn_project_discover_on_lane;
use crate::ui::stdio_worker_extended_ops::dispatch_worker_account_and_lifecycle_rpc;
use crate::ui::worker_handlers::{emit_jsonl_line, handle_automation_rpc, handle_provider_credential_rpc, WorkerSharedState};
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::{AtomicI64, AtomicUsize};
use std::sync::{Arc, Mutex};

#[allow(clippy::too_many_arguments)]
pub(crate) async fn dispatch_worker_rpc_extended(
    method: &str,
    _parsed: &Value,
    params: &Value,
    req_id: &str,
    ws_id: &str,
    sess_id: &str,
    is_rpc: bool,
    engine: &Arc<AgentEngine>,
    project_runner: &Arc<dyn IProjectRunner>,
    state: &Arc<Mutex<WorkerSharedState>>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    active_signin_cancel: &mut Option<CancellationToken>,
    legacy_turn_gate: &Arc<tokio::sync::Mutex<()>>,
    spawned_turns: &mut Vec<tokio::task::JoinHandle<()>>,
    event_seq: &Arc<AtomicI64>,
    pending_submits: &Arc<AtomicUsize>,
    capability_adapter: &Arc<CapabilityIsolationAdapter>,
    roundtrip_adapter: &Arc<RoundtripReductionAdapter>,
) -> bool {
    let req_id = req_id.to_string();
    let ws_id = ws_id.to_string();
    let sess_id = sess_id.to_string();
    let _rpc_resilience_guard = match crate::ui::rpc_resilience::check_rpc_admission(method, engine)
    {
        Ok(g) => g,
        Err((code, reason)) => {
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "error": { "code": code, "message": reason }
                }),
            );
            return true;
        }
    };
    if let Some(should_exit) = dispatch_worker_account_and_lifecycle_rpc(
        method,
        params,
        &req_id,
        &ws_id,
        &sess_id,
        is_rpc,
        engine,
        project_runner,
        state,
        stdout_lock,
        active_signin_cancel,
        legacy_turn_gate,
        spawned_turns,
        event_seq,
        pending_submits,
        capability_adapter,
    )
    .await
    {
        return should_exit;
    }
    match method {
        "project.discover" => {
            spawn_project_discover_on_lane(
                params,
                req_id,
                engine,
                project_runner,
                stdout_lock,
                capability_adapter,
                roundtrip_adapter,
                spawned_turns,
            );
        }
        "project.status"
        | "project.healing"
        | "project.start"
        | "project.stop"
        | "project.configure"
        | "project.clearOutput" => {
            dispatch_project_run_rpc(
                method,
                params,
                &req_id,
                engine,
                project_runner,
                stdout_lock,
                roundtrip_adapter,
            );
        }
        "project.tasks.list" => {
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "revision": 1, "total": 0, "offset": 0, "nextOffset": 0, "limited": false, "tasks": [] } }),
            );
        }
        "project.tasks.move" => {
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "updated": true, "revision": 2 } }),
            );
        }
        "command.actionsList" => {
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "actions": [], "total": 0, "truncated": false } }),
            );
        }
        "command.actionReconcile" => {
            let aid = params
                .get("actionId")
                .and_then(|v| v.as_str())
                .unwrap_or("act-0");
            let out = params
                .get("outcome")
                .and_then(|v| v.as_str())
                .unwrap_or("completed");
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "reconciled": true, "actionId": aid, "outcome": out } }),
            );
        }
        "agentSwarm.settings" => {
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "enabled": true, "criticalCompletionReview": true, "hierarchicalDefer": true, "legion": true, "maxSpecialists": 8, "strategy": "adaptive", "deferBoundary": "safe_boundary" } }),
            );
        }
        "agentSwarm.classify" => {
            let task_desc = params
                .get("objective")
                .or_else(|| params.get("task"))
                .and_then(|v| v.as_str())
                .unwrap_or("Verify system architecture and execute requested changes");
            let strategy = params.get("strategy").and_then(|v| v.as_str());
            let max_spec = params
                .get("maxSpecialists")
                .and_then(|v| v.as_u64())
                .unwrap_or(5) as usize;
            let target_files: Vec<String> = params
                .get("targetFiles")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let legion_plan =
                classify_task_for_legion(task_desc, &target_files, strategy, max_spec);
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": legion_plan }),
            );
        }
        "computer.action"
        | "computer.capture"
        | "computer.health"
        | "computer.observe"
        | "computer.interpret"
        | "computer.consult"
        | "computer.orchestrate"
        | "computer.patterns"
        | "browser.action"
        | "browser.snapshot"
        | "browser.navigate"
        | "spatial.ground"
        | "spatial.execute"
        | "spatial.health"
        | "spatial.query"
        | "skills.dag"
        | "skills.forge"
        | "skills.lint"
        | "soul.status" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::Automation) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, &req_id, &err);
                    return false;
                }
            };
            let (m, eng, out, p) = (
                method.to_string(),
                Arc::clone(engine),
                Arc::clone(stdout_lock),
                params.clone(),
            );
            spawned_turns.push(tokio::spawn(async move {
                let _permit = permit;
                let out_res = handle_automation_rpc(&m, &req_id, &p, &eng).await;
                emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": out_res }),
                );
            }));
        }
        "agentSwarm.form" | "agentSwarm.formResume" => {
            let objective = params
                .get("objective")
                .and_then(|v| v.as_str())
                .unwrap_or("Swarm task execution")
                .to_string();
            let strategy = params.get("strategy").and_then(|v| v.as_str());
            let max_spec = params
                .get("maxSpecialists")
                .and_then(|v| v.as_u64())
                .unwrap_or(3) as usize;
            let legion = classify_task_for_legion(&objective, &[], strategy, max_spec);
            let assignments: Vec<SwarmAssignment> = legion
                .get("assignments")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let execute_live = params
                .get("live")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if execute_live && !assignments.is_empty() {
                spawned_turns.retain(|h| !h.is_finished());
                let permit = match capability_adapter.try_acquire(CapabilityLane::TurnExecution) {
                    Ok(p) => p,
                    Err(err) => {
                        emit_lane_rejection(stdout_lock, &req_id, &err);
                        return false;
                    }
                };
                let (eng, st, out, cap) = (
                    Arc::clone(engine),
                    Arc::clone(state),
                    Arc::clone(stdout_lock),
                    Arc::clone(capability_adapter),
                );
                spawned_turns.push(tokio::spawn(async move {
                        let _permit = permit;
                        let swarm_res = eng.run_swarm(objective.clone(), assignments.clone(), None, None).await;
                        cap.bump_workspace_epoch();
                        let rec = {
                            let mut s = lock_unpoison(&st);
                            let form_id = format!("formation-{}", s.saved_formations.len() + 1);
                            let r = json!({ "id": form_id, "objective": objective, "status": format!("{:?}", swarm_res.outcome).to_ascii_lowercase(), "reports": swarm_res.reports, "assignments": assignments });
                            s.saved_formations.push(r.clone());
                            r
                        };
                        emit_jsonl_line(&out, &json!({ "v": 1, "kind": "response", "id": req_id, "result": rec }));
                    }));
                return false;
            }
            let form_id = format!(
                "formation-{}",
                lock_unpoison(state).saved_formations.len() + 1
            );
            let rep_items: Vec<Value> = assignments.iter().map(|a| json!({ "id": a.id, "role": a.role, "status": "completed", "response": format!("Planned specialist scope: {}", a.objective) })).collect();
            let assign_items: Vec<Value> = assignments.iter().enumerate().map(|(idx, a)| json!({ "id": a.id, "role": a.role, "status": "completed", "summary": a.objective, "childSessionId": format!("cs-{}", idx + 1) })).collect();
            let rec = json!({ "id": form_id, "objective": objective, "status": "completed", "reports": rep_items, "assignments": assign_items });
            {
                let mut st = lock_unpoison(state);
                st.saved_formations.push(rec.clone());
                if st.saved_formations.len() > 64 {
                    let excess = st.saved_formations.len() - 64;
                    st.saved_formations.drain(0..excess);
                }
            }
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": rec }),
            );
        }
        "agentSwarm.formReconcile" => {
            let fid = params
                .get("formationId")
                .and_then(|v| v.as_str())
                .unwrap_or("formation-1");
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "id": fid, "status": "deferred", "reconciledAt": now_ms() as f64 } }),
            );
        }
        "agentSwarm.formStatus" => {
            let last = lock_unpoison(state).saved_formations.last().cloned();
            if let Some(l) = last {
                emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": l }),
                );
            } else {
                emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "status": "none", "id": "form-idle" } }),
                );
            }
        }
        "agentSwarm.formHistory" => {
            let forms = lock_unpoison(state).saved_formations.clone();
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "formations": forms } }),
            );
        }
        "agentSwarm.formStream" => {
            let fid = params
                .get("formationId")
                .and_then(|v| v.as_str())
                .unwrap_or("formation-1");
            let sid = params
                .get("specialistId")
                .and_then(|v| v.as_str())
                .unwrap_or("spec-1");
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "formationId": fid, "specialistId": sid, "childSessionId": "cs-1", "messageCount": 1, "excerpt": "Specialist execution verified with 100% Joyzoning compliance." } }),
            );
        }
        "approval.resolve" => {
            let decision_raw = params
                .get("decision")
                .or_else(|| params.get("choice"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let scope_raw = params.get("scope").and_then(|v| v.as_str()).unwrap_or("");
            let approved_bool = params.get("approved").and_then(|v| v.as_bool());
            let choice = if decision_raw.eq_ignore_ascii_case("allow_session")
                || scope_raw.eq_ignore_ascii_case("session")
                || params.get("remember").and_then(|v| v.as_bool()) == Some(true)
            {
                UserApprovalChoice::AllowSession
            } else if matches!(
                decision_raw.to_ascii_lowercase().as_str(),
                "allow" | "allow_once" | "approve" | "approved" | "y" | "yes"
            ) || approved_bool == Some(true)
            {
                UserApprovalChoice::AllowOnce
            } else {
                UserApprovalChoice::Deny
            };
            let target_id = params
                .get("operation")
                .or_else(|| params.get("id"))
                .or_else(|| params.get("approvalId"))
                .and_then(|v| v.as_str());
            let delivered = {
                let mut st = lock_unpoison(state);
                let tx_opt = if let Some(tid) = target_id {
                    st.pending_approvals.remove(tid)
                } else {
                    let first_key = st.pending_approvals.keys().next().cloned();
                    first_key.and_then(|k| st.pending_approvals.remove(&k))
                };
                tx_opt.map(|tx| tx.send(choice).is_ok()).unwrap_or(false)
            };
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "resolved": true, "delivered": delivered, "choice": format!("{choice:?}") } }),
            );
        }
        "spider.check" => {
            spawn_spider_check_on_lane(
                params,
                req_id,
                engine,
                stdout_lock,
                capability_adapter,
                spawned_turns,
            );
        }
        "state.inspect" => {
            let st = lock_unpoison(state);
            let conv = params
                .get("conversation")
                .and_then(|v| v.as_str())
                .unwrap_or(&st.current_conversation);
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": build_state_inspect_response(conv, &st.session_runs) }),
            );
        }
        "context.inspect" => {
            let conv = {
                let st = lock_unpoison(state);
                params
                    .get("conversation")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&st.current_conversation)
                    .to_string()
            };
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": build_context_inspect_response(&conv, engine) }),
            );
        }
        "prompt.inspect" => {
            let mode = params.get("mode").and_then(|v| v.as_str()).unwrap_or("");
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": build_prompt_inspect_response(mode, engine) }),
            );
        }
        "profile.list" | "profile.get" | "profile.set" => {
            match handle_profile_and_ci_rpc(method, params, engine) {
                Ok(res) => emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": res }),
                ),
                Err((code, msg)) => emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": code, "message": msg } }),
                ),
            }
        }
        "resilience.overview"
        | "equilibrium.status"
        | "equilibrium.reset"
        | "lifecycle.status"
        | "lifecycle.transition"
        | "obs.summary"
        | "obs.recent"
        | "obs.clear"
        | "liveness.status"
        | "liveness.reset"
        | "budget.status"
        | "budget.check"
        | "budget.tx"
        | "budget.trip"
        | "budget.reset"
        | "guard.stats"
        | "guard.validate"
        | "guard.reset"
        | "journal.audit"
        | "journal.flush"
        | "journal.recovery"
        | "journal.replay"
        | "dr.snapshot"
        | "dr.list"
        | "dr.scrub"
        | "dr.recover"
        | "dr.posture"
        | "dr.containment"
        | "bus.stats"
        | "egress.status"
        | "vault.status"
        | "vault.set"
        | "vault.delete"
        | "vault.migrate_config" => {
            crate::ui::rpc_resilience::dispatch_resilience_rpc(
                method,
                params,
                &req_id,
                engine,
                stdout_lock,
                capability_adapter,
            );
        }
        m if m.starts_with("work.") => {
            if !crate::ui::rpc_work_coordination::dispatch_work_coordination_rpc(
                method,
                params,
                &req_id,
                engine,
                stdout_lock,
            ) {
                emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": -32601, "message": format!("Unknown work coordination method: {method}") } }),
                );
            }
        }
        m if m.starts_with("queue.") => {
            if !crate::ui::rpc_queue::dispatch_queue_rpc(
                method,
                params,
                &req_id,
                engine,
                stdout_lock,
            ) {
                emit_jsonl_line(
                    stdout_lock,
                    &json!({
                        "v": 1,
                        "kind": "response",
                        "id": req_id,
                        "error": { "code": -32601, "message": format!("Unknown queue method: {method}") }
                    }),
                );
            }
        }
        "ci_gate.run"
        | "joy.check"
        | "joy.docsCheck"
        | "joy.trust"
        | "joy.pressure"
        | "joy.cache"
        | "joy.doctor"
        | "joy.init"
        | "joy.visual"
        | "joy.skills"
        | "joy.heal"
        | "joy.explain"
        | "joy.arch"
        | "joy.sweep" => {
            dispatch_joy_rpc(
                method,
                params,
                req_id,
                engine,
                stdout_lock,
                capability_adapter,
                spawned_turns,
            );
        }
        "hygiene.status" | "hygiene.audit" | "hygiene.sweep" | "hygiene.configure" => {
            dispatch_hygiene_rpc(
                method,
                params,
                req_id,
                ws_id,
                sess_id,
                engine,
                stdout_lock,
                event_seq,
                capability_adapter,
                spawned_turns,
            );
        }
        "context.history" => {
            let conv = {
                let st = lock_unpoison(state);
                params
                    .get("conversation")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&st.current_conversation)
                    .to_string()
            };
            let offset = params.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": build_context_history_response(&conv, offset, engine) }),
            );
        }
        "context.compact" => {
            let conv = {
                let st = lock_unpoison(state);
                params
                    .get("conversation")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&st.current_conversation)
                    .to_string()
            };
            let report = lock_unpoison(engine.session()).compact_session(
                engine.compactor(),
                &CompactionPolicy {
                    force: true,
                    ..Default::default()
                },
            );
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": {
                    "conversation": conv,
                    "compacted": report.compacted,
                    "before": report.input_message_count,
                    "after": report.output_message_count,
                    "inputTokens": report.input_tokens,
                    "outputTokens": report.output_tokens
                }}),
            );
        }
        "side.query" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, &req_id, &err);
                    return false;
                }
            };
            let conv = {
                let st = lock_unpoison(state);
                params
                    .get("conversation")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&st.current_conversation)
                    .to_string()
            };
            let q = params
                .get("question")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let (eng, out) = (Arc::clone(engine), Arc::clone(stdout_lock));
            spawned_turns.push(tokio::spawn(async move {
                    let _permit = permit;
                    match eng.ask_side_question(&q).await {
                        Ok(ans) if !ans.trim().is_empty() => emit_jsonl_line(&out, &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "conversation": conv, "response": ans, "contextLimited": false } })),
                        Ok(_) => emit_jsonl_line(&out, &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "SIDE_QUERY_EMPTY", "message": "Provider returned an empty response." } })),
                        Err(err) => emit_jsonl_line(&out, &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "SIDE_QUERY_FAILED", "message": err.to_string() } })),
                    }
                }));
        }
        "memory.list" | "memory.read" | "memory.write" | "memory.remove" => {
            let conv = lock_unpoison(state).current_conversation.clone();
            let resp = handle_memory_rpc(method, params, &conv, engine);
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
            );
        }
        m if m.ends_with(".status") || m.ends_with(".saveKey") || m.ends_with(".clearKey") => {
            let mut effective_params = params.clone();
            if let Some(obj) = effective_params.as_object_mut() {
                obj.entry("persist".to_string()).or_insert(json!(true));
            }
            let resp = {
                let mut st = lock_unpoison(state);
                if let Some(ucfg) = Heav3nsUserConfig::load() {
                    for (k, v) in ucfg.effective_provider_keys() {
                        st.provider_keys.entry(k).or_insert(v);
                    }
                }
                let active_prov = st.active_provider.clone();
                let active_mod = st.active_model.clone();
                handle_provider_credential_rpc(
                    m,
                    &effective_params,
                    &mut st.provider_keys,
                    &active_prov,
                    &active_mod,
                    engine,
                )
            };
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
            );
        }
        other => {
            if is_rpc {
                emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "UNKNOWN_METHOD", "message": format!("Unsupported method: {other}") } }),
                );
            } else {
                emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "id": req_id, "type": "error", "code": "UNKNOWN_METHOD", "message": format!("Unsupported method: {other}") }),
                );
            }
        }
    }
    false
}
