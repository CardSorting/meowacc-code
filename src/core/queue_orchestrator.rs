// [LAYER: CORE]
//! Use-case orchestration for the `queue_control` built-in tool and JSON-RPC queue requests,
//! operating exclusively against the pure `IJobQueue` domain interface (0% concrete infrastructure imports).

use crate::domain::interfaces::IJobQueue;
use crate::domain::types::queue_ops_types::{QueueAddItem, QueueJobQuery};
use crate::domain::types::queue_types::{
    QueueBackoffKind, QueueBackoffOptions, QueueJobOptions, QueueJobState,
};
use serde_json::{json, Map, Value};

pub fn parse_job_options(obj: &Map<String, Value>) -> QueueJobOptions {
    let mut opts = QueueJobOptions::default();
    if let Some(p) = obj.get("priority").and_then(Value::as_i64) {
        opts.priority = p.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    }
    if let Some(d) = obj.get("delayMs").and_then(Value::as_u64) {
        opts.delay_ms = d;
    }
    if let Some(a) = obj.get("attempts").and_then(Value::as_u64) {
        opts.attempts = a.clamp(1, 1_000) as u32;
    }
    if let Some(bo) = obj.get("backoff").and_then(Value::as_object) {
        let kind = match bo.get("type").and_then(Value::as_str).unwrap_or("exponential") {
            "fixed" => QueueBackoffKind::Fixed,
            _ => QueueBackoffKind::Exponential,
        };
        let delay_ms = bo.get("delayMs").and_then(Value::as_u64).unwrap_or(1_000);
        let max_delay_ms = bo.get("maxDelayMs").and_then(Value::as_u64).unwrap_or(60_000);
        let jitter_pct = bo.get("jitterPct").and_then(Value::as_u64).unwrap_or(10).min(50) as u8;
        opts.backoff = QueueBackoffOptions {
            kind,
            delay_ms,
            max_delay_ms,
            jitter_pct,
        };
    }
    if let Some(k) = obj.get("idempotencyKey").and_then(Value::as_str) {
        if !k.is_empty() {
            opts.idempotency_key = Some(k.to_string());
        }
    }
    if let Some(g) = obj.get("groupKey").and_then(Value::as_str) {
        if !g.is_empty() {
            opts.group_key = Some(g.to_string());
        }
    }
    opts
}

