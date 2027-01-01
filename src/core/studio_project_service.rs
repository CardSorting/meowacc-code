// [LAYER: CORE]
//! Use-case orchestration for seamless in-chat Studio Projects and MAJO's deliberation-first
//! "Team Builder" in-house agency workflow with deterministic specialist staffing, zero-zombie
//! abort/archive cleanup, roster reaping, and strict per-project containment.

use crate::core::autopilot_orchestrator::HireBotRequest;
use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::domain::types::autopilot_types::{AutopilotMission, AutopilotMissionStatus};
use crate::domain::types::bot_types::BotHierarchyTier;
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::studio_project_types::{
    StudioProjectPhase, StudioProjectRecord, StudioProjectTeamMember,
};
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::project_classifier::{extract_project_proposal, strip_project_proposal_tags};
use std::sync::{Arc, Mutex};

/// Process-wide project mutation serialization gate eliminating TOCTOU races between concurrent
/// `launch_project_team`, `rename_project`, `set_project_workspace`, mission settlement, and
/// `archive_project_with_cleanup` (outer-boundary lock only; internal helpers are `*_unlocked`).
static PROJECT_MUTATION_GATE: Mutex<()> = Mutex::new(());

fn slugify_member_id(name: &str, index: usize) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(32)
        .collect();
    let trimmed = clean.trim_matches('-');
    if trimmed.is_empty() {
        format!("specialist-{}", index + 1)
    } else {
        trimmed.to_string()
    }
}

fn short_project_tag(project_id: &str) -> String {
    let tail: String = project_id
        .chars()
        .rev()
        .take(6)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if tail.is_empty() {
        "proj".to_string()
    } else {
        tail
    }
}

/// Deterministic specialist bot ID matching `AutopilotOrchestrator::hire_bot`'s `sanitize_bot_slug`.
pub fn project_specialist_bot_id(member_name: &str, project_id: &str) -> String {
    let scoped = format!("{} [{}]", member_name.trim(), short_project_tag(project_id));
    let clean: String = scoped
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    let trimmed = clean.trim_matches('-').to_string();
    if trimmed.is_empty() {
        format!("specialist-{}", short_project_tag(project_id))
    } else {
        trimmed
    }
}

/// Reaps non-built-in specialists hired exclusively for `mission_id` so finished, aborted, or
/// archived projects never leak unbounded sediment into `roster.jsonb`.
pub fn reap_project_specialists(engine: &Arc<AgentEngine>, mission_id: &str) -> usize {
    let to_reap: Vec<String> = engine
        .bot_roster()
        .list_bots()
        .into_iter()
        .filter(|b| !b.built_in && b.mission_id.as_deref() == Some(mission_id))
        .map(|b| b.id)
        .collect();
    let mut reaped = 0;
    for bot_id in to_reap {
        if engine.bot_roster().delete_bot(&bot_id).unwrap_or(false) {
            reaped += 1;
        }
    }
    reaped
}

