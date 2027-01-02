// [LAYER: CORE]
//! Sovereign Orchestration Governor, Zombie Sweeper & Runaway Terminator (`G160`–`G166`):
//! - Enforces Strict Stream Isolation (NO direct bot-to-bot chat, NO AI-Council / Tribunal voting,
//!   NO raw transcript dumps — indirect Kanban/Blackboard/Brief coordination ONLY).
//! - Blocks self-handoffs, A->B->A ping-pong loops, spawn-storms, delegation-depth overflows,
//!   and queue saturation before a runaway job can ever be enqueued.
//! - Tracks every live running job with hard wall-clock deadlines and kills runaway jobs
//!   deterministically via `CancellationToken`.
//! - Sweeps Active Queue Zombies (active jobs with dead/missing runners), Deadlocked Downstream
//!   DAG Zombies (waiting jobs whose upstream `depends_on_job_ids` failed/cancelled), orphaned
//!   file/docs/GUI locks, and ghost Review markers.

use crate::core::orchestration_activity_log::{compact_activity_text, BotActivityLog, BotActivityRecord};
use crate::domain::interfaces::{IJobQueue, IWorkspaceBlackboard};
use crate::domain::types::bot_types::{BotJobPayload, BOT_GUI_LOCK_RESOURCE};
use crate::domain::types::progress::EngineProgressEvent;
use crate::domain::types::queue_ops_types::QueueJobQuery;
use crate::domain::types::queue_types::QueueJobState;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::orchestration_governor_rules::{has_directed_handoff_path, sanitize_structured_kanban_brief, worker_process_is_dead};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

const MAX_RECENT_ACTIVITIES_PER_JOB: usize = 12;

/// Deterministic liveness classification from job idle age and configured idle-stall cap.
pub fn classify_job_liveness(idle_ms: u64, idle_cap_ms: u64) -> &'static str {
    let cap = idle_cap_ms.max(1_000);
    let warn_ms = (cap * 2 / 5).clamp(1_000, 120_000);
    let think_ms = (cap / 10).clamp(500, 30_000);
    if idle_ms >= cap {
        "idle_stalled"
    } else if idle_ms >= warn_ms {
        "slow_warning"
    } else if idle_ms >= think_ms {
        "thinking_or_waiting_llm"
    } else {
        "active_progressing"
    }
}

/// Formats an `EngineProgressEvent` into a bounded, secret-redacted `(phase, activity)` pair.
pub fn format_engine_progress_activity(ev: &EngineProgressEvent) -> (String, String) {
    let phase = format!("{:?}", ev.phase).to_lowercase();
    let msg = ev.message.trim();
    let detail = ev.detail.as_deref().map(str::trim).unwrap_or("");
    let mut raw = if detail.is_empty() || msg.contains(detail) {
        msg.to_string()
    } else if msg.is_empty() {
        detail.to_string()
    } else {
        format!("{msg}: {detail}")
    };
    if raw.is_empty() {
        raw = format!("Phase {phase}");
    }
    let clipped = compact_activity_text(&raw);
    (phase, clipped)
}

/// Configurable limits for the Sovereign Orchestration Governor (`G160`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrchestrationGovernorConfig {
    pub max_headless_runtime_ms: u64,
    pub max_gui_runtime_ms: u64,
    pub idle_stall_timeout_ms: u64,
    pub max_delegation_depth: u32,
    pub max_spawns_per_bot_per_minute: usize,
    pub max_total_live_jobs: usize,
    pub ping_pong_window_ms: u64,
    pub zombie_lease_grace_ms: u64,
    pub max_consecutive_bot_runaways: u32,
}

impl Default for OrchestrationGovernorConfig {
    fn default() -> Self {
        Self {
            max_headless_runtime_ms: 900_000,
            max_gui_runtime_ms: 300_000,
            idle_stall_timeout_ms: 150_000,
            max_delegation_depth: 4,
            max_spawns_per_bot_per_minute: 6,
            max_total_live_jobs: 24,
            ping_pong_window_ms: 120_000,
            zombie_lease_grace_ms: 10_000,
            max_consecutive_bot_runaways: 3,
        }
    }
}

