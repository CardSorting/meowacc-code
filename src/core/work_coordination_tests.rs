// [LAYER: CORE]
//! Adversarial & Architectural Verification Suite (Pass 1 + Zenith Pass 2) for the GEN-3
//! Parallel Work DAG Coordinator covering Reviews A, B, and C, plus Gradient2 congestion,
//! critical-path scheduling, lease heartbeats & expiry reclamation, tamper-evident audit chains,
//! abort-safe cancellation, 7-way verification, fluent builder, and hermetic LLM-bot workers.

use crate::core::adaptive_concurrency::AdaptiveConcurrencyGovernor;
use crate::core::bot_dispatcher::BotJobDispatcher;
use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::EquilibriumController;
use crate::core::work_coordination_bench::run_parallel_work_coordination_benchmark_suite;
use crate::core::agent_bot_runner::{AgentBotRunner, WorkBatchBuilder};
use crate::core::work_dag_coordinator::{WorkDagCoordinator, WorkItemSpec};
use crate::core::work_pipeline_dispatcher::{
    ConcurrencyStrategy, DeterministicWorkVerifier, WorkPipelineDispatcher,
    ProvenanceArtifactIntegrator,
};
use crate::domain::interfaces::work_coordination::{WorkFuture, IWorkRunner};
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::bot_types::BotJobPayload;
use crate::domain::types::work_dispatch_types::{
    WorkItemClaim, WorkRunnerOutcome, WorkRunnerOutcomeKind,
};
use crate::domain::types::work_item_types::{
    SideEffectClass, VerificationVerdict, WorkOutputArtifact, WorkItemState,
};
use crate::domain::types::runtime::{AgentConfig, CancellationToken};
use crate::domain::types::worker_pool_types::{
    WorkerPoolAvailability, WorkerPoolKind, WorkerPoolDescriptor,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::work_dag_math::compute_artifact_sha256_hex;
use serde_json::json;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

struct TestTempDir(PathBuf);
impl TestTempDir {
    fn new(prefix: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "heav3ns_work_test_{prefix}_{}_{}_{n}",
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
impl Drop for TestTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_spec(
    id: &str,
    deps: Vec<&str>,
    resources: Vec<&str>,
    side_effect: SideEffectClass,
) -> WorkItemSpec {
    WorkItemSpec {
        item_id: id.to_string(),
        title: format!("Item {id}"),
        description: format!("Run {id}"),
        dependencies: deps.into_iter().map(String::from).collect(),
        shared_resources: resources.into_iter().map(String::from).collect(),
        required_worker_kind: WorkerPoolKind::DeterministicTransform.as_str().to_string(),
        side_effect_class: side_effect,
        idempotency_key: Some(format!("k:{id}")),
        acceptance_criteria: vec!["sha256_verified".to_string()],
        input_payload: json!({ "content": format!("payload-{id}") }),
        max_attempts: 3,
        priority: 0,
        lease_ttl_ms: Some(15_000),
        max_run_ms: Some(30_000),
    }
}

fn completed_outcome(
    item_id: &str,
    artifact_key: &str,
    gen: u64,
    body: &str,
) -> WorkRunnerOutcome {
    let digest = compute_artifact_sha256_hex(body.as_bytes());
    WorkRunnerOutcome {
        worker_id: "runner-a".to_string(),
        status: WorkRunnerOutcomeKind::Completed,
        duration_ms: 5,
        output: Some(json!({ "result": body })),
        artifacts: vec![WorkOutputArtifact {
            artifact_key: artifact_key.to_string(),
            sha256_digest: digest,
            size_bytes: body.len() as u64,
            version: 1,
            item_id: item_id.to_string(),
            worker_id: "runner-a".to_string(),
            generation: gen,
            integrated: false,
            verified: false,
            produced_at_ms: now_ms(),
        }],
        error: None,
        throttled: false,
    }
}

/// Review A: DAG cycle detection, workload qualification sequential fallback, idempotency dedup,
/// and honest multi-session browser unavailability reporting.
#[test]
fn review_a_dag_qualification_dedup_and_honest_resource_discovery() {
    crate::ensure_core_runtime();
    let cp = WorkDagCoordinator::new(core_runtime().create_in_memory_work_ledger_store());

    let cyclic = vec![
        make_spec("a", vec!["b"], vec![], SideEffectClass::ReadOnly),
        make_spec("b", vec!["a"], vec![], SideEffectClass::ReadOnly),
    ];
    let err = cp
        .create_batch("cyc", "obj", "Cyclic", cyclic, 1, 4)
        .expect_err("Cycle must fail");
    assert!(err.contains("WORK_DAG_CYCLE_DETECTED"), "err={err}");

    let chain = vec![
        make_spec("s1", vec![], vec!["r1"], SideEffectClass::ReadOnly),
        make_spec("s2", vec!["s1"], vec!["r2"], SideEffectClass::ReadOnly),
        make_spec("s3", vec!["s2"], vec!["r3"], SideEffectClass::ReadOnly),
    ];
    let chain_plan = cp
        .create_batch("chain", "obj", "Chain", chain, 1, 6)
        .expect("chain plan");
    assert!(!chain_plan.qualification.decomposable);
    assert_eq!(chain_plan.qualification.recommended_concurrency, 1);
    assert!(chain_plan.qualification.sequential_fallback_reason.is_some());

    let dup_specs = vec![
        make_spec("u1", vec![], vec!["p1"], SideEffectClass::Idempotent),
        make_spec("u1", vec![], vec!["p1"], SideEffectClass::Idempotent),
        make_spec("u2", vec![], vec!["p2"], SideEffectClass::Idempotent),
    ];
    let dedup_batch = cp
        .create_batch("dedup", "obj", "Dedup", dup_specs, 1, 6)
        .expect("dedup batch");
    assert_eq!(dedup_batch.items.len(), 2);
    assert_eq!(dedup_batch.duplicate_submissions_prevented, 1);

    let tmp = TestTempDir::new("disc");
    let resources = core_runtime()
        .create_worker_pool_discovery(tmp.path(), 6)
        .discover_worker_pools();
    let browser = resources
        .iter()
        .find(|r| r.kind == WorkerPoolKind::BrowserSession)
        .expect("browser descriptor");
    assert_eq!(browser.availability, WorkerPoolAvailability::Unavailable);
    assert!(browser.unavailable_reason.is_some());
    assert_eq!(browser.max_concurrency, 0);
}

/// Review B1: Stale fencing rejection, worker cannot self-verify, verified output overwrite guard,
/// uncertain external completion reconciliation, and crash-restart persistence recovery.
#[test]
fn review_b_fencing_verified_overwrite_guard_uncertain_reconciliation_and_crash_resume() {
    crate::ensure_core_runtime();
    let tmp = TestTempDir::new("resil");
    let store = core_runtime().open_work_ledger_store(tmp.path(), None);
    let cp = WorkDagCoordinator::new(Arc::clone(&store));

    let specs = vec![
        make_spec("u1", vec![], vec!["res:1"], SideEffectClass::ReadOnly),
        make_spec("u2", vec![], vec!["res:2"], SideEffectClass::ReadOnly),
        make_spec("u3", vec![], vec!["res:3"], SideEffectClass::ExternalMutating),
    ];
    cp.create_batch("resil-plan", "obj-1", "Resilience", specs, 1, 4)
        .expect("create plan");

    let a1 = cp
        .claim_next_ready_item("resil-plan", "w1", &["deterministic_transform"])
        .expect("claim u1")
        .expect("u1");
    assert_eq!(a1.generation, 1);

    let forged = cp.submit_runner_outcome(
        "resil-plan",
        "u1",
        1,
        "forged-token",
        completed_outcome("u1", "art/shared", 1, "hello"),
    );
    assert!(forged.is_err() && forged.unwrap_err().contains("WORK_STALE_FENCING_COMMIT"));

    let st_after_worker = cp
        .submit_runner_outcome(
            "resil-plan",
            "u1",
            a1.generation,
            &a1.fencing_token,
            completed_outcome("u1", "art/shared", a1.generation, "verified-body"),
        )
        .expect("submit u1");
    assert_eq!(st_after_worker, WorkItemState::IntegrationPending);

    let verifier = DeterministicWorkVerifier::default();
    assert!(cp.verify_item("resil-plan", "u1", &verifier).is_err());

    cp.integrate_item("resil-plan", "u1", &ProvenanceArtifactIntegrator)
        .expect("integrate u1");
    let ver = cp.verify_item("resil-plan", "u1", &verifier).expect("verify u1");
    assert_eq!(ver.verdict, VerificationVerdict::CompleteCorrect);

    let a2 = cp
        .claim_next_ready_item("resil-plan", "w2", &["deterministic_transform"])
        .expect("claim u2")
        .expect("u2");
    let a3 = cp
        .claim_next_ready_item("resil-plan", "w3", &["deterministic_transform"])
        .expect("claim u3")
        .expect("u3");

    let store_after_crash = core_runtime().open_work_ledger_store(tmp.path(), None);
    let cp_resumed = WorkDagCoordinator::new(store_after_crash);
    let resumed = cp_resumed
        .resume_interrupted_batch("resil-plan")
        .expect("resume plan");
    assert_eq!(
        resumed.items.iter().find(|u| u.item_id == "u1").unwrap().state,
        WorkItemState::Verified
    );
    assert_eq!(
        resumed.items.iter().find(|u| u.item_id == "u2").unwrap().state,
        WorkItemState::Ready
    );
    assert_eq!(
        resumed.items.iter().find(|u| u.item_id == "u3").unwrap().state,
        WorkItemState::UncertainCompletion
    );

    // Late pre-crash worker commit rejected!
    assert!(cp_resumed
        .submit_runner_outcome(
            "resil-plan",
            "u2",
            a2.generation,
            &a2.fencing_token,
            completed_outcome("u2", "art/u2", a2.generation, "late"),
        )
        .is_err());

    let a2_g2 = cp_resumed
        .claim_next_ready_item("resil-plan", "w2-new", &["deterministic_transform"])
        .expect("reclaim u2")
        .expect("u2 g2");
    assert_eq!(a2_g2.generation, 2);
    cp_resumed
        .submit_runner_outcome(
            "resil-plan",
            "u2",
            a2_g2.generation,
            &a2_g2.fencing_token,
            completed_outcome("u2", "art/shared", a2_g2.generation, "clobber-attempt"),
        )
        .expect("submit u2");
    let overwrite_err = cp_resumed
        .integrate_item("resil-plan", "u2", &ProvenanceArtifactIntegrator)
        .expect_err("must block silent overwrite");
    assert!(overwrite_err.contains("WORK_VERIFIED_OUTPUT_OVERWRITE_BLOCKED"));

    let st_u3 = cp_resumed
        .reconcile_uncertain_item(
            "resil-plan",
            "u3",
            Some(completed_outcome("u3", "art/u3", a3.generation, "ext-ok")),
            false,
        )
        .expect("reconcile u3");
    assert_eq!(st_u3, WorkItemState::IntegrationPending);
    cp_resumed
        .integrate_item("resil-plan", "u3", &ProvenanceArtifactIntegrator)
        .expect("integrate u3");
    let ver3 = cp_resumed
        .verify_item("resil-plan", "u3", &verifier)
        .expect("verify u3");
    assert_eq!(ver3.verdict, VerificationVerdict::CompleteCorrect);
    assert!(cp_resumed.verify_audit_chain("resil-plan").unwrap().healthy);
}

/// Review B2: Selective remediation retries ONLY rejected units without restarting verified siblings.
#[tokio::test]
async fn review_b_selective_remediation_on_verification_rejection() {
    crate::ensure_core_runtime();
    struct FlakyLyingWorker {
        u1_calls: AtomicUsize,
        u2_calls: AtomicUsize,
    }
    impl IWorkRunner for FlakyLyingWorker {
        fn descriptor(&self) -> WorkerPoolDescriptor {
            WorkerPoolDescriptor {
                worker_id: "flaky".to_string(),
                kind: WorkerPoolKind::DeterministicTransform,
                availability: WorkerPoolAvailability::VerifiedOperational,
                unavailable_reason: None,
                capabilities: vec![],
                permissions: vec![],
                max_concurrency: 4,
                observed_p95_latency_ms: 1,
                failure_rate_pct: 0,
                throttle_events: 0,
            }
        }
        fn run_claimed_item<'a>(
            &'a self,
            assignment: WorkItemClaim,
            _cancel: Option<&'a CancellationToken>,
        ) -> WorkFuture<'a, WorkRunnerOutcome> {
            Box::pin(async move {
                if assignment.item_id == "u1" {
                    self.u1_calls.fetch_add(1, Ordering::SeqCst);
                    completed_outcome("u1", "art/u1", assignment.generation, "clean-u1")
                } else {
                    let n = self.u2_calls.fetch_add(1, Ordering::SeqCst) + 1;
                    let mut out =
                        completed_outcome("u2", "art/u2", assignment.generation, "clean-u2");
                    if n == 1 {
                        out.artifacts[0].sha256_digest = "not-a-valid-sha256".to_string();
                    }
                    out
                }
            })
        }
    }

    let worker = Arc::new(FlakyLyingWorker {
        u1_calls: AtomicUsize::new(0),
        u2_calls: AtomicUsize::new(0),
    });
    let cp = Arc::new(WorkDagCoordinator::new(
        core_runtime().create_in_memory_work_ledger_store(),
    ));
    cp.create_batch(
        "sel-rem",
        "obj",
        "Selective Remediation",
        vec![
            make_spec("u1", vec![], vec!["r1"], SideEffectClass::ReadOnly),
            make_spec("u2", vec![], vec!["r2"], SideEffectClass::ReadOnly),
        ],
        1,
        4,
    )
    .expect("plan");

    let pipeline = WorkPipelineDispatcher::new(
        Arc::clone(&cp),
        vec![worker.clone()],
        Arc::new(ProvenanceArtifactIntegrator),
        Arc::new(DeterministicWorkVerifier::default()),
        None,
    );
    let res = pipeline
        .dispatch_batch("sel-rem", ConcurrencyStrategy::Fixed(2), None)
        .await
        .expect("run");
    assert!(res.reconciliation.ready_for_closure);
    assert_eq!(worker.u1_calls.load(Ordering::SeqCst), 1);
    assert_eq!(worker.u2_calls.load(Ordering::SeqCst), 2);
}

/// Review C1: Non-HOL-blocking `BotJobDispatcher` wavefront claims independent ready job behind
/// a dependency-blocked head job on the SAME bot queue with zero attempt burn.
#[test]
fn review_c_bot_wavefront_eliminates_head_of_line_blocking() {
    crate::ensure_core_runtime();
    let tmp = TestTempDir::new("hol");
    let queue = core_runtime().create_in_memory_job_queue();
    let roster = core_runtime().open_bot_roster_store(tmp.path(), None);
    let journal = core_runtime().create_action_event_journal(tmp.path());
    let dispatcher = BotJobDispatcher::new(Arc::clone(&queue), roster, journal);

    let upstream = dispatcher
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "ops-watchdog".to_string(),
                title: "Upstream prerequisite".to_string(),
                prompt: "Wait".to_string(),
                ..Default::default()
            },
            1,
            0,
            2,
            None,
        )
        .expect("upstream");

    let blocked = dispatcher
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "Blocked head job".to_string(),
                prompt: "Needs upstream".to_string(),
                depends_on_job_ids: vec![upstream.id.clone()],
                owned_files: vec!["src/a.rs".to_string()],
                ..Default::default()
            },
            10,
            0,
            2,
            None,
        )
        .expect("blocked");

    let ready = dispatcher
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "Independent ready job behind head".to_string(),
                prompt: "Ready right now".to_string(),
                owned_files: vec!["src/b.rs".to_string()],
                ..Default::default()
            },
            5,
            0,
            2,
            None,
        )
        .expect("ready");

    let mut frozen = BTreeSet::new();
    frozen.insert("ops-watchdog".to_string());
    let claimed = dispatcher
        .claim_fair_headless_dag_aware("worker-1", 1, 30_000, &frozen)
        .expect("claim");
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].job.id, ready.id);
    assert_eq!(queue.get_job(&blocked.id).expect("blocked rec").attempts_made, 0);
}