/// Inspects a Team Builder assistant reply for an inline `<project_proposal>` block, atomically
/// reloads the latest `StudioProjectRecord` to prevent phase regressions (e.g., never reverting
/// `Executing` or `Archived` back to `Proposed`), always strips raw `<project_proposal>` markup,
/// and supports re-deliberation on `Completed` projects for clean Sprint 2+ proposals.
pub fn apply_team_builder_reply(
    engine: &Arc<AgentEngine>,
    project_id: &str,
    fallback_project: StudioProjectRecord,
    raw_reply: &str,
) -> (StudioProjectRecord, String, bool) {
    let mut project = engine
        .studio_projects()
        .get_project(project_id)
        .unwrap_or(fallback_project);
    let Some(parsed) = extract_project_proposal(raw_reply) else {
        let stripped = strip_project_proposal_tags(raw_reply);
        let display = if stripped.trim().is_empty() {
            raw_reply.trim().to_string()
        } else {
            stripped
        };
        return (project, display, false);
    };
    if !project.phase.is_deliberation_locked() {
        return (project, parsed.cleaned_reply, false);
    }
    if let Some(new_title) = parsed.title {
        let trimmed = new_title.trim();
        if !trimmed.is_empty() && trimmed != project.title {
            if let Ok(renamed) = engine
                .studio_projects()
                .rename_project_folder_if_managed(&project.id, trimmed)
            {
                project.title = renamed.title;
                project.workspace_path = renamed.workspace_path;
            } else {
                project.title = trimmed.to_string();
            }
        }
    }
    if !parsed.brief.trim().is_empty() {
        project.brief = parsed.brief;
    }
    if !parsed.team.is_empty() {
        project.proposed_team = parsed
            .team
            .into_iter()
            .enumerate()
            .map(|(idx, (name, role, skills))| StudioProjectTeamMember {
                id: slugify_member_id(&name, idx),
                name,
                role,
                skills,
            })
            .collect();
    }
    project.phase = StudioProjectPhase::Proposed;
    project.mission_id = None;
    let mut saved = engine
        .studio_projects()
        .update_project(project.clone())
        .unwrap_or(project);
    if saved.phase != StudioProjectPhase::Archived {
        if let Ok(synced) = engine
            .studio_projects()
            .rename_project_folder_if_managed(&saved.id, &saved.title)
        {
            saved = synced;
        }
    }
    // Bridge deliberation decisions & agreed scope into this project's isolated Session-Context Bridge!
    let decisions: Vec<String> = saved
        .proposed_team
        .iter()
        .map(|m| format!("Role '{}': {}", m.name, m.role))
        .collect();
    let _ = engine
        .project_bridge()
        .record_deliberation_summary(&saved.id, &saved.brief, decisions);
    (saved, parsed.cleaned_reply, true)
}

/// Attaches an existing user-selected folder to a Studio Project via `IStudioProjectStore`
/// (serialized under `PROJECT_MUTATION_GATE` so folder updates never race with launch/rename).
pub fn set_project_workspace(
    engine: &Arc<AgentEngine>,
    project_id: &str,
    workspace_path: &str,
) -> Result<StudioProjectRecord, String> {
    let _guard = lock_unpoison(&PROJECT_MUTATION_GATE);
    engine
        .studio_projects()
        .set_workspace(project_id, workspace_path)
}

/// Renames a Studio Project (and its managed Finder folder when not `Executing`) under
/// `PROJECT_MUTATION_GATE` so a rename can NEVER race with `launch_project_team`.
pub fn rename_project(
    engine: &Arc<AgentEngine>,
    project_id: &str,
    new_title: &str,
) -> Result<StudioProjectRecord, String> {
    let _guard = lock_unpoison(&PROJECT_MUTATION_GATE);
    engine
        .studio_projects()
        .rename_project_folder_if_managed(project_id, new_title)
}

/// Runs the unified touchless storage & pool hygiene sweeper across:
/// - `IStudioProjectStore` (stale `.majo-rw-probe-*`, excess `.corrupt-*`, orphan manifests, empty orphan folders)
/// - `IBotRosterStore` (orphaned `direct-*`/`project-*` thread files & thread quarantine cap)
/// - `BotRuntimePool` (idle per-session interactive turn mutexes with `Arc::strong_count == 1`)
pub fn sweep_touchless_storage(
    engine: &Arc<AgentEngine>,
    bot_pool: Option<&BotRuntimePool>,
) -> serde_json::Value {
    let _guard = lock_unpoison(&PROJECT_MUTATION_GATE);
    let store_report = engine.studio_projects().sweep_storage_hygiene();
    let retained_threads = engine.studio_projects().all_retained_thread_keys();
    let retained_project_ids: std::collections::BTreeSet<String> = engine
        .studio_projects()
        .list_projects()
        .into_iter()
        .map(|p| p.id)
        .collect();
    let (orphan_threads_removed, thread_quarantine_pruned) = engine
        .bot_roster()
        .sweep_orphaned_session_threads(&retained_threads);
    let orphan_bridges_removed = engine
        .project_bridge()
        .sweep_orphaned_bridges(&retained_project_ids);
    let orphan_context_pools_removed = engine
        .context_pool()
        .sweep_orphaned_session_pools(&retained_threads);
    let orphan_cua_scopes_removed =
        engine.sweep_orphaned_cua_scopes(&retained_project_ids, &retained_threads);
    let idle_locks_swept = bot_pool.map(|p| p.sweep_idle_locks()).unwrap_or(0);
    serde_json::json!({
        "storage": store_report,
        "orphanThreadsRemoved": orphan_threads_removed,
        "threadQuarantinePruned": thread_quarantine_pruned,
        "orphanBridgesRemoved": orphan_bridges_removed,
        "orphanContextPoolsRemoved": orphan_context_pools_removed,
        "orphanCuaScopesRemoved": orphan_cua_scopes_removed,
        "idleLocksSwept": idle_locks_swept
    })
}

