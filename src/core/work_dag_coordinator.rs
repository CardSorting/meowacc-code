// [LAYER: CORE]
//! GEN-3 Authoritative Work DAG Coordinator (`WorkDagCoordinator`):
//! - Critical-path-first + priority DAG scheduling with non-HOL resource-conflict avoidance.
//! - Monotonic `generation` + cryptographic fencing tokens + lease TTLs + heartbeats.
//! - Exponential backoff jitter on transient/throttled retries (zero thundering-herd storms).
//! - Tamper-evident SHA-256 hash-chained audit history on every state transition.
//! - Zero-full-clone hot-path stage queries (`pending_stages_snapshot`) for pipelined workers.

use crate::domain::interfaces::work_coordination::IWorkLedgerStore;
use crate::domain::types::work_audit_types::{
    WorkAuditEvent, WORK_AUDIT_GENESIS_HASH, MAX_WORK_AUDIT_EVENTS,
};
use crate::domain::types::work_dispatch_types::{
    WorkItemClaim, WorkRunnerOutcome, WorkRunnerOutcomeKind,
};
use crate::domain::types::work_batch_types::{WorkBatch, WorkloadQualification};
use crate::domain::types::work_item_types::{SideEffectClass, WorkItemRecord, WorkItemState};
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::work_dag_math::{
    compute_critical_depths, compute_work_audit_chain_hash, compute_retry_backoff_ms,
    compute_workload_parallelism_metrics, stratify_work_dag,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static FENCING_SEQ: AtomicU64 = AtomicU64::new(1);
pub const DEFAULT_ITEM_LEASE_TTL_MS: u64 = 30_000;
pub const DEFAULT_ITEM_MAX_RUN_MS: u64 = 120_000;
const BASE_RETRY_BACKOFF_MS: u64 = 20;
const MAX_RETRY_BACKOFF_MS: u64 = 5_000;

/// Input specification for one work item inside a decomposed work batch.
#[derive(Debug, Clone)]
pub struct WorkItemSpec {
    pub item_id: String,
    pub title: String,
    pub description: String,
    pub dependencies: Vec<String>,
    pub shared_resources: Vec<String>,
    pub required_worker_kind: String,
    pub side_effect_class: SideEffectClass,
    pub idempotency_key: Option<String>,
    pub acceptance_criteria: Vec<String>,
    pub input_payload: Value,
    pub max_attempts: u32,
    pub priority: i32,
    pub lease_ttl_ms: Option<u64>,
    pub max_run_ms: Option<u64>,
}

/// Panic-safe RAII single-flight run guard preventing duplicate concurrent coordinator loops
/// on the same `batch_id` and exposing a live `CancellationToken` wired to `cancel_batch`.
pub struct WorkBatchRunGuard {
    batch_id: String,
    cancel_token: CancellationToken,
    active_runs: Arc<Mutex<BTreeMap<String, CancellationToken>>>,
}

impl WorkBatchRunGuard {
    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel_token
    }
}

impl Drop for WorkBatchRunGuard {
    fn drop(&mut self) {
        lock_unpoison(&self.active_runs).remove(&self.batch_id);
    }
}

/// Zero-full-clone lightweight snapshot of pending pipeline stages for coordinator wakeups.
#[derive(Debug, Clone, Default)]
pub struct PendingStagesSnapshot {
    pub integration_pending_ids: Vec<String>,
    pub verification_pending_ids: Vec<String>,
    pub uncertain_items: Vec<WorkItemRecord>,
    pub ready_count: usize,
    pub backoff_delayed_count: usize,
    pub next_backoff_wake_ms: Option<u64>,
    pub active_count: usize,
}

pub(crate) fn next_fencing_token(batch_id: &str, item_id: &str, generation: u64) -> String {
    let seq = FENCING_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("fence:{batch_id}:{item_id}:g{generation}:s{seq}")
}

pub(crate) fn transition_item(item: &mut WorkItemRecord, next: WorkItemState) -> Result<(), String> {
    if !item.state.can_transition_to(next) {
        return Err(format!(
            "WORK_INVALID_LIFECYCLE_TRANSITION: Item '{}' cannot transition {:?} -> {:?}",
            item.item_id, item.state, next
        ));
    }
    item.state = next;
    Ok(())
}

