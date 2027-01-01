// [LAYER: CORE]
//! Controlled 3-Trial Comparative Work DAG Coordination Benchmark Suite (`heav3ns-micro work-bench`, §XI):
//! Compares Sequential(1), Fixed(4) (legacy headless cap), Fixed(6) (Antigravity observational
//! reference width), and Adaptive(1..8) (Gradient2 + AIMD + Equilibrium + pipeline backpressure)
//! across:
//! 1. Multi-wave fan-out + fan-in DAG (repeated across 3 trials for statistical reproducibility)
//! 2. Asymmetric critical-path DAG (proving critical-path-first makespan reduction)
//! 3. Chaos resilience run (429 throttling + exponential backoff + ExternalMutating uncertain
//!    reconciliation + hash-chained audit verification).

use crate::core::equilibrium_controller::EquilibriumController;
use crate::core::work_dag_coordinator::{WorkDagCoordinator, WorkItemSpec};
use crate::core::work_pipeline_dispatcher::{
    ConcurrencyStrategy, DeterministicWorkVerifier, WorkPipelineDispatcher,
    ProvenanceArtifactIntegrator,
};
use crate::domain::interfaces::work_coordination::{WorkFuture, IWorkRunner};
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::work_dispatch_types::{
    WorkItemClaim, WorkRunnerOutcome, WorkRunnerOutcomeKind,
};
use crate::domain::types::work_item_types::{SideEffectClass, WorkOutputArtifact};
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::worker_pool_types::{
    WorkPipelineMetrics, WorkerPoolAvailability, WorkerPoolKind, WorkerPoolDescriptor,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::work_dag_math::compute_artifact_sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_INJECTED_FAULT_KEYS: usize = 256;

struct ControlledBenchRunner {
    worker_id: String,
    item_latency_ms: u64,
    inject_faults: bool,
    injected_once: Mutex<BTreeSet<String>>,
}

impl ControlledBenchRunner {
    fn new(worker_id: &str, item_latency_ms: u64, inject_faults: bool) -> Self {
        Self {
            worker_id: worker_id.to_string(),
            item_latency_ms,
            inject_faults,
            injected_once: Mutex::new(BTreeSet::new()),
        }
    }

    fn build_completed_outcome(
        &self,
        claim: &WorkItemClaim,
        elapsed_ms: u64,
    ) -> WorkRunnerOutcome {
        let payload_str = format!("bench:{}:{}", claim.item_id, claim.idempotency_key);
        let digest = compute_artifact_sha256_hex(payload_str.as_bytes());
        WorkRunnerOutcome {
            worker_id: self.worker_id.clone(),
            status: WorkRunnerOutcomeKind::Completed,
            duration_ms: elapsed_ms,
            output: Some(json!({
                "itemId": claim.item_id,
                "digest": digest,
                "ok": true
            })),
            artifacts: vec![WorkOutputArtifact {
                artifact_key: format!("bench/{}", claim.item_id),
                sha256_digest: digest,
                size_bytes: payload_str.len() as u64,
                version: 1,
                item_id: claim.item_id.clone(),
                worker_id: self.worker_id.clone(),
                generation: claim.generation,
                integrated: false,
                verified: false,
                produced_at_ms: now_ms(),
            }],
            error: None,
            throttled: false,
        }
    }
}

impl IWorkRunner for ControlledBenchRunner {
    fn descriptor(&self) -> WorkerPoolDescriptor {
        WorkerPoolDescriptor {
            worker_id: self.worker_id.clone(),
            kind: WorkerPoolKind::DeterministicTransform,
            availability: WorkerPoolAvailability::VerifiedOperational,
            unavailable_reason: None,
            capabilities: vec!["controlled_benchmark".to_string()],
            permissions: vec!["isolated_benchmark".to_string()],
            max_concurrency: 16,
            observed_p95_latency_ms: self.item_latency_ms,
            failure_rate_pct: 0,
            throttle_events: 0,
        }
    }

    fn run_claimed_item<'a>(
        &'a self,
        claim: WorkItemClaim,
        _cancel: Option<&'a CancellationToken>,
    ) -> WorkFuture<'a, WorkRunnerOutcome> {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(self.item_latency_ms)).await;
            if self.inject_faults {
                let first_time = {
                    let mut seen = self
                        .injected_once
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if seen.len() >= MAX_INJECTED_FAULT_KEYS && !seen.contains(&claim.item_id) {
                        if let Some(first) = seen.iter().next().cloned() {
                            seen.remove(&first);
                        }
                    }
                    seen.insert(claim.item_id.clone())
                };
                if first_time && claim.item_id == "w1-i02" {
                    return WorkRunnerOutcome {
                        worker_id: self.worker_id.clone(),
                        status: WorkRunnerOutcomeKind::TransientFailure,
                        duration_ms: self.item_latency_ms,
                        output: None,
                        artifacts: Vec::new(),
                        error: Some("Simulated 429 throttle / transient failure".to_string()),
                        throttled: true,
                    };
                }
                if first_time && claim.side_effect_class == SideEffectClass::ExternalMutating {
                    return WorkRunnerOutcome {
                        worker_id: self.worker_id.clone(),
                        status: WorkRunnerOutcomeKind::UncertainExternal,
                        duration_ms: self.item_latency_ms,
                        output: None,
                        artifacts: Vec::new(),
                        error: Some("Simulated lost HTTP response after external commit".to_string()),
                        throttled: false,
                    };
                }
            }
            self.build_completed_outcome(&claim, self.item_latency_ms)
        })
    }

    fn reconcile_uncertain<'a>(
        &'a self,
        claim: WorkItemClaim,
    ) -> WorkFuture<'a, Option<WorkRunnerOutcome>> {
        Box::pin(async move { Some(self.build_completed_outcome(&claim, 1)) })
    }
}