/// Checks the project's Session-Context Bridge before executing a specialist Kanban job so
/// duplicate or triple work on an already-completed deliverable is short-circuited cleanly!
pub fn claim_project_job_bridge(
    engine: &Arc<AgentEngine>,
    mission_id: Option<&str>,
    bot_id: &str,
    title: &str,
    owned_files: &[String],
) -> Option<(String, crate::domain::types::context_bridge_types::WorkClaimDisposition)> {
    let mid = mission_id?;
    let project = engine.studio_projects().find_project_by_mission_id(mid)?;
    let disp = engine
        .project_bridge()
        .claim_or_dedup_work(&project.id, bot_id, title, owned_files.to_vec())
        .ok()?;
    Some((project.id, disp))
}

/// Records completed work (or releases an aborted claim) in the project's Session-Context Bridge.
pub fn settle_project_job_bridge(
    engine: &Arc<AgentEngine>,
    project_id: &str,
    record_id: &str,
    bot_id: &str,
    succeeded: bool,
    summary: &str,
    artifacts: Vec<String>,
) {
    let ws = engine.studio_projects().get_project(project_id).map(|p| p.workspace_path);
    settle_project_job_bridge_verified(
        engine, project_id, record_id, None, bot_id, succeeded, None, ws.as_deref(), summary, artifacts, std::collections::BTreeMap::new(),
    );
}

/// Fenced, receipt-backed job settlement: enforces `expected_fencing_epoch`, verifies live/CAS
/// artifact hashes, detects prose-over-proof lies, and chains a tamper-evident settlement receipt.
#[allow(clippy::too_many_arguments)]
pub fn settle_project_job_bridge_verified(
    engine: &Arc<AgentEngine>,
    project_id: &str,
    record_id: &str,
    expected_fencing_epoch: Option<u64>,
    bot_id: &str,
    succeeded: bool,
    turn_receipt_id: Option<&str>,
    workspace_path: Option<&str>,
    summary: &str,
    declared_artifacts: Vec<String>,
    verified_artifact_hashes: std::collections::BTreeMap<String, String>,
) {
    if succeeded {
        let _ = engine.project_bridge().complete_work_verified(
            project_id, record_id, bot_id, expected_fencing_epoch, turn_receipt_id,
            workspace_path, summary, declared_artifacts, verified_artifact_hashes,
        );
    } else {
        let _ = engine
            .project_bridge()
            .release_aborted_claim(project_id, record_id);
    }
}

/// Runs deterministic disk-truth & knowledge-ledger reconciliation for one Studio Project.
pub fn reconcile_project_knowledge(
    engine: &Arc<AgentEngine>,
    project_id: &str,
) -> Result<crate::domain::types::context_bridge_ledger_types::BridgeReconciliationReport, String> {
    let project = engine
        .studio_projects()
        .get_project(project_id)
        .ok_or_else(|| format!("PROJECT_NOT_FOUND: '{project_id}'"))?;
    let _ = engine.reconcile_cua_scope_by_key(&format!("project:{project_id}"), false);
    engine
        .project_bridge()
        .reconcile_with_workspace(&project.id, Some(&project.workspace_path))
}

