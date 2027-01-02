// [LAYER: CORE]
//! Tool dispatch & Autopilot synchronization adapter for the GEN-3 Executive Authority Engine:
//! - Parses structured JSON payloads for all 12 executive `bot_coordinate` actions
//! - Keeps `AutopilotMission.executive_state` synchronized with the tamper-evident directive ledger
//! - Latches `enforcement_active = true` as a one-way ratchet whenever executive governance begins
//! - Routes `Remediate` assessments back to PM & blocks `pm_codify_law` EO/Commission impersonation.

use crate::core::autopilot_orchestrator::AutopilotOrchestrator;
use crate::core::executive_governance::{
    DeliberationRequest, ExecutiveGovernanceEngine, IssueCommissionRequest, IssueMandateRequest,
    IssueOrderRequest,
};
use crate::core::executive_governance_ops::{SubmitAssessmentRequest, SubmitOperationalPlanRequest};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::autopilot_types::{
    DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID, EscalationGateKind,
};
use crate::domain::types::bot_types::BotJobPayload;
use crate::domain::types::executive_ledger_types::CriterionEvaluation;
use crate::domain::types::executive_mandate_types::ExecutiveDisposition;
use crate::domain::types::executive_types::{
    CommissionCadence, DeliberationDecision, DirectiveWeight, ExecutiveCriterion,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::sync::Arc;

impl AutopilotOrchestrator {
    /// Attaches the persistent `ExecutiveGovernanceEngine` (strict DIP composition from `engine_state`)
    /// and immediately reconciles persisted mission executive states against live directives so
    /// crashes/restarts never lose stale-mandate or plan-status visibility.
    pub fn attach_executive_governance(&self, exec: Arc<ExecutiveGovernanceEngine>) {
        {
            let mut slot = lock_unpoison(&self.executive);
            *slot = Some(exec);
        }
        self.reconcile_executive_state();
    }

    /// Synchronizes every mission's `executive_state` (`mandate_stale`, `pm_plan_status`,
    /// `active_mandate_digest`) against the authoritative `ExecutiveGovernanceEngine`.
    pub fn reconcile_executive_state(&self) -> usize {
        let Some(exec) = self.executive_governance() else {
            return 0;
        };
        let ex_snap = exec.snapshot();
        let mut changed = 0usize;
        let mut st = lock_unpoison(&self.state);
        for m in &mut st.missions {
            let Some(ref mid) = m.executive_state.active_mandate_id.clone() else {
                continue;
            };
            let Some(mandate) = ex_snap.mandates.iter().find(|md| md.id == *mid) else {
                continue;
            };
            let closed_by_assessment = ex_snap.assessments.iter().any(|a| {
                a.mission_id == m.id
                    && a.mandate_id == mandate.id
                    && a.disposition == ExecutiveDisposition::Close
            });
            let stale = (!mandate.active
                && !closed_by_assessment
                && m.status == crate::domain::types::autopilot_types::AutopilotMissionStatus::Running)
                || {
                    let order_stale = !closed_by_assessment
                        && mandate.order_id.as_deref().is_some_and(|oid| {
                            !ex_snap.orders.iter().any(|o| {
                                o.id == oid
                                    && o.status.is_live()
                                    && Some(o.version) == mandate.order_version
                            })
                        });
                    let comm_stale = !closed_by_assessment
                        && mandate.commission_versions.iter().any(|(cid, ver)| {
                            !ex_snap.commissions.iter().any(|c| {
                                c.id == *cid && c.status.is_live() && c.version == *ver
                            })
                        });
                    order_stale || comm_stale
                };
            let latest_plan_status = ex_snap
                .operational_plans
                .iter()
                .rev()
                .find(|p| p.mission_id == m.id && p.mandate_id == mandate.id)
                .map(|p| p.status);
            if m.executive_state.mandate_stale != stale
                || m.executive_state.pm_plan_status != latest_plan_status
                || m.executive_state.active_mandate_digest.as_deref()
                    != Some(mandate.mandate_digest.as_str())
            {
                m.executive_state.mandate_stale = stale;
                m.executive_state.pm_plan_status = latest_plan_status;
                m.executive_state.active_mandate_digest = Some(mandate.mandate_digest.clone());
                m.updated_at_ms = now_ms();
                changed += 1;
            }
        }
        if changed > 0 {
            st.epoch = st.epoch.saturating_add(1);
            let _ = self.store.save_snapshot(&st);
        }
        changed
    }

    pub fn executive_governance(&self) -> Option<Arc<ExecutiveGovernanceEngine>> {
        lock_unpoison(&self.executive).clone()
    }

    /// Fail-closed gate preventing `handoff_job` side-doors from bypassing active executive
    /// mandates or unapproved PM Operational Plans, returning lineage to stamp on the job.
    pub fn check_handoff_job_executive_gate(
        &self,
        mission_id: &str,
    ) -> Result<Option<crate::domain::types::executive_ledger_types::ExecutiveLineageRef>, String> {
        let enforcement_active = lock_unpoison(&self.state)
            .missions
            .iter()
            .find(|m| m.id == mission_id)
            .is_some_and(|m| m.executive_state.enforcement_active);
        match self.executive_governance() {
            Some(exec) => exec.validate_specialist_dispatch_gate(mission_id, enforcement_active),
            None => Ok(None),
        }
    }

    /// Starts a mission with explicit GEN-3 Executive Authority enforcement locked ON from tick 0.
    pub fn start_mission_governed(
        &self,
        objective: &str,
        workspace_path: Option<String>,
        max_hired_bots: Option<usize>,
        weight_override: Option<DirectiveWeight>,
    ) -> Result<(crate::domain::types::autopilot_types::AutopilotMission, crate::domain::types::queue_job_types::QueueJobRecord), String> {
        let (mut mission, job) = self.start_mission(objective, workspace_path, max_hired_bots)?;
        {
            let mut st = lock_unpoison(&self.state);
            if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission.id) {
                m.executive_state.enforcement_active = true;
                if let Some(w) = weight_override {
                    m.executive_state.recommended_weight = w;
                    m.executive_state
                        .weight_reasons
                        .push("explicit_governed_start".to_string());
                }
                m.updated_at_ms = now_ms();
                mission = m.clone();
                st.epoch = st.epoch.saturating_add(1);
                let _ = self.store.save_snapshot(&st);
            }
        }
        Ok((mission, job))
    }

    /// Dispatches all GEN-3 Executive Authority `bot_coordinate` actions and synchronizes mission state.
    pub fn dispatch_executive_coordinate_action(
        &self,
        bot_id: &str,
        action: &str,
        args: &Map<String, Value>,
    ) -> Option<Result<(Value, bool), String>> {
        match action {
            "ceo_inspect_directives"
            | "ceo_deliberate"
            | "issue_executive_order"
            | "amend_executive_order"
            | "issue_commission"
            | "amend_commission"
            | "issue_mandate"
            | "pm_submit_operational_plan"
            | "ceo_review_operational_plan"
            | "submit_executive_assessment"
            | "executive_status"
            | "executive_audit" => {}
            _ => return None,
        }
        Some(self.exec_action_inner(bot_id, action, args))
    }

    fn exec_action_inner(
        &self,
        bot_id: &str,
        action: &str,
        args: &Map<String, Value>,
    ) -> Result<(Value, bool), String> {
        let exec = self
            .executive_governance()
            .ok_or("ExecutiveGovernanceEngine is not attached to this AutopilotOrchestrator")?;
        // Fail-closed authorization BEFORE parsing any mission/entity args (prevents oracle leakage!).
        match action {
            "ceo_deliberate"
            | "issue_executive_order"
            | "amend_executive_order"
            | "issue_commission"
            | "amend_commission"
            | "issue_mandate"
            | "ceo_review_operational_plan"
            | "submit_executive_assessment" => exec.require_ceo_authority(bot_id, action)?,
            "pm_submit_operational_plan" => exec.require_pm_authority(bot_id, action)?,
            _ => {}
        }
        let mission_id = args
            .get("missionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| lock_unpoison(&self.state).active_mission_id.clone());

        match action {
            "executive_status" => {
                let snap = exec.snapshot();
                let mission_exec = mission_id.as_deref().and_then(|mid| {
                    lock_unpoison(&self.state)
                        .missions
                        .iter()
                        .find(|m| m.id == mid)
                        .map(|m| m.executive_state.clone())
                });
                Ok((
                    json!({
                        "ok": true,
                        "epoch": snap.epoch,
                        "ledgerChainHash": snap.ledger_chain_hash,
                        "activeOrders": snap.orders.iter().filter(|o| o.status.is_live()).collect::<Vec<_>>(),
                        "activeCommissions": snap.commissions.iter().filter(|c| c.status.is_live()).collect::<Vec<_>>(),
                        "activeMandates": snap.mandates.iter().filter(|m| m.active).collect::<Vec<_>>(),
                        "operationalPlans": snap.operational_plans.iter().rev().take(16).collect::<Vec<_>>(),
                        "recentAssessments": snap.assessments.iter().rev().take(12).collect::<Vec<_>>(),
                        "missionExecutiveState": mission_exec,
                    }),
                    false,
                ))
            }
            "executive_audit" => Ok((exec.verify_ledger_integrity(), false)),
            "ceo_inspect_directives" => {
                let objective = args
                    .get("objective")
                    .or_else(|| args.get("intendedOutcome"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let zones = str_vec(args, "affectedZones");
                let report = exec.inspect_directives(bot_id, objective, &zones);
                if let (Some(mid), Some(ep)) = (
                    mission_id.as_deref(),
                    report.get("registryEpoch").and_then(Value::as_u64),
                ) {
                    let mut st = lock_unpoison(&self.state);
                    if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                        m.executive_state.last_inspected_registry_epoch = Some(ep);
                        m.updated_at_ms = now_ms();
                        let _ = self.store.save_snapshot(&st);
                    }
                }
                Ok((report, false))
            }
            "ceo_deliberate" => {
                let mid = mission_id.ok_or("ceo_deliberate requires 'missionId' or active mission")?;
                let decision = args
                    .get("decision")
                    .and_then(Value::as_str)
                    .and_then(DeliberationDecision::from_slug)
                    .ok_or("ceo_deliberate requires valid 'decision' (apply_existing|amend_order|amend_commission|issue_order|issue_commission|issue_both|escalate_to_founder)")?;
                let weight = args
                    .get("weight")
                    .and_then(Value::as_str)
                    .map(DirectiveWeight::from_slug)
                    .unwrap_or(DirectiveWeight::Substantial);
                let delib = exec.record_deliberation(
                    bot_id,
                    DeliberationRequest {
                        mission_id: mid.clone(),
                        registry_epoch_inspected: req_epoch(args)?,
                        weight,
                        intended_outcome: opt_str(args, "intendedOutcome")
                            .or_else(|| opt_str(args, "objective"))
                            .ok_or("Missing required non-empty string field 'intendedOutcome'")?,
                        governing_direction_summary: req_str(args, "governingDirectionSummary")?,
                        existing_directives_sufficient: args
                            .get("existingDirectivesSufficient")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        conflicts_or_gaps: str_vec(args, "conflictsOrGaps"),
                        new_direction_needed: args
                            .get("newDirectionNeeded")
                            .and_then(Value::as_bool)
                            .unwrap_or(true),
                        authority_and_constraints: str_vec(args, "authorityAndConstraints"),
                        delegation_scope: req_str(args, "delegationScope")?,
                        decision,
                        cited_directive_ids: str_vec(args, "citedDirectiveIds"),
                    },
                )?;
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                    // Only latch GEN-3 mandate enforcement ON for substantive undertakings or active
                    // directive mutations — never trap a `routine` + `apply_existing` deliberation.
                    if delib.weight.is_substantive()
                        || !matches!(delib.decision, DeliberationDecision::ApplyExisting)
                    {
                        m.executive_state.enforcement_active = true;
                    }
                    m.executive_state.latest_deliberation_id = Some(delib.id.clone());
                    m.executive_state.recommended_weight = delib.weight;
                    m.updated_at_ms = now_ms();
                    let _ = self.store.save_snapshot(&st);
                }
                Ok((json!({ "ok": true, "deliberation": delib }), false))
            }
            "issue_executive_order" => {
                let order = exec.issue_executive_order(
                    bot_id,
                    IssueOrderRequest {
                        id: args.get("orderId").and_then(Value::as_str).map(str::to_string),
                        weight: args
                            .get("weight")
                            .and_then(Value::as_str)
                            .map(DirectiveWeight::from_slug)
                            .unwrap_or(DirectiveWeight::Substantial),
                        title: req_str(args, "title")?,
                        mission_and_outcome: req_str(args, "missionAndOutcome")?,
                        strategic_objectives: str_vec(args, "strategicObjectives"),
                        priority: opt_priority(args).unwrap_or_else(|| "normal".to_string()),
                        institutional_requirements: str_vec(args, "institutionalRequirements"),
                        authority_and_responsibilities: str_vec(
                            args,
                            "authorityAndResponsibilities",
                        ),
                        constraints: str_vec(args, "constraints"),
                        prohibitions: str_vec(args, "prohibitions"),
                        required_deliverables: str_vec(args, "requiredDeliverables"),
                        acceptance_criteria: parse_criteria(args),
                        reporting_and_escalation: opt_str(args, "reportingAndEscalation")
                            .unwrap_or_default(),
                        completion_conditions: opt_str(args, "completionConditions")
                            .unwrap_or_default(),
                        scope_domains: str_vec(args, "scopeDomains"),
                        standing: args.get("standing").and_then(Value::as_bool).unwrap_or(false),
                        supersedes_id: opt_str(args, "supersedesId"),
                        linked_commission_ids: str_vec(args, "commissionIds"),
                        mission_id: mission_id.clone(),
                        inspected_epoch: req_epoch(args)?,
                    },
                )?;
                if let Some(mid) = mission_id.as_deref() {
                    let mut st = lock_unpoison(&self.state);
                    if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                        m.executive_state.enforcement_active = true;
                        m.executive_state.active_order_id = Some(order.id.clone());
                        m.executive_state.active_order_version = Some(order.version);
                        m.updated_at_ms = now_ms();
                        let _ = self.store.save_snapshot(&st);
                    }
                }
                if order.supersedes_id.is_some() {
                    self.reconcile_executive_state();
                }
                Ok((json!({ "ok": true, "executiveOrder": order }), false))
            }
            "amend_executive_order" => {
                let order_id = req_str(args, "orderId")?;
                let reason = req_str(args, "reason")?;
                let criteria_opt = if args.contains_key("executiveCriteria")
                    || args.contains_key("acceptanceCriteria")
                {
                    Some(parse_criteria(args))
                } else {
                    None
                };
                let (order, stale_missions) = exec.amend_executive_order(
                    bot_id,
                    &order_id,
                    opt_str(args, "missionAndOutcome"),
                    opt_priority(args),
                    args.get("constraints").map(|_| str_vec(args, "constraints")),
                    args.get("prohibitions").map(|_| str_vec(args, "prohibitions")),
                    criteria_opt,
                    &reason,
                )?;
                self.mark_missions_mandate_stale(&stale_missions);
                Ok((
                    json!({ "ok": true, "executiveOrder": order, "staleMissionIds": stale_missions }),
                    false,
                ))
            }
            "issue_commission" => {
                let comm = exec.issue_commission(
                    bot_id,
                    IssueCommissionRequest {
                        id: opt_str(args, "commissionId"),
                        cadence: args
                            .get("cadence")
                            .and_then(Value::as_str)
                            .map(CommissionCadence::from_slug)
                            .unwrap_or(CommissionCadence::Undertaking),
                        weight: args
                            .get("weight")
                            .and_then(Value::as_str)
                            .map(DirectiveWeight::from_slug)
                            .unwrap_or(DirectiveWeight::Substantial),
                        title: req_str(args, "title")?,
                        operational_responsibilities: str_vec(args, "operationalResponsibilities"),
                        required_methodologies: str_vec(args, "requiredMethodologies"),
                        quality_standards: str_vec(args, "qualityStandards"),
                        technical_requirements: str_vec(args, "technicalRequirements"),
                        verification_obligations: str_vec(args, "verificationObligations"),
                        authority_boundaries: str_vec(args, "authorityBoundaries"),
                        prohibitions: str_vec(args, "prohibitions"),
                        failure_handling: opt_str(args, "failureHandling").unwrap_or_default(),
                        reporting_expectations: opt_str(args, "reportingExpectations")
                            .unwrap_or_default(),
                        completion_conditions: opt_str(args, "completionConditions")
                            .unwrap_or_default(),
                        scope_domains: str_vec(args, "scopeDomains"),
                        justification: opt_str(args, "justification"),
                        supersedes_id: opt_str(args, "supersedesId"),
                        inspected_epoch: req_epoch(args)?,
                    },
                )?;
                if comm.supersedes_id.is_some() {
                    self.reconcile_executive_state();
                }
                Ok((json!({ "ok": true, "commission": comm }), false))
            }
            "amend_commission" => {
                let comm_id = req_str(args, "commissionId")?;
                let reason = req_str(args, "reason")?;
                let (comm, stale_missions) = exec.amend_commission(
                    bot_id,
                    &comm_id,
                    args.get("qualityStandards")
                        .map(|_| str_vec(args, "qualityStandards")),
                    args.get("prohibitions").map(|_| str_vec(args, "prohibitions")),
                    args.get("authorityBoundaries")
                        .map(|_| str_vec(args, "authorityBoundaries")),
                    &reason,
                )?;
                self.mark_missions_mandate_stale(&stale_missions);
                Ok((
                    json!({ "ok": true, "commission": comm, "staleMissionIds": stale_missions }),
                    false,
                ))
            }
            "issue_mandate" => {
                let mid = mission_id.ok_or("issue_mandate requires 'missionId' or active mission")?;
                let mandate = exec.issue_mandate(
                    bot_id,
                    IssueMandateRequest {
                        mission_id: mid.clone(),
                        order_id: opt_str(args, "orderId"),
                        commission_ids: str_vec(args, "commissionIds"),
                        weight: args
                            .get("weight")
                            .and_then(Value::as_str)
                            .map(DirectiveWeight::from_slug)
                            .unwrap_or(DirectiveWeight::Substantial),
                        intended_outcome: opt_str(args, "intendedOutcome")
                            .or_else(|| opt_str(args, "objective"))
                            .ok_or("Missing required non-empty string field 'intendedOutcome'")?,
                        priority: opt_priority(args).unwrap_or_else(|| "normal".to_string()),
                        constraints: str_vec(args, "constraints"),
                        prohibitions: str_vec(args, "prohibitions"),
                        acceptance_criteria: parse_criteria(args),
                        authority_boundaries: str_vec(args, "authorityBoundaries"),
                        deliberation_id: opt_str(args, "deliberationId"),
                        target_pm_bot_id: opt_str(args, "targetBotId"),
                        requires_pm_plan_approval: args
                            .get("requiresPmPlanApproval")
                            .and_then(Value::as_bool),
                    },
                )?;
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                    m.executive_state.enforcement_active = true;
                    m.executive_state.active_order_id = mandate.order_id.clone();
                    m.executive_state.active_order_version = mandate.order_version;
                    m.executive_state.active_commission_ids = mandate.commission_ids.clone();
                    m.executive_state.active_mandate_id = Some(mandate.id.clone());
                    m.executive_state.active_mandate_digest = Some(mandate.mandate_digest.clone());
                    m.executive_state.active_operational_plan_id = None;
                    m.executive_state.pm_plan_status = None;
                    m.executive_state.mandate_stale = false;
                    m.updated_at_ms = now_ms();
                    let _ = self.store.save_snapshot(&st);
                }
                Ok((json!({ "ok": true, "mandate": mandate }), false))
            }
            "pm_submit_operational_plan" => {
                let mid = mission_id
                    .ok_or("pm_submit_operational_plan requires 'missionId' or active mission")?;
                let plan = exec.submit_operational_plan(
                    bot_id,
                    SubmitOperationalPlanRequest {
                        mission_id: mid.clone(),
                        mandate_id: req_str(args, "mandateId")?,
                        mandate_digest: req_str(args, "mandateDigest")?,
                        restated_objective: req_str(args, "restatedObjective")?,
                        preserved_criteria_ids: str_vec(args, "preservedCriteriaIds"),
                        preserved_constraint_ids: str_vec(args, "preservedConstraintIds"),
                        workstreams: str_vec(args, "workstreams"),
                        dependencies: str_vec(args, "dependencies"),
                        assumptions: str_vec(args, "assumptions"),
                        risks: str_vec(args, "risks"),
                        escalations: str_vec(args, "escalations"),
                    },
                )?;
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                    m.executive_state.active_operational_plan_id = Some(plan.id.clone());
                    m.executive_state.pm_plan_status = Some(plan.status);
                    m.updated_at_ms = now_ms();
                    let _ = self.store.save_snapshot(&st);
                }
                Ok((json!({ "ok": true, "operationalPlan": plan }), false))
            }
            "ceo_review_operational_plan" => {
                let plan_id = req_str(args, "planId")?;
                let approve = args
                    .get("approve")
                    .and_then(Value::as_bool)
                    .unwrap_or_else(|| {
                        !matches!(
                            args.get("decision").and_then(Value::as_str).unwrap_or("approve"),
                            "revise" | "reject" | "request_revision"
                        )
                    });
                let feedback = opt_str(args, "feedback").unwrap_or_default();
                let plan = exec.review_operational_plan(bot_id, &plan_id, approve, &feedback)?;
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == plan.mission_id) {
                    m.executive_state.pm_plan_status = Some(plan.status);
                    m.updated_at_ms = now_ms();
                    let _ = self.store.save_snapshot(&st);
                }
                Ok((json!({ "ok": true, "operationalPlan": plan }), false))
            }
            "submit_executive_assessment" => {
                let mid = mission_id
                    .ok_or("submit_executive_assessment requires 'missionId' or active mission")?;
                let disposition = args
                    .get("disposition")
                    .and_then(Value::as_str)
                    .and_then(ExecutiveDisposition::from_slug)
                    .ok_or("submit_executive_assessment requires 'disposition' (close|remediate|amend_direction)")?;
                let evals = parse_evaluations(args)?;
                let assessment = exec.submit_executive_assessment(
                    bot_id,
                    SubmitAssessmentRequest {
                        mission_id: mid.clone(),
                        mandate_id: req_str(args, "mandateId")?,
                        mandate_digest: req_str(args, "mandateDigest")?,
                        criterion_evaluations: evals,
                        disposition,
                        unresolved_risks: str_vec(args, "unresolvedRisks"),
                        deviations: str_vec(args, "deviations"),
                        continuity_notes: opt_str(args, "continuityNotes").unwrap_or_default(),
                        resulting_amendment_ids: str_vec(args, "resultingAmendmentIds"),
                        founder_waiver_note: opt_str(args, "founderWaiverNote"),
                        summary: req_str(args, "summary")?,
                    },
                )?;
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                    m.executive_state.latest_assessment_id = Some(assessment.id.clone());
                    m.executive_state.latest_disposition = Some(assessment.disposition);
                    if assessment.disposition != ExecutiveDisposition::Close {
                        // Re-open closeout lock so remediation / amended direction settles honestly.
                        m.closeout_enqueued = false;
                    }
                    m.updated_at_ms = now_ms();
                    let _ = self.store.save_snapshot(&st);
                }
                drop(st);
                let mut remediation_job_id = None;
                if assessment.disposition == ExecutiveDisposition::Remediate {
                    let failed_ids: Vec<String> = assessment
                        .criterion_evaluations
                        .iter()
                        .filter(|e| !e.met)
                        .map(|e| e.criterion_id.clone())
                        .collect();
                    let lineage = self
                        .executive_governance()
                        .and_then(|ex| {
                            let s = ex.snapshot();
                            s.mandates
                                .iter()
                                .rev()
                                .find(|m| m.mission_id == mid && m.active)
                                .map(|m| crate::domain::types::executive_ledger_types::ExecutiveLineageRef {
                                    mandate_id: Some(m.id.clone()),
                                    mandate_digest: Some(m.mandate_digest.clone()),
                                    executive_order_id: m.order_id.clone(),
                                    executive_order_version: m.order_version,
                                    commission_ids: m.commission_ids.clone(),
                                    operational_plan_id: None,
                                })
                        });
                    let rem_prompt = format!(
                        "[CEO EXECUTIVE REMEDIATION — Mission `{mid}`]\n\
                         Assessment `{}` issued disposition `Remediate`.\n\
                         Unmet criteria: {:?}\nSummary: {}\n\
                         Decompose bounded remediation tasks to satisfy the original mandate.",
                        assessment.id, failed_ids, assessment.summary
                    );
                    let _ = self.dispatcher.governor().admit_delegated_job(
                        heav3ns_shield::DelegationInterface::ExecutiveMandate,
                        DEFAULT_CEO_BOT_ID,
                        DEFAULT_PM_BOT_ID,
                        &rem_prompt,
                        &[],
                        false,
                        1,
                        Some(&mid),
                        false,
                        true,
                    );
                    let payload = BotJobPayload {
                        bot_id: DEFAULT_PM_BOT_ID.to_string(),
                        title: format!("CEO Remediation Mandate ({mid})"),
                        prompt: rem_prompt,
                        thread_id: format!("bot:{DEFAULT_PM_BOT_ID}"),
                        tags: vec!["autopilot".to_string(), "ceo-remediation".to_string(), mid.clone()],
                        handed_off_from_bot_id: Some(DEFAULT_CEO_BOT_ID.to_string()),
                        mission_id: Some(mid.clone()),
                        delegation_depth: 1,
                        executive_lineage: lineage,
                        ..Default::default()
                    };
                    if let Ok(job) = self.dispatcher.enqueue_bot_job(payload, 9, 0, 2, None) {
                        let mut st = lock_unpoison(&self.state);
                        if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                            m.active_job_ids.push(job.id.clone());
                            m.total_jobs_enqueued = m.total_jobs_enqueued.saturating_add(1);
                            let _ = self.store.save_snapshot(&st);
                        }
                        remediation_job_id = Some(job.id);
                    }
                } else if assessment.disposition == ExecutiveDisposition::AmendDirection {
                    let _ = self.raise_escalation(
                        &mid,
                        bot_id,
                        EscalationGateKind::MandateConflict,
                        "Executive Assessment Requested Direction Amendment",
                        &assessment.summary,
                        Some("Amend the Executive Order/Commission, re-issue the Mandate, and resume.".to_string()),
                    );
                }
                Ok((
                    json!({
                        "ok": true,
                        "assessment": assessment,
                        "remediationJobId": remediation_job_id,
                    }),
                    false,
                ))
            }
            other => Err(format!("Unknown executive governance action '{other}'")),
        }
    }

    fn mark_missions_mandate_stale(&self, stale_missions: &[String]) {
        if stale_missions.is_empty() {
            return;
        }
        let mut st = lock_unpoison(&self.state);
        let now = now_ms();
        for mid in stale_missions {
            if let Some(m) = st.missions.iter_mut().find(|m| m.id == *mid) {
                m.executive_state.mandate_stale = true;
                m.executive_state.pm_plan_status =
                    Some(crate::domain::types::executive_mandate_types::OperationalPlanStatus::Stale);
                m.updated_at_ms = now;
            }
        }
        let _ = self.store.save_snapshot(&st);
    }
}

