// [LAYER: CORE]
//! Pipelined Work DAG Coordination Engine (`WorkPipelineDispatcher`), default provenance integrator,
//! and 7-way independent deterministic verifier:
//! - Isolated per-`WorkerPoolKind` Gradient2 + AIMD concurrency governors (429 throttling on one pool
//!   never starves sibling local/compute pools).
//! - Event-driven `Arc<Notify>` wakeups + exact backoff deadlines (zero 2ms busy-polling).
//! - Live lease-heartbeat renewal tasks + periodic stalled-worker lease reclamation sweeps.
//! - Concurrent `UncertainCompletion` reconciliation probes overlapping Wave N+1 dispatch.
//! - Abort-safe cancellation preserving verified outputs and protecting external mutations.

use crate::core::adaptive_concurrency::AdaptiveConcurrencyGovernor;
use crate::core::equilibrium_controller::EquilibriumController;
use crate::core::work_dag_coordinator::WorkDagCoordinator;
use crate::domain::interfaces::work_coordination::{
    IWorkRunner, IArtifactIntegrator, IWorkItemVerifier,
};
use crate::domain::types::work_dispatch_types::{
    WorkItemClaim, WorkRunnerOutcome, WorkIntegrationReceipt, WorkRunnerOutcomeKind,
};
use crate::domain::types::work_batch_types::{WorkBatch, WorkReconciliationReport};
use crate::domain::types::work_item_types::{
    SideEffectClass, VerificationVerdict, WorkItemRecord, WorkItemVerification,
};
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::worker_pool_types::{
    AdaptiveConcurrencySnapshot, WorkPipelineMetrics,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::work_dag_math::compute_artifact_sha256_hex;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio::task::JoinSet;

/// Concurrency control strategy executed by `WorkPipelineDispatcher`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcurrencyStrategy {
    Sequential,
    Fixed(usize),
    Adaptive {
        min_limit: usize,
        initial_limit: usize,
        max_limit: usize,
    },
}

impl ConcurrencyStrategy {
    pub fn label(self) -> String {
        match self {
            Self::Sequential => "sequential(1)".to_string(),
            Self::Fixed(n) => format!("fixed({n})"),
            Self::Adaptive {
                min_limit,
                initial_limit,
                max_limit,
            } => format!("adaptive({min_limit}..{max_limit},init={initial_limit})"),
        }
    }
}

/// Default provenance-preserving integrator validating digest format & stamping integration metadata.
#[derive(Default)]
pub struct ProvenanceArtifactIntegrator;

impl IArtifactIntegrator for ProvenanceArtifactIntegrator {
    fn integrate_item(
        &self,
        _batch: &WorkBatch,
        item: &WorkItemRecord,
    ) -> Result<WorkIntegrationReceipt, String> {
        let now = now_ms();
        let mut committed = Vec::with_capacity(item.output_artifacts.len());
        for mut art in item.output_artifacts.clone() {
            if art.artifact_key.trim().is_empty() || art.sha256_digest.len() < 16 {
                return Err(format!(
                    "INTEGRATION_INVALID_PROVENANCE: Item '{}' emitted artifact with missing key or digest.",
                    item.item_id
                ));
            }
            art.integrated = true;
            committed.push(art);
        }
        Ok(WorkIntegrationReceipt {
            item_id: item.item_id.clone(),
            generation: item.generation,
            integrated_at_ms: now,
            artifacts_committed: committed,
            status_summary: format!("integrated_gen_{}", item.generation),
        })
    }
}

/// Independent deterministic verifier enforcing the full 7-way verdict taxonomy (§3.7).
pub struct DeterministicWorkVerifier {
    verifier_id: String,
}

impl Default for DeterministicWorkVerifier {
    fn default() -> Self {
        Self::new("assurance:deterministic-verifier")
    }
}

impl DeterministicWorkVerifier {
    pub fn new(verifier_id: impl Into<String>) -> Self {
        Self {
            verifier_id: verifier_id.into(),
        }
    }
}