pub type PreparedBridgePlan = (String, Option<(String, String, u64)>);

/// Evaluates the project's Session-Context Bridge before executing a specialist Kanban job:
/// - `Err(summary)` -> short-circuit duplicate/triple work already completed with authoritative finality!
/// - `Ok((effective_prompt, claim))` -> execute job with optional conflict-avoidance notice and
///   fenced `(project_id, record_id, fencing_epoch)` claim to settle on completion/failure.
pub fn prepare_project_job_bridge(
    engine: &Arc<AgentEngine>,
    mission_id: Option<&str>,
    bot_id: &str,
    title: &str,
    owned_files: &[String],
    prompt: &str,
) -> Result<PreparedBridgePlan, String> {
    use crate::domain::types::context_bridge_types::WorkClaimDisposition;
    let Some((project_id, disp)) =
        claim_project_job_bridge(engine, mission_id, bot_id, title, owned_files)
    else {
        return Ok((prompt.to_string(), None));
    };
    match disp {
        WorkClaimDisposition::AlreadyCompleted(prev) => Err(format!(
            "DEDUP_BRIDGE_HIT: Work '{}' was already completed by '{}' (finality={}, artifacts: {}). Reusing existing deliverable instead of duplicating work.\nSummary: {}",
            prev.title,
            prev.owner_bot_id,
            prev.finality.as_str(),
            if prev.artifacts.is_empty() {
                "none".to_string()
            } else {
                prev.artifacts.join(", ")
            },
            prev.summary
        )),
        WorkClaimDisposition::AlreadyInProgress(prev) => Ok((
            format!(
                "{prompt}\n\n[PROJECT CONTEXT BRIDGE DEDUP NOTICE] Sibling '{}' is ALREADY actively working on '{}' (artifacts: {}). Do NOT duplicate that work; focus strictly on complementary non-overlapping deliverables.",
                prev.owner_bot_id,
                prev.title,
                prev.artifacts.join(", ")
            ),
            None,
        )),
        WorkClaimDisposition::Claimed(rec) => Ok((prompt.to_string(), Some((project_id, rec.id, rec.fencing_epoch)))),
    }
}

fn reconcile_projects_with_autopilot_unlocked(engine: &Arc<AgentEngine>) -> Vec<StudioProjectRecord> {
    let snapshot = engine.autopilot().snapshot();
    let current = engine.studio_projects().list_projects();
    for proj in current {
        if proj.phase != StudioProjectPhase::Executing {
            continue;
        }
        let Some(ref mid) = proj.mission_id else {
            let mut recovered = proj.clone();
            recovered.phase =
                if !recovered.brief.trim().is_empty() || !recovered.proposed_team.is_empty() {
                    StudioProjectPhase::Proposed
                } else {
                    StudioProjectPhase::Deliberating
                };
            let _ = engine.studio_projects().update_project(recovered);
            continue;
        };
        match snapshot.missions.iter().find(|m| m.id == *mid) {
            Some(m) if m.status == AutopilotMissionStatus::Completed => {
                let _ = complete_project_for_mission_unlocked(engine, mid, m.executive_summary.as_deref());
            }
            Some(m) if m.status == AutopilotMissionStatus::Aborted => {
                let _ = abort_project_for_mission_unlocked(
                    engine,
                    mid,
                    Some("Team stopped. You can refine the brief or re-launch anytime."),
                );
            }
            None => {
                let _ = abort_project_for_mission_unlocked(
                    engine,
                    mid,
                    Some("Recovered project after restart. You can review the brief or re-launch anytime."),
                );
            }
            Some(_) => {}
        }
    }
    engine.studio_projects().list_projects()
}

