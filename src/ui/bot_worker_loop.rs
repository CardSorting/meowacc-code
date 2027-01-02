// [LAYER: UI]
//! Autonomous Shared-Computer Multi-Bot Worker Loop (`G12`):
//! Drains `BroccoliJobQueue` continuously across two isolated lanes:
//! - Parallel Headless Coding Lane (`Semaphore(4)` + `claim_fair_headless` round-robin `G4`)
//! - Serial Shared-Mac GUI Lane (`Semaphore(1)` + Lock-First `try_claim_gui_slot` `G5`)
//!
//! Includes periodic lease + lock heartbeating, routine rescheduling (`G10`), thread persistence,
//! and live JSONL push notifications (`kanban.changed`, `bot.threadUpdated`, `locks.changed`).

use crate::core::adaptive_concurrency::AdaptiveWorkerPermit;
use crate::core::autopilot_orchestrator::{MissionJobSettlement, MissionRunGate, MissionSettlementEffect};
use crate::core::bot_dispatcher::DEFAULT_GUI_LEASE_MS;
use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::bot_types::{BotJobPayload, BotProfile, BOT_GUI_LOCK_RESOURCE};
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::queue_ops_types::QueueClaimedJob;
use crate::domain::types::runtime::{CancellationToken, EngineTickInput, EngineTickOutcome};
use crate::domain::types::tick_result::EngineTickResult;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::tenant_stream_seal::{segregated_job_thread_key, TenantStreamLane};
use crate::ui::worker_handlers::emit_seq_event;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;

pub const MAX_PARALLEL_HEADLESS_BOTS: usize = 4;
const DEFAULT_HEADLESS_LEASE_MS: u64 = 45_000;
const WORKER_SWEEP_INTERVAL: Duration = Duration::from_millis(250);

/// Context shared across spawned autonomous bot worker tasks.
#[derive(Clone)]
pub(crate) struct BotWorkerContext {
    pub engine: Arc<AgentEngine>,
    pub bot_pool: Arc<BotRuntimePool>,
    pub overlay_state: Arc<Mutex<OverlaySessionState>>,
    pub stdout_lock: Option<Arc<Mutex<io::Stdout>>>,
    pub event_seq: Arc<AtomicI64>,
    pub ws_id: String,
    pub sess_id: String,
    pub wake: Arc<Notify>,
}

impl BotWorkerContext {
    fn emit_event(&self, event_type: &str, payload: Value) {
        if let Some(ref out) = self.stdout_lock {
            emit_seq_event(
                out,
                &self.event_seq,
                json!({
                    "v": 1,
                    "kind": "event",
                    "workspace": self.ws_id,
                    "session": self.sess_id,
                    "runtime": "heav3ns-micro",
                    "type": event_type,
                    "payload": payload
                }),
            );
        }
    }

    fn emit_kanban_changed(&self) {
        let rev = self.engine.bot_dispatcher().current_revision();
        if !self.engine.bot_dispatcher().should_emit_kanban_revision(rev) {
            return;
        }
        let override_active = lock_unpoison(&self.overlay_state).human_override_active;
        let snap = self
            .engine
            .bot_dispatcher()
            .kanban_snapshot(None, 0, 100, override_active);
        self.emit_event("kanban.changed", serde_json::to_value(snap).unwrap_or(json!({})));
    }

    fn emit_blackboard_changed(&self) {
        let epoch = self.engine.blackboard().current_epoch();
        if !self
            .engine
            .bot_dispatcher()
            .should_emit_blackboard_epoch(epoch)
        {
            return;
        }
        let snap = self.engine.blackboard().snapshot();
        self.emit_event(
            "blackboard.changed",
            serde_json::to_value(snap).unwrap_or(json!({})),
        );
    }

    fn emit_locks_changed(&self) {
        let locks = self.engine.job_queue().list_locks();
        let gui_holder = locks.iter().find(|l| l.resource == BOT_GUI_LOCK_RESOURCE).cloned();
        self.emit_event(
            "locks.changed",
            json!({
                "locks": locks,
                "guiLockHolder": gui_holder,
                "humanOverrideActive": self.engine.bot_dispatcher().is_human_override_active()
            }),
        );
    }
}

