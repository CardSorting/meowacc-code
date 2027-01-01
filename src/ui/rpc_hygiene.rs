// [LAYER: UI]
use crate::core::capability_adapter::CapabilityIsolationAdapter;
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::{ICapabilityIsolationAdapter, IProjectRunner};
use crate::domain::types::capability_lane::CapabilityLane;
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::workspace_hygiene::{HygieneSchedulePolicy, HygieneSweepMode};
use crate::ui::cli_presenter::Heav3nsUserConfig;
use crate::ui::rpc_lanes::emit_lane_rejection;
use crate::ui::worker_handlers::{emit_jsonl_line, emit_seq_event};
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

const DEFAULT_INITIAL_WARMUP_SECS: u64 = 15;
const DEFAULT_POLL_INTERVAL_SECS: u64 = 300;
const DEFAULT_POST_TURN_SETTLE_SECS: u64 = 45;

/// Applies persisted user hygiene preferences (`~/.heav3ns/config.json`) and env overrides to `engine`.
pub fn apply_user_hygiene_policy(engine: &AgentEngine, user_cfg: Option<&Heav3nsUserConfig>) {
    let mut policy = engine.hygiene_policy();
    if let Some(cfg) = user_cfg {
        if let Some(en) = cfg.hygiene_enabled {
            policy.enabled = en;
        }
        if let Some(hours) = cfg.hygiene_interval_hours {
            policy.interval_secs = hours.max(1).saturating_mul(3600);
        }
        if let Some(mb) = cfg.hygiene_reclaim_threshold_mb {
            policy.reclaim_threshold_bytes = mb.max(32).saturating_mul(1024 * 1024);
        }
    }
    if std::env::var("HEAV3NS_HYGIENE_DISABLED")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    {
        policy.enabled = false;
    }
    engine.set_hygiene_policy(policy);
}

