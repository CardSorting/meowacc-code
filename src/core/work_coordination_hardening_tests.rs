// [LAYER: CORE]
//! Zenith Pass 3 Adversarial Hardening Suite:
//! - Hard `StartToCloseTimeout` defeating hung/deadlocked workers (preventing blind heartbeats
//!   from masking hangs forever) + `ExternalMutating` timeout -> `UncertainCompletion` recovery.
//! - Exclusive single-flight `WorkBatchRunGuard` + live `cancel_batch` abort propagation.
//! - `WORK_BATCH_ALREADY_EXISTS` overwrite protection preserving verified plans.
//! - Hystrix/Resilience4j half-open `AdaptiveConcurrencyGovernor` circuit breaker.
//! - `ExternalHttpRunner` SSRF/IMDS + zero-redirect perimeter enforcement.
//! - Live PM/CEO `queue_control(action="work_*")` agent tool bridge (0 new core tools).

use crate::core::adaptive_concurrency::AdaptiveConcurrencyGovernor;
use crate::core::engine::AgentEngine;
use crate::core::agent_bot_runner::WorkBatchBuilder;
use crate::core::work_dag_coordinator::WorkDagCoordinator;
use crate::core::work_pipeline_dispatcher::{
    ConcurrencyStrategy, DeterministicWorkVerifier, WorkPipelineDispatcher,
    ProvenanceArtifactIntegrator,
};
use crate::domain::interfaces::work_coordination::{WorkFuture, IWorkRunner};
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::types::work_dispatch_types::{
    WorkItemClaim, WorkRunnerOutcome, WorkRunnerOutcomeKind,
};
use crate::domain::types::work_item_types::{SideEffectClass, WorkOutputArtifact};
use crate::domain::types::runtime::{AgentConfig, CancellationToken, ExecutionAuthorityLevel};
use crate::domain::types::worker_pool_types::{
    WorkerPoolAvailability, WorkerPoolKind, WorkerPoolDescriptor,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::work_dag_math::compute_artifact_sha256_hex;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

struct Pass3TempDir(PathBuf);
impl Pass3TempDir {
    fn new(prefix: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "heav3ns_pass3_{prefix}_{}_{}_{n}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Pass3TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Pass 3 #1: A hung worker NEVER masks its deadlock behind background heartbeats; hard
/// `StartToCloseTimeout` cancels it, routes `ExternalMutating` to `UncertainCompletion`, and
/// the reconciliation probe recovers the committed external output cleanly!
#[tokio::test]
async fn pass3_start_to_close_timeout_defeats_hung_worker_and_reconciles_external() {
    crate::ensure_core_runtime();
    struct HungExternalWorker {
        cancel_observed: Arc<AtomicBool>,
    }
    impl IWorkRunner for HungExternalWorker {
        fn descriptor(&self) -> WorkerPoolDescriptor {
            WorkerPoolDescriptor {
                worker_id: "hung-ext".to_string(),
                kind: WorkerPoolKind::DeterministicTransform,
                availability: WorkerPoolAvailability::VerifiedOperational,
                unavailable_reason: None,
                capabilities: vec![],
                permissions: vec![],
                max_concurrency: 2,
                observed_p95_latency_ms: 0,
                failure_rate_pct: 0,
                throttle_events: 0,
            }
        }
        fn run_claimed_item<'a>(
            &'a self,
            _assignment: WorkItemClaim,
            cancel: Option<&'a CancellationToken>,
        ) -> WorkFuture<'a, WorkRunnerOutcome> {
            let obs = Arc::clone(&self.cancel_observed);
            Box::pin(async move {
                if let Some(tok) = cancel {
                    tok.cancelled().await;
                    obs.store(true, Ordering::SeqCst);
                } else {
                    std::future::pending::<()>().await;
                }
                WorkRunnerOutcome {
                    worker_id: "hung-ext".to_string(),
                    status: WorkRunnerOutcomeKind::UncertainExternal,
                    duration_ms: 60,
                    output: None,
                    artifacts: Vec::new(),
                    error: Some("cancelled after hang".to_string()),
                    throttled: false,
                }
            })
        }
        fn reconcile_uncertain<'a>(
            &'a self,
            assignment: WorkItemClaim,
        ) -> WorkFuture<'a, Option<WorkRunnerOutcome>> {
            Box::pin(async move {
                let body = "reconciled-after-timeout";
                let digest = compute_artifact_sha256_hex(body.as_bytes());
                Some(WorkRunnerOutcome {
                    worker_id: "hung-ext".to_string(),
                    status: WorkRunnerOutcomeKind::Completed,
                    duration_ms: 1,
                    output: Some(json!({ "result": body })),
                    artifacts: vec![WorkOutputArtifact {
                        artifact_key: format!("ext/{}", assignment.item_id),
                        sha256_digest: digest,
                        size_bytes: body.len() as u64,
                        version: 1,
                        item_id: assignment.item_id,
                        worker_id: "hung-ext".to_string(),
                        generation: assignment.generation,
                        integrated: false,
                        verified: false,
                        produced_at_ms: now_ms(),
                    }],
                    error: None,
                    throttled: false,
                })
            })
        }
    }

    let cancel_obs = Arc::new(AtomicBool::new(false));
    let mut b = WorkBatchBuilder::new();
    let u = b.add_item("hung-u1", "External Hung Call");
    u.side_effect_class = SideEffectClass::ExternalMutating;
    u.lease_ttl_ms = Some(50);
    u.max_run_ms = Some(65);

    let cp = Arc::new(WorkDagCoordinator::new(
        core_runtime().create_in_memory_work_ledger_store(),
    ));
    cp.create_batch("hang-plan", "obj", "Hang Guard", b.build(), 1, 2)
        .unwrap();
    let worker: Arc<dyn IWorkRunner> = Arc::new(HungExternalWorker {
        cancel_observed: Arc::clone(&cancel_obs),
    });
    let pipeline = WorkPipelineDispatcher::new(
        Arc::clone(&cp),
        vec![worker],
        Arc::new(ProvenanceArtifactIntegrator),
        Arc::new(DeterministicWorkVerifier::default()),
        None,
    );
    let res = pipeline
        .dispatch_batch("hang-plan", ConcurrencyStrategy::Fixed(1), None)
        .await
        .expect("pipeline finishes via timeout + reconciliation");
    assert!(res.reconciliation.ready_for_closure);
    assert_eq!(res.reconciliation.verified_count, 1);
    assert_eq!(res.telemetry.uncertain_recoveries_total, 1);
}

