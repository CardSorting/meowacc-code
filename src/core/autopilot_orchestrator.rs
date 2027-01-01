// [LAYER: CORE]
//! Sovereign Self-Driving Auto-Pilot Orchestrator (`G20`–`G25`):
//! - Parent CEO (`ceo-parent`) → PM (`project-manager`) → Dynamically Hired Specialists
//! - Role-scoped hiring authority + bounded org caps + delegation depth/job limits (`G21`)
//! - Sovereign `/docs`-grounded onboarding & PM handoffs (`G22`)
//! - Escalation-only user gates (auth, approvals, cap, repeated failure) (`G23`)
//! - Crash-restart persistent mission & escalation ledger (`G24`)
//! - Autonomous worker settlement feedback loop with executive CEO closeout (`G25`).

use crate::core::bot_dispatcher::BotJobDispatcher;
use crate::core::executive_governance::ExecutiveGovernanceEngine;
use crate::domain::interfaces::{
    IAutopilotStore, IBotJobDispatcher, IBotRosterStore, IDocsGrounder, IWorkspaceBlackboard,
};
use crate::domain::types::arbiter_types::ArbiterTriangulationState;
use crate::domain::types::autopilot_types::{
    AutopilotEscalation, AutopilotMission, AutopilotMissionStatus, AutopilotSnapshot,
    EscalationGateKind, DEFAULT_ARBITER_BOT_ID, DEFAULT_CEO_BOT_ID,
    DEFAULT_MAX_HIRED_BOTS_PER_MISSION, DEFAULT_PM_BOT_ID, HARD_MAX_HIRED_BOTS_PER_MISSION,
    MAX_AUTOPILOT_DELEGATION_DEPTH, MAX_AUTOPILOT_JOBS_PER_MISSION,
    MAX_AUTOPILOT_MISSIONS_HISTORY,
};
use crate::domain::types::bot_types::{BotHierarchyTier, BotJobPayload, BotProfile};
use crate::domain::types::executive_ledger_types::ExecutiveLineageRef;
use crate::domain::types::executive_registry_types::MissionExecutiveState;
use crate::domain::types::executive_types::DirectiveWeight;
use crate::domain::types::handoff_ledger_types::{HandoffLedgerEntry, HandoffLedgerStatus};
use crate::domain::types::project_phase_types::ProjectPhasePlan;
use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::runtime::ExecutionPosture;
use crate::plumbing::docs_grounder::GroundedDocsBrief;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use std::sync::{Arc, Mutex};

/// Parameters for dynamically hiring and onboarding a new specialist bot (`G21`, `G22`).
#[derive(Debug, Clone)]
pub struct HireBotRequest {
    pub name: String,
    pub role: String,
    pub tier: BotHierarchyTier,
    pub skills: Vec<String>,
    pub owned_files: Vec<String>,
    pub allow_gui_control: bool,
    pub mission_id: Option<String>,
    pub workspace_path: Option<String>,
}

/// Parameters for a sovereign `/docs`-grounded PM handoff job (`G21`, `G22`, `G46`, `G49`).
#[derive(Debug, Clone)]
pub struct PmHandoffRequest {
    pub target_bot_id: String,
    pub title: String,
    pub prompt: String,
    pub owned_files: Vec<String>,
    pub non_goals: Vec<String>,
    pub acceptance_criteria: Vec<String>,
    pub max_context_tokens: Option<usize>,
    pub phase_id: Option<String>,
    pub milestone_id: Option<String>,
    pub requires_gui: bool,
    pub priority: i32,
    pub mission_id: Option<String>,
    pub delegation_depth: u32,
    pub workspace_path: Option<String>,
}

/// Settlement record passed by `bot_worker_loop` when a mission job finishes (`G25`, `G93`).
pub struct MissionJobSettlement<'a> {
    pub mission_id: &'a str,
    pub job_id: &'a str,
    pub bot_id: &'a str,
    pub is_ceo_closeout: bool,
    pub is_arbiter_gate: bool,
    pub arbiter_slot: Option<&'a str>,
    pub succeeded: bool,
    pub err: Option<&'a str>,
    pub reply: &'a str,
}

/// Runtime execution gate consulted by `bot_worker_loop` before invoking a mission job (`G29`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissionRunGate {
    Proceed,
    PauseRelease,
    AbortCancel,
}