/// Self-heals any `Executing` Studio Projects whose linked `AutopilotMission` settled, failed,
/// was aborted, or disappeared across a crash/restart so NO project can ever stay wedged!
pub fn reconcile_projects_with_autopilot(engine: &Arc<AgentEngine>) -> Vec<StudioProjectRecord> {
    let _guard = lock_unpoison(&PROJECT_MUTATION_GATE);
    reconcile_projects_with_autopilot_unlocked(engine)
}

/// Transitions a deliberated Studio Project into coordinated execution under `AutopilotOrchestrator`,
/// embeds exact pre-staffed specialist bot IDs in the Round-0 mission objective, deterministically
/// staffs every approved bespoke specialist inside the project's isolated workspace, and enforces
/// atomic serialization (`PROJECT_MUTATION_GATE`) + post-crash self-healing reconciliation.
pub fn launch_project_team(
    engine: &Arc<AgentEngine>,
    project_id: &str,
    override_workspace: Option<String>,
) -> Result<(StudioProjectRecord, AutopilotMission, QueueJobRecord, String), String> {
    let _launch_guard = lock_unpoison(&PROJECT_MUTATION_GATE);
    let _ = reconcile_projects_with_autopilot_unlocked(engine);
    let mut project = engine
        .studio_projects()
        .ensure_project_workspace_healthy(project_id)
        .ok_or_else(|| format!("PROJECT_NOT_FOUND: '{project_id}'"))?;
    if project.phase == StudioProjectPhase::Archived {
        return Err("PROJECT_ARCHIVED: Cannot launch an archived project.".to_string());
    }
    if project.phase == StudioProjectPhase::Executing {
        return Err(format!(
            "PROJECT_ALREADY_EXECUTING: '{}' is already active.",
            project.title
        ));
    }
    if let Some(ws) = override_workspace
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        project = engine.studio_projects().set_workspace(&project.id, ws)?;
    }
    if project.brief.trim().is_empty() {
        project.brief = format!("Execute project '{}'.", project.title);
    }

    let tag = short_project_tag(&project.id);
    let prestaffed_manifest: Vec<(String, String, String)> = project
        .proposed_team
        .iter()
        .map(|m| {
            (
                project_specialist_bot_id(&m.name, &project.id),
                m.name.clone(),
                m.role.clone(),
            )
        })
        .collect();
    // Reconcile disk truth BEFORE launching Sprint 1/2 so deleted or user-edited files are
    // reflected accurately in the knowledge ledger before specialists start claiming work!
    let _ = engine
        .project_bridge()
        .reconcile_with_workspace(&project.id, Some(&project.workspace_path));
    // Bridge finalized deliberation scope + existing Sprint deliverables into the project's
    // Session-Context Bridge before spawning specialists so Sprint 2 never duplicates Sprint 1!
    let team_decisions: Vec<String> = project
        .proposed_team
        .iter()
        .map(|m| format!("Staffed '{}': {}", m.name, m.role))
        .collect();
    let _ = engine.project_bridge().record_deliberation_summary(
        &project.id,
        &project.brief,
        team_decisions,
    );
    let mut objective = project.build_launch_objective_with_roster(&prestaffed_manifest);
    if let Some(bridge_anchor) = engine
        .project_bridge()
        .format_compaction_anchor(&project.id, 1_200)
    {
        objective.push_str("\n\n");
        objective.push_str(&bridge_anchor);
    }
    // Reserve headroom (+2) beyond approved team so CEO/PM can still add emergency helpers if needed.
    let max_hired = if project.proposed_team.is_empty() {
        None
    } else {
        Some((project.proposed_team.len().saturating_add(2)).clamp(2, 8))
    };

    let (mission, job) = match engine.autopilot().start_mission(
        &objective,
        Some(project.workspace_path.clone()),
        max_hired,
    ) {
        Ok(res) => res,
        Err(err) if err.contains("AUTOPILOT_MISSION_ALREADY_RUNNING") => {
            let active_name = engine
                .autopilot()
                .snapshot()
                .active_mission_id
                .as_deref()
                .and_then(|mid| engine.studio_projects().find_project_by_mission_id(mid))
                .map(|p| format!("project '{}'", p.title))
                .unwrap_or_else(|| "another active Auto-Pilot run".to_string());
            return Err(format!(
                "Another team is currently running ({active_name}). Pause or stop it before launching '{}'.",
                project.title
            ));
        }
        Err(err) => return Err(err),
    };

    let mut staffed_names = Vec::new();
    for member in &project.proposed_team {
        let scoped_name = format!("{} [{}]", member.name, tag);
        let hire_res = engine.autopilot().hire_bot(
            "ceo-parent",
            HireBotRequest {
                name: scoped_name,
                role: member.role.clone(),
                skills: member.skills.clone(),
                owned_files: Vec::new(),
                tier: BotHierarchyTier::Specialist,
                allow_gui_control: false,
                workspace_path: Some(project.workspace_path.clone()),
                mission_id: Some(mission.id.clone()),
            },
        );
        if hire_res.is_ok() {
            staffed_names.push(member.name.clone());
        }
    }

    project.phase = StudioProjectPhase::Executing;
    project.mission_id = Some(mission.id.clone());
    let saved = engine.studio_projects().update_project(project)?;
    let team_summary = if !staffed_names.is_empty() {
        format!("staffed: {}", staffed_names.join(", "))
    } else if !saved.proposed_team.is_empty() {
        saved
            .proposed_team
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        "MAJO agency team".to_string()
    };
    let summary_text = format!(
        "Team launched for **{}** ({}). All deliverables are contained in `{}`. I'll keep internal coordination quiet and post updates right here.",
        saved.title, team_summary, saved.workspace_path
    );
    let _ = engine.bot_roster().append_thread_message(
        &saved.thread_key,
        SessionMessage::new(Role::Assistant, summary_text.clone()),
    );
    Ok((saved, mission, job, summary_text))
}

