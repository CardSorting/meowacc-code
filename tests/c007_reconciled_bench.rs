// [LAYER: CORE]
//! Reproducible Commission 007 (Post-011 Reconciled) Performance & Resource Benchmark Suite (`--ignored`).
//! Run:
//!   HEAV3NS_C007_BENCH_JSON=evidence/commission-007-post011/benchmark_raw_results.json \
//!   cargo test --release --test c007_reconciled_bench -- --ignored --nocapture --test-threads=1

#[path = "support/c007_reconciled_helpers.rs"]
mod helpers;

use helpers::*;
use heav3ns_micro::domain::interfaces::IWorkspaceSnapshotCas;
use heav3ns_micro::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use heav3ns_micro::infrastructure::workspace_cas_tx::cas_telemetry;
use heav3ns_micro::infrastructure::workspace_fs_confined::ConfinedWorkspaceDir;
use heav3ns_micro::infrastructure::workspace_restore_tx::{
    persist_restore_tx_journal, recover_restore_tx_journal, DestinationInventoryEntry,
    RestoreTxJournal, RestoreTxState, RESTORE_TX_JOURNAL_VERSION,
};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

fn build_mixed_30m() -> Vec<(String, Vec<u8>)> {
    let mut specs = Vec::with_capacity(20);
    let sz = 1_572_864; // 1.5 MiB each -> 30 MiB exact (31,457,280 B)
    for i in 0..10 {
        specs.push((
            format!("src/mod_{i:02}.rs"),
            compressible_bytes(sz, 5005 + i as u64),
        ));
    }
    for i in 0..10 {
        specs.push((
            format!("assets/bin_{i:02}.dat"),
            prng_bytes(sz, 5105 + i as u64),
        ));
    }
    specs
}

fn build_scaling_64m() -> Vec<(String, Vec<u8>)> {
    let mut specs = Vec::with_capacity(32);
    let sz = 2 * 1024 * 1024; // 2 MiB each -> 64 MiB exact (67,108,864 B)
    for i in 0..16 {
        specs.push((
            format!("src/big_{i:02}.rs"),
            compressible_bytes(sz, 6006 + i as u64),
        ));
    }
    for i in 0..16 {
        specs.push((
            format!("assets/raw_{i:02}.dat"),
            prng_bytes(sz, 6106 + i as u64),
        ));
    }
    specs
}

#[test]
#[ignore]
fn c007_isolated_rss_worker() {
    let ws = PathBuf::from(std::env::var("HEAV3NS_C007_ISO_WS").unwrap());
    let phase = std::env::var("HEAV3NS_C007_ISO_PHASE").unwrap();
    let max_single: u64 = std::env::var("HEAV3NS_C007_ISO_MAX_SINGLE")
        .unwrap()
        .parse()
        .unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws).with_max_single_blob_bytes(max_single);
    if phase == "ingest" {
        let snap = cas.capture_snapshot("iso", 1).unwrap();
        let (_, rss) = cpu_ms_and_rss();
        println!("ISO_SNAP_ID={snap}");
        println!("ISO_RSS_BYTES={rss}");
    } else {
        let snap = std::env::var("HEAV3NS_C007_ISO_SNAP").unwrap();
        cas.restore_full_snapshot(&snap).unwrap();
        let (_, rss) = cpu_ms_and_rss();
        println!("ISO_RSS_BYTES={rss}");
    }
}