/// Side-effect returned when a mission-scoped job settles in `bot_worker_loop` (`G25`, `G93`).
#[derive(Debug, Clone)]
pub enum MissionSettlementEffect {
    None,
    EscalationRaised(AutopilotEscalation),
    ArbiterClosingGateQueued(String),
    CeoCloseoutQueued(String),
    MissionCompleted(Box<AutopilotMission>),
}

/// Core orchestrator for Self-Driving Auto-Pilot missions, dynamic bot hiring, and user gates.
pub struct AutopilotOrchestrator {
    pub(crate) store: Arc<dyn IAutopilotStore>,
    pub(crate) docs_grounder: Arc<dyn IDocsGrounder>,
    pub(crate) roster: Arc<dyn IBotRosterStore>,
    pub(crate) dispatcher: Arc<BotJobDispatcher>,
    pub(crate) blackboard: Arc<dyn IWorkspaceBlackboard>,
    pub(crate) executive: Mutex<Option<Arc<ExecutiveGovernanceEngine>>>,
    pub(crate) state: Mutex<AutopilotSnapshot>,
}

impl AutopilotOrchestrator {
    pub fn new(
        store: Arc<dyn IAutopilotStore>,
        docs_grounder: Arc<dyn IDocsGrounder>,
        roster: Arc<dyn IBotRosterStore>,
        dispatcher: Arc<BotJobDispatcher>,
        blackboard: Arc<dyn IWorkspaceBlackboard>,
    ) -> Self {
        let loaded = store.load_snapshot();
        let orch = Self {
            store,
            docs_grounder,
            roster,
            dispatcher,
            blackboard,
            executive: Mutex::new(None),
            state: Mutex::new(loaded),
        };
        let _ = orch.reconcile_active_jobs();
        orch
    }

    pub fn snapshot(&self) -> AutopilotSnapshot {
        lock_unpoison(&self.state).clone()
    }

    pub fn docs_brief(
        &self,
        role: &str,
        skills: &[String],
        owned_files: &[String],
    ) -> GroundedDocsBrief {
        self.docs_grounder.build_brief(role, skills, owned_files)
    }