/// Zenith Pass 2 #1: Critical-path-first scheduling starts deep chains before earlier leaf units,
/// and transient retries enforce exponential backoff (`not_before_ms`) to prevent retry storms.
#[test]
fn zenith_critical_path_first_scheduling_and_backoff_jitter() {
    crate::ensure_core_runtime();
    let cp = WorkDagCoordinator::new(core_runtime().create_in_memory_work_ledger_store());

    // Leaf is inserted FIRST; 3-step critical chain (c1 -> c2 -> c3) is inserted AFTER!
    let specs = vec![
        make_spec("leaf", vec![], vec!["r:leaf"], SideEffectClass::ReadOnly),
        make_spec("c1", vec![], vec!["r:c1"], SideEffectClass::ReadOnly),
        make_spec("c2", vec!["c1"], vec!["r:c2"], SideEffectClass::ReadOnly),
        make_spec("c3", vec!["c2"], vec!["r:c3"], SideEffectClass::ReadOnly),
    ];
    let batch = cp
        .create_batch("cp-order", "obj", "CP Order", specs, 1, 4)
        .expect("batch");
    let c1_rec = batch.items.iter().find(|u| u.item_id == "c1").unwrap();
    let leaf_rec = batch.items.iter().find(|u| u.item_id == "leaf").unwrap();
    assert_eq!(c1_rec.critical_depth, 2);
    assert_eq!(leaf_rec.critical_depth, 0);

    // First claimed item MUST be `c1` (critical_depth=2), NOT `leaf` (critical_depth=0)!
    let first = cp
        .claim_next_ready_item("cp-order", "w1", &["deterministic_transform"])
        .expect("claim")
        .expect("first");
    assert_eq!(first.item_id, "c1", "Critical-path root must schedule before leaf");

    // Transient throttled failure on `c1` must schedule exponential backoff (`not_before_ms > now`)!
    let st = cp
        .submit_runner_outcome(
            "cp-order",
            "c1",
            first.generation,
            &first.fencing_token,
            WorkRunnerOutcome {
                worker_id: "w1".to_string(),
                status: WorkRunnerOutcomeKind::TransientFailure,
                duration_ms: 10,
                output: None,
                artifacts: Vec::new(),
                error: Some("HTTP 429 Too Many Requests".to_string()),
                throttled: true,
            },
        )
        .expect("submit transient");
    assert_eq!(st, WorkItemState::Ready);
    let stages = cp.pending_stages_snapshot("cp-order").expect("stages");
    assert_eq!(stages.backoff_delayed_count, 1, "c1 must be backoff-delayed");
    assert!(stages.next_backoff_wake_ms.is_some());

    // Claiming right now skips backoff-delayed `c1` and claims `leaf` immediately!
    let second = cp
        .claim_next_ready_item("cp-order", "w2", &["deterministic_transform"])
        .expect("claim2")
        .expect("second");
    assert_eq!(second.item_id, "leaf");
}

