// [LAYER: DOMAIN]
//! Pure, scope-isolated Computer-Use Session-Context Bridge (`0%` I/O, `<= 3` structs):
//! - Partitions all CUA action claims, reconciled desktop facts, and hash-chained settlement
//!   receipts strictly by `scope_key` (`direct:<session>`, `project:<id>`, `workspace:global`)
//!   to eliminate cross-session / cross-project context leaks.
//! - Prevents duplicate & triple GUI execution via deterministic `claim_or_dedup_action`.
//! - Enforces monotonic `fencing_epoch` settlement, knowledge supersession, human-override drift
//!   invalidation, self-healing reconciliation, SHA-256 finality sealing, and bounded KV-safe
//!   prompt deltas / compaction anchors.

use crate::domain::types::cua_lease_types::CuaExecutionLease;
use crate::domain::types::cua_settlement_types::{
    compute_cua_fact_manifest_hash, compute_cua_finality_seal_with_facts, compute_cua_receipt_hash,
    format_cua_scope_delta, normalize_cua_action_signature, normalize_cua_fact_key,
    verify_cua_settlement_chain_strict, CuaActionClaim, CuaActionFinality, CuaClaimDisposition,
    CuaKnowledgeStatus, CuaReconciledFact, CuaSettlementKind, CuaSettlementReceipt,
    CUA_GENESIS_RECEIPT_HASH, MAX_CUA_CLAIMS_PER_SCOPE, MAX_CUA_FACTS_PER_SCOPE,
    MAX_CUA_RECEIPTS_PER_SCOPE, MAX_CUA_SCOPES, STALE_CUA_CLAIM_MS,
};
use crate::plumbing::titan_firewall::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn clip(raw: &str, max_chars: usize) -> String {
    raw.trim().chars().take(max_chars).collect()
}

/// Struct 1: One tenant-isolated CUA session ledger (`direct:*`, `project:*`, or `workspace:global`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CuaScopeLedger {
    pub scope_key: String,
    pub epoch: u64,
    pub next_fencing_epoch: u64,
    pub next_receipt_seq: u64,
    pub next_claim_seq: u64,
    pub chain_head: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finality_seal_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_lease: Option<CuaExecutionLease>,
    pub dedup_hits_saved: u64,
    #[serde(default)]
    pub stale_writes_rejected: u64,
    #[serde(default)]
    pub conflicts_reconciled: u64,
    pub last_reconciled_at_ms: u64,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub claims: Vec<CuaActionClaim>,
    #[serde(default)]
    pub facts: Vec<CuaReconciledFact>,
    #[serde(default)]
    pub receipts: Vec<CuaSettlementReceipt>,
}

/// Struct 2: Deterministic audit and self-healing reconciliation/finality report for a CUA scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CuaReconciliationReport {
    pub scope_key: String,
    pub epoch: u64,
    pub chain_valid: bool,
    pub chain_head: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finality_seal_hash: Option<String>,
    pub orphaned_claims_aborted: usize,
    pub stale_facts_marked: usize,
    pub superseded_facts_count: usize,
    pub active_facts_count: usize,
    pub settled_claims_count: usize,
    pub finalized_claims_count: usize,
    pub dedup_hits_saved: u64,
    #[serde(default)]
    pub stale_writes_rejected: u64,
    #[serde(default)]
    pub conflicts_reconciled: u64,
    #[serde(default)]
    pub unresolved_ambiguous_count: usize,
    #[serde(default)]
    pub finality_verified: bool,
    #[serde(default)]
    pub finality_idempotent: bool,
    pub reconciled_at_ms: u64,
}

/// Struct 3: Multi-scope sovereign CUA Session-Context Bridge (`<= 64` bounded scopes).
#[derive(Debug, Clone, Default)]
pub struct CuaSessionBridge {
    pub(crate) scopes: BTreeMap<String, CuaScopeLedger>,
}