pub fn parse_job_query(obj: &Map<String, Value>) -> Result<QueueJobQuery, String> {
    let queue_name = obj
        .get("queueName")
        .or_else(|| obj.get("queue"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let states = if let Some(arr) = obj.get("states").and_then(Value::as_array) {
        let mut parsed = Vec::new();
        for v in arr {
            if let Some(s) = v.as_str() {
                let st = QueueJobState::from_slug(s)
                    .ok_or_else(|| format!("QUEUE_STATE_INVALID: unknown state '{s}'"))?;
                parsed.push(st);
            }
        }
        Some(parsed)
    } else if let Some(single) = obj.get("state").and_then(Value::as_str) {
        if single.is_empty() {
            None
        } else {
            let st = QueueJobState::from_slug(single)
                .ok_or_else(|| format!("QUEUE_STATE_INVALID: unknown state '{single}'"))?;
            Some(vec![st])
        }
    } else {
        None
    };
    let limit = obj.get("limit").and_then(Value::as_u64).map(|n| n as usize);
    let offset = obj.get("offset").and_then(Value::as_u64).map(|n| n as usize);
    let before_id = obj
        .get("beforeId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    Ok(QueueJobQuery {
        queue_name,
        states,
        limit,
        offset,
        before_id,
    })
}

/// Executes any `queue_control` action against `IJobQueue`, returning `(result_json, mutated)`.
pub fn dispatch_queue_control_action(
    queue: &dyn IJobQueue,
    args: &Map<String, Value>,
) -> Result<(Value, bool), String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("overview")
        .trim()
        .to_ascii_lowercase();
    let qname = args
        .get("queueName")
        .or_else(|| args.get("queue"))
        .and_then(Value::as_str)
        .unwrap_or("default");

    match action.as_str() {
        "overview" | "status" => {
            let ov = queue.overview();
            Ok((serde_json::to_value(ov).unwrap_or(json!({})), false))
        }
        "create_queue" | "create" => {
            let paused = args.get("paused").and_then(Value::as_bool).unwrap_or(false);
            let summary = queue.create_queue(qname, paused)?;
            Ok((serde_json::to_value(summary).unwrap_or(json!({})), true))
        }
        "add" | "enqueue" => {
            let data = args.get("data").cloned().unwrap_or(json!({}));
            let opts = args
                .get("options")
                .and_then(Value::as_object)
                .map(parse_job_options)
                .unwrap_or_else(|| parse_job_options(args));
            let job = queue.add(qname, data, opts)?;
            Ok((serde_json::to_value(job).unwrap_or(json!({})), true))
        }
        "add_bulk" | "enqueue_bulk" => {
            let raw_items = args
                .get("items")
                .and_then(Value::as_array)
                .ok_or("Missing 'items' array for add_bulk")?;
            let mut items = Vec::with_capacity(raw_items.len());
            for entry in raw_items {
                let obj = entry
                    .as_object()
                    .ok_or("Each add_bulk item must be an object")?;
                let name = obj
                    .get("queueName")
                    .or_else(|| obj.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or(qname)
                    .to_string();
                let data = obj.get("data").cloned().unwrap_or(json!({}));
                let opts = obj
                    .get("options")
                    .and_then(Value::as_object)
                    .map(parse_job_options)
                    .unwrap_or_else(|| parse_job_options(obj));
                items.push(QueueAddItem {
                    queue_name: name,
                    data,
                    options: opts,
                });
            }
            let jobs = queue.add_bulk(items)?;
            Ok((json!({ "count": jobs.len(), "jobs": jobs }), true))
        }
        "claim" | "claim_ready" => {
            let worker_id = args
                .get("workerId")
                .and_then(Value::as_str)
                .unwrap_or("heav3ns-agent");
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;
            let lease_ms = args
                .get("leaseDurationMs")
                .and_then(Value::as_u64)
                .unwrap_or(30_000);
            let claimed = queue.claim_ready(qname, worker_id, limit, lease_ms)?;
            Ok((json!({ "count": claimed.len(), "claimed": claimed }), !claimed.is_empty()))
        }
        "claim_fair" => {
            let worker_id = args
                .get("workerId")
                .and_then(Value::as_str)
                .unwrap_or("heav3ns-agent");
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;
            let lease_ms = args
                .get("leaseDurationMs")
                .and_then(Value::as_u64)
                .unwrap_or(30_000);
            let claimed = queue.claim_fair(worker_id, limit, lease_ms)?;
            Ok((json!({ "count": claimed.len(), "claimed": claimed }), !claimed.is_empty()))
        }
        "heartbeat" | "renew_lease" => {
            let id = args.get("id").and_then(Value::as_str).ok_or("Missing 'id'")?;
            let token = args
                .get("token")
                .and_then(Value::as_str)
                .ok_or("Missing 'token'")?;
            let lease_ms = args
                .get("leaseDurationMs")
                .and_then(Value::as_u64)
                .unwrap_or(30_000);
            let renewed = queue.renew_lease(id, token, lease_ms)?;
            Ok((json!({ "renewed": renewed, "id": id }), renewed))
        }
        "complete" | "complete_claim" => {
            let id = args.get("id").and_then(Value::as_str).ok_or("Missing 'id'")?;
            let token = args
                .get("token")
                .and_then(Value::as_str)
                .ok_or("Missing 'token'")?;
            let result = args.get("result").cloned();
            let ok = queue.complete_claim(id, token, result)?;
            Ok((json!({ "completed": ok, "id": id }), ok))
        }
        "complete_batch" => {
            let raw = args
                .get("items")
                .and_then(Value::as_array)
                .ok_or("Missing 'items' array for complete_batch")?;
            let mut batch = Vec::with_capacity(raw.len());
            for entry in raw {
                let obj = entry.as_object().ok_or("Each item must be an object")?;
                let id = obj.get("id").and_then(Value::as_str).ok_or("Missing 'id'")?;
                let token = obj.get("token").and_then(Value::as_str).ok_or("Missing 'token'")?;
                batch.push((id.to_string(), token.to_string(), obj.get("result").cloned()));
            }
            let settled = queue.complete_batch(&batch)?;
            Ok((json!({ "completed": settled }), settled > 0))
        }
        "fail" | "fail_claim" => {
            let id = args.get("id").and_then(Value::as_str).ok_or("Missing 'id'")?;
            let token = args
                .get("token")
                .and_then(Value::as_str)
                .ok_or("Missing 'token'")?;
            let err_name = args
                .get("errorName")
                .and_then(Value::as_str)
                .unwrap_or("JobError");
            let err_msg = args
                .get("errorMessage")
                .or_else(|| args.get("error"))
                .and_then(Value::as_str)
                .unwrap_or("Job failed");
            let err_code = args
                .get("errorCode")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let ok = queue.fail_claim(id, token, err_name, err_msg, err_code)?;
            Ok((json!({ "failed": ok, "id": id }), ok))
        }
        "fail_batch" => {
            let raw = args
                .get("items")
                .and_then(Value::as_array)
                .ok_or("Missing 'items' array for fail_batch")?;
            let mut batch = Vec::with_capacity(raw.len());
            for entry in raw {
                let obj = entry.as_object().ok_or("Each item must be an object")?;
                let id = obj.get("id").and_then(Value::as_str).ok_or("Missing 'id'")?;
                let token = obj.get("token").and_then(Value::as_str).ok_or("Missing 'token'")?;
                let name = obj.get("errorName").and_then(Value::as_str).unwrap_or("JobError");
                let msg = obj
                    .get("errorMessage")
                    .or_else(|| obj.get("error"))
                    .and_then(Value::as_str)
                    .unwrap_or("Job failed");
                let code = obj.get("errorCode").and_then(Value::as_str).map(ToString::to_string);
                batch.push((id.to_string(), token.to_string(), name.to_string(), msg.to_string(), code));
            }
            let settled = queue.fail_batch(&batch)?;
            Ok((json!({ "failed": settled }), settled > 0))
        }
        "acquire_lock" => {
            let resource = args.get("resource").and_then(Value::as_str).ok_or("Missing 'resource'")?;
            let owner = args.get("owner").and_then(Value::as_str).unwrap_or("heav3ns-agent");
            let ttl_ms = args.get("ttlMs").and_then(Value::as_u64).unwrap_or(30_000);
            let lock = queue.acquire_lock(resource, owner, ttl_ms)?;
            Ok((json!({ "acquired": lock.is_some(), "lock": lock }), lock.is_some()))
        }
        "heartbeat_lock" => {
            let resource = args.get("resource").and_then(Value::as_str).ok_or("Missing 'resource'")?;
            let owner = args.get("owner").and_then(Value::as_str).unwrap_or("heav3ns-agent");
            let token = args.get("token").and_then(Value::as_str).ok_or("Missing 'token'")?;
            let ttl_ms = args.get("ttlMs").and_then(Value::as_u64).unwrap_or(30_000);
            let ok = queue.heartbeat_lock(resource, owner, token, ttl_ms)?;
            Ok((json!({ "renewed": ok, "resource": resource }), ok))
        }
        "release_lock" => {
            let resource = args.get("resource").and_then(Value::as_str).ok_or("Missing 'resource'")?;
            let owner = args.get("owner").and_then(Value::as_str).unwrap_or("heav3ns-agent");
            let token = args.get("token").and_then(Value::as_str).ok_or("Missing 'token'")?;
            let ok = queue.release_lock(resource, owner, token)?;
            Ok((json!({ "released": ok, "resource": resource }), ok))
        }
        "list_locks" => {
            let locks = queue.list_locks();
            Ok((json!({ "count": locks.len(), "locks": locks }), false))
        }
        "audit" | "audit_and_heal" => {
            let report = queue.audit_and_heal()?;
            Ok((serde_json::to_value(report).unwrap_or(json!({})), true))
        }
        "recover_expired" => {
            let qopt = args
                .get("queueName")
                .or_else(|| args.get("queue"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(64) as usize;
            let recovered = queue.recover_expired(qopt, limit)?;
            Ok((json!({ "recovered": recovered }), recovered > 0))
        }
        "promote_due" => {
            let qopt = args
                .get("queueName")
                .or_else(|| args.get("queue"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let promoted = queue.promote_due(qopt)?;
            Ok((json!({ "promoted": promoted }), promoted > 0))
        }
        "pause" => {
            let changed = queue.pause(qname)?;
            Ok((json!({ "queueName": qname, "paused": true, "changed": changed }), changed))
        }
        "resume" => {
            let changed = queue.resume(qname)?;
            Ok((json!({ "queueName": qname, "paused": false, "changed": changed }), changed))
        }
        "retry" => {
            let id = args.get("id").and_then(Value::as_str).ok_or("Missing 'id'")?;
            let delay_ms = args.get("delayMs").and_then(Value::as_u64).unwrap_or(0);
            let (retried, job) = queue.retry(id, delay_ms)?;
            Ok((json!({ "retried": retried, "job": job }), retried))
        }
        "retry_failed" | "retry_failed_batch" => {
            let qopt = args
                .get("queueName")
                .or_else(|| args.get("queue"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
            let delay_ms = args.get("delayMs").and_then(Value::as_u64).unwrap_or(0);
            let retried = queue.retry_failed_batch(qopt, limit, delay_ms)?;
            Ok((json!({ "retried": retried }), retried > 0))
        }
        "cancel" => {
            let id = args.get("id").and_then(Value::as_str).ok_or("Missing 'id'")?;
            let cancelled = queue.cancel(id)?;
            Ok((json!({ "cancelled": cancelled, "id": id }), cancelled))
        }
        "delete" => {
            let id = args.get("id").and_then(Value::as_str).ok_or("Missing 'id'")?;
            let deleted = queue.delete(id)?;
            Ok((json!({ "deleted": deleted, "id": id }), deleted))
        }
        "prune" => {
            let retention_ms = args.get("retentionMs").and_then(Value::as_u64);
            let batch_size = args.get("batchSize").and_then(Value::as_u64).unwrap_or(500) as usize;
            let pruned = queue.prune(retention_ms, batch_size)?;
            Ok((json!({ "pruned": pruned }), pruned > 0))
        }
        "get_job" => {
            let id = args.get("id").and_then(Value::as_str).ok_or("Missing 'id'")?;
            let job = queue.get_job(id);
            Ok((json!({ "job": job }), false))
        }
        "list_jobs" => {
            let query = parse_job_query(args)?;
            let jobs = queue.list_jobs(&query)?;
            Ok((json!({ "count": jobs.len(), "jobs": jobs }), false))
        }
        other => Err(format!(
            "Unsupported queue_control action '{other}'. Use overview|create_queue|add|add_bulk|claim|claim_fair|heartbeat|complete|fail|recover_expired|promote_due|pause|resume|retry|retry_failed|cancel|delete|prune|get_job|list_jobs."
        )),
    }
}
