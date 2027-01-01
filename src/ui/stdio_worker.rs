// [LAYER: UI]
use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::capability_adapter::CapabilityIsolationAdapter;
use crate::core::engine::AgentEngine;
use crate::core::roundtrip_adapter::RoundtripReductionAdapter;
use crate::domain::interfaces::{
    ICapabilityIsolationAdapter, IEquilibriumController, IProjectRunner,
};
use crate::domain::types::capability_lane::CapabilityLane;
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::provider_registry::{
    canonicalize_provider_id, lookup_provider_descriptor, retired_provider_remediation,
    ReasoningEffortLevel, PROVIDER_DESCRIPTORS,
};
use crate::domain::types::resource_profile::RuntimeCapabilitiesManifest;
use crate::domain::types::roundtrip_policy::RoundtripFreshnessPolicy;
use crate::domain::types::runtime::{CancellationToken, ExecutionPosture};
use crate::plumbing::hash_and_math::{fnv1a_32, lock_unpoison, now_ms};
use crate::plumbing::wire_cursor::scan_jsonl_envelope_zero_copy;
use crate::ui::cli_presenter::Heav3nsUserConfig;
use crate::ui::rpc_dispatch::{build_hello_response, build_model_selection};
use crate::ui::worker_handlers::{
    build_artifact_run_response, build_sovereign_model_catalog_with_oauth_state,
    build_sovereign_model_discovery, emit_jsonl_line, emit_seq_event,
    handle_posture_and_receipts_rpc, read_bounded_stdin_line_into, WorkerSharedState,
};
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::BufReader;
use tokio::task::JoinHandle;

use crate::ui::bot_worker_loop::{spawn_bot_worker_loop, BotWorkerContext};
use crate::ui::files_rpc::handle_files_rpc;
use crate::ui::rpc_hygiene::spawn_background_hygiene_scheduler;
use crate::ui::rpc_lanes::{emit_lane_rejection, spawn_turn_undo_on_lane};
use crate::ui::rpc_session_ops::{dispatch_session_ops_rpc, SessionOpsCtx};
use crate::ui::rpc_autopilot::{dispatch_autopilot_rpc, AutopilotRpcCtx};
use crate::ui::rpc_bots::dispatch_bots_rpc;
use crate::ui::rpc_direct_chat::{dispatch_direct_chat_rpc, DirectChatRpcCtx};
use crate::ui::rpc_projects::{dispatch_projects_rpc, ProjectsRpcCtx};
use crate::ui::rpc_firewall::dispatch_firewall_and_rewind_rpc;
use crate::ui::rpc_looping::dispatch_looping_rpc;
use crate::ui::rpc_orchestration::dispatch_orchestration_rpc;
use crate::ui::rpc_overlay::dispatch_overlay_rpc;
use crate::ui::rpc_project_run::{
    install_project_state_push_listener, resolve_repair_project_prompt,
};
use crate::ui::rpc_roundtrip::spawn_files_rpc_roundtrip_on_lane;
use crate::ui::stdio_worker_extended::dispatch_worker_rpc_extended;
use crate::ui::worker_submit::execute_multiplexed_submit;

