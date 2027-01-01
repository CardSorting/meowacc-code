// [LAYER: DOMAIN]
//! Acyclic single-writer execution lease lifecycle, atomic zero-overlap handoffs, revocation,
//! termination, and ambiguous-outcome reconciliation operations on [`CuaSessionBridge`].

use crate::domain::cua_session_bridge::CuaSessionBridge;
pub use crate::domain::types::cua_lease_types::{check_execution_lease_authority, CuaExecutionLease, CuaOwnershipVerdict, DEFAULT_CUA_LEASE_TTL_MS, MAX_CUA_LEASE_TTL_MS};
use crate::domain::types::cua_settlement_types::{CuaActionFinality, CuaSettlementKind};

impl CuaSessionBridge {
    fn find_competing_live_lease(&self, agent_id: &str, now_ms: u64) -> Option<CuaExecutionLease> {
        self.scopes
            .values()
            .filter_map(|l| l.active_lease.as_ref())
            .find(|lease| lease.is_live_at(now_ms) && lease.owner_agent_id != agent_id)
            .cloned()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn acquire_session_lease(&mut self, scope_key: &str, agent_id: &str, task_id: &str, ttl_ms: u64, allow_reacquire_after_revoke: bool, now_ms: u64) -> Result<CuaExecutionLease, CuaOwnershipVerdict> {
        let clean_agent: String = agent_id.trim().chars().take(64).collect();
        let clean_task: String = task_id.trim().chars().take(80).collect();
        if let Some(competing) = self.find_competing_live_lease(&clean_agent, now_ms) {
            return Err(CuaOwnershipVerdict::RejectedContested {
                current_owner: competing.owner_agent_id,
                current_task_id: competing.task_id,
                current_scope: competing.scope_key,
                current_epoch: competing.fencing_epoch,
                expires_at_ms: competing.expires_at_ms,
            });
        }
        let ledger = self.scope_mut(scope_key, now_ms);
        if let Some(ref existing) = ledger.active_lease {
            if existing.is_live_at(now_ms) && existing.owner_agent_id != clean_agent {
                return Err(CuaOwnershipVerdict::RejectedContested {
                    current_owner: existing.owner_agent_id.clone(),
                    current_task_id: existing.task_id.clone(),
                    current_scope: existing.scope_key.clone(),
                    current_epoch: existing.fencing_epoch,
                    expires_at_ms: existing.expires_at_ms,
                });
            }
            if existing.revoked && existing.owner_agent_id == clean_agent && !allow_reacquire_after_revoke && (clean_task.is_empty() || existing.task_id == clean_task) {
                return Err(CuaOwnershipVerdict::RejectedRevoked {
                    previous_owner: existing.owner_agent_id.clone(),
                    reason: existing.revoke_reason.clone().unwrap_or_else(|| "revoked_requires_new_task".into()),
                    current_epoch: ledger.next_fencing_epoch,
                });
            }
        }
        let bounded_ttl = ttl_ms.clamp(1_000, MAX_CUA_LEASE_TTL_MS);
        ledger.epoch = ledger.epoch.saturating_add(1);
        ledger.next_fencing_epoch = ledger.next_fencing_epoch.saturating_add(1);
        let fence = ledger.next_fencing_epoch;
        let lease = CuaExecutionLease {
            lease_token: format!("cua-lease-{fence}-{now_ms}"),
            owner_agent_id: clean_agent.clone(),
            task_id: if clean_task.is_empty() { format!("task-{fence}") } else { clean_task },
            scope_key: ledger.scope_key.clone(),
            fencing_epoch: fence,
            acquired_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(bounded_ttl),
            revoked: false,
            revoke_reason: None,
        };
        ledger.active_lease = Some(lease.clone());
        ledger.updated_at_ms = now_ms;
        Self::push_receipt(ledger, CuaSettlementKind::LeaseAcquired, &lease.lease_token, None, &clean_agent, fence, 0, CuaActionFinality::Provisional, &format!("Acquired exclusive lease for task '{}'", lease.task_id), now_ms);
        Ok(lease)
    }

    pub fn renew_session_lease(&mut self, scope_key: &str, agent_id: &str, lease_token: &str, fencing_epoch: u64, ttl_ms: u64, now_ms: u64) -> Result<CuaExecutionLease, CuaOwnershipVerdict> {
        let key = Self::canonical_scope_key(scope_key);
        let Some(ledger) = self.scopes.get_mut(&key) else {
            return Err(CuaOwnershipVerdict::RejectedTokenMismatch { current_owner: "none".into(), current_epoch: 0 });
        };
        if let Some(v) = check_execution_lease_authority(ledger.active_lease.as_ref(), None, agent_id, Some(lease_token), Some(fencing_epoch), ledger.next_fencing_epoch, now_ms) {
            if !v.is_authorized() { return Err(v); }
        }
        let Some(ref mut lease) = ledger.active_lease else {
            return Err(CuaOwnershipVerdict::RejectedTokenMismatch { current_owner: "none".into(), current_epoch: ledger.next_fencing_epoch });
        };
        lease.expires_at_ms = now_ms.saturating_add(ttl_ms.clamp(1_000, MAX_CUA_LEASE_TTL_MS));
        ledger.updated_at_ms = now_ms;
        Ok(lease.clone())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn handoff_session_lease(&mut self, scope_key: &str, from_agent_id: &str, from_token: &str, from_epoch: u64, to_agent_id: &str, to_task_id: &str, ttl_ms: u64, now_ms: u64) -> Result<CuaExecutionLease, CuaOwnershipVerdict> {
        let ledger = self.scope_mut(scope_key, now_ms);
        match check_execution_lease_authority(ledger.active_lease.as_ref(), None, from_agent_id, Some(from_token), Some(from_epoch), ledger.next_fencing_epoch, now_ms) {
            Some(v) if v.is_authorized() => {}
            Some(err) => return Err(err),
            None => return Err(CuaOwnershipVerdict::RejectedTokenMismatch { current_owner: "none".into(), current_epoch: ledger.next_fencing_epoch }),
        }
        let bounded_ttl = ttl_ms.clamp(1_000, MAX_CUA_LEASE_TTL_MS);
        ledger.epoch = ledger.epoch.saturating_add(1);
        ledger.next_fencing_epoch = ledger.next_fencing_epoch.saturating_add(1);
        let fence = ledger.next_fencing_epoch;
        let clean_to: String = to_agent_id.trim().chars().take(64).collect();
        let clean_task: String = to_task_id.trim().chars().take(80).collect();
        let next_lease = CuaExecutionLease {
            lease_token: format!("cua-lease-{fence}-{now_ms}"),
            owner_agent_id: clean_to.clone(),
            task_id: if clean_task.is_empty() { format!("handoff-{fence}") } else { clean_task },
            scope_key: ledger.scope_key.clone(),
            fencing_epoch: fence,
            acquired_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(bounded_ttl),
            revoked: false,
            revoke_reason: None,
        };
        ledger.active_lease = Some(next_lease.clone());
        ledger.updated_at_ms = now_ms;
        Self::push_receipt(ledger, CuaSettlementKind::LeaseHandoff, &next_lease.lease_token, Some(from_token.into()), &clean_to, fence, 0, CuaActionFinality::Provisional, &format!("Atomic handoff '{from_agent_id}' -> '{clean_to}' (epoch {from_epoch} -> {fence})"), now_ms);
        Ok(next_lease)
    }

    pub fn revoke_session_lease(&mut self, scope_key: &str, expected_owner: Option<&str>, reason: &str, now_ms: u64) -> bool {
        let key = Self::canonical_scope_key(scope_key);
        let Some(ledger) = self.scopes.get_mut(&key) else { return false; };
        let Some(ref mut lease) = ledger.active_lease else { return false; };
        if let Some(exp) = expected_owner {
            if lease.owner_agent_id != exp { return false; }
        }
        let owner = lease.owner_agent_id.clone();
        let tok = lease.lease_token.clone();
        lease.revoked = true;
        lease.revoke_reason = Some(reason.trim().chars().take(120).collect());
        ledger.epoch = ledger.epoch.saturating_add(1);
        ledger.next_fencing_epoch = ledger.next_fencing_epoch.saturating_add(1);
        let fence = ledger.next_fencing_epoch;
        for c in &mut ledger.claims {
            if c.in_progress && c.owner_bot_id == owner {
                c.in_progress = false;
                c.finality = CuaActionFinality::Aborted;
                c.updated_at_ms = now_ms;
            }
        }
        ledger.updated_at_ms = now_ms;
        Self::push_receipt(ledger, CuaSettlementKind::LeaseRevoked, &tok, None, &owner, fence, 0, CuaActionFinality::Aborted, reason, now_ms);
        true
    }

    pub fn terminate_session(&mut self, scope_key: &str, reason: &str, now_ms: u64) -> usize {
        let ledger = self.scope_mut(scope_key, now_ms);
        let mut aborted = 0usize;
        if let Some(ref mut lease) = ledger.active_lease {
            lease.revoked = true;
            lease.revoke_reason = Some(format!("session_terminated: {reason}"));
        }
        for c in &mut ledger.claims {
            if c.in_progress {
                c.in_progress = false;
                c.finality = CuaActionFinality::Aborted;
                c.updated_at_ms = now_ms;
                aborted += 1;
            }
        }
        ledger.epoch = ledger.epoch.saturating_add(1);
        ledger.next_fencing_epoch = ledger.next_fencing_epoch.saturating_add(1);
        let fence = ledger.next_fencing_epoch;
        ledger.finality_seal_hash = None;
        ledger.updated_at_ms = now_ms;
        Self::push_receipt(ledger, CuaSettlementKind::SessionTerminated, &ledger.scope_key.clone(), None, "cua-orchestrator", fence, 0, CuaActionFinality::Aborted, reason, now_ms);
        aborted
    }

    pub fn validate_mutation_ownership(&self, scope_key: &str, agent_id: &str, provided_token: Option<&str>, provided_epoch: Option<u64>, now_ms: u64) -> Result<(), CuaOwnershipVerdict> {
        let key = Self::canonical_scope_key(scope_key);
        let competing = self.find_competing_live_lease(agent_id, now_ms);
        let ledger = self.scopes.get(&key);
        let scope_lease = ledger.and_then(|l| l.active_lease.as_ref());
        let current_epoch = ledger.map_or(0, |l| l.next_fencing_epoch);
        if let Some(verdict) = check_execution_lease_authority(scope_lease, competing.as_ref(), agent_id, provided_token, provided_epoch, current_epoch, now_ms) {
            if !verdict.is_authorized() { return Err(verdict); }
        }
        Ok(())
    }

    pub fn resolve_ambiguous_claims(&mut self, scope_key: &str, observed_succeeded: bool, post_ui_tree_revision: u64, evidence_summary: &str, now_ms: u64) -> usize {
        let key = Self::canonical_scope_key(scope_key);
        let Some(ledger) = self.scopes.get_mut(&key) else { return 0; };
        let target_finality = if observed_succeeded { CuaActionFinality::PredicateVerified } else { CuaActionFinality::Aborted };
        let mut resolved = Vec::new();
        for c in &mut ledger.claims {
            if c.finality == CuaActionFinality::UnknownAmbiguous {
                c.finality = target_finality;
                c.updated_at_ms = now_ms;
                resolved.push((c.claim_id.clone(), c.owner_bot_id.clone(), c.fencing_epoch));
            }
        }
        if resolved.is_empty() { return 0; }
        let count = resolved.len();
        ledger.epoch = ledger.epoch.saturating_add(1);
        ledger.updated_at_ms = now_ms;
        for (cid, owner, fence) in resolved {
            Self::push_receipt(ledger, CuaSettlementKind::Reconciled, &cid, None, &owner, fence, post_ui_tree_revision, target_finality, evidence_summary, now_ms);
        }
        count
    }
}