/// Live runner handle registered while a bot job is actively executing.
#[derive(Clone)]
struct LiveJobRun {
    job_id: String,
    bot_id: String,
    requires_gui: bool,
    started_at_ms: u64,
    last_progress_at_ms: u64,
    progress_events: u64,
    last_phase: String,
    last_activity: String,
    recent_activities: VecDeque<String>,
    max_runtime_ms: u64,
    cancel_token: CancellationToken,
}

/// Directed handoff edge recorded in a bounded ring to catch A->B->A ping-pong loops.
#[derive(Debug, Clone)]
struct HandoffEdge {
    from_bot: String,
    to_bot: String,
    at_ms: u64,
}

/// Deterministic report returned by `sweep_zombies_and_runaways`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ZombieSweepReport {
    pub runaways_terminated: usize,
    pub queue_zombies_swept: usize,
    pub dag_zombies_cancelled: usize,
    pub orphaned_locks_reclaimed: usize,
    pub terminated_job_ids: Vec<String>,
    pub changed: bool,
}

/// Request payload checked by `OrchestrationGovernor::admit_kanban_brief_handoff`.
pub struct HandoffAdmissionRequest<'a> {
    pub from_bot: &'a str,
    pub target_bot: &'a str,
    pub title: &'a str,
    pub raw_prompt: &'a str,
    pub delegation_depth: u32,
    pub owned_files: &'a [String],
    pub depends_on_job_ids: &'a [String],
    pub current_live_jobs: usize,
}

/// Centralized Sovereign Orchestration Governor, Zombie Sweeper, and Runaway Terminator.
pub struct OrchestrationGovernor {
    config: Mutex<OrchestrationGovernorConfig>,
    live_runs: Mutex<HashMap<String, LiveJobRun>>,
    recent_handoffs: Mutex<VecDeque<HandoffEdge>>,
    spawn_timestamps_by_bot: Mutex<HashMap<String, VecDeque<u64>>>,
    consecutive_runaways_by_bot: Mutex<HashMap<String, u32>>,
    /// Elastic half-open circuit breaker map: `bot_id -> cooldown_until_ms`.
    tripped_bots: Mutex<HashMap<String, u64>>,
    runaways_terminated_total: AtomicU64,
    zombies_swept_total: AtomicU64,
    dag_zombies_cancelled_total: AtomicU64,
    pub(crate) tribunal_blocks_total: AtomicU64,
    ping_pong_blocks_total: AtomicU64,
    pub(crate) spawn_storm_blocks_total: AtomicU64,
    activity_seq: AtomicU64,
    activity_notify: Arc<Notify>,
    activity_log: BotActivityLog,
    /// Durable EO-001 Phase 4 silent-loop containment ledger (defaults to `ObservationOnly`).
    pub(crate) loop_containment: Mutex<heav3ns_shield::DurableLoopContainmentLedger>,
    /// Durable cross-session handoff ring, artifact flip-flop, and claim-echo tracker (`SLD-001..005`).
    pub(crate) loop_tracker: Mutex<heav3ns_shield::CrossSessionLoopTracker>,
}

impl Default for OrchestrationGovernor {
    fn default() -> Self {
        Self::new(OrchestrationGovernorConfig::default())
    }
}

impl OrchestrationGovernor {
    pub fn new(config: OrchestrationGovernorConfig) -> Self {
        Self {
            config: Mutex::new(config),
            live_runs: Mutex::new(HashMap::new()),
            recent_handoffs: Mutex::new(VecDeque::with_capacity(64)),
            spawn_timestamps_by_bot: Mutex::new(HashMap::new()),
            consecutive_runaways_by_bot: Mutex::new(HashMap::new()),
            tripped_bots: Mutex::new(HashMap::new()),
            runaways_terminated_total: AtomicU64::new(0),
            zombies_swept_total: AtomicU64::new(0),
            dag_zombies_cancelled_total: AtomicU64::new(0),
            tribunal_blocks_total: AtomicU64::new(0),
            ping_pong_blocks_total: AtomicU64::new(0),
            spawn_storm_blocks_total: AtomicU64::new(0),
            activity_seq: AtomicU64::new(0),
            activity_notify: Arc::new(Notify::new()),
            activity_log: BotActivityLog::default(),
            loop_containment: Mutex::new(heav3ns_shield::DurableLoopContainmentLedger::new(
                heav3ns_shield::ShieldOperatingMode::ObservationOnly,
            )),
            loop_tracker: Mutex::new(heav3ns_shield::CrossSessionLoopTracker::new()),
        }
    }