/// Zenith Pass 2 #2: Heartbeats keep slow workers alive, expired leases reclaim stalled workers &
/// invalidate old fencing tokens, and tampering with the hash-chained audit log is detected!
#[test]
fn zenith_lease_heartbeat_vs_stalled_worker_expiry_and_audit_chain_tamper_detection() {
    crate::ensure_core_runtime();
    let store = core_runtime().create_in_memory_work_ledger_store();
    let cp = WorkDagCoordinator::new(Arc::clone(&store));

    let mut s1 = make_spec("slow-ok", vec![], vec!["r1"], SideEffectClass::ReadOnly);
    s1.lease_ttl_ms = Some(100);
    let mut s2 = make_spec("stalled-ext", vec![], vec!["r2"], SideEffectClass::ExternalMutating);
    s2.lease_ttl_ms = Some(100);
    cp.create_batch("lease-test", "obj", "Lease Test", vec![s1, s2], 1, 4)
        .expect("plan");

    let a1 = cp
        .claim_next_ready_item("lease-test", "w1", &["deterministic_transform"])
        .unwrap()
        .unwrap();
    let a2 = cp
        .claim_next_ready_item("lease-test", "w2", &["deterministic_transform"])
        .unwrap()
        .unwrap();

    // Heartbeat extends `slow-ok` far into the future while `stalled-ext` gets no heartbeat.
    assert!(cp
        .heartbeat_item(
            "lease-test",
            &a1.item_id,
            a1.generation,
            &a1.fencing_token,
            Some(60_000),
            Some("progressing_50pct")
        )
        .unwrap());

    // Sweep at `now + 500ms`: `slow-ok` MUST stay Running, `stalled-ext` MUST be reclaimed to UncertainCompletion!
    let reclaimed = cp
        .reclaim_expired_leases_at("lease-test", now_ms() + 500)
        .expect("reclaim");
    assert_eq!(reclaimed, vec![a2.item_id.clone()]);
    let p = cp.get_batch("lease-test").unwrap().unwrap();
    assert_eq!(
        p.items.iter().find(|u| u.item_id == a1.item_id).unwrap().state,
        WorkItemState::Running
    );
    assert_eq!(
        p.items.iter().find(|u| u.item_id == a2.item_id).unwrap().state,
        WorkItemState::UncertainCompletion
    );
    assert_eq!(p.lease_expired_reclaims, 1);

    // Dead runner's late commit on `stalled-ext` MUST be rejected by fencing!
    assert!(cp
        .submit_runner_outcome(
            "lease-test",
            &a2.item_id,
            a2.generation,
            &a2.fencing_token,
            completed_outcome(&a2.item_id, "art/z", a2.generation, "zombie"),
        )
        .is_err());

    // Tamper with 1 byte in stored audit chain -> verify_audit_chain MUST catch it fail-closed!
    assert!(cp.verify_audit_chain("lease-test").unwrap().healthy);
    let mut tampered = store.load_batch("lease-test").unwrap().unwrap();
    tampered.audit_events[0].detail.push_str("_TAMPERED");
    store.save_batch(&tampered).unwrap();
    let cp_tampered = WorkDagCoordinator::new(store);
    let check = cp_tampered.verify_audit_chain("lease-test").unwrap();
    assert!(!check.healthy, "Tampered audit chain MUST fail verification");
    assert!(!cp_tampered.reconcile_batch("lease-test").unwrap().ready_for_closure);
}

