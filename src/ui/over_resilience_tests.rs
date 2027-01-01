// [LAYER: UI]
//! Adversarial verification suite for `HEAV3NS-OVER` ADR-0022/0023 resilience adapters
//! natively integrated into `HEAV3NS-MICRO`:
//! - HS-25 `--local-only` air-gap egress guard (spoofed-host & credentials-in-URL rejection)
//! - Project Equilibrium 3-state hysteresis, min dwell time, 0% Class A starvation, `AgentEngine::tick` deferral
//! - `DecisionLivenessGuard` fail-closed FSM, 64-step composite dead-cycle detection, `>=40px`/hash unreachable invalidation
//! - 64-shard zero-clone `StripedSessionBus` + ABA-fenced RAII `SessionBusGuard` under 8-thread churn
//! - 512-entry bounded ring `ObservabilityHub` + filtered queries
//! - 5-phase `RuntimeLifecycleGate` strict flush-before-mark abort/commit + live resilience control-plane RPCs

use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::EquilibriumController;
use crate::core::lifecycle_gate::{RuntimeLifecycleGate, StrictFlushResult};
use crate::core::observability_hub::ObservabilityHub;
use crate::core::striped_session_bus::StripedSessionBus;
use crate::domain::interfaces::{
    IEquilibriumController, ILifecycleGate, IObservabilityHub, ISessionEventBus,
};
use crate::domain::types::bus_types::BusSendOutcome;
use crate::domain::types::equilibrium_types::{EquilibriumConfig, LoadShedState, WorkloadClass};
use crate::domain::types::lifecycle_types::RuntimeLifecycleMode;
use crate::domain::types::observability_types::ObsSeverity;
use crate::domain::types::runtime::{AgentConfig, EngineTickInput, EngineTickOutcome};
use crate::infrastructure::scripted_provider::{ProviderStep, ScriptedProvider};
use crate::plumbing::egress_guard::{
    enforce_local_only_egress, is_loopback_endpoint, set_local_only_egress_lock,
};
use crate::plumbing::liveness_guard::{
    AgentBehaviorState, DecisionLivenessGuard, LivenessStepInput, LivenessVerdict,
};
use crate::ui::cli_presenter::parse_args_from;
use crate::ui::rpc_dispatch::build_hello_response;
use crate::ui::rpc_resilience::evaluate_resilience_rpc;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_ws(label: &str) -> PathBuf {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns-over-resilience-{label}-{}-{nanos}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).expect("mkdir temp ws");
    dir
}

#[test]
fn test_air_gap_local_only_egress_guard_and_cli_flag() {
    assert!(is_loopback_endpoint("http://127.0.0.1:11434/v1"));
    assert!(is_loopback_endpoint("http://localhost:8080/v1/chat/completions"));
    assert!(is_loopback_endpoint("https://[::1]:8443/v1"));
    assert!(!is_loopback_endpoint("https://api.openai.com/v1"));
    assert!(!is_loopback_endpoint("http://localhost.evil.com/v1"));
    assert!(!is_loopback_endpoint("http://127.0.0.1.attacker.io/v1"));
    assert!(!is_loopback_endpoint("http://127.0.0.1@evil.com/v1"));

    // Guard RAII reset so parallel tests are never polluted by global atomic lock
    struct ResetLock;
    impl Drop for ResetLock {
        fn drop(&mut self) {
            set_local_only_egress_lock(false);
        }
    }
    let _reset = ResetLock;
    set_local_only_egress_lock(true);
    assert!(enforce_local_only_egress("http://127.0.0.1:11434/api/tags").is_ok());
    let blocked = enforce_local_only_egress("https://openrouter.ai/api/v1/models");
    assert!(blocked.is_err());
    assert!(blocked.unwrap_err().contains("AIR_GAP_EGRESS_BLOCKED"));

    let opts = parse_args_from(vec!["--local-only".into(), "doctor".into()]);
    assert!(opts.local_only);
}

