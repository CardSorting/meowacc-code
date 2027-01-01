// [LAYER: UI]
//! Deterministic MCP streaming progress (`notifications/progress`), structured logging
//! (`notifications/message`), RAII tool heartbeats, liveness synthesis, and event-driven
//! delta-aware `heav3ns_wait_for_bots` execution.

use crate::core::orchestration_governor::format_engine_progress_activity;
use crate::domain::interfaces::bots::IBotJobDispatcher;
use crate::domain::types::autopilot_types::AutopilotMissionStatus;
use crate::domain::types::bot_kanban_types::BotKanbanColumn;
use crate::domain::types::progress::EngineProgressEvent;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::{fnv1a_32, lock_unpoison};
use crate::plumbing::secret_redactor::DeterministicSecretRedactor;
use crate::ui::mcp_state::{redact_json_secrets, McpContext, McpLogLevel, McpServerState};
use crate::ui::mcp_transport::McpTransportStats;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;

pub const DEFAULT_MCP_HEARTBEAT_SECS: u64 = 3;
pub const DEFAULT_MCP_COALESCE_MS: u64 = 1_000;
const MIN_PROGRESS_EMIT_GAP_MS: u64 = 350;

/// Thread-safe JSON-RPC 2.0 outbound frame callback (backed by `McpFrameWriter::write_frame`).
pub type McpNotificationSink = Arc<dyn Fn(&Value) -> bool + Send + Sync>;

/// Per-call MCP progress & logging emitter with strictly monotonic progress sequence numbers.
#[derive(Clone)]
pub struct McpCallProgress {
    sink: Option<McpNotificationSink>,
    progress_token: Option<Value>,
    stats: Arc<McpTransportStats>,
    state: Arc<McpServerState>,
    seq: Arc<AtomicU64>,
    last_emit_ms: Arc<AtomicU64>,
    started_at: tokio::time::Instant,
    tool_name: String,
    last_summary: Arc<Mutex<String>>,
}

impl McpCallProgress {
    pub fn new(
        sink: Option<McpNotificationSink>,
        progress_token: Option<Value>,
        stats: Arc<McpTransportStats>,
        state: Arc<McpServerState>,
        tool_name: &str,
    ) -> Self {
        Self {
            sink,
            progress_token,
            stats,
            state,
            seq: Arc::new(AtomicU64::new(0)),
            last_emit_ms: Arc::new(AtomicU64::new(0)),
            started_at: tokio::time::Instant::now(),
            tool_name: tool_name.to_string(),
            last_summary: Arc::new(Mutex::new(String::new())),
        }
    }

    pub fn noop(stats: Arc<McpTransportStats>, state: Arc<McpServerState>, tool_name: &str) -> Self {
        Self::new(None, None, stats, state, tool_name)
    }