/// Zenith Pass 2 #3: Netflix Gradient2 latency-inflation proactive backoff + cooldown dwell +
/// per-worker-kind pool isolation inside `WorkPipelineDispatcher`.
#[test]
fn zenith_gradient2_latency_inflation_and_aimd_coupling() {
    let eq = Arc::new(EquilibriumController::default());
    let gov = AdaptiveConcurrencyGovernor::adaptive("grad2", 1, 4, 8, Some(Arc::clone(&eq)));

    // Establish clean baseline RTT (~20ms).
    for _ in 0..4 {
        gov.record_outcome_with_latency(true, false, Some(20));
    }
    assert_eq!(gov.current_limit(), 4);

    // Latency inflates to 60ms (> 1.8x baseline) with ZERO failures/429s -> Gradient2 proactively steps down!
    let s = gov.record_outcome_with_latency(true, false, Some(60));
    assert_eq!(s.current_limit, 3);
    assert_eq!(s.last_adjustment_reason, "gradient2_latency_inflation_backoff");

    // Downstream verification backlog spike -> step down 3 -> 2.
    gov.update_pipeline_backlogs(0, 8);
    let s2 = gov.record_outcome_with_latency(true, false, Some(20));
    assert_eq!(s2.current_limit, 2);
    assert_eq!(s2.last_adjustment_reason, "downstream_pipeline_backpressure");

    // Service throttle -> multiplicative backoff 2 -> 1.
    gov.update_pipeline_backlogs(0, 0);
    let s3 = gov.record_outcome_with_latency(false, true, Some(20));
    assert_eq!(s3.current_limit, 1);
    assert_eq!(s3.last_adjustment_reason, "service_throttling_backoff");
}

