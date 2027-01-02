// [LAYER: CORE]
//! Cross-Session Knowledge Reconciliation, Settlement & Finality Bridge, Unified CUA Context,
//! and Live Stall/Deadlock/Contention/Saturation Alerting for MCP & Multi-Bot Orchestration.

use crate::core::engine::AgentEngine;
use crate::domain::interfaces::IJobQueue;
use crate::domain::types::bot_types::BotJobPayload;
use crate::domain::types::context_bridge_ledger_types::KnowledgeStatus;
use crate::domain::types::context_bridge_types::{artifacts_overlap, normalize_artifact_key, BridgeWorkStatus, ContextScope};
use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::queue_ops_types::QueueJobQuery;
use crate::domain::types::queue_types::QueueJobState;
use crate::plumbing::hash_and_math::now_ms;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Finds an already-live (`Waiting`/`Active`/`Delayed`) OR already-settled (`Completed`)
/// duplicate job in the same mission so multiple bots/sessions never execute duplicate or
/// triple work for the same `(mission_id, bot_id, fingerprint | owned_files)` scope.
/// Explicit remediation, closeout, or routine jobs are never suppressed by prior completions.
pub fn find_settled_or_live_duplicate(
    queue: &dyn IJobQueue,
    queue_name: &str,
    payload: &BotJobPayload,
    fp: &str,
) -> Option<QueueJobRecord> {
    // When scoped to a mission, scan across ALL mission queues so sibling bots (e.g., code-architect
    // vs looping-engineer) cannot be double-dispatched onto overlapping owned_files or identical work.
    let query_queue = if payload.mission_id.is_some() {
        None
    } else {
        Some(queue_name.to_string())
    };
    let jobs = queue
        .list_job_records(&QueueJobQuery {
            queue_name: query_queue,
            states: Some(vec![
                QueueJobState::Waiting,
                QueueJobState::Delayed,
                QueueJobState::Active,
                QueueJobState::Completed,
            ]),
            limit: Some(160),
            offset: Some(0),
            before_id: None,
        })
        .unwrap_or_default();
    let is_remediation = payload.title.to_ascii_lowercase().contains("remediation")
        || payload.title.to_ascii_lowercase().contains("resume");
    let is_review_bot = payload.is_arbiter_gate
        || payload.is_ceo_closeout
        || payload.bot_id.eq_ignore_ascii_case("arbiter")
        || payload.bot_id.eq_ignore_ascii_case("editorial-director")
        || payload.bot_id.eq_ignore_ascii_case("game-director");
    let mut norm_files: Vec<String> = payload
        .owned_files
        .iter()
        .map(|f| normalize_artifact_key(f))
        .filter(|f| !f.is_empty())
        .collect();
    norm_files.sort();
    norm_files.dedup();

    for job in jobs {
        let is_live = matches!(
            job.state,
            QueueJobState::Waiting | QueueJobState::Active | QueueJobState::Delayed
        );
        let is_settled = job.state == QueueJobState::Completed;
        if !is_live && (!is_settled || is_remediation || payload.is_ceo_closeout) {
            continue;
        }
        let Ok(existing) = serde_json::from_value::<BotJobPayload>(job.data.clone()) else {
            continue;
        };
        if existing.mission_id != payload.mission_id {
            continue;
        }
        let same_bot = existing.bot_id == payload.bot_id;
        if same_bot && existing.coalesce_fingerprint.as_deref() == Some(fp) {
            return Some(job);
        }
        if payload.mission_id.is_some() && !norm_files.is_empty() && !existing.owned_files.is_empty() {
            let mut ex_files: Vec<String> = existing
                .owned_files
                .iter()
                .map(|f| normalize_artifact_key(f))
                .filter(|f| !f.is_empty())
                .collect();
            ex_files.sort();
            ex_files.dedup();
            if same_bot && ex_files == norm_files && existing.title.eq_ignore_ascii_case(&payload.title) {
                return Some(job);
            }
            // Cross-bot anti-duplicate/triple-work fence: prevent two non-review specialists in the
            // same mission from executing overlapping owned_files simultaneously or redundantly.
            let ex_is_review = existing.is_arbiter_gate
                || existing.is_ceo_closeout
                || existing.bot_id.eq_ignore_ascii_case("arbiter")
                || existing.bot_id.eq_ignore_ascii_case("editorial-director")
                || existing.bot_id.eq_ignore_ascii_case("game-director");
            if !same_bot && !is_review_bot && !ex_is_review && !is_remediation && artifacts_overlap(&norm_files, &ex_files) {
                return Some(job);
            }
        }
    }
    None
}

