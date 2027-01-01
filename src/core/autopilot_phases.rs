// [LAYER: CORE]
//! Auto-Rolling Project Phases, Milestone Ledger, Context-Budget Gate, and Exit-Gate Engine
//! (`G51`–`G56`) for [`AutopilotOrchestrator`](crate::core::autopilot_orchestrator::AutopilotOrchestrator).

use crate::core::autopilot_orchestrator::{truncate_chars, AutopilotOrchestrator};
use crate::domain::types::arbiter_types::ArbiterVerdict;
use crate::domain::types::autopilot_types::{AutopilotMissionStatus, EscalationGateKind};
use crate::domain::types::handoff_ledger_types::HandoffLedgerStatus;
use crate::domain::types::phase_types::PhaseStatus;
use crate::domain::types::project_phase_types::{MilestoneStatus, ProjectMilestone, ProjectPhase, ProjectPhasePlan, ProjectPhaseRollOutcome, DEFAULT_PHASE_CONTEXT_BUDGET_TOKENS, MAX_MILESTONES_PER_PHASE, MAX_PHASE_CONTEXT_BUDGET_TOKENS, MAX_PROJECT_PHASES, MIN_PHASE_CONTEXT_BUDGET_TOKENS};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};

pub(crate) type PhaseGateBinding = (Option<String>, Option<String>, Option<String>);

impl AutopilotOrchestrator {
    /// Returns the active (or specified) mission's auto-rolling `ProjectPhasePlan` (`G51`).
    pub fn phase_plan_snapshot(&self, mission_id: Option<&str>) -> Option<ProjectPhasePlan> {
        let st = lock_unpoison(&self.state);
        let target_id = mission_id
            .map(str::to_string)
            .or_else(|| st.active_mission_id.clone())?;
        st.missions
            .iter()
            .find(|m| m.id == target_id)
            .and_then(|m| m.phase_plan.clone())
    }

    fn require_pm_or_ceo(&self, requester_bot_id: &str) -> Result<(), String> {
        if requester_bot_id == "studio-main" || requester_bot_id == "user" {
            return Ok(());
        }
        let requester = self.roster.get_bot(requester_bot_id).ok_or_else(|| {
            format!("PM_LEDGER_PERMISSION_DENIED: Unknown requester '{requester_bot_id}'")
        })?;
        if !requester.tier.can_hire() {
            return Err(format!(
                "PM_LEDGER_PERMISSION_DENIED: Bot '{requester_bot_id}' cannot mutate project phases/milestones; only MAJO (CEO) or Project Manager may govern phases."
            ));
        }
        Ok(())
    }

