// [LAYER: UI]
use crate::core::engine::AgentEngine;
use crate::core::roundtrip_adapter::RoundtripReductionAdapter;
use crate::domain::interfaces::IProjectRunner;
use crate::plumbing::project_run_diagnostics::build_repair_prompt;
use crate::ui::worker_handlers::{emit_jsonl_line, emit_seq_event};
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex};

/// Installs a live `project.state` event forwarder on `project_runner` so the native client
/// receives immediate state transitions, detected preview URLs, readiness flips, and throttled logs.
pub(crate) fn install_project_state_push_listener(
    project_runner: &Arc<dyn IProjectRunner>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    event_seq: &Arc<AtomicI64>,
    ws_id: String,
    sess_id: String,
) {
    let out = Arc::clone(stdout_lock);
    let seq = Arc::clone(event_seq);
    project_runner.set_state_listener(Some(Arc::new(move |payload: Value| {
        emit_seq_event(
            &out,
            &seq,
            json!({
                "v": 1,
                "kind": "event",
                "workspace": ws_id,
                "session": sess_id,
                "runtime": "heav3ns-micro",
                "type": "project.state",
                "payload": payload
            }),
        );
    })));
}

/// Dispatches `project.*` control and configuration RPCs.
pub(crate) fn dispatch_project_run_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    engine: &Arc<AgentEngine>,
    project_runner: &Arc<dyn IProjectRunner>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    roundtrip_adapter: &Arc<RoundtripReductionAdapter>,
) -> bool {
    match method {
        "project.status" => {
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": project_runner.status() }),
            );
            true
        }
        "project.healing" => {
            let res = if let Some(enabled) = params.get("enabled").and_then(Value::as_bool) {
                project_runner.set_healing(enabled)
            } else {
                project_runner.status()
            };
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": res }),
            );
            true
        }
        "project.start" => {
            let target_id = params.get("id").and_then(Value::as_str).unwrap_or("");
            let rev = params.get("revision").and_then(Value::as_str);
            match project_runner.start_with_options(engine.workspace_root(), target_id, rev, params)
            {
                Ok(snap) => emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": snap }),
                ),
                Err(msg) => emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "PROJECT_START_FAILED", "message": msg } }),
                ),
            }
            true
        }
        "project.stop" => {
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": project_runner.stop() }),
            );
            true
        }
        "project.clearOutput" => {
            emit_jsonl_line(
                stdout_lock,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": project_runner.clear_output() }),
            );
            true
        }
        "project.configure" => {
            let cmd = params.get("command").and_then(Value::as_str).unwrap_or("");
            let cwd = params.get("cwd").and_then(Value::as_str).unwrap_or(".");
            let preview = params.get("preview").and_then(Value::as_str);
            match project_runner.configure(engine.workspace_root(), cmd, cwd, preview) {
                Ok(res) => {
                    roundtrip_adapter.invalidate_prefix("project.discover:");
                    emit_jsonl_line(
                        stdout_lock,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "result": res }),
                    );
                }
                Err(msg) => emit_jsonl_line(
                    stdout_lock,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "PROJECT_CONFIG_FAILED", "message": msg } }),
                ),
            }
            true
        }
        _ => false,
    }
}

/// Resolves a `task.submit` `repairProject` payload into an evidence-grounded repair prompt
/// and returns `(prompt, Some(launch_id))` when repair mode was requested.
pub(crate) fn resolve_repair_project_prompt(
    params: &Value,
    raw_prompt: String,
    project_runner: &Arc<dyn IProjectRunner>,
) -> (String, Option<String>) {
    let Some(repair_obj) = params.get("repairProject").and_then(Value::as_object) else {
        return (raw_prompt, None);
    };
    let launch = repair_obj
        .get("launch")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !raw_prompt.trim().is_empty() {
        return (raw_prompt, Some(launch));
    }
    let status = project_runner.status();
    let generated = build_repair_prompt(&status, Some(&launch));
    (generated, Some(launch))
}