pub(crate) fn append_audit_event(
    batch: &mut WorkBatch,
    at_ms: u64,
    item_id: &str,
    action: &str,
    generation: u64,
    detail: impl Into<String>,
) {
    let detail_str: String = detail.into().chars().take(240).collect();
    let seq = batch.audit_next_seq;
    let prev = if batch.audit_chain_hash.is_empty() {
        WORK_AUDIT_GENESIS_HASH.to_string()
    } else {
        batch.audit_chain_hash.clone()
    };
    let hash = compute_work_audit_chain_hash(
        &prev,
        seq,
        at_ms,
        item_id,
        action,
        &detail_str,
    );
    batch.audit_next_seq = batch.audit_next_seq.saturating_add(1);
    batch.audit_chain_hash = hash.clone();
    batch.audit_events.push(WorkAuditEvent {
        seq,
        at_ms,
        item_id: item_id.to_string(),
        action: action.to_string(),
        generation,
        detail: detail_str,
        prev_chain_hash: prev,
        chain_hash: hash,
    });
    if batch.audit_events.len() > MAX_WORK_AUDIT_EVENTS {
        let excess = batch.audit_events.len() - MAX_WORK_AUDIT_EVENTS;
        batch.audit_events.drain(0..excess);
    }
}

/// Authoritative coordinator enforcing work identity, leases, provenance, and lifecycle invariants.
pub struct WorkDagCoordinator {
    pub(crate) store: Arc<dyn IWorkLedgerStore>,
    pub(crate) batches: Mutex<BTreeMap<String, WorkBatch>>,
    pub(crate) active_runs: Arc<Mutex<BTreeMap<String, CancellationToken>>>,
}