impl IWorkItemVerifier for DeterministicWorkVerifier {
    fn verify_item(&self, _plan: &WorkBatch, unit: &WorkItemRecord) -> WorkItemVerification {
        let now = now_ms();
        if unit
            .input_payload
            .get("requireExternalVerifier")
            .and_then(|v| v.as_bool())
            == Some(true)
        {
            return WorkItemVerification {
                verdict: VerificationVerdict::Unverifiable,
                verifier_id: self.verifier_id.clone(),
                checked_at_ms: now,
                summary: "Unit requires an external assurance verifier not attached to this pipeline."
                    .to_string(),
                evidence_refs: Vec::new(),
            };
        }
        if unit.output_artifacts.is_empty() && unit.raw_output.is_none() {
            return WorkItemVerification {
                verdict: VerificationVerdict::Missing,
                verifier_id: self.verifier_id.clone(),
                checked_at_ms: now,
                summary: "No output payload or artifacts attached to unit.".to_string(),
                evidence_refs: Vec::new(),
            };
        }
        if let Some(min_arts) = unit
            .input_payload
            .get("minArtifacts")
            .and_then(|v| v.as_u64())
        {
            if (unit.output_artifacts.len() as u64) < min_arts {
                return WorkItemVerification {
                    verdict: VerificationVerdict::PartiallyComplete,
                    verifier_id: self.verifier_id.clone(),
                    checked_at_ms: now,
                    summary: format!(
                        "Expected at least {min_arts} artifact(s), found {}.",
                        unit.output_artifacts.len()
                    ),
                    evidence_refs: Vec::new(),
                };
            }
        }
        for art in &unit.output_artifacts {
            if !art.integrated {
                return WorkItemVerification {
                    verdict: VerificationVerdict::PartiallyComplete,
                    verifier_id: self.verifier_id.clone(),
                    checked_at_ms: now,
                    summary: format!("Artifact '{}' was not marked integrated.", art.artifact_key),
                    evidence_refs: vec![art.artifact_key.clone()],
                };
            }
            if art.sha256_digest.len() != 64
                || !art.sha256_digest.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return WorkItemVerification {
                    verdict: VerificationVerdict::Corrupted,
                    verifier_id: self.verifier_id.clone(),
                    checked_at_ms: now,
                    summary: format!("Artifact '{}' has malformed SHA-256 digest.", art.artifact_key),
                    evidence_refs: vec![art.artifact_key.clone()],
                };
            }
            if art.item_id != unit.item_id || art.generation != unit.generation {
                return WorkItemVerification {
                    verdict: VerificationVerdict::Conflicting,
                    verifier_id: self.verifier_id.clone(),
                    checked_at_ms: now,
                    summary: format!(
                        "Artifact '{}' provenance mismatch (expected item={} gen={}).",
                        art.artifact_key, unit.item_id, unit.generation
                    ),
                    evidence_refs: vec![art.artifact_key.clone()],
                };
            }
        }
        if let Some(req_keys) = unit
            .input_payload
            .get("requiredOutputKeys")
            .and_then(|v| v.as_array())
        {
            let obj = unit.raw_output.as_ref().and_then(|v| v.as_object());
            for key in req_keys.iter().filter_map(|v| v.as_str()) {
                if obj.is_none_or(|m| !m.contains_key(key)) {
                    return WorkItemVerification {
                        verdict: VerificationVerdict::CompleteIncorrect,
                        verifier_id: self.verifier_id.clone(),
                        checked_at_ms: now,
                        summary: format!("Output JSON missing required key '{key}'."),
                        evidence_refs: Vec::new(),
                    };
                }
            }
        }
        if unit
            .input_payload
            .get("verifyPayloadHash")
            .and_then(|v| v.as_bool())
            == Some(true)
        {
            if let Some(res_text) = unit
                .raw_output
                .as_ref()
                .and_then(|v| v.get("result"))
                .and_then(|v| v.as_str())
            {
                let recomputed = compute_artifact_sha256_hex(res_text.as_bytes());
                if !unit
                    .output_artifacts
                    .iter()
                    .any(|a| a.sha256_digest.eq_ignore_ascii_case(&recomputed))
                {
                    return WorkItemVerification {
                        verdict: VerificationVerdict::Corrupted,
                        verifier_id: self.verifier_id.clone(),
                        checked_at_ms: now,
                        summary: "Recomputed SHA-256 of output result did not match claimed artifact digest."
                            .to_string(),
                        evidence_refs: vec![recomputed],
                    };
                }
            }
        }
        if let Some(expected_sha) = unit
            .input_payload
            .get("expectedSha256")
            .and_then(|v| v.as_str())
        {
            if !unit
                .output_artifacts
                .iter()
                .any(|a| a.sha256_digest.eq_ignore_ascii_case(expected_sha))
            {
                return WorkItemVerification {
                    verdict: VerificationVerdict::CompleteIncorrect,
                    verifier_id: self.verifier_id.clone(),
                    checked_at_ms: now,
                    summary: "Output digest did not match expectedSha256 acceptance criterion."
                        .to_string(),
                    evidence_refs: vec![expected_sha.to_string()],
                };
            }
        }
        if let Some(must_contain) = unit
            .input_payload
            .get("expectedSubstring")
            .and_then(|v| v.as_str())
        {
            let serialized = unit
                .raw_output
                .as_ref()
                .map(|v| v.to_string())
                .unwrap_or_default();
            if !serialized.contains(must_contain) {
                return WorkItemVerification {
                    verdict: VerificationVerdict::CompleteIncorrect,
                    verifier_id: self.verifier_id.clone(),
                    checked_at_ms: now,
                    summary: format!("Output missing expected substring '{must_contain}'."),
                    evidence_refs: Vec::new(),
                };
            }
        }
        WorkItemVerification {
            verdict: VerificationVerdict::CompleteCorrect,
            verifier_id: self.verifier_id.clone(),
            checked_at_ms: now,
            summary: format!(
                "Verified {} artifact(s) with intact SHA-256 provenance at gen={}.",
                unit.output_artifacts.len(),
                unit.generation
            ),
            evidence_refs: unit
                .output_artifacts
                .iter()
                .map(|a| format!("{}#{}", a.artifact_key, &a.sha256_digest[..12]))
                .collect(),
        }
    }
}

