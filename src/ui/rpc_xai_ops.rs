// [LAYER: UI]
//! Multiplexed stdio JSONL RPC handlers for xAI subscription usage (`xai.usage`),
//! RFC 8628 Device Authorization (`xai.deviceStart`, `xai.devicePoll`), native tool catalog
//! (`xai.tools`), and direct native tool execution (`xai.invoke`).

use crate::core::capability_adapter::CapabilityIsolationAdapter;
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::capability_lane::CapabilityLane;
use crate::domain::types::provider_registry::canonicalize_provider_id;
use crate::domain::types::xai_tool_types::xai_native_tool_catalog;
use crate::ui::cli_presenter::Heav3nsUserConfig;
use crate::ui::rpc_lanes::emit_lane_rejection;
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Value};
use std::io;
use std::sync::{Arc, Mutex};

/// Dispatches extended xAI RPCs (`xai.usage`, `xai.deviceStart`, `xai.devicePoll`, `xai.tools`, `xai.invoke`).
pub(crate) fn dispatch_xai_extended_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    spawned_turns: &mut Vec<tokio::task::JoinHandle<()>>,
    capability_adapter: &Arc<CapabilityIsolationAdapter>,
) -> bool {
    match method {
        "xai.tools" => {
            let has_oauth = AgentEngine::default_xai_account_store().has_active_account();
            let has_env = std::env::var("XAI_API_KEY")
                .ok()
                .is_some_and(|k| !k.trim().is_empty());
            let tools = xai_native_tool_catalog();
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1,
                    "kind": "response",
                    "id": req_id,
                    "result": {
                        "configured": has_oauth || has_env,
                        "authMode": if has_oauth { "oauth-session" } else if has_env { "api-key" } else { "none" },
                        "count": tools.len(),
                        "tools": tools,
                    }
                }),
            );
            true
        }
        "xai.usage" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, req_id, &err);
                    return true;
                }
            };
            let include_csv = params
                .get("csv")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.to_string();
            let handle = tokio::spawn(async move {
                let _permit = permit;
                let store = AgentEngine::default_xai_account_store();
                match store.fetch_usage_async().await {
                    Ok(snap) => {
                        let mut res = json!({
                            "badge": snap.render_status_badge(),
                            "summary": snap.render_text(),
                            "usage": snap,
                        });
                        if include_csv {
                            res["csv"] = json!(snap.render_csv());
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
            true
        }
        "xai.deviceStart" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, req_id, &err);
                    return true;
                }
            };
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.to_string();
            let handle = tokio::spawn(async move {
                let _permit = permit;
                let store = AgentEngine::default_xai_account_store();
                match store.start_device_auth_async().await {
                    Ok(challenge) => {
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "event": "browser", "url": challenge.verification_uri }),
                        );
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": challenge }),
                        );
                    }
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
            true
        }
        "xai.devicePoll" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, req_id, &err);
                    return true;
                }
            };
            let device_code = params
                .get("deviceCode")
                .or_else(|| params.get("device_code"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.to_string();
            let handle = tokio::spawn(async move {
                let _permit = permit;
                let store = AgentEngine::default_xai_account_store();
                match store.poll_device_auth_once_async(device_code).await {
                    Ok(result) => {
                        if result.get("status").and_then(Value::as_str) == Some("approved") {
                            if let Some(mut ucfg) = Heav3nsUserConfig::load() {
                                let cur = canonicalize_provider_id(
                                    ucfg.provider.as_deref().unwrap_or(""),
                                );
                                if cur.is_empty() || cur == "xai" {
                                    ucfg.provider = Some("xai-auth".to_string());
                                    let _ = ucfg.save();
                                }
                            }
                        }
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": result }),
                        );
                    }
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
            true
        }
        "xai.completeRedirect" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, req_id, &err);
                    return true;
                }
            };
            let redirect_url = params
                .get("redirectUrl")
                .or_else(|| params.get("url"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.to_string();
            let handle = tokio::spawn(async move {
                let _permit = permit;
                let store = AgentEngine::default_xai_account_store();
                match store.complete_redirect_url_async(redirect_url).await {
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
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
            true
        }
        "xai.invoke" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::ExternalNetwork) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, req_id, &err);
                    return true;
                }
            };
            let args_map = params.as_object().cloned().unwrap_or_default();
            let cwd = engine.workspace_root().to_path_buf();
            let active_model = engine.config_snapshot().model_name;
            let out_task = Arc::clone(stdout_lock);
            let req_id_task = req_id.to_string();
            let handle = tokio::spawn(async move {
                let _permit = permit;
                let Some(client) = core_runtime().create_xai_native_client() else {
                    emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": "xAI native tools client unavailable." } }),
                    );
                    return;
                };
                match client
                    .execute_action(&args_map, &cwd, &active_model, None)
                    .await
                {
                    Ok(result) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "result": result }),
                    ),
                    Err(err) => emit_jsonl_line(
                        &out_task,
                        &json!({ "v": 1, "kind": "response", "id": req_id_task, "error": { "code": -32000, "message": err } }),
                    ),
                }
            });
            spawned_turns.push(handle);
            true
        }
        _ => false,
    }
}