    pub fn has_progress_token(&self) -> bool {
        self.progress_token.is_some()
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    /// Emits a strictly monotonic `notifications/progress` frame (when `_meta.progressToken` is set)
    /// and a secret-redacted `notifications/message` log frame (when permitted by `logging/setLevel`).
    pub fn emit_progress(&self, message: &str, total: Option<u64>, level: McpLogLevel) -> bool {
        let Some(ref sink) = self.sink else {
            return false;
        };
        let redacted = DeterministicSecretRedactor::redact(message.trim());
        let clipped: String = redacted.chars().take(512).collect();
        if clipped.is_empty() {
            return false;
        }
        let step = self.seq.fetch_add(1, Ordering::AcqRel) + 1;
        let elapsed_ms = self.elapsed_ms();
        self.last_emit_ms.store(elapsed_ms, Ordering::Release);
        *lock_unpoison(&self.last_summary) = clipped.clone();

        let mut sent = false;
        if let Some(ref tok) = self.progress_token {
            let mut params = json!({
                "progressToken": tok,
                "progress": step,
                "message": clipped,
            });
            if let Some(t) = total {
                params["total"] = json!(t.max(step));
            }
            let frame = json!({
                "jsonrpc": "2.0",
                "method": "notifications/progress",
                "params": params,
            });
            if sink(&frame) {
                self.stats.record_progress_notification();
                sent = true;
            }
        }
        if self.state.should_emit_log(level) {
            let log_frame = json!({
                "jsonrpc": "2.0",
                "method": "notifications/message",
                "params": {
                    "level": level.as_str(),
                    "logger": "heav3ns-mcp",
                    "data": {
                        "tool": self.tool_name,
                        "step": step,
                        "elapsedMs": elapsed_ms,
                        "message": clipped,
                    }
                }
            });
            if sink(&log_frame) {
                self.stats.record_log_notification();
                sent = true;
            }
        }
        sent
    }

    /// Emits a structured `notifications/message` event gated by `logging/setLevel`.
    pub fn emit_log(&self, level: McpLogLevel, data: Value) -> bool {
        let Some(ref sink) = self.sink else {
            return false;
        };
        if !self.state.should_emit_log(level) {
            return false;
        }
        let safe_data = redact_json_secrets(&data);
        let frame = json!({
            "jsonrpc": "2.0",
            "method": "notifications/message",
            "params": {
                "level": level.as_str(),
                "logger": "heav3ns-mcp",
                "data": safe_data,
            }
        });
        if sink(&frame) {
            self.stats.record_log_notification();
            true
        } else {
            false
        }
    }

    /// Forwards an `EngineProgressEvent` from interactive bot chat directly to MCP progress notifications.
    pub fn emit_engine_progress(&self, bot_id: &str, ev: &EngineProgressEvent) {
        let now_elapsed = self.elapsed_ms();
        let prev = self.last_emit_ms.load(Ordering::Acquire);
        let (phase, activity) = format_engine_progress_activity(ev);
        let msg = format!("[{bot_id} · {phase}] {activity}");
        let is_same = *lock_unpoison(&self.last_summary) == msg;
        if is_same && now_elapsed.saturating_sub(prev) < 2_000 {
            return;
        }
        if now_elapsed.saturating_sub(prev) < MIN_PROGRESS_EMIT_GAP_MS && prev > 0 {
            return;
        }
        self.emit_progress(&msg, None, McpLogLevel::Info);
    }

    /// Spawns an RAII-cancelled periodic heartbeat for long-running synchronous tools
    /// (`heav3ns_bot_chat`, `heav3ns_doctor`, `heav3ns_flight_test`, `heav3ns_smoke`).
    pub fn spawn_heartbeat(
        &self,
        activity_label: &str,
        interval: Duration,
        cancel: CancellationToken,
    ) -> HeartbeatGuard {
        let label = activity_label.to_string();
        self.emit_progress(&format!("Started: {label}"), None, McpLogLevel::Info);
        if self.sink.is_none() {
            return HeartbeatGuard { stop: CancellationToken::new(), handle: None };
        }
        let stop = CancellationToken::new();
        let stop_c = stop.clone();
        let prog = self.clone();
        let tick_every = interval.max(Duration::from_millis(250));
        let handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = stop_c.cancelled() => break,
                    _ = cancel.cancelled() => break,
                    _ = tokio::time::sleep(tick_every) => {
                        let secs = prog.elapsed_ms() / 1_000;
                        let latest = lock_unpoison(&prog.last_summary).clone();
                        let msg = if latest.is_empty() || latest.starts_with("Started:") || latest.contains("still working") {
                            format!("{label} — still working ({secs}s elapsed)")
                        } else {
                            format!("{label} — active ({secs}s elapsed; last: {latest})")
                        };
                        if !prog.emit_progress(&msg, None, McpLogLevel::Info) {
                            break;
                        }
                    }
                }
            }
        });
        HeartbeatGuard { stop, handle: Some(handle) }
    }
}

/// RAII guard that deterministically terminates a tool heartbeat task when dropped.
pub struct HeartbeatGuard {
    stop: CancellationToken,
    handle: Option<JoinHandle<()>>,
}

impl Drop for HeartbeatGuard {
    fn drop(&mut self) {
        self.stop.cancel();
        if let Some(h) = self.handle.take() {
            h.abort();
        }
    }
}

