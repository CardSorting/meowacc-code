// [LAYER: UI]
//! JSON-RPC & CLI surface for the GEN-3 Generalized Parallel Work DAG Coordinator
//! (`work.pools`, `work.concurrency`, `work.batches`, `work.batch`, `work.createBatch`,
//! `work.dispatchBatch`, `work.cancelBatch`, `work.reconcile`, `work.reconcileUncertain`,
//! `work.reclaimLeases`, `work.resume`, `work.events`, `work.bench`, and `work-bench`).
//! Strict DIP: zero `crate::infrastructure::*` imports.

use crate::core::engine::AgentEngine;
use crate::core::work_coordination_bench::run_parallel_work_coordination_benchmark_suite;
use crate::core::work_dag_coordinator::{
    WorkItemSpec, DEFAULT_ITEM_LEASE_TTL_MS, DEFAULT_ITEM_MAX_RUN_MS,
};
use crate::core::work_pipeline_dispatcher::ConcurrencyStrategy;
use crate::domain::types::work_item_types::SideEffectClass;
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Value};
use std::io;
use std::sync::{Arc, Mutex};

fn parse_side_effect_class(raw: Option<&str>) -> SideEffectClass {
    match raw.unwrap_or("read_only").trim().to_ascii_lowercase().as_str() {
        "external_mutating" | "external" | "irreversible" => SideEffectClass::ExternalMutating,
        "idempotent" => SideEffectClass::Idempotent,
        _ => SideEffectClass::ReadOnly,
    }
}

fn parse_strategy(params: &Value) -> ConcurrencyStrategy {
    let mode = params["strategy"]
        .as_str()
        .unwrap_or("adaptive")
        .trim()
        .to_ascii_lowercase();
    match mode.as_str() {
        "sequential" | "serial" => ConcurrencyStrategy::Sequential,
        "fixed" => ConcurrencyStrategy::Fixed(params["concurrency"].as_u64().unwrap_or(4).clamp(1, 32) as usize),
        _ => ConcurrencyStrategy::Adaptive {
            min_limit: params["minConcurrency"].as_u64().unwrap_or(1).clamp(1, 16) as usize,
            initial_limit: params["initialConcurrency"].as_u64().unwrap_or(2).clamp(1, 32) as usize,
            max_limit: params["maxConcurrency"].as_u64().unwrap_or(6).clamp(1, 32) as usize,
        },
    }
}

fn parse_item_specs(params: &Value) -> Result<Vec<WorkItemSpec>, String> {
    let raw_items = params
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| "work.createBatch requires a non-empty 'items' array".to_string())?;
    let mut specs = Vec::with_capacity(raw_items.len());
    for (idx, item) in raw_items.iter().enumerate() {
        let item_id = item
            .get("itemId")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("item-{}", idx + 1));
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(&item_id)
            .to_string();
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or(&title)
            .to_string();
        let dependencies = item
            .get("dependencies")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        let shared_resources = item
            .get("sharedResources")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        let acceptance_criteria = item
            .get("acceptanceCriteria")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        let required_worker_kind = item
            .get("workerKind")
            .or_else(|| item.get("requiredWorkerPoolKind"))
            .and_then(Value::as_str)
            .unwrap_or("deterministic_transform")
            .to_string();
        let side_effect_class =
            parse_side_effect_class(item.get("sideEffectClass").and_then(Value::as_str));
        let idempotency_key = item
            .get("idempotencyKey")
            .and_then(Value::as_str)
            .map(str::to_string);
        let input_payload = item.get("inputPayload").cloned().unwrap_or(json!({}));
        let max_attempts = item
            .get("maxAttempts")
            .and_then(Value::as_u64)
            .unwrap_or(3)
            .clamp(1, 10) as u32;
        let priority = item.get("priority").and_then(Value::as_i64).unwrap_or(0) as i32;
        let lease_ttl_ms = item
            .get("leaseTtlMs")
            .and_then(Value::as_u64)
            .or(Some(DEFAULT_ITEM_LEASE_TTL_MS));
        let max_run_ms = item
            .get("maxRunMs")
            .and_then(Value::as_u64)
            .or(Some(DEFAULT_ITEM_MAX_RUN_MS));
        specs.push(WorkItemSpec {
            item_id,
            title,
            description,
            dependencies,
            shared_resources,
            required_worker_kind,
            side_effect_class,
            idempotency_key,
            acceptance_criteria,
            input_payload,
            max_attempts,
            priority,
            lease_ttl_ms,
            max_run_ms,
        });
    }
    Ok(specs)
}