fn complete_project_for_mission_unlocked(
    engine: &Arc<AgentEngine>,
    mission_id: &str,
    executive_summary: Option<&str>,
) -> Option<(StudioProjectRecord, String)> {
    let mut project = engine.studio_projects().find_project_by_mission_id(mission_id)?;
    let _ = reap_project_specialists(engine, mission_id);
    if project.phase != StudioProjectPhase::Archived {
        project.phase = StudioProjectPhase::Completed;
    }
    let mut saved = engine
        .studio_projects()
        .update_project(project.clone())
        .unwrap_or(project);
    // Sync any deferred Finder folder rename requested while the team was executing.
    if saved.phase != StudioProjectPhase::Archived {
        if let Ok(synced) = engine
            .studio_projects()
            .rename_project_folder_if_managed(&saved.id, &saved.title)
        {
            saved = synced;
        }
    }
    let summary = executive_summary
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            format!(
                "Project '{}' is complete. Deliverables are saved in `{}`.",
                saved.title, saved.workspace_path
            )
        });
    // Seal Sprint finality: abort lingering claims, verify live on-disk artifact hashes,
    // promote ReceiptVerified deliverables -> Finalized, and seal `finality_seal_hash`!
    let _ = engine.finalize_cua_scope_by_key(&format!("project:{}", saved.id), &summary);
    let _ = engine.project_bridge().finalize_sprint(
        &saved.id,
        mission_id,
        Some(&saved.workspace_path),
        &summary,
    );
    let _ = engine.project_bridge().record_deliberation_summary(
        &saved.id,
        &saved.brief,
        vec![format!("Sprint completed: {summary}")],
    );
    let _ = engine.bot_roster().append_thread_message(
        &saved.thread_key,
        SessionMessage::new(Role::Assistant, summary.clone()),
    );
    Some((saved, summary))
}