    /// PM/CEO-only customization of a mission's auto-rolling phases, milestones, exit gates, and context budgets (`G51`).
    pub fn plan_project_phases(
        &self,
        requester_bot_id: &str,
        mission_id: Option<&str>,
        phases_json: &[Value],
        auto_roll_enabled: bool,
    ) -> Result<ProjectPhasePlan, String> {
        self.require_pm_or_ceo(requester_bot_id)?;
        if phases_json.is_empty() {
            return Err("plan_phases requires a non-empty 'phases' array".to_string());
        }
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let target_id = mission_id
            .map(str::to_string)
            .or_else(|| st.active_mission_id.clone())
            .ok_or_else(|| "No active mission for plan_phases".to_string())?;
        let Some(m) = st.missions.iter_mut().find(|m| m.id == target_id) else {
            return Err(format!("Unknown mission '{target_id}'"));
        };
        if m.status == AutopilotMissionStatus::Aborted {
            return Err(format!("Cannot plan phases on aborted mission '{target_id}'"));
        }
        // G60: Prevent clobbering active in-flight specialist handoffs when replacing phase_plan.
        if m.handoff_ledger
            .iter()
            .any(|e| e.status == HandoffLedgerStatus::Active && e.scope.enforce_strict_write_scope)
        {
            return Err(format!(
                "PM_PLAN_PHASES_ACTIVE_HANDOFFS: Mission '{target_id}' has active specialist handoffs in flight. Settle or cancel them before replacing the phase plan."
            ));
        }

        let mut phases = Vec::new();
        for (idx, raw) in phases_json.iter().take(MAX_PROJECT_PHASES).enumerate() {
            let p_idx = idx + 1;
            let id = raw
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| format!("phase-{p_idx}"));
            let title = raw
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| format!("Phase {p_idx}"));
            let objective = raw
                .get("objective")
                .or_else(|| raw.get("description"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| title.clone());
            let exit_gate = raw
                .get("exitGate")
                .or_else(|| raw.get("exitGateCriteria"))
                .or_else(|| raw.get("verification"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| "All phase milestones verified and tests green.".to_string());
            let requires_docs_sync = raw
                .get("requiresDocsSync")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let max_passes = raw
                .get("maxPasses")
                .and_then(Value::as_u64)
                .unwrap_or(3)
                .clamp(1, 5) as u32;
            let context_budget_tokens = raw
                .get("contextBudgetTokens")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(DEFAULT_PHASE_CONTEXT_BUDGET_TOKENS)
                .clamp(MIN_PHASE_CONTEXT_BUDGET_TOKENS, MAX_PHASE_CONTEXT_BUDGET_TOKENS);

            let mut milestones = Vec::new();
            if let Some(arr) = raw.get("milestones").and_then(Value::as_array) {
                for (m_idx, item) in arr.iter().take(MAX_MILESTONES_PER_PHASE).enumerate() {
                    let (mid, mtitle) = if let Some(s) = item.as_str() {
                        (format!("M{p_idx}.{}", m_idx + 1), s.trim().to_string())
                    } else {
                        let mid = item
                            .get("id")
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .map(|s| s.trim().to_string())
                            .unwrap_or_else(|| format!("M{p_idx}.{}", m_idx + 1));
                        let mtitle = item
                            .get("title")
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .map(|s| s.trim().to_string())
                            .unwrap_or_else(|| format!("Milestone {}", m_idx + 1));
                        (mid, mtitle)
                    };
                    if !mtitle.is_empty() {
                        milestones.push(ProjectMilestone {
                            id: mid,
                            title: mtitle,
                            status: MilestoneStatus::Pending,
                            owner_bot_id: None,
                            job_id: None,
                            owned_files: Vec::new(),
                            evidence: Vec::new(),
                            updated_at_ms: now,
                        });
                    }
                }
            }
            if milestones.is_empty() {
                milestones.push(ProjectMilestone {
                    id: format!("M{p_idx}.1"),
                    title: format!("Deliver {title}"),
                    status: MilestoneStatus::Pending,
                    owner_bot_id: None,
                    job_id: None,
                    owned_files: Vec::new(),
                    evidence: Vec::new(),
                    updated_at_ms: now,
                });
            }
            let is_first = phases.is_empty();
            phases.push(ProjectPhase {
                id,
                index: p_idx,
                title,
                objective,
                exit_gate_criteria: exit_gate,
                requires_docs_sync,
                status: if is_first { PhaseStatus::Active } else { PhaseStatus::Pending },
                pass_number: if is_first { 1 } else { 0 },
                max_passes,
                context_budget_tokens,
                allocated_context_tokens: 0,
                milestones,
                gate_evidence: Vec::new(),
                updated_at_ms: now,
            });
        }

        let plan = ProjectPhasePlan {
            plan_id: format!("pplan-{target_id}-{now}"),
            mission_id: target_id.clone(),
            auto_roll_enabled,
            total_rolls: 0,
            context_ledger_checkpoints: Vec::new(),
            phases,
            created_at_ms: now,
            updated_at_ms: now,
        };
        m.phase_plan = Some(plan.clone());
        m.updated_at_ms = now;
        st.epoch = st.epoch.saturating_add(1);
        self.store.save_snapshot(&st)?;
        drop(st);
        self.sync_project_roadmap_artifact(&target_id);

        let _ = self.blackboard.post_contract(
            requester_bot_id,
            "architecture",
            &format!("Auto-Rolling Phase Plan Updated ({target_id})"),
            &format!("{} phases configured (auto_roll={auto_roll_enabled}).", plan.phases.len()),
            Vec::new(),
        );
        Ok(plan)
    }