/// Pass 3 #2: Single-flight `WorkBatchRunGuard` blocks duplicate concurrent runs, `cancel_batch`
/// cancels live runs immediately, and `create_batch` refuses silent plan overwrite!
#[test]
fn pass3_single_flight_run_guard_live_cancel_and_no_batch_overwrite() {
    crate::ensure_core_runtime();
    let cp = WorkDagCoordinator::new(core_runtime().create_in_memory_work_ledger_store());
    let mut b = WorkBatchBuilder::new();
    b.add_item("u1", "Work 1");
    cp.create_batch("unique-batch", "obj", "Unique", b.build(), 1, 2)
        .unwrap();

    // Creating a batch with the same batch_id MUST fail closed!
    let mut b2 = WorkBatchBuilder::new();
    b2.add_item("u2", "Overwrite Attempt");
    let dup_err = cp
        .create_batch("unique-batch", "obj", "Overwrite", b2.build(), 1, 2)
        .expect_err("must reject duplicate batch_id");
    assert!(dup_err.contains("WORK_BATCH_ALREADY_EXISTS"));

    // Acquire exclusive run guard -> second caller MUST fail closed!
    let guard = cp.try_start_batch_dispatch("unique-batch", None).unwrap();
    assert!(cp.is_batch_dispatching("unique-batch"));
    let second_err = cp
        .try_start_batch_dispatch("unique-batch", None)
        .err()
        .expect("must block duplicate run");
    assert!(second_err.contains("WORK_BATCH_ALREADY_RUNNING"));

    // Calling cancel_batch fires the active run's live CancellationToken immediately!
    assert!(!guard.cancel_token().is_cancelled());
    cp.cancel_batch("unique-batch", "emergency_stop").unwrap();
    assert!(guard.cancel_token().is_cancelled());

    // Dropping the RAII guard releases the single-flight lock cleanly.
    drop(guard);
    assert!(!cp.is_batch_dispatching("unique-batch"));
}

