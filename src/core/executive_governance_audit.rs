// [LAYER: CORE]
//! Cryptographic Ledger Audit, Event-to-Entity Lineage Verification, Orphan Reference Checks,
//! and Markdown Registry rendering for
//! [`ExecutiveGovernanceEngine`](crate::core::executive_governance::ExecutiveGovernanceEngine).

use crate::core::executive_governance::ExecutiveGovernanceEngine;
use crate::domain::types::executive_mandate_types::OperationalPlanStatus;
use crate::domain::types::executive_registry_types::{
    ExecutiveDirectiveSnapshot, GENESIS_CHAIN_HASH,
};
use crate::plumbing::executive_governance::{
    compute_assessment_content_digest, compute_commission_content_digest,
    compute_ledger_chain_hash, compute_mandate_content_digest, compute_order_content_digest,
    compute_plan_content_digest,
};
use crate::plumbing::hash_and_math::lock_unpoison;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

impl ExecutiveGovernanceEngine {
    pub fn verify_ledger_integrity(&self) -> Value {
        let store_check = self.store.verify_store_integrity();
        let st = lock_unpoison(&self.state);
        let mut discrepancies = Vec::new();
        if self.corrupt_quarantined {
            discrepancies.push("EXEC_STORE_QUARANTINED_CORRUPT_FILE".to_string());
        }
        if self.chain_integrity_compromised {
            discrepancies.push("EXEC_LEDGER_INTEGRITY_COMPROMISED_ON_LOAD".to_string());
        }
        if !store_check["healthy"].as_bool().unwrap_or(true) {
            discrepancies.push(format!("EXEC_STORE_UNHEALTHY: {}", store_check["error"]));
        }
        if let Some(disk_hash) = store_check.get("ledgerChainHash").and_then(Value::as_str) {
            if disk_hash != st.ledger_chain_hash {
                discrepancies.push("EXEC_DISK_STATE_DIVERGENCE".to_string());
            }
        }
        if let Some(first) = st.events.first() {
            let mut prev = first.prev_chain_hash.clone();
            let mut expected_seq = first.seq;
            if first.seq == 1 && prev != GENESIS_CHAIN_HASH {
                discrepancies.push("EXEC_CHAIN_BAD_GENESIS".to_string());
            }
            for ev in &st.events {
                if ev.seq != expected_seq {
                    discrepancies.push(format!("EXEC_CHAIN_SEQ_GAP_AT_{}", ev.seq));
                    break;
                }
                if ev.prev_chain_hash != prev {
                    discrepancies.push(format!("EXEC_CHAIN_BREAK_AT_SEQ_{}", ev.seq));
                    break;
                }
                let expected = compute_ledger_chain_hash(
                    &ev.prev_chain_hash,
                    ev.seq,
                    &ev.actor_bot_id,
                    &ev.action,
                    &ev.entity_id,
                    ev.version,
                    &ev.content_digest,
                );
                if ev.chain_hash != expected {
                    discrepancies.push(format!("EXEC_CHAIN_HASH_MISMATCH_AT_SEQ_{}", ev.seq));
                    break;
                }
                prev = ev.chain_hash.clone();
                expected_seq = expected_seq.saturating_add(1);
            }
            if st
                .events
                .last()
                .is_some_and(|l| l.chain_hash != st.ledger_chain_hash)
            {
                discrepancies.push("EXEC_CHAIN_TIP_MISMATCH".to_string());
            }
        }

        // End-to-end cryptographic content-digest recomputation over EVERY stored entity!
        for o in &st.orders {
            let triples: Vec<(String, bool, String)> = o
                .acceptance_criteria
                .iter()
                .map(|c| (c.id.clone(), c.mandatory, c.statement.clone()))
                .collect();
            let expected = compute_order_content_digest(
                &o.id,
                o.version,
                &o.title,
                &o.mission_and_outcome,
                &o.priority,
                &o.constraints,
                &o.prohibitions,
                &triples,
            );
            if o.content_digest != expected {
                discrepancies.push(format!("EXEC_CONTENT_DIGEST_TAMPERED:{}", o.id));
            }
        }
        for c in &st.commissions {
            let expected = compute_commission_content_digest(
                &c.id,
                c.version,
                &c.title,
                &c.operational_responsibilities,
                &c.quality_standards,
                &c.prohibitions,
            );
            if c.content_digest != expected {
                discrepancies.push(format!("EXEC_CONTENT_DIGEST_TAMPERED:{}", c.id));
            }
        }
        for m in &st.mandates {
            let triples: Vec<(String, bool, String)> = m
                .acceptance_criteria
                .iter()
                .map(|c| (c.id.clone(), c.mandatory, c.statement.clone()))
                .collect();
            let expected = compute_mandate_content_digest(
                &m.id,
                m.version,
                &m.mission_id,
                m.order_id.as_deref(),
                m.order_version,
                &m.commission_versions,
                m.weight.as_slug(),
                &m.intended_outcome,
                &m.constraints,
                &m.prohibitions,
                &triples,
            );
            if m.mandate_digest != expected {
                discrepancies.push(format!("EXEC_CONTENT_DIGEST_TAMPERED:{}", m.id));
            }
        }
        for p in &st.operational_plans {
            let expected = compute_plan_content_digest(
                &p.id,
                &p.mandate_id,
                &p.mandate_digest,
                &p.restated_objective,
                &p.workstreams,
                &p.preserved_criteria_ids,
                &p.preserved_constraint_ids,
            );
            if p.content_digest != expected {
                discrepancies.push(format!("EXEC_CONTENT_DIGEST_TAMPERED:{}", p.id));
            }
        }
        for a in &st.assessments {
            let disp_s = format!("{:?}", a.disposition);
            let expected = compute_assessment_content_digest(
                &a.id,
                &a.mandate_id,
                &a.mandate_digest,
                &disp_s,
                &a.summary,
            );
            if a.content_digest != expected {
                discrepancies.push(format!("EXEC_CONTENT_DIGEST_TAMPERED:{}", a.id));
            }
        }

        // Event-to-entity lineage cross-check + orphan reference detection.
        let has_full_history = st.events.first().is_some_and(|e| e.seq == 1);
        let mut latest_ev: BTreeMap<&str, (u32, &str)> = BTreeMap::new();
        for ev in &st.events {
            if matches!(
                ev.action.as_str(),
                "issue_executive_order"
                    | "amend_executive_order"
                    | "issue_commission"
                    | "amend_commission"
                    | "issue_mandate"
                    | "pm_submit_operational_plan"
                    | "ceo_approve_operational_plan"
                    | "ceo_request_plan_revision"
                    | "submit_executive_assessment"
            ) {
                latest_ev.insert(ev.entity_id.as_str(), (ev.version, ev.content_digest.as_str()));
            }
        }
        let approved_plan_events: BTreeSet<&str> = st
            .events
            .iter()
            .filter(|ev| ev.action == "ceo_approve_operational_plan")
            .map(|ev| ev.entity_id.as_str())
            .collect();
        for o in st.orders.iter().filter(|o| o.status.is_live()) {
            check_event_match(&latest_ev, has_full_history, &o.id, o.version, &o.content_digest, &mut discrepancies);
            for cid in &o.linked_commission_ids {
                if !st.commissions.iter().any(|c| c.id == *cid && c.status.is_live()) {
                    discrepancies.push(format!("EXEC_DANGLING_COMMISSION_LINK:{}:{cid}", o.id));
                }
            }
        }
        for c in st.commissions.iter().filter(|c| c.status.is_live()) {
            check_event_match(&latest_ev, has_full_history, &c.id, c.version, &c.content_digest, &mut discrepancies);
        }
        for m in st.mandates.iter().filter(|m| m.active) {
            check_event_match(&latest_ev, has_full_history, &m.id, m.version, &m.mandate_digest, &mut discrepancies);
            if let Some(ref oid) = m.order_id {
                if !st.orders.iter().any(|o| o.id == *oid) {
                    discrepancies.push(format!("EXEC_ORPHAN_MANDATE_REF:{}:{oid}", m.id));
                }
            }
            for cid in &m.commission_ids {
                if !st.commissions.iter().any(|c| c.id == *cid) {
                    discrepancies.push(format!("EXEC_ORPHAN_MANDATE_REF:{}:{cid}", m.id));
                }
            }
        }
        for p in &st.operational_plans {
            check_event_match(&latest_ev, has_full_history, &p.id, 1, &p.content_digest, &mut discrepancies);
            if matches!(p.status, OperationalPlanStatus::Approved | OperationalPlanStatus::Active) {
                match st.mandates.iter().find(|m| m.id == p.mandate_id) {
                    None => {
                        discrepancies.push(format!("EXEC_ORPHAN_PLAN_REF:{}:{}", p.id, p.mandate_id));
                    }
                    Some(m) => {
                        if m.mandate_digest != p.mandate_digest {
                            discrepancies.push(format!("EXEC_PLAN_DIGEST_DRIFT:{}", p.id));
                        }
                        if p.status == OperationalPlanStatus::Approved
                            && m.requires_pm_plan_approval
                            && has_full_history
                            && !approved_plan_events.contains(p.id.as_str())
                        {
                            discrepancies.push(format!("EXEC_FORGED_PLAN_APPROVAL:{}", p.id));
                        }
                    }
                }
            }
        }
        for a in &st.assessments {
            check_event_match(&latest_ev, has_full_history, &a.id, 1, &a.content_digest, &mut discrepancies);
        }

        let stale_mandates: Vec<String> = st
            .mandates
            .iter()
            .filter(|m| m.active && self.is_mandate_stale_locked(&st, m))
            .map(|m| m.id.clone())
            .collect();
        let pending_reviews: Vec<String> = st
            .operational_plans
            .iter()
            .filter(|p| p.status == OperationalPlanStatus::PendingExecutiveReview)
            .map(|p| p.id.clone())
            .collect();
        let active_order_ids: BTreeSet<String> = st
            .orders
            .iter()
            .filter(|o| o.status.is_live())
            .map(|o| o.id.clone())
            .collect();
        json!({
            "healthy": discrepancies.is_empty(),
            "epoch": st.epoch,
            "ledgerChainHash": st.ledger_chain_hash,
            "activeOrdersCount": active_order_ids.len(),
            "activeCommissionsCount": st.commissions.iter().filter(|c| c.status.is_live()).count(),
            "activeMandatesCount": st.mandates.iter().filter(|m| m.active).count(),
            "pendingPlanReviews": pending_reviews,
            "staleMandates": stale_mandates,
            "eventCount": st.events.len(),
            "storeIntegrity": store_check,
            "discrepancies": discrepancies,
        })
    }