/// Complete result of dispatching a batch through `WorkPipelineDispatcher`.
#[derive(Debug, Clone)]
pub struct WorkDispatchResult {
    pub reconciliation: WorkReconciliationReport,
    pub telemetry: WorkPipelineMetrics,
    pub concurrency_snapshot: AdaptiveConcurrencySnapshot,
    pub pool_snapshots: BTreeMap<String, AdaptiveConcurrencySnapshot>,
}

/// Coordinates overlapping Dispatch → Integrate → Verify stages across heterogeneous `IWorkRunner`s.
pub struct WorkPipelineDispatcher {
    coordinator: Arc<WorkDagCoordinator>,
    runners_by_kind: BTreeMap<String, Arc<dyn IWorkRunner>>,
    integrator: Arc<dyn IArtifactIntegrator>,
    verifier: Arc<dyn IWorkItemVerifier>,
    equilibrium: Option<Arc<EquilibriumController>>,
}

impl WorkPipelineDispatcher {
    pub fn new(
        coordinator: Arc<WorkDagCoordinator>,
        runners: Vec<Arc<dyn IWorkRunner>>,
        integrator: Arc<dyn IArtifactIntegrator>,
        verifier: Arc<dyn IWorkItemVerifier>,
        equilibrium: Option<Arc<EquilibriumController>>,
    ) -> Self {
        let mut runners_by_kind = BTreeMap::new();
        for r in runners {
            runners_by_kind.insert(r.kind().as_str().to_string(), r);
        }
        Self {
            coordinator,
            runners_by_kind,
            integrator,
            verifier,
            equilibrium,
        }
    }

    fn build_pool_governor(
        &self,
        pool_name: &str,
        strategy: ConcurrencyStrategy,
        decomposable: bool,
        batch_max: usize,
        runner_max: usize,
    ) -> Arc<AdaptiveConcurrencyGovernor> {
        let hard_cap = batch_max.min(runner_max.max(1)).max(1);
        Arc::new(match strategy {
            ConcurrencyStrategy::Sequential => {
                AdaptiveConcurrencyGovernor::fixed(pool_name, 1, self.equilibrium.clone())
            }
            ConcurrencyStrategy::Fixed(n) => {
                AdaptiveConcurrencyGovernor::fixed(pool_name, n.min(hard_cap), self.equilibrium.clone())
            }
            ConcurrencyStrategy::Adaptive {
                min_limit,
                initial_limit,
                max_limit,
            } => {
                let effective_max = if decomposable {
                    max_limit.min(hard_cap)
                } else {
                    1
                };
                AdaptiveConcurrencyGovernor::adaptive(
                    pool_name,
                    min_limit.min(effective_max),
                    initial_limit.min(effective_max),
                    effective_max,
                    self.equilibrium.clone(),
                )
            }
        })
    }