    /// Returns strictly incremental bot activity milestones with `seq > since_seq`.
    pub fn activity_log_since(&self, since_seq: u64, limit: usize) -> Vec<BotActivityRecord> {
        self.activity_log.since(since_seq, limit)
    }

    /// Returns `(records, dropped_count)` for `seq > since_seq` so callers detect truncated deltas.
    pub fn activity_log_since_with_meta(&self, since_seq: u64, limit: usize) -> (Vec<BotActivityRecord>, usize) {
        self.activity_log.since_with_meta(since_seq, limit)
    }

    /// Latest monotonic sequence number in the persistent bot activity ledger.
    pub fn latest_activity_log_seq(&self) -> u64 {
        self.activity_log.latest_seq()
    }

    /// Event-driven wakeup handle signalled on every live bot progress update or job transition.
    pub fn activity_notify(&self) -> Arc<Notify> {
        Arc::clone(&self.activity_notify)
    }

    /// Monotonic counter incremented on every live activity update or job lifecycle transition.
    pub fn activity_sequence(&self) -> u64 {
        self.activity_seq.load(Ordering::Acquire)
    }

    /// Signals waiting observers (e.g. MCP `heav3ns_wait_for_bots`) that observable bot state changed.
    pub fn notify_activity_changed(&self) {
        self.activity_seq.fetch_add(1, Ordering::Release);
        self.activity_notify.notify_waiters();
    }

    pub fn config(&self) -> OrchestrationGovernorConfig {
        lock_unpoison(&self.config).clone()
    }

    pub fn set_config(&self, cfg: OrchestrationGovernorConfig) {
        *lock_unpoison(&self.config) = cfg;
    }

    pub fn max_runtime_ms_for(&self, requires_gui: bool) -> u64 {
        let cfg = self.config();
        if requires_gui {
            cfg.max_gui_runtime_ms.max(1_000)
        } else {
            cfg.max_headless_runtime_ms.max(1_000)
        }
    }

