// [LAYER: UI]
use crate::core::capability_adapter::CapabilityIsolationAdapter;
use crate::core::engine::AgentEngine;
use crate::core::flight_runner::run_agent_flight_test;
use crate::domain::interfaces::{ICapabilityIsolationAdapter, IProjectRunner};
use crate::domain::swarm::SwarmAssignment;
use crate::domain::types::capability_lane::CapabilityLane;
use crate::domain::types::provider_registry::canonicalize_provider_id;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::ui::cli_presenter::Heav3nsUserConfig;
use crate::ui::provider_rpc::{handle_account_mutation_rpc, handle_xai_account_mutation_rpc};
use crate::ui::rpc_chess::spawn_meowacc_chess_rpc;
use crate::ui::rpc_lanes::emit_lane_rejection;
use crate::ui::worker_handlers::{emit_jsonl_line, emit_seq_event, WorkerSharedState};
use crate::ui::worker_submit::execute_multiplexed_submit;
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[allow(clippy::too_many_arguments)]
pub(crate) async fn dispatch_worker_account_and_lifecycle_rpc(
    method: &str,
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
) -> Option<bool> {
    let req_id = req_id.to_string();
    let ws_id = ws_id.to_string();
    let sess_id = sess_id.to_string();
    match method {
        "status" | "accounts" => {
            let resp = AgentEngine::default_account_store().rpc_snapshot();
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
            );
        }
        "signIn" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, &req_id, &err);
                    return Some(false);
                }
            };
            if let Some(prev) = active_signin_cancel.take() {
                prev.cancel();
            }
            let cancel = CancellationToken::new();
            *active_signin_cancel = Some(cancel.clone());
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.clone();
            let handle = tokio::spawn(async move {
                let _permit = permit;
                let out_browser = Arc::clone(&out_task);
                let store = AgentEngine::default_account_store();
                let res = store
                    .sign_in_async(
                        cancel,
                        Box::new(move |url| {
                            emit_jsonl_line(
                                &out_browser,
                                &json!({ "v": 1, "event": "browser", "url": url }),
                            );
                        }),
                    )
                    .await;
                match res {
                    Ok(result) => {
                        if let Some(mut ucfg) = Heav3nsUserConfig::load() {
                            let cur =
                                canonicalize_provider_id(ucfg.provider.as_deref().unwrap_or(""));
                            if cur.is_empty() || cur == "openai" {
                                ucfg.provider = Some("openai-codex".to_string());
                                let _ = ucfg.save();
                            }
                        }
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": result }),
                        );
                    }
                    Err(err) => {
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                        );
                    }
                }
            });
            spawned_turns.push(handle);
        }
        "cancel" => {
            if let Some(tok) = active_signin_cancel.take() {
                tok.cancel();
            }
            let resp = AgentEngine::default_account_store().rpc_snapshot();
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
            );
        }
        "switch" | "rename" | "remove" | "signOut" | "clearLimit" | "setAuto" => {
            match handle_account_mutation_rpc(method, params) {
                Ok(result) => emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": result }),
                ),
                Err(err) => emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": -32000, "message": err } }),
                ),
            }
        }
        "xai.status" | "xai.accounts" => {
            let resp = AgentEngine::default_xai_account_store().rpc_snapshot();
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
            );
        }
        "xai.signIn" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, &req_id, &err);
                    return Some(false);
                }
            };
            if let Some(prev) = active_signin_cancel.take() {
                prev.cancel();
            }
            let cancel = CancellationToken::new();
            *active_signin_cancel = Some(cancel.clone());
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.clone();
            let handle = tokio::spawn(async move {
                let _permit = permit;
                let out_browser = Arc::clone(&out_task);
                let store = AgentEngine::default_xai_account_store();
                let res = store
                    .sign_in_async(
                        cancel,
                        Box::new(move |url| {
                            emit_jsonl_line(
                                &out_browser,
                                &json!({ "v": 1, "event": "browser", "url": url }),
                            );
                        }),
                    )
                    .await;
                match res {
                    Ok(result) => {
                        if let Some(mut ucfg) = Heav3nsUserConfig::load() {
                            let cur =
                                canonicalize_provider_id(ucfg.provider.as_deref().unwrap_or(""));
                            if cur.is_empty() || cur == "xai" {
                                ucfg.provider = Some("xai-auth".to_string());
                                let _ = ucfg.save();
                            }
                        }
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": result }),
                        );
                    }
                    Err(err) => {
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                        );
                    }
                }
            });
            spawned_turns.push(handle);
        }
        "xai.cancel" => {
            if let Some(tok) = active_signin_cancel.take() {
                tok.cancel();
            }
            let resp = AgentEngine::default_xai_account_store().rpc_snapshot();
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
            );
        }
        "xai.switch" | "xai.rename" | "xai.remove" | "xai.signOut" | "xai.clearLimit"
        | "xai.setAuto" => {
            let sub_method = method.strip_prefix("xai.").unwrap_or(method);
            match handle_xai_account_mutation_rpc(sub_method, params) {
                Ok(result) => emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": result }),
                ),
                Err(err) => emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": -32000, "message": err } }),
                ),
            }
        }
        "xai.importGrokCli" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, &req_id, &err);
                    return Some(false);
                }
            };
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.clone();
            let handle = tokio::spawn(async move {
                let _permit = permit;
                let store = AgentEngine::default_xai_account_store();
                match store.import_grok_cli_async().await {
                    Ok(result) => {
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": result }),
                        );
                    }
                    Err(err) => {
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                        );
                    }
                }
            });
            spawned_turns.push(handle);
        }
        "xai.usage" | "xai.deviceStart" | "xai.devicePoll" | "xai.completeRedirect"
        | "xai.tools" | "xai.invoke" => {
            crate::ui::rpc_xai_ops::dispatch_xai_extended_rpc(
                method,
                params,
                &req_id,
                engine,
                stdout_lock,
                spawned_turns,
                capability_adapter,
            );
        }
        "meowaccStatus" => {
            let sync = params["sync"].as_bool().unwrap_or(false);
            if !sync {
                let store = AgentEngine::default_meowacc_store();
                let summary = store.summary();
                engine.set_entitled_permissions(if summary.authenticated {
                    summary.native_permissions.clone()
                } else {
                    None
                });
                let resp = serde_json::to_value(summary)
                    .unwrap_or_else(|_| json!({ "authenticated": false }));
                emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
                );
            } else {
                let out_task = Arc::clone(stdout_lock);
                let req_id_task = req_id.clone();
                let eng_task = Arc::clone(engine);
                let handle = tokio::spawn(async move {
                    let store = AgentEngine::default_meowacc_store();
                    let summary = match store.sync_entitlement().await {
                        Ok(s) => s,
                        Err(_) => store.summary(),
                    };
                    eng_task.set_entitled_permissions(if summary.authenticated {
                        summary.native_permissions.clone()
                    } else {
                        None
                    });
                    emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": summary }),
                    );
                });
                spawned_turns.push(handle);
            }
        }
        "meowaccSignIn" => {
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.clone();
            let eng_task = Arc::clone(engine);
            let mode = params["mode"].as_str().unwrap_or("login").to_string();
            let email = params["email"].as_str().unwrap_or("").to_string();
            let password = params["password"].as_str().unwrap_or("").to_string();
            let display_name = params["displayName"].as_str().map(ToString::to_string);
            let workspace_name = params["workspaceName"].as_str().map(ToString::to_string);
            let tier = params["tier"].as_str().map(ToString::to_string);
            let endpoint = params["endpoint"].as_str().map(ToString::to_string);
            let accept_terms = params["acceptTerms"].as_bool().unwrap_or(false);
            let accept_privacy = params["acceptPrivacy"].as_bool().unwrap_or(false);
            let accept_telemetry = params["acceptTelemetry"].as_bool().unwrap_or(false);
            let handle = tokio::spawn(async move {
                let store = AgentEngine::default_meowacc_store();
                match store
                    .enroll_with_credentials(
                        endpoint.as_deref(),
                        &mode,
                        &email,
                        &password,
                        display_name.as_deref(),
                        workspace_name.as_deref(),
                        tier.as_deref(),
                        accept_terms,
                        accept_privacy,
                        accept_telemetry,
                    )
                    .await
                {
                    Ok(summary) => {
                        eng_task.set_entitled_permissions(summary.native_permissions.clone());
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": summary }),
                        );
                    }
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
        }
        "meowaccDeviceStart" => {
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.clone();
            let endpoint = params["endpoint"].as_str().map(ToString::to_string);
            let provider = params["provider"].as_str().map(ToString::to_string);
            let handle = tokio::spawn(async move {
                let store = AgentEngine::default_meowacc_store();
                match store
                    .start_device_flow(endpoint.as_deref(), provider.as_deref())
                    .await
                {
                    Ok(res) => {
                        if let Some(url) = res["verificationUri"].as_str() {
                            emit_jsonl_line(
                                &out_task,
                                &json!({ "v": 1, "event": "browser", "url": url }),
                            );
                        }
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": res }),
                        );
                    }
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
        }
        "meowaccDevicePoll" => {
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.clone();
            let eng_task = Arc::clone(engine);
            let endpoint = params["endpoint"].as_str().map(ToString::to_string);
            let device_code = params["deviceCode"].as_str().unwrap_or("").to_string();
            let handle = tokio::spawn(async move {
                let store = AgentEngine::default_meowacc_store();
                match store
                    .poll_device_flow(endpoint.as_deref(), &device_code)
                    .await
                {
                    Ok(res) => {
                        if res["status"].as_str() == Some("approved") {
                            let summary = store.summary();
                            eng_task.set_entitled_permissions(summary.native_permissions);
                        }
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": res }),
                        );
                    }
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
        }
        "meowaccSwitchOrg" => {
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.clone();
            let eng_task = Arc::clone(engine);
            let org_id = params["orgId"].as_str().unwrap_or("").to_string();
            let handle = tokio::spawn(async move {
                let store = AgentEngine::default_meowacc_store();
                match store.switch_workspace(&org_id).await {
                    Ok(summary) => {
                        eng_task.set_entitled_permissions(summary.native_permissions.clone());
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": summary }),
                        );
                    }
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
        }
        "meowaccSignOut" => {
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.clone();
            let eng_task = Arc::clone(engine);
            let handle = tokio::spawn(async move {
                let store = AgentEngine::default_meowacc_store();
                match store.sign_out().await {
                    Ok(summary) => {
                        eng_task.set_entitled_permissions(None);
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": summary }),
                        );
                    }
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
        }
        "meowaccHarnessTrends" => {
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.clone();
            let endpoint = params["endpoint"].as_str().map(ToString::to_string);
            let trend = params["trend"].as_str().map(ToString::to_string);
            let window = params["window"].as_str().map(ToString::to_string);
            let locale = params["locale"].as_str().map(ToString::to_string);
            let open_browser = params["openBrowser"].as_bool().unwrap_or(false);
            let handle = tokio::spawn(async move {
                let store = AgentEngine::default_meowacc_store();
                if open_browser {
                    if let Ok(url) = store.build_harness_trends_url(
                        endpoint.as_deref(),
                        trend.as_deref(),
                        locale.as_deref(),
                    ) {
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "event": "browser", "url": url }),
                        );
                    }
                }
                match store
                    .fetch_harness_trends(
                        endpoint.as_deref(),
                        trend.as_deref(),
                        window.as_deref(),
                        locale.as_deref(),
                    )
                    .await
                {
                    Ok(res) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": res }),
                    ),
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
        }
        "meowaccCreditWatch" => {
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.clone();
            let endpoint = params["endpoint"].as_str().map(ToString::to_string);
            let provider = params["provider"].as_str().map(ToString::to_string);
            let tab = params["tab"].as_str().map(ToString::to_string);
            let open_browser = params["openBrowser"].as_bool().unwrap_or(false);
            let handle = tokio::spawn(async move {
                let store = AgentEngine::default_meowacc_store();
                if open_browser {
                    if let Ok(url) = store.build_creditwatch_url(
                        endpoint.as_deref(),
                        provider.as_deref(),
                        tab.as_deref(),
                    ) {
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "event": "browser", "url": url }),
                        );
                    }
                }
                match store
                    .fetch_provider_credit_standing(endpoint.as_deref(), provider.as_deref())
                    .await
                {
                    Ok(res) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": res }),
                    ),
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
        }
        "meowaccChess" => {
            spawn_meowacc_chess_rpc(params, req_id.clone(), stdout_lock, spawned_turns);
        }
        "ping" | "health" => {
            let q = engine.queue().snapshot();
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "id": req_id, "type": "result", "status": "ok", "posture": engine.current_posture().slug(), "queueActive": q.active, "queuePending": q.pending_count, "timestamp": now_ms() }),
            );
        }
        "flight" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::TurnExecution) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, &req_id, &err);
                    return Some(false);
                }
            };
            let gate = Arc::clone(legacy_turn_gate);
            let out = Arc::clone(stdout_lock);
            let handle = tokio::spawn(async move {
                let _permit = permit;
                let _guard = gate.lock().await;
                let report = run_agent_flight_test().await;
                emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "id": req_id, "type": "result", "report": report }),
                );
            });
            spawned_turns.push(handle);
        }
        "swarm" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::TurnExecution) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, &req_id, &err);
                    return Some(false);
                }
            };
            let objective = params
                .get("objective")
                .and_then(|v| v.as_str())
                .unwrap_or("Swarm execution")
                .to_string();
            let assignments: Vec<SwarmAssignment> = params
                .get("assignments")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let token = CancellationToken::new();
            lock_unpoison(state)
                .active_cancels
                .insert(req_id.clone(), token.clone());
            let gate = Arc::clone(legacy_turn_gate);
            let eng = Arc::clone(engine);
            let st = Arc::clone(state);
            let out = Arc::clone(stdout_lock);
            let cap = Arc::clone(capability_adapter);
            let handle = tokio::spawn(async move {
                let _permit = permit;
                let _guard = gate.lock().await;
                let res = eng
                    .run_swarm(objective, assignments, Some(token), None)
                    .await;
                cap.bump_workspace_epoch();
                lock_unpoison(&st).active_cancels.remove(&req_id);
                emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "id": req_id, "type": "result", "swarm": res }),
                );
            });
            spawned_turns.push(handle);
        }
        "shutdown" | "exit" => {
            if let Some(tok) = active_signin_cancel.take() {
                tok.cancel();
            }
            for tok in lock_unpoison(state).active_cancels.values() {
                tok.cancel();
            }
            let _ = project_runner.stop();
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), async {
                for handle in spawned_turns.drain(..) {
                    let _ = handle.await;
                }
            })
            .await;
            let _ = engine.action_journal().flush_sync();
            let _ = engine.job_queue().flush();
            if let Some(rt) = crate::domain::interfaces::runtime_port::try_core_runtime() {
                let _ = rt.flush_joy_persistence_queue();
            }
            if is_rpc {
                emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "stopped": true } }),
                );
            } else {
                emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "id": req_id, "type": "shutdown" }),
                );
            }
            return Some(true);
        }
        // Deprecated legacy turn methods: migrated onto `execute_multiplexed_submit` with strict FIFO response ordering.
        "tick" | "chat" | "slash" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::TurnExecution) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, &req_id, &err);
                    return Some(false);
                }
            };
            emit_seq_event(
                stdout_lock,
                event_seq,
                json!({
                    "v": 1, "kind": "event", "workspace": ws_id, "session": sess_id,
                    "runtime": "heav3ns-micro", "type": "deprecation.notice",
                    "payload": { "method": method, "replacement": "task.submit", "message": format!("Method '{method}' is deprecated; migrate to 'task.submit'.") }
                }),
            );
            let prompt = params
                .get("prompt")
                .or_else(|| params.get("command"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if prompt.len() > crate::plumbing::prompt_compressor::MAX_RAW_PROMPT_BYTES {
                emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "id": req_id, "type": "error", "code": "INVALID_PARAMS", "message": format!("Instruction exceeds {} byte dynamic transport ceiling.", crate::plumbing::prompt_compressor::MAX_RAW_PROMPT_BYTES) }),
                );
                return Some(false);
            }
            pending_submits.fetch_add(1, Ordering::SeqCst);
            let (eng, st, out, seq, gate, pending, cap) = (
                Arc::clone(engine),
                Arc::clone(state),
                Arc::clone(stdout_lock),
                Arc::clone(event_seq),
                Arc::clone(legacy_turn_gate),
                Arc::clone(pending_submits),
                Arc::clone(capability_adapter),
            );
            let handle = tokio::spawn(async move {
                let _permit = permit;
                struct LegacyPendingGuard(Arc<AtomicUsize>);
                impl Drop for LegacyPendingGuard {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, Ordering::SeqCst);
                    }
                }
                let _pg = LegacyPendingGuard(pending);
                execute_multiplexed_submit(
                    eng, st, out, seq, req_id, ws_id, sess_id, is_rpc, prompt, None, false, gate,
                    None,
                )
                .await;
                cap.bump_workspace_epoch();
            });
            spawned_turns.push(handle);
        }
        _ => return None,
    }
    Some(false)
}