/// Spawns the cancellable autonomous multi-bot queue worker loop (`G12`).
pub(crate) fn spawn_bot_worker_loop(
    ctx: BotWorkerContext,
    shutdown: CancellationToken,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let headless_gov = ctx.engine.bot_dispatcher().headless_concurrency();
        let gui_sem = Arc::new(Semaphore::new(1));
        let headless_worker_id = format!("studio-headless:pid={}", std::process::id());
        let gui_worker_id = format!("studio-gui:pid={}", std::process::id());
        let mut active_tasks: Vec<JoinHandle<()>> = Vec::new();
        let mut sweep_ticks: u64 = 0;

        loop {
            if shutdown.is_cancelled() {
                break;
            }
            active_tasks.retain(|h| !h.is_finished());
            sweep_ticks = sweep_ticks.wrapping_add(1);
            if sweep_ticks % 20 == 0 {
                let rec = crate::core::orchestration_cohesion::reconcile_orchestration_state(
                    &ctx.engine,
                );
                if rec.changed {
                    ctx.emit_kanban_changed();
                    if rec.orphaned_locks_released > 0 {
                        ctx.emit_locks_changed();
                    }
                    if rec.runaways_terminated > 0
                        || rec.queue_zombies_swept > 0
                        || rec.dag_zombies_cancelled > 0
                    {
                        ctx.emit_blackboard_changed();
                    }
                    ctx.wake.notify_waiters();
                }
            }
            if sweep_ticks % 1200 == 0 && active_tasks.is_empty() {
                crate::ui::rpc_firewall::maybe_prune_idle_checkpoints(&ctx.engine);
            }

            // Pause autonomous draining on Classic/canceled/Finance seats (jobs stay queued for renewal).
            if ctx.engine.entitled_permissions().is_some_and(|p| !p.studio_bots_enabled) {
                tokio::select! { _ = shutdown.cancelled() => break, _ = ctx.wake.notified() => {}, _ = tokio::time::sleep(Duration::from_millis(500)) => {} }
                continue;
            }

            // 1. Drain ready headless coding jobs up to available parallel permits using Cross-Bot MEOW Job-DAG Wavefront (`G4`, `G155`, `G156`).
            let frozen_bots: BTreeSet<String> = ctx
                .engine
                .tools
                .titan_firewall
                .snapshot()
                .frozen_bots
                .into_iter()
                .collect();
            loop {
                let Some(permit) = headless_gov.try_acquire() else {
                    break;
                };
                let claimed = ctx
                    .engine
                    .bot_dispatcher()
                    .claim_fair_headless_dag_aware(
                        &headless_worker_id,
                        1,
                        DEFAULT_HEADLESS_LEASE_MS,
                        &frozen_bots,
                    )
                    .unwrap_or_default();
                let Some(job) = claimed.into_iter().next() else {
                    drop(permit);
                    break;
                };
                ctx.emit_kanban_changed();
                let task_ctx = ctx.clone();
                let task_shutdown = shutdown.clone();
                active_tasks.push(tokio::spawn(async move {
                    run_claimed_headless_job(task_ctx, job, permit, task_shutdown).await;
                }));
            }

            // 2. Drain at most 1 ready shared-Mac GUI job using Lock-First arbitration (`G5`).
            if let Ok(gui_permit) = Arc::clone(&gui_sem).try_acquire_owned() {
                match ctx
                    .engine
                    .bot_dispatcher()
                    .try_claim_gui_slot(&gui_worker_id, DEFAULT_GUI_LEASE_MS)
                {
                    Ok(Some(slot)) => {
                        ctx.emit_kanban_changed();
                        ctx.emit_locks_changed();
                        let task_ctx = ctx.clone();
                        let task_shutdown = shutdown.clone();
                        active_tasks.push(tokio::spawn(async move {
                            run_claimed_gui_slot(task_ctx, slot, gui_permit, task_shutdown).await;
                        }));
                    }
                    _ => {
                        drop(gui_permit);
                    }
                }
            }

            tokio::select! {
                biased;
                _ = shutdown.cancelled() => break,
                _ = ctx.wake.notified() => {}
                _ = tokio::time::sleep(WORKER_SWEEP_INTERVAL) => {}
            }
        }

        let _ = tokio::time::timeout(Duration::from_secs(2), async {
            for handle in active_tasks {
                let _ = handle.await;
            }
        })
        .await;
    })
}

