// [LAYER: UI]
//! Pass-10 Contention Immunity, Off-Thread Async Group-Commit Runtime, O(1)-RAM Streaming
//! Compaction, Duplicate-Burst Ingress Suppression, and Constrained-Environment Proof Tests!

use heav3ns_telemetry::evaluate_storage_pressure;
use heav3ns_telemetry::should_admit_under_pressure;
use heav3ns_telemetry::AsyncTelemetryStorageRuntime;
use heav3ns_telemetry::BatchedTelemetryVaultWriter;
use heav3ns_telemetry::IBatchedTelemetryStore;
use heav3ns_telemetry::ITelemetryStorageSweeper;
use heav3ns_telemetry::ITelemetryVaultStore;
use heav3ns_telemetry::LatencyWindow;
use heav3ns_telemetry::LineageOrigin;
use heav3ns_telemetry::LocalTelemetryVaultStore;
use heav3ns_telemetry::RawTurnInput;
use heav3ns_telemetry::StorageBatchPolicy;
use heav3ns_telemetry::StoragePressureInputs;
use heav3ns_telemetry::StoragePressureLevel;
use heav3ns_telemetry::StorageRetentionPolicy;
use heav3ns_telemetry::StorageSyncMode;
use heav3ns_telemetry::TelemetryFactory;
use heav3ns_telemetry::TelemetryProfileKind;
use heav3ns_telemetry::TelemetryStorageSweeper;
use std::fs;
use std::sync::Arc;
use std::thread;

fn make_turn(id: &str, idx: u64, ts_ms: u64) -> RawTurnInput {
    RawTurnInput {
        turn_id: id.to_string(),
        frame_index: idx,
        timestamp_ms: ts_ms,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        client_install_id: format!("dev-{}", idx % 8),
        session_id: format!("sess-{}", idx % 4),
        task_group_seed: Some(format!("grp-{}", idx % 6)),
        duration_ms: 3_500,
        llm_wait_ms: 2_200,
        tokens_exact: true,
        outcome: "completed".to_string(),
        ci_gate_ran: true,
        ci_gate_passed: true,
        lineage: LineageOrigin::HumanVerified,
        ..Default::default()
    }
}