    /// Strict Stream-Isolation & Anti-Tribunal admission gate for any Kanban brief handoff (`G161`, `G162`).
    /// Returns a sanitized, bounded `[KANBAN BRIEF]` string on admission or a hard rejection code.
    pub fn admit_kanban_brief_handoff(
        &self,
        req: HandoffAdmissionRequest<'_>,
    ) -> Result<String, String> {
        let cfg = self.config();
        let from = req.from_bot.trim();
        let target = req.target_bot.trim();
        let now = now_ms();

        // 1. Block self-handoff infinite loops.
        if from.eq_ignore_ascii_case(target) {
            self.ping_pong_blocks_total.fetch_add(1, Ordering::Relaxed);
            return Err(format!(
                "GOVERNOR_SELF_HANDOFF_BLOCKED: Bot '{from}' cannot hand off a job to itself."
            ));
        }

        // 2. Enforce delegation depth cap.
        if req.delegation_depth > cfg.max_delegation_depth {
            self.spawn_storm_blocks_total.fetch_add(1, Ordering::Relaxed);
            return Err(format!(
                "GOVERNOR_DELEGATION_DEPTH_EXCEEDED: Depth {} exceeds cap {}.",
                req.delegation_depth, cfg.max_delegation_depth
            ));
        }

        // 3. Enforce global queue saturation ceiling.
        if req.current_live_jobs >= cfg.max_total_live_jobs {
            self.spawn_storm_blocks_total.fetch_add(1, Ordering::Relaxed);
            return Err(format!(
                "GOVERNOR_QUEUE_SATURATED: Live jobs ({}) reached saturation cap ({}). Drain existing Kanban work first.",
                req.current_live_jobs, cfg.max_total_live_jobs
            ));
        }

        // 4. Enforce Anti-Tribunal / No-Direct-Bot-Chat law via PragmatismGuardEngine (negation-aware!).
        let trib_prompt = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_tribunal_or_chat(
            crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
            from,
            req.raw_prompt,
        );
        let trib_title = if !trib_prompt.verdict.is_blocked() {
            Some(crate::domain::interfaces::IPragmatismGuardEngine::evaluate_tribunal_or_chat(
                crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
                from,
                req.title,
            ))
        } else {
            None
        };
        if trib_prompt.verdict.is_blocked() {
            self.tribunal_blocks_total.fetch_add(1, Ordering::Relaxed);
            return Err(format!(
                "GOVERNOR_TRIBUNAL_CHAT_BLOCKED: Rejected handoff ({}).",
                trib_prompt.reason
            ));
        }
        if let Some(t) = trib_title.filter(|d| d.verdict.is_blocked()) {
            self.tribunal_blocks_total.fetch_add(1, Ordering::Relaxed);
            return Err(format!(
                "GOVERNOR_TRIBUNAL_CHAT_BLOCKED: Rejected handoff ({}).",
                t.reason
            ));
        }

        // 4b. Delegate to PragmatismGuardEngine to block ceremonial bloat & goal-reversing handoffs.
        let prag = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_handoff_brief(
            crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
            from,
            target,
            req.raw_prompt,
        );
        if prag.verdict.is_blocked() {
            self.tribunal_blocks_total.fetch_add(1, Ordering::Relaxed);
            let code = if prag.code == "PRAGMATISM_CEREMONY_BLOAT_BLOCKED" {
                "GOVERNOR_CEREMONY_BLOAT_BLOCKED"
            } else {
                prag.code.as_str()
            };
            return Err(format!("{code}: {}", prag.reason));
        }

        // 5. Block 2-hop ping-pong (A->B->A) AND N-hop cyclic rings (A->B->C->A) within window (`G168`).
        let is_human_or_system = matches!(from, "user" | "studio-main" | "system");
        if !is_human_or_system {
            let mut edges = lock_unpoison(&self.recent_handoffs);
            edges.retain(|e| now.saturating_sub(e.at_ms) <= cfg.ping_pong_window_ms);
            let pairs: Vec<(String, String)> = edges
                .iter()
                .map(|e| (e.from_bot.clone(), e.to_bot.clone()))
                .collect();
            if has_directed_handoff_path(&pairs, target, from) {
                self.ping_pong_blocks_total.fetch_add(1, Ordering::Relaxed);
                return Err(format!(
                    "GOVERNOR_PING_PONG_LOOP_BLOCKED: Handoff '{from}' -> '{target}' would close a cyclic handoff ring within {}s. Post a Blackboard contract or escalate to PM/CEO instead.",
                    cfg.ping_pong_window_ms / 1000
                ));
            }
            edges.push_back(HandoffEdge {
                from_bot: from.to_string(),
                to_bot: target.to_string(),
                at_ms: now,
            });
            while edges.len() > 128 {
                edges.pop_front();
            }
        }

        // 6. Per-bot sliding 60s spawn-rate governor (prevents runaway fork-bomb bots).
        if !is_human_or_system {
            let mut spawns = lock_unpoison(&self.spawn_timestamps_by_bot);
            let q = spawns.entry(from.to_string()).or_default();
            q.retain(|ts| now.saturating_sub(*ts) <= 60_000);
            if q.len() >= cfg.max_spawns_per_bot_per_minute {
                self.spawn_storm_blocks_total.fetch_add(1, Ordering::Relaxed);
                return Err(format!(
                    "GOVERNOR_SPAWN_STORM_BLOCKED: Bot '{from}' exceeded {} handoffs/min.",
                    cfg.max_spawns_per_bot_per_minute
                ));
            }
            q.push_back(now);
        }

        // 7. Produce sanitized, bounded structured Kanban Brief (strips raw transcript markers).
        Ok(sanitize_structured_kanban_brief(
            from,
            target,
            req.title,
            req.raw_prompt,
            req.owned_files,
            req.depends_on_job_ids,
        ))
    }

    /// Registers an active job execution with a hard wall-clock deadline (`G163`).
    pub fn register_live_run(
        &self,
        job_id: &str,
        bot_id: &str,
        requires_gui: bool,
        cancel_token: CancellationToken,
    ) -> u64 {
        let now = now_ms();
        let max_runtime_ms = self.max_runtime_ms_for(requires_gui);
        let mut recent_activities = VecDeque::with_capacity(MAX_RECENT_ACTIVITIES_PER_JOB);
        recent_activities.push_back("Starting execution".to_string());
        let run = LiveJobRun {
            job_id: job_id.to_string(),
            bot_id: bot_id.to_string(),
            requires_gui,
            started_at_ms: now,
            last_progress_at_ms: now,
            progress_events: 0,
            last_phase: "starting".to_string(),
            last_activity: "Starting execution".to_string(),
            recent_activities,
            max_runtime_ms,
            cancel_token,
        };
        lock_unpoison(&self.live_runs).insert(job_id.to_string(), run);
        self.activity_log.record(job_id, bot_id, "started", "starting", "Starting execution");
        self.notify_activity_changed();
        max_runtime_ms
    }