async fn run_claimed_headless_job(
    ctx: BotWorkerContext,
    claimed: QueueClaimedJob,
    _permit: AdaptiveWorkerPermit,
    shutdown: CancellationToken,
) {
    let job_id = claimed.job.id.clone();
    let claim_token = claimed.token.clone();
    let payload: BotJobPayload = match serde_json::from_value(claimed.job.data.clone()) {
        Ok(p) => p,
        Err(err) => {
            let _ = ctx.engine.job_queue().fail_claim(
                &job_id,
                &claim_token,
                "InvalidBotPayload",
                &err.to_string(),
                Some("INVALID_BOT_PAYLOAD".to_string()),
            );
            ctx.emit_kanban_changed();
            return;
        }
    };
    match ctx
        .engine
        .autopilot()
        .check_mission_run_gate(payload.mission_id.as_deref())
    {
        MissionRunGate::PauseRelease => {
            if let Some(ref mid) = payload.mission_id {
                ctx.engine.autopilot().park_paused_job(mid, &job_id, &payload);
            }
            let _ = ctx.engine.job_queue().cancel(&job_id);
            ctx.emit_kanban_changed();
            return;
        }
        MissionRunGate::AbortCancel => {
            let _ = ctx.engine.job_queue().cancel(&job_id);
            ctx.emit_kanban_changed();
            return;
        }
        MissionRunGate::Proceed => {}
    }

    let Some(bot) = ctx.engine.bot_roster().get_bot(&payload.bot_id) else {
        let _ = ctx.engine.job_queue().fail_claim(
            &job_id,
            &claim_token,
            "BotNotFound",
            &format!("Unknown bot '{}'", payload.bot_id),
            Some("BOT_NOT_FOUND".to_string()),
        );
        ctx.emit_kanban_changed();
        return;
    };

    let cancel = CancellationToken::new();
    ctx.engine
        .bot_dispatcher()
        .register_active_cancel(&job_id, cancel.clone());
    let max_runtime_ms = ctx.engine.bot_dispatcher().governor().register_live_run(
        &job_id,
        &bot.id,
        false,
        cancel.clone(),
    );
    let hb_stop = CancellationToken::new();
    let hb_task = spawn_job_heartbeat(
        ctx.engine.job_queue(),
        job_id.clone(),
        claim_token.clone(),
        None,
        DEFAULT_HEADLESS_LEASE_MS,
        hb_stop.clone(),
        cancel.clone(),
    );

    // G175 + G179: Fork a hermetically sealed, uncached ephemeral engine lane strictly for this job
    // with payload mission/workspace stamped so EVERY specialist runs inside its Project's ContextScope!
    let effective_bot = effective_job_bot(&bot, &payload);
    let isolated = ctx.bot_pool.fork_ephemeral_job_engine(&effective_bot, &job_id);
    let stream_guard = ctx.engine.bot_dispatcher().stream_guard();
    if let Err(id_err) = stream_guard.assert_engine_tenant_identity(
        &bot.id,
        isolated.bot_id(),
        &isolated.tools.bot_owner_id(),
    ) {
        hb_stop.cancel();
        let _ = hb_task.await;
        ctx.engine.bot_dispatcher().governor().unregister_live_run(&job_id);
        cleanup_idle_bot_locks(&ctx, &bot.id);
    ctx.engine.bot_dispatcher().clear_active_cancel(&job_id);
        let _ = ctx.engine.job_queue().fail_claim(
            &job_id,
            &claim_token,
            "TenantIdentityMismatch",
            &id_err,
            Some("TENANT_IDENTITY_MISMATCH".to_string()),
        );
        ctx.emit_kanban_changed();
        return;
    }
    stream_guard.record_ephemeral_lane_started(&bot.id, &job_id);
    let _start_env = stream_guard.seal_event(
        &bot.id,
        TenantStreamLane::HeadlessJob,
        Some(&job_id),
        "job.started",
        &payload.title,
    );
    isolated.tools.set_active_delegation_depth(payload.delegation_depth);
    let write_scope = (payload.enforce_strict_scope && !payload.owned_files.is_empty())
        .then(|| payload.owned_files.clone());
    isolated.tools.set_active_write_scope(write_scope);
    // G177: Persist autonomous job transcripts into the segregated `<bot>__jobs` stream thread
    // instead of polluting the user's interactive `<bot>` chat thread!
    let job_thread_key = segregated_job_thread_key(&bot.id);
    let _ = ctx.engine.bot_roster().append_thread_message(
        &job_thread_key,
        SessionMessage::new(Role::User, format!("[Job:{job_id} {}] {}", payload.title, payload.prompt)),
    );
    let pre_bb_epoch = ctx.engine.blackboard().current_epoch();
    let (res, runaway_reason) = run_bridged_job_tick(&ctx, &isolated, &job_id, &bot, &payload, &cancel, &shutdown, max_runtime_ms).await;
    isolated.tools.set_active_write_scope(None);
    isolated.tools.set_active_delegation_depth(0);
    stream_guard.record_ephemeral_lane_finished(&bot.id, &job_id);
    hb_stop.cancel();
    let _ = hb_task.await;
    finish_governed_job_run(&ctx, &job_id, &bot.id, &payload.owned_files, max_runtime_ms, runaway_reason, res.as_ref(), false);
    cleanup_idle_bot_locks(&ctx, &bot.id);
    ctx.engine.bot_dispatcher().clear_active_cancel(&job_id);
    settle_bot_job_outcome(
        &ctx,
        &job_id,
        &claim_token,
        &payload,
        TenantStreamLane::HeadlessJob,
        runaway_reason,
        res,
    );
    if ctx.engine.blackboard().current_epoch() > pre_bb_epoch {
        ctx.emit_blackboard_changed();
        ctx.emit_locks_changed();
    }
    ctx.wake.notify_waiters();
}