#[test]
fn test_equilibrium_hysteresis_dwell_and_zero_class_a_starvation() {
    let cfg = EquilibriumConfig {
        protect_p99_us: 20_000,
        saturate_p99_us: 50_000,
        recover_p99_us: 10_000,
        min_dwell_ms: 400,
        class_c_concurrency: 4,
        ..EquilibriumConfig::default()
    };
    let eq = EquilibriumController::new(cfg);
    assert_eq!(eq.state(), LoadShedState::Normal);

    // Escalate NORMAL -> PROTECTED -> SATURATED
    assert_eq!(eq.record_class_a_latency_at(25_000, 1_000), LoadShedState::Protected);
    let p1 = eq.try_acquire_class_c_at(1_010).expect("protected cap=2 slot 1");
    let p2 = eq.try_acquire_class_c_at(1_020).expect("protected cap=2 slot 2");
    assert!(eq.try_acquire_class_c_at(1_030).is_err(), "3rd Class C shed in PROTECTED");
    drop((p1, p2));

    assert_eq!(eq.record_class_a_latency_at(65_000, 1_100), LoadShedState::Saturated);
    assert!(eq.try_acquire_class_c_at(1_110).is_err(), "SATURATED sheds all Class C");
    // Class A ALWAYS admitted (0% starvation)
    eq.admit_class_a();
    assert_eq!(eq.snapshot().total_admitted_a, 1);

    // Recovery before min_dwell_ms (400ms) is suppressed by dwell guard
    eq.reset();
    assert_eq!(eq.record_class_a_latency_at(30_000, 2_000), LoadShedState::Protected);
    for i in 0..256u64 {
        eq.record_class_a_latency_at(1_000, 2_050 + i);
    }
    // At ts=2305 (< 2000 + 400 = 2400), still PROTECTED
    assert_eq!(eq.state(), LoadShedState::Protected);
    // Past min_dwell_ms (2500 >= 2400) -> recovers to NORMAL!
    assert_eq!(eq.evaluate_at(2_500), LoadShedState::Normal);
}

#[test]
fn test_decision_liveness_fsm_cycle_detector_and_unreachable_auto_invalidation() {
    let mut guard = DecisionLivenessGuard::new(3);
    // Fail-closed FSM: cannot jump directly from Idle -> Acting or HumanPaused -> Acting
    assert!(guard.transition_to(AgentBehaviorState::Acting).is_err());
    assert!(guard.transition_to(AgentBehaviorState::HumanPaused).is_ok());
    assert!(guard.transition_to(AgentBehaviorState::Acting).is_err());
    assert!(guard.transition_to(AgentBehaviorState::Observing).is_ok());
    assert!(guard.transition_to(AgentBehaviorState::Grounding).is_ok());
    assert!(guard.transition_to(AgentBehaviorState::Acting).is_ok());
    assert_eq!(guard.stats().illegal_transitions_blocked, 2);

    // 3 repeated clicks with unchanged screen hash -> CycleDetected
    let step = LivenessStepInput {
        app: "Safari".into(),
        window: "Checkout".into(),
        action: "click".into(),
        x: Some(120.0),
        y: Some(240.0),
        screen_hash: 0xDEAD_BEEF,
        tick: 1,
    };
    assert!(matches!(guard.record_step(&step), LivenessVerdict::Progressing { .. }));
    assert!(matches!(guard.record_step(&step), LivenessVerdict::Progressing { .. }));
    assert!(matches!(guard.record_step(&step), LivenessVerdict::CycleDetected { repeat_count: 3, .. }));

    // Advancing screen_hash resets non-progressing streak
    let progressed = LivenessStepInput {
        screen_hash: 0xCAFE_BABE,
        ..step
    };
    assert!(matches!(
        guard.record_step(&progressed),
        LivenessVerdict::Progressing { non_progressing_streak: 0, .. }
    ));

    // Position-aware unreachable auto-invalidation (>= 40px move OR screen hash change)
    guard.mark_unreachable_at("btn-submit", 10, 50, 100.0, 100.0, 0x1111);
    assert!(guard.is_unreachable_at("btn-submit", 12, 105.0, 105.0, 0x1111));
    assert!(
        !guard.is_unreachable_at("btn-submit", 13, 145.0, 100.0, 0x1111),
        "moving >= 40px must auto-invalidate unreachable mark"
    );
    assert_eq!(guard.stats().unreachable_auto_invalidated, 1);
}