/// Spawns the default-on background workspace hygiene auto-sweeper for a stdio worker session.
///
/// The background task:
/// - Waits a calm startup warmup delay before its first check (never delays startup or UI).
/// - Skips whenever a coding turn or project run is actively executing.
/// - Runs bounded, flock-serialized, tracked-file-safe sweeps on schedule or under disk pressure.
/// - Emits `hygiene.updated` events when stale caches are reclaimed or disk pressure is high.
#[allow(clippy::too_many_arguments)]
pub fn spawn_background_hygiene_scheduler(
    engine: Arc<AgentEngine>,
    project_runner: Arc<dyn IProjectRunner>,
    stdout_lock: Arc<Mutex<io::Stdout>>,
    event_seq: Arc<AtomicI64>,
    pending_submits: Arc<AtomicUsize>,
    capability_adapter: Arc<CapabilityIsolationAdapter>,
    ws_id: String,
    sess_id: String,
    shutdown: CancellationToken,
    turn_completed_wake: Arc<Notify>,
) -> JoinHandle<()> {
    let initial_secs = std::env::var("HEAV3NS_HYGIENE_INITIAL_DELAY_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_INITIAL_WARMUP_SECS);
    let poll_secs = std::env::var("HEAV3NS_HYGIENE_CHECK_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_POLL_INTERVAL_SECS)
        .max(10);
    let settle_secs = std::env::var("HEAV3NS_HYGIENE_POST_TURN_SETTLE_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_POST_TURN_SETTLE_SECS);

    tokio::spawn(async move {
        if initial_secs > 0 {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => return,
                _ = tokio::time::sleep(Duration::from_secs(initial_secs)) => {}
            }
        }

        loop {
            if shutdown.is_cancelled() {
                break;
            }
            let project_busy = project_runner
                .status()
                .get("running")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let turn_busy = pending_submits.load(Ordering::SeqCst) > 0;
            if !turn_busy && !project_busy {
                if let Ok(_lane_permit) = capability_adapter.try_acquire(CapabilityLane::WorkspaceIo)
                {
                    let eng = Arc::clone(&engine);
                    let sweep_res = tokio::task::spawn_blocking(move || {
                        let res = eng.maybe_run_scheduled_hygiene_sweep()?;
                        Some(res.map(|report| {
                            let status = eng.hygiene_status().unwrap_or(Value::Null);
                            (report, status)
                        }))
                    })
                    .await;
                    if let Ok(Some(Ok((report, status)))) = sweep_res {
                        if report.reclaimed_bytes > 0 || report.git_gc_ran {
                            capability_adapter.bump_workspace_epoch();
                        }
                        if report.reclaimed_bytes > 0
                            || report.git_gc_ran
                            || report.disk_pressure.is_urgent()
                            || !report.orphan_process_advisories.is_empty()
                        {
                            emit_seq_event(
                                &stdout_lock,
                                &event_seq,
                                json!({
                                    "v": 1,
                                    "kind": "event",
                                    "workspace": ws_id,
                                    "session": sess_id,
                                    "runtime": "heav3ns-micro",
                                    "type": "hygiene.updated",
                                    "payload": {
                                        "automatic": true,
                                        "report": report,
                                        "status": status,
                                        "text": report.format_human_report()
                                    }
                                }),
                            );
                        }
                    }
                }
            }

            let woke_from_turn = tokio::select! {
                biased;
                _ = shutdown.cancelled() => break,
                _ = turn_completed_wake.notified() => true,
                _ = tokio::time::sleep(Duration::from_secs(poll_secs)) => false,
            };
            if woke_from_turn && settle_secs > 0 {
                // True post-turn debounce: if another turn completes during the settle window,
                // reset the timer so bursty coding sessions stay completely undisturbed until calm.
                loop {
                    tokio::select! {
                        biased;
                        _ = shutdown.cancelled() => return,
                        _ = turn_completed_wake.notified() => continue,
                        _ = tokio::time::sleep(Duration::from_secs(settle_secs)) => break,
                    }
                }
            }
        }
    })
}

/// Handles `hygiene.status`, `hygiene.audit`, `hygiene.sweep`, and `hygiene.configure` RPCs.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_hygiene_rpc(
    method: &str,
    params: &Value,
    req_id: String,
    ws_id: String,
    sess_id: String,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    event_seq: &Arc<AtomicI64>,
    capability_adapter: &Arc<CapabilityIsolationAdapter>,
    spawned_turns: &mut Vec<JoinHandle<()>>,
) {
    match method {
        "hygiene.status" => {
            spawned_turns.retain(|h| !h.is_finished());
            let eng = Arc::clone(engine);
            let out = Arc::clone(stdout_lock);
            spawned_turns.push(tokio::spawn(async move {
                match tokio::task::spawn_blocking(move || eng.hygiene_status()).await {
                    Ok(Ok(res)) => emit_jsonl_line(
                        &out,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "result": res }),
                    ),
                    Ok(Err(err)) => emit_jsonl_line(
                        &out,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "HYGIENE_STATUS_ERROR", "message": err } }),
                    ),
                    Err(join_err) => emit_jsonl_line(
                        &out,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "HYGIENE_JOIN_ERROR", "message": join_err.to_string() } }),
                    ),
                }
            }));
        }
        "hygiene.configure" => {
            spawned_turns.retain(|h| !h.is_finished());
            let mut policy: HygieneSchedulePolicy = engine.hygiene_policy();
            if let Some(en) = params.get("enabled").and_then(Value::as_bool) {
                policy.enabled = en;
            }
            if let Some(h) = params.get("intervalHours").and_then(Value::as_u64) {
                policy.interval_secs = h.max(1).saturating_mul(3600);
            }
            if let Some(mb) = params.get("reclaimThresholdMb").and_then(Value::as_u64) {
                policy.reclaim_threshold_bytes = mb.max(32).saturating_mul(1024 * 1024);
            }
            if let Some(gc) = params.get("sweepGitGc").and_then(Value::as_bool) {
                policy.sweep_git_gc = gc;
            }
            if let Some(paths) = params.get("protectedPaths").and_then(Value::as_array) {
                policy.protected_paths = paths
                    .iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect();
            }
            let updated = engine.set_hygiene_policy(policy);
            let should_persist = params.get("persist").and_then(Value::as_bool) != Some(false);
            let eng = Arc::clone(engine);
            let out = Arc::clone(stdout_lock);
            let seq = Arc::clone(event_seq);
            spawned_turns.push(tokio::spawn(async move {
                let fallback_status = json!({ "enabled": updated.enabled, "policy": updated });
                let fallback_inner = fallback_status.clone();
                let status = tokio::task::spawn_blocking(move || {
                    if should_persist {
                        let mut ucfg = Heav3nsUserConfig::load().unwrap_or_default();
                        ucfg.hygiene_enabled = Some(updated.enabled);
                        ucfg.hygiene_interval_hours = Some((updated.interval_secs / 3600).max(1));
                        ucfg.hygiene_reclaim_threshold_mb =
                            Some((updated.reclaim_threshold_bytes / (1024 * 1024)).max(32));
                        let _ = ucfg.save();
                    }
                    eng.hygiene_status().unwrap_or(fallback_inner)
                })
                .await
                .unwrap_or(fallback_status);
                emit_jsonl_line(
                    &out,
                    &json!({ "v": 1, "kind": "response", "id": req_id, "result": status }),
                );
                emit_seq_event(
                    &out,
                    &seq,
                    json!({
                        "v": 1,
                        "kind": "event",
                        "workspace": ws_id,
                        "session": sess_id,
                        "runtime": "heav3ns-micro",
                        "type": "hygiene.updated",
                        "payload": { "automatic": false, "status": status }
                    }),
                );
            }));
        }
        "hygiene.audit" | "hygiene.sweep" => {
            spawned_turns.retain(|h| !h.is_finished());
            let permit = match capability_adapter.try_acquire(CapabilityLane::WorkspaceIo) {
                Ok(p) => p,
                Err(err) => {
                    emit_lane_rejection(stdout_lock, &req_id, &err);
                    return;
                }
            };
            let is_sweep = method == "hygiene.sweep";
            let force = params
                .get("force")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let eng = Arc::clone(engine);
            let out = Arc::clone(stdout_lock);
            let seq = Arc::clone(event_seq);
            let cap = Arc::clone(capability_adapter);
            spawned_turns.push(tokio::spawn(async move {
                let _permit = permit;
                let result = tokio::task::spawn_blocking(move || {
                    let rep = if is_sweep {
                        eng.run_workspace_hygiene_sweep(force, HygieneSweepMode::Manual)?
                    } else {
                        eng.audit_workspace_hygiene()?
                    };
                    let status = eng.hygiene_status().unwrap_or(Value::Null);
                    Ok::<_, String>((rep, status))
                })
                .await;
                match result {
                    Ok(Ok((report, status))) => {
                        if is_sweep && (report.reclaimed_bytes > 0 || report.git_gc_ran) {
                            cap.bump_workspace_epoch();
                        }
                        let text = report.format_human_report();
                        let payload = json!({
                            "report": report,
                            "status": status,
                            "text": text
                        });
                        emit_jsonl_line(
                            &out,
                            &json!({ "v": 1, "kind": "response", "id": req_id, "result": payload }),
                        );
                        if is_sweep {
                            emit_seq_event(
                                &out,
                                &seq,
                                json!({
                                    "v": 1,
                                    "kind": "event",
                                    "workspace": ws_id,
                                    "session": sess_id,
                                    "runtime": "heav3ns-micro",
                                    "type": "hygiene.updated",
                                    "payload": {
                                        "automatic": false,
                                        "report": payload["report"],
                                        "status": payload["status"],
                                        "text": payload["text"]
                                    }
                                }),
                            );
                        }
                    }
                    Ok(Err(err)) => emit_jsonl_line(
                        &out,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "HYGIENE_SWEEP_ERROR", "message": err } }),
                    ),
                    Err(join_err) => emit_jsonl_line(
                        &out,
                        &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "HYGIENE_JOIN_ERROR", "message": join_err.to_string() } }),
                    ),
                }
            }));
        }
        _ => {}
    }
}

