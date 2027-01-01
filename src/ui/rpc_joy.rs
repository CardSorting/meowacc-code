// [LAYER: UI]
//! Dedicated non-blocking stdio JSON-RPC handlers for native `MEOW-JOY` operations:
//! `ci_gate.run`, `joy.check`, `joy.docsCheck`, `joy.trust`, `joy.doctor`, `joy.init`,
//! `joy.visual`, `joy.skills`, `joy.heal`, `joy.explain`, `joy.arch`, `joy.sweep`.
//! Heavy workspace I/O runs on `CapabilityLane::WorkspaceIo`; fast lookups (`joy.explain`, `joy.skills` list/get, `joy.trust` rules) run on `CapabilityLane::Control`.

use crate::core::capability_adapter::CapabilityIsolationAdapter;
use crate::core::engine::AgentEngine;
use crate::core::joy_tools::dispatch_meow_joy_tool;
use crate::domain::interfaces::ICapabilityIsolationAdapter;
use crate::domain::types::capability_lane::CapabilityLane;
use crate::ui::rpc_lanes::emit_lane_rejection;
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Map, Value};
use std::io;
use std::sync::{Arc, Mutex};
use tokio::task::JoinHandle;

fn params_as_map(params: &Value) -> Map<String, Value> {
    params.as_object().cloned().unwrap_or_default()
}