/// Settles a Studio Project on disk when its linked `AutopilotMission` finishes, reaps the
/// mission's ephemeral specialists, and persists the closeout summary into the project's thread.
pub fn complete_project_for_mission(
    engine: &Arc<AgentEngine>,
    mission_id: &str,
    executive_summary: Option<&str>,
) -> Option<(StudioProjectRecord, String)> {
    let _guard = lock_unpoison(&PROJECT_MUTATION_GATE);
    complete_project_for_mission_unlocked(engine, mission_id, executive_summary)
}

fn abort_project_for_mission_unlocked(
    engine: &Arc<AgentEngine>,
    mission_id: &str,
    reason: Option<&str>,
) -> Option<(StudioProjectRecord, String)> {
    let mut project = engine.studio_projects().find_project_by_mission_id(mission_id)?;
    let _ = reap_project_specialists(engine, mission_id);
    if project.phase == StudioProjectPhase::Executing {
        project.phase = if !project.brief.trim().is_empty() || !project.proposed_team.is_empty() {
            StudioProjectPhase::Proposed
        } else {
            StudioProjectPhase::Deliberating
        };
    }
    project.mission_id = None;
    let mut saved = engine
        .studio_projects()
        .update_project(project.clone())
        .unwrap_or(project);
    if saved.phase != StudioProjectPhase::Archived {
        if let Ok(synced) = engine
            .studio_projects()
            .rename_project_folder_if_managed(&saved.id, &saved.title)
        {
            saved = synced;
        }
    }
    let note = reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Team stopped. You can refine the brief or re-launch anytime.");
    let _ = engine.bot_roster().append_thread_message(
        &saved.thread_key,
        SessionMessage::new(Role::Assistant, note.to_string()),
    );
    Some((saved, note.to_string()))
}

/// Synchronizes a Studio Project when its linked mission is aborted or fails terminally:
/// transitions `Executing` cleanly back to `Proposed` (or `Deliberating` if no proposal yet),
/// clears `mission_id`, reaps ephemeral specialists, and records a calm status message so the
/// user can refine and re-launch without getting stuck in `Executing`.
pub fn abort_project_for_mission(
    engine: &Arc<AgentEngine>,
    mission_id: &str,
    reason: Option<&str>,
) -> Option<(StudioProjectRecord, String)> {
    let _guard = lock_unpoison(&PROJECT_MUTATION_GATE);
    abort_project_for_mission_unlocked(engine, mission_id, reason)
}

/// Archives a Studio Project with zero-zombie cleanup: if the project owns a running or paused
/// mission, aborts that mission and reaps its specialists before archiving the project record.
pub fn archive_project_with_cleanup(
    engine: &Arc<AgentEngine>,
    project_id: &str,
) -> Result<(bool, Option<String>), String> {
    let _guard = lock_unpoison(&PROJECT_MUTATION_GATE);
    let mut aborted_mission_id = None;
    if let Some(proj) = engine.studio_projects().get_project(project_id) {
        if let Some(ref mid) = proj.mission_id {
            let _ = engine
                .autopilot()
                .set_mission_status(mid, AutopilotMissionStatus::Aborted);
            let _ = reap_project_specialists(engine, mid);
            aborted_mission_id = Some(mid.clone());
        }
    }
    let archived = engine.studio_projects().archive_project(project_id)?;
    Ok((archived, aborted_mission_id))
}

/// Persists a mission escalation notice strictly into the owning Studio Project's isolated thread
/// so project escalations never bleed into MAJO's Direct Chat.
pub fn record_project_escalation_for_mission(
    engine: &Arc<AgentEngine>,
    mission_id: &str,
    gate_kind: &str,
    title: &str,
    detail: &str,
) -> Option<(StudioProjectRecord, String)> {
    let project = engine.studio_projects().find_project_by_mission_id(mission_id)?;
    let msg = format!("Needs your input ({gate_kind}): {title}\n{detail}");
    let _ = engine.bot_roster().append_thread_message(
        &project.thread_key,
        SessionMessage::new(Role::Assistant, msg.clone()),
    );
    Some((project, msg))
}