/// Zenith Pass 2 #4: Cancellation preserves verified units and routes active ExternalMutating
/// units to `UncertainCompletion` instead of blindly discarding them.
#[test]
fn zenith_cancel_batch_protects_verified_and_external_mutating_units() {
    crate::ensure_core_runtime();
    let cp = WorkDagCoordinator::new(core_runtime().create_in_memory_work_ledger_store());
    let specs = vec![
        make_spec("done-u", vec![], vec!["r1"], SideEffectClass::ReadOnly),
        make_spec("ext-running", vec![], vec!["r2"], SideEffectClass::ExternalMutating),
        make_spec("queued-u", vec!["ext-running"], vec!["r3"], SideEffectClass::ReadOnly),
    ];
    cp.create_batch("cancel-p", "obj", "Cancel", specs, 1, 4).unwrap();

    // Complete & verify done-u.
    let a1 = cp.claim_next_ready_item("cancel-p", "w1", &["deterministic_transform"]).unwrap().unwrap();
    // Claim ext-running (which has critical_depth=1, so it comes first!).
    let a2 = cp.claim_next_ready_item("cancel-p", "w2", &["deterministic_transform"]).unwrap().unwrap();
    let (done_a, ext_a) = if a1.item_id == "done-u" { (a1, a2) } else { (a2, a1) };
    assert_eq!(ext_a.item_id, "ext-running");

    cp.submit_runner_outcome(
        "cancel-p",
        &done_a.item_id,
        done_a.generation,
        &done_a.fencing_token,
        completed_outcome(&done_a.item_id, "art/done", done_a.generation, "ok"),
    )
    .unwrap();
    cp.integrate_item("cancel-p", &done_a.item_id, &ProvenanceArtifactIntegrator).unwrap();
    cp.verify_item("cancel-p", &done_a.item_id, &DeterministicWorkVerifier::default()).unwrap();

    // Cancel batch while ext-running is active and queued-u is Planned!
    let affected = cp.cancel_batch("cancel-p", "operator_abort").unwrap();
    assert_eq!(affected, 2);
    let batch = cp.get_batch("cancel-p").unwrap().unwrap();
    assert_eq!(batch.items.iter().find(|u| u.item_id == "done-u").unwrap().state, WorkItemState::Verified);
    assert_eq!(batch.items.iter().find(|u| u.item_id == "ext-running").unwrap().state, WorkItemState::UncertainCompletion);
    assert_eq!(batch.items.iter().find(|u| u.item_id == "queued-u").unwrap().state, WorkItemState::Cancelled);
}