    /// Dispatches `batch_id` to quiescence with isolated per-pool governors, live lease
    /// heartbeats, lease-expiry reclamation, concurrent uncertain reconciliation, and event-driven wakeups.
    pub async fn dispatch_batch(
        &self,
        batch_id: &str,
        strategy: ConcurrencyStrategy,
        cancel: Option<&CancellationToken>,
    ) -> Result<WorkDispatchResult, String> {
        let run_guard = self.coordinator.try_start_batch_dispatch(batch_id, cancel)?;
        let active_cancel = run_guard.cancel_token().clone();
        let wall_start = Instant::now();
        let batch = self
            .coordinator
            .get_batch(batch_id)?
            .ok_or_else(|| format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"))?;

        let global_governor = self.build_pool_governor(
            batch_id,
            strategy,
            batch.qualification.decomposable,
            batch.max_concurrency,
            64,
        );
        let mut kind_governors: BTreeMap<String, Arc<AdaptiveConcurrencyGovernor>> =
            BTreeMap::new();
        for (kind, runner) in &self.runners_by_kind {
            let desc = runner.descriptor();
            kind_governors.insert(
                kind.clone(),
                self.build_pool_governor(
                    &format!("{batch_id}:{kind}"),
                    strategy,
                    batch.qualification.decomposable,
                    batch.max_concurrency,
                    desc.max_concurrency,
                ),
            );
        }

        let wake = Arc::new(Notify::new());
        let agg_run_ms = Arc::new(AtomicU64::new(0));
        let total_queue_wait_ms = Arc::new(AtomicU64::new(0));
        let queue_samples = Arc::new(AtomicU64::new(0));
        let total_int_ms = Arc::new(AtomicU64::new(0));
        let int_samples = Arc::new(AtomicU64::new(0));
        let total_ver_ms = Arc::new(AtomicU64::new(0));
        let ver_samples = Arc::new(AtomicU64::new(0));
        let uncertain_recoveries = Arc::new(AtomicU64::new(0));
        let recovery_time_ms = Arc::new(AtomicU64::new(0));

        let mut run_tasks: JoinSet<()> = JoinSet::new();
        let mut post_tasks: JoinSet<String> = JoinSet::new();
        let mut reconcile_tasks: JoinSet<String> = JoinSet::new();
        let mut in_flight_post_items: BTreeSet<String> = BTreeSet::new();
        let mut in_flight_reconcile_items: BTreeSet<String> = BTreeSet::new();

        loop {
            if active_cancel.is_cancelled() {
                run_tasks.abort_all();
                post_tasks.abort_all();
                reconcile_tasks.abort_all();
                let _ = self
                    .coordinator
                    .cancel_batch(batch_id, "cancelled_by_caller");
                break;
            }
            while let Some(res) = run_tasks.try_join_next() {
                let _ = res;
            }
            while let Some(res) = post_tasks.try_join_next() {
                if let Ok(done_id) = res {
                    in_flight_post_items.remove(&done_id);
                }
            }
            while let Some(res) = reconcile_tasks.try_join_next() {
                if let Ok(done_id) = res {
                    in_flight_reconcile_items.remove(&done_id);
                }
            }

            // 0. Reclaim any stalled/dead runner leases before inspecting pending stages.
            let _ = self.coordinator.reclaim_expired_leases(batch_id);

            // 1. Zero-full-clone stage snapshot.
            let stages = self.coordinator.pending_stages_snapshot(batch_id)?;
            let int_backlog = stages.integration_pending_ids.len() + in_flight_post_items.len();
            let ver_backlog = stages.verification_pending_ids.len();
            global_governor.update_pipeline_backlogs(int_backlog, ver_backlog);
            for gov in kind_governors.values() {
                gov.update_pipeline_backlogs(int_backlog, ver_backlog);
            }

            // 2. Spawn overlapping Integration + Verification tasks for completed items (Wave N).
            for iid in stages.integration_pending_ids {
                if !in_flight_post_items.insert(iid.clone()) {
                    continue;
                }
                let cp = Arc::clone(&self.coordinator);
                let integ = Arc::clone(&self.integrator);
                let verif = Arc::clone(&self.verifier);
                let bid = batch_id.to_string();
                let int_ms = Arc::clone(&total_int_ms);
                let int_cnt = Arc::clone(&int_samples);
                let ver_ms = Arc::clone(&total_ver_ms);
                let ver_cnt = Arc::clone(&ver_samples);
                let wake_c = Arc::clone(&wake);
                post_tasks.spawn(async move {
                    let t0 = Instant::now();
                    if cp.integrate_item(&bid, &iid, integ.as_ref()).is_ok() {
                        int_ms.fetch_add(t0.elapsed().as_millis() as u64, Ordering::Relaxed);
                        int_cnt.fetch_add(1, Ordering::Relaxed);
                        let t1 = Instant::now();
                        let _ = cp.verify_item(&bid, &iid, verif.as_ref());
                        ver_ms.fetch_add(t1.elapsed().as_millis() as u64, Ordering::Relaxed);
                        ver_cnt.fetch_add(1, Ordering::Relaxed);
                    }
                    wake_c.notify_one();
                    iid
                });
            }
            for iid in stages.verification_pending_ids {
                if !in_flight_post_items.insert(iid.clone()) {
                    continue;
                }
                let cp = Arc::clone(&self.coordinator);
                let verif = Arc::clone(&self.verifier);
                let bid = batch_id.to_string();
                let ver_ms = Arc::clone(&total_ver_ms);
                let ver_cnt = Arc::clone(&ver_samples);
                let wake_c = Arc::clone(&wake);
                post_tasks.spawn(async move {
                    let t1 = Instant::now();
                    if cp.verify_item(&bid, &iid, verif.as_ref()).is_ok() {
                        ver_ms.fetch_add(t1.elapsed().as_millis() as u64, Ordering::Relaxed);
                        ver_cnt.fetch_add(1, Ordering::Relaxed);
                    }
                    wake_c.notify_one();
                    iid
                });
            }

            // 3. Concurrently probe UncertainCompletion items without stalling Wave N+1 dispatch.
            for u in stages.uncertain_items {
                if !in_flight_reconcile_items.insert(u.item_id.clone()) {
                    continue;
                }
                let runner = self.runners_by_kind.get(&u.required_worker_kind).cloned();
                let cp = Arc::clone(&self.coordinator);
                let bid = batch_id.to_string();
                let rec_cnt = Arc::clone(&uncertain_recoveries);
                let rec_ms = Arc::clone(&recovery_time_ms);
                let wake_c = Arc::clone(&wake);
                reconcile_tasks.spawn(async move {
                    let t_rec = Instant::now();
                    let iid = u.item_id.clone();
                    let confirmed = if let Some(r) = runner {
                        let probe_claim = WorkItemClaim {
                            batch_id: bid.clone(),
                            item_id: u.item_id.clone(),
                            parent_objective_id: u.parent_objective_id.clone(),
                            title: u.title.clone(),
                            description: u.description.clone(),
                            required_worker_kind: u.required_worker_kind.clone(),
                            generation: u.generation,
                            fencing_token: u.fencing_token.clone().unwrap_or_default(),
                            lease_ttl_ms: u.lease_ttl_ms,
                            max_run_ms: u.max_run_ms,
                            queued_wait_ms: 0,
                            idempotency_key: u.idempotency_key.clone(),
                            side_effect_class: u.side_effect_class,
                            input_payload: u.input_payload.clone(),
                            acceptance_criteria: u.acceptance_criteria.clone(),
                            shared_resources: u.shared_resources.clone(),
                        };
                        r.reconcile_uncertain(probe_claim).await
                    } else {
                        None
                    };
                    let _ = cp.reconcile_uncertain_item(&bid, &iid, confirmed, true);
                    rec_cnt.fetch_add(1, Ordering::Relaxed);
                    rec_ms.fetch_add(t_rec.elapsed().as_millis() as u64, Ordering::Relaxed);
                    wake_c.notify_one();
                    iid
                });
            }

            // 4. Dispatch ready items across per-kind governors (isolated congestion domains).
            let mut dispatched_any = false;
            for (kind, runner) in &self.runners_by_kind {
                let Some(kind_gov) = kind_governors.get(kind) else {
                    continue;
                };
                while let Some(global_permit) = global_governor.try_acquire() {
                    let Some(kind_permit) = kind_gov.try_acquire() else {
                        drop(global_permit);
                        break;
                    };
                    let next = self.coordinator.claim_next_ready_item(
                        batch_id,
                        &runner.descriptor().worker_id,
                        &[kind.as_str()],
                    )?;
                    let Some(claim) = next else {
                        drop(kind_permit);
                        drop(global_permit);
                        break;
                    };
                    let waited = claim.queued_wait_ms;
                    global_governor.record_queue_wait(waited);
                    kind_gov.record_queue_wait(waited);
                    total_queue_wait_ms.fetch_add(waited, Ordering::Relaxed);
                    queue_samples.fetch_add(1, Ordering::Relaxed);

                    dispatched_any = true;
                    let cp = Arc::clone(&self.coordinator);
                    let r_arc = Arc::clone(runner);
                    let g_gov = Arc::clone(&global_governor);
                    let k_gov = Arc::clone(kind_gov);
                    let run_acc = Arc::clone(&agg_run_ms);
                    let parent_cancel = active_cancel.clone();
                    let wake_c = Arc::clone(&wake);
                    run_tasks.spawn(async move {
                        let _g_permit = global_permit;
                        let _k_permit = kind_permit;
                        let iid = claim.item_id.clone();
                        let bid = claim.batch_id.clone();
                        let gen = claim.generation;
                        let tok = claim.fencing_token.clone();
                        let se_class = claim.side_effect_class;
                        let max_run_ms = claim.max_run_ms.max(50);
                        let worker_id = r_arc.descriptor().worker_id;
                        let attempt_cancel = CancellationToken::new();
                        let hb_interval = Duration::from_millis((claim.lease_ttl_ms / 3).max(25));
                        let hb_stop = CancellationToken::new();
                        let hb_stop_c = hb_stop.clone();
                        let hb_cp = Arc::clone(&cp);
                        let hb_bid = bid.clone();
                        let hb_iid = iid.clone();
                        let hb_tok = tok.clone();
                        let hb_ttl = claim.lease_ttl_ms;
                        let hb_deadline = Instant::now() + Duration::from_millis(max_run_ms);
                        let hb_task = tokio::spawn(async move {
                            while Instant::now() < hb_deadline {
                                tokio::select! {
                                    biased;
                                    _ = hb_stop_c.cancelled() => break,
                                    _ = tokio::time::sleep(hb_interval) => {
                                        if Instant::now() >= hb_deadline { break; }
                                        let _ = hb_cp.heartbeat_item(&hb_bid, &hb_iid, gen, &hb_tok, Some(hb_ttl), Some("runner_active"));
                                    }
                                }
                            }
                        });

                        let t0 = Instant::now();
                        let run_fut = r_arc.run_claimed_item(claim, Some(&attempt_cancel));
                        let outcome = tokio::select! {
                            biased;
                            _ = parent_cancel.cancelled() => {
                                attempt_cancel.cancel();
                                WorkRunnerOutcome {
                                    worker_id,
                                    status: if se_class == SideEffectClass::ExternalMutating { WorkRunnerOutcomeKind::UncertainExternal } else { WorkRunnerOutcomeKind::TransientFailure },
                                    duration_ms: t0.elapsed().as_millis() as u64,
                                    output: None,
                                    artifacts: Vec::new(),
                                    error: Some("Attempt cancelled by coordinator".to_string()),
                                    throttled: false,
                                }
                            }
                            timed = tokio::time::timeout(Duration::from_millis(max_run_ms), run_fut) => {
                                match timed {
                                    Ok(out) => out,
                                    Err(_) => {
                                        attempt_cancel.cancel();
                                        WorkRunnerOutcome {
                                            worker_id,
                                            status: if se_class == SideEffectClass::ExternalMutating { WorkRunnerOutcomeKind::UncertainExternal } else { WorkRunnerOutcomeKind::TransientFailure },
                                            duration_ms: max_run_ms,
                                            output: None,
                                            artifacts: Vec::new(),
                                            error: Some(format!("WORK_START_TO_CLOSE_TIMEOUT: Attempt exceeded {max_run_ms}ms hard ceiling")),
                                            throttled: false,
                                        }
                                    }
                                }
                            }
                        };
                        hb_stop.cancel();
                        let _ = hb_task.await;

                        let elapsed = outcome.duration_ms.max(t0.elapsed().as_millis() as u64);
                        run_acc.fetch_add(elapsed, Ordering::Relaxed);
                        let ok = outcome.status == WorkRunnerOutcomeKind::Completed;
                        let throttled = outcome.throttled;
                        let _ = cp.submit_runner_outcome(&bid, &iid, gen, &tok, outcome);
                        g_gov.record_outcome_with_latency(ok, throttled, Some(elapsed));
                        k_gov.record_outcome_with_latency(ok, throttled, Some(elapsed));
                        wake_c.notify_one();
                    });
                }
            }

            let min_breaker_ms = kind_governors
                .values()
                .filter_map(|g| g.circuit_remaining_ms())
                .min();
            if !dispatched_any
                && run_tasks.is_empty()
                && post_tasks.is_empty()
                && reconcile_tasks.is_empty()
            {
                let latest = self.coordinator.pending_stages_snapshot(batch_id)?;
                let has_work = latest.ready_count > 0
                    || latest.backoff_delayed_count > 0
                    || !latest.integration_pending_ids.is_empty()
                    || !latest.verification_pending_ids.is_empty()
                    || !latest.uncertain_items.is_empty();
                if !has_work {
                    break;
                }
                if let Some(delay_ms) = latest.next_backoff_wake_ms.or(min_breaker_ms) {
                    tokio::time::sleep(Duration::from_millis(delay_ms.clamp(1, 500))).await;
                    continue;
                }
            }

            let backoff_wait = stages
                .next_backoff_wake_ms
                .map(|ms| Duration::from_millis(ms.clamp(1, 250)))
                .unwrap_or_else(|| Duration::from_millis(250));
            tokio::select! {
                _ = wake.notified() => {}
                Some(_) = run_tasks.join_next(), if !run_tasks.is_empty() => {}
                Some(res) = post_tasks.join_next(), if !post_tasks.is_empty() => {
                    if let Ok(done_id) = res {
                        in_flight_post_items.remove(&done_id);
                    }
                }
                Some(res) = reconcile_tasks.join_next(), if !reconcile_tasks.is_empty() => {
                    if let Ok(done_id) = res {
                        in_flight_reconcile_items.remove(&done_id);
                    }
                }
                _ = tokio::time::sleep(backoff_wait) => {}
            }
        }

        let wall_ms = wall_start.elapsed().as_millis().max(1) as u64;
        let final_batch = self
            .coordinator
            .get_batch(batch_id)?
            .ok_or_else(|| format!("WORK_BATCH_NOT_FOUND: '{batch_id}'"))?;
        let reconciliation = self.coordinator.reconcile_batch(batch_id)?;
        let retries_total: u64 = final_batch.items.iter().map(|u| u.retry_count as u64).sum();
        let throughput = (reconciliation.verified_count as f64) / (wall_ms as f64 / 1000.0);
        let q_cnt = queue_samples.load(Ordering::Relaxed).max(1) as f64;
        let i_cnt = int_samples.load(Ordering::Relaxed).max(1) as f64;
        let v_cnt = ver_samples.load(Ordering::Relaxed).max(1) as f64;

        let telemetry = WorkPipelineMetrics {
            batch_id: batch_id.to_string(),
            strategy_label: strategy.label(),
            wall_clock_ms: wall_ms,
            aggregate_run_ms: agg_run_ms.load(Ordering::Relaxed),
            throughput_items_per_sec: (throughput * 100.0).round() / 100.0,
            avg_queue_latency_ms: total_queue_wait_ms.load(Ordering::Relaxed) as f64 / q_cnt,
            avg_integration_latency_ms: total_int_ms.load(Ordering::Relaxed) as f64 / i_cnt,
            avg_verification_latency_ms: total_ver_ms.load(Ordering::Relaxed) as f64 / v_cnt,
            peak_concurrency: global_governor.peak_in_flight(),
            final_concurrency_limit: global_governor.current_limit(),
            retries_total,
            failures_total: reconciliation.failed_count as u64,
            verified_total: reconciliation.verified_count as u64,
            duplicate_work_prevented: final_batch.duplicate_submissions_prevented,
            stale_commits_rejected: final_batch.stale_commits_rejected,
            uncertain_recoveries_total: uncertain_recoveries.load(Ordering::Relaxed),
            recovery_time_ms: recovery_time_ms.load(Ordering::Relaxed),
        };

        let pool_snapshots = kind_governors
            .into_iter()
            .map(|(k, g)| (k, g.snapshot()))
            .collect();

        Ok(WorkDispatchResult {
            reconciliation,
            telemetry,
            concurrency_snapshot: global_governor.snapshot(),
            pool_snapshots,
        })
    }
}