    /// Validates `G53` (`PM_PHASE_GATE_LOCKED`) & `G54` (`PM_CONTEXT_BUDGET_EXCEEDED`) before a PM handoff is enqueued.
    /// Returns `(resolved_phase_id, resolved_milestone_id, active_phase_anchor_banner)`.
    pub(crate) fn validate_phase_and_context_gate(
        &self,
        mission_id: Option<&str>,
        requested_phase_id: Option<&str>,
        requested_milestone_id: Option<&str>,
        handoff_context_tokens: usize,
        enforce_strict: bool,
    ) -> Result<PhaseGateBinding, String> {
        let Some(mid) = mission_id else {
            return Ok((
                requested_phase_id.map(str::to_string),
                requested_milestone_id.map(str::to_string),
                None,
            ));
        };
        let st = lock_unpoison(&self.state);
        let Some(plan) = st
            .missions
            .iter()
            .find(|m| m.id == mid)
            .and_then(|m| m.phase_plan.as_ref())
        else {
            return Ok((
                requested_phase_id.map(str::to_string),
                requested_milestone_id.map(str::to_string),
                None,
            ));
        };
        let Some(active) = plan.active_phase() else {
            if enforce_strict {
                return Err(format!(
                    "PM_PHASE_GATE_LOCKED: Mission '{mid}' has no active phase (plan completed or failed)."
                ));
            }
            return Ok((None, None, None));
        };

        if let Some(req_pid) = requested_phase_id.map(str::trim).filter(|s| !s.is_empty()) {
            if req_pid != active.id {
                return Err(format!(
                    "PM_PHASE_GATE_LOCKED: Requested phase '{req_pid}' is locked; active phase is '{}' ({}). Pass the active phase gate first.",
                    active.id, active.title
                ));
            }
        }
        let resolved_ms = if let Some(req_ms) = requested_milestone_id.map(str::trim).filter(|s| !s.is_empty()) {
            let Some(ms) = active.milestones.iter().find(|m| m.id == req_ms) else {
                return Err(format!(
                    "PM_MILESTONE_NOT_FOUND: Milestone '{req_ms}' does not belong to active phase '{}'.",
                    active.id
                ));
            };
            // G63: Never waste tokens re-dispatching an already-completed milestone!
            if ms.status == MilestoneStatus::Completed {
                return Err(format!(
                    "PM_MILESTONE_ALREADY_COMPLETED: Milestone '{req_ms}' in phase '{}' is already completed.",
                    active.id
                ));
            }
            Some(req_ms.to_string())
        } else {
            // G63: Prefer the first unclaimed Pending milestone before falling back to InProgress.
            active
                .milestones
                .iter()
                .find(|m| m.status == MilestoneStatus::Pending)
                .or_else(|| active.milestones.iter().find(|m| m.status == MilestoneStatus::InProgress))
                .map(|m| m.id.clone())
        };

        // G54: Enforce phase-level context budget ceiling for strict specialist assignments.
        if enforce_strict {
            let projected = active.allocated_context_tokens.saturating_add(handoff_context_tokens);
            if projected > active.context_budget_tokens {
                return Err(format!(
                    "PM_CONTEXT_BUDGET_EXCEEDED: Active phase '{}' allocated {} + {} = {} tokens > budget {} tokens. Wait for active handoffs to settle or lower maxContextTokens.",
                    active.id,
                    active.allocated_context_tokens,
                    handoff_context_tokens,
                    projected,
                    active.context_budget_tokens
                ));
            }
        }

        let anchor = plan.active_phase_anchor(resolved_ms.as_deref());
        Ok((Some(active.id.clone()), resolved_ms, anchor))
    }