    /// Starts a new Self-Driving Auto-Pilot mission led by `ceo-parent` (`G20`, `G22`, `G24`).
    pub fn start_mission(
        &self,
        objective: &str,
        workspace_path: Option<String>,
        max_hired_bots: Option<usize>,
    ) -> Result<(AutopilotMission, QueueJobRecord), String> {
        let trimmed = objective.trim();
        if trimmed.is_empty() {
            return Err("autopilot.start requires a non-empty 'objective'".to_string());
        }
        {
            let st = lock_unpoison(&self.state);
            if let Some(active) = st
                .missions
                .iter()
                .find(|m| m.status == AutopilotMissionStatus::Running)
            {
                return Err(format!(
                    "AUTOPILOT_MISSION_ALREADY_RUNNING: Mission '{}' is already running. Pause or abort it before starting a new mission.",
                    active.id
                ));
            }
        }
        let now = now_ms();
        let brief = self.docs_grounder.build_brief(
            "MAJO CEO and Project Manager",
            &["architecture".to_string(), "roadmap".to_string(), "docs".to_string()],
            &[],
        );
        let max_hired = max_hired_bots
            .unwrap_or(DEFAULT_MAX_HIRED_BOTS_PER_MISSION)
            .clamp(1, HARD_MAX_HIRED_BOTS_PER_MISSION);

        let mission_id = {
            let mut st = lock_unpoison(&self.state);
            st.epoch = st.epoch.saturating_add(1);
            format!("mission-{}-{}", st.epoch, now % 10_000)
        };

        let phase_plan = ProjectPhasePlan::default_sovereign_for_mission(&mission_id, trimmed, now);
        let phase_roadmap = phase_plan.render_roadmap_markdown();
        let (rec_weight_slug, rec_weight_reasons) =
            crate::plumbing::executive_governance::classify_directive_weight(trimmed, &[], false);
        let rec_weight = DirectiveWeight::from_slug(rec_weight_slug);
        let exec_protocol = match rec_weight {
            DirectiveWeight::Routine => format!(
                "Executive Proportionality: `routine` ({rec_weight_reasons:?}). FAST-PATH RULE: Do NOT call `ceo_inspect_directives`, `ceo_deliberate`, `issue_executive_order`, `issue_commission`, or `issue_mandate` — those are ONLY for substantial/foundational missions. Delegate DIRECTLY in Round 1 via `bot_coordinate(action=\"pm_handoff\", targetBotId=\"{DEFAULT_PM_BOT_ID}\", missionId=\"{mission_id}\", title=..., prompt=..., acceptanceCriteria=[...])`."
            ),
            DirectiveWeight::Substantial | DirectiveWeight::Foundational => format!(
                "Executive Proportionality: `{}` ({:?}). PROPORTIONALITY LAW: Govern ONLY real high-blast-radius risks (data loss, security, breaking contracts). Do NOT invent hypothetical corner-case constraints, 9-step mitigation rituals for astronomically rare races, or redundant guards for harmless/already-deduplicated outcomes — solve trivially or accept negligible residual risk plainly in 1 line.\n\
                 MANDATORY EXECUTIVE WORKFLOW:\n\
                 - Phase A/B: Call `bot_coordinate(action=\"ceo_inspect_directives\", missionId=\"{mission_id}\", objective=...)` FIRST.\n\
                 - Phase C: Record `bot_coordinate(action=\"ceo_deliberate\", missionId=\"{mission_id}\", ...)`; author/amend an Executive Order (`issue_executive_order`/`amend_executive_order`) and a Commission ONLY if justified (`issue_commission`).\n\
                 - Phase D: Issue a formal Mandate (`issue_mandate`) binding directive versions & acceptance criteria before delegating to `{DEFAULT_PM_BOT_ID}`.\n\
                 - Phase E: For substantial/foundational mandates, review and approve PM's Operational Plan (`ceo_review_operational_plan`) BEFORE specialist execution proceeds.\n\
                 - Phase G/H: At closeout, evaluate EVERY criterion with evidence via `submit_executive_assessment` (close | remediate | amend_direction).",
                rec_weight.as_slug(),
                rec_weight_reasons
            ),
        };
        let ceo_prompt = format!(
            "[SELF-DRIVING AUTO-PILOT MISSION: {mission_id}]\n\
             Objective: {trimmed}\n\n\
             {exec_protocol}\n\n\
             Operating Protocol (Triangulated: MAJO CEO Executive Authority ↔ Project Manager Program Management ↔ Arbiter Keeper of Truth):\n\
             1. You are MAJO (`{DEFAULT_CEO_BOT_ID}`), the sovereign CEO and Executive Authority. Establish intent, curate governing directives, issue mandates to `{DEFAULT_PM_BOT_ID}` via `bot_coordinate(action=\"pm_handoff\", targetBotId=\"{DEFAULT_PM_BOT_ID}\", missionId=\"{mission_id}\", ...)`.\n\
             2. Alongside `{DEFAULT_PM_BOT_ID}`, `{DEFAULT_ARBITER_BOT_ID}` (`arbiter.md`) automatically enters ONLY at bookends: Opening Scaffolding (Phase 1 architecture & CEO/PM alignment) and Closing Verification (`pressure-cooker`, `dogfood-qa`, and `meow-joy` remediation before your Executive Assessment & Closeout).\n\
             3. Hire missing specialists via `bot_coordinate(action=\"hire_bot\", missionId=\"{mission_id}\", ...)` only when the existing roster lacks required expertise.\n\
             4. Project phases & milestones auto-roll through strict exit gates; customize via `bot_coordinate(plan_phases)` if needed, and verify gates via `bot_coordinate(verify_phase_gate)`.\n\
             5. Do NOT interrupt the user for routine progress. Only call `bot_coordinate(action=\"raise_escalation\", missionId=\"{mission_id}\", ...)` when blocked by auth, permissions, external dependencies, mandate conflicts, or genuine ambiguity.\n\
             6. STRICT REPO-ONLY DOCS LAW: NEVER create, write, or commit internal coordination, harness, mission, executive order/commission/mandate, operational plan, arbiter, handoff, kanban, blackboard, swarm, or pressure-cooker dossier markdown files in the target repository. Keep ALL coordination artifacts inside internal runtime tools (`bot_coordinate` / Blackboard / external runtime dir). The ONLY docs you may create or edit in the repo are docs strictly about the repo itself.\n\n\
             {phase_roadmap}\n\
             {}",
            brief.rendered_markdown
        );

        let payload = BotJobPayload {
            bot_id: DEFAULT_CEO_BOT_ID.to_string(),
            title: format!("MAJO Auto-Pilot: {}", truncate_chars(trimmed, 56)),
            prompt: ceo_prompt,
            thread_id: format!("bot:{DEFAULT_CEO_BOT_ID}"),
            requires_gui: false,
            workspace_path,
            tags: vec!["autopilot".to_string(), "ceo".to_string(), mission_id.clone()],
            routine_id: None,
            repeat_interval_ms: None,
            handed_off_from_bot_id: Some("user".to_string()),
            mission_id: Some(mission_id.clone()),
            delegation_depth: 0,
            is_ceo_closeout: false,
            is_arbiter_gate: false,
            arbiter_slot: None,
            owned_files: Vec::new(),
            allowed_zones: Vec::new(),
            enforce_strict_scope: false,
            max_context_tokens: None,
            phase_id: Some("phase-1".to_string()),
            milestone_id: None,
            ..Default::default()
        };
        let job = self.dispatcher.enqueue_bot_job(payload, 10, 0, 2, None)?;

        let mission = AutopilotMission {
            id: mission_id.clone(),
            objective: trimmed.to_string(),
            status: AutopilotMissionStatus::Running,
            ceo_bot_id: DEFAULT_CEO_BOT_ID.to_string(),
            pm_bot_id: DEFAULT_PM_BOT_ID.to_string(),
            arbiter_bot_id: DEFAULT_ARBITER_BOT_ID.to_string(),
            hired_bot_ids: Vec::new(),
            active_job_ids: vec![job.id.clone()],
            completed_job_ids: Vec::new(),
            failed_job_ids: Vec::new(),
            escalation_ids: Vec::new(),
            docs_brief_hash: brief.digest,
            max_hired_bots: max_hired,
            max_delegation_depth: MAX_AUTOPILOT_DELEGATION_DEPTH,
            max_total_jobs: MAX_AUTOPILOT_JOBS_PER_MISSION,
            total_jobs_enqueued: 1,
            closeout_enqueued: false,
            parked_jobs: Vec::new(),
            handoff_ledger: Vec::new(),
            phase_plan: Some(phase_plan),
            arbiter_state: ArbiterTriangulationState::new_for_mission(
                now,
                brief.arbiter_doctrine_present,
            ),
            executive_state: MissionExecutiveState {
                recommended_weight: rec_weight,
                weight_reasons: rec_weight_reasons,
                ..Default::default()
            },
            executive_summary: None,
            created_at_ms: now,
            updated_at_ms: now,
        };

        let _ = self.blackboard.post_contract(
            DEFAULT_CEO_BOT_ID,
            "architecture",
            &format!("Auto-Pilot Mission {mission_id}"),
            &format!("Objective: {}", truncate_chars(trimmed, 240)),
            brief.matched_docs.into_iter().take(6).collect(),
        );

        {
            let mut st = lock_unpoison(&self.state);
            st.active_mission_id = Some(mission_id);
            st.missions.push(mission.clone());
            if st.missions.len() > MAX_AUTOPILOT_MISSIONS_HISTORY {
                let excess = st.missions.len() - MAX_AUTOPILOT_MISSIONS_HISTORY;
                st.missions.drain(0..excess);
            }
            self.store.save_snapshot(&st)?;
        }
        self.sync_project_roadmap_artifact(&mission.id);
        Ok((mission, job))
    }