async fn run_claimed_gui_slot(
    ctx: BotWorkerContext,
    slot: crate::core::bot_dispatcher::ClaimedGuiSlot,
    _permit: OwnedSemaphorePermit,
    shutdown: CancellationToken,
) {
    let job_id = slot.job.job.id.clone();
    let claim_token = slot.job.token.clone();
    let lock_owner = slot.lock.owner.clone();
    let lock_token = slot.lock.token.clone();

    struct GuiLockCleanup {
        engine: Arc<AgentEngine>,
        owner: String,
        token: String,
    }
    impl Drop for GuiLockCleanup {
        fn drop(&mut self) {
            let _ = self
                .engine
                .job_queue()
                .release_lock(BOT_GUI_LOCK_RESOURCE, &self.owner, &self.token);
        }
    }
    let _lock_cleanup = GuiLockCleanup {
        engine: Arc::clone(&ctx.engine),
        owner: lock_owner.clone(),
        token: lock_token.clone(),
    };

    let payload: BotJobPayload = match serde_json::from_value(slot.job.job.data.clone()) {
        Ok(p) => p,
        Err(err) => {
            let _ = ctx.engine.job_queue().fail_claim(
                &job_id,
                &claim_token,
                "InvalidBotPayload",
                &err.to_string(),
                Some("INVALID_BOT_PAYLOAD".to_string()),
            );
            ctx.emit_kanban_changed();
            ctx.emit_locks_changed();
            return;
        }
    };
    match ctx
        .engine
        .autopilot()
        .check_mission_run_gate(payload.mission_id.as_deref())
    {
        MissionRunGate::PauseRelease => {
            if let Some(ref mid) = payload.mission_id {
                ctx.engine.autopilot().park_paused_job(mid, &job_id, &payload);
            }
            let _ = ctx.engine.job_queue().cancel(&job_id);
            ctx.emit_kanban_changed();
            return;
        }
        MissionRunGate::AbortCancel => {
            let _ = ctx.engine.job_queue().cancel(&job_id);
            ctx.emit_kanban_changed();
            return;
        }
        MissionRunGate::Proceed => {}
    }

    let Some(bot) = ctx.engine.bot_roster().get_bot(&payload.bot_id) else {
        let _ = ctx.engine.job_queue().fail_claim(
            &job_id,
            &claim_token,
            "BotNotFound",
            &format!("Unknown bot '{}'", payload.bot_id),
            Some("BOT_NOT_FOUND".to_string()),
        );
        ctx.emit_kanban_changed();
        ctx.emit_locks_changed();
        return;
    };
    if !bot.allow_gui_control {
        let _ = ctx.engine.job_queue().fail_claim(
            &job_id,
            &claim_token,
            "GuiControlDenied",
            &format!("Bot '{}' does not have allowGuiControl enabled", payload.bot_id),
            Some("GUI_CONTROL_DENIED".to_string()),
        );
        ctx.emit_kanban_changed();
        ctx.emit_locks_changed();
        return;
    }

    let cancel = CancellationToken::new();
    ctx.engine
        .bot_dispatcher()
        .register_active_cancel(&job_id, cancel.clone());
    let max_runtime_ms = ctx.engine.bot_dispatcher().governor().register_live_run(
        &job_id,
        &bot.id,
        true,
        cancel.clone(),
    );
    let hb_stop = CancellationToken::new();
    let hb_task = spawn_job_heartbeat(
        ctx.engine.job_queue(),
        job_id.clone(),
        claim_token.clone(),
        Some((lock_owner, lock_token.clone())),
        DEFAULT_GUI_LEASE_MS,
        hb_stop.clone(),
        cancel.clone(),
    );

    // G175 + G179: Hermetic ephemeral GUI job engine lane with Project ContextScope propagation.
    let effective_bot = effective_job_bot(&bot, &payload);
    let isolated = ctx.bot_pool.fork_ephemeral_job_engine(&effective_bot, &job_id);
    let stream_guard = ctx.engine.bot_dispatcher().stream_guard();
    if let Err(id_err) = stream_guard.assert_engine_tenant_identity(
        &bot.id,
        isolated.bot_id(),
        &isolated.tools.bot_owner_id(),
    ) {
        hb_stop.cancel();
        let _ = hb_task.await;
        ctx.engine.bot_dispatcher().governor().unregister_live_run(&job_id);
        cleanup_idle_bot_locks(&ctx, &bot.id);
    ctx.engine.bot_dispatcher().clear_active_cancel(&job_id);
        drop(_lock_cleanup);
        let _ = ctx.engine.job_queue().fail_claim(
            &job_id,
            &claim_token,
            "TenantIdentityMismatch",
            &id_err,
            Some("TENANT_IDENTITY_MISMATCH".to_string()),
        );
        ctx.emit_kanban_changed();
        ctx.emit_locks_changed();
        return;
    }
    stream_guard.record_ephemeral_lane_started(&bot.id, &job_id);
    let _start_env = stream_guard.seal_event(
        &bot.id,
        TenantStreamLane::GuiJob,
        Some(&job_id),
        "job.started",
        &payload.title,
    );
    isolated.tools.set_active_delegation_depth(payload.delegation_depth);
    let write_scope = (payload.enforce_strict_scope && !payload.owned_files.is_empty())
        .then(|| payload.owned_files.clone());
    isolated.tools.set_active_write_scope(write_scope);
    isolated
        .tools
        .set_active_gui_lock_token(Some((lock_token, slot.fencing_epoch)));
    let job_thread_key = segregated_job_thread_key(&bot.id);
    let _ = ctx.engine.bot_roster().append_thread_message(
        &job_thread_key,
        SessionMessage::new(Role::User, format!("[GUI Job:{job_id} {}] {}", payload.title, payload.prompt)),
    );
    let pre_bb_epoch = ctx.engine.blackboard().current_epoch();
    crate::domain::interfaces::runtime_port::core_runtime().publish_cua_gui_session_state(true, &bot.id, &bot.name, &payload.title);
    let (res, runaway_reason) = run_bridged_job_tick(&ctx, &isolated, &job_id, &bot, &payload, &cancel, &shutdown, max_runtime_ms).await;
    crate::domain::interfaces::runtime_port::core_runtime().publish_cua_gui_session_state(false, &bot.id, &bot.name, &payload.title);
    isolated.tools.set_active_write_scope(None);
    isolated.tools.set_active_delegation_depth(0);
    isolated.tools.set_active_gui_lock_token(None);
    let _ = isolated.reconcile_cua_session(true);
    stream_guard.record_ephemeral_lane_finished(&bot.id, &job_id);
    hb_stop.cancel();
    let _ = hb_task.await;
    finish_governed_job_run(&ctx, &job_id, &bot.id, &payload.owned_files, max_runtime_ms, runaway_reason, res.as_ref(), true);
    cleanup_idle_bot_locks(&ctx, &bot.id);
    ctx.engine.bot_dispatcher().clear_active_cancel(&job_id);
    drop(_lock_cleanup);
    settle_bot_job_outcome(&ctx, &job_id, &claim_token, &payload, TenantStreamLane::GuiJob, runaway_reason, res);
    if ctx.engine.blackboard().current_epoch() > pre_bb_epoch {
        ctx.emit_blackboard_changed();
    }
    ctx.emit_locks_changed();
    ctx.wake.notify_waiters();
}

