// [LAYER: UI]
//! Pass-9 Advanced Storage Patterns, Group-Commit Batching, Byte Buffer Pooling,
//! Oversaturation Backpressure, Infinite Read/Write Loop Guards, Segmented Rotation,
//! and Dedicated Stale-Telemetry Sweeper verification tests!

use heav3ns_telemetry::AdmissionDecision;
use heav3ns_telemetry::BackpressureConfig;
use heav3ns_telemetry::BatchedTelemetryVaultWriter;
use heav3ns_telemetry::ByteBufferPool;
use heav3ns_telemetry::IBatchedTelemetryStore;
use heav3ns_telemetry::ITelemetryStorageSweeper;
use heav3ns_telemetry::ITelemetryVaultStore;
use heav3ns_telemetry::IoCycleBudget;
use heav3ns_telemetry::IoCycleGuard;
use heav3ns_telemetry::LineageOrigin;
use heav3ns_telemetry::LocalTelemetryVaultStore;
use heav3ns_telemetry::RawTurnInput;
use heav3ns_telemetry::StorageBackpressureGate;
use heav3ns_telemetry::StorageBatchPolicy;
use heav3ns_telemetry::StorageRetentionPolicy;
use heav3ns_telemetry::TelemetryFactory;
use heav3ns_telemetry::TelemetryProfileKind;
use heav3ns_telemetry::TelemetryStorageSweeper;
use std::fs;
use std::time::Instant;

fn make_turn(idx: u64, ts_ms: u64, install: &str) -> RawTurnInput {
    RawTurnInput {
        turn_id: format!("st-{idx}"),
        frame_index: idx,
        timestamp_ms: ts_ms,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        client_install_id: install.to_string(),
        session_id: format!("sess-{}", idx % 4),
        task_group_seed: Some(format!("grp-{}", idx % 8)),
        duration_ms: 3_500,
        llm_wait_ms: 2_100,
        tokens_exact: true,
        outcome: "completed".to_string(),
        ci_gate_ran: true,
        ci_gate_passed: true,
        lineage: LineageOrigin::HumanVerified,
        ..Default::default()
    }
}

#[test]
fn buffer_pool_reuses_allocations_and_drops_oversized_burst_buffers() {
    let pool = ByteBufferPool::new(4, 1024, 8192);
    {
        let mut b1 = pool.checkout();
        b1.as_mut_vec().extend_from_slice(b"hello world");
    }
    {
        let mut b2 = pool.checkout();
        assert!(b2.is_empty(), "returned pooled buffer MUST be cleared");
        // Simulate oversized burst exceeding max_retain_capacity (8192)
        b2.as_mut_vec().resize(16_384, b'x');
    }
    let st = pool.stats();
    assert_eq!(st.hits, 1);
    assert_eq!(st.misses, 1);
    assert_eq!(st.oversized_dropped, 1);
    assert_eq!(st.in_flight, 0);
}

#[test]
fn backpressure_gate_sheds_low_priority_first_and_circuit_breaks_io_error_storms() {
    let gate = StorageBackpressureGate::new(BackpressureConfig {
        max_records_per_sec: 5,
        max_bytes_per_sec: 100_000,
        max_pending_records: 10,
        max_pending_bytes: 50_000,
        circuit_error_threshold: 3,
        circuit_cooldown_ms: 5_000,
    });
    let ts = 1_000_000u64;

    // At pending=9 (90% of 10): low-priority sheds (>85% watermark) while high-priority is admitted!
    assert_eq!(
        gate.evaluate(ts, 500, 9, 4_000, false),
        AdmissionDecision::ShedQueueSaturated
    );
    assert_eq!(
        gate.evaluate(ts, 500, 9, 4_000, true),
        AdmissionDecision::Admit
    );

    // Rate limit enforcement within same 1s window
    for _ in 0..4 {
        assert_eq!(gate.evaluate(ts + 10, 500, 0, 0, true), AdmissionDecision::Admit);
    }
    assert_eq!(
        gate.evaluate(ts + 20, 500, 0, 0, true),
        AdmissionDecision::ShedRateLimit
    );

    // Consecutive I/O failures open circuit breaker cleanly & recover after cooldown!
    gate.record_io_failure(ts + 50);
    gate.record_io_failure(ts + 60);
    gate.record_io_failure(ts + 70);
    assert_eq!(
        gate.evaluate(ts + 1_000, 500, 0, 0, true),
        AdmissionDecision::ShedCircuitOpen
    );
    assert_eq!(
        gate.evaluate(ts + 6_000, 500, 0, 0, true),
        AdmissionDecision::Admit
    );
}