/// Synthesizes deterministic, human-readable liveness state and a change-detection cursor
/// (`stateFingerprint`) across Governor live runs, Autopilot, Kanban, and Blackboard.
pub fn build_liveness_snapshot(
    ctx: &McpContext,
    mission_id: Option<&str>,
    job_id: Option<&str>,
) -> Value {
    let ov = lock_unpoison(&ctx.overlay_state).human_override_active;
    let gov = ctx.engine.bot_dispatcher().governor().snapshot();
    let ap = ctx.engine.autopilot().snapshot();
    let kb = ctx.engine.bot_dispatcher().kanban_snapshot(None, 0, 200, ov);
    let bb = ctx.engine.blackboard().snapshot();

    let mut active_workers: Vec<Value> = gov
        .get("activeRuns")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(jid) = job_id {
        active_workers.retain(|w| w.get("jobId").and_then(Value::as_str) == Some(jid));
    }

    let mut stalled_count = 0usize;
    let mut slow_count = 0usize;
    let mut thinking_count = 0usize;
    let mut min_idle_ms: Option<u64> = None;
    let mut total_progress_events = 0u64;
    let mut worker_summaries: Vec<String> = Vec::new();
    let mut worker_fp_parts: Vec<String> = Vec::new();
    for w in &active_workers {
        let idle = w.get("idleMs").and_then(Value::as_u64).unwrap_or(0);
        let elapsed = w.get("elapsedMs").and_then(Value::as_u64).unwrap_or(0);
        let events = w.get("progressEvents").and_then(Value::as_u64).unwrap_or(0);
        let ls = w.get("livenessState").and_then(Value::as_str).unwrap_or("active_progressing");
        let bot = w.get("botId").and_then(Value::as_str).unwrap_or("bot");
        let phase = w.get("lastPhase").and_then(Value::as_str).unwrap_or("working");
        let act = w.get("lastActivity").and_then(Value::as_str).unwrap_or("working");
        total_progress_events = total_progress_events.saturating_add(events);
        min_idle_ms = Some(min_idle_ms.map_or(idle, |cur| cur.min(idle)));
        match ls {
            "idle_stalled" => stalled_count += 1,
            "slow_warning" => slow_count += 1,
            "thinking_or_waiting_llm" => thinking_count += 1,
            _ => {}
        }
        worker_summaries.push(format!("{bot}[{phase}, {}s, idle {}s, {events}ev]: {act}", elapsed / 1000, idle / 1000));
        // Semantic-only fingerprint component (excludes ticking elapsed/idle seconds so
        // `returnOnChange` never wakes prematurely on clock jitter).
        worker_fp_parts.push(format!("{bot}|{ls}|{phase}|{events}|{act}"));
    }

    let (mut backlog, mut in_progress, mut review, mut done) = (0usize, 0usize, 0usize, 0usize);
    for c in &kb.cards {
        match c.column {
            BotKanbanColumn::Backlog => backlog += 1,
            BotKanbanColumn::InProgress => in_progress += 1,
            BotKanbanColumn::Review => review += 1,
            BotKanbanColumn::Done => done += 1,
        }
    }

    let effective_mission_id = mission_id.or_else(|| {
        job_id.and_then(|jid| kb.cards.iter().find(|c| c.id == jid).and_then(|c| c.mission_id.as_deref()))
    });
    let mission = effective_mission_id.and_then(|id| ap.missions.iter().find(|m| m.id == id));
    let scoped_to_target = effective_mission_id.is_some() || job_id.is_some();
    let (open_escalations, other_open_escalations) = if scoped_to_target {
        let mut own = 0usize;
        let mut other = 0usize;
        for e in ap.escalations.iter().filter(|e| e.resolved_at_ms.is_none()) {
            if effective_mission_id.is_some_and(|mid| e.mission_id == mid) {
                own += 1;
            } else {
                other += 1;
            }
        }
        (own, other)
    } else {
        (ap.escalations.iter().filter(|e| e.resolved_at_ms.is_none()).count(), 0usize)
    };

    let mission_stalled = mission.is_some_and(|m| {
        m.status == AutopilotMissionStatus::Running
            && m.active_job_ids.is_empty()
            && m.parked_jobs.is_empty()
            && (!m.failed_job_ids.is_empty()
                || m.arbiter_state.closing_status == crate::domain::types::arbiter_types::ArbiterVerdict::Blocked)
    });

    let target_card = job_id.and_then(|jid| kb.cards.iter().find(|c| c.id == jid));
    let target_job_info = target_card.map(|c| {
        let is_terminal = matches!(c.column, BotKanbanColumn::Done | BotKanbanColumn::Review);
        json!({
            "id": c.id,
            "botId": c.bot_id,
            "column": format!("{:?}", c.column).to_lowercase(),
            "queueState": format!("{:?}", c.queue_state).to_lowercase(),
            "isTerminal": is_terminal,
        })
    });
    let state = if open_escalations > 0 {
        "escalated"
    } else if let Some(tc) = target_card.filter(|c| matches!(c.column, BotKanbanColumn::Done | BotKanbanColumn::Review)) {
        if tc.column == BotKanbanColumn::Done { "completed" } else { "review" }
    } else if mission_stalled || (stalled_count > 0 && stalled_count == active_workers.len()) {
        "stalled"
    } else if let Some(m) = mission {
        match m.status {
            AutopilotMissionStatus::Completed => "completed",
            AutopilotMissionStatus::Aborted => "aborted",
            AutopilotMissionStatus::Paused => "paused",
            AutopilotMissionStatus::AwaitingUserGate => "awaiting_user_gate",
            AutopilotMissionStatus::Running => {
                if slow_count > 0 && active_workers.len() == slow_count + stalled_count {
                    "slow_warning"
                } else if !active_workers.is_empty() && thinking_count == active_workers.len() {
                    "thinking_or_waiting_llm"
                } else if !active_workers.is_empty() || in_progress > 0 || backlog > 0 {
                    "active_progressing"
                } else {
                    "idle"
                }
            }
        }
    } else if !active_workers.is_empty() {
        if slow_count > 0 && active_workers.len() == slow_count + stalled_count {
            "slow_warning"
        } else if thinking_count == active_workers.len() {
            "thinking_or_waiting_llm"
        } else {
            "active_progressing"
        }
    } else if in_progress > 0 || backlog > 0 {
        "queued_waiting_worker"
    } else {
        "idle"
    };

    let healthy = !matches!(state, "stalled" | "slow_warning" | "escalated");
    let activity_seq = gov.get("activitySequence").and_then(Value::as_u64).unwrap_or(0);
    let activity_log_seq = gov.get("activityLogSeq").and_then(Value::as_u64).unwrap_or(0);
    let m_status = mission.map(|m| format!("{:?}", m.status)).unwrap_or_else(|| "none".to_string());
    let m_counts = mission
        .map(|m| format!("{}:{}:{}:{}", m.active_job_ids.len(), m.completed_job_ids.len(), m.failed_job_ids.len(), m.parked_jobs.len()))
        .unwrap_or_else(|| "0:0:0:0".to_string());
    let mission_progress = mission.map(|m| {
        let completed = m.completed_job_ids.len();
        let active = m.active_job_ids.len();
        let failed = m.failed_job_ids.len();
        let parked = m.parked_jobs.len();
        let total = (completed + active + failed + parked).max(1);
        let percent = ((completed as u64).saturating_mul(100) / (total as u64)).min(100);
        json!({
            "completedJobs": completed,
            "activeJobs": active,
            "failedJobs": failed,
            "parkedJobs": parked,
            "totalJobs": total,
            "percent": percent,
        })
    });
    let fp_basis = format!(
        "{state}|{m_status}|{m_counts}|esc:{open_escalations}|kb:{backlog}:{in_progress}:{review}:{done}|bb:{}|seq:{activity_seq}|log:{activity_log_seq}|ev:{total_progress_events}|w:{}",
        bb.epoch,
        worker_fp_parts.iter().take(4).cloned().collect::<Vec<_>>().join(";")
    );
    let fingerprint = format!("fp-{:08x}", fnv1a_32(fp_basis.as_bytes()));

    let worker_line = if worker_summaries.is_empty() {
        format!("Kanban: {backlog} backlog, {in_progress} in_progress, {review} review, {done} done")
    } else {
        format!(
            "{} | Kanban: {backlog} backlog, {in_progress} in_progress, {review} review, {done} done",
            worker_summaries.iter().take(3).cloned().collect::<Vec<_>>().join(" ; ")
        )
    };
    let other_esc_note = if other_open_escalations > 0 {
        format!(" (+{other_open_escalations} other mission escalation(s))")
    } else {
        String::new()
    };
    let summary = format!(
        "[{state}] {} active worker(s), BB epoch {}, open escalations {}{other_esc_note} — {worker_line}",
        active_workers.len(),
        bb.epoch,
        open_escalations
    );
    let progress_tag = mission_progress
        .as_ref()
        .map(|mp| format!(" {}/{} jobs ({}%)", mp["completedJobs"], mp["totalJobs"], mp["percent"]))
        .unwrap_or_default();
    let idle_tag = min_idle_ms.map(|ms| format!(" · last event {}s ago", ms / 1000)).unwrap_or_default();
    let lead_worker = worker_summaries.first().cloned().unwrap_or_else(|| {
        format!("Kanban {in_progress} active / {done} done / {backlog} queued")
    });
    let status_banner = format!(
        "[{}{progress_tag}{idle_tag}] {lead_worker}",
        state.to_ascii_uppercase()
    );

    let mut recent_milestones: Vec<String> = Vec::new();
    for rec in ctx.engine.bot_dispatcher().governor().activity_log_since(0, 8) {
        let entry = format!("#{} {} [{}]: {}", rec.seq, rec.bot_id, rec.phase, rec.activity);
        if !recent_milestones.contains(&entry) {
            recent_milestones.push(entry);
        }
    }
    for w in &active_workers {
        let bot = w.get("botId").and_then(Value::as_str).unwrap_or("bot");
        if let Some(arr) = w.get("recentActivities").and_then(Value::as_array) {
            for item in arr.iter().rev().take(6).rev() {
                if let Some(s) = item.as_str() {
                    let entry = format!("{bot}: {s}");
                    if !recent_milestones.contains(&entry) {
                        recent_milestones.push(entry);
                    }
                }
            }
        }
    }
    for c in bb.contracts.iter().rev().take(3).rev() {
        let entry = format!("blackboard[{}]: {}", c.category, c.title);
        if !recent_milestones.contains(&entry) {
            recent_milestones.push(entry);
        }
    }
    if recent_milestones.len() > 12 {
        let drain_n = recent_milestones.len() - 12;
        recent_milestones.drain(0..drain_n);
    }

    let alerts = crate::core::session_settlement_bridge::compute_orchestration_alerts(
        &ctx.engine,
        ov,
        active_workers.len(),
        slow_count,
        stalled_count,
        backlog,
        in_progress,
    );
    let healthy = healthy && !alerts.iter().any(|a| matches!(a.get("severity").and_then(Value::as_str), Some("critical" | "warning")));

    json!({
        "statusBanner": status_banner,
        "state": state,
        "healthy": healthy,
        "alertCount": alerts.len(),
        "alerts": alerts,
        "summary": summary,
        "stateFingerprint": fingerprint,
        "missionProgress": mission_progress,
        "targetJob": target_job_info,
        "activeWorkerCount": active_workers.len(),
        "stalledWorkerCount": stalled_count,
        "slowWorkerCount": slow_count,
        "lastActivityAgeMs": min_idle_ms,
        "totalProgressEvents": total_progress_events,
        "activitySequence": activity_seq,
        "activityLogSeq": activity_log_seq,
        "blackboardEpoch": bb.epoch,
        "openEscalations": open_escalations,
        "otherOpenEscalations": other_open_escalations,
        "kanbanCounts": { "backlog": backlog, "inProgress": in_progress, "review": review, "done": done },
        "recentMilestones": recent_milestones,
        "activeWorkers": active_workers,
    })
}