/// One strategy's comparative benchmark measurement across repeated trials.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StrategyBenchmarkEntry {
    pub strategy: String,
    pub trials: usize,
    pub median_wall_clock_ms: u64,
    pub max_wall_clock_ms: u64,
    pub speedup_vs_sequential: f64,
    pub ready_for_closure: bool,
    pub audit_chain_healthy: bool,
    pub telemetry: WorkPipelineMetrics,
}

/// Complete reproducible comparative benchmark report (§XI, Gate 9 & Gate 11).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkCoordinationBenchmarkReport {
    pub methodology: String,
    pub limitations: Vec<String>,
    pub trials_per_strategy: usize,
    pub items_per_wave: usize,
    pub total_items_per_run: usize,
    pub simulated_item_latency_ms: u64,
    pub strategies: Vec<StrategyBenchmarkEntry>,
    pub asymmetric_critical_path_adaptive: StrategyBenchmarkEntry,
    pub fault_injection_resilience: StrategyBenchmarkEntry,
}

fn build_two_wave_dag_specs(items_per_wave: usize, include_external_item: bool) -> Vec<WorkItemSpec> {
    let n = items_per_wave.clamp(2, 24);
    let mut specs = Vec::with_capacity(n * 2 + 1);
    let mut wave1_ids = Vec::with_capacity(n);
    for i in 0..n {
        let iid = format!("w1-i{:02}", i + 1);
        wave1_ids.push(iid.clone());
        let side_effect = if include_external_item && i == 0 {
            SideEffectClass::ExternalMutating
        } else {
            SideEffectClass::ReadOnly
        };
        specs.push(WorkItemSpec {
            item_id: iid.clone(),
            title: format!("Wave 1 Item {}", i + 1),
            description: format!("Independent wave-1 batch item {iid}"),
            dependencies: Vec::new(),
            shared_resources: vec![format!("partition:w1:{i}")],
            required_worker_kind: WorkerPoolKind::DeterministicTransform.as_str().to_string(),
            side_effect_class: side_effect,
            idempotency_key: Some(format!("idemp:{iid}")),
            acceptance_criteria: vec!["sha256_intact".to_string()],
            input_payload: json!({ "wave": 1, "index": i }),
            max_attempts: 3,
            priority: 0,
            lease_ttl_ms: Some(15_000),
            max_run_ms: Some(30_000),
        });
    }
    let mut wave2_ids = Vec::with_capacity(n);
    for i in 0..n {
        let iid = format!("w2-i{:02}", i + 1);
        wave2_ids.push(iid.clone());
        specs.push(WorkItemSpec {
            item_id: iid.clone(),
            title: format!("Wave 2 Item {}", i + 1),
            description: format!("Independent wave-2 item {iid} overlapping wave-1 verification"),
            dependencies: Vec::new(),
            shared_resources: vec![format!("partition:w2:{i}")],
            required_worker_kind: WorkerPoolKind::DeterministicTransform.as_str().to_string(),
            side_effect_class: SideEffectClass::Idempotent,
            idempotency_key: Some(format!("idemp:{iid}")),
            acceptance_criteria: vec!["sha256_intact".to_string()],
            input_payload: json!({ "wave": 2, "index": i }),
            max_attempts: 3,
            priority: 0,
            lease_ttl_ms: Some(15_000),
            max_run_ms: Some(30_000),
        });
    }
    let mut all_deps = wave1_ids;
    all_deps.extend(wave2_ids);
    specs.push(WorkItemSpec {
        item_id: "fan-in-reconcile".to_string(),
        title: "Final Fan-In Consolidation".to_string(),
        description: "Dependent consolidation item gated on all wave-1 and wave-2 verified items"
            .to_string(),
        dependencies: all_deps,
        shared_resources: vec!["partition:final".to_string()],
        required_worker_kind: WorkerPoolKind::DeterministicTransform.as_str().to_string(),
        side_effect_class: SideEffectClass::Idempotent,
        idempotency_key: Some("idemp:fan-in-reconcile".to_string()),
        acceptance_criteria: vec!["sha256_intact".to_string()],
        input_payload: json!({ "stage": "fan-in" }),
        max_attempts: 2,
        priority: 10,
        lease_ttl_ms: Some(15_000),
        max_run_ms: Some(30_000),
    });
    specs
}

