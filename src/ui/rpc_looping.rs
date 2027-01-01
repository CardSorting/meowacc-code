// [LAYER: UI]
//! JSON-RPC surface (`looping.*`) for the GEN-3 Looping Engineer (`G127`–`G139`):
//! exposes Workstreams, Active 8-Stage Cycles, Findings & Evidence Levels (`E0`–`E4`),
//! Governance Verdicts, Convergence Gate Evaluation, Documented Reopen, Knowledge Base,
//! and the live GEN-3 Founder-Independence Baseline Audit.

use crate::core::engine::AgentEngine;
use crate::core::looping_evolution::{
    CreateWorkstreamInput, ProposeCycleInput, RecordFindingInput, SubmitVerificationInput,
};
use crate::domain::types::looping_types::{FindingDisposition, ReopenTriggerKind};
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Value};
use std::io;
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

/// Dispatches `looping.*` JSON-RPC methods. Returns `true` if handled.
pub(crate) fn dispatch_looping_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
) -> bool {
    if !method.starts_with("looping.") {
        return false;
    }
    let looping = engine.looping_engineer();
    match method {
        "looping.status" => match (looping.list_workstreams(), looping.load_knowledge_base()) {
            (Ok(workstreams), Ok(kb)) => ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "workstreams": workstreams,
                    "knowledgeBase": kb,
                    "integrity": looping.verify_store_integrity(),
                }),
            ),
            (Err(e), _) | (_, Err(e)) => err_resp(stdout_lock, req_id, &e),
        },
        "looping.auditGen3" => match looping.audit_gen3_workspace_baseline() {
            Ok(audit) => ok_resp(
                stdout_lock,
                req_id,
                serde_json::to_value(audit).unwrap_or(json!({})),
            ),
            Err(e) => err_resp(stdout_lock, req_id, &e),
        },
        "looping.createWorkstream" => {
            match serde_json::from_value::<CreateWorkstreamInput>(params.clone()) {
                Ok(input) => match looping.create_workstream(input) {
                    Ok(ws) => ok_resp(
                        stdout_lock,
                        req_id,
                        serde_json::to_value(ws).unwrap_or(json!({})),
                    ),
                    Err(e) => err_resp(stdout_lock, req_id, &e),
                },
                Err(e) => err_resp(stdout_lock, req_id, &format!("Invalid workstream params: {e}")),
            }
        }
        "looping.recordFinding" => {
            let ws_id = params
                .get("workstreamId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let finding_val = params.get("finding").unwrap_or(params);
            match serde_json::from_value::<RecordFindingInput>(finding_val.clone()) {
                Ok(input) => match looping.record_finding(ws_id, input) {
                    Ok(f) => ok_resp(
                        stdout_lock,
                        req_id,
                        serde_json::to_value(f).unwrap_or(json!({})),
                    ),
                    Err(e) => err_resp(stdout_lock, req_id, &e),
                },
                Err(e) => err_resp(stdout_lock, req_id, &format!("Invalid finding params: {e}")),
            }
        }
        "looping.disposeFinding" => {
            let ws_id = params
                .get("workstreamId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let finding_id = params
                .get("findingId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let rationale = params
                .get("rationale")
                .and_then(Value::as_str)
                .unwrap_or("");
            let actor = params
                .get("actorId")
                .and_then(Value::as_str)
                .unwrap_or("studio-main");
            let disp: FindingDisposition = params
                .get("disposition")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(FindingDisposition::Open);
            match looping.dispose_finding(ws_id, finding_id, disp, rationale, actor) {
                Ok(f) => ok_resp(
                    stdout_lock,
                    req_id,
                    serde_json::to_value(f).unwrap_or(json!({})),
                ),
                Err(e) => err_resp(stdout_lock, req_id, &e),
            }
        }
        "looping.documentResidual" => {
            let ws_id = params
                .get("workstreamId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let limitation = params
                .get("limitation")
                .and_then(Value::as_str)
                .unwrap_or("");
            match looping.document_residual_limitation(ws_id, limitation) {
                Ok(ws) => ok_resp(
                    stdout_lock,
                    req_id,
                    serde_json::to_value(ws).unwrap_or(json!({})),
                ),
                Err(e) => err_resp(stdout_lock, req_id, &e),
            }
        }
        "looping.proposeCycle" => {
            let ws_id = params
                .get("workstreamId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let cycle_val = params.get("cycle").unwrap_or(params);
            match serde_json::from_value::<ProposeCycleInput>(cycle_val.clone()) {
                Ok(input) => match looping.propose_cycle(ws_id, input) {
                    Ok((cycle, verdict)) => ok_resp(
                        stdout_lock,
                        req_id,
                        json!({ "cycle": cycle, "governance": verdict }),
                    ),
                    Err(e) => err_resp(stdout_lock, req_id, &e),
                },
                Err(e) => err_resp(stdout_lock, req_id, &format!("Invalid cycle params: {e}")),
            }
        }
        "looping.verifyCycle" => {
            let ws_id = params
                .get("workstreamId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let ver_val = params.get("verification").unwrap_or(params);
            match serde_json::from_value::<SubmitVerificationInput>(ver_val.clone()) {
                Ok(input) => match looping.verify_active_cycle(ws_id, input) {
                    Ok((cycle, verdict)) => ok_resp(
                        stdout_lock,
                        req_id,
                        json!({ "cycle": cycle, "governance": verdict }),
                    ),
                    Err(e) => err_resp(stdout_lock, req_id, &e),
                },
                Err(e) => err_resp(
                    stdout_lock,
                    req_id,
                    &format!("Invalid verification params: {e}"),
                ),
            }
        }
        "looping.evaluateConvergence" => {
            let ws_id = params
                .get("workstreamId")
                .and_then(Value::as_str)
                .unwrap_or("");
            match looping.evaluate_convergence(ws_id) {
                Ok((ws, assessment)) => ok_resp(
                    stdout_lock,
                    req_id,
                    json!({ "workstream": ws, "assessment": assessment }),
                ),
                Err(e) => err_resp(stdout_lock, req_id, &e),
            }
        }
        "looping.reopen" => {
            let ws_id = params
                .get("workstreamId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let trigger: ReopenTriggerKind = params
                .get("trigger")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(ReopenTriggerKind::NewDefectEvidence);
            let evidence_ref = params
                .get("evidenceRef")
                .and_then(Value::as_str)
                .unwrap_or("");
            match looping.reopen_workstream(ws_id, trigger, evidence_ref) {
                Ok(ws) => ok_resp(
                    stdout_lock,
                    req_id,
                    serde_json::to_value(ws).unwrap_or(json!({})),
                ),
                Err(e) => err_resp(stdout_lock, req_id, &e),
            }
        }
        "looping.knowledgeBase" => match looping.load_knowledge_base() {
            Ok(kb) => ok_resp(
                stdout_lock,
                req_id,
                serde_json::to_value(kb).unwrap_or(json!({})),
            ),
            Err(e) => err_resp(stdout_lock, req_id, &e),
        },
        _ => err_resp(
            stdout_lock,
            req_id,
            &format!("Unknown looping method '{method}'"),
        ),
    }
    true
}
