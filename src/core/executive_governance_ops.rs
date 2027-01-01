// [LAYER: CORE]
//! Phase E–H operations for [`ExecutiveGovernanceEngine`](crate::core::executive_governance::ExecutiveGovernanceEngine):
//! - PM Operational Plan submission with deterministic mandate-preservation proof (`PM_MANDATE_DRIFT_DENIED`)
//! - CEO interpretation review gate (`approve` / `request_revision`)
//! - Specialist dispatch lineage validation (blocking unapproved/stale plans fail-closed)
//! - CEO Executive Assessment with per-criterion evidence verification & honest disposition
//! - Hash-chained ledger integrity audit & Markdown registry synthesis.

use crate::core::executive_governance::ExecutiveGovernanceEngine;
use crate::domain::types::executive_ledger_types::{
    CriterionEvaluation, ExecutiveAssessment, ExecutiveLineageRef,
};
use crate::domain::types::executive_mandate_types::{
    ExecutiveDisposition, ExecutiveMandate, OperationalPlan, OperationalPlanStatus,
};
use crate::domain::types::executive_registry_types::{
    ExecutiveDirectiveSnapshot, MAX_DIRECTIVE_HISTORY,
};
use crate::domain::types::executive_types::DirectiveStatus;
use crate::plumbing::executive_governance::{
    compute_assessment_content_digest, compute_plan_content_digest, find_duplicate_ids,
    is_substantive_evidence_ref, verify_plan_preserves_mandate,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};

/// Input for PM submitting a structured Operational Plan (Section 5 Phase E).
#[derive(Debug, Clone)]
pub struct SubmitOperationalPlanRequest {
    pub mission_id: String,
    pub mandate_id: String,
    pub mandate_digest: String,
    pub restated_objective: String,
    pub preserved_criteria_ids: Vec<String>,
    pub preserved_constraint_ids: Vec<String>,
    pub workstreams: Vec<String>,
    pub dependencies: Vec<String>,
    pub assumptions: Vec<String>,
    pub risks: Vec<String>,
    pub escalations: Vec<String>,
}

/// Input for CEO Executive Assessment at closeout (Section 3 Level 4 & Section 5 Phase G–H).
#[derive(Debug, Clone)]
pub struct SubmitAssessmentRequest {
    pub mission_id: String,
    pub mandate_id: String,
    pub mandate_digest: String,
    pub criterion_evaluations: Vec<CriterionEvaluation>,
    pub disposition: ExecutiveDisposition,
    pub unresolved_risks: Vec<String>,
    pub deviations: Vec<String>,
    pub continuity_notes: String,
    pub resulting_amendment_ids: Vec<String>,
    pub founder_waiver_note: Option<String>,
    pub summary: String,
}

impl ExecutiveGovernanceEngine {
    pub fn submit_operational_plan(
        &self,
        actor: &str,
        req: SubmitOperationalPlanRequest,
    ) -> Result<OperationalPlan, String> {
        self.require_pm_authority(actor, "pm_submit_operational_plan")?;
        let clean_workstreams: Vec<String> = req
            .workstreams
            .into_iter()
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty())
            .collect();
        if req.restated_objective.trim().is_empty() || clean_workstreams.is_empty() {
            return Err(
                "pm_submit_operational_plan requires non-empty 'restatedObjective' and 'workstreams'."
                    .to_string(),
            );
        }
        let mut st = lock_unpoison(&self.state);
        let Some(mandate) = st.mandates.iter().find(|m| m.id == req.mandate_id).cloned() else {
            return Err(format!("EXEC_MANDATE_MISSING: Unknown mandate '{}'.", req.mandate_id));
        };
        if !mandate.active || mandate.mission_id != req.mission_id {
            return Err(format!(
                "EXEC_MANDATE_NOT_ACTIVE: Mandate '{}' is not active for mission '{}'.",
                req.mandate_id, req.mission_id
            ));
        }
        if req.mandate_digest.trim() != mandate.mandate_digest {
            return Err(format!(
                "EXEC_MANDATE_DIGEST_MISMATCH: Plan digest '{}' != live mandate digest '{}'.",
                req.mandate_digest, mandate.mandate_digest
            ));
        }
        if self.is_mandate_stale_locked(&st, &mandate) {
            return Err(format!(
                "EXEC_MANDATE_VERSION_STALE: Mandate '{}' references an amended/superseded directive; CEO must re-issue the mandate.",
                mandate.id
            ));
        }
        let mandatory_criteria: Vec<String> = mandate
            .acceptance_criteria
            .iter()
            .filter(|c| c.mandatory)
            .map(|c| c.id.clone())
            .collect();
        let (missing_c, missing_k) = verify_plan_preserves_mandate(
            &mandatory_criteria,
            &mandate.constraint_ids,
            &req.preserved_criteria_ids,
            &req.preserved_constraint_ids,
        );
        if !missing_c.is_empty() || !missing_k.is_empty() {
            return Err(format!(
                "PM_MANDATE_DRIFT_DENIED: Operational plan omits mandatory criteria={missing_c:?} constraints={missing_k:?}. Preserve all items or escalate via `raise_escalation(gateKind=\"mandate_conflict\")`."
            ));
        }