/// Asymmetric DAG: 4-step critical chain (`cp-1 -> cp-2 -> cp-3 -> cp-4`) placed AFTER wide leaves
/// to verify critical-path-first scheduling eliminates tail-latency cliffs.
fn build_asymmetric_critical_path_specs(wide_leaves: usize) -> Vec<WorkItemSpec> {
    let mut specs = Vec::new();
    for i in 0..wide_leaves.clamp(4, 16) {
        let iid = format!("leaf-{:02}", i + 1);
        specs.push(WorkItemSpec {
            item_id: iid.clone(),
            title: format!("Leaf {iid}"),
            description: format!("Independent leaf {iid}"),
            dependencies: Vec::new(),
            shared_resources: vec![format!("leaf:{i}")],
            required_worker_kind: WorkerPoolKind::DeterministicTransform.as_str().to_string(),
            side_effect_class: SideEffectClass::ReadOnly,
            idempotency_key: Some(format!("k:{iid}")),
            acceptance_criteria: vec!["sha256_intact".to_string()],
            input_payload: json!({ "leaf": i }),
            max_attempts: 2,
            priority: 0,
            lease_ttl_ms: Some(15_000),
            max_run_ms: Some(30_000),
        });
    }
    let mut prev: Option<String> = None;
    for step in 1..=4 {
        let iid = format!("cp-{step}");
        specs.push(WorkItemSpec {
            item_id: iid.clone(),
            title: format!("Critical Path Step {step}"),
            description: format!("Chain step {step}"),
            dependencies: prev.into_iter().collect(),
            shared_resources: vec![format!("cp:{step}")],
            required_worker_kind: WorkerPoolKind::DeterministicTransform.as_str().to_string(),
            side_effect_class: SideEffectClass::ReadOnly,
            idempotency_key: Some(format!("k:{iid}")),
            acceptance_criteria: vec!["sha256_intact".to_string()],
            input_payload: json!({ "cpStep": step }),
            max_attempts: 2,
            priority: 0,
            lease_ttl_ms: Some(15_000),
            max_run_ms: Some(30_000),
        });
        prev = Some(iid);
    }
    specs
}

async fn run_strategy_trials(
    base_batch_id: &str,
    strategy: ConcurrencyStrategy,
    specs_builder: impl Fn() -> Vec<WorkItemSpec>,
    item_latency_ms: u64,
    inject_faults: bool,
    trials: usize,
) -> Result<StrategyBenchmarkEntry, String> {
    let n_trials = trials.max(1);
    let mut results = Vec::with_capacity(n_trials);
    for t in 0..n_trials {
        let batch_id = format!("{base_batch_id}-t{t}");
        let store = core_runtime().create_in_memory_work_ledger_store();
        let cp = Arc::new(WorkDagCoordinator::new(store));
        cp.create_batch(&batch_id, "bench-objective", "Comparative Benchmark", specs_builder(), 1, 8)?;
        let runner: Arc<dyn IWorkRunner> = Arc::new(ControlledBenchRunner::new(
            "bench-runner",
            item_latency_ms,
            inject_faults,
        ));
        let pipeline = WorkPipelineDispatcher::new(
            cp,
            vec![runner],
            Arc::new(ProvenanceArtifactIntegrator),
            Arc::new(DeterministicWorkVerifier::default()),
            Some(Arc::new(EquilibriumController::default())),
        );
        results.push(pipeline.dispatch_batch(&batch_id, strategy, None).await?);
    }
    results.sort_by_key(|r| r.telemetry.wall_clock_ms);
    let median_idx = results.len() / 2;
    let max_wall = results
        .last()
        .map(|r| r.telemetry.wall_clock_ms)
        .unwrap_or(0);
    let all_closed = results.iter().all(|r| r.reconciliation.ready_for_closure);
    let all_audit_ok = results.iter().all(|r| r.reconciliation.audit_chain_healthy);
    let median = results.swap_remove(median_idx);

    Ok(StrategyBenchmarkEntry {
        strategy: strategy.label(),
        trials: n_trials,
        median_wall_clock_ms: median.telemetry.wall_clock_ms,
        max_wall_clock_ms: max_wall,
        speedup_vs_sequential: 1.0,
        ready_for_closure: all_closed,
        audit_chain_healthy: all_audit_ok,
        telemetry: median.telemetry,
    })
}

