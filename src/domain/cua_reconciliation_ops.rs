// [LAYER: DOMAIN]
//! Targeted ambiguous-claim reconciliation, Single-Active-Truth fact healing, and cryptographic
//! finality-seal verification operations on [`CuaSessionBridge`] (`0%` I/O, `0` structs).

use crate::domain::cua_session_bridge::{CuaScopeLedger, CuaSessionBridge};
use crate::domain::types::cua_settlement_types::{
    compute_cua_fact_manifest_hash, compute_cua_finality_seal_with_facts,
    verify_cua_settlement_chain_strict, CuaActionFinality, CuaKnowledgeStatus, CuaSettlementKind,
};
use crate::plumbing::titan_firewall::sha256_hex;
use std::collections::BTreeMap;

impl CuaSessionBridge {
    /// Guarantees at most ONE `Active` or `UserOverridden` fact exists per `fact_key` in `ledger`,
    /// auto-superseding any stale duplicate active revisions (e.g. from crash/merge replay).
    pub(crate) fn reconcile_single_active_truth_facts(
        ledger: &mut CuaScopeLedger,
        now_ms: u64,
    ) -> usize {
        let mut max_rev: BTreeMap<String, u64> = BTreeMap::new();
        for f in &ledger.facts {
            if matches!(
                f.status,
                CuaKnowledgeStatus::Active | CuaKnowledgeStatus::UserOverridden
            ) {
                let entry = max_rev.entry(f.fact_key.clone()).or_insert(0);
                if f.revision > *entry {
                    *entry = f.revision;
                }
            }
        }
        let mut healed = 0usize;
        for f in &mut ledger.facts {
            if matches!(
                f.status,
                CuaKnowledgeStatus::Active | CuaKnowledgeStatus::UserOverridden
            ) {
                if let Some(&highest) = max_rev.get(&f.fact_key) {
                    if f.revision < highest {
                        f.status = CuaKnowledgeStatus::Superseded;
                        f.superseded_by_revision = Some(highest);
                        f.updated_at_ms = now_ms;
                        healed += 1;
                    }
                }
            }
        }
        if healed > 0 {
            ledger.conflicts_reconciled = ledger.conflicts_reconciled.saturating_add(healed as u64);
        }
        healed
    }

    /// Resolves either a specific `UnknownAmbiguous` claim (`claim_id = Some(id)`) or all
    /// unresolved ambiguous claims (`claim_id = None`), binding a SHA-256 `evidence_hash` onto
    /// each resolved claim and chaining a tamper-evident `Reconciled` receipt.
    #[allow(clippy::too_many_arguments)]
    pub fn resolve_ambiguous_claim(
        &mut self,
        scope_key: &str,
        claim_id: Option<&str>,
        observed_succeeded: bool,
        post_ui_tree_revision: u64,
        evidence_summary: &str,
        now_ms: u64,
    ) -> usize {
        let key = Self::canonical_scope_key(scope_key);
        let Some(ledger) = self.scopes.get_mut(&key) else {
            return 0;
        };
        let target_finality = if observed_succeeded {
            CuaActionFinality::PredicateVerified
        } else {
            CuaActionFinality::Aborted
        };
        let target_id = claim_id.map(str::trim).filter(|s| !s.is_empty());
        let ev_digest = sha256_hex(
            format!(
                "ambig-ev:v1|ok={observed_succeeded}|rev={post_ui_tree_revision}|sum={}",
                evidence_summary.trim()
            )
            .as_bytes(),
        )[..24]
            .to_string();
        let mut resolved = Vec::new();
        for c in &mut ledger.claims {
            if c.finality == CuaActionFinality::UnknownAmbiguous
                && target_id.is_none_or(|id| c.claim_id == id)
            {
                c.finality = target_finality;
                c.evidence_hash = Some(ev_digest.clone());
                c.updated_at_ms = now_ms;
                resolved.push((c.claim_id.clone(), c.owner_bot_id.clone(), c.fencing_epoch));
            }
        }
        if resolved.is_empty() {
            return 0;
        }
        let count = resolved.len();
        ledger.epoch = ledger.epoch.saturating_add(1);
        ledger.updated_at_ms = now_ms;
        for (cid, owner, fence) in resolved {
            Self::push_receipt(
                ledger,
                CuaSettlementKind::Reconciled,
                &cid,
                None,
                &owner,
                fence,
                post_ui_tree_revision,
                target_finality,
                evidence_summary,
                now_ms,
            );
        }
        count
    }

    /// Cryptographically verifies a sealed scope's settlement receipt chain AND its
    /// `finality_seal_hash` against the live finalized claim set and active fact manifest.
    /// Returns `false` if the scope is unsealed, has unresolved ambiguous claims, has a tampered
    /// receipt chain, or if any finalized claim or active fact was mutated after sealing.
    pub fn verify_finality_seal(&self, scope_key: &str) -> bool {
        let key = Self::canonical_scope_key(scope_key);
        let Some(ledger) = self.scopes.get(&key) else {
            return false;
        };
        let Some(ref seal) = ledger.finality_seal_hash else {
            return false;
        };
        if !verify_cua_settlement_chain_strict(
            &ledger.receipts,
            &ledger.chain_head,
            ledger.next_receipt_seq,
        ) {
            return false;
        }
        if ledger
            .claims
            .iter()
            .any(|c| c.in_progress || c.finality == CuaActionFinality::UnknownAmbiguous)
        {
            return false;
        }
        let finalized_ids: Vec<String> = ledger
            .claims
            .iter()
            .filter(|c| c.finality == CuaActionFinality::Finalized)
            .map(|c| c.claim_id.clone())
            .collect();
        if finalized_ids.is_empty() {
            return false;
        }
        let Some(fin_rec) = ledger
            .receipts
            .iter()
            .rev()
            .find(|r| r.kind == CuaSettlementKind::SessionFinalized)
        else {
            return false;
        };
        let fact_manifest = compute_cua_fact_manifest_hash(&ledger.facts);
        let expected_v2 = compute_cua_finality_seal_with_facts(
            &ledger.scope_key,
            &fin_rec.receipt_hash,
            &finalized_ids,
            &fact_manifest,
            &fin_rec.summary,
        );
        if *seal == expected_v2 {
            return true;
        }
        // Backward compatibility for v1 seals persisted prior to Pass 20.
        let expected_v1 = compute_cua_finality_seal_with_facts(
            &ledger.scope_key,
            &fin_rec.receipt_hash,
            &finalized_ids,
            "",
            &fin_rec.summary,
        );
        *seal == expected_v1
    }
}