    /// Records forward execution progress (LLM event, tool call, or Blackboard epoch bump)
    /// so actively working jobs are not falsely killed by the idle-stall timer.
    pub fn record_live_progress(&self, job_id: &str) {
        let mut bot_id_opt = None;
        if let Some(run) = lock_unpoison(&self.live_runs).get_mut(job_id) {
            run.last_progress_at_ms = now_ms();
            run.progress_events = run.progress_events.saturating_add(1);
            bot_id_opt = Some(run.bot_id.clone());
        }
        if let Some(bot_id) = bot_id_opt {
            self.activity_log.record(job_id, &bot_id, "progress", "working", "Forward progress");
        }
        self.notify_activity_changed();
    }

    /// Records forward execution progress along with a bounded, redacted human-readable activity label.
    pub fn record_live_progress_detail(&self, job_id: &str, phase: &str, activity: &str) {
        let safe_phase: String = phase.trim().chars().take(32).collect();
        let safe_act = compact_activity_text(activity);
        let mut bot_id_opt = None;
        if let Some(run) = lock_unpoison(&self.live_runs).get_mut(job_id) {
            run.last_progress_at_ms = now_ms();
            run.progress_events = run.progress_events.saturating_add(1);
            if !safe_phase.is_empty() {
                run.last_phase = safe_phase.clone();
            }
            if !safe_act.is_empty() {
                if run.recent_activities.back().map(String::as_str) != Some(safe_act.as_str()) {
                    if run.recent_activities.len() >= MAX_RECENT_ACTIVITIES_PER_JOB {
                        run.recent_activities.pop_front();
                    }
                    run.recent_activities.push_back(safe_act.clone());
                }
                run.last_activity = safe_act.clone();
            }
            bot_id_opt = Some(run.bot_id.clone());
        }
        if let Some(bot_id) = bot_id_opt {
            if !safe_act.is_empty() {
                self.activity_log.record(job_id, &bot_id, "progress", &safe_phase, &safe_act);
            }
        }
        self.notify_activity_changed();
    }

    /// Records a structured `EngineProgressEvent` from a running bot engine into live telemetry.
    pub fn record_live_progress_event(&self, job_id: &str, ev: &EngineProgressEvent) {
        let (phase, activity) = format_engine_progress_activity(ev);
        self.record_live_progress_detail(job_id, &phase, &activity);
    }