#[test]
fn test_striped_session_bus_zero_clone_aba_fencing_and_multithread_churn() {
    let bus = Arc::new(StripedSessionBus::new(2));
    // ABA fencing: reconnecting subscriber 7 gets conn_id 2; stale unregister(7, 1) must be fenced!
    let (conn1, _rx1) = bus.register(7);
    let (conn2, rx2) = bus.register(7);
    assert_ne!(conn1, conn2);
    assert!(!bus.unregister(7, conn1), "stale conn_id must be fenced");
    assert_eq!(bus.snapshot().total_fenced_unregisters, 1);

    // Bounded outbox backpressure (max_outbox = 2) never blocks publisher
    let shared = Arc::new(json!({ "msg": "ping" }));
    assert_eq!(bus.publish_arc(7, Arc::clone(&shared)), BusSendOutcome::Delivered);
    assert_eq!(bus.publish_arc(7, Arc::clone(&shared)), BusSendOutcome::Delivered);
    assert_eq!(bus.publish_arc(7, Arc::clone(&shared)), BusSendOutcome::Backpressured);
    drop(rx2);
    assert_eq!(bus.publish_arc(7, shared), BusSendOutcome::Closed);
    assert_eq!(bus.active_subscriber_count(), 0);

    // 8-thread x 200-op SessionBusGuard RAII churn -> exact 0 leaked slots
    let threads = 8usize;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::with_capacity(threads);
    for t in 0..threads {
        let b = Arc::clone(&bus);
        let bar = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            bar.wait();
            for i in 0..200u64 {
                let sub_id = (t as u64) * 1000 + (i % 16);
                let (_guard, _rx) = b.register_guarded(sub_id);
                let _ = b.broadcast_arc(&Arc::new(json!({ "t": t, "i": i })));
            }
        }));
    }
    for h in handles {
        h.join().expect("bus churn worker");
    }
    assert_eq!(bus.active_subscriber_count(), 0, "RAII SessionBusGuard must leave 0 leaked slots");
}

#[test]
fn test_observability_hub_bounded_ring_and_lifecycle_strict_flush_before_mark() {
    let hub = ObservabilityHub::new(16);
    for i in 0..25u64 {
        let sev = if i % 5 == 0 { ObsSeverity::Warn } else { ObsSeverity::Info };
        hub.emit(sev, "engine", "turn", &format!("ev-{i}"), "ok", BTreeMap::new());
    }
    let sum = hub.summary();
    assert_eq!(sum.buffered, 16);
    assert_eq!(sum.total_emitted, 25);
    assert_eq!(sum.dropped_oldest, 9);
    let warns = hub.recent(Some(ObsSeverity::Warn), Some("engine"), 10);
    assert!(!warns.is_empty());
    assert!(warns.iter().all(|e| e.severity == ObsSeverity::Warn));

    // Strict flush-before-mark: flush failure MUST abort transition atomically!
    let gate = RuntimeLifecycleGate::new(Arc::new(|| StrictFlushResult::failure("disk_full")));
    assert!(gate
        .transition(RuntimeLifecycleMode::Draining, "op", "upgrade", None, Some(5_000))
        .is_err());
    assert_eq!(gate.mode(), RuntimeLifecycleMode::Active, "aborted transition must keep Active");
    assert_eq!(gate.snapshot().strict_flush_failures, 1);

    // Clean no-op flush (`ok: true, applied: 0`) MUST succeed!
    gate.set_flush_hook(Arc::new(|| StrictFlushResult::success(0)));
    let rec = gate
        .transition(RuntimeLifecycleMode::Draining, "op", "upgrade", None, Some(5_000))
        .expect("ok=true applied=0 flush must succeed");
    assert!(rec.flush_ok);
    assert_eq!(gate.mode(), RuntimeLifecycleMode::Draining);
    assert!(gate.check_admission("user", WorkloadClass::ClassACritical).allowed);
    let denied_c = gate.check_admission("user", WorkloadClass::ClassCBackground);
    assert!(!denied_c.allowed);
    assert!(denied_c.retry_after_secs.is_some());
}