fn effective_job_bot(bot: &BotProfile, payload: &BotJobPayload) -> BotProfile {
    let mut eff = bot.clone();
    if payload.mission_id.is_some() { eff.mission_id = payload.mission_id.clone(); }
    if payload.workspace_path.is_some() { eff.workspace_path = payload.workspace_path.clone(); }
    eff
}

#[allow(clippy::too_many_arguments)]
async fn run_bridged_job_tick(
    ctx: &BotWorkerContext, isolated: &Arc<AgentEngine>, job_id: &str, bot: &BotProfile,
    payload: &BotJobPayload, cancel: &CancellationToken, shutdown: &CancellationToken, max_runtime_ms: u64,
) -> (Option<EngineTickResult>, Option<&'static str>) {
    type BridgedOutcome = (Option<EngineTickResult>, Option<&'static str>, Option<(String, String, u64)>);
    let plan = crate::core::studio_project_service::prepare_project_job_bridge(&ctx.engine, payload.mission_id.as_deref(), &bot.id, &payload.title, &payload.owned_files, &payload.prompt);
    let (res, runaway, claim): BridgedOutcome = match plan {
        Err(msg) => (Some(EngineTickResult { frame_index: 0, outcome: EngineTickOutcome::Completed, active_model: "bridge-dedup".to_string(), is_fallback_model: false, is_slash_command: false, composed_prompt: String::new(), response: msg, tool_results: Vec::new(), safe_to_retry: Some(false), duration_ms: 0, receipt: None }), None, None),
        Ok((eff_prompt, c)) => { let (r, k) = await_tick_with_governor(ctx, isolated, job_id, eff_prompt, bot.default_posture, cancel, shutdown, max_runtime_ms).await; if ctx.engine.sync_promoted_route_from(isolated) { let _ = ctx.bot_pool.invalidate_all(); } (r, k, c) }
    };
    if let Some((pid, rid, fence)) = claim {
        let ok = runaway.is_none() && res.as_ref().is_some_and(|r| matches!(r.outcome, EngineTickOutcome::Completed));
        let receipt = res.as_ref().and_then(|r| r.receipt.as_ref());
        let turn_id = receipt.map(|rc| rc.turn_id.as_str());
        let mut hashes = std::collections::BTreeMap::new();
        if let Some(rc) = receipt { for f in &rc.file_changes { hashes.insert(f.path.clone(), f.after_hash.clone()); } }
        let ws = payload.workspace_path.as_deref().or(bot.workspace_path.as_deref());
        crate::core::studio_project_service::settle_project_job_bridge_verified(&ctx.engine, &pid, &rid, Some(fence), &bot.id, ok, turn_id, ws, res.as_ref().map(|r| r.response.as_str()).unwrap_or(""), payload.owned_files.clone(), hashes);
    }
    (res, runaway)
}

#[allow(clippy::too_many_arguments)]
fn finish_governed_job_run(
    ctx: &BotWorkerContext, job_id: &str, bot_id: &str, owned_files: &[String],
    max_runtime_ms: u64, runaway_reason: Option<&'static str>, res: Option<&EngineTickResult>, is_gui: bool,
) {
    let gov = ctx.engine.bot_dispatcher().governor();
    if let Some(reason) = runaway_reason {
        gov.terminate_live_run(job_id);
        gov.record_bot_runaway(bot_id, ctx.engine.blackboard().as_ref());
        let (kind, suffix) = if is_gui { ("GUI", "; GUI lock released.") } else { ("Headless", ".") };
        let _ = ctx.engine.blackboard().post_contract(
            "orchestration-governor", "blocker", &format!("Runaway {kind} Job Terminated ({job_id})"),
            &format!("Bot '{bot_id}' terminated by {reason} (hardCap={max_runtime_ms}ms){suffix}"), owned_files.to_vec(),
        );
    } else {
        gov.unregister_live_run(job_id);
        if res.is_some_and(|r| matches!(r.outcome, EngineTickOutcome::Completed)) { gov.record_bot_success(bot_id); }
    }
}

fn cleanup_idle_bot_locks(ctx: &BotWorkerContext, bot_id: &str) {
    let active = ctx.engine.bot_dispatcher().governor().active_live_bots();
    if crate::core::bot_dag_wavefront::release_idle_bot_file_locks(ctx.engine.job_queue().as_ref(), &active, bot_id) > 0 { ctx.emit_locks_changed(); }
}

fn spawn_job_heartbeat(
    queue: Arc<dyn crate::domain::interfaces::IJobQueue>,
    job_id: String,
    claim_token: String,
    gui_lock: Option<(String, String)>,
    lease_ms: u64,
    stop: CancellationToken,
    job_cancel: CancellationToken,
) -> JoinHandle<()> {
    let interval = Duration::from_millis((lease_ms / 4).clamp(500, 15_000));
    tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                _ = stop.cancelled() => break,
                _ = job_cancel.cancelled() => break,
                _ = tokio::time::sleep(interval) => {
                    if job_cancel.is_cancelled() {
                        break;
                    }
                    let _ = queue.renew_lease(&job_id, &claim_token, lease_ms);
                    if let Some((ref owner, ref lock_tok)) = gui_lock {
                        let _ = queue.heartbeat_lock(BOT_GUI_LOCK_RESOURCE, owner, lock_tok, lease_ms);
                    }
                }
            }
        }
    })
}

