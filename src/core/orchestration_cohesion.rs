// [LAYER: CORE]
//! Unified Multi-Agent Orchestration Cohesion & Self-Healing Reconciler (`G145`–`G152`):
//! - Bridges Kanban (`BotJobDispatcher` / `BroccoliJobQueue`), Shared Project Blackboard,
//!   Fenced Resource Locks, Auto-Pilot / Arbiter Triangulation, `TITAN-FIREWALL`, and the
//!   Looping Engineer into one single-pass coherent view (`build_orchestration_snapshot`).
//! - Self-heals cross-subsystem drift (`reconcile_orchestration_state`): prunes ghost Review
//!   cards, parks active jobs of frozen bots into Review, reclaims orphaned `file:*`/`docs:sync`
//!   locks whose bot has no active job, and reconciles Autopilot active-job tracking.
//! - Generates bounded live peer-lock & open-blocker hints for `AgentEngine::tick`.

use crate::core::engine::AgentEngine;
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::bot_kanban_types::{BotKanbanColumn, PendingJobReviewMeta};
use crate::domain::types::queue_types::QueueJobState;
use crate::plumbing::hash_and_math::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Summary of deterministic self-healing actions taken during an orchestration reconcile pass.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OrchestrationReconcileReport {
    pub stale_reviews_pruned: usize,
    pub frozen_jobs_moved_to_review: usize,
    pub orphaned_locks_released: usize,
    pub autopilot_jobs_reconciled: usize,
    pub runaways_terminated: usize,
    pub queue_zombies_swept: usize,
    pub dag_zombies_cancelled: usize,
    pub cua_claims_reconciled: usize,
    pub changed: bool,
}