        let rollback = st.clone();
        let now = now_ms();
        let id = format!("OPLAN-{}-{}", st.next_seq, now % 10_000);
        let status = if mandate.requires_pm_plan_approval {
            OperationalPlanStatus::PendingExecutiveReview
        } else {
            OperationalPlanStatus::Active
        };
        let digest = compute_plan_content_digest(
            &id,
            &mandate.id,
            &mandate.mandate_digest,
            &req.restated_objective,
            &clean_workstreams,
            &req.preserved_criteria_ids,
            &req.preserved_constraint_ids,
        );
        let plan = OperationalPlan {
            id: id.clone(),
            mission_id: req.mission_id,
            mandate_id: mandate.id,
            mandate_digest: mandate.mandate_digest,
            order_id: mandate.order_id,
            order_version: mandate.order_version,
            author_bot_id: actor.to_string(),
            restated_objective: req.restated_objective,
            preserved_criteria_ids: req.preserved_criteria_ids,
            preserved_constraint_ids: req.preserved_constraint_ids,
            workstreams: clean_workstreams,
            dependencies: req.dependencies,
            assumptions: req.assumptions,
            risks: req.risks,
            escalations: req.escalations,
            status,
            review_feedback: None,
            reviewed_by_bot_id: None,
            content_digest: digest.clone(),
            created_at_ms: now,
            updated_at_ms: now,
        };
        st.operational_plans.push(plan.clone());
        if st.operational_plans.len() > MAX_DIRECTIVE_HISTORY {
            let excess = st.operational_plans.len() - MAX_DIRECTIVE_HISTORY;
            st.operational_plans.drain(0..excess);
        }
        self.commit_event_and_persist(
            &mut st,
            rollback,
            actor,
            "pm_submit_operational_plan",
            &id,
            1,
            &digest,
        )?;
        Ok(plan)
    }

    pub fn review_operational_plan(
        &self,
        actor: &str,
        plan_id: &str,
        approve: bool,
        feedback: &str,
    ) -> Result<OperationalPlan, String> {
        self.require_ceo_authority(actor, "ceo_review_operational_plan")?;
        if !approve && feedback.trim().is_empty() {
            return Err(
                "ceo_review_operational_plan requires non-empty 'feedback' when requesting revision."
                    .to_string(),
            );
        }
        let mut st = lock_unpoison(&self.state);
        let Some(idx) = st.operational_plans.iter().position(|p| p.id == plan_id) else {
            return Err(format!("Unknown Operational Plan '{plan_id}'"));
        };
        let cur_status = st.operational_plans[idx].status;
        if cur_status == OperationalPlanStatus::Stale {
            return Err(format!(
                "EXEC_PLAN_STALE: Operational Plan '{plan_id}' is stale; PM must submit a fresh plan against the current mandate."
            ));
        }
        if !approve && matches!(cur_status, OperationalPlanStatus::Approved | OperationalPlanStatus::Active) {
            return Err(format!(
                "EXEC_PLAN_ALREADY_APPROVED: Cannot request revision on already-{cur_status:?} plan '{plan_id}'; amend the Executive Order/Mandate to change direction."
            ));
        }
        let mandate_id = st.operational_plans[idx].mandate_id.clone();
        let mandate_digest = st.operational_plans[idx].mandate_digest.clone();
        let Some(mandate) = st.mandates.iter().find(|m| m.id == mandate_id).cloned() else {
            return Err(format!("EXEC_MANDATE_MISSING: '{mandate_id}'"));
        };
        if !mandate.active {
            return Err(format!(
                "EXEC_MANDATE_NOT_ACTIVE: Mandate '{mandate_id}' is closed/inactive; cannot review its plan."
            ));
        }
        if approve {
            if mandate.mandate_digest != mandate_digest {
                return Err(format!(
                    "EXEC_PLAN_STALE: Cannot approve '{plan_id}' because mandate '{mandate_id}' has changed."
                ));
            }
            if self.is_mandate_stale_locked(&st, &mandate) {
                return Err(format!(
                    "EXEC_MANDATE_VERSION_STALE: Cannot approve '{plan_id}' while governing EO/Commission was amended."
                ));
            }
        }
        let rollback = st.clone();
        st.operational_plans[idx].status = if approve {
            OperationalPlanStatus::Approved
        } else {
            OperationalPlanStatus::RevisionRequested
        };
        st.operational_plans[idx].review_feedback = if feedback.trim().is_empty() {
            None
        } else {
            Some(feedback.trim().to_string())
        };
        st.operational_plans[idx].reviewed_by_bot_id = Some(actor.to_string());
        st.operational_plans[idx].updated_at_ms = now_ms();
        let updated = st.operational_plans[idx].clone();
        self.commit_event_and_persist(
            &mut st,
            rollback,
            actor,
            if approve {
                "ceo_approve_operational_plan"
            } else {
                "ceo_request_plan_revision"
            },
            &updated.id,
            1,
            &updated.content_digest,
        )?;
        Ok(updated)
    }

    /// Validates that a mission's active mandate exists and is NOT stale before CEO→PM handoff.
    pub fn validate_pm_handoff_mandate(&self, mission_id: &str) -> Result<ExecutiveLineageRef, String> {
        self.require_chain_healthy()?;
        let st = lock_unpoison(&self.state);
        let Some(mandate) = st
            .mandates
            .iter()
            .rev()
            .find(|m| m.mission_id == mission_id && m.active)
        else {
            return Err(format!(
                "EXEC_MANDATE_REQUIRED_FOR_PM: Mission '{mission_id}' enforces GEN-3 Executive Authority; CEO must call `issue_mandate` before handing off to PM."
            ));
        };
        if self.is_mandate_stale_locked(&st, mandate) {
            return Err(format!(
                "EXEC_MANDATE_VERSION_STALE: Active mandate '{}' references an amended/superseded directive; re-issue the mandate before handing off to PM.",
                mandate.id
            ));
        }
        Ok(ExecutiveLineageRef {
            mandate_id: Some(mandate.id.clone()),
            mandate_digest: Some(mandate.mandate_digest.clone()),
            executive_order_id: mandate.order_id.clone(),
            executive_order_version: mandate.order_version,
            commission_ids: mandate.commission_ids.clone(),
            operational_plan_id: None,
        })
    }

    pub fn validate_specialist_dispatch_gate(
        &self,
        mission_id: &str,
        enforcement_active: bool,
    ) -> Result<Option<ExecutiveLineageRef>, String> {
        if enforcement_active {
            self.require_chain_healthy()?;
        }
        let st = lock_unpoison(&self.state);
        let active_mandate = st
            .mandates
            .iter()
            .rev()
            .find(|m| m.mission_id == mission_id && m.active)
            .cloned();
        let Some(mandate) = active_mandate else {
            if enforcement_active {
                return Err(format!(
                    "EXEC_MANDATE_REQUIRED_FOR_MISSION: Mission '{mission_id}' enforces GEN-3 Executive Authority; CEO must issue an ExecutiveMandate before specialist dispatch."
                ));
            }
            return Ok(None);
        };
        if self.is_mandate_stale_locked(&st, &mandate) {
            return Err(format!(
                "EXEC_MANDATE_VERSION_STALE: Active mandate '{}' references an amended/superseded directive; CEO must re-issue the mandate.",
                mandate.id
            ));
        }
        let latest_plan = st
            .operational_plans
            .iter()
            .rev()
            .find(|p| p.mission_id == mission_id && p.mandate_id == mandate.id)
            .cloned();
        if mandate.requires_pm_plan_approval {
            match latest_plan.as_ref().map(|p| p.status) {
                Some(OperationalPlanStatus::Approved | OperationalPlanStatus::Active) => {}
                Some(OperationalPlanStatus::PendingExecutiveReview) => {
                    return Err(format!(
                        "PM_INTERPRETATION_REVIEW_REQUIRED: Operational Plan '{}' awaits CEO approval before specialist dispatch.",
                        latest_plan.unwrap().id
                    ));
                }
                Some(OperationalPlanStatus::RevisionRequested) => {
                    return Err(format!(
                        "PM_PLAN_REVISION_REQUIRED: Operational Plan '{}' requires revision before specialist dispatch.",
                        latest_plan.unwrap().id
                    ));
                }
                Some(OperationalPlanStatus::Stale) => {
                    return Err(format!(
                        "EXEC_PLAN_STALE: Operational Plan '{}' is stale against the latest directive version.",
                        latest_plan.unwrap().id
                    ));
                }
                None => {
                    return Err(format!(
                        "PM_OPERATIONAL_PLAN_REQUIRED: Mandate '{}' requires PM Operational Plan + CEO approval before specialist dispatch.",
                        mandate.id
                    ));
                }
            }
        }
        Ok(Some(ExecutiveLineageRef {
            mandate_id: Some(mandate.id),
            mandate_digest: Some(mandate.mandate_digest),
            executive_order_id: mandate.order_id,
            executive_order_version: mandate.order_version,
            commission_ids: mandate.commission_ids,
            operational_plan_id: latest_plan.map(|p| p.id),
        }))
    }

    pub fn submit_executive_assessment(
        &self,
        actor: &str,
        req: SubmitAssessmentRequest,
    ) -> Result<ExecutiveAssessment, String> {
        self.require_ceo_authority(actor, "submit_executive_assessment")?;
        if req.summary.trim().is_empty() {
            return Err("submit_executive_assessment requires non-empty 'summary'".to_string());
        }
        let mut st = lock_unpoison(&self.state);
        let Some(mandate) = st.mandates.iter().find(|m| m.id == req.mandate_id).cloned() else {
            return Err(format!("EXEC_MANDATE_MISSING: '{}'", req.mandate_id));
        };
        if !mandate.active {
            return Err(format!(
                "EXEC_MANDATE_NOT_ACTIVE: Mandate '{}' is already closed/inactive; cannot submit another assessment.",
                mandate.id
            ));
        }
        if mandate.mission_id != req.mission_id || mandate.mandate_digest != req.mandate_digest {
            return Err(format!(
                "EXEC_ASSESSMENT_DIGEST_MISMATCH: Assessment digest '{}' != mandate '{}' digest '{}'.",
                req.mandate_digest, mandate.id, mandate.mandate_digest
            ));
        }

        let eval_id_refs: Vec<&str> = req
            .criterion_evaluations
            .iter()
            .map(|e| e.criterion_id.as_str())
            .collect();
        let dup_evals = find_duplicate_ids(&eval_id_refs);
        if !dup_evals.is_empty() {
            return Err(format!(
                "EXEC_DUPLICATE_CRITERION_EVAL: Assessment contains duplicate criterion evaluations {dup_evals:?}."
            ));
        }

        let mut missing_evals = Vec::new();
        let mut missing_evidence = Vec::new();
        let mut trivial_evidence = Vec::new();
        let mut unmet_mandatory = Vec::new();
        for crit in mandate.acceptance_criteria.iter().filter(|c| c.mandatory) {
            match req
                .criterion_evaluations
                .iter()
                .find(|e| e.criterion_id.eq_ignore_ascii_case(&crit.id))
            {
                None => missing_evals.push(crit.id.clone()),
                Some(ev) => {
                    if ev.evidence_ref.trim().is_empty() {
                        missing_evidence.push(crit.id.clone());
                    } else if !is_substantive_evidence_ref(&ev.evidence_ref) {
                        trivial_evidence.push(crit.id.clone());
                    }
                    if !ev.met {
                        unmet_mandatory.push(crit.id.clone());
                    }
                }
            }
        }
        if !missing_evals.is_empty() {
            return Err(format!(
                "EXEC_ASSESSMENT_INCOMPLETE: Missing evaluations for mandatory criteria {missing_evals:?}."
            ));
        }
        if !missing_evidence.is_empty() {
            return Err(format!(
                "EXEC_ASSESSMENT_MISSING_EVIDENCE: Mandatory criteria {missing_evidence:?} lack 'evidenceRef' citations."
            ));
        }
        if !trivial_evidence.is_empty() {
            return Err(format!(
                "EXEC_ASSESSMENT_TRIVIAL_EVIDENCE: Mandatory criteria {trivial_evidence:?} have non-substantive placeholder 'evidenceRef' values."
            ));
        }
        let founder_waived = actor == "studio-main"
            && req
                .founder_waiver_note
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty());
        if req.disposition == ExecutiveDisposition::Close
            && !unmet_mandatory.is_empty()
            && !founder_waived
        {
            return Err(format!(
                "EXEC_ASSESSMENT_CLOSE_DENIED: Cannot close mission with unmet mandatory criteria {unmet_mandatory:?}. Use 'remediate' or 'amend_direction'."
            ));
        }
        if req.disposition == ExecutiveDisposition::Close
            && self.is_mandate_stale_locked(&st, &mandate)
            && !founder_waived
        {
            return Err(
                "EXEC_ASSESSMENT_STALE_MANDATE: Governing EO/Commission was amended; cannot close against a stale mandate."
                    .to_string(),
            );
        }
        if req.disposition == ExecutiveDisposition::Close
            && mandate.requires_pm_plan_approval
            && !founder_waived
        {
            let has_approved_plan = st.operational_plans.iter().rev().any(|p| {
                p.mission_id == req.mission_id
                    && p.mandate_id == mandate.id
                    && p.mandate_digest == mandate.mandate_digest
                    && matches!(
                        p.status,
                        OperationalPlanStatus::Approved | OperationalPlanStatus::Active
                    )
            });
            if !has_approved_plan {
                return Err(format!(
                    "EXEC_CLOSE_WITHOUT_APPROVED_PLAN: Mandate '{}' requires an approved PM Operational Plan before closing (unless explicitly waived by Founder 'studio-main').",
                    mandate.id
                ));
            }
        }

        let rollback = st.clone();
        let now = now_ms();
        let id = format!("ASSESS-{}-{}", st.next_seq, now % 10_000);
        let disp_s = format!("{:?}", req.disposition);
        let digest = compute_assessment_content_digest(
            &id,
            &mandate.id,
            &mandate.mandate_digest,
            &disp_s,
            &req.summary,
        );
        let assessment = ExecutiveAssessment {
            id: id.clone(),
            mission_id: req.mission_id.clone(),
            mandate_id: mandate.id.clone(),
            mandate_digest: mandate.mandate_digest.clone(),
            assessor_bot_id: actor.to_string(),
            criterion_evaluations: req.criterion_evaluations,
            disposition: req.disposition,
            unresolved_risks: req.unresolved_risks,
            deviations: req.deviations,
            continuity_notes: req.continuity_notes,
            resulting_amendment_ids: req.resulting_amendment_ids,
            founder_waiver_note: req.founder_waiver_note,
            summary: req.summary,
            content_digest: digest.clone(),
            created_at_ms: now,
        };
        st.assessments.push(assessment.clone());
        if st.assessments.len() > MAX_DIRECTIVE_HISTORY {
            let excess = st.assessments.len() - MAX_DIRECTIVE_HISTORY;
            st.assessments.drain(0..excess);
        }
        if req.disposition == ExecutiveDisposition::Close {
            if let Some(ref oid) = mandate.order_id {
                if let Some(order) = st.orders.iter_mut().find(|o| o.id == *oid) {
                    if !order.standing && order.status.is_live() {
                        order.status = DirectiveStatus::Closed;
                        order.updated_at_ms = now;
                    }
                }
            }
            if let Some(m) = st.mandates.iter_mut().find(|m| m.id == mandate.id) {
                m.active = false;
                m.updated_at_ms = now;
            }
        }
        self.commit_event_and_persist(
            &mut st,
            rollback,
            actor,
            "submit_executive_assessment",
            &id,
            1,
            &digest,
        )?;
        Ok(assessment)
    }

    pub(crate) fn is_mandate_stale_locked(
        &self,
        st: &ExecutiveDirectiveSnapshot,
        mandate: &ExecutiveMandate,
    ) -> bool {
        if let Some(ref oid) = mandate.order_id {
            match st.orders.iter().find(|o| o.id == *oid) {
                Some(o) if o.status.is_live() && Some(o.version) == mandate.order_version => {}
                _ => return true,
            }
        }
        for (cid, ver) in &mandate.commission_versions {
            match st.commissions.iter().find(|c| c.id == *cid) {
                Some(c) if c.status.is_live() && c.version == *ver => {}
                _ => return true,
            }
        }
        false
    }

    pub fn closing_assessment_for_mission(
        &self,
        mission_id: &str,
        mandate_id: Option<&str>,
    ) -> Option<ExecutiveAssessment> {
        let st = lock_unpoison(&self.state);
        if let Some(mid) = mandate_id {
            let mandate = st.mandates.iter().find(|m| m.id == mid);
            let digest = mandate.map(|m| m.mandate_digest.as_str());
            return st
                .assessments
                .iter()
                .rev()
                .find(|a| {
                    a.mission_id == mission_id
                        && a.mandate_id == mid
                        && digest.is_none_or(|d| a.mandate_digest == d)
                        && a.disposition == ExecutiveDisposition::Close
                })
                .cloned();
        }
        st.assessments
            .iter()
            .rev()
            .find(|a| a.mission_id == mission_id && a.disposition == ExecutiveDisposition::Close)
            .cloned()
    }

}