/// Event-driven, delta-aware, progress-streaming implementation of `heav3ns_wait_for_bots`.
/// Wakes sub-millisecond on Governor progress events / job settlements and emits deterministic
/// MCP `notifications/progress` + `notifications/message` updates so users never face silent waits.
pub async fn run_wait_for_bots(
    ctx: &McpContext,
    args: &Value,
    cancel: &CancellationToken,
    progress: &McpCallProgress,
) -> (Value, bool) {
    let str_opt = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let mid = str_opt("missionId");
    let jid = str_opt("jobId");
    let since_fp = str_opt("sinceFingerprint");
    let since_activity_seq = args.get("sinceActivitySeq").and_then(Value::as_u64);
    let compact = args.get("compact").and_then(Value::as_bool).unwrap_or(false);
    let return_on_change = args.get("returnOnChange").and_then(Value::as_bool).unwrap_or(false);
    let timeout_secs = args.get("timeoutSeconds").and_then(Value::as_u64).unwrap_or(30).clamp(1, 110);
    let poll_ms = args.get("pollIntervalMs").and_then(Value::as_u64).unwrap_or(500).clamp(100, 5_000);
    let heartbeat_secs = args.get("heartbeatSeconds").and_then(Value::as_u64).unwrap_or(DEFAULT_MCP_HEARTBEAT_SECS).clamp(1, 30);
    let coalesce_ms = args.get("coalesceMs").and_then(Value::as_u64).unwrap_or(DEFAULT_MCP_COALESCE_MS).clamp(0, 10_000);

    let ap = ctx.engine.autopilot();
    let dispatcher = ctx.engine.bot_dispatcher();
    let gov_notify = dispatcher.governor().activity_notify();
    let entry_activity_seq = since_activity_seq.unwrap_or_else(|| dispatcher.governor().latest_activity_log_seq());

    let start = tokio::time::Instant::now();
    let deadline = start + Duration::from_secs(timeout_secs);
    let hb_interval = Duration::from_secs(heartbeat_secs);
    let mut next_hb = start; // Emit immediate initial liveness frame on first active poll.
    let mut last_emit_at: Option<tokio::time::Instant> = None;
    let mut last_notified_fp = String::new();
    let mut baseline_fp = since_fp.clone();
    let mut coalesce_deadline: Option<tokio::time::Instant> = None;
    let mut first_poll = true;
    let mut heartbeat_count = 0u64;
    let mut timed_out = false;

    loop {
        let pre_seq = dispatcher.governor().activity_sequence();
        let ov = lock_unpoison(&ctx.overlay_state).human_override_active;
        let ap_snap = ap.snapshot();
        let kb_snap = dispatcher.kanban_snapshot(None, 0, 100, ov);
        let mission = mid.as_deref().and_then(|id| ap_snap.missions.iter().find(|m| m.id == id));
        let job_card = jid.as_deref().and_then(|id| kb_snap.cards.iter().find(|c| c.id == id));

        if (mid.is_some() && mission.is_none()) || (jid.is_some() && job_card.is_none()) {
            return (json!({
                "verdict": "not_found",
                "timedOut": false,
                "elapsedMs": start.elapsed().as_millis() as u64,
                "heartbeatCount": heartbeat_count,
                "error": format!("NOT_FOUND: missionId={mid:?} jobId={jid:?} does not exist"),
                "nextStep": "Call heav3ns_autopilot_status or heav3ns_kanban_snapshot to check active IDs."
            }), true);
        }

        let liveness = build_liveness_snapshot(ctx, mid.as_deref(), jid.as_deref());
        let cur_fp = liveness.get("stateFingerprint").and_then(Value::as_str).unwrap_or("").to_string();
        let summary = liveness.get("summary").and_then(Value::as_str).unwrap_or("Monitoring bots");
        if baseline_fp.is_none() {
            baseline_fp = Some(cur_fp.clone());
        }

        let mission_done = mission.is_some_and(|m| matches!(
            m.status,
            AutopilotMissionStatus::Completed | AutopilotMissionStatus::Aborted | AutopilotMissionStatus::AwaitingUserGate | AutopilotMissionStatus::Paused
        ));
        let mission_escalated = mid.as_deref().is_some_and(|id| {
            ap_snap.escalations.iter().any(|e| e.mission_id == id && e.resolved_at_ms.is_none())
        });
        let mission_stalled = mission.is_some_and(|m| {
            m.status == AutopilotMissionStatus::Running
                && m.active_job_ids.is_empty()
                && m.parked_jobs.is_empty()
                && (!m.failed_job_ids.is_empty()
                    || m.arbiter_state.closing_status == crate::domain::types::arbiter_types::ArbiterVerdict::Blocked)
        });
        let job_done = job_card.is_some_and(|c| matches!(c.column, BotKanbanColumn::Done | BotKanbanColumn::Review));
        let all_idle = mid.is_none()
            && jid.is_none()
            && kb_snap.cards.iter().all(|c| c.column != BotKanbanColumn::InProgress && c.column != BotKanbanColumn::Backlog);
        let now_check = tokio::time::Instant::now();
        let next_activity_seq = dispatcher.governor().latest_activity_log_seq();
        let fp_delta = baseline_fp.as_deref().is_some_and(|b| !b.is_empty() && b != cur_fp);
        let seq_delta = since_activity_seq.is_some_and(|s| next_activity_seq > s);
        let raw_delta = return_on_change && (fp_delta || seq_delta);
        let delta_changed = if !raw_delta {
            false
        } else if first_poll || coalesce_ms == 0 {
            true
        } else {
            let cd = *coalesce_deadline.get_or_insert(now_check + Duration::from_millis(coalesce_ms));
            now_check >= cd || now_check >= deadline
        };
        first_poll = false;

        if mission_done || mission_escalated || mission_stalled || job_done || delta_changed || timed_out || all_idle {
            if delta_changed {
                ctx.transport_stats.record_wait_delta_wakeup();
            }
            let (verdict, next_step) = if mission_escalated {
                ("escalated", "Review open escalations and call heav3ns_autopilot_control(action='resolve_escalation').")
            } else if mission_stalled {
                ("stalled_failed", "Mission has no active or parked jobs and recorded failure(s)/blocked gate; inspect failedJobIds, run `heav3ns-micro config sweep-keys` / check heav3ns_models.keyHealth, and fix root cause.")
            } else if mission_done {
                match mission.map(|m| m.status) {
                    Some(AutopilotMissionStatus::Completed) => ("completed", "Mission finished; inspect summary/blackboard/receipts."),
                    Some(AutopilotMissionStatus::AwaitingUserGate) => ("awaiting_user_gate", "Verify gate and call heav3ns_autopilot_control(action='verify_phase_gate')."),
                    Some(AutopilotMissionStatus::Paused) => ("paused", "Call heav3ns_autopilot_control(action='resume') to continue."),
                    _ => ("aborted", "Mission was aborted."),
                }
            } else if job_done {
                match job_card.map(|c| c.column) {
                    Some(BotKanbanColumn::Done) => ("job_done", "Job completed; inspect job summary or heav3ns_bot_thread(lane='jobs')."),
                    _ => ("job_review", "Job requires review; inspect lastError/summary before moving."),
                }
            } else if delta_changed {
                ("progress_update", "Observable bot progress recorded! Relay statusBanner / activityDelta to the user, then call heav3ns_wait_for_bots(returnOnChange=true, sinceFingerprint='<stateFingerprint>', sinceActivitySeq=<nextActivitySeq>, compact=true) to continue.")
            } else if timed_out {
                ("timed_out", "Bots are still actively working (see statusBanner & liveness). Relay statusBanner to the user and call heav3ns_wait_for_bots(returnOnChange=true, sinceFingerprint='<stateFingerprint>', sinceActivitySeq=<nextActivitySeq>, compact=true) instead of bypassing the bots.")
            } else {
                ("idle", "No active or queued jobs remain.")
            };

            let status_banner = liveness.get("statusBanner").and_then(Value::as_str).unwrap_or(summary);
            let final_level = if matches!(verdict, "escalated" | "stalled_failed") { McpLogLevel::Warning } else { McpLogLevel::Info };
            let _ = progress.emit_progress(&format!("[verdict={verdict} · {}s] {status_banner}", start.elapsed().as_secs()), Some(timeout_secs), final_level);

            let (activity_delta, dropped_delta_count) = dispatcher.governor().activity_log_since_with_meta(entry_activity_seq, 32);
            let is_intermediate = matches!(verdict, "progress_update" | "timed_out");
            let mut out = json!({
                "statusBanner": status_banner,
                "verdict": verdict,
                "timedOut": timed_out,
                "changed": delta_changed,
                "stateFingerprint": cur_fp,
                "activityLogSeq": next_activity_seq,
                "nextActivitySeq": next_activity_seq,
                "elapsedMs": start.elapsed().as_millis() as u64,
                "heartbeatCount": heartbeat_count,
                "activityDelta": activity_delta,
                "droppedDeltaCount": dropped_delta_count,
                "hasMoreDelta": dropped_delta_count > 0,
                "liveness": liveness,
                "deltaSummary": summary,
                "nextStep": next_step,
            });
            if !compact || !is_intermediate {
                out["mission"] = serde_json::to_value(mission).unwrap_or(Value::Null);
                out["job"] = serde_json::to_value(job_card).unwrap_or(Value::Null);
                out["escalations"] = serde_json::to_value(&ap_snap.escalations).unwrap_or_else(|_| json!([]));
                out["kanban"] = serde_json::to_value(&kb_snap).unwrap_or_else(|_| json!({}));
                out["blackboard"] = serde_json::to_value(ctx.engine.blackboard().snapshot()).unwrap_or_else(|_| json!({}));
            }
            return (out, false);
        }

        let now = tokio::time::Instant::now();
        if now >= deadline {
            timed_out = true;
            continue;
        }
        // Post-watchdog stall recovery: if backlog jobs sit ready with 0 active workers for >= 5s,
        // reconcile orphaned locks/runaways and broadcast a wakeup to the autonomous worker loop.
        let active_workers_now = liveness.get("activeWorkerCount").and_then(Value::as_u64).unwrap_or(0);
        let backlog_now = liveness.pointer("/kanbanCounts/backlog").and_then(Value::as_u64).unwrap_or(0);
        if active_workers_now == 0 && backlog_now > 0 && now >= next_hb {
            let _ = crate::core::orchestration_cohesion::reconcile_orchestration_state(&ctx.engine);
            ctx.worker_wake.notify_waiters();
        }
        let fp_changed = cur_fp != last_notified_fp;
        let can_emit_change = last_emit_at.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(MIN_PROGRESS_EMIT_GAP_MS));
        if (fp_changed && can_emit_change) || now >= next_hb {
            let level = if liveness.get("healthy").and_then(Value::as_bool) == Some(false) {
                McpLogLevel::Warning
            } else {
                McpLogLevel::Info
            };
            let msg = format!("({}s/{timeout_secs}s) {summary}", start.elapsed().as_secs());
            if progress.emit_progress(&msg, Some(timeout_secs), level) {
                heartbeat_count = heartbeat_count.saturating_add(1);
            }
            last_emit_at = Some(now);
            last_notified_fp = cur_fp;
            next_hb = now + hb_interval;
        }

        // Prevent lost wakeups if an activity event landed while snapshotting.
        if dispatcher.governor().activity_sequence() != pre_seq {
            continue;
        }

        let to_deadline = deadline.saturating_duration_since(now);
        let to_hb = next_hb.saturating_duration_since(now);
        let to_coalesce = coalesce_deadline.map_or(to_deadline, |cd| cd.saturating_duration_since(now));
        let sleep_for = Duration::from_millis(poll_ms)
            .min(to_deadline)
            .min(to_hb)
            .min(to_coalesce)
            .max(Duration::from_millis(25));

        tokio::select! {
            biased;
            _ = cancel.cancelled() => return (json!({ "error": "CANCELLED: wait_for_bots cancelled by client" }), true),
            _ = gov_notify.notified() => {}
            _ = ctx.worker_wake.notified() => {}
            _ = tokio::time::sleep(sleep_for) => {}
        }
    }
}