/// Builds a bounded (`<= 560` chars) `ContextScope`-isolated cross-session knowledge settlement &
/// peer-awareness digest injected into forked bot engines so every session starts with verified
/// finality ground truth without leaking across DirectPrivate chats or sibling projects.
pub fn build_session_settlement_digest(engine: &AgentEngine, bot_id: &str) -> Option<String> {
    let now = now_ms();
    let mut parts: Vec<String> = Vec::new();

    match engine.context_scope() {
        ContextScope::DirectPrivate { .. } => {
            // Strict privacy boundary: zero mission, blackboard, or peer-lock leakage into Direct Chat.
            return None;
        }
        ContextScope::ProjectScoped { project_id, .. } => {
            let snap = engine.project_bridge().snapshot_for_project(project_id);
            let done: Vec<String> = snap
                .work_records
                .iter()
                .rev()
                .filter(|r| r.status == BridgeWorkStatus::Completed && r.finality.blocks_duplicate_work())
                .take(4)
                .map(|r| format!("{}:{}", r.owner_bot_id, r.title.chars().take(32).collect::<String>()))
                .collect();
            if !done.is_empty() {
                parts.push(format!("Settled(do-not-duplicate): {}", done.join("; ")));
            }
            let canon: Vec<String> = snap
                .knowledge_entries
                .iter()
                .rev()
                .filter(|e| e.status == KnowledgeStatus::Active && !e.fact_key.starts_with("artifact:") && e.fact_key != "scope:brief")
                .take(4)
                .map(|e| format!("{}={}", e.fact_key, e.value.chars().take(48).collect::<String>()))
                .collect();
            if !canon.is_empty() {
                parts.push(format!("Reconciled facts: {}", canon.join("; ")));
            }
            if let Some(ref seal) = snap.finality_seal_hash {
                parts.push(format!("Seal:{}", &seal[..seal.len().min(12)]));
            }
            if parts.is_empty() {
                return None;
            }
            let body = format!("[PROJECT SETTLEMENT: project={project_id} ep={}] {}", snap.epoch, parts.join(" | "));
            let bounded: String = body.chars().take(420).collect();
            return Some(heav3ns_shield::wrap_with_epistemic_fence(
                &format!("project_settlement:{project_id}"),
                heav3ns_shield::EpistemicProvenanceTier::ReportedInPriorWork,
                &["workspace_disk_truth".to_string()],
                &bounded,
            ));
        }
        ContextScope::WorkspaceGlobal => {}
    }

    if let Some(mid) = engine.autopilot().snapshot().active_mission_id {
        let all_jobs = engine
            .job_queue()
            .list_job_records(&QueueJobQuery {
                queue_name: None,
                states: Some(vec![QueueJobState::Completed]),
                limit: Some(64),
                offset: Some(0),
                before_id: None,
            })
            .unwrap_or_default();
        let mut settled_titles: Vec<String> = Vec::new();
        let mut settled_files: BTreeSet<String> = BTreeSet::new();
        for j in &all_jobs {
            if j.state != QueueJobState::Completed {
                continue;
            }
            if let Ok(p) = serde_json::from_value::<BotJobPayload>(j.data.clone()) {
                if p.mission_id.as_deref() == Some(mid.as_str()) {
                    if settled_titles.len() < 4 {
                        settled_titles.push(format!("{}:{}", p.bot_id, p.title.chars().take(36).collect::<String>()));
                    }
                    for f in p.owned_files {
                        if settled_files.len() < 6 {
                            settled_files.insert(f);
                        }
                    }
                }
            }
        }
        if !settled_titles.is_empty() {
            parts.push(format!("Settled(do-not-duplicate): {}", settled_titles.join("; ")));
        }
        if !settled_files.is_empty() {
            let files: Vec<String> = settled_files.into_iter().collect();
            parts.push(format!("Finalized files: {}", files.join(", ")));
        }
    }

    let peer_locks: Vec<String> = engine
        .job_queue()
        .list_locks()
        .into_iter()
        .filter(|l| {
            let norm_owner = l.owner.strip_prefix("bot:").unwrap_or(&l.owner);
            l.expires_at_ms > now
                && norm_owner != bot_id
                && (l.resource.starts_with("file:")
                    || l.resource.starts_with("file#")
                    || l.resource == "docs:sync"
                    || l.resource == "computer:gui")
        })
        .take(4)
        .map(|l| format!("{}({})", l.resource, l.owner))
        .collect();
    if !peer_locks.is_empty() {
        parts.push(format!("Peer locks: {}", peer_locks.join(", ")));
    }

    let bb = engine.blackboard().snapshot();
    let open_blockers: Vec<String> = bb
        .contracts
        .iter()
        .rev()
        .filter(|c| !c.resolved && c.category.eq_ignore_ascii_case("blocker"))
        .take(2)
        .map(|c| format!("{}[{}]", c.title, c.id))
        .collect();
    if !open_blockers.is_empty() {
        parts.push(format!("Open blockers: {}", open_blockers.join("; ")));
    }

    let is_gui_bot = engine
        .bot_roster()
        .get_bot(bot_id)
        .is_some_and(|b| b.allow_gui_control);
    if is_gui_bot {
        let cua = build_unified_cua_context_snapshot(engine, false);
        let eff = cua
            .pointer("/browserBridge/effectiveMode")
            .and_then(Value::as_str)
            .unwrap_or("disconnected");
        let desk = cua
            .get("desktopBridgeConnected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        parts.push(format!("CUA(desktop={desk}, browser={eff})"));
    }

    if parts.is_empty() {
        return None;
    }
    let body = format!("[SESSION SETTLEMENT & LIVE AWARENESS] {}", parts.join(" | "));
    let bounded: String = body.chars().take(420).collect();
    Some(heav3ns_shield::wrap_with_epistemic_fence(
        "session_settlement_awareness",
        heav3ns_shield::EpistemicProvenanceTier::ReportedInPriorWork,
        &["workspace_disk_truth".to_string()],
        &bounded,
    ))
}

/// Unified Computer Use context snapshot connecting desktop driver, Chrome CDP / Tier-2 fallback,
/// live `computer:gui` lock state, and human override status into one consistent contract.
pub fn build_unified_cua_context_snapshot(
    engine: &AgentEngine,
    human_override_active: bool,
) -> Value {
    let now = now_ms();
    let desktop_connected = engine.desktop_bridge().is_some_and(|b| b.is_connected());
    let browser_connected = engine.browser_bridge().is_some_and(|b| b.is_connected());
    let browser_probe = engine.browser_bridge().map(|b| b.probe_status());
    let gui_lock = engine
        .job_queue()
        .list_locks()
        .into_iter()
        .find(|l| l.resource == "computer:gui")
        .map(|l| {
            json!({
                "owner": l.owner,
                "expiresInMs": l.expires_at_ms.saturating_sub(now),
                "expired": l.expires_at_ms <= now,
            })
        });
    json!({
        "desktopBridgeConnected": desktop_connected,
        "browserBridgeConnected": browser_connected,
        "browserBridge": browser_probe,
        "guiLock": gui_lock,
        "humanOverrideActive": human_override_active,
        "readyForGuiAutomation": (desktop_connected || browser_connected) && !human_override_active,
    })
}

/// Computes deterministic, actionable MCP orchestration alerts for stalls, deadlocks,
/// lock contention, worker/queue saturation, and degraded CUA bridges — eliminating silent failures.
pub fn compute_orchestration_alerts(
    engine: &AgentEngine,
    human_override_active: bool,
    active_worker_count: usize,
    slow_count: usize,
    stalled_count: usize,
    backlog: usize,
    in_progress: usize,
) -> Vec<Value> {
    let now = now_ms();
    let mut alerts = Vec::new();

    if stalled_count > 0 {
        alerts.push(json!({
            "code": "STALL_CRITICAL",
            "severity": "critical",
            "message": format!("{stalled_count} active worker(s) exceeded stall threshold"),
            "remediation": "Run heav3ns_orchestration_reconcile to reclaim hung runs/locks or inspect bot thread."
        }));
    } else if slow_count > 0 {
        alerts.push(json!({
            "code": "STALL_WARNING",
            "severity": "warning",
            "message": format!("{slow_count} active worker(s) showing elevated idle latency"),
            "remediation": "Monitor progress heartbeats; watchdog will auto-reclaim if stall threshold is reached."
        }));
    }

    if active_worker_count == 0 && backlog > 0 {
        const UNCLAIMED_BACKLOG_GRACE_MS: u64 = 5_000;
        let tripped: Vec<String> = engine
            .bot_dispatcher()
            .governor()
            .tripped_bots()
            .into_iter()
            .collect();
        let frozen = engine.tools.titan_firewall.snapshot().frozen_bots;
        let cause = if human_override_active {
            "human_gui_override"
        } else if !tripped.is_empty() {
            "bot_circuit_breaker_open"
        } else if !frozen.is_empty() {
            "titan_firewall_frozen"
        } else {
            "unclaimed_backlog"
        };
        let freshly_enqueued_only = cause == "unclaimed_backlog" && {
            let queued = engine
                .job_queue()
                .list_job_records(&QueueJobQuery {
                    queue_name: None,
                    states: Some(vec![QueueJobState::Waiting, QueueJobState::Delayed]),
                    limit: Some(64),
                    offset: Some(0),
                    before_id: None,
                })
                .unwrap_or_default();
            !queued.is_empty()
                && queued.iter().all(|j| {
                    let ready_at = j.available_at_ms.max(j.created_at_ms);
                    now.saturating_sub(ready_at) < UNCLAIMED_BACKLOG_GRACE_MS
                })
        };
        if !freshly_enqueued_only {
            alerts.push(json!({
                "code": "DEADLOCK_ORPHANED_BACKLOG",
                "severity": "warning",
                "cause": cause,
                "backlog": backlog,
                "trippedBots": tripped,
                "frozenBots": frozen,
                "humanOverrideActive": human_override_active,
                "message": format!("{backlog} job(s) queued in backlog with 0 active workers (cause={cause})"),
                "remediation": "Reconcile orchestration or wait for elastic half-open breaker cooldown; resume GUI override if active."
            }));
        }
    }

    let locks = engine.job_queue().list_locks();
    let expired_locks: Vec<String> = locks
        .iter()
        .filter(|l| l.expires_at_ms <= now)
        .map(|l| format!("{}({})", l.resource, l.owner))
        .collect();
    if !expired_locks.is_empty() {
        alerts.push(json!({
            "code": "LOCK_CONTENTION",
            "severity": "warning",
            "expiredLocks": expired_locks,
            "message": "Expired resource lock(s) detected; may contend with queued peer jobs",
            "remediation": "Run heav3ns_orchestration_reconcile to force-release expired locks."
        }));
    }

    let cap = engine.bot_dispatcher().headless_concurrency().current_limit();
    if active_worker_count >= cap && backlog >= 4 {
        alerts.push(json!({
            "code": "QUEUE_SATURATION",
            "severity": "info",
            "activeWorkers": active_worker_count,
            "concurrencyLimit": cap,
            "backlog": backlog,
            "inProgress": in_progress,
            "message": format!("Worker pool saturated ({active_worker_count}/{cap}) with {backlog} queued job(s)"),
            "remediation": "Backpressure active; jobs will drain automatically as active lanes settle."
        }));
    }

    alerts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::engine::AgentEngine;
    use crate::domain::interfaces::bots::IBotJobDispatcher;
    use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
    use crate::domain::types::runtime::AgentConfig;

    fn test_engine(dir: &std::path::Path) -> AgentEngine {
        crate::ensure_core_runtime();
        let provider = core_runtime().create_scripted_provider(vec![ScriptedStepSpec::Text("ok".into())]);
        AgentEngine::new(dir.to_path_buf(), AgentConfig::default(), provider)
    }

    #[test]
    fn settled_duplicate_bridge_prevents_duplicate_completed_mission_work() {
        let dir = std::env::temp_dir().join(format!("heav3ns_settlement_dedup_{}", now_ms()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let engine = test_engine(&dir);
        let mut payload = BotJobPayload {
            bot_id: "code-architect".to_string(),
            title: "Build KDP script".to_string(),
            prompt: "Write src/build_kdp.py".to_string(),
            mission_id: Some("mission-dedup-1".to_string()),
            owned_files: vec!["src/build_kdp.py".to_string()],
            ..Default::default()
        };
        let first = engine.bot_dispatcher().enqueue_bot_job(payload.clone(), 0, 0, 2, None).unwrap();
        let claimed = engine.job_queue().claim_ready("bot.code-architect.headless", "w1", 1, 60_000).unwrap();
        assert_eq!(claimed.len(), 1);
        engine.job_queue().complete_claim(&claimed[0].job.id, &claimed[0].token, Some(json!({"ok": true}))).unwrap();

        let second = engine.bot_dispatcher().enqueue_bot_job(payload.clone(), 0, 0, 2, None).unwrap();
        assert_eq!(second.id, first.id, "duplicate enqueue of already-settled mission job must coalesce");

        payload.title = "PM Arbiter Remediation #1".to_string();
        let rem = engine.bot_dispatcher().enqueue_bot_job(payload, 0, 0, 2, None).unwrap();
        assert_ne!(rem.id, first.id, "explicit remediation job must be allowed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn orchestration_alerts_surface_deadlock_and_stall_conditions_and_unified_cua_context() {
        let dir = std::env::temp_dir().join(format!("heav3ns_alerts_cua_{}", now_ms()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let engine = test_engine(&dir);

        let alerts = compute_orchestration_alerts(&engine, false, 0, 0, 0, 2, 0);
        assert!(alerts.iter().any(|a| a["code"] == "DEADLOCK_ORPHANED_BACKLOG"));
        let stall_alerts = compute_orchestration_alerts(&engine, false, 1, 0, 1, 0, 1);
        assert!(stall_alerts.iter().any(|a| a["code"] == "STALL_CRITICAL"));

        let cua = build_unified_cua_context_snapshot(&engine, false);
        assert!(cua.get("readyForGuiAutomation").and_then(Value::as_bool).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