/// Dispatches `work.*` JSON-RPC methods against `AgentEngine`'s `WorkDagCoordinator`.
pub(crate) fn dispatch_work_coordination_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
) -> bool {
    if method == "work.dispatchBatch" {
        let bid = params["batchId"].as_str().unwrap_or("").to_string();
        let strategy = parse_strategy(params);
        let eng = Arc::clone(engine);
        let out = Arc::clone(stdout_lock);
        let rid = req_id.to_string();
        tokio::spawn(async move {
            let dispatcher = eng.build_default_work_pipeline_dispatcher();
            match dispatcher.dispatch_batch(&bid, strategy, None).await {
                Ok(res) => emit_jsonl_line(
                    &out,
                    &json!({
                        "v": 1,
                        "kind": "response",
                        "id": rid,
                        "result": {
                            "reconciliation": res.reconciliation,
                            "telemetry": res.telemetry,
                            "concurrency": res.concurrency_snapshot,
                            "pools": res.pool_snapshots
                        }
                    }),
                ),
                Err(err) => emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "kind": "response", "id": rid, "error": { "code": -32000, "message": err } }),
                ),
            }
        });
        return true;
    }

    if method == "work.bench" {
        let items = params["items"].as_u64().unwrap_or(6).clamp(4, 16) as usize;
        let out = Arc::clone(stdout_lock);
        let rid = req_id.to_string();
        tokio::spawn(async move {
            match run_parallel_work_coordination_benchmark_suite(items).await {
                Ok(report) => emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "kind": "response", "id": rid, "result": report }),
                ),
                Err(err) => emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "kind": "response", "id": rid, "error": { "code": -32000, "message": err } }),
                ),
            }
        });
        return true;
    }

    let result: Result<Value, String> = match method {
        "work.pools" => Ok(json!({
            "pools": engine.discover_worker_pools(),
            "headlessConcurrency": engine.bot_dispatcher().headless_concurrency().snapshot()
        })),
        "work.concurrency" => Ok(serde_json::to_value(
            engine.bot_dispatcher().headless_concurrency().snapshot(),
        )
        .unwrap_or(json!({}))),
        "work.batches" => Ok(json!({
            "batchIds": engine.work_coordinator().list_batch_ids()
        })),
        "work.batch" => {
            let bid = params["batchId"].as_str().unwrap_or("");
            engine
                .work_coordinator()
                .get_batch(bid)
                .map(|p| serde_json::to_value(p).unwrap_or(Value::Null))
        }
        "work.createBatch" => {
            let bid = params["batchId"].as_str().unwrap_or("batch-default");
            let obj_id = params["objectiveId"].as_str().unwrap_or("objective-default");
            let title = params["title"].as_str().unwrap_or("Work Batch");
            let min_c = params["minConcurrency"].as_u64().unwrap_or(1) as usize;
            let max_c = params["maxConcurrency"].as_u64().unwrap_or(6) as usize;
            parse_item_specs(params).and_then(|specs| {
                engine
                    .work_coordinator()
                    .create_batch(bid, obj_id, title, specs, min_c, max_c)
                    .map(|p| serde_json::to_value(p).unwrap_or(json!({})))
            })
        }
        "work.cancelBatch" => {
            let bid = params["batchId"].as_str().unwrap_or("");
            let reason = params["reason"].as_str().unwrap_or("cancelled_via_rpc");
            engine
                .work_coordinator()
                .cancel_batch(bid, reason)
                .map(|affected| json!({ "batchId": bid, "affectedItems": affected }))
        }
        "work.reconcile" => {
            let bid = params["batchId"].as_str().unwrap_or("");
            engine
                .work_coordinator()
                .reconcile_batch(bid)
                .map(|r| serde_json::to_value(r).unwrap_or(json!({})))
        }
        "work.reconcileUncertain" => {
            let bid = params["batchId"].as_str().unwrap_or("");
            let iid = params["itemId"].as_str().unwrap_or("");
            let safe_retry = params["safeToRetry"].as_bool().unwrap_or(false);
            engine
                .work_coordinator()
                .reconcile_uncertain_item(bid, iid, None, safe_retry)
                .map(|st| json!({ "batchId": bid, "itemId": iid, "state": st }))
        }
        "work.reclaimLeases" => {
            let bid = params["batchId"].as_str().unwrap_or("");
            engine
                .work_coordinator()
                .reclaim_expired_leases(bid)
                .map(|ids| json!({ "batchId": bid, "reclaimedItemIds": ids }))
        }
        "work.resume" => {
            let bid = params["batchId"].as_str().unwrap_or("");
            engine
                .work_coordinator()
                .resume_interrupted_batch(bid)
                .map(|p| serde_json::to_value(p).unwrap_or(json!({})))
        }
        "work.events" => {
            let bid = params["batchId"].as_str().unwrap_or("");
            let since = params["sinceSeq"].as_u64().unwrap_or(0);
            engine
                .work_coordinator()
                .audit_events_since(bid, since)
                .and_then(|events| {
                    let check = engine.work_coordinator().verify_audit_chain(bid)?;
                    Ok(json!({ "verification": check, "events": events }))
                })
        }
        _ => return false,
    };

    match result {
        Ok(val) => emit_jsonl_line(
            stdout_lock,
            &json!({ "v": 1, "kind": "response", "id": req_id, "result": val }),
        ),
        Err(err) => emit_jsonl_line(
            stdout_lock,
            &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": -32000, "message": err } }),
        ),
    }
    true
}

/// CLI entrypoint for `heav3ns-micro work-bench [--items N]`.
pub async fn print_work_bench(items_per_wave: usize) {
    match run_parallel_work_coordination_benchmark_suite(items_per_wave).await {
        Ok(report) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string())
            );
        }
        Err(err) => {
            eprintln!("work-bench failed: {err}");
            std::process::exit(1);
        }
    }
}
