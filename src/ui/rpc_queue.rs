// [LAYER: UI]
//! JSON-RPC dispatch for the BroccoliQueue durable priority-FIFO job engine (`queue.*`).

use crate::core::engine::AgentEngine;
use crate::core::queue_orchestrator::dispatch_queue_control_action;
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Map, Value};
use std::io;
use std::sync::{Arc, Mutex};

/// Handles `queue.*` JSON-RPC requests cleanly through `AgentEngine::job_queue()`.
pub(crate) fn dispatch_queue_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
) -> bool {
    let action = match method {
        "queue.overview" | "queue.status" => "overview",
        "queue.create" => "create_queue",
        "queue.add" => "add",
        "queue.addBulk" => "add_bulk",
        "queue.claim" => "claim",
        "queue.claimFair" => "claim_fair",
        "queue.heartbeat" => "heartbeat",
        "queue.complete" => "complete",
        "queue.completeBatch" => "complete_batch",
        "queue.fail" => "fail",
        "queue.failBatch" => "fail_batch",
        "queue.recoverExpired" => "recover_expired",
        "queue.promoteDue" => "promote_due",
        "queue.pause" => "pause",
        "queue.resume" => "resume",
        "queue.retry" => "retry",
        "queue.retryFailed" => "retry_failed",
        "queue.cancel" => "cancel",
        "queue.delete" => "delete",
        "queue.prune" => "prune",
        "queue.getJob" => "get_job",
        "queue.listJobs" => "list_jobs",
        "queue.acquireLock" => "acquire_lock",
        "queue.heartbeatLock" => "heartbeat_lock",
        "queue.releaseLock" => "release_lock",
        "queue.listLocks" => "list_locks",
        "queue.audit" => "audit_and_heal",
        _ => return false,
    };

    let mut map = params.as_object().cloned().unwrap_or_else(Map::new);
    map.insert("action".to_string(), Value::String(action.to_string()));

    match dispatch_queue_control_action(engine.job_queue().as_ref(), &map) {
        Ok((result, _)) => emit_jsonl_line(
            stdout_lock,
            &json!({ "v": 1, "kind": "response", "id": req_id, "result": result }),
        ),
        Err(msg) => emit_jsonl_line(
            stdout_lock,
            &json!({
                "v": 1,
                "kind": "response",
                "id": req_id,
                "error": { "code": -32000, "message": msg }
            }),
        ),
    }
    true
}