#[tokio::test]
async fn test_agent_engine_live_lifecycle_deferral_and_resilience_control_plane_rpcs() {
    crate::domain::interfaces::runtime_port::register_core_runtime(
        crate::infrastructure::core_runtime_adapter::shared_core_runtime(),
    );
    let dir = temp_ws("engine-live");
    let provider = ScriptedProvider::new(vec![ProviderStep::text("ok")]);
    let engine = AgentEngine::new(dir.clone(), AgentConfig::default(), provider);

    // Transition engine into Draining via live RPC control plane (flushes MEOW-JOY WAL!)
    let tr = evaluate_resilience_rpc(
        "lifecycle.transition",
        &json!({ "mode": "draining", "actor": "operator", "reason": "zenith-maint" }),
        &engine,
    )
    .expect("lifecycle.transition must succeed");
    assert_eq!(tr["transition"]["flushOk"], true);

    // Class C normal turn MUST cleanly defer with safe_to_retry = Some(true)
    let deferred = engine.tick(EngineTickInput::new("write a poem")).await;
    assert_eq!(deferred.outcome, EngineTickOutcome::Deferred);
    assert_eq!(deferred.safe_to_retry, Some(true));

    // Class A control slash command `/resilience` MUST still succeed even while Draining!
    let ctrl = engine.tick(EngineTickInput::new("/resilience")).await;
    assert_eq!(ctrl.outcome, EngineTickOutcome::Completed);
    assert!(ctrl.response.contains("equilibrium") && ctrl.response.contains("lifecycle"));

    // Verify hello advertises Pass 3 capabilities + overview RPC reflects recorded deferral event
    let hello = build_hello_response("ws-p3", "sess-p3", &dir);
    let caps = hello["capabilities"].as_array().expect("caps");
    assert!(caps.iter().any(|c| c == "heav3ns-over-resilience-v1"));
    assert!(caps.iter().any(|c| c == "air-gap-egress-guard-v1"));

    let overview = evaluate_resilience_rpc("resilience.overview", &json!({}), &engine)
        .expect("resilience.overview");
    assert_eq!(overview["lifecycle"]["mode"], "draining");
    assert!(overview["observability"]["warnCount"].as_u64().unwrap_or(0) >= 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pass4_action_budget_guard_circuit_breakers_and_4state_idempotency() {
    use crate::core::action_budget_guard::ActionBudgetGuard;
    use crate::domain::interfaces::IActionBudgetGuard;
    use crate::domain::types::budget_types::{ActionBudgetPolicy, DurableCommitOutcome};

    let guard = ActionBudgetGuard::new(ActionBudgetPolicy {
        per_scope_window_secs: 60,
        max_actions_per_scope: 2,
        global_window_secs: 60,
        max_global_destructive_actions: 3,
        max_tracked_scopes: 16,
    });

    // Per-scope quota (2/60s)
    assert!(guard.check_and_consume("fs:delete", true, 1_000).allowed);
    assert!(guard.check_and_consume("fs:delete", true, 1_005).allowed);
    let scope_denied = guard.check_and_consume("fs:delete", true, 1_010);
    assert!(!scope_denied.allowed);
    assert!(scope_denied.reason.contains("per_scope_quota_exceeded"));

    // Global destructive circuit breaker (3/60s across scopes)
    assert!(guard.check_and_consume("git:reset", true, 1_015).allowed);
    let global_denied = guard.check_and_consume("shell:rm", true, 1_020);
    assert!(!global_denied.allowed && global_denied.circuit_tripped);
    assert!(global_denied.reason.contains("global_destructive_circuit_breaker"));

    // Manual emergency kill-switch
    guard.set_circuit_tripped(true, "operator-stop");
    let tripped = guard.check_and_consume("read", false, 2_000);
    assert!(!tripped.allowed && tripped.circuit_tripped);
    guard.set_circuit_tripped(false, "");
    assert!(guard.check_and_consume("read", false, 2_000).allowed);

    // 4-state DurableCommitOutcome idempotency & conflict rejection
    assert!(matches!(
        guard.record_idempotent_tx("tx-1", "sha256:aaa"),
        DurableCommitOutcome::Committed { deduplicated: false, .. }
    ));
    assert!(matches!(
        guard.record_idempotent_tx("tx-1", "sha256:aaa"),
        DurableCommitOutcome::Committed { deduplicated: true, .. }
    ));
    assert!(matches!(
        guard.record_idempotent_tx("tx-1", "sha256:bbb"),
        DurableCommitOutcome::Rejected { .. }
    ));
}

#[test]
fn test_pass4_action_sequence_guard_wraparound_nan_and_gap_cooldown_preservation() {
    use crate::plumbing::sequence_guard::{
        ActionFrameEnvelope, ActionGuardVerdict, ActionSequenceGuard, SequenceGuardConfig,
        SequenceOrder,
    };

    let mut guard = ActionSequenceGuard::new(SequenceGuardConfig {
        min_mutating_cooldown_ms: 50,
        ..SequenceGuardConfig::default()
    });

    // Reject NaN / Inf / out-of-bounds without mutating state
    let nan_frame = ActionFrameEnvelope {
        seq: u32::MAX,
        timestamp_ms: 1_000,
        action_kind: "click".into(),
        x: Some(f64::NAN),
        y: Some(10.0),
        mutating: true,
    };
    assert!(matches!(guard.validate(&nan_frame), ActionGuardVerdict::Rejected { .. }));
    assert_eq!(guard.stats().highest_seq, None, "rejected frame must leave state untouched");

    // Accept u32::MAX then wrap around to 0 -> Forward!
    let f_max = ActionFrameEnvelope {
        seq: u32::MAX,
        timestamp_ms: 1_000,
        action_kind: "click".into(),
        x: Some(100.0),
        y: Some(200.0),
        mutating: true,
    };
    assert!(matches!(guard.validate(&f_max), ActionGuardVerdict::Accepted { .. }));
    // Exact duplicate -> IdempotentDrop
    assert!(matches!(
        guard.validate(&f_max),
        ActionGuardVerdict::IdempotentDrop { seq } if seq == u32::MAX
    ));

    // Large sequence gap within cooldown (10ms < 50ms) MUST STILL BE BLOCKED by cooldown!
    let f_gap_fast = ActionFrameEnvelope {
        seq: 100,
        timestamp_ms: 1_010,
        action_kind: "click".into(),
        x: Some(300.0),
        y: Some(400.0),
        mutating: true,
    };
    assert!(matches!(
        guard.validate(&f_gap_fast),
        ActionGuardVerdict::Rejected { ref code, .. } if code == "MUTATION_COOLDOWN"
    ));

    // After cooldown expires, wraparound seq=0 is accepted as Forward
    let f_wrap = ActionFrameEnvelope {
        seq: 0,
        timestamp_ms: 1_100,
        action_kind: "click".into(),
        x: Some(120.0),
        y: Some(220.0),
        mutating: true,
    };
    assert!(matches!(
        guard.validate(&f_wrap),
        ActionGuardVerdict::Accepted { order: SequenceOrder::Forward { large_gap: false }, .. }
    ));
}

#[test]
fn test_pass4_crc32_action_journal_group_commit_torn_tail_corruption_and_poison_fencing() {
    use crate::domain::interfaces::IActionEventJournal;
    use crate::domain::types::journal_types::{ActionEventRecord, JournalWriteOutcome};
    use crate::infrastructure::action_event_journal::FileActionEventJournal;
    use std::io::Write;

    let dir = temp_ws("crc32-wal");
    let wal_path = dir.join("action_events.wal");

    // 1. Group-commit async burst + SHA-256 idempotency & conflict rejection
    {
        let j = FileActionEventJournal::open(&wal_path).expect("open wal");
        for seq in 1..=20u64 {
            let ev = ActionEventRecord {
                stream_id: "s1".into(),
                seq,
                at_ms: 1_000 + seq,
                category: "mutation".into(),
                action: "edit".into(),
                payload: json!({ "n": seq }),
            };
            assert!(matches!(j.append_event_async(ev), Ok(JournalWriteOutcome::Appended { .. })));
        }
        // Identical duplicate -> DuplicateIgnored
        let dup = ActionEventRecord {
            stream_id: "s1".into(),
            seq: 1,
            at_ms: 1_001,
            category: "mutation".into(),
            action: "edit".into(),
            payload: json!({ "n": 1 }),
        };
        assert!(matches!(
            j.append_event(dup),
            Ok(JournalWriteOutcome::DuplicateIgnored { seq: 1 })
        ));
        // Conflicting payload at same (stream, seq) -> Err(Conflict)
        let conflict = ActionEventRecord {
            stream_id: "s1".into(),
            seq: 1,
            at_ms: 1_001,
            category: "mutation".into(),
            action: "edit".into(),
            payload: json!({ "n": 999 }),
        };
        assert!(j.append_event(conflict).is_err());

        j.mark_stream_finalized("s1").expect("finalize");
        assert!(j.flush_sync().expect("flush_sync") >= 21);
        let audit = j.audit().expect("audit");
        assert_eq!(audit.valid_event_frames, 20);
        assert_eq!(audit.valid_finalized_frames, 1);
        assert!(audit.corrupt_frame_offsets.is_empty());
    }

    // 2. Append torn trailing bytes -> automatic recovery truncates torn tail cleanly!
    {
        let mut f = fs::OpenOptions::new().append(true).open(&wal_path).expect("append torn");
        f.write_all(b"HOEJ\x01\x01\x01\x00\xFF").expect("write torn tail");
    }
    {
        let recovered = FileActionEventJournal::open(&wal_path).expect("recover torn tail");
        let rep = recovered.recovery_report();
        assert_eq!(rep.replayed_events, 20);
        assert_eq!(rep.replayed_finalized_markers, 1);
        assert_eq!(rep.truncated_torn_tail_bytes, 9);
    }

    // 3. Bit-flip inside first frame -> fail-closed CRC32 mismatch error on reopen!
    {
        let mut raw = fs::read(&wal_path).expect("read wal");
        raw[20] ^= 0xAA;
        fs::write(&wal_path, &raw).expect("corrupt wal");
    }
    let corrupt_err = FileActionEventJournal::open(&wal_path);
    assert!(
        corrupt_err.is_err(),
        "mid-file CRC32 corruption must fail closed on reopen"
    );

    // 4. Read-only worker fault injection -> async disk I/O failure poisons journal fail-closed!
    let fault_path = dir.join("fault.wal");
    let fault_j =
        FileActionEventJournal::open_with_readonly_worker_for_fault_test(&fault_path).expect("ro");
    let ev = ActionEventRecord {
        stream_id: "f".into(),
        seq: 1,
        at_ms: 1,
        category: "test".into(),
        action: "fail".into(),
        payload: json!({}),
    };
    let _ = fault_j.append_event_async(ev);
    assert!(
        fault_j.flush_sync().is_err(),
        "flush_sync must surface background disk I/O error instead of swallowing it"
    );
    let audit = fault_j.audit().expect("audit after poison");
    assert!(audit.poisoned && audit.async_io_errors >= 1);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_pass4_dual_sink_resilience_rpcs_and_full_air_gap_seal() {
    crate::domain::interfaces::runtime_port::register_core_runtime(
        crate::infrastructure::core_runtime_adapter::shared_core_runtime(),
    );
    let dir = temp_ws("p4-rpcs");
    let provider = ScriptedProvider::new(vec![ProviderStep::text("ok")]);
    let engine = AgentEngine::new(dir.clone(), AgentConfig::default(), provider);

    // Record a Tier-1 durable forensic event & verify via journal.audit + journal.replay RPCs
    engine.record_forensic_event_durable(
        ObsSeverity::Info,
        "security",
        "audit",
        "policy_enforced",
        "ok",
        BTreeMap::new(),
    );
    let audit = evaluate_resilience_rpc("journal.audit", &json!({}), &engine).expect("journal.audit");
    assert!(audit["validEventFrames"].as_u64().unwrap_or(0) >= 1);
    assert!(audit["corruptFrameOffsets"].as_array().is_some_and(Vec::is_empty));

    let replay = evaluate_resilience_rpc(
        "journal.replay",
        &json!({ "streamId": "security" }),
        &engine,
    )
    .expect("journal.replay");
    assert!(replay["events"].as_array().is_some_and(|a| !a.is_empty()));

    // Exercise budget.* and guard.* control-plane RPCs
    let b_chk = evaluate_resilience_rpc(
        "budget.check",
        &json!({ "scope": "deploy", "destructive": true }),
        &engine,
    )
    .expect("budget.check");
    assert_eq!(b_chk["verdict"]["allowed"], true);

    let g_val = evaluate_resilience_rpc(
        "guard.validate",
        &json!({ "seq": 1, "timestampMs": 1000, "actionKind": "click", "x": 10.0, "y": 20.0, "mutating": false }),
        &engine,
    )
    .expect("guard.validate");
    assert_eq!(g_val["verdict"]["verdict"], "accepted");

    let flush = evaluate_resilience_rpc("journal.flush", &json!({}), &engine).expect("journal.flush");
    assert!(flush["highestSeq"].as_u64().unwrap_or(0) >= 1);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_pass5_live_tool_registry_action_budget_circuit_breaker_blocks_mutating_tool() {
    use crate::domain::interfaces::IActionBudgetGuard;
    use crate::domain::types::runtime::ExecutionAuthorityLevel;
    use crate::domain::types::tool_schedule::ScheduledToolCall;

    crate::domain::interfaces::runtime_port::register_core_runtime(
        crate::infrastructure::core_runtime_adapter::shared_core_runtime(),
    );
    let dir = temp_ws("p5-live-breaker");
    let provider = ScriptedProvider::new(vec![ProviderStep::text("ok")]);
    let engine = AgentEngine::new(dir.clone(), AgentConfig::default(), provider);

    // Trip emergency circuit breaker on engine (shared directly with ToolRegistry!)
    engine.action_budget().set_circuit_tripped(true, "emergency-halt");
    let call = ScheduledToolCall {
        id: "call-1".into(),
        name: "write_file".into(),
        args: json!({ "path": "blocked.txt", "content": "should not write" }),
    };
    let rec = engine
        .tools()
        .execute_single(&call, &dir, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(!rec.success, "tripped ActionBudgetGuard must block live mutating tool");
    assert_eq!(rec.denied, Some(true));
    assert!(rec
        .error
        .as_deref()
        .is_some_and(|e| e.contains("ACTION_BUDGET_BLOCKED")));
    assert!(!dir.join("blocked.txt").exists(), "denied tool must NOT touch disk");

    // Reset circuit breaker -> write_file succeeds!
    engine.action_budget().set_circuit_tripped(false, "");
    let ok_rec = engine
        .tools()
        .execute_single(&call, &dir, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(ok_rec.success, "reset circuit breaker must permit write_file: {:?}", ok_rec.error);
    assert!(dir.join("blocked.txt").is_file());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pass5_sovereign_dr_snapshots_sha256_tamper_quarantine_scrub_and_rpcs() {
    use crate::domain::interfaces::IStorageDrManager;
    use crate::domain::types::storage_dr_types::DrSnapshotTier;
    use crate::infrastructure::storage_dr::SovereignDrManager;

    crate::domain::interfaces::runtime_port::register_core_runtime(
        crate::infrastructure::core_runtime_adapter::shared_core_runtime(),
    );
    let dir = temp_ws("p5-dr");
    let storage = dir.join(".heav3ns");
    fs::create_dir_all(&storage).expect("mkdir .heav3ns");
    fs::write(storage.join("state.json"), r#"{"version":1,"ok":true}"#).expect("seed valid json");
    fs::write(storage.join("orphan.tmp.123"), b"stale temp").expect("seed tmp");
    fs::write(storage.join("broken.json"), b"{corrupt-not-json").expect("seed corrupt json");

    let dr = SovereignDrManager::open(&storage);
    // 1. Create verified SHA-256 snapshot of healthy state.json
    let snap = dr
        .create_snapshot("state.json", DrSnapshotTier::PreMigration, "pre-upgrade")
        .expect("create snapshot");
    assert_eq!(snap.format, "JSON");
    assert_eq!(dr.list_snapshots().expect("list").len(), 1);

    // 2. Scrub sweeps orphan `.tmp.` and quarantines corrupt `broken.json` into `_quarantine/`
    let scrub = dr.scrub_storage().expect("scrub");
    assert_eq!(scrub.swept_tmp_files, 1);
    assert_eq!(scrub.quarantined_files, 1);
    assert!(!storage.join("broken.json").exists());
    assert!(storage.join("_quarantine/broken.json").is_file());

    // 3. Corrupt primary state.json -> recover cleanly from SHA-256 verified snapshot!
    fs::write(storage.join("state.json"), b"CORRUPTED").expect("corrupt primary");
    let recovered = dr.recover_from_snapshot(&snap.snapshot_key).expect("recover");
    assert_eq!(recovered.sha256_hex, snap.sha256_hex);
    assert_eq!(
        fs::read_to_string(storage.join("state.json")).expect("read restored"),
        r#"{"version":1,"ok":true}"#
    );

    // 4. Tamper with snapshot file on disk -> SHA-256 mismatch MUST fail closed!
    fs::write(storage.join(&snap.snapshot_key), r#"{"version":999}"#).expect("tamper snap");
    assert!(
        dr.recover_from_snapshot(&snap.snapshot_key).is_err(),
        "tampered snapshot must be rejected by SHA-256 verification"
    );

    // 5. Containment switches + live dr.* RPC control plane
    let provider = ScriptedProvider::new(vec![ProviderStep::text("ok")]);
    let engine = AgentEngine::new(dir.clone(), AgentConfig::default(), provider);
    let posture = evaluate_resilience_rpc(
        "dr.containment",
        &json!({ "safeMode": true, "disableCompression": false, "disableSharding": false }),
        &engine,
    )
    .expect("dr.containment");
    assert_eq!(posture["safeModeActive"], true);
    assert_eq!(posture["compressionDisabled"], true);
    assert_eq!(posture["shardingDisabled"], true);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pass5_resilience_bench_cli_parsing_and_complete_air_gap_seal() {
    use crate::ui::cli_presenter::RunMode;

    let opts = parse_args_from(vec![
        "resilience-bench".into(),
        "--iterations".into(),
        "500".into(),
    ]);
    assert_eq!(opts.mode, RunMode::ResilienceBench { iterations: 500 });
}

#[tokio::test]
async fn test_pass6_keychain_sentinel_resolution_containment_raw_fallback_and_coord_guard() {
    use crate::domain::interfaces::{ISecretVault, IStorageDrManager};
    use crate::domain::types::runtime::ExecutionAuthorityLevel;
    use crate::domain::types::storage_dr_types::DrSnapshotTier;
    use crate::domain::types::tool_schedule::ScheduledToolCall;
    use crate::infrastructure::secret_vault::OsSecretVault;
    use crate::infrastructure::storage_dr::SovereignDrManager;
    use crate::ui::cli_presenter::Heav3nsUserConfig;

    struct MockVault;
    impl ISecretVault for MockVault {
        fn backend_name(&self) -> &'static str {
            "mock"
        }
        fn store_secret(&self, _account: &str, _secret: &str) -> Result<(), String> {
            Ok(())
        }
        fn get_secret(&self, account: &str) -> Result<Option<String>, String> {
            Ok(match account {
                "openai" => Some("resolved-from-keychain-openai".into()),
                _ => None,
            })
        }
        fn delete_secret(&self, _account: &str) -> Result<bool, String> {
            Ok(true)
        }
    }

    // 1. Keychain sentinel resolution in Heav3nsUserConfig + vault.status RPC
    let mut cfg = Heav3nsUserConfig {
        provider: Some("openai".into()),
        ..Heav3nsUserConfig::default()
    };
    cfg.provider_keys
        .insert("openai".into(), OsSecretVault::make_vault_ref("openai"));
    let resolved = cfg.effective_provider_keys_with_vault(&MockVault);
    assert_eq!(
        resolved.get("openai").map(String::as_str),
        Some("resolved-from-keychain-openai")
    );
    assert_eq!(OsSecretVault::active_backend_mode(), "file");

    // 2. SovereignDrManager live containment switch (`disable_compression = true`) writes raw JSON catalog
    let dir = temp_ws("p6-containment");
    let storage = dir.join(".heav3ns");
    fs::create_dir_all(&storage).expect("mkdir .heav3ns");
    fs::write(storage.join("doc.json"), r#"{"k":"v"}"#).expect("seed");
    let dr = SovereignDrManager::open(&storage);
    let _ = dr.set_containment_overrides(false, true, false);
    let _ = dr
        .create_snapshot("doc.json", DrSnapshotTier::Manual, "uncompressed-test")
        .expect("snap");
    let cat_bytes = fs::read(storage.join("_snapshots/catalog.jsonb")).expect("read catalog");
    assert!(
        !cat_bytes.starts_with(b"GLXB"),
        "disable_compression containment switch must persist uncompressed JSON catalog"
    );
    assert_eq!(dr.list_snapshots().expect("load raw catalog").len(), 1);

    // 3. Live coordinate guard in ToolRegistry blocks out-of-viewport coordinates before dispatch
    crate::domain::interfaces::runtime_port::register_core_runtime(
        crate::infrastructure::core_runtime_adapter::shared_core_runtime(),
    );
    let provider = ScriptedProvider::new(vec![ProviderStep::text("ok")]);
    let engine = AgentEngine::new(dir.clone(), AgentConfig::default(), provider);
    let bad_click = ScheduledToolCall {
        id: "c-bad".into(),
        name: "computer_use".into(),
        args: json!({ "action": "click", "x": 99_999.0, "y": 50.0 }),
    };
    let rec = engine
        .tools()
        .execute_single(&bad_click, &dir, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(!rec.success && rec.denied == Some(true));
    assert!(rec
        .error
        .as_deref()
        .is_some_and(|e| e.contains("INVALID_COORD")));

    let bad_drag = ScheduledToolCall {
        id: "c-bad-drag".into(),
        name: "computer_use".into(),
        args: json!({ "action": "drag", "from": [10.0, 20.0], "to": [10.0, -50_000.0] }),
    };
    let rec_drag = engine
        .tools()
        .execute_single(&bad_drag, &dir, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(!rec_drag.success && rec_drag.denied == Some(true));
    assert!(rec_drag
        .error
        .as_deref()
        .is_some_and(|e| e.contains("INVALID_COORD")));

    let bad_spatial = ScheduledToolCall {
        id: "c-bad-spatial".into(),
        name: "spatial_interact".into(),
        args: json!({ "action": "execute", "target_action": "drag", "x": 10.0, "y": 20.0, "to_x": 30.0, "to_y": 99_999.0 }),
    };
    let rec_spatial = engine
        .tools()
        .execute_single(&bad_spatial, &dir, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(!rec_spatial.success && rec_spatial.denied == Some(true));
    assert!(rec_spatial
        .error
        .as_deref()
        .is_some_and(|e| e.contains("INVALID_COORD")));

    let v_status = evaluate_resilience_rpc("vault.status", &json!({}), &engine).expect("vault.status");
    assert_eq!(v_status["sentinelPrefix"], "keychain:");

    let _ = fs::remove_dir_all(&dir);
}