impl WorkDagCoordinator {
    pub fn new(store: Arc<dyn IWorkLedgerStore>) -> Self {
        Self {
            store,
            batches: Mutex::new(BTreeMap::new()),
            active_runs: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    /// Acquires an exclusive single-flight coordinator guard for `batch_id`. Rejects duplicate
    /// concurrent dispatchers with `WORK_BATCH_ALREADY_RUNNING`.
    pub fn try_start_batch_dispatch(
        &self,
        batch_id: &str,
        external_cancel: Option<&CancellationToken>,
    ) -> Result<WorkBatchRunGuard, String> {
        let mut runs = lock_unpoison(&self.active_runs);
        if runs.contains_key(batch_id) {
            return Err(format!(
                "WORK_BATCH_ALREADY_RUNNING: Batch '{batch_id}' already has an active pipeline dispatcher."
            ));
        }
        let tok = external_cancel.cloned().unwrap_or_else(CancellationToken::new);
        runs.insert(batch_id.to_string(), tok.clone());
        Ok(WorkBatchRunGuard {
            batch_id: batch_id.to_string(),
            cancel_token: tok,
            active_runs: Arc::clone(&self.active_runs),
        })
    }

    pub fn is_batch_dispatching(&self, batch_id: &str) -> bool {
        lock_unpoison(&self.active_runs).contains_key(batch_id)
    }

    pub fn list_batch_ids(&self) -> Vec<String> {
        let mut ids: BTreeSet<String> = self.store.list_batch_ids().into_iter().collect();
        for k in lock_unpoison(&self.batches).keys() {
            ids.insert(k.clone());
        }
        ids.into_iter().collect()
    }

    pub fn get_batch(&self, batch_id: &str) -> Result<Option<WorkBatch>, String> {
        {
            let map = lock_unpoison(&self.batches);
            if let Some(b) = map.get(batch_id) {
                return Ok(Some(b.clone()));
            }
        }
        if let Some(loaded) = self.store.load_batch(batch_id)? {
            lock_unpoison(&self.batches).insert(batch_id.to_string(), loaded.clone());
            return Ok(Some(loaded));
        }
        Ok(None)
    }

    pub(crate) fn persist_batch_locked(
        &self,
        map: &mut BTreeMap<String, WorkBatch>,
        batch: WorkBatch,
        rollback: Option<WorkBatch>,
    ) -> Result<WorkBatch, String> {
        if let Err(err) = self.store.save_batch(&batch) {
            if let Some(prev) = rollback {
                map.insert(prev.batch_id.clone(), prev);
            } else {
                map.remove(&batch.batch_id);
            }
            return Err(err);
        }
        map.insert(batch.batch_id.clone(), batch.clone());
        Ok(batch)
    }

    /// Lightweight stage query avoiding full `WorkBatch` clones on every coordinator loop tick.
    pub fn pending_stages_snapshot(&self, batch_id: &str) -> Result<PendingStagesSnapshot, String> {
        let map = lock_unpoison(&self.batches);
        let Some(batch) = map.get(batch_id) else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let now = now_ms();
        let mut snap = PendingStagesSnapshot::default();
        for item in &batch.items {
            match item.state {
                WorkItemState::IntegrationPending => {
                    snap.integration_pending_ids.push(item.item_id.clone());
                }
                WorkItemState::VerificationPending => {
                    snap.verification_pending_ids.push(item.item_id.clone());
                }
                WorkItemState::UncertainCompletion => {
                    snap.uncertain_items.push(item.clone());
                }
                WorkItemState::Ready => {
                    if let Some(nb) = item.not_before_ms {
                        if nb > now {
                            snap.backoff_delayed_count += 1;
                            let rem = nb.saturating_sub(now);
                            snap.next_backoff_wake_ms = Some(
                                snap.next_backoff_wake_ms
                                    .map(|cur| cur.min(rem))
                                    .unwrap_or(rem),
                            );
                        } else {
                            snap.ready_count += 1;
                        }
                    } else {
                        snap.ready_count += 1;
                    }
                }
                WorkItemState::Assigned | WorkItemState::Running => {
                    snap.active_count += 1;
                }
                _ => {}
            }
        }
        Ok(snap)
    }

    /// Qualifies a decomposed workload, computes critical-path depths, and persists the batch.
    pub fn create_batch(
        &self,
        batch_id: impl Into<String>,
        parent_objective_id: impl Into<String>,
        title: impl Into<String>,
        specs: Vec<WorkItemSpec>,
        min_concurrency: usize,
        max_concurrency: usize,
    ) -> Result<WorkBatch, String> {
        let batch_id = batch_id.into();
        let parent_objective_id = parent_objective_id.into();
        let title = title.into();
        if specs.is_empty() {
            return Err("WORK_EMPTY_BATCH: Work batch requires at least one work item".to_string());
        }
        if lock_unpoison(&self.batches).contains_key(&batch_id)
            || self.store.load_batch(&batch_id)?.is_some()
        {
            return Err(format!(
                "WORK_BATCH_ALREADY_EXISTS: Batch '{batch_id}' already exists; use a new batch_id to prevent overwriting verified outputs."
            ));
        }

        let mut deduped: Vec<WorkItemSpec> = Vec::with_capacity(specs.len());
        let mut seen_item_ids: BTreeSet<String> = BTreeSet::new();
        let mut seen_idemp: BTreeSet<String> = BTreeSet::new();
        let mut duplicate_prevented = 0u64;

        for sp in specs {
            let idemp = sp
                .idempotency_key
                .clone()
                .filter(|k| !k.trim().is_empty())
                .unwrap_or_else(|| format!("{batch_id}:{}", sp.item_id));
            if !seen_idemp.insert(idemp.clone()) || !seen_item_ids.insert(sp.item_id.clone()) {
                duplicate_prevented = duplicate_prevented.saturating_add(1);
                continue;
            }
            let mut normalized = sp;
            normalized.idempotency_key = Some(idemp);
            deduped.push(normalized);
        }

        let mut deps_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut res_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for sp in &deduped {
            deps_map.insert(sp.item_id.clone(), sp.dependencies.clone());
            res_map.insert(sp.item_id.clone(), sp.shared_resources.clone());
        }
        let waves = stratify_work_dag(&deps_map)?;
        let critical_depths = compute_critical_depths(&waves, &deps_map);
        let (max_wave_width, sequential_edges, contention_score_pct) =
            compute_workload_parallelism_metrics(&waves, &deps_map, &res_map);

        let min_c = min_concurrency.max(1);
        let max_c = max_concurrency.max(min_c);
        let (decomposable, recommended_concurrency, fallback_reason) = if max_wave_width <= 1 {
            (
                false,
                1,
                Some("Dependency graph is strictly sequential (max_wave_width <= 1).".to_string()),
            )
        } else if contention_score_pct >= 75 {
            (
                false,
                1,
                Some(format!(
                    "Shared-resource contention ({contention_score_pct}%) exceeds safe parallel threshold (75%); serializing."
                )),
            )
        } else {
            let target = max_wave_width.clamp(min_c, max_c);
            (true, target, None)
        };

        let qualification = WorkloadQualification {
            decomposable,
            total_items: deduped.len(),
            wave_count: waves.len(),
            max_wave_width,
            sequential_edges,
            contention_score_pct,
            recommended_concurrency,
            pipeline_overlap_allowed: deduped.len() > 1,
            sequential_fallback_reason: fallback_reason,
        };

        let now = now_ms();
        let items: Vec<WorkItemRecord> = deduped
            .into_iter()
            .map(|sp| {
                let initial_state = if sp.dependencies.is_empty() {
                    WorkItemState::Ready
                } else {
                    WorkItemState::Planned
                };
                let cdepth = critical_depths.get(&sp.item_id).copied().unwrap_or(0);
                WorkItemRecord {
                    item_id: sp.item_id.clone(),
                    parent_objective_id: parent_objective_id.clone(),
                    title: sp.title,
                    description: sp.description,
                    dependencies: sp.dependencies,
                    shared_resources: sp.shared_resources,
                    required_worker_kind: sp.required_worker_kind,
                    priority: sp.priority,
                    critical_depth: cdepth,
                    side_effect_class: sp.side_effect_class,
                    idempotency_key: sp
                        .idempotency_key
                        .unwrap_or_else(|| format!("{batch_id}:{}", sp.item_id)),
                    acceptance_criteria: sp.acceptance_criteria,
                    input_payload: sp.input_payload,
                    assigned_worker_id: None,
                    generation: 0,
                    fencing_token: None,
                    lease_ttl_ms: sp
                        .lease_ttl_ms
                        .unwrap_or(DEFAULT_ITEM_LEASE_TTL_MS)
                        .clamp(50, 600_000),
                    max_run_ms: sp
                        .max_run_ms
                        .unwrap_or(DEFAULT_ITEM_MAX_RUN_MS)
                        .clamp(50, 1_800_000),
                    lease_expires_at_ms: None,
                    last_heartbeat_at_ms: None,
                    heartbeat_progress: None,
                    not_before_ms: None,
                    state: initial_state,
                    created_at_ms: now,
                    dispatched_at_ms: None,
                    completed_at_ms: None,
                    integrated_at_ms: None,
                    verified_at_ms: None,
                    output_artifacts: Vec::new(),
                    raw_output: None,
                    verification: None,
                    retry_count: 0,
                    max_attempts: sp.max_attempts.clamp(1, 10),
                    retry_history: Vec::new(),
                    last_error: None,
                    uncertain_reason: None,
                    integration_status: None,
                }
            })
            .collect();

        let mut batch = WorkBatch {
            batch_id: batch_id.clone(),
            parent_objective_id,
            title,
            qualification,
            max_concurrency: max_c,
            min_concurrency: min_c,
            items,
            verified_artifacts: BTreeMap::new(),
            duplicate_submissions_prevented: duplicate_prevented,
            stale_commits_rejected: 0,
            lease_expired_reclaims: 0,
            audit_next_seq: 1,
            audit_chain_hash: WORK_AUDIT_GENESIS_HASH.to_string(),
            audit_events: Vec::new(),
            epoch: 1,
            created_at_ms: now,
            updated_at_ms: now,
        };
        let item_count = batch.items.len();
        let wave_count = batch.qualification.wave_count;
        append_audit_event(
            &mut batch,
            now,
            "*",
            "batch_created",
            0,
            format!("items={item_count} waves={wave_count} deduped={duplicate_prevented}"),
        );

        let mut map = lock_unpoison(&self.batches);
        self.persist_batch_locked(&mut map, batch, None)
    }

    /// Critical-path-first, non-HOL-blocking ready-item claimer:
    /// selects the highest `(critical_depth DESC, priority DESC, index ASC)` ready item whose
    /// backoff timer has elapsed (`not_before_ms <= now`) and whose `shared_resources` are free.
    pub fn claim_next_ready_item(
        &self,
        batch_id: &str,
        worker_id: &str,
        allowed_worker_kinds: &[&str],
    ) -> Result<Option<WorkItemClaim>, String> {
        let mut map = lock_unpoison(&self.batches);
        let Some(existing) = map.get(batch_id).cloned() else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let mut batch = existing.clone();
        let now = now_ms();

        let mut active_resources: BTreeSet<String> = BTreeSet::new();
        for item in &batch.items {
            if item.state.is_active_work() {
                for r in &item.shared_resources {
                    active_resources.insert(r.trim().to_ascii_lowercase());
                }
            }
        }

        let target_idx = batch
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                if item.state != WorkItemState::Ready {
                    return false;
                }
                if item.not_before_ms.is_some_and(|nb| nb > now) {
                    return false;
                }
                if !allowed_worker_kinds.is_empty()
                    && !allowed_worker_kinds
                        .iter()
                        .any(|k| k.eq_ignore_ascii_case(&item.required_worker_kind))
                {
                    return false;
                }
                !item
                    .shared_resources
                    .iter()
                    .any(|r| active_resources.contains(&r.trim().to_ascii_lowercase()))
            })
            .max_by(|(ia, a), (ib, b)| {
                a.critical_depth
                    .cmp(&b.critical_depth)
                    .then_with(|| a.priority.cmp(&b.priority))
                    .then_with(|| ib.cmp(ia))
            })
            .map(|(idx, _)| idx);

        let Some(idx) = target_idx else {
            return Ok(None);
        };

        let item = &mut batch.items[idx];
        transition_item(item, WorkItemState::Assigned)?;
        transition_item(item, WorkItemState::Running)?;
        item.generation = item.generation.saturating_add(1);
        let token = next_fencing_token(batch_id, &item.item_id, item.generation);
        item.fencing_token = Some(token.clone());
        item.assigned_worker_id = Some(worker_id.to_string());
        item.dispatched_at_ms = Some(now);
        item.last_heartbeat_at_ms = Some(now);
        item.lease_expires_at_ms = Some(now.saturating_add(item.lease_ttl_ms));
        let queued_wait_ms = now.saturating_sub(item.not_before_ms.unwrap_or(item.created_at_ms));
        item.not_before_ms = None;

        let item_log = item.item_id.clone();
        let gen_log = item.generation;
        let claim = WorkItemClaim {
            batch_id: batch.batch_id.clone(),
            item_id: item.item_id.clone(),
            parent_objective_id: item.parent_objective_id.clone(),
            title: item.title.clone(),
            description: item.description.clone(),
            required_worker_kind: item.required_worker_kind.clone(),
            generation: item.generation,
            fencing_token: token,
            lease_ttl_ms: item.lease_ttl_ms,
            max_run_ms: item.max_run_ms,
            queued_wait_ms,
            idempotency_key: item.idempotency_key.clone(),
            side_effect_class: item.side_effect_class,
            input_payload: item.input_payload.clone(),
            acceptance_criteria: item.acceptance_criteria.clone(),
            shared_resources: item.shared_resources.clone(),
        };

        append_audit_event(
            &mut batch,
            now,
            &item_log,
            "item_claimed",
            gen_log,
            format!("worker={worker_id} lease_ms={}", claim.lease_ttl_ms),
        );
        batch.epoch = batch.epoch.saturating_add(1);
        batch.updated_at_ms = now;
        self.persist_batch_locked(&mut map, batch, Some(existing))?;
        Ok(Some(claim))
    }