/// Zenith Pass 2 #5: Fluent `WorkBatchBuilder` + 7-way `DeterministicWorkVerifier` +
/// real `DeterministicTransformRunner` end-to-end run!
#[tokio::test]
async fn zenith_fluent_builder_and_real_transform_worker_with_payload_hash_verification() {
    crate::ensure_core_runtime();
    let tmp = TestTempDir::new("builder");
    let mut b = WorkBatchBuilder::new();
    let u1 = b.add_item("norm-1", "Normalize Header");
    u1.input_payload = json!({
        "op": "uppercase",
        "content": "heav3ns micro",
        "verifyPayloadHash": true,
        "requiredOutputKeys": ["op", "sha256", "result"],
        "expectedSubstring": "HEAV3NS MICRO",
        "minArtifacts": 1
    });
    let u2 = b.add_item("unverifiable-1", "Needs External QA");
    u2.max_attempts = 1;
    u2.input_payload = json!({
        "op": "trim_lines",
        "content": "line1\n  line2  ",
        "requireExternalVerifier": true
    });

    let cp = Arc::new(WorkDagCoordinator::new(
        core_runtime().create_in_memory_work_ledger_store(),
    ));
    cp.create_batch("builder-e2e", "obj", "Builder E2E", b.build(), 1, 4)
        .unwrap();
    let runners = core_runtime().create_default_work_runners(tmp.path());
    let pipeline = WorkPipelineDispatcher::new(
        Arc::clone(&cp),
        runners,
        Arc::new(ProvenanceArtifactIntegrator),
        Arc::new(DeterministicWorkVerifier::default()),
        None,
    );
    let res = pipeline
        .dispatch_batch("builder-e2e", ConcurrencyStrategy::Fixed(2), None)
        .await
        .unwrap();
    let batch = cp.get_batch("builder-e2e").unwrap().unwrap();
    let r1 = batch.items.iter().find(|u| u.item_id == "norm-1").unwrap();
    let r2 = batch.items.iter().find(|u| u.item_id == "unverifiable-1").unwrap();
    assert_eq!(r1.state, WorkItemState::Verified);
    assert_eq!(r1.verification.as_ref().unwrap().verdict, VerificationVerdict::CompleteCorrect);
    assert_eq!(r2.state, WorkItemState::Failed);
    assert_eq!(r2.verification.as_ref().unwrap().verdict, VerificationVerdict::Unverifiable);
    assert!(!res.reconciliation.ready_for_closure, "Unverifiable unit must block closure");
}