pub async fn run_stdio_worker(engine: Arc<AgentEngine>, project_runner: Arc<dyn IProjectRunner>) {
    let stdout_lock = Arc::new(Mutex::new(io::stdout()));
    let cfg_snap = engine.config_snapshot();
    let resource_profile = cfg_snap.resource_profile;
    let resource_limits = resource_profile.limits();
    let capabilities_manifest = RuntimeCapabilitiesManifest::for_profile(resource_profile);
    let state = Arc::new(Mutex::new(WorkerSharedState::from_engine_config(&cfg_snap)));
    let overlay_state = Arc::new(Mutex::new(OverlaySessionState::default()));
    let desktop_bridge = AgentEngine::create_desktop_bridge();
    let bot_pool = Arc::new(BotRuntimePool::new(Arc::clone(&engine)));
    let event_seq = Arc::new(AtomicI64::new(0));
    let legacy_turn_gate = Arc::new(tokio::sync::Mutex::new(()));
    let pending_submits = Arc::new(AtomicUsize::new(0));
    let capability_adapter = CapabilityIsolationAdapter::new().into_shared();
    let roundtrip_adapter = RoundtripReductionAdapter::with_shared_epoch(
        RoundtripFreshnessPolicy::default(),
        capability_adapter.shared_epoch(),
    )
    .into_shared();
    let mut spawned_turns: Vec<JoinHandle<()>> = Vec::new();
    let mut active_signin_cancel: Option<CancellationToken> = None;

    let root_bytes = engine
        .workspace_root()
        .to_string_lossy()
        .as_bytes()
        .to_vec();
    let default_ws = format!("ws-{:08x}", fnv1a_32(&root_bytes));
    let default_sess = format!("sess-{:08x}", fnv1a_32(&root_bytes));
    install_project_state_push_listener(
        &project_runner,
        &stdout_lock,
        &event_seq,
        default_ws.clone(),
        default_sess.clone(),
    );
    let hygiene_shutdown = CancellationToken::new();
    let hygiene_turn_wake = Arc::new(tokio::sync::Notify::new());
    let bot_worker_wake = Arc::new(tokio::sync::Notify::new());
    let bot_worker_task = spawn_bot_worker_loop(
        BotWorkerContext {
            engine: Arc::clone(&engine),
            bot_pool: Arc::clone(&bot_pool),
            overlay_state: Arc::clone(&overlay_state),
            stdout_lock: Some(Arc::clone(&stdout_lock)),
            event_seq: Arc::clone(&event_seq),
            ws_id: default_ws.clone(),
            sess_id: default_sess.clone(),
            wake: Arc::clone(&bot_worker_wake),
        },
        hygiene_shutdown.clone(),
    );
    let hygiene_task = if resource_limits.lazy_background_tasks {
        None
    } else {
        Some(spawn_background_hygiene_scheduler(
            Arc::clone(&engine),
            Arc::clone(&project_runner),
            Arc::clone(&stdout_lock),
            Arc::clone(&event_seq),
            Arc::clone(&pending_submits),
            Arc::clone(&capability_adapter),
            default_ws.clone(),
            default_sess.clone(),
            hygiene_shutdown.clone(),
            Arc::clone(&hygiene_turn_wake),
        ))
    };

    let initial_perms = AgentEngine::default_meowacc_store()
        .load_binding()
        .filter(|b| !b.bearer_token.trim().is_empty() && b.has_valid_consent())
        .map(|b| b.effective_permissions());
    engine.set_entitled_permissions(initial_perms);

    emit_jsonl_line(
        &stdout_lock,
        &json!({
            "v": 1,
            "type": "ready",
            "runtime": "heav3ns-micro",
            "version": env!("CARGO_PKG_VERSION"),
            "resourceProfile": resource_profile.slug(),
            "capabilitiesManifest": capabilities_manifest,
            "timestamp": now_ms()
        }),
    );

    let mut reader = BufReader::new(tokio::io::stdin());
    let mut line_slab: Vec<u8> = Vec::with_capacity(4096);
    loop {
        match read_bounded_stdin_line_into(
            &mut reader,
            resource_limits.stdio_max_frame_bytes,
            &mut line_slab,
        )
        .await
        {
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(e) => {
                emit_jsonl_line(
                    &stdout_lock,
                    &json!({ "v": 1, "type": "error", "code": "STDIN_READ_ERROR", "message": e.to_string() }),
                );
                if e.kind() == io::ErrorKind::InvalidData {
                    continue;
                }
                break;
            }
        }
        spawned_turns.retain(|h| !h.is_finished());
        let raw = std::str::from_utf8(&line_slab).unwrap_or("");
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        // REAP zero-copy pre-dispatch envelope scan: shed saturated Class-C RPCs with 0 DOM allocs
        let pre_env = scan_jsonl_envelope_zero_copy(trimmed);
        if let Some(m) = pre_env.method {
            let eq = engine.equilibrium();
            if eq.classify_method(m)
                == crate::domain::types::equilibrium_types::WorkloadClass::ClassCBackground
                && eq.state() == crate::domain::types::equilibrium_types::LoadShedState::Saturated
            {
                emit_jsonl_line(
                    &stdout_lock,
                    &json!({
                        "v": 1, "type": "response", "id": pre_env.id.unwrap_or("req_0"),
                        "ok": false,
                        "error": { "code": "EQUILIBRIUM_SHED_ZERO_ALLOC", "message": format!("Saturated: shed Class-C '{m}' prior to JSON DOM allocation") }
                    }),
                );
                continue;
            }
        }

        let parsed: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                emit_jsonl_line(
                    &stdout_lock,
                    &json!({ "v": 1, "type": "error", "code": "INVALID_JSON", "message": e.to_string() }),
                );
                continue;
            }
        };

        let req_id = match parsed.get("id") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => "req_0".to_string(),
        };
        let ws_id = parsed
            .get("workspace")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&default_ws)
            .to_string();
        let sess_id = parsed
            .get("session")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&default_sess)
            .to_string();
        let is_rpc = parsed.get("v").and_then(|v| v.as_i64()) == Some(1)
            || parsed.get("kind").and_then(|v| v.as_str()) == Some("request");
        let method = parsed
            .get("method")
            .or_else(|| parsed.get("type"))
            .and_then(|v| v.as_str())
            .unwrap_or("tick");
        let params = parsed
            .get("params")
            .cloned()
            .unwrap_or_else(|| parsed.clone());

        match method {
            "hello" => {
                let resp = build_hello_response(&ws_id, &sess_id, engine.workspace_root());
                if is_rpc {
                    emit_jsonl_line(
                        &stdout_lock,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
                    );
                } else {
                    emit_jsonl_line(
                        &stdout_lock,
                        &json!({ "v": 1, "id": req_id, "type": "result", "result": resp }),
                    );
                }
            }
            "snapshot" => {
                let resp = {
                    let st = lock_unpoison(&state);
                    let active_id = st
                        .session_runs
                        .iter()
                        .rev()
                        .find(|r| {
                            matches!(
                                r.get("state").and_then(|s| s.as_str()),
                                Some("running" | "queued")
                            )
                        })
                        .and_then(|r| r.get("id"))
                        .cloned();
                    json!({
                        "runtime": "heav3ns-micro",
                        "workspace": ws_id,
                        "session": sess_id,
                        "conversation": st.current_conversation,
                        "posture": engine.current_posture().slug(),
                        "seq": event_seq.load(Ordering::SeqCst),
                        "runs": st.session_runs.iter().filter(|r| r.get("conversation").and_then(|v| v.as_str()).is_none_or(|c| c == st.current_conversation)).cloned().collect::<Vec<_>>(),
                        "modelSelection": build_model_selection(&st.active_provider, &st.active_model, &st.active_reasoning, st.model_revision),
                        "active": active_id,
                        "queued": []
                    })
                };
                if is_rpc {
                    emit_jsonl_line(
                        &stdout_lock,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
                    );
                } else {
                    emit_jsonl_line(
                        &stdout_lock,
                        &json!({ "v": 1, "id": req_id, "type": "result", "result": resp }),
                    );
                }
            }
            "models.list" => {
                spawned_turns.retain(|h| !h.is_finished());
                let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                    Ok(p) => p,
                    Err(err) => {
                        emit_lane_rejection(&stdout_lock, &req_id, &err);
                        continue;
                    }
                };
                let (st, out) = (Arc::clone(&state), Arc::clone(&stdout_lock));
                spawned_turns.push(tokio::spawn(async move {
                    let _permit = permit;
                    let local_ollama = AgentEngine::probe_ollama_models().await;
                    let has_codex_oauth = AgentEngine::default_account_store().has_active_account();
                    let has_xai_oauth = AgentEngine::default_xai_account_store().has_active_account();
                    let resp = {
                        let mut st = lock_unpoison(&st);
                        crate::ui::provider_rpc::sync_vault_keys_from_disk(&mut st.provider_keys);
                        build_sovereign_model_catalog_with_oauth_state(
                            &st.active_provider,
                            &st.active_model,
                            &st.active_reasoning,
                            st.model_revision,
                            &local_ollama,
                            &st.recent_selections,
                            &st.provider_keys,
                            has_codex_oauth,
                            has_xai_oauth,
                        )
                    };
                    emit_jsonl_line(
                        &out,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
                    );
                }));
            }
            "models.select" => {
                if let Some(m_raw) = params
                    .get("model")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    if !crate::ui::provider_rpc::is_valid_ipc_model_id(m_raw) {
                        emit_jsonl_line(
                            &stdout_lock,
                            &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": -32602, "message": "Invalid model ID: must be 1..200 safe characters without whitespace." } }),
                        );
                        continue;
                    }
                }
                if let Some(p_raw) = params
                    .get("provider")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    if let Some(retired_msg) = retired_provider_remediation(p_raw) {
                        emit_jsonl_line(
                            &stdout_lock,
                            &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": -32602, "message": retired_msg } }),
                        );
                        continue;
                    }
                    if lookup_provider_descriptor(p_raw).is_none() {
                        let hint = crate::domain::types::provider_registry::suggest_provider_slug(p_raw)
                            .map(|s| format!(" Did you mean '{s}'?"))
                            .unwrap_or_default();
                        emit_jsonl_line(
                            &stdout_lock,
                            &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": -32602, "message": format!("Provider '{p_raw}' is not supported.{hint} Choose an active provider from Model & Provider settings.") } }),
                        );
                        continue;
                    }
                }
                spawned_turns.retain(|h| !h.is_finished());
                let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                    Ok(p) => p,
                    Err(err) => {
                        emit_lane_rejection(&stdout_lock, &req_id, &err);
                        continue;
                    }
                };
                static MODEL_SELECT_SEQ: std::sync::atomic::AtomicU64 =
                    std::sync::atomic::AtomicU64::new(0);
                let select_seq =
                    MODEL_SELECT_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                let (eng, st, out, seq, ws, sess) = (
                    Arc::clone(&engine),
                    Arc::clone(&state),
                    Arc::clone(&stdout_lock),
                    Arc::clone(&event_seq),
                    ws_id.clone(),
                    sess_id.clone(),
                );
                spawned_turns.push(tokio::spawn(async move {
                    let _permit = permit;
                    let local_ollama = AgentEngine::probe_ollama_models().await;
                    let has_codex_oauth = AgentEngine::default_account_store().has_active_account();
                    let has_xai_oauth = AgentEngine::default_xai_account_store().has_active_account();
                    let (stale, catalog) = {
                        let mut st = lock_unpoison(&st);
                        if MODEL_SELECT_SEQ.load(std::sync::atomic::Ordering::SeqCst) != select_seq {
                            (true, build_sovereign_model_catalog_with_oauth_state(&st.active_provider, &st.active_model, &st.active_reasoning, st.model_revision, &local_ollama, &st.recent_selections, &st.provider_keys, has_codex_oauth, has_xai_oauth))
                        } else {
                            if let Some(p) = params.get("provider").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) { st.active_provider = canonicalize_provider_id(p); }
                            if let Some(m) = params.get("model").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) { st.active_model = m.to_string(); }
                            if let Some(r) = params.get("reasoningEffort").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                                match ReasoningEffortLevel::parse_flexible(r) {
                                    Ok(None) => { st.active_reasoning = "default".to_string(); eng.set_reasoning_effort(None); }
                                    Ok(Some(lvl)) => { st.active_reasoning = lvl.as_str().to_string(); eng.set_reasoning_effort(Some(lvl.as_str().to_string())); }
                                    Err(_) => {}
                                }
                            }
                            crate::ui::provider_rpc::sync_vault_keys_from_disk(&mut st.provider_keys);
                            let norm_r = crate::ui::provider_rpc::normalize_ipc_reasoning_for_model(&st.active_reasoning, &st.active_model);
                            if norm_r != st.active_reasoning { st.active_reasoning = norm_r.to_string(); eng.set_reasoning_effort(if norm_r == "default" { None } else { Some(norm_r.to_string()) }); }
                            let slot = lookup_provider_descriptor(&st.active_provider).map(|d| d.secret_slot).unwrap_or(st.active_provider.as_str());
                            let key_override = st.provider_keys.get(slot).or_else(|| st.provider_keys.get(&st.active_provider)).cloned();
                            let endpoints = Heav3nsUserConfig::load().map(|c| c.provider_endpoints).unwrap_or_default();
                            eng.switch_http_provider_with_vault(&st.active_provider, &st.active_model, None, key_override, &st.provider_keys, &endpoints);
                            st.active_model = eng.config_snapshot().model_name;
                            let (rp, rm, rr) = (st.active_provider.clone(), st.active_model.clone(), st.active_reasoning.clone());
                            st.record_recent(&rp, &rm, &rr);
                            if params.get("persist").and_then(|v| v.as_bool()) != Some(false) { crate::ui::provider_rpc::persist_model_selection_to_disk(&rp, &rm, &rr); }
                            st.model_revision += 1;
                            (false, build_sovereign_model_catalog_with_oauth_state(&st.active_provider, &st.active_model, &st.active_reasoning, st.model_revision, &local_ollama, &st.recent_selections, &st.provider_keys, has_codex_oauth, has_xai_oauth))
                        }
                    };
                    emit_jsonl_line(&out, &json!({ "v": 1, "kind": "response", "id": req_id, "result": catalog }));
                    if !stale { emit_seq_event(&out, &seq, json!({ "v": 1, "kind": "event", "workspace": ws, "session": sess, "runtime": "heav3ns-micro", "type": "models.changed", "payload": catalog })); }
                }));
            }
            "models.discover" | "models.refresh" => {
                spawned_turns.retain(|h| !h.is_finished());
                let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                    Ok(p) => p,
                    Err(err) => {
                        emit_lane_rejection(&stdout_lock, &req_id, &err);
                        continue;
                    }
                };
                let want_live = method == "models.refresh"
                    || params.get("refresh").and_then(|v| v.as_bool()) == Some(true);
                let (eng, st, out) = (
                    Arc::clone(&engine),
                    Arc::clone(&state),
                    Arc::clone(&stdout_lock),
                );
                spawned_turns.push(tokio::spawn(async move {
                    let _permit = permit;
                    if want_live { let _ = AgentEngine::refresh_model_catalog().await; } else { AgentEngine::trigger_model_catalog_auto_refresh(); }
                    let (prov, keys_snap) = { let st = lock_unpoison(&st); (params.get("provider").and_then(|v| v.as_str()).unwrap_or(&st.active_provider).to_string(), st.provider_keys.clone()) };
                    let live_models = eng.probe_provider_models_live(&prov, &keys_snap, want_live).await;
                    emit_jsonl_line(&out, &json!({ "v": 1, "kind": "response", "id": req_id, "result": build_sovereign_model_discovery(&prov, &live_models) }));
                }));
            }
            "providers.list" => {
                let items: Vec<Value> = PROVIDER_DESCRIPTORS.iter().filter(|d| !d.retired).map(|d| json!({
                    "id": d.id, "label": d.display_name, "wireDialect": d.wire_dialect.as_str(), "defaultModel": d.default_model, "requiresApiKey": d.requires_api_key, "envVars": d.env_vars, "credentialUrl": d.credential_url
                })).collect();
                emit_jsonl_line(
                    &stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "count": items.len(), "providers": items } }),
                );
            }
            "posture.get" | "posture.set" | "posture.step" | "receipts.list" | "turn.undo"
            | "request.preview" => {
                if method == "turn.undo" {
                    if pending_submits.load(Ordering::SeqCst) > 0
                        || legacy_turn_gate.try_lock().is_err()
                    {
                        emit_jsonl_line(
                            &stdout_lock,
                            &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "TURN_IN_PROGRESS", "message": "Cannot undo while a turn is active." } }),
                        );
                        continue;
                    }
                    spawn_turn_undo_on_lane(
                        &params,
                        req_id,
                        &engine,
                        &stdout_lock,
                        &capability_adapter,
                        &mut spawned_turns,
                    );
                } else {
                    emit_jsonl_line(
                        &stdout_lock,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "result": handle_posture_and_receipts_rpc(method, &params, &engine) }),
                    );
                }
            }
            "artifact.read" => {
                let resp =
                    build_artifact_run_response(&lock_unpoison(&state).session_runs, &params)
                        .unwrap_or_else(|| handle_files_rpc("files.read", &params, &engine));
                emit_jsonl_line(
                    &stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
                );
            }
            "workspace.branch"
            | "files.list"
            | "files.search"
            | "files.read"
            | "files.readBinary"
            | "changes.list"
            | "changes.read"
            | "git.init"
            | "git.stage"
            | "git.unstage"
            | "git.commit"
            | "git.discard"
            | "git.generateCommitMessage"
            | "git.push"
            | "git.pull"
            | "git.fetch"
            | "git.sync"
            | "git.log"
            | "git.show"
            | "git.branchList"
            | "git.checkout"
            | "git.stash"
            | "git.stashPop"
            | "git.addRemote"
            | "git.connectRepo"
            | "git.publishGitHub"
            | "git.githubStatus"
            | "git.githubSignIn" => {
                spawn_files_rpc_roundtrip_on_lane(
                    method,
                    &params,
                    req_id,
                    &engine,
                    &stdout_lock,
                    &capability_adapter,
                    &roundtrip_adapter,
                    &mut spawned_turns,
                );
            }
            "task.submit" => {
                spawned_turns.retain(|h| !h.is_finished());
                let permit = match capability_adapter.try_acquire(CapabilityLane::TurnExecution) {
                    Ok(p) => p,
                    Err(err) => {
                        emit_lane_rejection(&stdout_lock, &req_id, &err);
                        continue;
                    }
                };
                let raw_prompt = params
                    .get("text")
                    .or_else(|| parsed.get("prompt"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let (prompt, repair_launch) =
                    resolve_repair_project_prompt(&params, raw_prompt, &project_runner);
                if prompt.len() > crate::plumbing::prompt_compressor::MAX_RAW_PROMPT_BYTES {
                    emit_jsonl_line(
                        &stdout_lock,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": -32602, "message": format!("Instruction exceeds {} byte dynamic transport ceiling.", crate::plumbing::prompt_compressor::MAX_RAW_PROMPT_BYTES) } }),
                    );
                    continue;
                }
                let posture_override = params
                    .get("posture")
                    .or_else(|| params.get("mode"))
                    .and_then(|v| v.as_str())
                    .and_then(ExecutionPosture::parse_label);
                let interactive_approval = params
                    .get("interactiveApproval")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                pending_submits.fetch_add(1, Ordering::SeqCst);
                let (eng, st, out, seq, gate, pending, cap, pr, wake) = (
                    Arc::clone(&engine),
                    Arc::clone(&state),
                    Arc::clone(&stdout_lock),
                    Arc::clone(&event_seq),
                    Arc::clone(&legacy_turn_gate),
                    Arc::clone(&pending_submits),
                    Arc::clone(&capability_adapter),
                    Arc::clone(&project_runner),
                    Arc::clone(&hygiene_turn_wake),
                );
                let handle = tokio::spawn(async move {
                    let _permit = permit;
                    struct PendingGuard(Arc<AtomicUsize>, Arc<tokio::sync::Notify>);
                    impl Drop for PendingGuard {
                        fn drop(&mut self) {
                            if self.0.fetch_sub(1, Ordering::SeqCst) == 1 {
                                self.1.notify_one();
                            }
                        }
                    }
                    let _pg = PendingGuard(pending, wake);
                    let repair_ctx = repair_launch.map(|l| (Arc::clone(&pr), l));
                    execute_multiplexed_submit(
                        eng,
                        st,
                        out,
                        seq,
                        req_id,
                        ws_id,
                        sess_id,
                        is_rpc,
                        prompt,
                        posture_override,
                        interactive_approval,
                        gate,
                        repair_ctx,
                    )
                    .await;
                    cap.bump_workspace_epoch();
                });
                spawned_turns.push(handle);
            }
            other => {
                let mut session_ops = SessionOpsCtx {
                    req_id: &req_id,
                    sess_id: &sess_id,
                    is_rpc,
                    engine: &engine,
                    state: &state,
                    stdout_lock: &stdout_lock,
                    pending_submits: &pending_submits,
                    legacy_turn_gate: &legacy_turn_gate,
                    capability_adapter: &capability_adapter,
                    spawned_turns: &mut spawned_turns,
                };
                if dispatch_session_ops_rpc(other, &params, &mut session_ops) {
                    continue;
                }
                if dispatch_overlay_rpc(
                    other,
                    &params,
                    &req_id,
                    &ws_id,
                    &sess_id,
                    &engine,
                    &state,
                    &overlay_state,
                    &desktop_bridge,
                    &stdout_lock,
                    &event_seq,
                ) {
                    continue;
                }
                if dispatch_firewall_and_rewind_rpc(other, &params, &req_id, &engine, &stdout_lock)
                {
                    continue;
                }
                if dispatch_looping_rpc(other, &params, &req_id, &engine, &stdout_lock) {
                    continue;
                }
                if dispatch_orchestration_rpc(
                    other,
                    &params,
                    &req_id,
                    &ws_id,
                    &sess_id,
                    &engine,
                    &overlay_state,
                    &stdout_lock,
                    &event_seq,
                ) {
                    continue;
                }
                if dispatch_autopilot_rpc(
                    other,
                    &params,
                    &AutopilotRpcCtx {
                        req_id: &req_id,
                        ws_id: &ws_id,
                        sess_id: &sess_id,
                        engine: &engine,
                        stdout_lock: &stdout_lock,
                        event_seq: &event_seq,
                        worker_wake: &bot_worker_wake,
                    },
                ) {
                    continue;
                }
                if dispatch_direct_chat_rpc(
                    other,
                    &params,
                    &DirectChatRpcCtx {
                        req_id: &req_id,
                        ws_id: &ws_id,
                        sess_id: &sess_id,
                        engine: &engine,
                        bot_pool: &bot_pool,
                        stdout_lock: &stdout_lock,
                        event_seq: &event_seq,
                    },
                ) {
                    continue;
                }
                if dispatch_projects_rpc(
                    other,
                    &params,
                    &ProjectsRpcCtx {
                        req_id: &req_id,
                        ws_id: &ws_id,
                        sess_id: &sess_id,
                        engine: &engine,
                        bot_pool: &bot_pool,
                        stdout_lock: &stdout_lock,
                        event_seq: &event_seq,
                        worker_wake: &bot_worker_wake,
                    },
                ) {
                    continue;
                }
                if dispatch_bots_rpc(
                    other,
                    &params,
                    &req_id,
                    &ws_id,
                    &sess_id,
                    &engine,
                    &bot_pool,
                    &overlay_state,
                    &stdout_lock,
                    &event_seq,
                    &bot_worker_wake,
                ) {
                    continue;
                }
                if dispatch_worker_rpc_extended(
                    other,
                    &parsed,
                    &params,
                    &req_id,
                    &ws_id,
                    &sess_id,
                    is_rpc,
                    &engine,
                    &project_runner,
                    &state,
                    &stdout_lock,
                    &mut active_signin_cancel,
                    &legacy_turn_gate,
                    &mut spawned_turns,
                    &event_seq,
                    &pending_submits,
                    &capability_adapter,
                    &roundtrip_adapter,
                )
                .await
                {
                    break;
                }
            }
        }
    }

    hygiene_shutdown.cancel();
    desktop_bridge.detach_host("worker_shutdown");
    engine.set_desktop_bridge(None);
    if let Some(tok) = active_signin_cancel.take() {
        tok.cancel();
    }
    for tok in lock_unpoison(&state).active_cancels.values() {
        tok.cancel();
    }
    project_runner.set_state_listener(None);
    let _ = project_runner.stop();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        if let Some(h) = hygiene_task {
            let _ = h.await;
        }
        let _ = bot_worker_task.await;
        for handle in spawned_turns {
            let _ = handle.await;
        }
    })
    .await;
    let _ = engine.action_journal().flush_sync();
    let _ = engine.job_queue().flush();
    if let Some(rt) = crate::domain::interfaces::runtime_port::try_core_runtime() {
        let _ = rt.flush_joy_persistence_queue();
    }
}
