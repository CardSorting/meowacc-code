// [LAYER: CORE]
use heav3ns_micro::domain::interfaces::IWorkspaceSnapshotCas;
use heav3ns_micro::domain::types::tick_result::TurnReceipt;
use heav3ns_micro::domain::ProviderTokenUsage;
use heav3ns_micro::infrastructure::vfs_store::SessionVfs;
use heav3ns_micro::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use heav3ns_micro::infrastructure::workspace_cas_tx::cas_telemetry;
use heav3ns_micro::infrastructure::workspace_fs_confined::ConfinedWorkspaceDir;
use heav3ns_micro::infrastructure::workspace_restore_tx::{
    persist_restore_tx_journal, DestinationInventoryEntry, RestoreTxJournal, RestoreTxState,
    RESTORE_TX_JOURNAL_VERSION,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn bench_ws(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let base =
        std::env::temp_dir().join(format!("heav3ns-c011-bench-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let ws = base.join("ws");
    fs::create_dir_all(&ws).unwrap();
    let probe = WorkspaceSnapshotCas::open(&ws);
    let cas_root = probe.cas_root().to_path_buf();
    let _ = fs::remove_dir_all(&cas_root);
    (base, ws, cas_root)
}

fn sha256_hex(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

fn open_fd_count() -> usize {
    fs::read_dir("/dev/fd").map(|rd| rd.count()).unwrap_or(0)
}

#[cfg(unix)]
fn peak_rss_kib() -> u64 {
    #[repr(C)]
    struct Timeval {
        tv_sec: i64,
        tv_usec: i64,
    }
    #[repr(C)]
    struct Rusage {
        ru_utime: Timeval,
        ru_stime: Timeval,
        ru_maxrss: i64,
        ru_ixrss: i64,
        ru_idrss: i64,
        ru_isrss: i64,
        ru_minflt: i64,
        ru_majflt: i64,
        ru_nswap: i64,
        ru_inblock: i64,
        ru_oublock: i64,
        ru_msgsnd: i64,
        ru_msgrcv: i64,
        ru_nsignals: i64,
        ru_nvcsw: i64,
        ru_nivcsw: i64,
    }
    extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }
    let mut ru = std::mem::MaybeUninit::<Rusage>::zeroed();
    if unsafe { getrusage(0, ru.as_mut_ptr()) } == 0 {
        let rss = unsafe { ru.assume_init().ru_maxrss } as u64;
        #[cfg(target_os = "macos")]
        {
            rss / 1024
        }
        #[cfg(not(target_os = "macos"))]
        {
            rss
        }
    } else {
        0
    }
}

fn make_receipt(turn: u64, before: Option<String>, after: Option<String>) -> TurnReceipt {
    TurnReceipt {
        schema: "heav3ns.receipt/v1".into(),
        turn_id: format!("turn-{turn}"),
        frame_index: turn,
        timestamp_ms: turn,
        provider: "bench".into(),
        model: "bench".into(),
        posture: "auto".into(),
        outcome: "completed".into(),
        duration_ms: 1,
        usage: ProviderTokenUsage::default(),
        billing_display: "0".into(),
        billing_kind: "free".into(),
        estimated_usd: None,
        prefix_hash: "h".into(),
        prefix_status: "ok".into(),
        snapshot_before: before,
        snapshot_after: after,
        file_changes: vec![],
        commands: vec![],
        approvals: vec![],
        tools_run: 0,
        not_recorded: vec![],
        claim_ceiling: vec![],
        ci_gate: None,
        orchestration: None,
        diagnostics: None,
    }
}

fn plant_pending_journal(ws: &Path, cas_root: &Path, state: RestoreTxState, count: usize) {
    let root_id = ConfinedWorkspaceDir::open(ws).unwrap().root_id();
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let rel = format!("file_{i:02}.txt");
        let old_b = format!("OLD-DATA-{i}-{}", "x".repeat(2048)).into_bytes();
        let new_b = format!("NEW-DATA-{i}-{}", "y".repeat(2048)).into_bytes();
        let stg = format!(".stg.heav3ns-cas-tmp-b-1-{i}");
        let bak = format!(".bak.heav3ns-cas-tmp-b-2-{i}");
        fs::write(
            ws.join(&rel),
            if state == RestoreTxState::Staged {
                &old_b
            } else {
                &new_b
            },
        )
        .unwrap();
        if state != RestoreTxState::Committed {
            fs::write(ws.join(&stg), &new_b).unwrap();
        }
        if state != RestoreTxState::Staged {
            fs::write(ws.join(&bak), &old_b).unwrap();
        }
        entries.push(DestinationInventoryEntry {
            rel_path: rel,
            expected_old_sha256: Some(sha256_hex(&old_b)),
            expected_old_size: Some(old_b.len() as u64),
            expected_old_was_dir: false,
            target_sha256: Some(sha256_hex(&new_b)),
            target_size: Some(new_b.len() as u64),
            staged_tmp_rel: Some(stg),
            backup_tmp_rel: Some(bak),
        });
    }
    let j = RestoreTxJournal {
        version: RESTORE_TX_JOURNAL_VERSION,
        tx_id: format!("bench-{state:?}"),
        workspace_root: ws.to_path_buf(),
        root_id,
        state,
        entries,
        created_dirs: vec![],
    };
    persist_restore_tx_journal(cas_root, &j).unwrap();
}

#[test]
#[ignore]
fn bench_c011_cross_kernel_composition_release() {
    println!("=== COMMISSION 011 CROSS-KERNEL COMPOSITION BENCHMARK (RELEASE) ===");
    println!(
        "open_fds_start={} peak_rss_kib_start={}",
        open_fd_count(),
        peak_rss_kib()
    );

    // 1. Startup + Full Recovery across pending tx classes (20 files each)
    for (label, state) in [
        ("startup_recover_Staged_20f", RestoreTxState::Staged),
        ("startup_recover_Publishing_20f", RestoreTxState::Publishing),
        ("startup_recover_Committed_20f", RestoreTxState::Committed),
    ] {
        let (base, ws, cas_root) = bench_ws(label);
        let _ = WorkspaceSnapshotCas::open(&ws);
        plant_pending_journal(&ws, &cas_root, state, 20);
        let tel0 = cas_telemetry::snapshot();
        let t0 = Instant::now();
        let _reopened = WorkspaceSnapshotCas::open(&ws);
        let dt = t0.elapsed();
        let d = cas_telemetry::delta(tel0, cas_telemetry::snapshot());
        println!(
            "{label}: wall_ms={:.3} file_syncs={} dir_syncs={} journal_writes={}",
            dt.as_secs_f64() * 1000.0,
            d.file_syncs,
            d.dir_syncs,
            d.journal_writes
        );
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // 2. Concurrent Recovery + Admission contention
    {
        let (base, ws, cas_root) = bench_ws("conc-rec-admit");
        let _ = WorkspaceSnapshotCas::open(&ws);
        plant_pending_journal(&ws, &cas_root, RestoreTxState::Publishing, 16);
        let tel0 = cas_telemetry::snapshot();
        let t0 = Instant::now();
        let ws1 = ws.clone();
        let ws2 = ws.clone();
        let h1 = std::thread::spawn(move || {
            let mut c = WorkspaceSnapshotCas::open(&ws1);
            c.reconcile().unwrap();
        });
        let h2 = std::thread::spawn(move || {
            let mut c = WorkspaceSnapshotCas::open(&ws2);
            c.capture_snapshot("post-rec", 1).unwrap();
        });
        h1.join().unwrap();
        h2.join().unwrap();
        let dt = t0.elapsed();
        let d = cas_telemetry::delta(tel0, cas_telemetry::snapshot());
        println!(
            "concurrent_recovery_and_admission_16f: wall_ms={:.3} file_syncs={} dir_syncs={} journal_writes={}",
            dt.as_secs_f64() * 1000.0, d.file_syncs, d.dir_syncs, d.journal_writes
        );
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // 3. GC & Eviction under snapshot creation (45 snapshots triggering cap eviction + GC)
    {
        let (base, ws, cas_root) = bench_ws("gc-evict-45");
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        let tel0 = cas_telemetry::snapshot();
        let t0 = Instant::now();
        for i in 0..45u64 {
            let payload: Vec<u8> = (0..8192usize)
                .map(|j| ((j.wrapping_mul(29) ^ (i as usize * 97)) & 0xff) as u8)
                .collect();
            fs::write(ws.join("rolling.bin"), &payload).unwrap();
            cas.capture_snapshot(&format!("s{i}"), i).unwrap();
        }
        let dt = t0.elapsed();
        let d = cas_telemetry::delta(tel0, cas_telemetry::snapshot());
        println!(
            "gc_eviction_under_45_captures_8KiB: wall_ms={:.3} ms_per_snap={:.3} file_syncs={} dir_syncs={}",
            dt.as_secs_f64() * 1000.0, dt.as_secs_f64() * 1000.0 / 45.0, d.file_syncs, d.dir_syncs
        );
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // 4. Restore with 4 contending cooperating readers (lock wait latency + zero mixed gen)
    {
        let (base, ws, cas_root) = bench_ws("restore-readers");
        for i in 0..20 {
            fs::write(
                ws.join(format!("r_{i:02}.txt")),
                format!("GEN-A-{i}-{}", "a".repeat(4096)),
            )
            .unwrap();
        }
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        let s_a = cas.capture_snapshot("ga", 0).unwrap();
        for i in 0..20 {
            fs::write(
                ws.join(format!("r_{i:02}.txt")),
                format!("GEN-B-{i}-{}", "b".repeat(4096)),
            )
            .unwrap();
        }
        let s_b = cas.capture_snapshot("gb", 1).unwrap();

        let done = Arc::new(AtomicBool::new(false));
        let wait_samples_us = Arc::new(Mutex::new(Vec::<u64>::new()));
        let mut readers = Vec::new();
        for _ in 0..4 {
            let ws_r = ws.clone();
            let done_r = Arc::clone(&done);
            let samples_r = Arc::clone(&wait_samples_us);
            readers.push(std::thread::spawn(move || {
                let rcas = WorkspaceSnapshotCas::open(&ws_r);
                let mut reads = 0u64;
                while !done_r.load(Ordering::Relaxed) {
                    let rt0 = Instant::now();
                    let ok = rcas
                        .read_transaction(|c| {
                            let b0 = c
                                .read_regular_file_bounded("r_00.txt", 8192)?
                                .unwrap_or_default();
                            let b19 = c
                                .read_regular_file_bounded("r_19.txt", 8192)?
                                .unwrap_or_default();
                            Ok(b0.starts_with(b"GEN-A") == b19.starts_with(b"GEN-A"))
                        })
                        .unwrap();
                    assert!(ok, "reader observed mixed generation!");
                    samples_r
                        .lock()
                        .unwrap()
                        .push(rt0.elapsed().as_micros() as u64);
                    reads += 1;
                }
                reads
            }));
        }
        let tel0 = cas_telemetry::snapshot();
        let t0 = Instant::now();
        for iter in 0..10 {
            cas.restore_full_snapshot(if iter % 2 == 0 { &s_a } else { &s_b })
                .unwrap();
        }
        let dt = t0.elapsed();
        done.store(true, Ordering::Relaxed);
        let total_reads: u64 = readers.into_iter().map(|h| h.join().unwrap()).sum();
        let d = cas_telemetry::delta(tel0, cas_telemetry::snapshot());
        let mut samps = wait_samples_us.lock().unwrap().clone();
        samps.sort_unstable();
        let avg_us = if samps.is_empty() {
            0.0
        } else {
            samps.iter().sum::<u64>() as f64 / samps.len() as f64
        };
        let p95_us = samps.get((samps.len() * 95) / 100).copied().unwrap_or(0);
        println!(
            "restore_10x20f_with_4_readers: wall_ms={:.3} ms_per_restore={:.3} reader_txs={} reader_avg_us={:.1} reader_p95_us={} file_syncs={} dir_syncs={} linkat_backups={}",
            dt.as_secs_f64() * 1000.0, dt.as_secs_f64() * 1000.0 / 10.0, total_reads, avg_us, p95_us, d.file_syncs, d.dir_syncs, d.linkat_backups
        );
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // 5. Combined Turn + VFS /commit + CAS + Diff + Receipt Overhead
    {
        let (base, ws, cas_root) = bench_ws("combined-turn");
        for i in 0..20 {
            fs::write(
                ws.join(format!("m_{i:02}.rs")),
                format!("pub fn f{i}() -> u64 {{ {i} }}\n"),
            )
            .unwrap();
        }
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        let mut vfs = SessionVfs::new();
        let tel0 = cas_telemetry::snapshot();
        let t0 = Instant::now();
        for turn in 1..=10u64 {
            let pre = cas.capture_snapshot("pre-turn", turn).unwrap();
            vfs.stage_write(
                "m_00.rs",
                format!("pub fn f0() -> u64 {{ {turn} }}\n"),
                None,
            );
            let _ = cas
                .execute_under_exclusive_lock(|_| vfs.commit_all_in(&ws))
                .unwrap();
            let post = cas.capture_snapshot("post-turn", turn).unwrap();
            let _ = cas.diff_between(&pre, Some(&post)).unwrap();
            cas.append_turn_receipt(&make_receipt(turn, Some(pre), Some(post)));
        }
        let dt = t0.elapsed();
        let d = cas_telemetry::delta(tel0, cas_telemetry::snapshot());
        println!(
            "combined_10_turns_vfs_cas_diff_receipt: wall_ms={:.3} ms_per_turn={:.3} file_syncs={} dir_syncs={}",
            dt.as_secs_f64() * 1000.0, dt.as_secs_f64() * 1000.0 / 10.0, d.file_syncs, d.dir_syncs
        );
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // 6. Workload Matrix: small (20x2KiB), large (4x512KiB), high-dedup (95%), low-dedup (0%)
    for (name, count, sz, mutate_n, compressible) in [
        (
            "workload_small_20x2KiB",
            20usize,
            2 * 1024usize,
            20usize,
            true,
        ),
        (
            "workload_large_4x512KiB",
            4usize,
            512 * 1024usize,
            4usize,
            false,
        ),
        (
            "workload_high_dedup_20x16KiB_95pct",
            20usize,
            16 * 1024usize,
            1usize,
            true,
        ),
        (
            "workload_low_dedup_20x16KiB_0pct",
            20usize,
            16 * 1024usize,
            20usize,
            false,
        ),
    ] {
        let (base, ws, cas_root) = bench_ws(name);
        for i in 0..count {
            let data: Vec<u8> = if compressible {
                vec![b'A' + (i % 26) as u8; sz]
            } else {
                (0..sz)
                    .map(|j| ((j.wrapping_mul(31) ^ (i * 131)) & 0xff) as u8)
                    .collect()
            };
            fs::write(ws.join(format!("w_{i:02}.bin")), &data).unwrap();
        }
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        let s0 = cas.capture_snapshot("w0", 0).unwrap();
        for i in 0..mutate_n {
            let data: Vec<u8> = if compressible {
                vec![b'Z' - (i % 26) as u8; sz]
            } else {
                (0..sz)
                    .map(|j| ((j.wrapping_mul(97) ^ (i * 257 + 17)) & 0xff) as u8)
                    .collect()
            };
            fs::write(ws.join(format!("w_{i:02}.bin")), &data).unwrap();
        }
        let tel0 = cas_telemetry::snapshot();
        let t_cap = Instant::now();
        let _s1 = cas.capture_snapshot("w1", 1).unwrap();
        let cap_ms = t_cap.elapsed().as_secs_f64() * 1000.0;
        let t_res = Instant::now();
        cas.restore_full_snapshot(&s0).unwrap();
        let res_ms = t_res.elapsed().as_secs_f64() * 1000.0;
        let d = cas_telemetry::delta(tel0, cas_telemetry::snapshot());
        println!(
            "{name}: capture_ms={cap_ms:.3} restore_ms={res_ms:.3} file_syncs={} dir_syncs={} staging_bytes={}",
            d.file_syncs, d.dir_syncs, d.staging_bytes
        );
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    println!(
        "open_fds_end={} peak_rss_kib_end={}",
        open_fd_count(),
        peak_rss_kib()
    );
}