    /// Dynamically hires & onboards a specialist bot grounded in `/docs` (`G21`, `G22`).
    pub fn hire_bot(
        &self,
        requester_bot_id: &str,
        req: HireBotRequest,
    ) -> Result<BotProfile, String> {
        // 1. Role-scoped hiring authority: only CEO, PM, or studio-main human may hire (`G21`).
        if requester_bot_id != "studio-main" {
            let requester = self.roster.get_bot(requester_bot_id).ok_or_else(|| {
                format!("AUTOPILOT_HIRE_DENIED_ROLE: Unknown requester bot '{requester_bot_id}'")
            })?;
            if !requester.tier.can_hire() {
                return Err(format!(
                    "AUTOPILOT_HIRE_DENIED_ROLE: Bot '{requester_bot_id}' (tier={:?}) lacks hiring authority; only Ceo or Pm bots may hire specialists.",
                    requester.tier
                ));
            }
        }

        if req.tier == BotHierarchyTier::Ceo {
            return Err(
                "AUTOPILOT_SINGLE_CEO_INVARIANT: Cannot hire another CEO; MAJO (`ceo-parent`) is the sole CEO."
                    .to_string(),
            );
        }
        if req.tier == BotHierarchyTier::Arbiter {
            return Err(
                "AUTOPILOT_SINGLE_ARBITER_INVARIANT: Cannot hire a counterfeit Arbiter; built-in `arbiter` is the sole sovereign Trust & Integrity authority."
                    .to_string(),
            );
        }

        let name = req.name.trim();
        let role = req.role.trim();
        if name.is_empty() || role.is_empty() {
            return Err("hire_bot requires non-empty 'name' and 'role'".to_string());
        }
        let slug = sanitize_bot_slug(name);
        // 2. Idempotent reuse if this specialist already exists (`G21`).
        if let Some(existing) = self.roster.get_bot(&slug) {
            return Ok(existing);
        }

        // 3. Enforce per-mission hired-bot ceiling (`G21`).
        let mission_id_resolved = {
            let st = lock_unpoison(&self.state);
            req.mission_id.clone().or_else(|| st.active_mission_id.clone())
        };
        if let Some(ref mid) = mission_id_resolved {
            let cap_hit = {
                let st = lock_unpoison(&self.state);
                st.missions
                    .iter()
                    .find(|m| m.id == *mid)
                    .map(|m| (m.hired_bot_ids.len(), m.max_hired_bots))
            };
            if let Some((cur, cap)) = cap_hit {
                if cur >= cap {
                    let _ = self.raise_escalation(
                        mid,
                        requester_bot_id,
                        EscalationGateKind::BudgetOrCapReached,
                        "Specialist Hiring Cap Reached",
                        &format!(
                            "Mission '{mid}' already hired {cur}/{cap} bots; cannot hire '{name}' without raising the org cap."
                        ),
                        Some("Approve higher specialist cap or reassign work to existing bots.".to_string()),
                    );
                    return Err(format!(
                        "AUTOPILOT_HIRE_CAP_REACHED: Mission '{mid}' reached max_hired_bots ({cur}/{cap}). Escalated to user."
                    ));
                }
            }
        }

        // 4. Synthesize deterministic `/docs` onboarding packet (`G22`).
        let brief = self
            .docs_grounder
            .build_brief(role, &req.skills, &req.owned_files);
        let reports_to = if req.tier == BotHierarchyTier::Pm {
            DEFAULT_CEO_BOT_ID.to_string()
        } else {
            DEFAULT_PM_BOT_ID.to_string()
        };
        let owned_str = if req.owned_files.is_empty() {
            "assigned via PM handoffs".to_string()
        } else {
            req.owned_files.join(", ")
        };
        let system_prompt = format!(
            "You are {name}, a sovereign specialist bot hired by `{requester_bot_id}` reporting to `{reports_to}`.\n\
             Role & Duties: {role}\n\
             Owned Files: {owned_str}\n\
             Coordination: Claim files with `bot_coordinate(claim_files)` before editing, post API/architecture contracts via `bot_coordinate(post_contract)`, and NEVER interrupt the user directly — report blockers to `{reports_to}` or escalate only hard auth/approval gates.\n\n\
             {}",
            brief.rendered_markdown
        );

        let now = now_ms();
        let profile = BotProfile {
            id: slug.clone(),
            name: name.to_string(),
            role: role.to_string(),
            system_prompt,
            tier: req.tier,
            reports_to: Some(reports_to),
            hired_by: Some(requester_bot_id.to_string()),
            mission_id: mission_id_resolved.clone(),
            avatar_symbol: "person.badge.plus".to_string(),
            accent_hex: "#72C7E8".to_string(),
            profile_id: "joyzoning-architect".to_string(),
            default_posture: ExecutionPosture::AcceptEdits,
            model_override: None,
            provider_override: None,
            workspace_path: req.workspace_path,
            skills: req.skills,
            allow_gui_control: req.allow_gui_control,
            paused: false,
            built_in: false,
            created_at_ms: now,
            updated_at_ms: now,
            routines: Vec::new(),
        };

        let saved = self.roster.upsert_bot(profile)?;
        let _ = self.blackboard.post_contract(
            requester_bot_id,
            "architecture",
            &format!("Onboarded Bot: {} ({})", saved.name, saved.id),
            &format!("Role: {role} | Docs brief digest: {}", brief.digest),
            req.owned_files,
        );

        if let Some(mid) = mission_id_resolved {
            let mut st = lock_unpoison(&self.state);
            if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                if !m.hired_bot_ids.contains(&saved.id) {
                    m.hired_bot_ids.push(saved.id.clone());
                }
                m.updated_at_ms = now;
                st.epoch = st.epoch.saturating_add(1);
                let _ = self.store.save_snapshot(&st);
            }
        }
        Ok(saved)
    }

    /// Produces a `/docs`-grounded PM handoff job with delegation depth & total-job bounds (`G21`, `G22`).
    pub fn pm_handoff(
        &self,
        from_bot_id: &str,
        req: PmHandoffRequest,
    ) -> Result<QueueJobRecord, String> {
        if req.delegation_depth >= MAX_AUTOPILOT_DELEGATION_DEPTH {
            return Err(format!(
                "AUTOPILOT_DELEGATION_DEPTH_EXCEEDED: Delegation depth {} reached hard ceiling {MAX_AUTOPILOT_DELEGATION_DEPTH}.",
                req.delegation_depth
            ));
        }
        let target = self
            .roster
            .get_bot(&req.target_bot_id)
            .ok_or_else(|| format!("Unknown handoff target bot '{}'", req.target_bot_id))?;
        if from_bot_id == target.id {
            return Err(format!(
                "AUTOPILOT_SELF_HANDOFF_DENIED: Bot '{from_bot_id}' cannot hand off a job to itself."
            ));
        }
        let guard_dec = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_handoff_brief(
            crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
            from_bot_id,
            &target.id,
            &req.prompt,
        );
        if guard_dec.verdict.is_blocked() {
            let prefix = if guard_dec.code == "PRAGMATISM_CEREMONY_BLOAT_BLOCKED" {
                "PM_HANDOFF_CEREMONY_BLOAT_REJECTED"
            } else {
                guard_dec.code.as_str()
            };
            return Err(format!("{prefix}: {}", guard_dec.reason));
        }
        if target.id == DEFAULT_CEO_BOT_ID {
            return Err(
                "AUTOPILOT_UPWARD_CEO_HANDOFF_DENIED: Do not delegate tasks upward to MAJO (`ceo-parent`); report blockers via raise_escalation or post results to post_contract."
                    .to_string(),
            );
        }
        if target.paused {
            return Err(format!(
                "AUTOPILOT_TARGET_BOT_PAUSED: Target bot '{}' is paused; pick another specialist or hire a new one.",
                target.id
            ));
        }

        let mission_id_resolved = {
            let st = lock_unpoison(&self.state);
            req.mission_id.clone().or_else(|| st.active_mission_id.clone())
        };
        if let Some(ref mid) = mission_id_resolved {
            let check = {
                let st = lock_unpoison(&self.state);
                st.missions
                    .iter()
                    .find(|m| m.id == *mid)
                    .map(|m| (m.status, m.total_jobs_enqueued, m.max_total_jobs))
            };
            if let Some((status, enqueued, max_jobs)) = check {
                if status != AutopilotMissionStatus::Running {
                    return Err(format!(
                        "AUTOPILOT_MISSION_NOT_RUNNING: Mission '{mid}' is currently {status:?}."
                    ));
                }
                if enqueued >= max_jobs {
                    let _ = self.raise_escalation(
                        mid,
                        from_bot_id,
                        EscalationGateKind::BudgetOrCapReached,
                        "Mission Job Budget Reached",
                        &format!("Mission '{mid}' reached {enqueued}/{max_jobs} delegated jobs."),
                        Some("Review Kanban progress and approve a follow-up mission if more work is needed.".to_string()),
                    );
                    return Err(format!(
                        "AUTOPILOT_JOB_CAP_REACHED: Mission '{mid}' reached max_total_jobs ({enqueued}/{max_jobs})."
                    ));
                }
            }
        }

        let arbiter_slot = self.validate_arbiter_bookend_handoff(
            mission_id_resolved.as_deref(),
            target.tier,
            req.phase_id.as_deref(),
        )?;
        let scope = self.validate_handoff_scope(
            mission_id_resolved.as_deref(),
            &target.id,
            target.tier,
            &req,
        )?;
        let (resolved_phase_id, resolved_milestone_id, phase_anchor) = self
            .validate_phase_and_context_gate(
                mission_id_resolved.as_deref(),
                req.phase_id.as_deref(),
                req.milestone_id.as_deref(),
                scope.max_context_tokens,
                scope.enforce_strict_write_scope,
            )?;
        // GEN-3 Executive Authority gate: fail closed on unapproved/stale plans & stamp lineage.
        let executive_lineage: Option<ExecutiveLineageRef> =
            if let Some(ref mid) = mission_id_resolved {
                let enforcement_active = lock_unpoison(&self.state)
                    .missions
                    .iter()
                    .find(|m| m.id == *mid)
                    .is_some_and(|m| m.executive_state.enforcement_active);
                if target.tier == BotHierarchyTier::Specialist {
                    // Section 6: On governed Substantial/Foundational missions, CEO delegates through PM
                    // rather than absorbing operational task decomposition directly.
                    if enforcement_active && from_bot_id == DEFAULT_CEO_BOT_ID {
                        let is_substantive = lock_unpoison(&self.state)
                            .missions
                            .iter()
                            .find(|m| m.id == *mid)
                            .is_some_and(|m| m.executive_state.recommended_weight.is_substantive());
                        if is_substantive && self.roster.get_bot(DEFAULT_PM_BOT_ID).is_some() {
                            return Err(format!(
                                "EXEC_DELEGATE_THROUGH_PM_REQUIRED: Mission '{mid}' is governed & substantive; CEO (`{DEFAULT_CEO_BOT_ID}`) must issue the Mandate to `{DEFAULT_PM_BOT_ID}` instead of dispatching specialists directly."
                            ));
                        }
                    }
                    if let Some(exec) = self.executive_governance() {
                        exec.validate_specialist_dispatch_gate(mid, enforcement_active)?
                    } else {
                        None
                    }
                } else if target.tier == BotHierarchyTier::Pm && enforcement_active {
                    if let Some(exec) = self.executive_governance() {
                        Some(exec.validate_pm_handoff_mandate(mid)?)
                    } else {
                        return Err(format!(
                            "EXEC_MANDATE_REQUIRED_FOR_PM: Mission '{mid}' enforces GEN-3 Executive Authority; ExecutiveGovernanceEngine is unavailable."
                        ));
                    }
                } else {
                    None
                }
            } else {
                None
            };
        let brief = self
            .docs_grounder
            .build_brief(&target.role, &target.skills, &scope.owned_files);
        let mut full_prompt = Self::format_strict_handoff_prompt(
            from_bot_id,
            &target.id,
            mission_id_resolved.as_deref(),
            &req,
            &scope,
            &brief,
        );
        if let Some(ref lin) = executive_lineage {
            let lineage_banner = format!(
                "[EXECUTIVE LINEAGE]\nMandate: `{}` | Digest: `{}` | EO: `{}` (v{}) | Commissions: [{}] | Plan: `{}`\n\
                 Protocol: Operate strictly within delegated authority. Do NOT redefine executive intent or acceptance criteria.\n",
                lin.mandate_id.as_deref().unwrap_or("-"),
                lin.mandate_digest
                    .as_deref()
                    .map(|d| &d[..d.len().min(16)])
                    .unwrap_or("-"),
                lin.executive_order_id.as_deref().unwrap_or("-"),
                lin.executive_order_version.unwrap_or(0),
                if lin.commission_ids.is_empty() {
                    "none".to_string()
                } else {
                    lin.commission_ids.join(", ")
                },
                lin.operational_plan_id.as_deref().unwrap_or("-"),
            );
            full_prompt = format!("{lineage_banner}\n{full_prompt}");
        }
        if let Some(anchor) = phase_anchor {
            full_prompt = format!("{anchor}\n\n{full_prompt}");
        }
        if let Some(ref mid) = mission_id_resolved {
            let mission_obj = lock_unpoison(&self.state)
                .missions
                .iter()
                .find(|m| m.id == *mid)
                .map(|m| m.objective.clone());
            if let Some(obj) = mission_obj {
                let goal_anchor = crate::plumbing::pragmatism_lexicon::format_immutable_goal_anchor(mid, &obj);
                full_prompt = format!("{goal_anchor}\n\n{full_prompt}");
            }
        }

        let mut tags = vec!["pm-handoff".to_string()];
        if let Some(ref mid) = mission_id_resolved {
            tags.push(mid.clone());
        }
        if let Some(ref pid) = resolved_phase_id {
            tags.push(pid.clone());
        }
        let handoff_title = req.title.clone();
        let payload = BotJobPayload {
            bot_id: target.id.clone(),
            title: req.title.clone(),
            prompt: full_prompt,
            thread_id: format!("bot:{}", target.id),
            requires_gui: req.requires_gui,
            workspace_path: req.workspace_path,
            tags,
            routine_id: None,
            repeat_interval_ms: None,
            handed_off_from_bot_id: Some(from_bot_id.to_string()),
            mission_id: mission_id_resolved.clone(),
            delegation_depth: req.delegation_depth,
            is_ceo_closeout: false,
            is_arbiter_gate: arbiter_slot.is_some(),
            arbiter_slot: arbiter_slot.map(|s| s.as_slug().to_string()),
            owned_files: scope.owned_files.clone(),
            allowed_zones: scope.allowed_zones.clone(),
            enforce_strict_scope: scope.enforce_strict_write_scope,
            max_context_tokens: Some(scope.max_context_tokens),
            phase_id: resolved_phase_id.clone(),
            milestone_id: resolved_milestone_id.clone(),
            executive_lineage: executive_lineage.clone(),
            ..Default::default()
        };
        let job = self
            .dispatcher
            .enqueue_bot_job(payload, req.priority, 0, 2, None)?;

        if let Some(mid) = mission_id_resolved {
            let now = now_ms();
            let ledger_id = format!("hof-{}-{}", job.id.chars().take(12).collect::<String>(), now % 10_000);
            let ctx_tokens = scope.max_context_tokens;
            let was_strict = scope.enforce_strict_write_scope;
            let owned_for_ms = scope.owned_files.clone();
            self.append_ledger_entry(
                &mid,
                HandoffLedgerEntry {
                    id: ledger_id,
                    mission_id: mid.clone(),
                    job_id: job.id.clone(),
                    phase_id: resolved_phase_id.clone(),
                    milestone_id: resolved_milestone_id.clone(),
                    from_bot_id: from_bot_id.to_string(),
                    target_bot_id: target.id.clone(),
                    title: req.title,
                    scope,
                    docs_brief_digest: brief.digest,
                    wiki_chapters: brief.wiki_chapters,
                    adrs: brief.adrs,
                    playbooks: brief.playbooks,
                    status: HandoffLedgerStatus::Active,
                    scope_violations: Vec::new(),
                    executive_lineage,
                    created_at_ms: now,
                    updated_at_ms: now,
                },
            );
            self.commit_phase_allocation(
                &mid,
                resolved_phase_id.as_deref(),
                resolved_milestone_id.as_deref(),
                &job.id,
                &target.id,
                &owned_for_ms,
                ctx_tokens,
                was_strict,
            );
            let mut st = lock_unpoison(&self.state);
            if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                m.active_job_ids.push(job.id.clone());
                m.total_jobs_enqueued = m.total_jobs_enqueued.saturating_add(1);
                m.updated_at_ms = now;
                st.epoch = st.epoch.saturating_add(1);
                let _ = self.store.save_snapshot(&st);
            }
            drop(st);
            // G90: Auto-spawn Arbiter Opening Scaffolding alongside PM at project kickoff (Phase 1 only).
            if target.tier == BotHierarchyTier::Pm {
                let _ = self.maybe_enqueue_arbiter_opening_gate(&mid, &handoff_title);
            }
        }
        Ok(job)
    }
}

fn sanitize_bot_slug(name: &str) -> String {
    let clean: String = name
        .trim()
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
        format!("specialist-{}", now_ms() % 100_000)
    } else {
        trimmed
    }
}

pub(crate) fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max_chars).collect::<String>())
    }
}
