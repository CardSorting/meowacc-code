// [LAYER: CORE]
//! GEN-3 Executive Authority Engine (`ExecutiveGovernanceEngine`):
//! - Enforces constitutional separation of powers (CEO owns Direction, Mandates, Plan Approval &
//!   Executive Assessment; PM owns Operational Plans & Task Orders; Specialists produce evidence).
//! - Maintains a SHA-256 content-addressed, hash-chained Directive Ledger (`ExecutiveOrder`,
//!   `Commission`, `ExecutiveDeliberation`, `ExecutiveMandate`, `OperationalPlan`, `ExecutiveAssessment`).
//! - Fail-closed prerequisites: prior directive inspection before authoring, cycle & polarity conflict
//!   detection, anti-bureaucracy proportionality checks, and stale-mandate propagation on amendments.

use crate::domain::interfaces::{IBotRosterStore, IExecutiveDirectiveStore};
use crate::domain::types::autopilot_types::{DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID};
use crate::domain::types::bot_types::BotHierarchyTier;
use crate::domain::types::executive_mandate_types::{
    ExecutiveDeliberation, OperationalPlanStatus,
};
use crate::domain::types::executive_registry_types::{
    DirectiveLedgerEvent, ExecutiveDirectiveSnapshot, MAX_DIRECTIVE_EVENTS, MAX_DIRECTIVE_HISTORY,
};
use crate::domain::types::executive_types::{
    Commission, CommissionCadence, DeliberationDecision, DirectiveStatus, DirectiveWeight,
    ExecutiveCriterion, ExecutiveOrder,
};
use crate::core::executive_governance_helpers::{
    normalize_and_validate_criteria, prune_non_live, snapshot_chain_healthy,
};
use crate::plumbing::executive_governance::{
    classify_directive_weight, compute_ledger_chain_hash, compute_order_content_digest,
    detect_directive_conflicts, detect_supersession_cycle, normalize_directive_id,
    sha256_canonical_digest, DirectiveConflictProbe,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// Input for CEO Executive Deliberation (Section 2.2).
#[derive(Debug, Clone)]
pub struct DeliberationRequest {
    pub mission_id: String,
    pub registry_epoch_inspected: u64,
    pub weight: DirectiveWeight,
    pub intended_outcome: String,
    pub governing_direction_summary: String,
    pub existing_directives_sufficient: bool,
    pub conflicts_or_gaps: Vec<String>,
    pub new_direction_needed: bool,
    pub authority_and_constraints: Vec<String>,
    pub delegation_scope: String,
    pub decision: DeliberationDecision,
    pub cited_directive_ids: Vec<String>,
}

/// Input for authoring or superseding an `ExecutiveOrder` (Section 2.3).
#[derive(Debug, Clone)]
pub struct IssueOrderRequest {
    pub id: Option<String>,
    pub weight: DirectiveWeight,
    pub title: String,
    pub mission_and_outcome: String,
    pub strategic_objectives: Vec<String>,
    pub priority: String,
    pub institutional_requirements: Vec<String>,
    pub authority_and_responsibilities: Vec<String>,
    pub constraints: Vec<String>,
    pub prohibitions: Vec<String>,
    pub required_deliverables: Vec<String>,
    pub acceptance_criteria: Vec<ExecutiveCriterion>,
    pub reporting_and_escalation: String,
    pub completion_conditions: String,
    pub scope_domains: Vec<String>,
    pub standing: bool,
    pub supersedes_id: Option<String>,
    pub linked_commission_ids: Vec<String>,
    pub mission_id: Option<String>,
    pub inspected_epoch: u64,
}

/// Input for authoring or superseding a `Commission` (Section 2.4).
#[derive(Debug, Clone)]
pub struct IssueCommissionRequest {
    pub id: Option<String>,
    pub cadence: CommissionCadence,
    pub weight: DirectiveWeight,
    pub title: String,
    pub operational_responsibilities: Vec<String>,
    pub required_methodologies: Vec<String>,
    pub quality_standards: Vec<String>,
    pub technical_requirements: Vec<String>,
    pub verification_obligations: Vec<String>,
    pub authority_boundaries: Vec<String>,
    pub prohibitions: Vec<String>,
    pub failure_handling: String,
    pub reporting_expectations: String,
    pub completion_conditions: String,
    pub scope_domains: Vec<String>,
    pub justification: Option<String>,
    pub supersedes_id: Option<String>,
    pub inspected_epoch: u64,
}

/// Input for formally issuing an `ExecutiveMandate` to the PM (Section 5 Phase D).
#[derive(Debug, Clone)]
pub struct IssueMandateRequest {
    pub mission_id: String,
    pub order_id: Option<String>,
    pub commission_ids: Vec<String>,
    pub weight: DirectiveWeight,
    pub intended_outcome: String,
    pub priority: String,
    pub constraints: Vec<String>,
    pub prohibitions: Vec<String>,
    pub acceptance_criteria: Vec<ExecutiveCriterion>,
    pub authority_boundaries: Vec<String>,
    pub deliberation_id: Option<String>,
    pub target_pm_bot_id: Option<String>,
    pub requires_pm_plan_approval: Option<bool>,
}

pub const HARD_MAX_LIVE_ORDERS: usize = 256;
pub const HARD_MAX_LIVE_COMMISSIONS: usize = 256;

/// Core orchestrator enforcing GEN-3 Executive Authority, directive curation & tamper-evident lineage.
pub struct ExecutiveGovernanceEngine {
    pub(crate) store: Arc<dyn IExecutiveDirectiveStore>,
    pub(crate) roster: Arc<dyn IBotRosterStore>,
    pub(crate) state: Mutex<ExecutiveDirectiveSnapshot>,
    pub(crate) last_inspected_by_actor: Mutex<BTreeMap<String, u64>>,
    pub(crate) corrupt_quarantined: bool,
    pub(crate) chain_integrity_compromised: bool,
}

impl ExecutiveGovernanceEngine {
    pub fn new(
        store: Arc<dyn IExecutiveDirectiveStore>,
        roster: Arc<dyn IBotRosterStore>,
    ) -> Self {
        let (loaded, quarantined) = store.load_snapshot();
        let compromised = !snapshot_chain_healthy(&loaded);
        Self {
            store,
            roster,
            state: Mutex::new(loaded),
            last_inspected_by_actor: Mutex::new(BTreeMap::new()),
            corrupt_quarantined: quarantined,
            chain_integrity_compromised: compromised,
        }
    }

    pub(crate) fn require_chain_healthy(&self) -> Result<(), String> {
        if self.chain_integrity_compromised {
            return Err(
                "EXEC_LEDGER_INTEGRITY_COMPROMISED: Loaded Executive Directive Ledger failed hash-chain verification; refusing further mutations or governed dispatches until recovered by Founder."
                    .to_string(),
            );
        }
        Ok(())
    }

    pub fn snapshot(&self) -> ExecutiveDirectiveSnapshot {
        lock_unpoison(&self.state).clone()
    }

    pub fn current_epoch(&self) -> u64 {
        lock_unpoison(&self.state).epoch
    }

    pub(crate) fn require_ceo_authority(&self, actor: &str, action: &str) -> Result<(), String> {
        if actor == "studio-main" || actor == DEFAULT_CEO_BOT_ID {
            return Ok(());
        }
        if let Some(bot) = self.roster.get_bot(actor) {
            if bot.tier == BotHierarchyTier::Ceo {
                return Ok(());
            }
        }
        Err(format!(
            "EXEC_AUTHORITY_CEO_ONLY: Action '{action}' requires CEO (`{DEFAULT_CEO_BOT_ID}`) or Founder (`studio-main`) authority; denied for '{actor}'."
        ))
    }

    pub(crate) fn require_pm_authority(&self, actor: &str, action: &str) -> Result<(), String> {
        if actor == "studio-main" || actor == DEFAULT_PM_BOT_ID {
            return Ok(());
        }
        if let Some(bot) = self.roster.get_bot(actor) {
            if bot.tier == BotHierarchyTier::Pm {
                return Ok(());
            }
        }
        Err(format!(
            "EXEC_AUTHORITY_PM_ONLY: Action '{action}' requires Program Manager (`{DEFAULT_PM_BOT_ID}`) authority; denied for '{actor}'."
        ))
    }

    pub(crate) fn require_directives_inspected(
        &self,
        actor: &str,
        claimed_epoch: u64,
        current_epoch: u64,
    ) -> Result<(), String> {
        let recorded = lock_unpoison(&self.last_inspected_by_actor)
            .get(actor)
            .copied();
        match recorded {
            Some(ep) if ep == current_epoch && claimed_epoch == current_epoch => Ok(()),
            Some(ep) if ep != current_epoch => Err(format!(
                "EXEC_DIRECTIVES_INSPECTION_STALE: '{actor}' last inspected directives at epoch {ep}, current epoch is {current_epoch}. Re-run `ceo_inspect_directives` before authoring."
            )),
            Some(ep) => Err(format!(
                "EXEC_DIRECTIVES_EPOCH_MISMATCH: claimed inspectedEpoch={claimed_epoch} does not match recorded epoch={ep}."
            )),
            None => Err(format!(
                "EXEC_DIRECTIVES_NOT_INSPECTED: '{actor}' must call `ceo_inspect_directives` before authoring or amending executive directives."
            )),
        }
    }

    /// Atomic commit-or-rollback persistence: caller supplies the pre-mutation `rollback`
    /// snapshot; if disk persistence fails (Storage DR safe mode, symlink, ENOSPC), `*st` is
    /// restored byte-for-byte so memory and disk can NEVER diverge.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn commit_event_and_persist(
        &self,
        st: &mut ExecutiveDirectiveSnapshot,
        rollback: ExecutiveDirectiveSnapshot,
        actor: &str,
        action: &str,
        entity_id: &str,
        version: u32,
        content_digest: &str,
    ) -> Result<(), String> {
        if let Err(err) = self.require_chain_healthy() {
            *st = rollback;
            return Err(err);
        }
        let now = now_ms();
        let seq = st.next_seq;
        let prev_hash = st.ledger_chain_hash.clone();
        let chain_hash = compute_ledger_chain_hash(
            &prev_hash,
            seq,
            actor,
            action,
            entity_id,
            version,
            content_digest,
        );
        st.next_seq = st.next_seq.saturating_add(1);
        st.epoch = st.epoch.saturating_add(1);
        st.ledger_chain_hash = chain_hash.clone();
        st.events.push(DirectiveLedgerEvent {
            seq,
            timestamp_ms: now,
            actor_bot_id: actor.to_string(),
            action: action.to_string(),
            entity_id: entity_id.to_string(),
            version,
            content_digest: content_digest.to_string(),
            prev_chain_hash: prev_hash,
            chain_hash,
        });
        if st.events.len() > MAX_DIRECTIVE_EVENTS {
            let excess = st.events.len() - MAX_DIRECTIVE_EVENTS;
            st.events.drain(0..excess);
        }
        if let Err(err) = self.store.save_snapshot(st) {
            *st = rollback;
            return Err(err);
        }
        let md = self.render_directives_markdown(st);
        let _ = self.store.save_directives_markdown(&md);
        Ok(())
    }

    pub fn inspect_directives(
        &self,
        actor: &str,
        objective: &str,
        affected_zones: &[String],
    ) -> Value {
        let st = lock_unpoison(&self.state);
        let standing_cov = st.orders.iter().any(|o| o.standing && o.status.is_live())
            || st
                .commissions
                .iter()
                .any(|c| c.cadence == CommissionCadence::Standing && c.status.is_live());
        let domain_match = !objective.trim().is_empty() && {
            let low = objective.to_ascii_lowercase();
            st.orders.iter().any(|o| {
                o.standing
                    && o.status.is_live()
                    && o.scope_domains
                        .iter()
                        .any(|d| !d.is_empty() && low.contains(&d.to_ascii_lowercase()))
            }) || st.commissions.iter().any(|c| {
                c.cadence == CommissionCadence::Standing
                    && c.status.is_live()
                    && c.scope_domains
                        .iter()
                        .any(|d| !d.is_empty() && low.contains(&d.to_ascii_lowercase()))
            })
        };
        let (rec_weight, weight_reasons) =
            classify_directive_weight(objective, affected_zones, domain_match);
        let active_orders: Vec<ExecutiveOrder> = st
            .orders
            .iter()
            .filter(|o| o.status.is_live())
            .cloned()
            .collect();
        let active_commissions: Vec<Commission> = st
            .commissions
            .iter()
            .filter(|c| c.status.is_live())
            .cloned()
            .collect();
        let superseded_ids: Vec<String> = st
            .orders
            .iter()
            .filter(|o| o.status == DirectiveStatus::Superseded)
            .map(|o| o.id.clone())
            .chain(
                st.commissions
                    .iter()
                    .filter(|c| c.status == DirectiveStatus::Superseded)
                    .map(|c| c.id.clone()),
            )
            .collect();
        let epoch = st.epoch;
        let chain_hash = st.ledger_chain_hash.clone();
        drop(st);
        lock_unpoison(&self.last_inspected_by_actor).insert(actor.to_string(), epoch);
        json!({
            "ok": true,
            "inspectedBy": actor,
            "registryEpoch": epoch,
            "ledgerChainHash": chain_hash,
            "recommendedWeight": rec_weight,
            "weightReasons": weight_reasons,
            "hasStandingDirectives": standing_cov,
            "matchingStandingCoverage": domain_match,
            "activeOrders": active_orders,
            "activeCommissions": active_commissions,
            "supersededDirectiveIds": superseded_ids,
        })
    }

    pub fn record_deliberation(
        &self,
        actor: &str,
        req: DeliberationRequest,
    ) -> Result<ExecutiveDeliberation, String> {
        self.require_ceo_authority(actor, "ceo_deliberate")?;
        if req.intended_outcome.trim().is_empty()
            || req.governing_direction_summary.trim().is_empty()
            || req.delegation_scope.trim().is_empty()
        {
            return Err(
                "ceo_deliberate requires non-empty 'intendedOutcome', 'governingDirectionSummary', and 'delegationScope'."
                    .to_string(),
            );
        }
        let mut st = lock_unpoison(&self.state);
        self.require_directives_inspected(actor, req.registry_epoch_inspected, st.epoch)?;
        // Reject hallucinated directive citations in executive deliberation.
        for cid in &req.cited_directive_ids {
            let exists = st.orders.iter().any(|o| o.id == *cid)
                || st.commissions.iter().any(|c| c.id == *cid);
            if !exists {
                return Err(format!(
                    "EXEC_CITED_DIRECTIVE_MISSING: Deliberation cites unknown directive '{cid}'."
                ));
            }
        }
        let rollback = st.clone();
        let now = now_ms();
        let id = format!("DELIB-{}-{}", st.next_seq, now % 10_000);
        let (_, weight_reasons) = classify_directive_weight(&req.intended_outcome, &[], false);
        let delib = ExecutiveDeliberation {
            id: id.clone(),
            mission_id: req.mission_id,
            author_bot_id: actor.to_string(),
            registry_epoch_inspected: st.epoch,
            weight: req.weight,
            weight_reasons,
            intended_outcome: req.intended_outcome,
            governing_direction_summary: req.governing_direction_summary,
            existing_directives_sufficient: req.existing_directives_sufficient,
            conflicts_or_gaps: req.conflicts_or_gaps,
            new_direction_needed: req.new_direction_needed,
            authority_and_constraints: req.authority_and_constraints,
            delegation_scope: req.delegation_scope,
            decision: req.decision,
            cited_directive_ids: req.cited_directive_ids,
            created_at_ms: now,
        };
        let digest = sha256_canonical_digest(&[
            &delib.id,
            &delib.mission_id,
            &delib.intended_outcome,
            &delib.delegation_scope,
            delib.weight.as_slug(),
        ]);
        st.deliberations.push(delib.clone());
        if st.deliberations.len() > MAX_DIRECTIVE_HISTORY {
            let excess = st.deliberations.len() - MAX_DIRECTIVE_HISTORY;
            st.deliberations.drain(0..excess);
        }
        self.commit_event_and_persist(&mut st, rollback, actor, "ceo_deliberate", &id, 1, &digest)?;
        lock_unpoison(&self.last_inspected_by_actor).insert(actor.to_string(), st.epoch);
        Ok(delib)
    }

    pub fn issue_executive_order(
        &self,
        actor: &str,
        req: IssueOrderRequest,
    ) -> Result<ExecutiveOrder, String> {
        self.require_ceo_authority(actor, "issue_executive_order")?;
        if req.title.trim().is_empty() || req.mission_and_outcome.trim().is_empty() {
            return Err(
                "issue_executive_order requires non-empty 'title' and 'missionAndOutcome'"
                    .to_string(),
            );
        }
        if req.acceptance_criteria.is_empty() {
            return Err(
                "EXEC_ORDER_MISSING_CRITERIA: Executive Order must define at least one acceptance criterion."
                    .to_string(),
            );
        }
        let mut st = lock_unpoison(&self.state);
        self.require_chain_healthy()?;
        self.require_directives_inspected(actor, req.inspected_epoch, st.epoch)?;
        let live_orders = st
            .orders
            .iter()
            .filter(|o| o.status.is_live() || o.standing)
            .count();
        if live_orders >= HARD_MAX_LIVE_ORDERS {
            return Err(format!(
                "EXEC_DIRECTIVE_CAP_REACHED: Live/standing Executive Orders reached hard cap ({live_orders}/{HARD_MAX_LIVE_ORDERS}); close or supersede obsolete orders first."
            ));
        }

        let id = req
            .id
            .as_deref()
            .map(|s| {
                let norm = normalize_directive_id(s, &format!("EO-{}", st.next_seq));
                if norm.starts_with("EO-") { norm } else { format!("EO-{norm}") }
            })
            .unwrap_or_else(|| format!("EO-{:04}", st.next_seq));
        if st.orders.iter().any(|o| o.id == id) {
            return Err(format!(
                "EXEC_ORDER_ID_EXISTS: '{id}' already exists; use `amend_executive_order` or supersede."
            ));
        }
        if let Some(ref sup_id) = req.supersedes_id {
            if !st.orders.iter().any(|o| o.id == *sup_id) {
                return Err(format!(
                    "EXEC_SUPERSESSION_TARGET_MISSING: Unknown Executive Order '{sup_id}'."
                ));
            }
            let edges: Vec<(String, String)> = st
                .orders
                .iter()
                .filter_map(|o| o.supersedes_id.as_ref().map(|s| (o.id.clone(), s.clone())))
                .collect();
            if detect_supersession_cycle(&edges, &id, sup_id) {
                return Err(format!(
                    "EXEC_SUPERSESSION_CYCLE: '{id}' -> '{sup_id}' introduces a cycle."
                ));
            }
        }
        for cid in &req.linked_commission_ids {
            match st.commissions.iter().find(|c| c.id == *cid) {
                Some(c) if c.status.is_live() => {}
                Some(c) => {
                    return Err(format!(
                        "EXEC_LINKED_COMMISSION_NOT_LIVE: Commission '{cid}' is {:?}.",
                        c.status
                    ));
                }
                None => {
                    return Err(format!(
                        "EXEC_LINKED_COMMISSION_MISSING: Unknown Commission '{cid}'."
                    ));
                }
            }
        }
        let probes: Vec<DirectiveConflictProbe<'_>> = st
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
        let mut conflicts = detect_directive_conflicts(
            &id,
            &req.title,
            &req.scope_domains,
            &req.strategic_objectives,
            &req.prohibitions,
            req.supersedes_id.as_deref(),
            None,
            &probes,
        );
        // Cross-type polarity check: an Executive Order must not contradict a live Commission!
        let comm_probes: Vec<DirectiveConflictProbe<'_>> = st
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
        conflicts.extend(detect_directive_conflicts(
            &id,
            "",
            &req.scope_domains,
            &req.strategic_objectives,
            &req.prohibitions,
            None,
            None,
            &comm_probes,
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
        let criteria = normalize_and_validate_criteria(
            req.acceptance_criteria,
            "EXEC_ORDER_MISSING_CRITERIA",
        )?;
        let crit_triples: Vec<(String, bool, String)> = criteria
            .iter()
            .map(|c| (c.id.clone(), c.mandatory, c.statement.clone()))
            .collect();
        let priority_norm = if req.priority.trim().is_empty() {
            "normal".to_string()
        } else {
            req.priority
        };
        let digest = compute_order_content_digest(
            &id,
            1,
            &req.title,
            &req.mission_and_outcome,
            &priority_norm,
            &req.constraints,
            &req.prohibitions,
            &crit_triples,
        );
        let order = ExecutiveOrder {
            id: id.clone(),
            version: 1,
            status: DirectiveStatus::Active,
            weight: req.weight,
            title: req.title,
            mission_and_outcome: req.mission_and_outcome,
            strategic_objectives: req.strategic_objectives,
            priority: priority_norm,
            institutional_requirements: req.institutional_requirements,
            authority_and_responsibilities: req.authority_and_responsibilities,
            constraints: req.constraints,
            prohibitions: req.prohibitions,
            required_deliverables: req.required_deliverables,
            acceptance_criteria: criteria,
            reporting_and_escalation: req.reporting_and_escalation,
            completion_conditions: req.completion_conditions,
            scope_domains: req.scope_domains,
            standing: req.standing,
            supersedes_id: req.supersedes_id.clone(),
            superseded_by_id: None,
            amends_id: None,
            linked_commission_ids: req.linked_commission_ids,
            author_bot_id: actor.to_string(),
            mission_id: req.mission_id,
            content_digest: digest.clone(),
            created_at_ms: now,
            updated_at_ms: now,
        };
        if let Some(ref sup_id) = req.supersedes_id {
            if let Some(old) = st.orders.iter_mut().find(|o| o.id == *sup_id) {
                old.status = DirectiveStatus::Superseded;
                old.superseded_by_id = Some(id.clone());
                old.updated_at_ms = now;
            }
            // Propagate staleness onto Operational Plans bound to the superseded Executive Order!
            for p in st.operational_plans.iter_mut() {
                if p.order_id.as_deref() == Some(sup_id.as_str())
                    && p.status != OperationalPlanStatus::Stale
                {
                    p.status = OperationalPlanStatus::Stale;
                    p.review_feedback = Some(format!(
                        "Executive Order '{sup_id}' superseded by '{id}'."
                    ));
                    p.updated_at_ms = now;
                }
            }
        }
        st.orders.push(order.clone());
        prune_non_live(&mut st.orders, MAX_DIRECTIVE_HISTORY, |o| o.status.is_live() || o.standing);
        self.commit_event_and_persist(&mut st, rollback, actor, "issue_executive_order", &id, 1, &digest)?;
        lock_unpoison(&self.last_inspected_by_actor).insert(actor.to_string(), st.epoch);
        Ok(order)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn amend_executive_order(
        &self,
        actor: &str,
        order_id: &str,
        mission_and_outcome: Option<String>,
        priority: Option<String>,
        constraints: Option<Vec<String>>,
        prohibitions: Option<Vec<String>>,
        acceptance_criteria: Option<Vec<ExecutiveCriterion>>,
        reason: &str,
    ) -> Result<(ExecutiveOrder, Vec<String>), String> {
        self.require_ceo_authority(actor, "amend_executive_order")?;
        if reason.trim().is_empty() {
            return Err("amend_executive_order requires non-empty 'reason'".to_string());
        }
        let mut st = lock_unpoison(&self.state);
        let Some(idx) = st.orders.iter().position(|o| o.id == order_id) else {
            return Err(format!("Unknown Executive Order '{order_id}'"));
        };
        if !st.orders[idx].status.is_live() {
            return Err(format!(
                "EXEC_ORDER_NOT_LIVE: Cannot amend '{order_id}' in status {:?}.",
                st.orders[idx].status
            ));
        }
        // Re-verify conflict freedom against all other live Executive Orders BEFORE mutating!
        let cand_title = st.orders[idx].title.clone();
        let cand_domains = st.orders[idx].scope_domains.clone();
        let cand_objs = st.orders[idx].strategic_objectives.clone();
        let cand_prohs = prohibitions
            .clone()
            .unwrap_or_else(|| st.orders[idx].prohibitions.clone());
        let probes: Vec<DirectiveConflictProbe<'_>> = st
            .orders
            .iter()
            .filter(|o| o.status.is_live() && o.id != order_id)
            .map(|o| DirectiveConflictProbe {
                id: &o.id,
                title: &o.title,
                scope_domains: &o.scope_domains,
                required_actions: &o.strategic_objectives,
                prohibitions: &o.prohibitions,
            })
            .collect();
        let mut conflicts = detect_directive_conflicts(
            order_id,
            &cand_title,
            &cand_domains,
            &cand_objs,
            &cand_prohs,
            None,
            Some(order_id),
            &probes,
        );
        let comm_probes: Vec<DirectiveConflictProbe<'_>> = st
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
        conflicts.extend(detect_directive_conflicts(
            order_id,
            "",
            &cand_domains,
            &cand_objs,
            &cand_prohs,
            None,
            None,
            &comm_probes,
        ));
        if !conflicts.is_empty() {
            return Err(format!(
                "EXEC_DIRECTIVE_CONFLICT: Amendment introduces {} conflict(s): {}",
                conflicts.len(),
                conflicts
                    .iter()
                    .map(|c| format!("[{}] {}", c.kind, c.detail))
                    .collect::<Vec<_>>()
                    .join(" | ")
            ));
        }
        let validated_ac = match acceptance_criteria {
            Some(ac) => Some(normalize_and_validate_criteria(ac, "EXEC_ORDER_MISSING_CRITERIA")?),
            None => None,
        };
        let rollback = st.clone();
        let now = now_ms();
        let next_version = st.orders[idx].version.saturating_add(1);
        if let Some(m) = mission_and_outcome.filter(|s| !s.trim().is_empty()) {
            st.orders[idx].mission_and_outcome = m;
        }
        if let Some(p) = priority.filter(|s| !s.trim().is_empty()) {
            st.orders[idx].priority = p;
        }
        if let Some(c) = constraints {
            st.orders[idx].constraints = c;
        }
        if let Some(p) = prohibitions {
            st.orders[idx].prohibitions = p;
        }
        if let Some(ac) = validated_ac {
            st.orders[idx].acceptance_criteria = ac;
        }
        st.orders[idx].version = next_version;
        st.orders[idx].status = DirectiveStatus::Amended;
        st.orders[idx].updated_at_ms = now;
        let crit_triples: Vec<(String, bool, String)> = st.orders[idx]
            .acceptance_criteria
            .iter()
            .map(|c| (c.id.clone(), c.mandatory, c.statement.clone()))
            .collect();
        let digest = compute_order_content_digest(
            &st.orders[idx].id,
            next_version,
            &st.orders[idx].title,
            &st.orders[idx].mission_and_outcome,
            &st.orders[idx].priority,
            &st.orders[idx].constraints,
            &st.orders[idx].prohibitions,
            &crit_triples,
        );
        st.orders[idx].content_digest = digest.clone();
        let updated = st.orders[idx].clone();

        let mut stale_missions = BTreeSet::new();
        for p in st.operational_plans.iter_mut() {
            if p.order_id.as_deref() == Some(order_id)
                && p.order_version.unwrap_or(0) < next_version
                && p.status != OperationalPlanStatus::Stale
            {
                p.status = OperationalPlanStatus::Stale;
                p.review_feedback = Some(format!(
                    "Executive Order '{order_id}' amended to v{next_version}: {reason}"
                ));
                p.updated_at_ms = now;
                stale_missions.insert(p.mission_id.clone());
            }
        }
        for m in st.mandates.iter() {
            if m.active
                && m.order_id.as_deref() == Some(order_id)
                && m.order_version.unwrap_or(0) < next_version
            {
                stale_missions.insert(m.mission_id.clone());
            }
        }
        self.commit_event_and_persist(
            &mut st,
            rollback,
            actor,
            "amend_executive_order",
            order_id,
            next_version,
            &digest,
        )?;
        Ok((updated, stale_missions.into_iter().collect()))
    }
}