#[test]
fn io_loop_guard_halts_infinite_reads_writes_zero_progress_and_write_amplification() {
    let mut g = IoCycleGuard::new(IoCycleBudget {
        max_read_ops: 2,
        max_write_ops: 2,
        max_read_bytes: 10_000,
        max_write_bytes: 50_000,
        max_zero_progress_steps: 2,
        max_write_amplification: 3.0,
    });
    assert!(g.try_record_read(1_000).is_ok());
    assert!(g.try_record_read(1_000).is_ok());
    assert!(g.try_record_read(1_000).is_err());
    assert!(g.is_tripped());

    // Write amplification guard (20_000 physical for 5_000 logical = 4.0x > 3.0x -> trips!)
    let mut g2 = IoCycleGuard::new(IoCycleBudget {
        max_write_amplification: 3.0,
        ..Default::default()
    });
    assert!(g2.try_record_write(20_000, 5_000).is_err());

    // Zero-progress loop guard
    let mut g3 = IoCycleGuard::new(IoCycleBudget {
        max_zero_progress_steps: 2,
        ..Default::default()
    });
    assert!(g3.try_record_progress(false).is_ok());
    assert!(g3.try_record_progress(false).is_err());
}

#[test]
fn batched_pooled_segmented_writer_achieves_o1_write_amp_rotates_and_supports_gdpr_erasure() {
    let dir = std::env::temp_dir().join(format!("heav3ns_p9_batch_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let ts = 1_771_000_000_000u64;

    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass9-batch-salt-0123456789abcde".to_vec(),
    );
    let writer = BatchedTelemetryVaultWriter::new(
        &dir,
        StorageBatchPolicy {
            max_batch_records: 16,
            max_batch_bytes: 256 * 1024,
            max_flush_interval_ms: 10_000,
            max_segment_bytes: 16 * 1024, // force segment rotation during 80-turn burst!
            max_cold_segments_per_stream: 8,
            ..Default::default()
        },
    );

    let start = Instant::now();
    for i in 0..80u64 {
        let install = if i < 40 { "dev-erase-me" } else { "dev-keep-me" };
        let b = pipe.process_turn(&make_turn(i, ts + i * 10, install), ts + i * 10);
        assert!(writer.enqueue_processed(b, ts + i * 10).unwrap());
    }
    let _ = writer.flush(ts + 1_000).unwrap();
    let elapsed_ms = start.elapsed().as_millis();

    let health = writer.health_snapshot(ts + 1_000);
    assert_eq!(health.total_flushed_records, 80);
    assert_eq!(health.total_flushed_batches, 5, "80 records / 16 batch = exactly 5 group commits!");
    assert!(
        health.write_amplification_ratio <= 1.05,
        "O(1) batched writer must keep write amp ~1.0x, got {}",
        health.write_amplification_ratio
    );
    assert!(health.segments_rotated >= 1, "active segment must have rotated cleanly");
    assert!(health.pool_hits >= 20, "pooled buffers must be actively reused across batches");
    assert!(elapsed_ms < 5_000, "80 batched turns must finish fast, took {elapsed_ms}ms");

    // LocalTelemetryVaultStore seamlessly reads across BOTH rotated cold segments + active segment!
    let vault = LocalTelemetryVaultStore::new(&dir);
    let all_trees = vault.list_rlm_trees().unwrap();
    assert_eq!(all_trees.len(), 80);
    assert!(vault.verify_audit_chain().unwrap().intact);

    // GDPR Right-to-Erasure purges matching records across BOTH active AND rotated cold segments!
    let victim_pseudo = all_trees[0].epoch_pseudonym.clone();
    let tomb = vault.erase_pseudonym(&victim_pseudo, ts + 5_000).unwrap();
    assert!(tomb.records_removed >= 40);
    assert_eq!(vault.list_rlm_trees().unwrap().len(), 40);
    assert!(vault.verify_audit_chain().unwrap().intact);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dedicated_sweeper_evicts_stale_ttl_reaps_orphan_tmps_enforces_cooldown_and_keeps_audit_intact() {
    let dir = std::env::temp_dir().join(format!("heav3ns_p9_sweep_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let day_ms = 24 * 60 * 60 * 1000u64;
    let old_ts = 1_760_000_000_000u64;
    let fresh_ts = old_ts + 45 * day_ms; // 45 days later!

    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass9-sweep-salt-0123456789abcde".to_vec(),
    );
    let writer = BatchedTelemetryVaultWriter::new(
        &dir,
        StorageBatchPolicy {
            max_batch_records: 8,
            ..Default::default()
        },
    );

    // Write 4 stale turns (45 days old) + 4 fresh turns!
    for i in 0..4u64 {
        let b_old = pipe.process_turn(&make_turn(i, old_ts + i * 1000, "dev-old"), old_ts + i * 1000);
        writer.enqueue_processed(b_old, old_ts + i * 1000).unwrap();
    }
    for i in 4..8u64 {
        let b_new = pipe.process_turn(&make_turn(i, fresh_ts + i * 1000, "dev-new"), fresh_ts + i * 1000);
        writer.enqueue_processed(b_new, fresh_ts + i * 1000).unwrap();
    }
    writer.flush(fresh_ts + 20_000).unwrap();

    // Plant an orphaned crash temp file (`structural.jsonl.tmp.99999.1`)
    fs::write(dir.join("structural.jsonl.tmp.99999.1"), b"partial crash garbage").unwrap();

    let sweeper = TelemetryStorageSweeper::new(
        &dir,
        StorageRetentionPolicy {
            structural_ttl_ms: 14 * day_ms,
            harness_ttl_ms: 30 * day_ms,
            finetune_ttl_ms: 30 * day_ms, // 45d > 30d -> stale RLM/SFT evicted, fresh kept!
            orphan_tmp_ttl_ms: 0,         // reap planted orphan immediately in test
            min_sweep_cooldown_ms: 60_000,
            ..Default::default()
        },
    );

    // Sweep 1: evicts all stale 45-day-old records + reaps orphan tmp + leaves fresh 4 intact!
    let rep1 = sweeper.sweep(fresh_ts + 30_000, false).unwrap();
    assert!(!rep1.skipped_cooldown);
    assert_eq!(rep1.orphan_tmps_removed, 1);
    assert!(rep1.expired_records_evicted >= 12);
    assert!(rep1.bytes_reclaimed > 0);
    assert!(!dir.join("structural.jsonl.tmp.99999.1").exists());

    let vault = LocalTelemetryVaultStore::new(&dir);
    assert_eq!(vault.list_rlm_trees().unwrap().len(), 4);
    assert_eq!(vault.list_sft_episodes().unwrap().len(), 4);
    assert!(vault.verify_audit_chain().unwrap().intact);

    // Sweep 2 within 60s cooldown (force=false) -> anti-thrashing skips with ZERO disk I/O!
    let rep2 = sweeper.sweep(fresh_ts + 35_000, false).unwrap();
    assert!(rep2.skipped_cooldown);
    assert_eq!(rep2.bytes_scanned, 0);

    // Sweep 3 with force=true overrides cooldown and sees 0 new evictions (idempotent!)
    let rep3 = sweeper.sweep(fresh_ts + 36_000, true).unwrap();
    assert!(!rep3.skipped_cooldown);
    assert_eq!(rep3.expired_records_evicted, 0);
    assert!(vault.verify_audit_chain().unwrap().intact);

    let _ = fs::remove_dir_all(&dir);
}