/// Zenith Pass 2 #6: First-class `AgentBotRunner` executes an `llm_bot` work unit in a
/// hermetic ephemeral lane through `WorkPipelineDispatcher` end-to-end!
#[tokio::test]
async fn zenith_agent_bot_runner_hermetic_e2e() {
    crate::ensure_core_runtime();
    let tmp = TestTempDir::new("llm_worker");
    let provider = core_runtime()
        .create_scripted_provider(vec![ScriptedStepSpec::Text(
            "VERIFIED_LLM_SYNTHESIS: All invariants intact.".to_string(),
        )])
        .as_llm_provider();
    let engine = Arc::new(AgentEngine::new(
        tmp.path().to_path_buf(),
        AgentConfig::default(),
        provider,
    ));

    let mut b = WorkBatchBuilder::new();
    let u = b.add_item("llm-1", "Synthesize Architecture Summary");
    u.required_worker_kind = WorkerPoolKind::LlmBot.as_str().to_string();
    u.input_payload = json!({
        "botId": "code-architect",
        "prompt": "Summarize architecture invariants.",
        "expectedSubstring": "VERIFIED_LLM_SYNTHESIS",
        "minArtifacts": 1
    });

    let cp = engine.work_coordinator();
    cp.create_batch("llm-e2e", "obj-llm", "LLM Worker E2E", b.build(), 1, 4)
        .unwrap();
    let worker: Arc<dyn IWorkRunner> = Arc::new(AgentBotRunner::new(Arc::clone(&engine), 4));
    let pipeline = WorkPipelineDispatcher::new(
        Arc::clone(&cp),
        vec![worker],
        Arc::new(ProvenanceArtifactIntegrator),
        Arc::new(DeterministicWorkVerifier::default()),
        None,
    );
    let res = pipeline
        .dispatch_batch("llm-e2e", ConcurrencyStrategy::Fixed(2), None)
        .await
        .unwrap();
    assert!(res.reconciliation.ready_for_closure);
    assert_eq!(res.reconciliation.verified_count, 1);
    assert!(res.reconciliation.audit_chain_healthy);
}