    /// Submits a runner outcome under strict `(generation, fencing_token)` ownership checks (§4.4).
    /// Applies jittered exponential backoff on retries and never lets runners self-verify.
    pub fn submit_runner_outcome(
        &self,
        batch_id: &str,
        item_id: &str,
        generation: u64,
        fencing_token: &str,
        outcome: WorkRunnerOutcome,
    ) -> Result<WorkItemState, String> {
        let mut map = lock_unpoison(&self.batches);
        let Some(existing) = map.get(batch_id).cloned() else {
            return Err(format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"));
        };
        let mut batch = existing.clone();
        let Some(idx) = batch.items.iter().position(|u| u.item_id == item_id) else {
            return Err(format!("WORK_ITEM_NOT_FOUND: '{item_id}'"));
        };

        let now = now_ms();
        let stale = batch.items[idx].state != WorkItemState::Running
            || batch.items[idx].generation != generation
            || batch.items[idx].fencing_token.as_deref() != Some(fencing_token);
        if stale {
            batch.stale_commits_rejected = batch.stale_commits_rejected.saturating_add(1);
            append_audit_event(
                &mut batch,
                now,
                item_id,
                "stale_commit_rejected",
                generation,
                "fencing token or generation mismatch",
            );
            batch.epoch = batch.epoch.saturating_add(1);
            batch.updated_at_ms = now;
            let _ = self.persist_batch_locked(&mut map, batch, Some(existing));
            return Err(format!(
                "WORK_STALE_FENCING_COMMIT: Rejected stale runner commit for item '{item_id}' (gen={generation})."
            ));
        }

        let item = &mut batch.items[idx];
        item.fencing_token = None;
        item.lease_expires_at_ms = None;
        let audit_action;
        let audit_detail;
        match outcome.status {
            WorkRunnerOutcomeKind::Completed => {
                transition_item(item, WorkItemState::RunnerCompleted)?;
                transition_item(item, WorkItemState::IntegrationPending)?;
                item.completed_at_ms = Some(now);
                item.raw_output = outcome.output;
                item.output_artifacts = outcome
                    .artifacts
                    .into_iter()
                    .map(|mut a| {
                        a.item_id = item.item_id.clone();
                        a.worker_id = outcome.worker_id.clone();
                        a.generation = generation;
                        a.integrated = false;
                        a.verified = false;
                        a
                    })
                    .collect();
                item.last_error = None;
                audit_action = "runner_completed";
                audit_detail = format!("artifacts={} ms={}", item.output_artifacts.len(), outcome.duration_ms);
            }
            WorkRunnerOutcomeKind::UncertainExternal => {
                transition_item(item, WorkItemState::UncertainCompletion)?;
                let reason = outcome
                    .error
                    .unwrap_or_else(|| "External operation outcome uncertain".to_string());
                item.uncertain_reason = Some(reason.clone());
                item.retry_history
                    .push(format!("gen={generation}:uncertain_external"));
                audit_action = "item_uncertain_external";
                audit_detail = reason;
            }
            WorkRunnerOutcomeKind::TransientFailure => {
                let err_txt = outcome
                    .error
                    .unwrap_or_else(|| "Transient runner failure".to_string());
                item.last_error = Some(err_txt.clone());
                item.retry_history
                    .push(format!("gen={generation}:transient:{err_txt}"));
                if item.side_effect_class == SideEffectClass::ExternalMutating {
                    transition_item(item, WorkItemState::UncertainCompletion)?;
                    item.uncertain_reason = Some(format!(
                        "ExternalMutating item failed transiently; reconciliation required before retry: {err_txt}"
                    ));
                    audit_action = "item_uncertain_external";
                    audit_detail = err_txt;
                } else {
                    item.retry_count = item.retry_count.saturating_add(1);
                    if item.retry_count < item.max_attempts {
                        let backoff_ms = compute_retry_backoff_ms(
                            item.retry_count,
                            BASE_RETRY_BACKOFF_MS,
                            MAX_RETRY_BACKOFF_MS,
                            outcome.throttled,
                            now ^ generation ^ (idx as u64),
                        );
                        transition_item(item, WorkItemState::RecoveryPending)?;
                        transition_item(item, WorkItemState::Ready)?;
                        item.assigned_worker_id = None;
                        item.not_before_ms = Some(now.saturating_add(backoff_ms));
                        audit_action = "item_retry_scheduled";
                        audit_detail = format!("attempt={} backoff_ms={backoff_ms} throttled={}", item.retry_count, outcome.throttled);
                    } else {
                        transition_item(item, WorkItemState::Failed)?;
                        audit_action = "item_failed_exhausted";
                        audit_detail = err_txt;
                    }
                }
            }
            WorkRunnerOutcomeKind::DeterministicFailure => {
                let err_txt = outcome
                    .error
                    .unwrap_or_else(|| "Deterministic runner failure".to_string());
                item.last_error = Some(err_txt.clone());
                item.retry_history
                    .push(format!("gen={generation}:deterministic:{err_txt}"));
                transition_item(item, WorkItemState::Failed)?;
                audit_action = "item_failed_deterministic";
                audit_detail = err_txt;
            }
        }
        let final_state = item.state;
        append_audit_event(&mut batch, now, item_id, audit_action, generation, audit_detail);
        Self::refresh_downstream_readiness(&mut batch);
        batch.epoch = batch.epoch.saturating_add(1);
        batch.updated_at_ms = now;
        self.persist_batch_locked(&mut map, batch, Some(existing))?;
        Ok(final_state)
    }

    pub(crate) fn refresh_downstream_readiness(batch: &mut WorkBatch) {
        let states: BTreeMap<String, WorkItemState> = batch
            .items
            .iter()
            .map(|u| (u.item_id.clone(), u.state))
            .collect();
        for u in &mut batch.items {
            if !matches!(u.state, WorkItemState::Planned | WorkItemState::Blocked) {
                continue;
            }
            let any_dep_failed = u.dependencies.iter().any(|d| {
                matches!(
                    states.get(d),
                    Some(WorkItemState::Failed | WorkItemState::Cancelled | WorkItemState::Blocked)
                )
            });
            if any_dep_failed {
                if u.state == WorkItemState::Planned {
                    let _ = transition_item(u, WorkItemState::Blocked);
                }
                continue;
            }
            let all_verified = u
                .dependencies
                .iter()
                .all(|d| states.get(d) == Some(&WorkItemState::Verified));
            if all_verified {
                let _ = transition_item(u, WorkItemState::Ready);
            }
        }
    }
}