fn req_epoch(args: &Map<String, Value>) -> Result<u64, String> {
    args.get("inspectedEpoch")
        .or_else(|| args.get("registryEpoch"))
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            "EXEC_EPOCH_REQUIRED: Must pass explicit integer 'inspectedEpoch' from ceo_inspect_directives.".to_string()
        })
}

fn req_str(args: &Map<String, Value>, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("Missing required non-empty string field '{key}'"))
}

fn opt_priority(args: &Map<String, Value>) -> Option<String> {
    opt_str(args, "executivePriority")
        .or_else(|| opt_str(args, "priority"))
        .or_else(|| args.get("priority").and_then(Value::as_i64).map(|n| format!("p{n}")))
}

fn opt_str(args: &Map<String, Value>, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn str_vec(args: &Map<String, Value>, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_criteria(args: &Map<String, Value>) -> Vec<ExecutiveCriterion> {
    let raw_val = args
        .get("executiveCriteria")
        .or_else(|| args.get("acceptanceCriteria"))
        .or_else(|| args.get("criteria"))
        .or_else(|| args.get("acceptance_criteria"))
        .or_else(|| args.get("executive_criteria"));
    if let Some(s) = raw_val.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        return vec![ExecutiveCriterion { id: "AC-1".into(), statement: s.into(), mandatory: true, verification_hint: None }];
    }
    let Some(arr) = raw_val.and_then(Value::as_array) else { return Vec::new(); };
    arr.iter().enumerate().filter_map(|(i, item)| {
        if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(ExecutiveCriterion { id: format!("AC-{}", i + 1), statement: s.into(), mandatory: true, verification_hint: None });
        }
        let stmt = ["statement", "description", "text", "criterion", "title"]
            .iter().find_map(|k| item.get(*k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()))?;
        let id = item.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
            .map(str::to_string).unwrap_or_else(|| format!("AC-{}", i + 1));
        let mandatory = item.get("mandatory").and_then(Value::as_bool).unwrap_or(true);
        let hint = item.get("verificationHint").and_then(Value::as_str).map(str::to_string);
        Some(ExecutiveCriterion { id, statement: stmt.to_string(), mandatory, verification_hint: hint })
    }).collect()
}

fn parse_evaluations(args: &Map<String, Value>) -> Result<Vec<CriterionEvaluation>, String> {
    let Some(arr) = args.get("criterionEvaluations").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let cid = item
            .get("criterionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                format!("EXEC_EVAL_INVALID: criterionEvaluations[{idx}] missing non-empty 'criterionId'.")
            })?;
        let met = item.get("met").and_then(Value::as_bool).ok_or_else(|| {
            format!("EXEC_EVAL_INVALID: criterionEvaluations[{idx}].met must be a strict boolean.")
        })?;
        let evidence_ref = item
            .get("evidenceRef")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let note = item
            .get("verificationNote")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        out.push(CriterionEvaluation {
            criterion_id: cid.to_string(),
            met,
            evidence_ref,
            verification_note: note,
        });
    }
    Ok(out)
}
