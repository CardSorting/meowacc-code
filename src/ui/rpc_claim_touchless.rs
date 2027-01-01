// [LAYER: UI]
//! JSON-RPC dispatch for the Phased, Trauma-Informed, Touchless SSI Claim Workflow
//! (`keychain.claim*`). Zero plaintext or traumatic medical details are ever echoed.

use crate::core::engine::AgentEngine;
use crate::domain::types::claim_workflow_types::HelperRole;
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Value};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn ok_resp(out: &Arc<Mutex<io::Stdout>>, id: &str, result: Value) {
    emit_jsonl_line(
        out,
        &json!({ "v": 1, "kind": "response", "id": id, "result": result }),
    );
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

/// Dispatches `keychain.claim*` touchless disability-claim RPCs. Returns `true` if handled.
pub(crate) fn dispatch_touchless_claim_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
) -> bool {
    let kc = &engine.tools.agent_keychain;
    let claim_id = params
        .get("claimId")
        .and_then(Value::as_str)
        .unwrap_or("ssi-default");

    match method {
        "keychain.claimStartOrResume" => {
            let portal_url = params
                .get("portalUrl")
                .or_else(|| params.get("url"))
                .and_then(Value::as_str)
                .unwrap_or("https://www.ssa.gov/ssi");
            let helper_role = params
                .get("helperRole")
                .and_then(Value::as_str)
                .map(HelperRole::from_slug)
                .unwrap_or(HelperRole::SelfApplicant);
            let calm_mode = params
                .get("calmMode")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            match kc.start_or_resume_touchless_claim(claim_id, portal_url, helper_role, calm_mode) {
                Ok(report) => ok_resp(
                    stdout_lock,
                    req_id,
                    serde_json::to_value(report).unwrap_or(json!({})),
                ),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.claimStatus" => {
            match kc.touchless_claim_status(claim_id) {
                Ok(report) => ok_resp(
                    stdout_lock,
                    req_id,
                    serde_json::to_value(report).unwrap_or(json!({})),
                ),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.claimSweepDocs" => {
            let raw_dir = params
                .get("folderPath")
                .or_else(|| params.get("path"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if raw_dir.trim().is_empty() {
                err_resp(stdout_lock, req_id, "keychain.claimSweepDocs requires 'folderPath'");
                return true;
            }
            let bot_id = params.get("botId").and_then(Value::as_str).unwrap_or("studio-main");
            let session_id = params.get("sessionId").and_then(Value::as_str).unwrap_or("default");
            let folder = if PathBuf::from(raw_dir).is_absolute() {
                PathBuf::from(raw_dir)
            } else {
                engine.workspace_root.join(raw_dir)
            };
            match kc.sweep_claim_documents_folder(claim_id, &folder, bot_id, session_id) {
                Ok(res) => ok_resp(stdout_lock, req_id, res),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.claimDeferField" => {
            let field_kind = params.get("fieldKind").and_then(Value::as_str).unwrap_or("");
            if field_kind.trim().is_empty() {
                err_resp(stdout_lock, req_id, "keychain.claimDeferField requires 'fieldKind'");
                return true;
            }
            match kc.defer_claim_field(claim_id, field_kind) {
                Ok(report) => ok_resp(
                    stdout_lock,
                    req_id,
                    serde_json::to_value(report).unwrap_or(json!({})),
                ),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.claimCheckNoRepeat" => {
            let field_kind = params.get("fieldKind").and_then(Value::as_str).unwrap_or("");
            match kc.check_question_not_repeated(claim_id, field_kind) {
                Ok(()) => ok_resp(stdout_lock, req_id, json!({ "allowedToAsk": true, "fieldKind": field_kind })),
                Err(msg) => ok_resp(
                    stdout_lock,
                    req_id,
                    json!({ "allowedToAsk": false, "fieldKind": field_kind, "reason": msg }),
                ),
            }
            true
        }
        "keychain.claimRecordStaged" => {
            let field_ids: Vec<String> = params
                .get("fieldIds")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            match kc.record_staged_claim_fields(claim_id, &field_ids) {
                Ok(report) => ok_resp(
                    stdout_lock,
                    req_id,
                    serde_json::to_value(report).unwrap_or(json!({})),
                ),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        _ => false,
    }
}