impl CuaSessionBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_scopes(scopes: BTreeMap<String, CuaScopeLedger>) -> Self {
        Self { scopes }
    }

    pub fn export_scopes(&self) -> BTreeMap<String, CuaScopeLedger> {
        self.scopes.clone()
    }

    pub fn scope_count(&self) -> usize {
        self.scopes.len()
    }

    /// Sweeps orphaned `"project:<id>"` and `"direct:<key>"` scopes no longer present in active
    /// Studio Projects or Direct Chat sessions (always preserving `"workspace:global"`).
    pub fn sweep_orphaned_scopes(
        &mut self,
        retained_project_ids: &std::collections::BTreeSet<String>,
        retained_thread_keys: &std::collections::BTreeSet<String>,
    ) -> usize {
        let before = self.scopes.len();
        self.scopes.retain(|key, _| {
            if let Some(pid) = key.strip_prefix("project:") {
                retained_project_ids
                    .iter()
                    .any(|r| r.eq_ignore_ascii_case(pid))
            } else if let Some(dk) = key.strip_prefix("direct:") {
                retained_thread_keys
                    .iter()
                    .any(|r| r.eq_ignore_ascii_case(dk))
            } else {
                true
            }
        });
        before.saturating_sub(self.scopes.len())
    }

    pub fn canonical_scope_key(raw: &str) -> String {
        let trimmed = raw.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            "workspace:global".to_string()
        } else {
            trimmed.chars().take(96).collect()
        }
    }

    pub(crate) fn scope_mut(&mut self, raw_scope: &str, now_ms: u64) -> &mut CuaScopeLedger {
        let key = Self::canonical_scope_key(raw_scope);
        if !self.scopes.contains_key(&key) && self.scopes.len() >= MAX_CUA_SCOPES {
            // Safe eviction: NEVER evict workspace:global or any scope holding a live lease,
            // in-flight claim, or unresolved ambiguous outcome!
            let candidate = self
                .scopes
                .iter()
                .filter(|(k, v)| {
                    k.as_str() != "workspace:global"
                        && v.active_lease.as_ref().is_none_or(|l| !l.is_live_at(now_ms))
                        && !v.claims.iter().any(|c| {
                            c.in_progress || c.finality == CuaActionFinality::UnknownAmbiguous
                        })
                })
                .min_by_key(|(_, v)| v.updated_at_ms)
                .map(|(k, _)| k.clone());
            if let Some(oldest) = candidate {
                self.scopes.remove(&oldest);
            }
        }
        self.scopes.entry(key.clone()).or_insert_with(|| CuaScopeLedger {
            scope_key: key,
            chain_head: CUA_GENESIS_RECEIPT_HASH.to_string(),
            updated_at_ms: now_ms,
            ..Default::default()
        })
    }

    pub fn snapshot_scope(&self, raw_scope: &str) -> CuaScopeLedger {
        let key = Self::canonical_scope_key(raw_scope);
        self.scopes.get(&key).cloned().unwrap_or_else(|| CuaScopeLedger {
            scope_key: key,
            chain_head: CUA_GENESIS_RECEIPT_HASH.to_string(),
            ..Default::default()
        })
    }

    pub fn verify_chain(&self, raw_scope: &str) -> bool {
        let key = Self::canonical_scope_key(raw_scope);
        let Some(ledger) = self.scopes.get(&key) else {
            return true;
        };
        verify_cua_settlement_chain_strict(
            &ledger.receipts,
            &ledger.chain_head,
            ledger.next_receipt_seq,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_receipt(
        ledger: &mut CuaScopeLedger,
        kind: CuaSettlementKind,
        claim_id: &str,
        canonical_claim_id: Option<String>,
        bot_id: &str,
        fencing_epoch: u64,
        ui_tree_revision: u64,
        finality: CuaActionFinality,
        summary: &str,
        now_ms: u64,
    ) -> CuaSettlementReceipt {
        let prev_hash = if ledger.chain_head.is_empty() {
            CUA_GENESIS_RECEIPT_HASH.to_string()
        } else {
            ledger.chain_head.clone()
        };
        let seq = ledger.next_receipt_seq.saturating_add(1);
        ledger.next_receipt_seq = seq;
        let mut rec = CuaSettlementReceipt {
            seq,
            kind,
            scope_key: ledger.scope_key.clone(),
            claim_id: clip(claim_id, 80),
            canonical_claim_id: canonical_claim_id.map(|s| clip(&s, 80)),
            bot_id: clip(bot_id, 64),
            fencing_epoch,
            ui_tree_revision,
            finality,
            summary: clip(summary, 200),
            prev_hash,
            receipt_hash: String::new(),
            timestamp_ms: now_ms,
        };
        rec.receipt_hash = compute_cua_receipt_hash(&rec);
        ledger.chain_head = rec.receipt_hash.clone();
        ledger.receipts.push(rec.clone());
        if ledger.receipts.len() > MAX_CUA_RECEIPTS_PER_SCOPE {
            let overflow = ledger.receipts.len() - MAX_CUA_RECEIPTS_PER_SCOPE;
            ledger.receipts.drain(0..overflow);
        }
        rec
    }

    #[allow(clippy::too_many_arguments)]
    fn upsert_fact_inner(
        ledger: &mut CuaScopeLedger,
        raw_key: &str,
        raw_value: &str,
        source_bot_id: &str,
        app_name: &str,
        ui_tree_revision: u64,
        status: CuaKnowledgeStatus,
        now_ms: u64,
    ) -> Option<u64> {
        let fact_key = normalize_cua_fact_key(raw_key);
        let value = clip(raw_value, 240);
        if fact_key.is_empty() || value.is_empty() {
            return None;
        }
        let value_hash = sha256_hex(value.as_bytes())[..16].to_string();
        let is_human_source = source_bot_id.eq_ignore_ascii_case("user")
            || source_bot_id.eq_ignore_ascii_case("human")
            || status == CuaKnowledgeStatus::UserOverridden;
        if let Some(latest) = ledger.facts.iter().rev().find(|f| {
            f.fact_key == fact_key
                && matches!(
                    f.status,
                    CuaKnowledgeStatus::Active | CuaKnowledgeStatus::UserOverridden
                )
        }) {
            if latest.status == status
                && latest.value_hash == value_hash
                && latest.ui_tree_revision == ui_tree_revision
            {
                return None;
            }
            // Monotonic revision fence: stale bot observations can NEVER overwrite newer verified facts.
            if !is_human_source
                && ui_tree_revision > 0
                && latest.ui_tree_revision > ui_tree_revision
            {
                ledger.stale_writes_rejected = ledger.stale_writes_rejected.saturating_add(1);
                return None;
            }
            // Human authority fence: non-human bot cannot silently overwrite a UserOverridden fact
            // at the same or older revision; requires a strictly newer post-override UI revision.
            if !is_human_source
                && latest.status == CuaKnowledgeStatus::UserOverridden
                && ui_tree_revision <= latest.ui_tree_revision
            {
                ledger.stale_writes_rejected = ledger.stale_writes_rejected.saturating_add(1);
                return None;
            }
            if latest.value_hash != value_hash {
                ledger.conflicts_reconciled = ledger.conflicts_reconciled.saturating_add(1);
            }
        }
        let next_rev = ledger
            .facts
            .iter()
            .filter(|f| f.fact_key == fact_key)
            .map(|f| f.revision)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        for prev in ledger.facts.iter_mut().filter(|f| {
            f.fact_key == fact_key
                && matches!(
                    f.status,
                    CuaKnowledgeStatus::Active | CuaKnowledgeStatus::UserOverridden
                )
        }) {
            prev.status = CuaKnowledgeStatus::Superseded;
            prev.superseded_by_revision = Some(next_rev);
            prev.updated_at_ms = now_ms;
        }
        let fact_epoch = ledger.epoch.max(1);
        ledger.facts.push(CuaReconciledFact {
            fact_key,
            revision: next_rev,
            status,
            value,
            value_hash,
            source_bot_id: clip(source_bot_id, 64),
            app_name: clip(app_name, 64),
            ui_tree_revision,
            superseded_by_revision: None,
            epoch: fact_epoch,
            updated_at_ms: now_ms,
        });
        if ledger.facts.len() > MAX_CUA_FACTS_PER_SCOPE {
            let overflow = ledger.facts.len() - MAX_CUA_FACTS_PER_SCOPE;
            ledger.facts.drain(0..overflow);
        }
        Some(next_rev)
    }

    /// Deterministic anti-duplicate / anti-triple-work admission gate for mutating CUA actions.
    #[allow(clippy::too_many_arguments)]
    pub fn claim_or_dedup_action(
        &mut self,
        scope_key: &str,
        owner_bot_id: &str,
        action_name: &str,
        app_name: &str,
        window_id: &str,
        target_key: &str,
        payload_text: Option<&str>,
        ui_tree_revision: u64,
        allow_duplicate: bool,
        now_ms: u64,
    ) -> CuaClaimDisposition {
        let sig = normalize_cua_action_signature(
            app_name,
            window_id,
            action_name,
            target_key,
            payload_text,
            ui_tree_revision,
        );
        let clean_owner = clip(owner_bot_id, 64);
        let ledger = self.scope_mut(scope_key, now_ms);

        if !allow_duplicate {
            // 1. Refuse blind replay of unresolved UnknownAmbiguous outcomes until state is inspected!
            if let Some(ambig) = ledger.claims.iter().rev().find(|c| {
                !c.in_progress
                    && c.action_signature == sig
                    && c.finality.requires_reconciliation_before_retry()
            }) {
                let hit = ambig.clone();
                ledger.updated_at_ms = now_ms;
                return CuaClaimDisposition::AmbiguousNeedsReconciliation(hit);
            }

            // 2. Short-circuit if an authoritative settled claim already satisfied this exact action+revision.
            if let Some(existing) = ledger.claims.iter().rev().find(|c| {
                !c.in_progress
                    && c.action_signature == sig
                    && c.finality.blocks_duplicate_work()
            }) {
                let hit = existing.clone();
                ledger.dedup_hits_saved = ledger.dedup_hits_saved.saturating_add(1);
                ledger.updated_at_ms = now_ms;
                Self::push_receipt(
                    ledger,
                    CuaSettlementKind::DedupShortCircuited,
                    &sig,
                    Some(hit.claim_id.clone()),
                    &clean_owner,
                    hit.fencing_epoch,
                    ui_tree_revision,
                    hit.finality,
                    &format!("Prevented duplicate '{}' on '{}'", hit.action_name, hit.target_key),
                    now_ms,
                );
                return CuaClaimDisposition::AlreadySettled(hit);
            }

            // 2. Short-circuit if a sibling bot/turn is actively executing this exact action (non-stale).
            if let Some(active) = ledger.claims.iter().rev().find(|c| {
                c.in_progress
                    && c.action_signature == sig
                    && now_ms.saturating_sub(c.updated_at_ms) < STALE_CUA_CLAIM_MS
            }) {
                let hit = active.clone();
                ledger.dedup_hits_saved = ledger.dedup_hits_saved.saturating_add(1);
                ledger.updated_at_ms = now_ms;
                Self::push_receipt(
                    ledger,
                    CuaSettlementKind::DedupShortCircuited,
                    &sig,
                    Some(hit.claim_id.clone()),
                    &clean_owner,
                    hit.fencing_epoch,
                    ui_tree_revision,
                    hit.finality,
                    &format!(
                        "Prevented concurrent duplicate '{}' already owned by '{}'",
                        hit.action_name, hit.owner_bot_id
                    ),
                    now_ms,
                );
                return CuaClaimDisposition::AlreadyInProgress(hit);
            }
        }

        // 3. Grant fresh monotonically fenced claim.
        ledger.epoch = ledger.epoch.saturating_add(1);
        ledger.next_fencing_epoch = ledger.next_fencing_epoch.saturating_add(1);
        ledger.next_claim_seq = ledger.next_claim_seq.saturating_add(1);
        let fence = ledger.next_fencing_epoch;
        let claim = CuaActionClaim {
            claim_id: format!("cua-{}-{}", now_ms, ledger.next_claim_seq),
            scope_key: ledger.scope_key.clone(),
            owner_bot_id: clean_owner.clone(),
            action_signature: sig,
            action_name: clip(action_name, 48),
            app_name: clip(app_name, 64),
            window_id: clip(window_id, 64),
            target_key: clip(target_key, 96),
            ui_tree_revision,
            fencing_epoch: fence,
            finality: CuaActionFinality::Provisional,
            in_progress: true,
            delta_count: 0,
            summary: String::new(),
            evidence_hash: None,
            settled_epoch: 0,
            claimed_at_ms: now_ms,
            updated_at_ms: now_ms,
        };
        ledger.claims.push(claim.clone());
        if ledger.claims.len() > MAX_CUA_CLAIMS_PER_SCOPE {
            let overflow = ledger.claims.len() - MAX_CUA_CLAIMS_PER_SCOPE;
            ledger.claims.drain(0..overflow);
        }
        ledger.finality_seal_hash = None;
        ledger.updated_at_ms = now_ms;
        Self::push_receipt(
            ledger,
            CuaSettlementKind::Claimed,
            &claim.claim_id,
            None,
            &clean_owner,
            fence,
            ui_tree_revision,
            CuaActionFinality::Provisional,
            &format!("{} -> {}", claim.action_name, claim.target_key),
            now_ms,
        );
        CuaClaimDisposition::Claimed(claim)
    }

    /// Settles a fenced claim with verified finality and reconciles the resulting desktop fact.
    #[allow(clippy::too_many_arguments)]
    pub fn settle_action(
        &mut self,
        scope_key: &str,
        claim_id: &str,
        expected_fencing_epoch: u64,
        finality: CuaActionFinality,
        delta_count: usize,
        post_ui_tree_revision: u64,
        summary: &str,
        now_ms: u64,
    ) -> Result<CuaActionClaim, String> {
        let ledger = self.scope_mut(scope_key, now_ms);
        let idx = ledger
            .claims
            .iter()
            .position(|c| c.claim_id == claim_id)
            .ok_or_else(|| format!("CUA_CLAIM_NOT_FOUND: '{claim_id}'"))?;
        if ledger.claims[idx].fencing_epoch != expected_fencing_epoch {
            return Err(format!(
                "CUA_FENCING_EPOCH_MISMATCH: claim '{}' expects epoch {}, got {}",
                claim_id, ledger.claims[idx].fencing_epoch, expected_fencing_epoch
            ));
        }
        if !ledger.claims[idx].in_progress
            && matches!(
                ledger.claims[idx].finality,
                CuaActionFinality::Aborted
                    | CuaActionFinality::ExternalDrift
                    | CuaActionFinality::Finalized
            )
        {
            return Err(format!(
                "CUA_CLAIM_ALREADY_IMMUTABLE: claim '{}' is {:?} and cannot be overwritten by a late settlement",
                claim_id, ledger.claims[idx].finality
            ));
        }
        let cur_finality = ledger.claims[idx].finality;
        if cur_finality != finality && !cur_finality.can_transition_to(finality) {
            return Err(format!(
                "CUA_FINALITY_REGRESSION_REJECTED: claim '{claim_id}' cannot regress from {cur_finality:?} to {finality:?}"
            ));
        }
        ledger.epoch = ledger.epoch.saturating_add(1);
        ledger.claims[idx].in_progress = false;
        ledger.claims[idx].finality = finality;
        ledger.claims[idx].delta_count = delta_count;
        ledger.claims[idx].summary = clip(summary, 200);
        ledger.claims[idx].settled_epoch = ledger.epoch;
        ledger.claims[idx].updated_at_ms = now_ms;
        let settled = ledger.claims[idx].clone();
        ledger.updated_at_ms = now_ms;

        if finality.blocks_duplicate_work() {
            let fact_key = format!("cua:action:{}:{}", settled.app_name, settled.target_key);
            let fact_val = format!(
                "{} on {} (rev {}->{}, deltas={}, {}): {}",
                settled.action_name,
                settled.target_key,
                settled.ui_tree_revision,
                post_ui_tree_revision,
                delta_count,
                finality.as_str(),
                settled.summary
            );
            let _ = Self::upsert_fact_inner(
                ledger,
                &fact_key,
                &fact_val,
                &settled.owner_bot_id,
                &settled.app_name,
                post_ui_tree_revision,
                CuaKnowledgeStatus::Active,
                now_ms,
            );
        }

        let kind = if finality == CuaActionFinality::UnknownAmbiguous {
            CuaSettlementKind::AmbiguousRecorded
        } else {
            CuaSettlementKind::Settled
        };
        Self::push_receipt(
            ledger,
            kind,
            &settled.claim_id,
            None,
            &settled.owner_bot_id,
            settled.fencing_epoch,
            post_ui_tree_revision,
            finality,
            summary,
            now_ms,
        );
        Ok(settled)
    }

    /// Promotes the latest settled `DeltaObserved` claim in `scope_key` to `PredicateVerified`.
    pub fn promote_latest_to_predicate_verified(&mut self, scope_key: &str, bot_id: &str, window_title: &str, ui_tree_revision: u64, predicate_summary: &str, now_ms: u64) -> Option<String> {
        let key = Self::canonical_scope_key(scope_key);
        let ledger = self.scopes.get_mut(&key)?;
        let idx = ledger.claims.iter().rposition(|c| !c.in_progress && c.finality == CuaActionFinality::DeltaObserved)?;
        ledger.epoch = ledger.epoch.saturating_add(1);
        ledger.claims[idx].finality = CuaActionFinality::PredicateVerified;
        ledger.claims[idx].settled_epoch = ledger.epoch;
        ledger.claims[idx].updated_at_ms = now_ms;
        let claim = ledger.claims[idx].clone();
        ledger.updated_at_ms = now_ms;
        let fk = format!("cua:verified:{}:{}", claim.app_name, claim.target_key);
        let _ = Self::upsert_fact_inner(ledger, &fk, &format!("Verified in '{}': {}", clip(window_title, 64), clip(predicate_summary, 140)), bot_id, &claim.app_name, ui_tree_revision, CuaKnowledgeStatus::Active, now_ms);
        Self::push_receipt(ledger, CuaSettlementKind::Settled, &claim.claim_id, None, bot_id, claim.fencing_epoch, ui_tree_revision, CuaActionFinality::PredicateVerified, predicate_summary, now_ms);
        Some(claim.claim_id)
    }

    /// Upserts a canonical reconciled desktop knowledge fact directly into a scope.
    #[allow(clippy::too_many_arguments)]
    pub fn record_fact(&mut self, scope_key: &str, fact_key: &str, value: &str, source_bot_id: &str, app_name: &str, ui_tree_revision: u64, status: CuaKnowledgeStatus, now_ms: u64) -> Option<u64> {
        let ledger = self.scope_mut(scope_key, now_ms);
        let rev = Self::upsert_fact_inner(ledger, fact_key, value, source_bot_id, app_name, ui_tree_revision, status, now_ms);
        if rev.is_some() {
            ledger.epoch = ledger.epoch.saturating_add(1);
            if let Some(last) = ledger.facts.last_mut() { last.epoch = ledger.epoch; }
            ledger.finality_seal_hash = None;
            ledger.updated_at_ms = now_ms;
        }
        rev
    }

    /// Aborts in-flight claims and marks active knowledge `UserOverridden` when a human takes over.
    pub fn on_human_override_drift(&mut self, scope_key: Option<&str>, reason: &str, now_ms: u64) -> usize {
        self.apply_external_drift(scope_key, reason, false, now_ms)
    }

    /// Marks settled claims `ExternalDrift` and active facts `Stale` when Rewind/undo rolls back a turn.
    pub fn on_rewind_drift(&mut self, scope_key: &str, reason: &str, now_ms: u64) -> usize {
        self.apply_external_drift(Some(scope_key), reason, true, now_ms)
    }

    fn apply_external_drift(&mut self, scope_key: Option<&str>, reason: &str, is_rewind: bool, now_ms: u64) -> usize {
        let target_keys: Vec<String> = match scope_key {
            Some(s) => vec![Self::canonical_scope_key(s)],
            None => self.scopes.keys().cloned().collect(),
        };
        let mut invalidated_total = 0usize;
        for key in target_keys {
            let Some(ledger) = self.scopes.get_mut(&key) else { continue; };
            let mut touched = false;
            for c in &mut ledger.claims {
                if c.in_progress {
                    c.in_progress = false;
                    c.finality = CuaActionFinality::Aborted;
                    c.summary = clip(&format!("Aborted ({reason})"), 200);
                    c.updated_at_ms = now_ms;
                    invalidated_total += 1;
                    touched = true;
                } else if is_rewind && c.finality.blocks_duplicate_work() {
                    c.finality = CuaActionFinality::ExternalDrift;
                    c.summary = clip(&format!("Rewind drift ({reason})"), 200);
                    c.updated_at_ms = now_ms;
                    invalidated_total += 1;
                    touched = true;
                }
            }
            for f in &mut ledger.facts {
                if f.status == CuaKnowledgeStatus::Active {
                    f.status = if is_rewind { CuaKnowledgeStatus::Stale } else { CuaKnowledgeStatus::UserOverridden };
                    f.updated_at_ms = now_ms;
                    touched = true;
                }
            }
            if touched {
                ledger.epoch = ledger.epoch.saturating_add(1);
                ledger.finality_seal_hash = None;
                ledger.updated_at_ms = now_ms;
                let kind = if is_rewind { CuaSettlementKind::Reconciled } else { CuaSettlementKind::HumanOverrideDrift };
                let cid = if is_rewind { "rewind-undo" } else { "human-override" };
                let actor = if is_rewind { "rewind" } else { "human" };
                Self::push_receipt(ledger, kind, cid, None, actor, ledger.next_fencing_epoch, 0, CuaActionFinality::ExternalDrift, reason, now_ms);
            }
        }
        invalidated_total
    }

    /// Reconciles orphaned claims and revision-drifted facts in a scope (and optionally seals finality).
    #[allow(clippy::too_many_arguments)]
    pub fn reconcile_or_finalize_scope(
        &mut self,
        scope_key: &str,
        current_app: Option<&str>,
        current_revision: Option<u64>,
        force_abort_in_progress: bool,
        finalize_summary: Option<&str>,
        now_ms: u64,
    ) -> CuaReconciliationReport {
        let ledger = self.scope_mut(scope_key, now_ms);
        let mut orphaned_claims_aborted = 0usize;
        let mut stale_facts_marked = 0usize;
        let mut changed = false;

        let mut aborted_ids = Vec::new();
        for c in &mut ledger.claims {
            if c.in_progress
                && (force_abort_in_progress
                    || now_ms.saturating_sub(c.updated_at_ms) >= STALE_CUA_CLAIM_MS)
            {
                c.in_progress = false;
                c.finality = CuaActionFinality::Aborted;
                c.updated_at_ms = now_ms;
                orphaned_claims_aborted += 1;
                aborted_ids.push((c.claim_id.clone(), c.owner_bot_id.clone(), c.fencing_epoch));
                changed = true;
            }
        }
        for (cid, owner, fence) in aborted_ids {
            Self::push_receipt(ledger, CuaSettlementKind::Aborted, &cid, None, &owner, fence, current_revision.unwrap_or(0), CuaActionFinality::Aborted, "Reconciler aborted lingering in-progress CUA claim", now_ms);
        }
        if let Some(cur_rev) = current_revision {
            for f in &mut ledger.facts {
                if f.status == CuaKnowledgeStatus::Active
                    && cur_rev > f.ui_tree_revision.saturating_add(4)
                    && current_app.is_none_or(|a| f.app_name.eq_ignore_ascii_case(a))
                {
                    f.status = CuaKnowledgeStatus::Stale;
                    f.updated_at_ms = now_ms;
                    stale_facts_marked += 1;
                    changed = true;
                }
            }
        }

        if Self::reconcile_single_active_truth_facts(ledger, now_ms) > 0 {
            changed = true;
        }
        let unresolved_ambiguous_count = ledger
            .claims
            .iter()
            .filter(|c| c.finality == CuaActionFinality::UnknownAmbiguous)
            .count();
        let mut finality_idempotent = false;
        let mut finality_verified = false;
        if let Some(sum) = finalize_summary {
            if unresolved_ambiguous_count > 0 {
                // Proof gate: cannot seal finality while ambiguous outcomes remain unreconciled!
                ledger.finality_seal_hash = None;
                finality_verified = false;
            } else {
                let mut promoted_any = false;
                let mut promoted_ids = Vec::new();
                for c in &mut ledger.claims {
                    if !c.in_progress && c.finality.is_promotable_to_finalized() {
                        c.finality = CuaActionFinality::Finalized;
                        c.updated_at_ms = now_ms;
                        promoted_any = true;
                    }
                    if c.finality == CuaActionFinality::Finalized {
                        promoted_ids.push(c.claim_id.clone());
                    }
                }
                finality_verified = !promoted_ids.is_empty();
                if ledger.finality_seal_hash.is_some() && !promoted_any && !changed {
                    finality_idempotent = true;
                } else if finality_verified {
                    ledger.epoch = ledger.epoch.saturating_add(1);
                    let clean_sum = clip(sum, 200);
                    Self::push_receipt(ledger, CuaSettlementKind::SessionFinalized, &ledger.scope_key.clone(), None, "cua-orchestrator", ledger.next_fencing_epoch, current_revision.unwrap_or(0), CuaActionFinality::Finalized, &clean_sum, now_ms);
                    let fact_manifest = compute_cua_fact_manifest_hash(&ledger.facts);
                    ledger.finality_seal_hash = Some(compute_cua_finality_seal_with_facts(&ledger.scope_key, &ledger.chain_head, &promoted_ids, &fact_manifest, &clean_sum));
                } else {
                    // Proof gate: zero verified evidence -> refuse to mint a finality seal!
                    ledger.finality_seal_hash = None;
                }
            }
        } else if changed {
            ledger.epoch = ledger.epoch.saturating_add(1);
            Self::push_receipt(ledger, CuaSettlementKind::Reconciled, &ledger.scope_key.clone(), None, "cua-reconciler", ledger.next_fencing_epoch, current_revision.unwrap_or(0), CuaActionFinality::DeltaObserved, &format!("Reconciled CUA scope (aborted={orphaned_claims_aborted}, staleFacts={stale_facts_marked})"), now_ms);
        }

        ledger.last_reconciled_at_ms = now_ms;
        if !finality_idempotent {
            ledger.updated_at_ms = now_ms;
        }

        let chain_valid = verify_cua_settlement_chain_strict(&ledger.receipts, &ledger.chain_head, ledger.next_receipt_seq);
        CuaReconciliationReport {
            scope_key: ledger.scope_key.clone(),
            epoch: ledger.epoch,
            chain_valid,
            chain_head: ledger.chain_head.clone(),
            finality_seal_hash: ledger.finality_seal_hash.clone(),
            orphaned_claims_aborted,
            stale_facts_marked,
            superseded_facts_count: ledger.facts.iter().filter(|f| f.status == CuaKnowledgeStatus::Superseded).count(),
            active_facts_count: ledger.facts.iter().filter(|f| f.status == CuaKnowledgeStatus::Active).count(),
            settled_claims_count: ledger.claims.iter().filter(|c| c.finality.blocks_duplicate_work()).count(),
            finalized_claims_count: ledger.claims.iter().filter(|c| c.finality == CuaActionFinality::Finalized).count(),
            dedup_hits_saved: ledger.dedup_hits_saved,
            stale_writes_rejected: ledger.stale_writes_rejected,
            conflicts_reconciled: ledger.conflicts_reconciled,
            unresolved_ambiguous_count,
            finality_verified,
            finality_idempotent,
            reconciled_at_ms: now_ms,
        }
    }

    /// Formats a compact, bounded KV-cache-safe delta ONLY when scope epoch advanced past `last_seen_epoch`.
    pub fn format_context_delta(&self, scope_key: &str, bot_id: &str, last_seen_epoch: u64, max_chars: usize) -> Option<(u64, String)> {
        let key = Self::canonical_scope_key(scope_key);
        let ledger = self.scopes.get(&key)?;
        if ledger.epoch == 0 || ledger.epoch <= last_seen_epoch {
            return None;
        }
        let body = format_cua_scope_delta(&ledger.scope_key, ledger.epoch, last_seen_epoch, ledger.dedup_hits_saved, &ledger.claims, &ledger.facts, ledger.finality_seal_hash.as_deref(), bot_id, max_chars);
        (!body.is_empty()).then_some((ledger.epoch, body))
    }

    /// Atomically formats a compaction anchor AND returns the exact scope epoch under one lock.
    pub fn format_compaction_anchor_with_epoch(&self, scope_key: &str, max_chars: usize) -> Option<(u64, String)> {
        self.format_context_delta(scope_key, "", 0, max_chars)
            .map(|(ep, body)| (ep, format!("[CUA FINALITY COMPACTION ANCHOR]\n{body}")))
    }

    /// Formats a compaction anchor so post-compaction agents never repeat settled/finalized GUI actions.
    pub fn format_compaction_anchor(&self, scope_key: &str, max_chars: usize) -> Option<String> {
        self.format_compaction_anchor_with_epoch(scope_key, max_chars).map(|(_, body)| body)
    }
}