/// Spawns a debounced push-notification watcher that emits MCP `notifications/resources/updated`
/// whenever subscribed live resources (`heav3ns://activity`, `heav3ns://kanban`, `heav3ns://blackboard`,
/// `heav3ns://status`, `heav3ns://telemetry`) change due to bot progress or Blackboard updates.
pub fn spawn_resource_subscription_watcher(
    ctx: Arc<McpContext>,
    state: Arc<McpServerState>,
    sink: McpNotificationSink,
    shutdown: CancellationToken,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let gov_notify = ctx.engine.bot_dispatcher().governor().activity_notify();
        let mut last_act_seq = ctx.engine.bot_dispatcher().governor().activity_sequence();
        let mut last_bb_epoch = ctx.engine.blackboard().current_epoch();
        let mut last_push = tokio::time::Instant::now() - Duration::from_secs(5);

        loop {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => break,
                _ = gov_notify.notified() => {}
                _ = ctx.worker_wake.notified() => {}
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            }
            if shutdown.is_cancelled() || ctx.transport_stats.is_broken() {
                break;
            }
            if state.subscriptions.is_empty() {
                last_act_seq = ctx.engine.bot_dispatcher().governor().activity_sequence();
                last_bb_epoch = ctx.engine.blackboard().current_epoch();
                continue;
            }
            let cur_act = ctx.engine.bot_dispatcher().governor().activity_sequence();
            let cur_bb = ctx.engine.blackboard().current_epoch();
            let act_changed = cur_act != last_act_seq;
            let bb_changed = cur_bb != last_bb_epoch;
            if !act_changed && !bb_changed {
                continue;
            }
            if last_push.elapsed() < Duration::from_millis(500) {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            last_act_seq = cur_act;
            last_bb_epoch = cur_bb;
            last_push = tokio::time::Instant::now();

            for uri in state.subscriptions.snapshot() {
                let should_push = match uri.as_str() {
                    "heav3ns://activity" | "heav3ns://status" | "heav3ns://kanban" => act_changed || bb_changed,
                    "heav3ns://blackboard" => bb_changed,
                    "heav3ns://telemetry" => act_changed || bb_changed,
                    _ => false,
                };
                if should_push {
                    let frame = json!({
                        "jsonrpc": "2.0",
                        "method": "notifications/resources/updated",
                        "params": { "uri": uri }
                    });
                    if sink(&frame) {
                        ctx.transport_stats.record_resource_update();
                    } else {
                        return;
                    }
                }
            }
        }
    })
}