/// Builds a single atomic, cross-subsystem orchestration snapshot covering Kanban, Blackboard,
/// Fenced Locks, Auto-Pilot/Arbiter, `TITAN-FIREWALL`, Looping Engineer, and live cohesion issues.
pub fn build_orchestration_snapshot(engine: &AgentEngine, human_override_active: bool) -> Value {
    let kanban = engine
        .bot_dispatcher()
        .kanban_snapshot(None, 0, 200, human_override_active);
    let bb = engine.blackboard().snapshot();
    let ap = engine.autopilot().snapshot();
    let fw = engine.tools.titan_firewall.snapshot();
    let looping_ws = engine
        .looping_engineer()
        .list_workstreams()
        .unwrap_or_default();
    let looping_kb = engine.looping_engineer().load_knowledge_base().ok();

    let mut backlog = 0usize;
    let mut in_progress = 0usize;
    let mut review = 0usize;
    let mut done = 0usize;
    let mut active_bots: BTreeSet<String> = BTreeSet::new();
    for card in &kanban.cards {
        match card.column {
            BotKanbanColumn::Backlog => backlog += 1,
            BotKanbanColumn::InProgress => {
                in_progress += 1;
                active_bots.insert(card.bot_id.clone());
            }
            BotKanbanColumn::Review => {
                review += 1;
                if card.queue_state == QueueJobState::Active {
                    active_bots.insert(card.bot_id.clone());
                }
            }
            BotKanbanColumn::Done => done += 1,
        }
    }

    let open_blockers: Vec<&crate::domain::types::blackboard_types::BlackboardContract> = bb
        .contracts
        .iter()
        .filter(|c| !c.resolved && c.category.eq_ignore_ascii_case("blocker"))
        .collect();
    let open_contracts_count = bb.contracts.iter().filter(|c| !c.resolved).count();
    let resolved_contracts_count = bb.contracts.iter().filter(|c| c.resolved).count();

    let mut cohesion_issues: Vec<String> = Vec::new();
    for frozen_bot in &fw.frozen_bots {
        if active_bots.contains(frozen_bot) {
            cohesion_issues.push(format!(
                "FROZEN_BOT_HAS_ACTIVE_JOB: '{frozen_bot}' is frozen in TITAN-FIREWALL while holding an active Kanban job."
            ));
        }
    }
    let now = now_ms();
    for lock in &kanban.locks {
        let norm_owner = lock.owner.strip_prefix("bot:").unwrap_or(&lock.owner);
        let is_file_or_docs = lock.resource.starts_with("file:")
            || lock.resource.starts_with("file#")
            || lock.resource == "docs:sync";
        if lock.expires_at_ms <= now {
            cohesion_issues.push(format!(
                "EXPIRED_LOCK_PRESENT: '{}' held by '{}' has passed its lease TTL.",
                lock.resource, lock.owner
            ));
        } else if is_file_or_docs
            && norm_owner != "studio-main"
            && !active_bots.contains(norm_owner)
        {
            cohesion_issues.push(format!(
                "ORPHANED_FILE_LOCK: '{}' held by '{}' who has no active Kanban job.",
                lock.resource, lock.owner
            ));
        }
    }
    if bb.code_mutations_since_doc_sync >= 3 {
        let has_doc_job = kanban.cards.iter().any(|c| {
            c.column != BotKanbanColumn::Done
                && (c.tags.iter().any(|t| t == "docs-sync")
                    || c.title.to_ascii_lowercase().contains("doc"))
        });
        if !has_doc_job {
            cohesion_issues.push(format!(
                "UNSCHEDULED_DOC_DRIFT: {} code mutations since last docs sync with no queued docs-sync job.",
                bb.code_mutations_since_doc_sync
            ));
        }
    }
    if !open_blockers.is_empty() {
        cohesion_issues.push(format!(
            "OPEN_BLACKBOARD_BLOCKERS: {} unresolved blocker contract(s).",
            open_blockers.len()
        ));
    }

    let active_mission = ap
        .active_mission_id
        .as_deref()
        .and_then(|id| ap.missions.iter().find(|m| m.id == id));
    let exec_audit = engine
        .autopilot()
        .executive_governance()
        .map(|ex| ex.verify_ledger_integrity());
    if let Some(ref ea) = exec_audit {
        if !ea["healthy"].as_bool().unwrap_or(true) {
            cohesion_issues.push(format!(
                "EXEC_DIRECTIVE_LEDGER_UNHEALTHY: {}",
                ea["discrepancies"]
            ));
        }
        if ea["staleMandates"].as_array().is_some_and(|a| !a.is_empty()) {
            cohesion_issues.push(format!(
                "EXEC_STALE_MANDATES_PRESENT: {}",
                ea["staleMandates"]
            ));
        }
        if ea["pendingPlanReviews"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
        {
            cohesion_issues.push(format!(
                "EXEC_PENDING_PLAN_REVIEWS: {}",
                ea["pendingPlanReviews"]
            ));
        }
    }
    if let Some(m) = active_mission {
        if let Some(ref warn) = m.executive_state.unmandated_closeout_warning {
            cohesion_issues.push(warn.clone());
        }
    }

    let (cache_hits, cache_misses, cache_entries) = engine
        .tools
        .cache
        .lock()
        .map(|c| (c.hits, c.misses, c.len()))
        .unwrap_or((0, 0, 0));
    let cache_total = cache_hits.saturating_add(cache_misses);
    let cache_hit_rate = if cache_total > 0 {
        ((cache_hits as f64 / cache_total as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let (sf_leaders, sf_coalesced) = engine.tools.coalescer.stats();
    let (jobs_coalesced, dag_dep_defers, dag_conflict_defers) =
        engine.bot_dispatcher().coalescing_stats();
    let bb_mutations_coalesced = engine.blackboard().coalesced_mutations_count();

    let cua_context = engine.cua_context_packet();
    if cua_context
        .pointer("/sessionBridge/chainValid")
        .and_then(Value::as_bool)
        == Some(false)
    {
        cohesion_issues.push(
            "CUA_SETTLEMENT_CHAIN_INVALID: CUA session bridge settlement chain integrity check failed."
                .to_string(),
        );
    }

    json!({
        "healthy": cohesion_issues.is_empty(),
        "cohesionIssues": cohesion_issues,
        "cuaSessionBridge": cua_context["sessionBridge"],
        "coalescing": {
            "sharedCacheHits": cache_hits,
            "sharedCacheMisses": cache_misses,
            "sharedCacheHitRatePct": cache_hit_rate,
            "sharedCacheEntries": cache_entries,
            "singleFlightLeaders": sf_leaders,
            "singleFlightCoalesced": sf_coalesced,
            "jobsCoalescedSaved": jobs_coalesced,
            "dagDependencyDeferrals": dag_dep_defers,
            "dagConflictDeferrals": dag_conflict_defers,
            "blackboardMutationsCoalesced": bb_mutations_coalesced,
        },
        "kanban": {
            "revision": kanban.revision,
            "total": kanban.total,
            "counts": {
                "backlog": backlog,
                "inProgress": in_progress,
                "review": review,
                "done": done,
            },
            "guiQueuePaused": kanban.gui_queue_paused,
            "humanOverrideActive": kanban.human_override_active,
            "guiLockHolder": kanban.gui_lock_holder,
            "activeLockCount": kanban.locks.len(),
            "locks": kanban.locks,
            "cards": kanban.cards,
        },
        "blackboard": {
            "epoch": bb.epoch,
            "openContracts": open_contracts_count,
            "resolvedContracts": resolved_contracts_count,
            "openBlockers": open_blockers,
            "codeMutationsSinceDocSync": bb.code_mutations_since_doc_sync,
            "dirtyCodePaths": bb.dirty_code_paths,
            "lastDocSyncEpoch": bb.last_doc_sync_epoch,
            "lastDocSyncBot": bb.last_doc_sync_bot,
            "recentMutationsCount": bb.recent_mutations.len(),
            "integrity": engine.blackboard().verify_integrity(),
        },
        "autopilot": {
            "activeMissionId": ap.active_mission_id,
            "pendingEscalations": ap.escalations.iter().filter(|e| e.status == crate::domain::types::autopilot_types::EscalationStatus::Open).count(),
            "activeMission": active_mission.map(|m| json!({
                "id": m.id,
                "status": m.status,
                "objective": m.objective,
                "activeJobs": m.active_job_ids.len(),
                "completedJobs": m.completed_job_ids.len(),
                "arbiterOpening": m.arbiter_state.opening_status,
                "arbiterClosing": m.arbiter_state.closing_status,
                "executiveState": m.executive_state,
            })),
        },
        "executiveGovernance": exec_audit,
        "firewall": {
            "frozenBots": fw.frozen_bots,
            "pendingBypasses": fw.pending_bypasses.len(),
            "blockedCount": fw.blocked_count,
            "autoRewindsTriggered": fw.auto_rewinds_triggered,
        },
        "governor": engine.bot_dispatcher().governor().snapshot(),
        "tenantStreams": engine.bot_dispatcher().stream_guard().verify_all_streams(),
        "loopingEngineer": {
            "workstreamCount": looping_ws.len(),
            "activeWorkstreams": looping_ws.iter().filter(|w| w.terminal_state.is_none()).count(),
            "founderIndependenceScorePct": looping_kb
                .as_ref()
                .and_then(|kb| kb.latest_founder_audit.as_ref())
                .map(|a| a.founder_independence_score_pct),
        }
    })
}

/// Self-healing orchestration reconciler aligning Kanban review markers, `TITAN-FIREWALL`
/// frozen bots, orphaned file/docs resource locks, and Autopilot active job sets (`G149`).
pub fn reconcile_orchestration_state(engine: &AgentEngine) -> OrchestrationReconcileReport {
    // 1. Prune ghost Review cards whose backing job is no longer Active.
    let mut report = OrchestrationReconcileReport {
        stale_reviews_pruned: engine.bot_dispatcher().prune_stale_reviews(),
        ..Default::default()
    };

    // 2. Snapshot current Kanban & frozen bots.
    let snap = engine.bot_dispatcher().kanban_snapshot(None, 0, 200, false);
    let fw = engine.tools.titan_firewall.snapshot();
    let frozen_set: BTreeSet<String> = fw.frozen_bots.into_iter().collect();

    let mut active_bots: BTreeSet<String> = BTreeSet::new();
    for card in &snap.cards {
        if card.queue_state == QueueJobState::Active {
            active_bots.insert(card.bot_id.clone());
            // Park active jobs belonging to frozen bots into Review so operators see why they paused.
            if frozen_set.contains(&card.bot_id) && card.column != BotKanbanColumn::Review {
                engine.bot_dispatcher().enter_review(PendingJobReviewMeta {
                    job_id: card.id.clone(),
                    bot_id: card.bot_id.clone(),
                    approval_id: format!("titan-frozen-{}", card.bot_id),
                    summary: format!(
                        "Paused: bot '{}' frozen by TITAN-FIREWALL; review bypass or unfreeze.",
                        card.bot_id
                    ),
                    requires_gui: card.requires_gui,
                    entered_review_at_ms: now_ms(),
                });
                report.frozen_jobs_moved_to_review += 1;
            }
        }
    }

    // 3. Reclaim expired or orphaned `file:*` / `file#*` / `docs:sync` locks held by idle bots.
    let now = now_ms();
    for lock in &snap.locks {
        let is_file_or_docs = lock.resource.starts_with("file:")
            || lock.resource.starts_with("file#")
            || lock.resource == "docs:sync";
        if !is_file_or_docs {
            continue;
        }
        let norm_owner = lock.owner.strip_prefix("bot:").unwrap_or(&lock.owner);
        let expired = lock.expires_at_ms <= now;
        let orphaned_bot = norm_owner != "studio-main"
            && !active_bots.contains(norm_owner)
            && engine.bot_roster().get_bot(norm_owner).is_some();
        if (expired || orphaned_bot)
            && engine
                .job_queue()
                .force_release_lock(&lock.resource)
                .unwrap_or(false)
        {
            report.orphaned_locks_released += 1;
        }
    }

    // 4. Sweep wall-clock runaways, Active Queue Zombies, and Deadlocked Downstream DAG Zombies (`G163`–`G165`).
    let zombie_sweep = engine
        .bot_dispatcher()
        .governor()
        .sweep_zombies_and_runaways(engine.job_queue().as_ref(), engine.blackboard().as_ref());
    report.runaways_terminated = zombie_sweep.runaways_terminated;
    report.queue_zombies_swept = zombie_sweep.queue_zombies_swept;
    report.dag_zombies_cancelled = zombie_sweep.dag_zombies_cancelled;
    report.orphaned_locks_released += zombie_sweep.orphaned_locks_reclaimed;

    // 5. Reconcile Autopilot active_job_ids & executive mandate state against live registries.
    report.autopilot_jobs_reconciled = engine.autopilot().reconcile_active_jobs();
    let exec_reconciled = engine.autopilot().reconcile_executive_state();

    // 6. Reconcile orphaned CUA claims & stale desktop facts in CuaSessionBridge.
    let cua_rep = engine.reconcile_cua_session(false);
    report.cua_claims_reconciled = cua_rep.orphaned_claims_aborted + cua_rep.stale_facts_marked;

    report.changed = report.stale_reviews_pruned > 0
        || report.frozen_jobs_moved_to_review > 0
        || report.orphaned_locks_released > 0
        || report.autopilot_jobs_reconciled > 0
        || exec_reconciled > 0
        || report.cua_claims_reconciled > 0
        || zombie_sweep.changed;
    report
}

/// Produces a compact bounded (`<= 560` chars) cross-session settlement, peer-lock, blocker,
/// and CUA readiness digest for `AgentEngine::tick` so concurrent bots avoid duplicating settled
/// work or colliding on sibling-claimed files (`G150`).
pub fn format_peer_awareness_hint(engine: &AgentEngine, bot_id: &str) -> Option<String> {
    crate::core::session_settlement_bridge::build_session_settlement_digest(engine, bot_id)
}