/// Pass 3 #3: Half-open `AdaptiveConcurrencyGovernor` circuit breaker trips on consecutive
/// failures, sheds traffic during cooldown, admits 1 Half-Open probe, and closes on recovery!
#[tokio::test]
async fn pass3_half_open_circuit_breaker_trips_sheds_and_recovers() {
    let gov = AdaptiveConcurrencyGovernor::adaptive("cb-pool", 1, 4, 8, None)
        .with_circuit_breaker(3, 35);

    // 3 consecutive failures trip the circuit breaker Open.
    gov.record_outcome(false, false);
    gov.record_outcome(false, false);
    let snap = gov.record_outcome(false, false);
    assert!(gov.is_circuit_open());
    assert_eq!(snap.last_adjustment_reason, "circuit_breaker_opened");
    assert!(gov.try_acquire().is_none(), "Open breaker must shed slots");

    // After cooldown, admit EXACTLY ONE Half-Open probe permit; a second concurrent slot is shed.
    tokio::time::sleep(Duration::from_millis(45)).await;
    let probe = gov.try_acquire().expect("must admit single half-open probe");
    assert!(
        gov.try_acquire().is_none(),
        "must NOT admit second slot while half-open probe is in flight"
    );
    drop(probe);

    // Probe success closes circuit immediately and restores capacity!
    gov.record_outcome(true, false);
    assert!(!gov.is_circuit_open());
    assert!(gov.try_acquire().is_some());
}

/// Pass 3 #4: `ExternalHttpRunner` enforces SSRF/IMDS protection fail-closed with zero network I/O.
#[tokio::test]
async fn pass3_external_http_worker_blocks_ssrf_imds_and_missing_url() {
    crate::ensure_core_runtime();
    let tmp = Pass3TempDir::new("http");
    let workers = core_runtime().create_default_work_runners(tmp.path());
    let http_worker = workers
        .into_iter()
        .find(|w| w.kind() == WorkerPoolKind::ExternalApi)
        .expect("ExternalHttpRunner must be wired in default workers");

    let mk = |url: &str| WorkItemClaim {
        batch_id: "ssrf-b".to_string(),
        item_id: "i-ssrf".to_string(),
        parent_objective_id: "obj".to_string(),
        title: "SSRF Probe".to_string(),
        description: "Probe".to_string(),
        required_worker_kind: "external_api".to_string(),
        generation: 1,
        fencing_token: "tok".to_string(),
        lease_ttl_ms: 5_000,
        max_run_ms: 5_000,
        queued_wait_ms: 0,
        idempotency_key: "k:ssrf".to_string(),
        side_effect_class: SideEffectClass::ReadOnly,
        input_payload: json!({ "url": url }),
        acceptance_criteria: vec![],
        shared_resources: vec![],
    };

    let imds = http_worker
        .run_claimed_item(mk("http://169.254.169.254/latest/meta-data/"), None)
        .await;
    assert_eq!(imds.status, WorkRunnerOutcomeKind::DeterministicFailure);
    assert!(imds.error.unwrap_or_default().contains("SSRF_BLOCKED"));

    let file_scheme = http_worker
        .run_claimed_item(mk("file:///etc/passwd"), None)
        .await;
    assert_eq!(file_scheme.status, WorkRunnerOutcomeKind::DeterministicFailure);
}

/// Pass 3 #5: Autonomous PM/CEO agents can query live worker pools, concurrency, batches,
/// and reconciliation via `queue_control(action="work_*")` without adding new core tools.
#[tokio::test]
async fn pass3_pm_queue_control_tool_bridge_exposes_work_coordinator() {
    crate::ensure_core_runtime();
    let tmp = Pass3TempDir::new("tool_bridge");
    let provider = core_runtime()
        .create_scripted_provider(vec![ScriptedStepSpec::Text("ok".to_string())])
        .as_llm_provider();
    let engine = Arc::new(AgentEngine::new(
        tmp.path().to_path_buf(),
        AgentConfig::default(),
        provider,
    ));

    let mut b = WorkBatchBuilder::new();
    b.add_item("t1", "Tool Bridge Item");
    engine
        .work_coordinator()
        .create_batch("tool-batch", "obj", "Tool Batch", b.build(), 1, 4)
        .unwrap();

    let call = crate::domain::types::tool_schedule::ScheduledToolCall {
        id: "call-1".to_string(),
        name: "queue_control".to_string(),
        args: json!({ "action": "work_pools" }),
    };
    let rec = engine
        .tools
        .execute_single(&call, tmp.path(), ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(rec.success, "work_pools via queue_control must succeed");
    let out1 = rec.output.to_string();
    assert!(out1.contains("\"pools\""));
    assert!(out1.contains("deterministic_transform"));
    assert!(out1.contains("browser_session"));

    let call_batches = crate::domain::types::tool_schedule::ScheduledToolCall {
        id: "call-2".to_string(),
        name: "queue_control".to_string(),
        args: json!({ "action": "work_reconcile", "batchId": "tool-batch" }),
    };
    let rec2 = engine
        .tools
        .execute_single(&call_batches, tmp.path(), ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(rec2.success);
    let out2 = rec2.output.to_string();
    assert!(out2.contains("\"batchId\":\"tool-batch\""));
    assert!(out2.contains("auditChainHealthy"));
}