/// Review C3: 3-trial comparative benchmark suite proves reproducible parallel speedup,
/// asymmetric critical-path speedup, and chaos fault recovery.
#[tokio::test]
async fn review_c_comparative_benchmark_suite_verifies_speedup_and_fault_recovery() {
    crate::ensure_core_runtime();
    let report = run_parallel_work_coordination_benchmark_suite(6)
        .await
        .expect("benchmark suite");
    assert_eq!(report.trials_per_strategy, 3);
    assert_eq!(report.strategies.len(), 4);
    for entry in &report.strategies {
        assert!(entry.ready_for_closure, "{} must reconcile clean", entry.strategy);
        assert!(entry.audit_chain_healthy, "{} audit chain must be healthy", entry.strategy);
        assert_eq!(entry.telemetry.verified_total as usize, report.total_items_per_run);
        assert_eq!(entry.telemetry.failures_total, 0);
    }
    assert!(report.strategies[2].speedup_vs_sequential > 1.5);
    assert!(report.strategies[3].speedup_vs_sequential > 1.3);
    assert!(report.asymmetric_critical_path_adaptive.ready_for_closure);
    assert!(report.asymmetric_critical_path_adaptive.speedup_vs_sequential > 1.2);
    assert!(report.fault_injection_resilience.ready_for_closure);
    assert!(report.fault_injection_resilience.audit_chain_healthy);
    assert!(report.fault_injection_resilience.telemetry.uncertain_recoveries_total >= 1);
    assert!(report.fault_injection_resilience.telemetry.retries_total >= 1);
}
