// [LAYER: CORE]
//! Lease heartbeating, stalled-worker lease expiry reclamation, uncertain-completion reconciliation,
//! provenance-guarded integration, independent verification, cancellation, crash resume, and
//! final closure reconciliation for [`WorkDagCoordinator`].

use crate::core::work_dag_coordinator::{
    append_audit_event, transition_item, WorkDagCoordinator,
};
use crate::domain::interfaces::work_coordination::{IArtifactIntegrator, IWorkItemVerifier};
use crate::domain::types::work_audit_types::{
    verify_work_audit_chain, WorkAuditEvent, WorkAuditVerification,
};
use crate::domain::types::work_dispatch_types::{
    WorkRunnerOutcome, WorkIntegrationReceipt, WorkRunnerOutcomeKind,
};
use crate::domain::types::work_batch_types::{WorkBatch, WorkReconciliationReport};
use crate::domain::types::work_item_types::{
    SideEffectClass, WorkItemState, WorkItemVerification,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::work_dag_math::compute_retry_backoff_ms;

impl WorkDagCoordinator {
    /// Renews an active runner's fenced lease and records forward progress so slow-but-progressing
    /// runners are distinguished from stalled/dead runners (Commission §VII #1–#2).
    pub fn heartbeat_item(
        &self,
        batch_id: &str,
        item_id: &str,
        generation: u64,
        fencing_token: &str,
        extend_ttl_ms: Option<u64>,
        progress_note: Option<&str>,
    ) -> Result<bool, String> {
        let mut map = lock_unpoison(&self.batches);
        let Some(existing) = map.get(batch_id).cloned() else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let mut batch = existing.clone();
        let Some(idx) = batch.items.iter().position(|u| u.item_id == item_id) else {
            return Err(format!("WORK_ITEM_NOT_FOUND: '{item_id}'"));
        };
        let now = now_ms();
        let u = &mut batch.items[idx];
        if u.state != WorkItemState::Running
            || u.generation != generation
            || u.fencing_token.as_deref() != Some(fencing_token)
        {
            return Ok(false);
        }
        let ttl = extend_ttl_ms.unwrap_or(u.lease_ttl_ms).clamp(50, 600_000);
        u.last_heartbeat_at_ms = Some(now);
        u.lease_expires_at_ms = Some(now.saturating_add(ttl));
        if let Some(note) = progress_note.map(str::trim).filter(|s| !s.is_empty()) {
            u.heartbeat_progress = Some(note.chars().take(160).collect());
        }
        batch.updated_at_ms = now;
        self.persist_batch_locked(&mut map, batch, Some(existing))?;
        Ok(true)
    }

    /// Reclaims all `Running` items whose fenced lease expired (`lease_expires_at_ms <= now`),
    /// invalidating stale tokens so dead/zombie runners can never commit late results.
    pub fn reclaim_expired_leases(&self, batch_id: &str) -> Result<Vec<String>, String> {
        self.reclaim_expired_leases_at(batch_id, now_ms())
    }

    /// Deterministic clock-injected lease reclamation for testing and live coordinator sweeps.
    pub fn reclaim_expired_leases_at(
        &self,
        batch_id: &str,
        now: u64,
    ) -> Result<Vec<String>, String> {
        let mut map = lock_unpoison(&self.batches);
        let Some(existing) = map.get(batch_id).cloned() else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let mut batch = existing.clone();
        let mut reclaimed = Vec::new();
        let mut audit_entries: Vec<(String, u64, String)> = Vec::new();

        for (idx, u) in batch.items.iter_mut().enumerate() {
            if u.state != WorkItemState::Running {
                continue;
            }
            if u.lease_expires_at_ms.is_none_or(|exp| exp > now) {
                continue;
            }
            let gen = u.generation;
            u.fencing_token = None;
            u.lease_expires_at_ms = None;
            u.assigned_worker_id = None;
            if u.side_effect_class == SideEffectClass::ExternalMutating {
                let _ = transition_item(u, WorkItemState::UncertainCompletion);
                u.uncertain_reason = Some(format!(
                    "Runner lease expired at gen={gen}; external side effect uncertain, reconcile before retry."
                ));
                u.retry_history.push(format!("gen={gen}:lease_expired_uncertain"));
                audit_entries.push((u.item_id.clone(), gen, "lease_expired->uncertain".to_string()));
            } else {
                u.retry_count = u.retry_count.saturating_add(1);
                if u.retry_count < u.max_attempts {
                    let backoff = compute_retry_backoff_ms(u.retry_count, 20, 5_000, false, now ^ gen ^ (idx as u64));
                    let _ = transition_item(u, WorkItemState::RecoveryPending);
                    let _ = transition_item(u, WorkItemState::Ready);
                    u.not_before_ms = Some(now.saturating_add(backoff));
                    u.retry_history.push(format!("gen={gen}:lease_expired_retry"));
                    audit_entries.push((u.item_id.clone(), gen, format!("lease_expired->ready backoff={backoff}ms")));
                } else {
                    let _ = transition_item(u, WorkItemState::Failed);
                    u.last_error = Some(format!("Runner lease expired and max attempts ({}) exhausted.", u.max_attempts));
                    audit_entries.push((u.item_id.clone(), gen, "lease_expired->failed".to_string()));
                }
            }
            reclaimed.push(u.item_id.clone());
        }

        if reclaimed.is_empty() {
            return Ok(reclaimed);
        }
        batch.lease_expired_reclaims = batch
            .lease_expired_reclaims
            .saturating_add(reclaimed.len() as u64);
        for (iid, gen, detail) in audit_entries {
            append_audit_event(&mut batch, now, &iid, "lease_expired_reclaimed", gen, detail);
        }
        Self::refresh_downstream_readiness(&mut batch);
        batch.epoch = batch.epoch.saturating_add(1);
        batch.updated_at_ms = now;
        self.persist_batch_locked(&mut map, batch, Some(existing))?;
        Ok(reclaimed)
    }

    /// Reconciles an `UncertainCompletion` item using recorded probe evidence (§VII).
    pub fn reconcile_uncertain_item(
        &self,
        batch_id: &str,
        item_id: &str,
        confirmed_external: Option<WorkRunnerOutcome>,
        safe_to_retry_if_unconfirmed: bool,
    ) -> Result<WorkItemState, String> {
        let mut map = lock_unpoison(&self.batches);
        let Some(existing) = map.get(batch_id).cloned() else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let mut batch = existing.clone();
        let Some(idx) = batch.items.iter().position(|u| u.item_id == item_id) else {
            return Err(format!("WORK_ITEM_NOT_FOUND: '{item_id}'"));
        };
        if batch.items[idx].state != WorkItemState::UncertainCompletion {
            return Err(format!(
                "WORK_NOT_UNCERTAIN: Item '{item_id}' is in state {:?}, not UncertainCompletion",
                batch.items[idx].state
            ));
        }

        let now = now_ms();
        let item = &mut batch.items[idx];
        let gen = item.generation;
        let detail;
        match confirmed_external {
            Some(out) if out.status == WorkRunnerOutcomeKind::Completed => {
                transition_item(item, WorkItemState::IntegrationPending)?;
                item.completed_at_ms = Some(now);
                item.raw_output = out.output;
                item.output_artifacts = out
                    .artifacts
                    .into_iter()
                    .map(|mut a| {
                        a.item_id = item.item_id.clone();
                        a.generation = gen;
                        a.integrated = false;
                        a.verified = false;
                        a
                    })
                    .collect();
                item.uncertain_reason = None;
                item.retry_history
                    .push(format!("gen={gen}:reconciled_confirmed_external"));
                detail = "confirmed_external_output->integration_pending";
            }
            _ => {
                item.retry_count = item.retry_count.saturating_add(1);
                if safe_to_retry_if_unconfirmed && item.retry_count < item.max_attempts {
                    transition_item(item, WorkItemState::RecoveryPending)?;
                    transition_item(item, WorkItemState::Ready)?;
                    item.assigned_worker_id = None;
                    item.uncertain_reason = None;
                    item.retry_history
                        .push(format!("gen={gen}:reconciled_safe_retry"));
                    detail = "unconfirmed_safe_retry->ready";
                } else {
                    transition_item(item, WorkItemState::Failed)?;
                    item.retry_history
                        .push(format!("gen={gen}:reconciled_failed"));
                    detail = "irreconcilable->failed";
                }
            }
        }
        let next_state = item.state;
        append_audit_event(&mut batch, now, item_id, "uncertain_reconciled", gen, detail);
        Self::refresh_downstream_readiness(&mut batch);
        batch.epoch = batch.epoch.saturating_add(1);
        batch.updated_at_ms = now;
        self.persist_batch_locked(&mut map, batch, Some(existing))?;
        Ok(next_state)
    }

    /// Runs the Integration stage while guarding already-verified outputs against silent overwrite.
    pub fn integrate_item(
        &self,
        batch_id: &str,
        item_id: &str,
        integrator: &dyn IArtifactIntegrator,
    ) -> Result<WorkIntegrationReceipt, String> {
        let mut map = lock_unpoison(&self.batches);
        let Some(existing) = map.get(batch_id).cloned() else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let mut batch = existing.clone();
        let Some(idx) = batch.items.iter().position(|u| u.item_id == item_id) else {
            return Err(format!("WORK_ITEM_NOT_FOUND: '{item_id}'"));
        };
        if batch.items[idx].state != WorkItemState::IntegrationPending {
            return Err(format!(
                "WORK_NOT_INTEGRATION_PENDING: Item '{item_id}' is {:?}",
                batch.items[idx].state
            ));
        }
        let now = now_ms();
        let conflict = batch.items[idx].output_artifacts.iter().find_map(|art| {
            batch.verified_artifacts.get(&art.artifact_key).and_then(|prev| {
                (prev.item_id != batch.items[idx].item_id || art.generation <= prev.generation)
                    .then(|| (art.artifact_key.clone(), prev.item_id.clone(), prev.generation))
            })
        });
        if let Some((art_key, prev_iid, prev_gen)) = conflict {
            let gen = batch.items[idx].generation;
            append_audit_event(
                &mut batch,
                now,
                item_id,
                "verified_overwrite_blocked",
                gen,
                format!("artifact={art_key} owner={prev_iid}"),
            );
            batch.epoch = batch.epoch.saturating_add(1);
            batch.updated_at_ms = now;
            let _ = self.persist_batch_locked(&mut map, batch, Some(existing));
            return Err(format!(
                "WORK_VERIFIED_OUTPUT_OVERWRITE_BLOCKED: Artifact '{art_key}' is already verified by item '{prev_iid}' (gen={prev_gen})."
            ));
        }
        let receipt = integrator.integrate_item(&batch, &batch.items[idx])?;
        let item = &mut batch.items[idx];
        let gen = item.generation;
        transition_item(item, WorkItemState::Integrated)?;
        transition_item(item, WorkItemState::VerificationPending)?;
        item.integrated_at_ms = Some(now);
        item.integration_status = Some(receipt.status_summary.clone());
        item.output_artifacts = receipt.artifacts_committed.clone();

        append_audit_event(
            &mut batch,
            now,
            item_id,
            "item_integrated",
            gen,
            format!("artifacts={}", receipt.artifacts_committed.len()),
        );
        batch.epoch = batch.epoch.saturating_add(1);
        batch.updated_at_ms = now;
        self.persist_batch_locked(&mut map, batch, Some(existing))?;
        Ok(receipt)
    }

    /// Runs independent verification and unlocks downstream items only on `CompleteCorrect` (§3.7).
    pub fn verify_item(
        &self,
        batch_id: &str,
        item_id: &str,
        verifier: &dyn IWorkItemVerifier,
    ) -> Result<WorkItemVerification, String> {
        let mut map = lock_unpoison(&self.batches);
        let Some(existing) = map.get(batch_id).cloned() else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let mut batch = existing.clone();
        let Some(idx) = batch.items.iter().position(|u| u.item_id == item_id) else {
            return Err(format!("WORK_ITEM_NOT_FOUND: '{item_id}'"));
        };
        if batch.items[idx].state != WorkItemState::VerificationPending {
            return Err(format!(
                "WORK_NOT_VERIFICATION_PENDING: Item '{item_id}' is {:?}",
                batch.items[idx].state
            ));
        }

        let ver = verifier.verify_item(&batch, &batch.items[idx]);
        let now = now_ms();
        let item = &mut batch.items[idx];
        let gen = item.generation;
        item.verification = Some(ver.clone());
        let action;
        if ver.verdict.is_passing() {
            transition_item(item, WorkItemState::Verified)?;
            item.verified_at_ms = Some(now);
            let mut sealed = Vec::with_capacity(item.output_artifacts.len());
            for mut art in item.output_artifacts.clone() {
                art.verified = true;
                sealed.push(art);
            }
            item.output_artifacts = sealed.clone();
            for art in sealed {
                batch
                    .verified_artifacts
                    .insert(art.artifact_key.clone(), art);
            }
            action = "item_verified";
        } else {
            transition_item(item, WorkItemState::Rejected)?;
            item.last_error = Some(format!("Verification {:?}: {}", ver.verdict, ver.summary));
            item.retry_count = item.retry_count.saturating_add(1);
            if item.retry_count < item.max_attempts {
                transition_item(item, WorkItemState::RecoveryPending)?;
                transition_item(item, WorkItemState::Ready)?;
                item.assigned_worker_id = None;
                item.retry_history
                    .push(format!("gen={gen}:verification_rejected_retry"));
                action = "item_rejected_retry";
            } else {
                transition_item(item, WorkItemState::Failed)?;
                action = "item_rejected_failed";
            }
        }

        append_audit_event(
            &mut batch,
            now,
            item_id,
            action,
            gen,
            format!("{:?}: {}", ver.verdict, ver.summary),
        );
        Self::refresh_downstream_readiness(&mut batch);
        batch.epoch = batch.epoch.saturating_add(1);
        batch.updated_at_ms = now;
        self.persist_batch_locked(&mut map, batch, Some(existing))?;
        Ok(ver)
    }

    /// Cleanly cancels a batch's remaining work while preserving verified outputs and marking
    /// in-flight `ExternalMutating` items as `UncertainCompletion` so side effects are never lost.
    pub fn cancel_batch(&self, batch_id: &str, reason: &str) -> Result<usize, String> {
        if let Some(tok) = lock_unpoison(&self.active_runs).get(batch_id).cloned() {
            tok.cancel();
        }
        let mut map = lock_unpoison(&self.batches);
        let Some(existing) = map.get(batch_id).cloned() else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let mut batch = existing.clone();
        let now = now_ms();
        let mut affected = 0usize;
        for u in &mut batch.items {
            if u.state.is_terminal() {
                continue;
            }
            if u.state.is_active_work()
                && u.side_effect_class == SideEffectClass::ExternalMutating
            {
                u.fencing_token = None;
                u.lease_expires_at_ms = None;
                let _ = transition_item(u, WorkItemState::UncertainCompletion);
                u.uncertain_reason = Some(format!("Cancelled while external mutation in-flight: {reason}"));
                affected += 1;
            } else if u.state.can_transition_to(WorkItemState::Cancelled) {
                u.fencing_token = None;
                u.lease_expires_at_ms = None;
                let _ = transition_item(u, WorkItemState::Cancelled);
                affected += 1;
            }
        }
        append_audit_event(
            &mut batch,
            now,
            "*",
            "batch_cancelled",
            0,
            format!("affected={affected} reason={reason}"),
        );
        batch.epoch = batch.epoch.saturating_add(1);
        batch.updated_at_ms = now;
        self.persist_batch_locked(&mut map, batch, Some(existing))?;
        Ok(affected)
    }

    /// Coordinator crash-recovery: bypasses read cache via `load_batch_fresh`, preserves all
    /// `Verified` outputs untouched, and recovers interrupted `Assigned`/`Running` items safely.
    pub fn resume_interrupted_batch(&self, batch_id: &str) -> Result<WorkBatch, String> {
        let Some(mut batch) = self.store.load_batch_fresh(batch_id)? else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let existing = batch.clone();
        let now = now_ms();
        let mut recovered = 0usize;
        for item in &mut batch.items {
            if item.state.is_active_work() {
                item.fencing_token = None;
                item.lease_expires_at_ms = None;
                item.assigned_worker_id = None;
                if item.side_effect_class == SideEffectClass::ExternalMutating {
                    let _ = transition_item(item, WorkItemState::UncertainCompletion);
                    item.uncertain_reason = Some(
                        "Coordinator restarted while ExternalMutating item was in-flight; reconcile before retry."
                            .to_string(),
                    );
                } else {
                    let _ = transition_item(item, WorkItemState::RecoveryPending);
                    let _ = transition_item(item, WorkItemState::Ready);
                    item.not_before_ms = None;
                    item.retry_history
                        .push(format!("gen={}:coordinator_resume_ready", item.generation));
                }
                recovered += 1;
            }
        }
        if recovered > 0 {
            append_audit_event(
                &mut batch,
                now,
                "*",
                "batch_resumed",
                0,
                format!("recovered_in_flight={recovered}"),
            );
            Self::refresh_downstream_readiness(&mut batch);
            batch.epoch = batch.epoch.saturating_add(1);
            batch.updated_at_ms = now;
        }
        let mut map = lock_unpoison(&self.batches);
        self.persist_batch_locked(&mut map, batch, Some(existing))
    }

    /// Verifies cryptographic tamper-evidence of a batch's audit history.
    pub fn verify_audit_chain(&self, batch_id: &str) -> Result<WorkAuditVerification, String> {
        let Some(batch) = self.get_batch(batch_id)? else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        Ok(verify_work_audit_chain(
            &batch.audit_events,
            &batch.audit_chain_hash,
        ))
    }

    /// Returns incremental audit events with `seq > since_seq`.
    pub fn audit_events_since(
        &self,
        batch_id: &str,
        since_seq: u64,
    ) -> Result<Vec<WorkAuditEvent>, String> {
        let Some(batch) = self.get_batch(batch_id)? else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        Ok(batch
            .audit_events
            .into_iter()
            .filter(|e| e.seq > since_seq)
            .collect())
    }

    /// Produces the final reconciliation audit required before declaring objective closure (§3.9).
    pub fn reconcile_batch(&self, batch_id: &str) -> Result<WorkReconciliationReport, String> {
        let Some(batch) = self.get_batch(batch_id)? else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let audit_check = verify_work_audit_chain(&batch.audit_events, &batch.audit_chain_hash);
        let mut verified = 0usize;
        let mut failed = 0usize;
        let mut rejected = 0usize;
        let mut cancelled = 0usize;
        let mut uncertain = 0usize;
        let mut in_flight = 0usize;
        let mut pending_int = 0usize;
        let mut pending_ver = 0usize;
        let mut missing_outputs = Vec::new();
        let mut unresolved = Vec::new();

        for u in &batch.items {
            match u.state {
                WorkItemState::Verified => {
                    verified += 1;
                    if u.output_artifacts.is_empty() && u.raw_output.is_none() {
                        missing_outputs.push(u.item_id.clone());
                    }
                }
                WorkItemState::Failed => {
                    failed += 1;
                    unresolved.push(u.item_id.clone());
                }
                WorkItemState::Rejected => {
                    rejected += 1;
                    unresolved.push(u.item_id.clone());
                }
                WorkItemState::Cancelled => cancelled += 1,
                WorkItemState::UncertainCompletion => {
                    uncertain += 1;
                    unresolved.push(u.item_id.clone());
                }
                WorkItemState::Assigned | WorkItemState::Running => {
                    in_flight += 1;
                    unresolved.push(u.item_id.clone());
                }
                WorkItemState::RunnerCompleted | WorkItemState::IntegrationPending => {
                    pending_int += 1;
                    unresolved.push(u.item_id.clone());
                }
                WorkItemState::Integrated | WorkItemState::VerificationPending => {
                    pending_ver += 1;
                    unresolved.push(u.item_id.clone());
                }
                WorkItemState::Planned
                | WorkItemState::Ready
                | WorkItemState::Blocked
                | WorkItemState::RecoveryPending => {
                    unresolved.push(u.item_id.clone());
                }
            }
        }

        let ready_for_closure = audit_check.healthy
            && verified + cancelled == batch.items.len()
            && failed == 0
            && rejected == 0
            && uncertain == 0
            && unresolved.is_empty()
            && missing_outputs.is_empty();
        let summary = if ready_for_closure {
            format!(
                "Batch '{}' reconciled clean: {verified}/{} verified, audit_chain=OK ({} events), {} dup(s) prevented, {} stale commit(s) rejected, {} lease reclaim(s).",
                batch.batch_id,
                batch.items.len(),
                audit_check.event_count,
                batch.duplicate_submissions_prevented,
                batch.stale_commits_rejected,
                batch.lease_expired_reclaims
            )
        } else {
            format!(
                "Batch '{}' NOT ready for closure: verified={verified}/{}, failed={failed}, uncertain={uncertain}, unresolved={}, audit_healthy={}.",
                batch.batch_id,
                batch.items.len(),
                unresolved.len(),
                audit_check.healthy
            )
        };
        Ok(WorkReconciliationReport {
            batch_id: batch.batch_id,
            total_items: batch.items.len(),
            verified_count: verified,
            failed_count: failed,
            rejected_count: rejected,
            cancelled_count: cancelled,
            uncertain_count: uncertain,
            in_flight_count: in_flight,
            pending_integration_count: pending_int,
            pending_verification_count: pending_ver,
            missing_output_item_ids: missing_outputs,
            unresolved_item_ids: unresolved,
            duplicate_submissions_prevented: batch.duplicate_submissions_prevented,
            stale_commits_rejected: batch.stale_commits_rejected,
            lease_expired_reclaims: batch.lease_expired_reclaims,
            audit_chain_healthy: audit_check.healthy,
            ready_for_closure,
            summary,
        })
    }
}