#[allow(clippy::too_many_arguments)]
async fn await_tick_with_governor(
    ctx: &BotWorkerContext, isolated: &Arc<AgentEngine>, job_id: &str, prompt: String,
    posture: crate::domain::types::posture_types::ExecutionPosture, cancel: &CancellationToken,
    shutdown: &CancellationToken, max_runtime_ms: u64,
) -> (Option<crate::domain::types::tick_result::EngineTickResult>, Option<&'static str>) {
    let gov = ctx.engine.bot_dispatcher().governor();
    let prog_gov = Arc::clone(gov);
    let prog_jid = job_id.to_string();
    let mut tick_fut = Box::pin(isolated.tick(EngineTickInput {
        prompt, posture: Some(posture), cancel_token: Some(cancel.clone()),
        on_progress: Some(Arc::new(move |ev| prog_gov.record_live_progress_event(&prog_jid, &ev))),
        ..Default::default()
    }));
    let poll = Duration::from_millis((max_runtime_ms / 4).clamp(50, 250));
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => { cancel.cancel(); return (None, None); }
            out = &mut tick_fut => return (Some(out), None),
            _ = tokio::time::sleep(poll) => {
                if let Some(reason) = gov.check_run_expiry(job_id) { cancel.cancel(); return (None, Some(reason)); }
            }
        }
    }
}