/// Executes the `heav3ns-micro sweep` CLI subcommand cleanly without bloating `src/main.rs`.
pub fn run_sweep_cli(
    engine: &AgentEngine,
    dry_run: bool,
    force: bool,
    status_only: bool,
    format: &str,
) -> i32 {
    let as_json = format.eq_ignore_ascii_case("json");
    if status_only {
        match engine.hygiene_status() {
            Ok(st) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&st).unwrap_or_default()
                );
                0
            }
            Err(e) => {
                eprintln!("Workspace hygiene status error: {e}");
                1
            }
        }
    } else if dry_run {
        match engine.audit_workspace_hygiene() {
            Ok(rep) => {
                if as_json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&rep).unwrap_or_default()
                    );
                } else {
                    println!("{}", rep.format_human_report());
                }
                0
            }
            Err(e) => {
                eprintln!("Workspace hygiene audit error: {e}");
                1
            }
        }
    } else {
        match engine.run_workspace_hygiene_sweep(force, HygieneSweepMode::Manual) {
            Ok(rep) => {
                if as_json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&rep).unwrap_or_default()
                    );
                } else {
                    println!("{}", rep.format_human_report());
                }
                0
            }
            Err(e) => {
                eprintln!("Workspace hygiene sweep error: {e}");
                1
            }
        }
    }
}