#[test]
#[ignore]
fn run_c007_reconciled_benchmarks() {
    let mut results: Vec<WorkloadResult> = Vec::new();

    // W01: Small files (200 x 4 KiB = 800 KiB)
    let w01_specs: Vec<(String, Vec<u8>)> = (0..200)
        .map(|i| {
            (
                format!("small/f_{i:03}.rs"),
                compressible_bytes(4096, 1001 + i as u64),
            )
        })
        .collect();
    let (w01_i, w01_r) = measure_ingest_and_restore(
        "W01_small_200x4k",
        1001,
        &w01_specs,
        3,
        2 * 1024 * 1024,
        None,
    );
    results.push(w01_i);
    results.push(w01_r);

    // W02: Medium files (40 x 128 KiB = 5 MiB)
    let w02_specs: Vec<(String, Vec<u8>)> = (0..40)
        .map(|i| {
            (
                format!("med/m_{i:02}.rs"),
                compressible_bytes(128 * 1024, 2002 + i as u64),
            )
        })
        .collect();
    let (w02_i, w02_r) = measure_ingest_and_restore(
        "W02_medium_40x128k",
        2002,
        &w02_specs,
        3,
        2 * 1024 * 1024,
        None,
    );
    results.push(w02_i);
    results.push(w02_r);

    // W03: Large compressible (8 x 2 MiB = 16 MiB)
    let w03_specs: Vec<(String, Vec<u8>)> = (0..8)
        .map(|i| {
            (
                format!("comp/c_{i:02}.rs"),
                compressible_bytes(2 * 1024 * 1024, 3003 + i as u64),
            )
        })
        .collect();
    let (w03_i, w03_r) = measure_ingest_and_restore(
        "W03_large_comp_16m",
        3003,
        &w03_specs,
        3,
        4 * 1024 * 1024,
        None,
    );
    results.push(w03_i);
    results.push(w03_r);

    // W04: Large incompressible (8 x 2 MiB = 16 MiB)
    let w04_specs: Vec<(String, Vec<u8>)> = (0..8)
        .map(|i| {
            (
                format!("raw/r_{i:02}.bin"),
                prng_bytes(2 * 1024 * 1024, 4004 + i as u64),
            )
        })
        .collect();
    let (w04_i, w04_r) = measure_ingest_and_restore(
        "W04_large_incomp_16m",
        4004,
        &w04_specs,
        3,
        4 * 1024 * 1024,
        None,
    );
    results.push(w04_i);
    results.push(w04_r);

    // W05: Mixed 30 MiB (20 x 1.5 MiB: 10 compressible + 10 incompressible) — isolated child RSS!
    let w05_specs = build_mixed_30m();
    let (w05_i, w05_r) = measure_ingest_and_restore(
        "W05_mixed_30m",
        5005,
        &w05_specs,
        5,
        2 * 1024 * 1024,
        Some("mixed_30m"),
    );
    results.push(w05_i);
    results.push(w05_r);

    // W06: Scaling 64 MiB (32 x 2 MiB: 16 compressible + 16 incompressible) — isolated child RSS!
    let w06_specs = build_scaling_64m();
    let (w06_i, w06_r) = measure_ingest_and_restore(
        "W06_scaling_64m",
        6006,
        &w06_specs,
        3,
        4 * 1024 * 1024,
        Some("scaling_64m"),
    );
    results.push(w06_i);
    results.push(w06_r);

    // W07: Warm 95% Dedup-Heavy (30 MiB mixed, 19/20 unchanged, 1/20 modified — post-R2 full crypto verification!)
    {
        let (base, ws, cas_root) = fresh_bench_ws("W07_warm95_30m");
        let mut latest_hashes = populate_workspace(&ws, &w05_specs);
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        cas.capture_snapshot("base", 0).unwrap();
        let mut walls = Vec::new();
        let mut cpus = Vec::new();
        let mut last_tel = cas_telemetry::CasTelemetrySnapshot::default();
        let mut last_pre_committed = 0u64;
        let mut last_mod_bytes = Vec::new();
        let input_bytes: u64 = w05_specs.iter().map(|(_, d)| d.len() as u64).sum();
        for run in 0..6u64 {
            let (pre_log, _, _, _) = cas_footprint(&cas_root);
            let mod_data = compressible_bytes(1_572_864, 7007 + run);
            fs::write(ws.join("src/mod_00.rs"), &mod_data).unwrap();
            latest_hashes.insert("src/mod_00.rs".to_string(), sha256_hex(&mod_data));
            let (c0, _) = cpu_ms_and_rss();
            let t0_tel = cas_telemetry::snapshot();
            let t0 = Instant::now();
            cas.capture_snapshot(&format!("warm-{run}"), run + 1)
                .unwrap();
            let w = t0.elapsed().as_secs_f64() * 1000.0;
            let t1_tel = cas_telemetry::snapshot();
            let (c1, _) = cpu_ms_and_rss();
            if run > 0 {
                walls.push(w);
                cpus.push((c1 - c0).max(0.0));
                last_tel = cas_telemetry::delta(t0_tel, t1_tel);
                last_pre_committed = pre_log;
                last_mod_bytes = mod_data;
            }
        }
        // Full cryptographic correctness & fixed-point verification strictly OUTSIDE timed loop!
        verify_workspace_and_cas(&ws, &cas_root, &latest_hashes);
        let (cas_log, cas_phys, _, _) = cas_footprint(&cas_root);
        let warm_hw = exact_batch_staging_peak(
            &[("src/mod_00.rs".to_string(), last_mod_bytes)],
            &cas_root,
            last_pre_committed,
        );
        let (_, rss) = cpu_ms_and_rss();
        let dist = summarize_ms(walls, 1);
        let cpu_med = summarize_ms(cpus, 1).median_ms;
        results.push(WorkloadResult {
            id: "W07_warm95_dedup_30m".to_string(),
            operation: "warm_95pct_dedup_full_crypto_verify".to_string(),
            seed: 7007,
            file_count: 20,
            input_bytes,
            per_file_median_ms: dist.median_ms / 20.0,
            throughput_mibs: (input_bytes as f64 / (1024.0 * 1024.0)) / (dist.median_ms / 1000.0),
            cpu_ms_median: cpu_med,
            cpu_util_ratio: cpu_med / dist.median_ms.max(0.001),
            peak_rss_bytes: rss,
            rss_scope: "shared_runner_high_water".to_string(),
            committed_logical_bytes: cas_log,
            committed_physical_bytes: cas_phys,
            compression_ratio: input_bytes as f64 / cas_log.max(1) as f64,
            theoretical_staging_logical_high_water: warm_hw,
            file_syncs: last_tel.file_syncs,
            dir_syncs: last_tel.dir_syncs,
            journal_writes: 0,
            linkat_backups: 0,
            restore_staging_bytes: 0,
            latency: dist,
            correctness_verified: true,
        });
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // W08: Repeated Identical Content (32 x 512 KiB = 16 MiB identical compressible files -> 1 blob!)
    {
        let identical = compressible_bytes(512 * 1024, 8008);
        let w08_specs: Vec<(String, Vec<u8>)> = (0..32)
            .map(|i| (format!("dup/d_{i:02}.rs"), identical.clone()))
            .collect();
        let (w08_i, w08_r) = measure_ingest_and_restore(
            "W08_identical_32x512k",
            8008,
            &w08_specs,
            3,
            2 * 1024 * 1024,
            None,
        );
        results.push(w08_i);
        results.push(w08_r);
    }

    // W09: Concurrent 4 distinct workspaces — cleanly separated timed ingest (W09a) & restore (W09b), ZERO instrumentation inside timers!
    {
        let (mut ing_walls, mut ing_cpus, mut rst_walls, mut rst_cpus) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut last_ing_tel, mut last_rst_tel) = (
            cas_telemetry::CasTelemetrySnapshot::default(),
            cas_telemetry::CasTelemetrySnapshot::default(),
        );
        let (mut agg_log, mut agg_phys, mut agg_ing_hw) = (0u64, 0u64, 0u64);
        for run in 0..4usize {
            let mut prepared = Vec::new();
            for wid in 0..4u64 {
                let (b, w, c) = fresh_bench_ws(&format!("W09-r{run}-w{wid}"));
                let specs: Vec<(String, Vec<u8>)> = (0..8)
                    .map(|i| {
                        (
                            format!("f_{i}.dat"),
                            if i % 2 == 0 {
                                compressible_bytes(512 * 1024, 9009 + wid * 100 + i)
                            } else {
                                prng_bytes(512 * 1024, 9509 + wid * 100 + i)
                            },
                        )
                    })
                    .collect();
                let hashes = populate_workspace(&w, &specs);
                prepared.push((b, w, c, specs, hashes));
            }
            // Phase 1 (W09a): pure concurrent 4-workspace capture_snapshot (ZERO fixture mutation or cas_footprint inside timer!)
            let (ic0, _) = cpu_ms_and_rss();
            let it0_tel = cas_telemetry::snapshot();
            let it0 = Instant::now();
            let mut ihs = Vec::new();
            for (b, w, c, specs, hashes) in prepared {
                ihs.push(std::thread::spawn(move || {
                    let mut cas = WorkspaceSnapshotCas::open(&w);
                    let sid = cas.capture_snapshot("conc", 1).unwrap();
                    (b, w, c, specs, hashes, cas, sid)
                }));
            }
            let mut after_ing: Vec<_> = ihs.into_iter().map(|h| h.join().unwrap()).collect();
            let ing_wall = it0.elapsed().as_secs_f64() * 1000.0;
            let it1_tel = cas_telemetry::snapshot();
            let (ic1, _) = cpu_ms_and_rss();

            // Strictly OUTSIDE timers: compute footprint + exact §2.3 additive high-water, and mutate workspaces before restore!
            let (mut run_log, mut run_phys, mut run_hw) = (0u64, 0u64, 0u64);
            for (_, w, c, specs, _, _, _) in &mut after_ing {
                let (cl, cp, _, _) = cas_footprint(c);
                run_log += cl;
                run_phys += cp;
                run_hw += exact_batch_staging_peak(specs, c, 0);
                for (rel, _) in specs.iter() {
                    fs::write(w.join(rel), b"x").unwrap();
                }
            }

            // Phase 2 (W09b): pure concurrent 4-workspace restore_full_snapshot (ZERO instrumentation inside timer!)
            let (rc0, _) = cpu_ms_and_rss();
            let rt0_tel = cas_telemetry::snapshot();
            let rt0 = Instant::now();
            let mut rhs = Vec::new();
            for (b, w, c, _, hashes, mut cas, sid) in after_ing {
                rhs.push(std::thread::spawn(move || {
                    cas.restore_full_snapshot(&sid).unwrap();
                    (b, w, c, hashes)
                }));
            }
            let finished: Vec<_> = rhs.into_iter().map(|h| h.join().unwrap()).collect();
            let rst_wall = rt0.elapsed().as_secs_f64() * 1000.0;
            let rt1_tel = cas_telemetry::snapshot();
            let (rc1, _) = cpu_ms_and_rss();

            if run > 0 {
                ing_walls.push(ing_wall);
                ing_cpus.push((ic1 - ic0).max(0.0));
                last_ing_tel = cas_telemetry::delta(it0_tel, it1_tel);
                rst_walls.push(rst_wall);
                rst_cpus.push((rc1 - rc0).max(0.0));
                last_rst_tel = cas_telemetry::delta(rt0_tel, rt1_tel);
                agg_log = run_log;
                agg_phys = run_phys;
                agg_ing_hw = run_hw;
            }
            for (b, w, c, hashes) in finished {
                if run == 3 {
                    verify_workspace_and_cas(&w, &c, &hashes);
                }
                let _ = fs::remove_dir_all(&b);
                let _ = fs::remove_dir_all(&c);
            }
        }
        let (_, rss) = cpu_ms_and_rss();
        let total_bytes = 4 * 8 * 512 * 1024u64;
        let idist = summarize_ms(ing_walls, 1);
        let icpu = summarize_ms(ing_cpus, 1).median_ms;
        results.push(WorkloadResult {
            id: "W09a_concurrent_4ws_ingest_16m".to_string(),
            operation: "concurrent_4ws_ingest".to_string(),
            seed: 9009,
            file_count: 32,
            input_bytes: total_bytes,
            per_file_median_ms: idist.median_ms / 32.0,
            throughput_mibs: (total_bytes as f64 / (1024.0 * 1024.0)) / (idist.median_ms / 1000.0),
            cpu_ms_median: icpu,
            cpu_util_ratio: icpu / idist.median_ms.max(0.001),
            peak_rss_bytes: rss,
            rss_scope: "shared_runner_high_water".to_string(),
            committed_logical_bytes: agg_log,
            committed_physical_bytes: agg_phys,
            compression_ratio: total_bytes as f64 / agg_log.max(1) as f64,
            theoretical_staging_logical_high_water: agg_ing_hw,
            file_syncs: last_ing_tel.file_syncs,
            dir_syncs: last_ing_tel.dir_syncs,
            journal_writes: 0,
            linkat_backups: 0,
            restore_staging_bytes: 0,
            latency: idist,
            correctness_verified: true,
        });
        let rdist = summarize_ms(rst_walls, 1);
        let rcpu = summarize_ms(rst_cpus, 1).median_ms;
        results.push(WorkloadResult {
            id: "W09b_concurrent_4ws_restore_16m".to_string(),
            operation: "concurrent_4ws_restore".to_string(),
            seed: 9009,
            file_count: 32,
            input_bytes: total_bytes,
            per_file_median_ms: rdist.median_ms / 32.0,
            throughput_mibs: (total_bytes as f64 / (1024.0 * 1024.0)) / (rdist.median_ms / 1000.0),
            cpu_ms_median: rcpu,
            cpu_util_ratio: rcpu / rdist.median_ms.max(0.001),
            peak_rss_bytes: rss,
            rss_scope: "shared_runner_high_water".to_string(),
            committed_logical_bytes: agg_log,
            committed_physical_bytes: agg_phys,
            compression_ratio: total_bytes as f64 / agg_log.max(1) as f64,
            theoretical_staging_logical_high_water: total_bytes,
            file_syncs: last_rst_tel.file_syncs,
            dir_syncs: last_rst_tel.dir_syncs,
            journal_writes: last_rst_tel.journal_writes,
            linkat_backups: last_rst_tel.linkat_backups,
            restore_staging_bytes: last_rst_tel.staging_bytes,
            latency: rdist,
            correctness_verified: true,
        });
    }

    // W10: Clean no-op reconcile (100 runs) + 20-file Publishing crash recovery (5 runs)
    {
        let (base, ws, cas_root) = fresh_bench_ws("W10_reconcile_noop");
        fs::write(ws.join("a.rs"), compressible_bytes(64 * 1024, 10010)).unwrap();
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        cas.capture_snapshot("s0", 0).unwrap();
        let mut noop_walls = Vec::with_capacity(100);
        let t0_tel = cas_telemetry::snapshot();
        for _ in 0..10 {
            let _ = cas.reconcile().unwrap();
        }
        for _ in 0..100 {
            let t0 = Instant::now();
            let _ = cas.reconcile().unwrap();
            noop_walls.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let d_tel = cas_telemetry::delta(t0_tel, cas_telemetry::snapshot());
        let dist = summarize_ms(noop_walls, 10);
        let (cl, cp, _, _) = cas_footprint(&cas_root);
        let (_, rss) = cpu_ms_and_rss();
        results.push(WorkloadResult {
            id: "W10a_reconcile_noop_100runs".to_string(),
            operation: "reconcile_noop".to_string(),
            seed: 10010,
            file_count: 1,
            input_bytes: 0,
            per_file_median_ms: dist.median_ms,
            throughput_mibs: 0.0,
            cpu_ms_median: 0.0,
            cpu_util_ratio: 0.0,
            peak_rss_bytes: rss,
            rss_scope: "shared_runner_high_water".to_string(),
            committed_logical_bytes: cl,
            committed_physical_bytes: cp,
            compression_ratio: 1.0,
            theoretical_staging_logical_high_water: 0,
            file_syncs: d_tel.file_syncs,
            dir_syncs: d_tel.dir_syncs,
            journal_writes: 0,
            linkat_backups: 0,
            restore_staging_bytes: 0,
            latency: dist,
            correctness_verified: true,
        });
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);

        // W10b: 20-file Publishing crash recovery
        let mut rec_walls = Vec::new();
        let mut last_rtel = cas_telemetry::CasTelemetrySnapshot::default();
        for run in 0..6usize {
            let (b, w, c) = fresh_bench_ws(&format!("W10b-rec-{run}"));
            let _cas_init = WorkspaceSnapshotCas::open(&w);
            let mut entries = Vec::new();
            for i in 0..20 {
                let rel = format!("f_{i:02}.txt");
                let old = format!("old-{i}").into_bytes();
                let new = format!("new-{i}").into_bytes();
                let bak = format!(".bak{i:02}.heav3ns-cas-tmp-1-1-{i}");
                let stg = format!(".stg{i:02}.heav3ns-cas-tmp-1-1-{i}");
                fs::write(w.join(&bak), &old).unwrap();
                fs::write(w.join(&stg), &new).unwrap();
                fs::write(w.join(&rel), &new).unwrap();
                entries.push(DestinationInventoryEntry {
                    rel_path: rel,
                    expected_old_sha256: Some(sha256_hex(&old)),
                    expected_old_size: Some(old.len() as u64),
                    expected_old_was_dir: false,
                    target_sha256: Some(sha256_hex(&new)),
                    target_size: Some(new.len() as u64),
                    staged_tmp_rel: Some(stg),
                    backup_tmp_rel: Some(bak),
                });
            }
            let confined = ConfinedWorkspaceDir::open(&w).unwrap();
            let j = RestoreTxJournal {
                version: RESTORE_TX_JOURNAL_VERSION,
                tx_id: format!("bench-rec-{run}"),
                workspace_root: w.clone(),
                root_id: confined.root_id(),
                state: RestoreTxState::Publishing,
                created_dirs: Vec::new(),
                entries,
            };
            persist_restore_tx_journal(&c, &j).unwrap();
            let t0_tel = cas_telemetry::snapshot();
            let t0 = Instant::now();
            let actions = recover_restore_tx_journal(&c, Some(&confined)).unwrap();
            let wall = t0.elapsed().as_secs_f64() * 1000.0;
            let dt = cas_telemetry::delta(t0_tel, cas_telemetry::snapshot());
            assert!(actions >= 20);
            assert_eq!(recover_restore_tx_journal(&c, Some(&confined)).unwrap(), 0);
            if run > 0 {
                rec_walls.push(wall);
                last_rtel = dt;
            }
            let _ = fs::remove_dir_all(&b);
            let _ = fs::remove_dir_all(&c);
        }
        let rdist = summarize_ms(rec_walls, 1);
        results.push(WorkloadResult {
            id: "W10b_recovery_publishing_20files".to_string(),
            operation: "wal_recovery_publishing_to_rollback".to_string(),
            seed: 10011,
            file_count: 20,
            input_bytes: 0,
            per_file_median_ms: rdist.median_ms / 20.0,
            throughput_mibs: 0.0,
            cpu_ms_median: 0.0,
            cpu_util_ratio: 0.0,
            peak_rss_bytes: rss,
            rss_scope: "shared_runner_high_water".to_string(),
            committed_logical_bytes: 0,
            committed_physical_bytes: 0,
            compression_ratio: 1.0,
            theoretical_staging_logical_high_water: 0,
            file_syncs: last_rtel.file_syncs,
            dir_syncs: last_rtel.dir_syncs,
            journal_writes: last_rtel.journal_writes,
            linkat_backups: 0,
            restore_staging_bytes: 0,
            latency: rdist,
            correctness_verified: true,
        });
    }

    // W11: Interrupted dual-staging crash recovery (stranded .raw + .z files reclaimed via reconcile)
    {
        let mut walls = Vec::new();
        let mut last_tel = cas_telemetry::CasTelemetrySnapshot::default();
        let mut stranded_log = 0u64;
        let mut stranded_phys = 0u64;
        for run in 0..6usize {
            let (b, w, c) = fresh_bench_ws(&format!("W11-interrupted-{run}"));
            let mut cas = WorkspaceSnapshotCas::open(&w);
            fs::write(w.join("keep.txt"), b"keep").unwrap();
            cas.capture_snapshot("base", 0).unwrap();
            for k in 0..4u64 {
                fs::write(
                    c.join("blobs")
                        .join(format!("ingest.tmp.99999.1000.{k}.raw")),
                    prng_bytes(512 * 1024, 11000 + k),
                )
                .unwrap();
                fs::write(
                    c.join("blobs").join(format!("ingest.tmp.99999.1000.{k}.z")),
                    prng_bytes(512 * 1024 + 512, 11100 + k),
                )
                .unwrap();
            }
            let (sl, sp, cnt) = dir_logical_and_physical(&c.join("blobs"), |n| n.contains(".tmp."));
            assert_eq!(cnt, 8);
            let t0_tel = cas_telemetry::snapshot();
            let t0 = Instant::now();
            let st = cas.reconcile().unwrap();
            let wall = t0.elapsed().as_secs_f64() * 1000.0;
            let dt = cas_telemetry::delta(t0_tel, cas_telemetry::snapshot());
            assert_eq!(st.tmp_blobs_removed, 8);
            assert_eq!(cas.reconcile().unwrap().tmp_blobs_removed, 0);
            if run > 0 {
                walls.push(wall);
                last_tel = dt;
                stranded_log = sl;
                stranded_phys = sp;
            }
            let _ = fs::remove_dir_all(&b);
            let _ = fs::remove_dir_all(&c);
        }
        let dist = summarize_ms(walls, 1);
        let (_, rss) = cpu_ms_and_rss();
        results.push(WorkloadResult {
            id: "W11_interrupted_dual_stage_reclaim".to_string(),
            operation: "reclaim_8_stranded_dual_stage_temps".to_string(),
            seed: 11000,
            file_count: 8,
            input_bytes: stranded_log,
            per_file_median_ms: dist.median_ms / 8.0,
            throughput_mibs: (stranded_log as f64 / (1024.0 * 1024.0)) / (dist.median_ms / 1000.0),
            cpu_ms_median: 0.0,
            cpu_util_ratio: 0.0,
            peak_rss_bytes: rss,
            rss_scope: "shared_runner_high_water".to_string(),
            committed_logical_bytes: stranded_log,
            committed_physical_bytes: stranded_phys,
            compression_ratio: 1.0,
            theoretical_staging_logical_high_water: stranded_log,
            file_syncs: last_tel.file_syncs,
            dir_syncs: last_tel.dir_syncs,
            journal_writes: 0,
            linkat_backups: 0,
            restore_staging_bytes: 0,
            latency: dist,
            correctness_verified: true,
        });
    }

    for r in &results {
        println!(
            "BENCH {} | files={} in_B={} | med={:.2}ms p95={:.2}ms min={:.2}ms max={:.2}ms | {:.2} MiB/s | cpu={:.2}ms | rss={:.2}MiB({}) | cas_log={}B cas_phys={}B ratio={:.2}x | fsync={} dsync={} jw={}",
            r.id, r.file_count, r.input_bytes,
            r.latency.median_ms, r.latency.p95_ms, r.latency.min_ms, r.latency.max_ms,
            r.throughput_mibs, r.cpu_ms_median,
            r.peak_rss_bytes as f64 / (1024.0 * 1024.0), r.rss_scope,
            r.committed_logical_bytes, r.committed_physical_bytes, r.compression_ratio,
            r.file_syncs, r.dir_syncs, r.journal_writes
        );
    }

    if let Ok(json_path) = std::env::var("HEAV3NS_C007_BENCH_JSON") {
        let report = BenchmarkReport {
            schema_version: 1,
            profile: "release (opt-level=3, lto=thin, codegen-units=1)".to_string(),
            workloads: results,
        };
        fs::write(&json_path, serde_json::to_string_pretty(&report).unwrap()).unwrap();
        println!("WROTE_JSON={json_path}");
    }
}