/// Runs the controlled 3-trial comparative parallel benchmark suite across Sequential, Fixed(4),
/// Fixed(6), Adaptive(1..8), asymmetric critical-path DAG, and injected-fault resilience.
pub async fn run_parallel_work_coordination_benchmark_suite(
    items_per_wave: usize,
) -> Result<WorkCoordinationBenchmarkReport, String> {
    let n = items_per_wave.clamp(4, 16);
    let latency_ms = 12u64;
    let total_items = n * 2 + 1;
    let trials = 3usize;

    let seq = run_strategy_trials(
        "bench-seq",
        ConcurrencyStrategy::Sequential,
        || build_two_wave_dag_specs(n, false),
        latency_ms,
        false,
        trials,
    )
    .await?;
    let seq_wall = seq.median_wall_clock_ms.max(1) as f64;

    let mut fixed4 = run_strategy_trials(
        "bench-fix4",
        ConcurrencyStrategy::Fixed(4),
        || build_two_wave_dag_specs(n, false),
        latency_ms,
        false,
        trials,
    )
    .await?;
    fixed4.speedup_vs_sequential =
        ((seq_wall / fixed4.median_wall_clock_ms.max(1) as f64) * 100.0).round() / 100.0;

    let mut fixed6 = run_strategy_trials(
        "bench-fix6",
        ConcurrencyStrategy::Fixed(6),
        || build_two_wave_dag_specs(n, false),
        latency_ms,
        false,
        trials,
    )
    .await?;
    fixed6.speedup_vs_sequential =
        ((seq_wall / fixed6.median_wall_clock_ms.max(1) as f64) * 100.0).round() / 100.0;

    let mut adaptive = run_strategy_trials(
        "bench-adapt",
        ConcurrencyStrategy::Adaptive {
            min_limit: 1,
            initial_limit: 2,
            max_limit: 8,
        },
        || build_two_wave_dag_specs(n, false),
        latency_ms,
        false,
        trials,
    )
    .await?;
    adaptive.speedup_vs_sequential =
        ((seq_wall / adaptive.median_wall_clock_ms.max(1) as f64) * 100.0).round() / 100.0;

    let cp_seq = run_strategy_trials(
        "bench-cp-seq",
        ConcurrencyStrategy::Sequential,
        || build_asymmetric_critical_path_specs(n),
        latency_ms,
        false,
        1,
    )
    .await?;
    let mut cp_adapt = run_strategy_trials(
        "bench-cp-adapt",
        ConcurrencyStrategy::Adaptive {
            min_limit: 1,
            initial_limit: 4,
            max_limit: 6,
        },
        || build_asymmetric_critical_path_specs(n),
        latency_ms,
        false,
        trials,
    )
    .await?;
    cp_adapt.speedup_vs_sequential =
        ((cp_seq.median_wall_clock_ms.max(1) as f64 / cp_adapt.median_wall_clock_ms.max(1) as f64)
            * 100.0)
            .round()
            / 100.0;

    let mut resilience = run_strategy_trials(
        "bench-chaos",
        ConcurrencyStrategy::Adaptive {
            min_limit: 1,
            initial_limit: 4,
            max_limit: 6,
        },
        || build_two_wave_dag_specs(n, true),
        latency_ms,
        true,
        trials,
    )
    .await?;
    resilience.speedup_vs_sequential =
        ((seq_wall / resilience.median_wall_clock_ms.max(1) as f64) * 100.0).round() / 100.0;

    Ok(WorkCoordinationBenchmarkReport {
        methodology: format!(
            "3-trial median reproducible benchmark over {total_items}-item 2-wave fan-out/fan-in DAG, asymmetric 4-step critical-path DAG, and chaos fault-injection (429 throttle + backoff + ExternalMutating uncertain reconciliation), {latency_ms}ms runner I/O per item through WorkDagCoordinator + WorkPipelineDispatcher + hash-chained audit verification."
        ),
        limitations: vec![
            "Uses deterministic simulated runner latency (not live third-party APIs or external Antigravity browser tabs).".to_string(),
            "Measures local coordinator + pipelined stage overlap; real LLM/network workloads also depend on upstream provider rate limits.".to_string(),
            "In-memory ledger store isolates scheduling/pipeline overhead from disk fsync latency; FileWorkLedgerStore durability is verified separately in adversarial crash-resume tests.".to_string(),
        ],
        trials_per_strategy: trials,
        items_per_wave: n,
        total_items_per_run: total_items,
        simulated_item_latency_ms: latency_ms,
        strategies: vec![seq, fixed4, fixed6, adaptive],
        asymmetric_critical_path_adaptive: cp_adapt,
        fault_injection_resilience: resilience,
    })
}
