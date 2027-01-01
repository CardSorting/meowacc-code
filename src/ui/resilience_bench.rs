// [LAYER: UI]
//! Empirical live-service resilience benchmark runner (`heav3ns-micro resilience-bench`),
//! measuring throughput and microsecond latency across all 7 ADR-0022/0023 adapters.

use crate::core::action_budget_guard::ActionBudgetGuard;
use crate::core::equilibrium_controller::EquilibriumController;
use crate::core::observability_hub::ObservabilityHub;
use crate::core::striped_session_bus::StripedSessionBus;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::{
    IActionBudgetGuard, IObservabilityHub, ISessionEventBus,
};
use crate::domain::types::journal_types::ActionEventRecord;
use crate::domain::types::observability_types::ObsSeverity;
use crate::plumbing::liveness_guard::{DecisionLivenessGuard, LivenessStepInput};
use crate::plumbing::sequence_guard::{ActionFrameEnvelope, ActionSequenceGuard};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use std::time::Instant;

/// Executes an empirical micro-benchmark across all 7 live-service resilience adapters.
pub fn run_resilience_bench(iterations: usize) -> Value {
    let n = iterations.clamp(100, 100_000) as u64;

    let t_eq = Instant::now();
    let eq = EquilibriumController::default();
    for i in 0..n {
        eq.admit_class_a();
        let _ = eq.record_class_a_latency_at(500 + (i % 400), 1_000 + i);
    }
    let eq_us = t_eq.elapsed().as_micros() as u64;

    let t_bus = Instant::now();
    let bus = Arc::new(StripedSessionBus::default());
    let (_g1, _r1) = bus.register_guarded(1);
    let (_g2, _r2) = bus.register_guarded(2);
    let msg = Arc::new(json!({ "kind": "bench" }));
    for _ in 0..n {
        let _ = bus.broadcast_arc(&msg);
    }
    let bus_us = t_bus.elapsed().as_micros() as u64;

    let t_seq = Instant::now();
    let mut seq_guard = ActionSequenceGuard::default();
    for i in 1..=n {
        let _ = seq_guard.validate(&ActionFrameEnvelope {
            seq: i as u32,
            timestamp_ms: 10_000 + i * 20,
            action_kind: "move".into(),
            x: Some((i % 1000) as f64),
            y: Some((i % 800) as f64),
            mutating: false,
        });
    }
    let seq_us = t_seq.elapsed().as_micros() as u64;

    let t_bud = Instant::now();
    let bud = ActionBudgetGuard::default();
    for i in 0..n {
        let _ = bud.check_and_consume("bench", false, 1_000 + (i / 10));
    }
    let bud_us = t_bud.elapsed().as_micros() as u64;

    let t_liv = Instant::now();
    let mut liv = DecisionLivenessGuard::default();
    for i in 0..n {
        let _ = liv.record_step(&LivenessStepInput {
            app: "bench".into(),
            window: "main".into(),
            action: "step".into(),
            x: Some(10.0),
            y: Some(20.0),
            screen_hash: i,
            tick: i,
        });
    }
    let liv_us = t_liv.elapsed().as_micros() as u64;

    let t_obs = Instant::now();
    let obs = ObservabilityHub::default();
    for _ in 0..n {
        let _ = obs.emit(
            ObsSeverity::Info,
            "bench",
            "perf",
            "tick",
            "ok",
            BTreeMap::new(),
        );
    }
    let obs_us = t_obs.elapsed().as_micros() as u64;

    let wal_dir = std::env::temp_dir().join(format!(
        "heav3ns_micro_resilience_bench_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&wal_dir);
    let _ = fs::create_dir_all(&wal_dir);
    let t_wal = Instant::now();
    let wal = core_runtime().create_action_event_journal(&wal_dir);
    for i in 1..=n {
        let _ = wal.append_event_async(ActionEventRecord {
            stream_id: "bench".into(),
            seq: i,
            at_ms: i,
            category: "bench".into(),
            action: "frame".into(),
            payload: json!({ "i": i }),
        });
    }
    let wal_flushed = wal.flush_sync().unwrap_or(0);
    let wal_us = t_wal.elapsed().as_micros() as u64;
    let wal_highest = wal.highest_seq();
    drop(wal);
    let _ = fs::remove_dir_all(&wal_dir);

    let ops_per_sec = |us: u64| -> f64 {
        if us == 0 {
            (n as f64) * 1_000_000.0
        } else {
            (n as f64) * 1_000_000.0 / (us as f64)
        }
    };
    json!({
        "runtime": "heav3ns-micro",
        "iterations": n,
        "equilibrium": { "elapsedUs": eq_us, "opsPerSec": ops_per_sec(eq_us) },
        "stripedSessionBus": { "elapsedUs": bus_us, "opsPerSec": ops_per_sec(bus_us), "snapshot": bus.snapshot() },
        "sequenceGuard": { "elapsedUs": seq_us, "opsPerSec": ops_per_sec(seq_us) },
        "actionBudget": { "elapsedUs": bud_us, "opsPerSec": ops_per_sec(bud_us) },
        "livenessGuard": { "elapsedUs": liv_us, "opsPerSec": ops_per_sec(liv_us) },
        "observabilityHub": { "elapsedUs": obs_us, "opsPerSec": ops_per_sec(obs_us), "summary": obs.summary() },
        "crc32GroupCommitWal": { "elapsedUs": wal_us, "opsPerSec": ops_per_sec(wal_us), "flushed": wal_flushed, "highestSeq": wal_highest },
    })
}

pub fn print_resilience_bench(iterations: usize) {
    let report = run_resilience_bench(iterations);
    println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
}

pub fn print_queue_bench(iterations: usize, disk: bool) {
    let res = if disk {
        crate::core::queue_bench::run_disk_durable_queue_benchmark(iterations)
    } else {
        crate::core::queue_bench::run_default_queue_benchmark(iterations)
    };
    match res {
        Ok(report) => println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "runtime": "heav3ns-micro",
                "benchmark": "broccoli-job-queue",
                "report": report,
            }))
            .unwrap_or_default()
        ),
        Err(err) => {
            eprintln!("queue-bench failed: {err}");
            std::process::exit(1);
        }
    }
}