    /// Commits a handoff's context reservation & binds its milestone to `InProgress` (`G52`, `G54`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn commit_phase_allocation(
        &self,
        mission_id: &str,
        phase_id: Option<&str>,
        milestone_id: Option<&str>,
        job_id: &str,
        target_bot_id: &str,
        owned_files: &[String],
        handoff_context_tokens: usize,
        enforce_strict: bool,
    ) {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) {
            if let Some(plan) = m.phase_plan.as_mut() {
                let target_phase = match phase_id {
                    Some(pid) => plan.phases.iter_mut().find(|p| p.id == pid),
                    None => plan.active_phase_mut(),
                };
                if let Some(p) = target_phase {
                    if enforce_strict {
                        p.allocated_context_tokens = p
                            .allocated_context_tokens
                            .saturating_add(handoff_context_tokens);
                    }
                    if let Some(ms_id) = milestone_id {
                        if let Some(ms) = p.milestones.iter_mut().find(|ms| ms.id == ms_id) {
                            if ms.status == MilestoneStatus::Pending {
                                ms.status = MilestoneStatus::InProgress;
                            }
                            ms.owner_bot_id = Some(target_bot_id.to_string());
                            ms.job_id = Some(job_id.to_string());
                            if !owned_files.is_empty() {
                                ms.owned_files = owned_files.to_vec();
                            }
                            ms.updated_at_ms = now;
                        }
                    }
                    p.updated_at_ms = now;
                    plan.updated_at_ms = now;
                    st.epoch = st.epoch.saturating_add(1);
                    let _ = self.store.save_snapshot(&st);
                }
            }
        }
        drop(st);
        self.sync_project_roadmap_artifact(mission_id);
    }

    /// Auto-updates milestone state, releases phase context tokens, and auto-rolls the phase
    /// when all milestones in the active phase settle cleanly (`G51`, `G52`).
    pub(crate) fn settle_phase_on_job_completion(
        &self,
        mission_id: &str,
        job_id: &str,
        succeeded: bool,
        summary: &str,
    ) {
        let now = now_ms();
        let bb_drift = self.blackboard.snapshot().code_mutations_since_doc_sync;
        let mut rolled_notice: Option<(String, String)> = None;
        {
            let mut st = lock_unpoison(&self.state);
            let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) else {
                return;
            };
            let ledger_info = m.handoff_ledger.iter().find(|e| e.job_id == job_id).map(|e| {
                (
                    e.phase_id.clone(),
                    e.milestone_id.clone(),
                    e.scope.max_context_tokens,
                    e.scope.enforce_strict_write_scope,
                )
            });
            let Some((phase_id, milestone_id, ctx_tokens, was_strict)) = ledger_info else {
                return;
            };
            let phase_has_violations = phase_id.as_deref().is_some_and(|pid| {
                m.handoff_ledger
                    .iter()
                    .any(|e| e.phase_id.as_deref() == Some(pid) && !e.scope_violations.is_empty())
            });
            let Some(plan) = m.phase_plan.as_mut() else {
                return;
            };
            if let Some(pid) = phase_id.as_deref() {
                if let Some(p) = plan.phases.iter_mut().find(|p| p.id == pid) {
                    if was_strict {
                        p.allocated_context_tokens =
                            p.allocated_context_tokens.saturating_sub(ctx_tokens);
                    }
                    if let Some(ms_id) = milestone_id.as_deref() {
                        if let Some(ms) = p.milestones.iter_mut().find(|ms| ms.id == ms_id) {
                            ms.status = if succeeded {
                                MilestoneStatus::Completed
                            } else {
                                MilestoneStatus::Failed
                            };
                            let ev = truncate_chars(summary.trim(), 160);
                            if !ev.is_empty() && ms.evidence.len() < 8 {
                                ms.evidence.push(ev);
                            }
                            ms.updated_at_ms = now;
                        }
                    }
                    p.updated_at_ms = now;
                }
            }
            let can_auto_roll = succeeded
                && plan.auto_roll_enabled
                && !phase_has_violations
                && plan.active_phase().is_some_and(|p| {
                    p.all_milestones_satisfied() && (!p.requires_docs_sync || bb_drift == 0)
                });
            if can_auto_roll {
                let outcome = plan.verify_active_phase(
                    true,
                    "All phase milestones completed cleanly (auto-rolled)",
                    now,
                );
                if let ProjectPhaseRollOutcome::AdvancedToNextPhase {
                    completed_phase_id,
                    next_phase_id,
                } = outcome
                {
                    rolled_notice = Some((completed_phase_id, next_phase_id));
                }
            }
            plan.updated_at_ms = now;
            m.updated_at_ms = now;
            st.epoch = st.epoch.saturating_add(1);
            let _ = self.store.save_snapshot(&st);
        }
        self.sync_project_roadmap_artifact(mission_id);
        if let Some((from_p, to_p)) = rolled_notice {
            let _ = self.blackboard.post_contract(
                "project-manager",
                "architecture",
                &format!("Auto-Rolled Phase: {from_p} -> {to_p}"),
                &format!("Mission `{mission_id}` completed all milestones in `{from_p}` and auto-rolled to `{to_p}`."),
                Vec::new(),
            );
        }
    }

    /// PM/CEO-only explicit milestone update; auto-rolls phase if all milestones complete (`G52`).
    pub fn update_milestone(
        &self,
        requester_bot_id: &str,
        mission_id: Option<&str>,
        phase_id: Option<&str>,
        milestone_id: &str,
        status: MilestoneStatus,
        evidence: &str,
    ) -> Result<(ProjectPhasePlan, Option<ProjectPhaseRollOutcome>), String> {
        self.require_pm_or_ceo(requester_bot_id)?;
        let now = now_ms();
        let bb_drift = self.blackboard.snapshot().code_mutations_since_doc_sync;
        let mut st = lock_unpoison(&self.state);
        let target_id = mission_id
            .map(str::to_string)
            .or_else(|| st.active_mission_id.clone())
            .ok_or_else(|| "No active mission for update_milestone".to_string())?;
        let Some(m) = st.missions.iter_mut().find(|m| m.id == target_id) else {
            return Err(format!("Unknown mission '{target_id}'"));
        };
        let active_pid = m
            .phase_plan
            .as_ref()
            .and_then(|pl| pl.active_phase())
            .map(|p| p.id.clone());
        let phase_has_violations = active_pid.as_deref().is_some_and(|pid| {
            m.handoff_ledger
                .iter()
                .any(|e| e.phase_id.as_deref() == Some(pid) && !e.scope_violations.is_empty())
        });
        let Some(plan) = m.phase_plan.as_mut() else {
            return Err(format!("Mission '{target_id}' has no phase plan"));
        };
        let target_phase = match phase_id {
            Some(pid) => plan.phases.iter_mut().find(|p| p.id == pid),
            None => plan.active_phase_mut(),
        }
        .ok_or_else(|| "No matching or active phase found".to_string())?;
        let Some(ms) = target_phase.milestones.iter_mut().find(|ms| ms.id == milestone_id) else {
            return Err(format!(
                "PM_MILESTONE_NOT_FOUND: Unknown milestone '{milestone_id}' in phase '{}'",
                target_phase.id
            ));
        };
        ms.status = status;
        let ev = truncate_chars(evidence.trim(), 160);
        if !ev.is_empty() && ms.evidence.len() < 8 {
            ms.evidence.push(ev);
        }
        ms.updated_at_ms = now;
        target_phase.updated_at_ms = now;

        let mut roll_outcome = None;
        let can_auto_roll = plan.auto_roll_enabled
            && !phase_has_violations
            && plan.active_phase().is_some_and(|p| {
                p.all_milestones_satisfied() && (!p.requires_docs_sync || bb_drift == 0)
            });
        if can_auto_roll {
            roll_outcome = Some(plan.verify_active_phase(
                true,
                "All milestones satisfied via PM update_milestone (auto-rolled)",
                now,
            ));
        }
        plan.updated_at_ms = now;
        let out = plan.clone();
        m.updated_at_ms = now;
        st.epoch = st.epoch.saturating_add(1);
        self.store.save_snapshot(&st)?;
        drop(st);
        self.sync_project_roadmap_artifact(&target_id);
        Ok((out, roll_outcome))
    }

    /// PM/CEO-only explicit exit-gate verification on the active phase (`G51`, `G56`).
    pub fn verify_phase_gate(
        &self,
        requester_bot_id: &str,
        mission_id: Option<&str>,
        passed: bool,
        evidence: &str,
    ) -> Result<(ProjectPhasePlan, ProjectPhaseRollOutcome), String> {
        self.require_pm_or_ceo(requester_bot_id)?;
        let now = now_ms();
        let bb = self.blackboard.snapshot();
        let mut escalate_exhausted: Option<(String, String, u32)> = None;
        let (out_plan, outcome, target_id) = {
            let mut st = lock_unpoison(&self.state);
            let target_id = mission_id
                .map(str::to_string)
                .or_else(|| st.active_mission_id.clone())
                .ok_or_else(|| "No active mission for verify_phase_gate".to_string())?;
            let Some(m) = st.missions.iter_mut().find(|m| m.id == target_id) else {
                return Err(format!("Unknown mission '{target_id}'"));
            };
            let active_meta = m
                .phase_plan
                .as_ref()
                .and_then(|pl| pl.active_phase())
                .map(|p| (p.id.clone(), p.requires_docs_sync));
            let Some((active_pid, requires_docs_sync)) = active_meta else {
                return Err(format!("Mission '{target_id}' has no active phase to verify"));
            };
            if passed && requires_docs_sync && bb.code_mutations_since_doc_sync > 0 {
                return Err(format!(
                    "PM_PHASE_GATE_DOCS_DRIFT: Phase '{active_pid}' requires synchronized docs, but Blackboard reports {} un-synced code mutation(s). Run docs-check and call bot_coordinate(mark_docs_synced) first.",
                    bb.code_mutations_since_doc_sync
                ));
            }
            let has_violations = m
                .handoff_ledger
                .iter()
                .any(|e| e.phase_id.as_deref() == Some(active_pid.as_str()) && !e.scope_violations.is_empty());
            if passed && has_violations && !evidence.to_ascii_lowercase().contains("waived") {
                return Err(format!(
                    "PM_PHASE_GATE_SCOPE_VIOLATIONS: Phase '{active_pid}' has recorded PM scope violations. Remediate or include explicit 'waived' justification in evidence."
                ));
            }
            if passed
                && requires_docs_sync
                && matches!(
                    m.arbiter_state.closing_status,
                    ArbiterVerdict::Blocked | ArbiterVerdict::Remediating
                )
            {
                return Err(format!(
                    "PM_PHASE_GATE_ARBITER_BLOCKED: Phase '{active_pid}' cannot pass while Arbiter closing gate is {:?}. Resolve Arbiter QA/MEOW-JOY findings and obtain arbiter_signoff first.",
                    m.arbiter_state.closing_status
                ));
            }
            let plan = m.phase_plan.as_mut().unwrap();
            let outcome = plan.verify_active_phase(passed, evidence, now);
            if let ProjectPhaseRollOutcome::ExhaustedPasses {
                ref phase_id,
                max_passes,
            } = outcome
            {
                escalate_exhausted = Some((target_id.clone(), phase_id.clone(), max_passes));
            }
            let cloned = plan.clone();
            m.updated_at_ms = now;
            st.epoch = st.epoch.saturating_add(1);
            self.store.save_snapshot(&st)?;
            (cloned, outcome, target_id)
        };
        self.sync_project_roadmap_artifact(&target_id);

        if let Some((mid, pid, max_p)) = escalate_exhausted {
            let _ = self.raise_escalation(
                &mid,
                requester_bot_id,
                EscalationGateKind::RepeatedFailure,
                &format!("Phase '{pid}' exhausted {max_p} remediation passes"),
                evidence,
                Some("Inspect phase gate failure evidence and adjust plan or scope.".to_string()),
            );
        } else if let ProjectPhaseRollOutcome::AdvancedToNextPhase {
            ref completed_phase_id,
            ref next_phase_id,
        } = outcome
        {
            let _ = self.blackboard.post_contract(
                requester_bot_id,
                "architecture",
                &format!("Phase Gate Passed: {completed_phase_id} -> {next_phase_id}"),
                &format!("Mission `{target_id}` verified gate: {}", truncate_chars(evidence, 180)),
                Vec::new(),
            );
        }
        Ok((out_plan, outcome))
    }

    /// Dispatches `bot_coordinate` phase actions (`phase_status`, `plan_phases`, `update_milestone`, `verify_phase_gate`).
    pub fn dispatch_phase_coordinate_action(
        &self,
        bot_id: &str,
        action: &str,
        args: &Map<String, Value>,
    ) -> Result<(Value, bool), String> {
        let mission_id = args.get("missionId").and_then(Value::as_str);
        match action {
            "phase_status" => {
                let Some(plan) = self.phase_plan_snapshot(mission_id) else {
                    return Ok((json!({ "ok": true, "phasePlan": Value::Null, "roadmapMarkdown": "" }), false));
                };
                let roadmap = plan.render_roadmap_markdown();
                Ok((json!({ "ok": true, "phasePlan": plan, "roadmapMarkdown": roadmap }), false))
            }
            "plan_phases" => {
                let phases = args
                    .get("phases")
                    .and_then(Value::as_array)
                    .ok_or("plan_phases requires 'phases' array")?;
                let auto_roll = args.get("autoRoll").and_then(Value::as_bool).unwrap_or(true);
                let plan = self.plan_project_phases(bot_id, mission_id, phases, auto_roll)?;
                let roadmap = plan.render_roadmap_markdown();
                Ok((json!({ "ok": true, "phasePlan": plan, "roadmapMarkdown": roadmap }), false))
            }
            "update_milestone" => {
                let phase_id = args.get("phaseId").and_then(Value::as_str);
                let milestone_id = args
                    .get("milestoneId")
                    .and_then(Value::as_str)
                    .ok_or("update_milestone requires 'milestoneId'")?;
                let status_raw = args.get("status").and_then(Value::as_str).unwrap_or("completed");
                let status = MilestoneStatus::from_slug(status_raw)
                    .ok_or_else(|| format!("Invalid milestone status '{status_raw}'"))?;
                let evidence = args
                    .get("evidence")
                    .or_else(|| args.get("summary"))
                    .and_then(Value::as_str)
                    .unwrap_or("Milestone verified");
                let (plan, roll) =
                    self.update_milestone(bot_id, mission_id, phase_id, milestone_id, status, evidence)?;
                Ok((json!({ "ok": true, "phasePlan": plan, "rollOutcome": roll }), false))
            }
            "verify_phase_gate" => {
                let passed = args.get("passed").and_then(Value::as_bool).unwrap_or(true);
                let evidence = args
                    .get("evidence")
                    .or_else(|| args.get("summary"))
                    .and_then(Value::as_str)
                    .unwrap_or("Phase exit gate verified");
                let (plan, outcome) = self.verify_phase_gate(bot_id, mission_id, passed, evidence)?;
                Ok((json!({ "ok": true, "phasePlan": plan, "outcome": outcome }), false))
            }
            other => Err(format!("Unknown phase action '{other}'")),
        }
    }

    /// Atomically renders and persists the `/docs`-style `.heav3ns/bots/PROJECT_ROADMAP.md`
    /// combining auto-rolling phases, milestones, checkpoints, and the PM Handoff Ledger (`G62`).
    pub(crate) fn sync_project_roadmap_artifact(&self, mission_id: &str) {
        let maybe_md = {
            let st = lock_unpoison(&self.state);
            st.missions.iter().find(|m| m.id == mission_id).and_then(|m| {
                let mut md = m.phase_plan.as_ref()?.render_roadmap_markdown();
                md.push_str("## PM Handoff & Context Ledger\n\n");
                if m.handoff_ledger.is_empty() {
                    md.push_str("_No specialist handoffs dispatched yet._\n");
                } else {
                    md.push_str("| Handoff | Phase / Milestone | Bot | Status | Context Budget | Owned Files | Violations |\n");
                    md.push_str("| :--- | :--- | :--- | :--- | :--- | :--- | :--- |\n");
                    for e in &m.handoff_ledger {
                        let pm_ref = format!(
                            "{} / {}",
                            e.phase_id.as_deref().unwrap_or("-"),
                            e.milestone_id.as_deref().unwrap_or("-")
                        );
                        let files = if e.scope.owned_files.is_empty() {
                            "planning".to_string()
                        } else {
                            e.scope.owned_files.join(", ")
                        };
                        md.push_str(&format!(
                            "| `{}` | `{}` | `{}` | `{:?}` | `{} tok` | `{}` | `{}` |\n",
                            e.id,
                            pm_ref,
                            e.target_bot_id,
                            e.status,
                            e.scope.max_context_tokens,
                            files,
                            e.scope_violations.len()
                        ));
                    }
                }
                md.push_str(&m.arbiter_state.render_roadmap_section());
                Some(md)
            })
        };
        if let Some(md) = maybe_md {
            let _ = self.store.save_roadmap_markdown(&md);
        }
    }
}
