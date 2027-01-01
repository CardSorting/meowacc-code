// [LAYER: CORE]
//! Commission curation & Executive Mandate issuance for
//! [`ExecutiveGovernanceEngine`](crate::core::executive_governance::ExecutiveGovernanceEngine).
//! Separated from `executive_governance.rs` to keep every module cleanly under Tier-1 Optimal (< 800L).

use crate::core::executive_governance::{
    ExecutiveGovernanceEngine, IssueCommissionRequest, IssueMandateRequest,
};
use crate::core::executive_governance_helpers::{normalize_and_validate_criteria, prune_non_live};
use crate::domain::types::autopilot_types::DEFAULT_PM_BOT_ID;
use crate::domain::types::executive_mandate_types::{ExecutiveMandate, OperationalPlanStatus};
use crate::domain::types::executive_registry_types::MAX_DIRECTIVE_HISTORY;
use crate::domain::types::executive_types::{
    Commission, CommissionCadence, DirectiveStatus, DirectiveWeight,
};
use crate::plumbing::executive_governance::{
    build_mandate_constraint_ids, compute_commission_content_digest, compute_mandate_content_digest,
    detect_directive_conflicts, detect_supersession_cycle, normalize_directive_id,
    DirectiveConflictProbe,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use std::collections::BTreeSet;

impl ExecutiveGovernanceEngine {
    pub fn issue_commission(
        &self,
        actor: &str,
        req: IssueCommissionRequest,
    ) -> Result<Commission, String> {
        self.require_ceo_authority(actor, "issue_commission")?;
        if req.title.trim().is_empty() {
            return Err("issue_commission requires non-empty 'title'".to_string());
        }
        if req.weight == DirectiveWeight::Routine
            && req
                .justification
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
        {
            return Err(
                "EXEC_DISPROPORTIONATE_COMMISSION: Refusing new Commission for a 'routine' undertaking without explicit 'justification'."
                    .to_string(),
            );
        }
        let mut st = lock_unpoison(&self.state);
        self.require_chain_healthy()?;
        self.require_directives_inspected(actor, req.inspected_epoch, st.epoch)?;
        let live_comms = st
            .commissions
            .iter()
            .filter(|c| c.status.is_live() || c.cadence == CommissionCadence::Standing)
            .count();
        if live_comms >= crate::core::executive_governance::HARD_MAX_LIVE_COMMISSIONS {
            return Err(format!(
                "EXEC_DIRECTIVE_CAP_REACHED: Live/standing Commissions reached hard cap ({live_comms}/{}).",
                crate::core::executive_governance::HARD_MAX_LIVE_COMMISSIONS
            ));
        }

        let id = req
            .id
            .as_deref()
            .map(|s| {
                let norm = normalize_directive_id(s, &format!("COMM-{}", st.next_seq));
                if norm.starts_with("COMM-") { norm } else { format!("COMM-{norm}") }
            })
            .unwrap_or_else(|| format!("COMM-{:04}", st.next_seq));
        if st.commissions.iter().any(|c| c.id == id) {
            return Err(format!(
                "EXEC_COMMISSION_ID_EXISTS: '{id}' already exists; amend or supersede instead."
            ));
        }
        if let Some(ref sup_id) = req.supersedes_id {
            if !st.commissions.iter().any(|c| c.id == *sup_id) {
                return Err(format!(
                    "EXEC_SUPERSESSION_TARGET_MISSING: Unknown Commission '{sup_id}'."
                ));
            }
            let edges: Vec<(String, String)> = st
                .commissions
                .iter()
                .filter_map(|c| c.supersedes_id.as_ref().map(|s| (c.id.clone(), s.clone())))
                .collect();
            if detect_supersession_cycle(&edges, &id, sup_id) {
                return Err(format!(
                    "EXEC_SUPERSESSION_CYCLE: '{id}' -> '{sup_id}' introduces a cycle."
                ));
            }
        }
        let probes: Vec<DirectiveConflictProbe<'_>> = st
            .commissions
            .iter()
            .filter(|c| c.status.is_live())
            .map(|c| DirectiveConflictProbe {
                id: &c.id,
                title: &c.title,
                scope_domains: &c.scope_domains,
                required_actions: &c.operational_responsibilities,
                prohibitions: &c.prohibitions,
            })
            .collect();
        let mut conflicts = detect_directive_conflicts(
            &id,
            &req.title,
            &req.scope_domains,
            &req.operational_responsibilities,
            &req.prohibitions,
            req.supersedes_id.as_deref(),
            None,
            &probes,
        );
        // Cross-type polarity check: a Commission must not contradict a live Executive Order!
        let order_probes: Vec<DirectiveConflictProbe<'_>> = st
            .orders
            .iter()
            .filter(|o| o.status.is_live())
            .map(|o| DirectiveConflictProbe {
                id: &o.id,
                title: &o.title,
                scope_domains: &o.scope_domains,
                required_actions: &o.strategic_objectives,
                prohibitions: &o.prohibitions,
            })
            .collect();
        conflicts.extend(detect_directive_conflicts(
            &id,
            "",
            &req.scope_domains,
            &req.operational_responsibilities,
            &req.prohibitions,
            None,
            None,
            &order_probes,
        ));
        if !conflicts.is_empty() {
            return Err(format!(
                "EXEC_DIRECTIVE_CONFLICT: {} conflict(s): {}",
                conflicts.len(),
                conflicts
                    .iter()
                    .map(|c| format!("[{}] {}", c.kind, c.detail))
                    .collect::<Vec<_>>()
                    .join(" | ")
            ));
        }

        let rollback = st.clone();
        let now = now_ms();
        let digest = compute_commission_content_digest(
            &id,
            1,
            &req.title,
            &req.operational_responsibilities,
            &req.quality_standards,
            &req.prohibitions,
        );
        let comm = Commission {
            id: id.clone(),
            version: 1,
            status: DirectiveStatus::Active,
            cadence: req.cadence,
            weight: req.weight,
            title: req.title,
            operational_responsibilities: req.operational_responsibilities,
            required_methodologies: req.required_methodologies,
            quality_standards: req.quality_standards,
            technical_requirements: req.technical_requirements,
            verification_obligations: req.verification_obligations,
            authority_boundaries: req.authority_boundaries,
            prohibitions: req.prohibitions,
            failure_handling: req.failure_handling,
            reporting_expectations: req.reporting_expectations,
            completion_conditions: req.completion_conditions,
            scope_domains: req.scope_domains,
            justification: req.justification,
            supersedes_id: req.supersedes_id.clone(),
            superseded_by_id: None,
            amends_id: None,
            author_bot_id: actor.to_string(),
            content_digest: digest.clone(),
            created_at_ms: now,
            updated_at_ms: now,
        };
        if let Some(ref sup_id) = req.supersedes_id {
            if let Some(old) = st.commissions.iter_mut().find(|c| c.id == *sup_id) {
                old.status = DirectiveStatus::Superseded;
                old.superseded_by_id = Some(id.clone());
                old.updated_at_ms = now;
            }
            // Propagate staleness onto plans bound to mandates citing the superseded Commission!
            let stale_mandates: BTreeSet<String> = st
                .mandates
                .iter()
                .filter(|m| m.active && m.commission_ids.iter().any(|c| c == sup_id))
                .map(|m| m.id.clone())
                .collect();
            for p in st.operational_plans.iter_mut() {
                if stale_mandates.contains(&p.mandate_id) && p.status != OperationalPlanStatus::Stale
                {
                    p.status = OperationalPlanStatus::Stale;
                    p.review_feedback = Some(format!(
                        "Commission '{sup_id}' superseded by '{id}'."
                    ));
                    p.updated_at_ms = now;
                }
            }
        }
        st.commissions.push(comm.clone());
        prune_non_live(&mut st.commissions, MAX_DIRECTIVE_HISTORY, |c| {
            c.status.is_live() || c.cadence == CommissionCadence::Standing
        });
        self.commit_event_and_persist(&mut st, rollback, actor, "issue_commission", &id, 1, &digest)?;
        lock_unpoison(&self.last_inspected_by_actor).insert(actor.to_string(), st.epoch);
        Ok(comm)
    }

    pub fn amend_commission(
        &self,
        actor: &str,
        commission_id: &str,
        quality_standards: Option<Vec<String>>,
        prohibitions: Option<Vec<String>>,
        authority_boundaries: Option<Vec<String>>,
        reason: &str,
    ) -> Result<(Commission, Vec<String>), String> {
        self.require_ceo_authority(actor, "amend_commission")?;
        if reason.trim().is_empty() {
            return Err("amend_commission requires non-empty 'reason'".to_string());
        }
        let mut st = lock_unpoison(&self.state);
        let Some(idx) = st.commissions.iter().position(|c| c.id == commission_id) else {
            return Err(format!("Unknown Commission '{commission_id}'"));
        };
        if !st.commissions[idx].status.is_live() {
            return Err(format!(
                "EXEC_COMMISSION_NOT_LIVE: Cannot amend '{commission_id}' in status {:?}.",
                st.commissions[idx].status
            ));
        }
        // Re-verify conflict freedom against all other live Commissions BEFORE mutating!
        let cand_title = st.commissions[idx].title.clone();
        let cand_domains = st.commissions[idx].scope_domains.clone();
        let cand_reqs = st.commissions[idx].operational_responsibilities.clone();
        let cand_prohs = prohibitions
            .clone()
            .unwrap_or_else(|| st.commissions[idx].prohibitions.clone());
        let probes: Vec<DirectiveConflictProbe<'_>> = st
            .commissions
            .iter()
            .filter(|c| c.status.is_live() && c.id != commission_id)
            .map(|c| DirectiveConflictProbe {
                id: &c.id,
                title: &c.title,
                scope_domains: &c.scope_domains,
                required_actions: &c.operational_responsibilities,
                prohibitions: &c.prohibitions,
            })
            .collect();
        let mut conflicts = detect_directive_conflicts(
            commission_id,
            &cand_title,
            &cand_domains,
            &cand_reqs,
            &cand_prohs,
            None,
            Some(commission_id),
            &probes,
        );
        let order_probes: Vec<DirectiveConflictProbe<'_>> = st
            .orders
            .iter()
            .filter(|o| o.status.is_live())
            .map(|o| DirectiveConflictProbe {
                id: &o.id,
                title: &o.title,
                scope_domains: &o.scope_domains,
                required_actions: &o.strategic_objectives,
                prohibitions: &o.prohibitions,
            })
            .collect();
        conflicts.extend(detect_directive_conflicts(
            commission_id,
            "",
            &cand_domains,
            &cand_reqs,
            &cand_prohs,
            None,
            None,
            &order_probes,
        ));
        if !conflicts.is_empty() {
            return Err(format!(
                "EXEC_DIRECTIVE_CONFLICT: Commission amendment introduces {} conflict(s): {}",
                conflicts.len(),
                conflicts
                    .iter()
                    .map(|c| format!("[{}] {}", c.kind, c.detail))
                    .collect::<Vec<_>>()
                    .join(" | ")
            ));
        }
        let rollback = st.clone();
        let now = now_ms();
        let next_version = st.commissions[idx].version.saturating_add(1);
        if let Some(q) = quality_standards {
            st.commissions[idx].quality_standards = q;
        }
        if let Some(p) = prohibitions {
            st.commissions[idx].prohibitions = p;
        }
        if let Some(a) = authority_boundaries {
            st.commissions[idx].authority_boundaries = a;
        }
        st.commissions[idx].version = next_version;
        st.commissions[idx].status = DirectiveStatus::Amended;
        st.commissions[idx].updated_at_ms = now;
        let digest = compute_commission_content_digest(
            &st.commissions[idx].id,
            next_version,
            &st.commissions[idx].title,
            &st.commissions[idx].operational_responsibilities,
            &st.commissions[idx].quality_standards,
            &st.commissions[idx].prohibitions,
        );
        st.commissions[idx].content_digest = digest.clone();
        let updated = st.commissions[idx].clone();

        let mut stale_missions = BTreeSet::new();
        let stale_mandate_ids: BTreeSet<String> = st
            .mandates
            .iter()
            .filter(|m| {
                m.active
                    && m.commission_versions
                        .iter()
                        .any(|(cid, ver)| cid == commission_id && *ver < next_version)
            })
            .map(|m| {
                stale_missions.insert(m.mission_id.clone());
                m.id.clone()
            })
            .collect();
        for p in st.operational_plans.iter_mut() {
            if stale_mandate_ids.contains(&p.mandate_id) && p.status != OperationalPlanStatus::Stale
            {
                p.status = OperationalPlanStatus::Stale;
                p.review_feedback = Some(format!(
                    "Commission '{commission_id}' amended to v{next_version}: {reason}"
                ));
                p.updated_at_ms = now;
            }
        }
        self.commit_event_and_persist(
            &mut st,
            rollback,
            actor,
            "amend_commission",
            commission_id,
            next_version,
            &digest,
        )?;
        Ok((updated, stale_missions.into_iter().collect()))
    }

    pub fn issue_mandate(
        &self,
        actor: &str,
        req: IssueMandateRequest,
    ) -> Result<ExecutiveMandate, String> {
        self.require_ceo_authority(actor, "issue_mandate")?;
        if req.intended_outcome.trim().is_empty() {
            return Err("issue_mandate requires non-empty 'intendedOutcome'".to_string());
        }
        let mut st = lock_unpoison(&self.state);
        let mut order_version = None;
        let mut criteria = req.acceptance_criteria;
        let mut constraints = req.constraints;
        let mut prohibitions = req.prohibitions;
        if let Some(ref oid) = req.order_id {
            let Some(o) = st.orders.iter().find(|o| o.id == *oid) else {
                return Err(format!("EXEC_ORDER_MISSING: Unknown Executive Order '{oid}'"));
            };
            if !o.status.is_live() {
                return Err(format!(
                    "EXEC_ORDER_NOT_LIVE: Executive Order '{oid}' is {:?}.",
                    o.status
                ));
            }
            order_version = Some(o.version);
            if criteria.is_empty() {
                criteria = o.acceptance_criteria.clone();
            } else {
                // Prevent a Mandate from silently dropping mandatory acceptance criteria from its parent EO!
                let missing_from_mandate: Vec<String> = o
                    .acceptance_criteria
                    .iter()
                    .filter(|ec| ec.mandatory)
                    .filter(|ec| {
                        !criteria
                            .iter()
                            .any(|mc| mc.id.eq_ignore_ascii_case(&ec.id))
                    })
                    .map(|ec| ec.id.clone())
                    .collect();
                if !missing_from_mandate.is_empty() {
                    return Err(format!(
                        "EXEC_MANDATE_DROPS_ORDER_CRITERIA: Mandate for '{oid}' drops mandatory EO criteria {missing_from_mandate:?}. Amend the Executive Order first if scope changed."
                    ));
                }
            }
            if constraints.is_empty() {
                constraints = o.constraints.clone();
            } else {
                for ec in &o.constraints {
                    if !constraints.iter().any(|c| c.eq_ignore_ascii_case(ec)) {
                        constraints.push(ec.clone());
                    }
                }
            }
            if prohibitions.is_empty() {
                prohibitions = o.prohibitions.clone();
            } else {
                for ep in &o.prohibitions {
                    if !prohibitions.iter().any(|p| p.eq_ignore_ascii_case(ep)) {
                        prohibitions.push(ep.clone());
                    }
                }
            }
        }
        if criteria.is_empty() {
            return Err(
                "EXEC_MANDATE_MISSING_CRITERIA: Mandate must carry at least one acceptance criterion. Pass 'executiveCriteria' (or 'acceptanceCriteria') as a non-empty array of strings or {id, statement, mandatory} objects."
                    .to_string(),
            );
        }
        let mut dedup_comm_ids: Vec<String> = Vec::new();
        for cid in req.commission_ids {
            if !dedup_comm_ids.iter().any(|e| e == &cid) {
                dedup_comm_ids.push(cid);
            }
        }
        let mut comm_versions = Vec::new();
        for cid in &dedup_comm_ids {
            let Some(c) = st.commissions.iter().find(|c| c.id == *cid) else {
                return Err(format!("EXEC_COMMISSION_MISSING: Unknown Commission '{cid}'"));
            };
            if !c.status.is_live() {
                return Err(format!(
                    "EXEC_COMMISSION_NOT_LIVE: Commission '{cid}' is {:?}.",
                    c.status
                ));
            }
            comm_versions.push((c.id.clone(), c.version));
        }
        if let Some(ref delib_id) = req.deliberation_id {
            match st.deliberations.iter().find(|d| d.id == *delib_id) {
                None => {
                    return Err(format!(
                        "EXEC_DELIBERATION_MISSING: Unknown deliberation '{delib_id}'."
                    ));
                }
                Some(d) if d.mission_id != req.mission_id => {
                    return Err(format!(
                        "EXEC_DELIBERATION_MISSION_MISMATCH: Deliberation '{delib_id}' belongs to '{}', not '{}'.",
                        d.mission_id, req.mission_id
                    ));
                }
                Some(_) => {}
            }
        }
        let criteria_norm =
            normalize_and_validate_criteria(criteria, "EXEC_MANDATE_MISSING_CRITERIA")?;
        let rollback = st.clone();
        let next_ver = st
            .mandates
            .iter()
            .filter(|m| m.mission_id == req.mission_id)
            .map(|m| m.version)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        for old in st
            .mandates
            .iter_mut()
            .filter(|m| m.mission_id == req.mission_id && m.active)
        {
            old.active = false;
            old.updated_at_ms = now_ms();
        }
        let constraint_ids = build_mandate_constraint_ids(&constraints, &prohibitions);
        let id = format!("MANDATE-{}-v{next_ver}", req.mission_id.to_ascii_uppercase());
        let priority_norm = if req.priority.trim().is_empty() {
            "normal".to_string()
        } else {
            req.priority
        };
        let crit_triples: Vec<(String, bool, String)> = criteria_norm
            .iter()
            .map(|c| (c.id.clone(), c.mandatory, c.statement.clone()))
            .collect();
        let mandate_digest = compute_mandate_content_digest(
            &id,
            next_ver,
            &req.mission_id,
            req.order_id.as_deref(),
            order_version,
            &comm_versions,
            req.weight.as_slug(),
            &req.intended_outcome,
            &constraints,
            &prohibitions,
            &crit_triples,
        );
        let now = now_ms();
        let requires_approval = req
            .requires_pm_plan_approval
            .unwrap_or_else(|| req.weight.requires_pm_plan_approval());
        let mandate = ExecutiveMandate {
            id: id.clone(),
            mission_id: req.mission_id,
            version: next_ver,
            order_id: req.order_id,
            order_version,
            commission_ids: dedup_comm_ids,
            commission_versions: comm_versions,
            weight: req.weight,
            intended_outcome: req.intended_outcome,
            priority: priority_norm,
            constraints,
            prohibitions,
            constraint_ids,
            acceptance_criteria: criteria_norm,
            authority_boundaries: req.authority_boundaries,
            requires_pm_plan_approval: requires_approval,
            active: true,
            issued_by_bot_id: actor.to_string(),
            issued_to_bot_id: req
                .target_pm_bot_id
                .unwrap_or_else(|| DEFAULT_PM_BOT_ID.to_string()),
            deliberation_id: req.deliberation_id,
            mandate_digest: mandate_digest.clone(),
            created_at_ms: now,
            updated_at_ms: now,
        };
        st.mandates.push(mandate.clone());
        prune_non_live(&mut st.mandates, MAX_DIRECTIVE_HISTORY, |m| m.active);
        self.commit_event_and_persist(&mut st, rollback, actor, "issue_mandate", &id, next_ver, &mandate_digest)?;
        Ok(mandate)
    }
}