fn extract_scope_paths(params: &Value) -> Vec<String> {
    let mut out: Vec<String> = params
        .get("scope")
        .or_else(|| params.get("paths"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if out.is_empty() {
        if let Some(csv) = params.get("scope").and_then(Value::as_str) {
            out.extend(
                csv.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            );
        }
    }
    out
}

struct JoyControlCall {
    proto_method: &'static str,
    params: Value,
    err_code: &'static str,
}

fn dispatch_control_joy_rpc(
    call: JoyControlCall,
    req_id: String,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    capability_adapter: &Arc<CapabilityIsolationAdapter>,
    spawned_turns: &mut Vec<JoinHandle<()>>,
) {
    let JoyControlCall {
        proto_method,
        params,
        err_code,
    } = call;
    let permit = match capability_adapter.try_acquire(CapabilityLane::Control) {
        Ok(p) => p,
        Err(err) => {
            emit_lane_rejection(stdout_lock, &req_id, &err);
            return;
        }
    };
    let joy = engine.joy_engine();
    let out = Arc::clone(stdout_lock);
    spawned_turns.push(tokio::spawn(async move {
        let _permit = permit;
        let res = tokio::task::spawn_blocking(move || joy.invoke(proto_method, params)).await;
        match res {
            Ok(Ok(result)) => emit_jsonl_line(
                &out,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": result }),
            ),
            Ok(Err(msg)) => emit_jsonl_line(
                &out,
                &json!({
                    "v": 1, "kind": "response", "id": req_id,
                    "error": { "code": err_code, "message": msg }
                }),
            ),
            Err(join_err) => emit_jsonl_line(
                &out,
                &json!({
                    "v": 1, "kind": "response", "id": req_id,
                    "error": { "code": "MEOW_JOY_JOIN_ERROR", "message": join_err.to_string() }
                }),
            ),
        }
    }));
}

fn resolve_pressure_action_name(sub: &str) -> &'static str {
    match sub {
        "status" | "pressure_status" | "pressure.status" => "pressure_status",
        "list" | "pressure_list" | "pressure.list" => "pressure_list",
        "scenario" | "pressure_scenario" | "pressure.scenario" => "pressure_scenario",
        "tribunal" | "pressure_tribunal" | "pressure.tribunal" => "pressure_tribunal",
        "finding" | "pressure_finding" | "pressure.finding" => "pressure_finding",
        "dispose" | "pressure_dispose" | "pressure.dispose" => "pressure_dispose",
        "verify" | "pressure_verify" | "pressure.verify" => "pressure_verify",
        "recursive" | "pressure_recursive" | "pressure.recursive" => "pressure_recursive",
        "ceiling" | "pressure_ceiling" | "pressure.ceiling" => "pressure_ceiling",
        "gate" | "pressure_gate" | "pressure.gate" => "pressure_gate",
        "terminate" | "pressure_terminate" | "pressure.terminate" => "pressure_terminate",
        "dossier" | "pressure_dossier" | "pressure.dossier" => "pressure_dossier",
        "deploy" | "pressure_deploy" | "pressure.deploy" => "pressure_deploy",
        _ => "pressure_invoke",
    }
}

/// Dispatches `ci_gate.run` and `joy.*` JSON-RPC methods onto `CapabilityLane::WorkspaceIo`.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_joy_rpc(
    method: &str,
    params: &Value,
    req_id: String,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    capability_adapter: &Arc<CapabilityIsolationAdapter>,
    spawned_turns: &mut Vec<JoinHandle<()>>,
) {
    spawned_turns.retain(|h| !h.is_finished());

    if method == "joy.skills" {
        let sub = params
            .get("action")
            .or_else(|| params.get("subcommand"))
            .and_then(Value::as_str)
            .unwrap_or("list")
            .trim()
            .to_ascii_lowercase();
        if !matches!(sub.as_str(), "deploy" | "skills_deploy" | "skills.deploy") {
            let permit = match capability_adapter.try_acquire(CapabilityLane::Control) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, &req_id, &err);
                    return;
                }
            };
            let proto_method = match sub.as_str() {
                "get" | "show" | "skills_get" | "skills.get" => "skills.get",
                _ => "skills.list",
            };
            let p_clone = params.clone();
            let joy = engine.joy_engine();
            let out = Arc::clone(stdout_lock);
            spawned_turns.push(tokio::spawn(async move {
                let _permit = permit;
                let res = tokio::task::spawn_blocking(move || joy.invoke(proto_method, p_clone)).await;
                match res {
                    Ok(Ok(result)) => emit_jsonl_line(
                        &out,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "result": result }),
                    ),
                    Ok(Err(msg)) => emit_jsonl_line(
                        &out,
                        &json!({
                            "v": 1, "kind": "response", "id": req_id,
                            "error": { "code": "MEOW_JOY_SKILL_ERROR", "message": msg }
                        }),
                    ),
                    Err(join_err) => emit_jsonl_line(
                        &out,
                        &json!({
                            "v": 1, "kind": "response", "id": req_id,
                            "error": { "code": "MEOW_JOY_JOIN_ERROR", "message": join_err.to_string() }
                        }),
                    ),
                }
            }));
            return;
        }
    }

    if method == "joy.trust"
        && matches!(
            params
                .get("action")
                .or_else(|| params.get("subcommand"))
                .and_then(Value::as_str)
                .unwrap_or("scan")
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "rules" | "trust_rules" | "trust.rules"
        )
    {
        let permit = match capability_adapter.try_acquire(CapabilityLane::Control) {
            Ok(p) => p,
            Err(err) => {
                emit_lane_rejection(stdout_lock, &req_id, &err);
                return;
            }
        };
        let p_clone = params.clone();
        let joy = engine.joy_engine();
        let out = Arc::clone(stdout_lock);
        spawned_turns.push(tokio::spawn(async move {
            let _permit = permit;
            let res = tokio::task::spawn_blocking(move || joy.invoke("trust.rules", p_clone)).await;
            match res {
                Ok(Ok(result)) => emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": result }),
                ),
                Ok(Err(msg)) => emit_jsonl_line(
                    &out,
                    &json!({
                        "v": 1, "kind": "response", "id": req_id,
                        "error": { "code": "MEOW_JOY_TRUST_ERROR", "message": msg }
                    }),
                ),
                Err(join_err) => emit_jsonl_line(
                    &out,
                    &json!({
                        "v": 1, "kind": "response", "id": req_id,
                        "error": { "code": "MEOW_JOY_JOIN_ERROR", "message": join_err.to_string() }
                    }),
                ),
            }
        }));
        return;
    }

    if method == "joy.cache" {
        let sub = params
            .get("action")
            .or_else(|| params.get("subcommand"))
            .and_then(Value::as_str)
            .unwrap_or("stats")
            .trim()
            .to_ascii_lowercase();
        let proto = match sub.as_str() {
            "clear" | "cache_clear" | "cache.clear" => "cache.clear",
            _ => "cache.stats",
        };
        dispatch_control_joy_rpc(
            JoyControlCall {
                proto_method: proto,
                params: params.clone(),
                err_code: "MEOW_JOY_CACHE_ERROR",
            },
            req_id,
            engine,
            stdout_lock,
            capability_adapter,
            spawned_turns,
        );
        return;
    }

    if method == "joy.pressure" {
        let sub = params
            .get("action")
            .or_else(|| params.get("subcommand"))
            .and_then(Value::as_str)
            .unwrap_or("invoke")
            .trim()
            .to_ascii_lowercase();
        let fast_proto = match sub.as_str() {
            "status" | "pressure_status" | "pressure.status" => Some("pressure.status"),
            "list" | "pressure_list" | "pressure.list" => Some("pressure.list"),
            "gate" | "pressure_gate" | "pressure.gate" => Some("pressure.gate"),
            "dossier" | "pressure_dossier" | "pressure.dossier" => Some("pressure.dossier"),
            _ => None,
        };
        if let Some(proto_method) = fast_proto {
            dispatch_control_joy_rpc(
                JoyControlCall {
                    proto_method,
                    params: params.clone(),
                    err_code: "MEOW_JOY_PRESSURE_ERROR",
                },
                req_id,
                engine,
                stdout_lock,
                capability_adapter,
                spawned_turns,
            );
            return;
        }
    }

    if method == "joy.explain" {
        let code = params
            .get("code")
            .or_else(|| params.get("query"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if code.is_empty() {
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1, "kind": "response", "id": req_id,
                    "error": { "code": "INVALID_PARAMS", "message": "Missing 'code' parameter (e.g. 'SPI-112' or 'ZENITH')" }
                }),
            );
            return;
        }
        let permit = match capability_adapter.try_acquire(CapabilityLane::Control) {
            Ok(p) => p,
            Err(err) => {
                emit_lane_rejection(stdout_lock, &req_id, &err);
                return;
            }
        };
        let joy = engine.joy_engine();
        let out = Arc::clone(stdout_lock);
        spawned_turns.push(tokio::spawn(async move {
            let _permit = permit;
            let res = tokio::task::spawn_blocking(move || {
                joy.invoke("explain", json!({ "code": code }))
            })
            .await;
            match res {
                Ok(Ok(result)) => emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": result }),
                ),
                Ok(Err(msg)) => emit_jsonl_line(
                    &out,
                    &json!({
                        "v": 1, "kind": "response", "id": req_id,
                        "error": { "code": "UNKNOWN_RULE", "message": msg }
                    }),
                ),
                Err(join_err) => emit_jsonl_line(
                    &out,
                    &json!({
                        "v": 1, "kind": "response", "id": req_id,
                        "error": { "code": "MEOW_JOY_JOIN_ERROR", "message": join_err.to_string() }
                    }),
                ),
            }
        }));
        return;
    }

    let permit = match capability_adapter.try_acquire(CapabilityLane::WorkspaceIo) {
        Ok(p) => p,
        Err(err) => {
            emit_lane_rejection(stdout_lock, &req_id, &err);
            return;
        }
    };

    if method == "ci_gate.run" {
        let theme = params
            .get("theme")
            .and_then(Value::as_str)
            .map(String::from);
        let phase = params
            .get("phase")
            .and_then(Value::as_str)
            .map(String::from);
        let scope = extract_scope_paths(params);
        let eng = Arc::clone(engine);
        let out = Arc::clone(stdout_lock);
        spawned_turns.push(tokio::spawn(async move {
            let _permit = permit;
            match tokio::task::spawn_blocking(move || {
                eng.run_ci_gate_with_options(theme.as_deref(), phase.as_deref(), &scope)
            })
            .await
            {
                Ok(receipt) => emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": receipt }),
                ),
                Err(join_err) => emit_jsonl_line(
                    &out,
                    &json!({
                        "v": 1, "kind": "response", "id": req_id,
                        "error": { "code": "CI_GATE_JOIN_ERROR", "message": join_err.to_string() }
                    }),
                ),
            }
        }));
        return;
    }

    let mut args = params_as_map(params);
    let action_name = match method {
        "joy.check" => "check".to_string(),
        "joy.docsCheck" => "docs_check".to_string(),
        "joy.doctor" => "doctor".to_string(),
        "joy.init" => "init".to_string(),
        "joy.skills" => "skills_deploy".to_string(),
        "joy.trust" => {
            let sub = params
                .get("action")
                .or_else(|| params.get("subcommand"))
                .and_then(Value::as_str)
                .unwrap_or("scan")
                .trim()
                .to_ascii_lowercase();
            match sub.as_str() {
                "diff" | "trust_diff" | "trust.diff" => "trust_diff".to_string(),
                "review" | "zenith-review" | "zenith_review" | "trust_zenith_review"
                | "trust.zenith-review" => "trust_zenith_review".to_string(),
                "report" | "trust_report" | "trust.report" => "trust_report".to_string(),
                "ledger" | "trust_ledger" | "trust.ledger" => "trust_ledger".to_string(),
                "verify" | "trust_verify" | "trust.verify" => "trust_verify".to_string(),
                "decide" | "trust_decide" | "trust.decide" => "trust_decide".to_string(),
                "deploy" | "trust_deploy" | "trust.deploy" => "trust_deploy".to_string(),
                _ => "trust_scan".to_string(),
            }
        }
        "joy.pressure" => {
            let sub = params
                .get("action")
                .or_else(|| params.get("subcommand"))
                .and_then(Value::as_str)
                .unwrap_or("invoke")
                .trim()
                .to_ascii_lowercase();
            resolve_pressure_action_name(&sub).to_string()
        }
        "joy.visual" => {
            let sub = params
                .get("action")
                .or_else(|| params.get("subcommand"))
                .and_then(Value::as_str)
                .unwrap_or("plan")
                .trim()
                .to_ascii_lowercase();
            match sub.as_str() {
                "render" | "visual_render" => "visual_render".to_string(),
                "sweep" | "visual_sweep" => "visual_sweep".to_string(),
                "verify" | "verify-archive" | "verify_archive" | "visual_verify_archive" => {
                    "visual_verify_archive".to_string()
                }
                _ => "visual_plan".to_string(),
            }
        }
        "joy.heal" => "heal".to_string(),
        "joy.arch" => {
            let sub = params
                .get("action")
                .or_else(|| params.get("subcommand"))
                .and_then(Value::as_str)
                .unwrap_or("baseline")
                .trim()
                .to_ascii_lowercase();
            if sub.starts_with("arch_") {
                sub
            } else {
                format!("arch_{sub}")
            }
        }
        "joy.sweep" => {
            let sub = params
                .get("action")
                .or_else(|| params.get("subcommand"))
                .and_then(Value::as_str)
                .unwrap_or("scan")
                .trim()
                .to_ascii_lowercase();
            if sub.starts_with("sweep_") {
                sub
            } else {
                format!("sweep_{sub}")
            }
        }
        _ => {
            emit_jsonl_line(
                stdout_lock,
                &json!({
                    "v": 1, "kind": "response", "id": req_id,
                    "error": { "code": "UNKNOWN_METHOD", "message": format!("Unsupported joy RPC method '{method}'") }
                }),
            );
            return;
        }
    };
    args.insert("action".to_string(), Value::String(action_name.clone()));

    let is_mutating_joy = (action_name == "heal"
        && !args.get("dryRun").and_then(Value::as_bool).unwrap_or(true))
        || matches!(
            action_name.as_str(),
            "visual_render" | "init" | "skills_deploy" | "trust_deploy" | "pressure_deploy"
        )
        || (action_name == "visual_sweep"
            && args.get("apply").and_then(Value::as_bool).unwrap_or(false));
    let root = engine.workspace_root().to_path_buf();
    let joy = engine.joy_engine();
    let out = Arc::clone(stdout_lock);
    let cap = Arc::clone(capability_adapter);

    spawned_turns.push(tokio::spawn(async move {
        let _permit = permit;
        let res =
            tokio::task::spawn_blocking(move || dispatch_meow_joy_tool(&args, &root, joy.as_ref()))
                .await;
        match res {
            Ok(Ok((payload, _))) => {
                if is_mutating_joy {
                    cap.bump_workspace_epoch();
                }
                emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": payload }),
                );
            }
            Ok(Err(err)) => emit_jsonl_line(
                &out,
                &json!({
                    "v": 1, "kind": "response", "id": req_id,
                    "error": { "code": "MEOW_JOY_ERROR", "message": err }
                }),
            ),
            Err(join_err) => emit_jsonl_line(
                &out,
                &json!({
                    "v": 1, "kind": "response", "id": req_id,
                    "error": { "code": "MEOW_JOY_JOIN_ERROR", "message": join_err.to_string() }
                }),
            ),
        }
    }));
}

#[cfg(test)]
mod tests {
    use crate::ui::rpc_dispatch::{build_hello_response, build_spider_check_multi_response};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn test_meow_joy_hello_and_spider_rpc_interop() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "heav3ns-rpc-joy-interop-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(dir.join("src/domain")).expect("mkdir");
        fs::write(dir.join("src/domain/order.rs"), "pub struct Order;\n").expect("seed rs");

        let hello = build_hello_response("ws-1", "sess-1", &dir);
        assert!(hello["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "meow-joy-native-v1"));
        let spider_rpc =
            build_spider_check_multi_response(&dir, &["src/domain/order.rs".into()]);
        assert_eq!(spider_rpc["version"], 1);
        assert_eq!(spider_rpc["outcome"], "findings");
        assert!(spider_rpc["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["rule"] == "SPI-100"));

        let _ = fs::remove_dir_all(&dir);
    }
}