    pub(crate) fn render_directives_markdown(&self, st: &ExecutiveDirectiveSnapshot) -> String {
        let mut md = format!(
            "# GEN-3 Executive Directives Registry\n\n> Epoch: `{}` · Ledger Chain: `{}`\n\n",
            st.epoch,
            &st.ledger_chain_hash[..st.ledger_chain_hash.len().min(16)]
        );
        md.push_str("## Active Executive Orders\n\n");
        let live_orders: Vec<_> = st.orders.iter().filter(|o| o.status.is_live()).collect();
        if live_orders.is_empty() {
            md.push_str("_No active Executive Orders._\n\n");
        } else {
            md.push_str("| ID | Version | Weight | Status | Priority | Title |\n| :--- | :--- | :--- | :--- | :--- | :--- |\n");
            for o in live_orders {
                md.push_str(&format!(
                    "| `{}` | `v{}` | `{}` | `{:?}` | `{}` | {} |\n",
                    o.id,
                    o.version,
                    o.weight.as_slug(),
                    o.status,
                    o.priority,
                    o.title
                ));
            }
            md.push('\n');
        }
        md.push_str("## Active Commissions\n\n");
        let live_comms: Vec<_> = st.commissions.iter().filter(|c| c.status.is_live()).collect();
        if live_comms.is_empty() {
            md.push_str("_No active Commissions._\n\n");
        } else {
            md.push_str("| ID | Version | Cadence | Weight | Title |\n| :--- | :--- | :--- | :--- | :--- |\n");
            for c in live_comms {
                md.push_str(&format!(
                    "| `{}` | `v{}` | `{:?}` | `{}` | {} |\n",
                    c.id,
                    c.version,
                    c.cadence,
                    c.weight.as_slug(),
                    c.title
                ));
            }
            md.push('\n');
        }
        md.push_str("## Pending Operational Plan Reviews\n\n");
        let pending: Vec<_> = st
            .operational_plans
            .iter()
            .filter(|p| p.status == OperationalPlanStatus::PendingExecutiveReview)
            .collect();
        if pending.is_empty() {
            md.push_str("_No plans awaiting CEO review._\n");
        } else {
            for p in pending {
                md.push_str(&format!(
                    "- `{}` (mission=`{}`, mandate=`{}`): {}\n",
                    p.id, p.mission_id, p.mandate_id, p.restated_objective
                ));
            }
        }
        md
    }
}

fn check_event_match(
    latest_ev: &BTreeMap<&str, (u32, &str)>,
    has_full_history: bool,
    id: &str,
    version: u32,
    digest: &str,
    discrepancies: &mut Vec<String>,
) {
    match latest_ev.get(id) {
        Some(&(v, d)) if v != version || d != digest => {
            discrepancies.push(format!("EXEC_UNAUDITED_ENTITY_MUTATION:{id}"));
        }
        None if has_full_history => {
            discrepancies.push(format!("EXEC_FORGED_ENTITY_WITHOUT_EVENT:{id}"));
        }
        _ => {}
    }
}