fn settle_bot_job_outcome(
    ctx: &BotWorkerContext,
    job_id: &str,
    claim_token: &str,
    payload: &BotJobPayload,
    lane: TenantStreamLane,
    runaway_reason: Option<&'static str>,
    result: Option<crate::domain::types::tick_result::EngineTickResult>,
) {
    let runaway_killed = runaway_reason.is_some();
    let (succeeded, reply, err_msg) = match result {
        Some(r) if matches!(r.outcome, EngineTickOutcome::Completed) => (true, r.response, None),
        Some(r) => (
            false,
            r.response.clone(),
            Some(format!("Job ended with outcome {:?}", r.outcome)),
        ),
        None if runaway_reason == Some("idle_stall") => (
            false,
            String::new(),
            Some("Idle stall timeout terminated job (no forward progress)".to_string()),
        ),
        None if runaway_killed => (
            false,
            String::new(),
            Some("Runaway wall-clock cap terminated job".to_string()),
        ),
        None => (false, String::new(), Some("Worker shutdown cancelled job".to_string())),
    };

    if !reply.is_empty() {
        let job_thread_key = segregated_job_thread_key(&payload.bot_id);
        let _ = ctx
            .engine
            .bot_roster()
            .append_thread_message(&job_thread_key, SessionMessage::new(Role::Assistant, reply.clone()));
    }
    let mut still_retrying = false;
    if succeeded {
        let clipped_summary: String = reply.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or(&reply).chars().take(240).collect();
        let _ = ctx.engine.job_queue().complete_claim(job_id, claim_token, Some(json!({ "summary": clipped_summary, "reply": reply, "botId": payload.bot_id })));
    } else {
        let raw_msg = err_msg.clone().unwrap_or_else(|| "Bot job execution failed".to_string());
        let auth_failed = crate::plumbing::secret_fingerprint::is_auth_rejection_error(&reply)
            || crate::plumbing::secret_fingerprint::is_auth_rejection_error(&raw_msg);
        let msg = if auth_failed {
            let _ = ctx.engine.sweep_quarantined_active_key();
            ctx.bot_pool.invalidate(&payload.bot_id);
            format!("AUTH_REJECTED: {}", crate::core::orchestration_activity_log::compact_activity_text(&reply))
        } else {
            raw_msg
        };
        let shutdown_cancelled = runaway_reason.is_none() && err_msg.as_deref() == Some("Worker shutdown cancelled job");
        let code = if shutdown_cancelled { "WORKER_SHUTDOWN_CANCELLED" } else if auth_failed { "AUTH_REJECTED" } else if crate::plumbing::tenant_stream_seal::is_transient_stream_failure(&msg) { "TRANSIENT_STREAM_ERROR" } else { "BOT_EXECUTION_FAILED" };
        let _ = ctx.engine.job_queue().fail_claim(job_id, claim_token, "BotExecutionFailed", &msg, Some(code.to_string()));
        still_retrying = ctx.engine.job_queue().get_job(job_id).is_some_and(|j| !j.state.is_terminal());
        // G184: Only surface a permanent Blackboard blocker once all retry attempts are exhausted.
        // Sanitize error summary & attribute to `orchestration-governor` so raw bot failure prose
        // can never smuggle Trojan Unicode or prompt-injection payloads onto the shared blackboard.
        if !still_retrying {
            let safe_msg = heav3ns_shield::strip_trojan_unicode(&msg);
            let _ = ctx.engine.blackboard().post_contract(
                "orchestration-governor",
                "blocker",
                &format!("Job Failed: {}", payload.title),
                &format!("bot={} | job={job_id} | {safe_msg}", payload.bot_id),
                payload.owned_files.clone(),
            );
            ctx.emit_blackboard_changed();
        }
    }
    let event_kind = if runaway_killed { "job.runaway_killed" } else if succeeded { "job.completed" } else if still_retrying { "job.retry_scheduled" } else { "job.failed" };
    let stream_env = ctx.engine.bot_dispatcher().stream_guard().seal_event(&payload.bot_id, lane, Some(job_id), event_kind, if reply.is_empty() { err_msg.as_deref().unwrap_or("") } else { &reply });

    if let Some(ref routine_id) = payload.routine_id {
        let _ = ctx.engine.bot_dispatcher().settle_routine_run(&payload.bot_id, routine_id, succeeded, err_msg.clone());
    }
    let silent = ctx.engine.autopilot().should_suppress_user_notification(payload.mission_id.as_deref(), payload.is_ceo_closeout);
    let linked_project_id = payload.mission_id.as_deref().and_then(|mid| ctx.engine.studio_projects().find_project_by_mission_id(mid)).map(|p| p.id);
    ctx.emit_event("bot.threadUpdated", json!({
        "jobId": job_id, "botId": payload.bot_id, "streamLane": lane.as_str(), "tenantStream": stream_env,
        "missionId": payload.mission_id, "projectId": linked_project_id, "isCeoCloseout": payload.is_ceo_closeout,
        "silent": silent, "reply": reply, "succeeded": succeeded,
        "outcome": if succeeded { "Completed" } else { "Failed" }, "error": err_msg
    }));

    if let Some(ref mid) = payload.mission_id {
        let effect = ctx.engine.autopilot().on_mission_job_settled(MissionJobSettlement {
            mission_id: mid, job_id, bot_id: &payload.bot_id, is_ceo_closeout: payload.is_ceo_closeout,
            is_arbiter_gate: payload.is_arbiter_gate, arbiter_slot: payload.arbiter_slot.as_deref(),
            succeeded, err: err_msg.as_deref(), reply: &reply,
        });
        match effect {
            MissionSettlementEffect::EscalationRaised(esc) => {
                let gk = format!("{:?}", esc.gate_kind);
                crate::ui::rpc_projects::notify_project_mission_escalation(&ctx.engine, mid, &esc.id, &gk, &esc.title, &esc.detail, |t, p| ctx.emit_event(t, p));
                ctx.emit_event("autopilot.escalationRaised", serde_json::to_value(&esc).unwrap_or(json!({})));
                ctx.emit_event("autopilot.changed", serde_json::to_value(ctx.engine.autopilot().snapshot()).unwrap_or(json!({})));
            }
            MissionSettlementEffect::ArbiterClosingGateQueued(_) | MissionSettlementEffect::CeoCloseoutQueued(_) => {
                ctx.wake.notify_waiters();
                ctx.emit_event("autopilot.changed", serde_json::to_value(ctx.engine.autopilot().snapshot()).unwrap_or(json!({})));
            }
            MissionSettlementEffect::MissionCompleted(mission) => {
                crate::ui::rpc_projects::notify_project_mission_completed(&ctx.engine, &mission.id, mission.status, mission.executive_summary.as_deref(), |t, p| ctx.emit_event(t, p));
                ctx.emit_event("autopilot.missionCompleted", serde_json::to_value(&mission).unwrap_or(json!({})));
                ctx.emit_event("autopilot.changed", serde_json::to_value(ctx.engine.autopilot().snapshot()).unwrap_or(json!({})));
            }
            MissionSettlementEffect::None => {}
        }
    }
    let throttled = !succeeded && err_msg.as_deref().is_some_and(|m| m.contains("429") || m.to_ascii_lowercase().contains("rate limit") || m.to_ascii_lowercase().contains("throttl"));
    if lane == TenantStreamLane::HeadlessJob {
        ctx.engine.bot_dispatcher().headless_concurrency().record_outcome(succeeded, throttled);
    }
    ctx.engine.bot_dispatcher().governor().notify_activity_changed();
    ctx.emit_kanban_changed();
}