    /// Checks whether a live run has exceeded either its hard wall-clock ceiling or its
    /// zero-progress idle-stall timeout.
    pub fn check_run_expiry(&self, job_id: &str) -> Option<&'static str> {
        let now = now_ms();
        let idle_cap = self.config().idle_stall_timeout_ms.max(1_000);
        let map = lock_unpoison(&self.live_runs);
        let run = map.get(job_id)?;
        if now.saturating_sub(run.started_at_ms) >= run.max_runtime_ms {
            Some("wall_clock_cap")
        } else if now.saturating_sub(run.last_progress_at_ms) >= idle_cap {
            Some("idle_stall")
        } else {
            None
        }
    }

    /// Unregisters a finished/cancelled job run cleanly.
    pub fn unregister_live_run(&self, job_id: &str) {
        if let Some(run) = lock_unpoison(&self.live_runs).remove(job_id) {
            self.activity_log.record(job_id, &run.bot_id, "finished", "completed", &format!("Finished after {}s ({} events)", now_ms().saturating_sub(run.started_at_ms) / 1000, run.progress_events));
        }
        self.notify_activity_changed();
    }

    /// Force-terminates a live running job immediately (`G163`).
    pub fn terminate_live_run(&self, job_id: &str) -> bool {
        if let Some(run) = lock_unpoison(&self.live_runs).remove(job_id) {
            run.cancel_token.cancel();
            self.runaways_terminated_total.fetch_add(1, Ordering::Relaxed);
            self.activity_log.record(job_id, &run.bot_id, "terminated", "failed", "Terminated by governor");
            self.notify_activity_changed();
            true
        } else {
            false
        }
    }

    pub fn is_live_run(&self, job_id: &str) -> bool {
        lock_unpoison(&self.live_runs).contains_key(job_id)
    }

    pub fn active_live_bots(&self) -> BTreeSet<String> {
        lock_unpoison(&self.live_runs)
            .values()
            .map(|r| r.bot_id.clone())
            .collect()
    }

    /// Records a runaway or repeated failure for `bot_id` and trips the bot's Governor circuit
    /// breaker once consecutive runaways reach `max_consecutive_bot_runaways` (`G172`).
    pub fn record_bot_runaway(
        &self,
        bot_id: &str,
        blackboard: &dyn IWorkspaceBlackboard,
    ) -> bool {
        let cap = self.config().max_consecutive_bot_runaways.max(1);
        let count = {
            let mut map = lock_unpoison(&self.consecutive_runaways_by_bot);
            let entry = map.entry(bot_id.to_string()).or_insert(0);
            *entry = entry.saturating_add(1);
            *entry
        };
        if count >= cap {
            let exponent = count.saturating_sub(cap).min(3);
            let cooldown_ms = (60_000u64.saturating_mul(1u64 << exponent)).min(300_000);
            let until_ms = now_ms().saturating_add(cooldown_ms);
            let newly_tripped = lock_unpoison(&self.tripped_bots)
                .insert(bot_id.to_string(), until_ms)
                .is_none();
            if newly_tripped {
                let _ = blackboard.post_contract(
                    "orchestration-governor",
                    "blocker",
                    &format!("Bot Circuit Breaker Tripped ({bot_id})"),
                    &format!(
                        "Bot '{bot_id}' hit {count} consecutive runaway/timeout terminations (cap={cap}); elastic cooldown {}s before half-open probe.",
                        cooldown_ms / 1000
                    ),
                    Vec::new(),
                );
            }
            true
        } else {
            false
        }
    }

    /// Resets consecutive runaway counter & closes any half-open circuit after a clean completion.
    pub fn record_bot_success(&self, bot_id: &str) {
        lock_unpoison(&self.consecutive_runaways_by_bot).remove(bot_id);
        lock_unpoison(&self.tripped_bots).remove(bot_id);
    }

    /// Returns bots currently within their elastic circuit-breaker cooldown window.
    /// Once `cooldown_until_ms <= now_ms()`, the bot automatically transitions to Half-Open.
    pub fn tripped_bots(&self) -> BTreeSet<String> {
        let now = now_ms();
        lock_unpoison(&self.tripped_bots)
            .iter()
            .filter(|(_, &until)| until > now)
            .map(|(k, _)| k.clone())
            .collect()
    }

    /// Human operator reset for a tripped bot circuit breaker (`orchestration.resetBotBreaker`).
    pub fn reset_bot_breaker(&self, bot_id: &str) -> bool {
        lock_unpoison(&self.consecutive_runaways_by_bot).remove(bot_id);
        lock_unpoison(&self.tripped_bots).remove(bot_id).is_some()
    }

    /// Deterministic Zombie Sweeper & Runaway Terminator (`G163`, `G164`, `G165`):
    /// 1. Terminates live runs exceeding `max_runtime_ms` (hard wall-clock runaway kill).
    /// 2. Sweeps Active Queue Zombies (active in queue with NO live run in Governor).
    /// 3. Cancels Deadlocked Downstream DAG Zombies (waiting jobs whose upstream failed/cancelled).
    /// 4. Reclaims orphaned `file:*` / `file#*` / `docs:sync` / `computer:gui` locks.
    pub fn sweep_zombies_and_runaways(
        &self,
        queue: &dyn IJobQueue,
        blackboard: &dyn IWorkspaceBlackboard,
    ) -> ZombieSweepReport {
        let now = now_ms();
        let cfg = self.config();
        let mut report = ZombieSweepReport::default();

        // 1. Kill hard wall-clock or zero-progress idle-stall runaways currently tracked in live_runs.
        let idle_cap = cfg.idle_stall_timeout_ms.max(1_000);
        let expired_runs: Vec<(LiveJobRun, &'static str)> = {
            let mut map = lock_unpoison(&self.live_runs);
            let mut dead = Vec::new();
            map.retain(|_, run| {
                let elapsed = now.saturating_sub(run.started_at_ms);
                let idle = now.saturating_sub(run.last_progress_at_ms);
                if elapsed >= run.max_runtime_ms {
                    dead.push((run.clone(), "wall_clock_cap"));
                    false
                } else if idle >= idle_cap {
                    dead.push((run.clone(), "idle_stall"));
                    false
                } else {
                    true
                }
            });
            dead
        };
        for (run, reason) in expired_runs {
            run.cancel_token.cancel();
            let _ = queue.cancel(&run.job_id);
            report.runaways_terminated += 1;
            report.terminated_job_ids.push(run.job_id.clone());
            self.runaways_terminated_total.fetch_add(1, Ordering::Relaxed);
            let _ = blackboard.post_contract(
                "orchestration-governor",
                "blocker",
                &format!("Runaway Job Terminated ({})", run.job_id),
                &format!(
                    "Bot '{}' hit {reason} (elapsed={}ms, idle={}ms, progress={}, max={}ms, idleCap={}ms, gui={}); cancelled & locks reclaimed.",
                    run.bot_id,
                    now.saturating_sub(run.started_at_ms),
                    now.saturating_sub(run.last_progress_at_ms),
                    run.progress_events,
                    run.max_runtime_ms,
                    idle_cap,
                    run.requires_gui
                ),
                Vec::new(),
            );
        }

        // Snapshot live runner sets AFTER runaway kills.
        let (live_job_ids, live_bot_ids): (BTreeSet<String>, BTreeSet<String>) = {
            let map = lock_unpoison(&self.live_runs);
            (
                map.keys().cloned().collect(),
                map.values().map(|r| r.bot_id.clone()).collect(),
            )
        };

        // 2. Scan BroccoliJobQueue for Active Queue Zombies & Deadlocked Downstream DAG Zombies.
        let records = queue
            .list_job_records(&QueueJobQuery {
                queue_name: None,
                states: None,
                limit: Some(256),
                offset: Some(0),
                before_id: None,
            })
            .unwrap_or_default();
        let mut state_by_id: HashMap<String, QueueJobState> = records
            .iter()
            .map(|r| (r.id.clone(), r.state))
            .collect();

        // 2a. Sweep Active Queue Zombies (active in queue with no live runner).
        for rec in &records {
            if rec.state == QueueJobState::Active {
                let has_runner = live_job_ids.contains(&rec.id);
                let lease_dead = rec
                    .lease_expires_at_ms
                    .is_some_and(|exp| now >= exp.saturating_add(cfg.zombie_lease_grace_ms));
                let age_ms = now.saturating_sub(rec.updated_at_ms);
                let owner_pid_dead = worker_process_is_dead(rec.worker_id.as_deref());
                if !has_runner
                    && (owner_pid_dead || lease_dead || age_ms >= cfg.zombie_lease_grace_ms)
                    && queue.cancel(&rec.id).unwrap_or(false)
                {
                    state_by_id.insert(rec.id.clone(), QueueJobState::Cancelled);
                    report.queue_zombies_swept += 1;
                    report.terminated_job_ids.push(rec.id.clone());
                    self.zombies_swept_total.fetch_add(1, Ordering::Relaxed);
                    let _ = blackboard.post_contract(
                        "orchestration-governor",
                        "blocker",
                        &format!("Zombie Job Swept ({})", rec.id),
                        &format!(
                            "Queue job '{}' was Active with no live runner (lease_dead={lease_dead}, idle={}ms); cancelled.",
                            rec.id, age_ms
                        ),
                        Vec::new(),
                    );
                }
            }
        }

        // 2b. Fixed-point transitive DAG zombie cascade (`G168`): if A fails -> cancel B -> cancel C in ONE sweep!
        for _pass in 0..16 {
            let mut cancelled_in_pass = 0usize;
            for rec in &records {
                if !matches!(
                    state_by_id.get(&rec.id),
                    Some(QueueJobState::Waiting | QueueJobState::Delayed)
                ) {
                    continue;
                }
                if let Ok(payload) = serde_json::from_value::<BotJobPayload>(rec.data.clone()) {
                    let failed_dep = payload.depends_on_job_ids.iter().find(|dep| {
                        matches!(
                            state_by_id.get(dep.as_str()),
                            Some(QueueJobState::Failed | QueueJobState::Cancelled)
                        )
                    });
                    if let Some(bad_dep) = failed_dep {
                        if queue.cancel(&rec.id).unwrap_or(false) {
                            state_by_id.insert(rec.id.clone(), QueueJobState::Cancelled);
                            cancelled_in_pass += 1;
                            report.dag_zombies_cancelled += 1;
                            report.terminated_job_ids.push(rec.id.clone());
                            self.dag_zombies_cancelled_total.fetch_add(1, Ordering::Relaxed);
                            let _ = blackboard.post_contract(
                                "orchestration-governor",
                                "blocker",
                                &format!("DAG Zombie Cancelled ({})", rec.id),
                                &format!(
                                    "Downstream job '{}' depended on terminated upstream '{}'; cancelled to prevent permanent queue deadlock.",
                                    rec.id, bad_dep
                                ),
                                payload.owned_files,
                            );
                        }
                    }
                }
            }
            if cancelled_in_pass == 0 {
                break;
            }
        }

        // 3. Reclaim orphaned locks whose owner has no live runner or whose lease expired.
        for lock in queue.list_locks() {
            let norm_owner = lock.owner.strip_prefix("bot:").unwrap_or(&lock.owner);
            let is_governed = lock.resource == BOT_GUI_LOCK_RESOURCE
                || lock.resource.starts_with("file:")
                || lock.resource.starts_with("file#")
                || lock.resource == "docs:sync";
            if !is_governed {
                continue;
            }
            let expired = lock.expires_at_ms <= now;
            let no_live_runner = norm_owner != "studio-main"
                && norm_owner != "studio-gui"
                && !live_bot_ids.contains(norm_owner);
            let dead_gui_runner = lock.resource == BOT_GUI_LOCK_RESOURCE
                && !lock_unpoison(&self.live_runs).values().any(|r| r.requires_gui);
            if (expired || no_live_runner || dead_gui_runner)
                && queue.force_release_lock(&lock.resource).unwrap_or(false)
            {
                report.orphaned_locks_reclaimed += 1;
            }
        }

        report.changed = report.runaways_terminated > 0
            || report.queue_zombies_swept > 0
            || report.dag_zombies_cancelled > 0
            || report.orphaned_locks_reclaimed > 0;
        report
    }

    /// Returns live Governor telemetry for `orchestration.snapshot` & `governor_status`.
    pub fn snapshot(&self) -> Value {
        let now = now_ms();
        let cfg = self.config();
        let active_runs: Vec<Value> = lock_unpoison(&self.live_runs)
            .values()
            .map(|r| {
                let idle_ms = now.saturating_sub(r.last_progress_at_ms);
                json!({
                    "jobId": r.job_id, "botId": r.bot_id, "requiresGui": r.requires_gui,
                    "elapsedMs": now.saturating_sub(r.started_at_ms), "idleMs": idle_ms,
                    "progressEvents": r.progress_events, "lastPhase": r.last_phase, "lastActivity": r.last_activity,
                    "recentActivities": r.recent_activities.iter().cloned().collect::<Vec<_>>(),
                    "livenessState": classify_job_liveness(idle_ms, cfg.idle_stall_timeout_ms), "maxRuntimeMs": r.max_runtime_ms,
                })
            })
            .collect();
        json!({
            "mode": "indirect_kanban_blackboard_only", "directBotChatForbidden": true, "tribunalVotingForbidden": true,
            "activitySequence": self.activity_sequence(), "activityLogSeq": self.latest_activity_log_seq(),
            "recentActivityLog": self.activity_log.recent(24), "activeRunsCount": active_runs.len(), "activeRuns": active_runs,
            "runawaysTerminated": self.runaways_terminated_total.load(Ordering::Relaxed),
            "zombiesSwept": self.zombies_swept_total.load(Ordering::Relaxed),
            "dagZombiesCancelled": self.dag_zombies_cancelled_total.load(Ordering::Relaxed),
            "tribunalBlocks": self.tribunal_blocks_total.load(Ordering::Relaxed),
            "pingPongBlocks": self.ping_pong_blocks_total.load(Ordering::Relaxed),
            "spawnStormBlocks": self.spawn_storm_blocks_total.load(Ordering::Relaxed),
            "trippedBots": self.tripped_bots().into_iter().collect::<Vec<_>>(),
            "pragmatismGuard": crate::domain::interfaces::IPragmatismGuardEngine::snapshot(
                crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref()
            ),
            "limits": cfg,
        })
    }
}