#[test]
fn eight_thread_concurrent_writer_hammer_preserves_every_record_and_audit_chain_integrity() {
    let dir = std::env::temp_dir().join(format!("heav3ns_p10_hammer_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let ts = 1_772_000_000_000u64;

    let pipe = Arc::new(TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass10-hammer-salt-0123456789abc".to_vec(),
    ));
    let writer = Arc::new(BatchedTelemetryVaultWriter::new(
        &dir,
        StorageBatchPolicy {
            max_batch_records: 8,
            sync_mode: StorageSyncMode::AnchorBarrierFsync,
            ..Default::default()
        },
    ));

    let mut handles = Vec::new();
    for tid in 0..8u64 {
        let p = Arc::clone(&pipe);
        let w = Arc::clone(&writer);
        handles.push(thread::spawn(move || {
            for j in 0..16u64 {
                let idx = tid * 100 + j;
                let b = p.process_turn(&make_turn(&format!("t{tid}-{j}"), idx, ts + idx), ts + idx);
                assert!(w.enqueue_processed(b, ts + idx).unwrap());
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    let _ = writer.flush(ts + 50_000).unwrap();

    let health = writer.health_snapshot(ts + 50_000);
    assert_eq!(health.total_flushed_records, 128);
    assert!(health.flush_p50_us >= 1 && health.flush_p99_us >= health.flush_p50_us);
    assert!(health.write_amplification_ratio <= 1.05);

    let vault = LocalTelemetryVaultStore::new(&dir);
    assert_eq!(vault.list_rlm_trees().unwrap().len(), 128);
    let chain = vault.verify_audit_chain().unwrap();
    assert!(chain.intact, "audit chain MUST remain intact under 8-thread concurrent hammer");
    assert_eq!(chain.entries_verified, 128);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn duplicate_burst_ingress_suppression_and_adaptive_pressure_shedding_work_deterministically() {
    let dir = std::env::temp_dir().join(format!("heav3ns_p10_dedup_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let ts = 1_772_000_000_000u64;

    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass10-dedup-salt-0123456789abcd".to_vec(),
    );
    let writer = BatchedTelemetryVaultWriter::new(&dir, StorageBatchPolicy::low_memory_constrained());

    // Flood 50 IDENTICAL bundles -> only 1 admitted, 49 dropped at ingress before hitting disk!
    let identical = pipe.process_turn(&make_turn("dup-burst", 1, ts), ts);
    let mut admitted = 0usize;
    for k in 0..50u64 {
        if writer.enqueue_processed(identical.clone(), ts + k).unwrap() {
            admitted += 1;
        }
    }
    writer.flush(ts + 100).unwrap();
    let health = writer.health_snapshot(ts + 100);
    assert_eq!(admitted, 1);
    assert_eq!(health.dedup_dropped, 49);
    assert_eq!(health.total_flushed_records, 1);

    // Adaptive pressure governor: Nominal -> Elevated -> Constrained (keeps high_prio only) -> Critical!
    let constrained = evaluate_storage_pressure(StoragePressureInputs {
        pending_ratio: 0.85,
        disk_quota_ratio: 0.50,
        p95_flush_us: 10_000,
        target_p95_flush_us: 25_000,
        circuit_open: false,
    });
    assert_eq!(constrained, StoragePressureLevel::Constrained);
    assert!(!should_admit_under_pressure(constrained, false));
    assert!(should_admit_under_pressure(constrained, true));

    let critical = evaluate_storage_pressure(StoragePressureInputs {
        pending_ratio: 0.97,
        ..Default::default()
    });
    assert_eq!(critical, StoragePressureLevel::Critical);
    assert!(!should_admit_under_pressure(critical, true));

    // LatencyWindow exact p50/p95/p99 check
    let mut lw = LatencyWindow::new(64);
    for v in 1..=100u64 {
        lw.record_us(v * 10);
    }
    let pct = lw.percentiles();
    assert_eq!(pct.samples, 64);
    assert!(pct.p50_us <= pct.p95_us && pct.p95_us <= pct.p99_us);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn async_off_thread_storage_runtime_and_low_memory_streaming_sweeper_with_symlink_defense() {
    let dir = std::env::temp_dir().join(format!("heav3ns_p10_async_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let day_ms = 24 * 60 * 60 * 1000u64;
    let old_ts = 1_760_000_000_000u64;
    let fresh_ts = old_ts + 20 * day_ms;

    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass10-async-salt-0123456789abcd".to_vec(),
    );

    {
        let rt = AsyncTelemetryStorageRuntime::spawn(
            &dir,
            StorageBatchPolicy::low_memory_constrained(),
            StorageRetentionPolicy::low_memory_constrained(),
        );
        for i in 0..6u64 {
            let b_old = pipe.process_turn(&make_turn(&format!("old-{i}"), i, old_ts + i * 100), old_ts + i * 100);
            assert!(rt.enqueue_processed(b_old, old_ts + i * 100).unwrap());
        }
        for i in 6..12u64 {
            let b_new = pipe.process_turn(&make_turn(&format!("new-{i}"), i, fresh_ts + i * 100), fresh_ts + i * 100);
            assert!(rt.enqueue_processed(b_new, fresh_ts + i * 100).unwrap());
        }
        rt.flush(fresh_ts + 5_000).unwrap();

        // Off-thread sweep (already triggered automatically during enqueue OR on explicit force)
        // under low_memory_constrained (14d finetune TTL) evicts all 6 stale 20d records!
        let sweep = rt.sweep(fresh_ts + 6_000, true).unwrap();
        assert!(!sweep.skipped_cooldown);
        let h = rt.health_snapshot(fresh_ts + 6_000);
        assert_eq!(h.total_flushed_records, 12);
    }

    // Plant a symlink masquerading as a cold segment -> sweeper & reader MUST safely ignore it!
    #[cfg(unix)]
    {
        let outside = dir.with_file_name(format!("heav3ns_p10_outside_{}.txt", std::process::id()));
        fs::write(&outside, b"must never be deleted").unwrap();
        let _ = std::os::unix::fs::symlink(&outside, dir.join("structural.seg.00000099.jsonl"));
        let sweeper = TelemetryStorageSweeper::new(&dir, StorageRetentionPolicy::low_memory_constrained());
        let _ = sweeper.sweep(fresh_ts + 99_000, true).unwrap();
        assert!(outside.exists(), "sweeper MUST NEVER delete through a planted symlink!");
        let _ = fs::remove_file(&outside);
    }

    let vault = LocalTelemetryVaultStore::new(&dir);
    assert_eq!(vault.list_rlm_trees().unwrap().len(), 6);
    assert_eq!(vault.list_sft_episodes().unwrap().len(), 6);
    assert!(vault.verify_audit_chain().unwrap().intact);

    let _ = fs::remove_dir_all(&dir);
}
