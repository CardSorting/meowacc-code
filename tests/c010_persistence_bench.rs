// [LAYER: CORE]
//! Reproducible Commission 010 Persistence & Synchronization Cost Benchmark (`--ignored`).
//! Run: `cargo test --release --test c010_persistence_bench -- --ignored --nocapture`
//! Every file_sync, dir_sync, journal_write, linkat_backup, and staging_bytes figure is measured
//! directly from atomic runtime telemetry (`workspace_cas_tx::cas_telemetry`), never hardcoded.

use heav3ns_micro::domain::interfaces::IWorkspaceSnapshotCas;
use heav3ns_micro::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use heav3ns_micro::infrastructure::workspace_cas_tx::cas_telemetry;
use heav3ns_micro::infrastructure::workspace_fs_confined::ConfinedWorkspaceDir;
use heav3ns_micro::infrastructure::workspace_restore_tx::{
    persist_restore_tx_journal, recover_restore_tx_journal, DestinationInventoryEntry,
    RestoreTxJournal, RestoreTxState, RESTORE_TX_JOURNAL_VERSION,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::sync::Arc;
use std::time::Instant;

#[cfg(unix)]
#[repr(C)]
struct Timeval {
    tv_sec: i64,
    tv_usec: i32,
}
#[cfg(unix)]
#[repr(C)]
struct Rusage {
    ru_utime: Timeval,
    ru_stime: Timeval,
    ru_maxrss: i64,
    _pad: [i64; 13],
}
#[cfg(unix)]
extern "C" {
    fn getrusage(who: i32, usage: *mut Rusage) -> i32;
}
#[cfg(unix)]
fn cpu_ms_and_rss() -> (f64, i64) {
    let mut ru = std::mem::MaybeUninit::<Rusage>::zeroed();
    unsafe {
        getrusage(0, ru.as_mut_ptr());
        let r = ru.assume_init();
        let cpu = (r.ru_utime.tv_sec as f64 + r.ru_stime.tv_sec as f64) * 1000.0
            + (r.ru_utime.tv_usec as f64 + r.ru_stime.tv_usec as f64) / 1000.0;
        (cpu, r.ru_maxrss)
    }
}

fn sha256_hex(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

fn pseudo_random(len: usize, seed: u64) -> Vec<u8> {
    let mut s = seed ^ 0x9e37_79b9_7f4a_7c15;
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let b = s.to_le_bytes();
        let take = (len - out.len()).min(8);
        out.extend_from_slice(&b[..take]);
    }
    out
}

#[test]
#[ignore]
fn run_c010_persistence_benchmarks() {
    let base = std::env::temp_dir().join(format!("heav3ns-c010-bench-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);

    // 1. Large-file workload: 16 x 1 MiB (8 compressible + 8 incompressible)
    let ws_lg = base.join("ws_lg");
    fs::create_dir_all(&ws_lg).unwrap();
    let probe_lg = WorkspaceSnapshotCas::open(&ws_lg);
    let cas_lg = probe_lg.cas_root().to_path_buf();
    let _ = fs::remove_dir_all(&cas_lg);
    drop(probe_lg);
    for i in 0..8usize {
        fs::write(
            ws_lg.join(format!("c_{i:02}.rs")),
            format!("fn f{i:02}(x: u64) -> u64 {{ x ^ {i} }}\n").repeat(32_768),
        )
        .unwrap();
    }
    for i in 0..8usize {
        fs::write(
            ws_lg.join(format!("r_{i:02}.bin")),
            pseudo_random(1024 * 1024, 500 + i as u64),
        )
        .unwrap();
    }
    let mut cas = WorkspaceSnapshotCas::open(&ws_lg);
    let m0 = cas_telemetry::snapshot();
    let (c0, _) = cpu_ms_and_rss();
    let t0 = Instant::now();
    let s_lg = cas.capture_snapshot("lg-cold", 0).unwrap();
    let w_cold = t0.elapsed().as_secs_f64() * 1000.0;
    let (c1, rss1) = cpu_ms_and_rss();
    let d0 = cas_telemetry::delta(m0, cas_telemetry::snapshot());
    println!(
        "C010_16M_COLD_INGEST wall_ms={w_cold:.2} cpu_ms={:.2} mibs={:.2} rss_bytes={rss1} file_syncs={} dir_syncs={}",
        c1 - c0, 16.0 / (w_cold / 1000.0), d0.file_syncs, d0.dir_syncs
    );

    // Warm 94% dedup (modify 1 of 16 files)
    fs::write(ws_lg.join("c_00.rs"), "fn edited() {}\n".repeat(60_000)).unwrap();
    let m1 = cas_telemetry::snapshot();
    let (c2, _) = cpu_ms_and_rss();
    let t1 = Instant::now();
    let _s_warm = cas.capture_snapshot("lg-warm", 1).unwrap();
    let w_warm = t1.elapsed().as_secs_f64() * 1000.0;
    let (c3, _) = cpu_ms_and_rss();
    let d1 = cas_telemetry::delta(m1, cas_telemetry::snapshot());
    println!(
        "C010_16M_WARM94_INGEST wall_ms={w_warm:.2} cpu_ms={:.2} mibs={:.2} file_syncs={} dir_syncs={}",
        c3 - c2, 16.0 / (w_warm / 1000.0), d1.file_syncs, d1.dir_syncs
    );

    // Large-file restore (all 16 overwritten)
    for i in 0..8usize {
        fs::write(ws_lg.join(format!("c_{i:02}.rs")), b"old").unwrap();
    }
    for i in 0..8usize {
        fs::write(ws_lg.join(format!("r_{i:02}.bin")), b"old").unwrap();
    }
    let m2 = cas_telemetry::snapshot();
    let (c4, _) = cpu_ms_and_rss();
    let t2 = Instant::now();
    cas.restore_full_snapshot(&s_lg).unwrap();
    let w_rest_lg = t2.elapsed().as_secs_f64() * 1000.0;
    let (c5, rss2) = cpu_ms_and_rss();
    let d2 = cas_telemetry::delta(m2, cas_telemetry::snapshot());
    println!(
        "C010_16M_LARGE_RESTORE wall_ms={w_rest_lg:.2} cpu_ms={:.2} mibs={:.2} rss_bytes={rss2} file_syncs={} dir_syncs={} journal_writes={} linkat_backups={} staging_bytes={}",
        c5 - c4, 16.0 / (w_rest_lg / 1000.0), d2.file_syncs, d2.dir_syncs, d2.journal_writes, d2.linkat_backups, d2.staging_bytes
    );

    // 2. Small-file workload: 200 x 4 KiB
    let ws_sm = base.join("ws_sm");
    fs::create_dir_all(&ws_sm).unwrap();
    let probe_sm = WorkspaceSnapshotCas::open(&ws_sm);
    let cas_sm = probe_sm.cas_root().to_path_buf();
    let _ = fs::remove_dir_all(&cas_sm);
    drop(probe_sm);
    for i in 0..200usize {
        fs::write(
            ws_sm.join(format!("sm_{i:03}.txt")),
            format!("small-file-{i:03}-content-line\n").repeat(140),
        )
        .unwrap();
    }
    let mut cas_small = WorkspaceSnapshotCas::open(&ws_sm);
    let m3 = cas_telemetry::snapshot();
    let t3 = Instant::now();
    let s_sm = cas_small.capture_snapshot("sm-cold", 0).unwrap();
    let w_sm_cap = t3.elapsed().as_secs_f64() * 1000.0;
    let d3 = cas_telemetry::delta(m3, cas_telemetry::snapshot());
    for i in 0..200usize {
        fs::write(ws_sm.join(format!("sm_{i:03}.txt")), b"x").unwrap();
    }
    let m4 = cas_telemetry::snapshot();
    let (c6, _) = cpu_ms_and_rss();
    let t4 = Instant::now();
    cas_small.restore_full_snapshot(&s_sm).unwrap();
    let w_sm_rest = t4.elapsed().as_secs_f64() * 1000.0;
    let (c7, _) = cpu_ms_and_rss();
    let d4 = cas_telemetry::delta(m4, cas_telemetry::snapshot());
    println!(
        "C010_200X4K_SMALL_INGEST wall_ms={w_sm_cap:.2} files=200 file_syncs={} dir_syncs={}",
        d3.file_syncs, d3.dir_syncs
    );
    println!(
        "C010_200X4K_SMALL_RESTORE wall_ms={w_sm_rest:.2} cpu_ms={:.2} files=200 file_syncs={} dir_syncs={} journal_writes={} linkat_backups={} staging_bytes={}",
        c7 - c6, d4.file_syncs, d4.dir_syncs, d4.journal_writes, d4.linkat_backups, d4.staging_bytes
    );

    // 3. Recovery duration by transaction size: 5, 20, 100 files (Publishing -> RollingBack)
    let root_id = ConfinedWorkspaceDir::open(&ws_sm).unwrap().root_id();
    for n in [5usize, 20, 100] {
        let mut entries = Vec::with_capacity(n);
        for i in 0..n {
            let old = format!("old-rec-{n}-{i}").into_bytes();
            let new = format!("new-rec-{n}-{i}").into_bytes();
            let rel = format!("rec_{n}_{i:03}.txt");
            let bak = format!(".bak{n}_{i:03}.heav3ns-cas-tmp-1-1-{i}");
            let stg = format!(".stg{n}_{i:03}.heav3ns-cas-tmp-1-1-{i}");
            fs::write(ws_sm.join(&bak), &old).unwrap();
            fs::write(ws_sm.join(&rel), &new).unwrap();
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
        let j = RestoreTxJournal {
            version: RESTORE_TX_JOURNAL_VERSION,
            tx_id: format!("rec-bench-{n}"),
            workspace_root: ws_sm.clone(),
            root_id,
            state: RestoreTxState::Publishing,
            entries,
            created_dirs: Vec::new(),
        };
        persist_restore_tx_journal(&cas_sm, &j).unwrap();
        let mr = cas_telemetry::snapshot();
        let tr = Instant::now();
        let actions = recover_restore_tx_journal(&cas_sm, None).unwrap();
        let rec_ms = tr.elapsed().as_secs_f64() * 1000.0;
        let dr = cas_telemetry::delta(mr, cas_telemetry::snapshot());
        println!(
            "C010_RECOVERY_N{n} wall_ms={rec_ms:.2} actions={actions} file_syncs={} dir_syncs={} journal_writes={}",
            dr.file_syncs, dr.dir_syncs, dr.journal_writes
        );
    }

    // 4. Recovery no-op scan cost
    let ts = Instant::now();
    for _ in 0..1000 {
        assert_eq!(recover_restore_tx_journal(&cas_sm, None).unwrap(), 0);
    }
    let scan_us = (ts.elapsed().as_secs_f64() * 1_000_000.0) / 1000.0;
    println!("C010_RECOVERY_NOOP_SCAN avg_us={scan_us:.1}");

    // 5. Concurrent cooperating reader throughput (4 threads x 250 reads = 1000 reads under LOCK_SH)
    let ws_arc = Arc::new(ws_sm.clone());
    let tc = Instant::now();
    let mut handles = Vec::new();
    for _ in 0..4 {
        let w = Arc::clone(&ws_arc);
        handles.push(std::thread::spawn(move || {
            let reader = WorkspaceSnapshotCas::open(&w);
            let mut max_us = 0.0f64;
            for _ in 0..250 {
                let t = Instant::now();
                let _ = reader
                    .read_transaction(|c| c.read_regular_file_bounded("sm_000.txt", 64 * 1024))
                    .unwrap();
                max_us = max_us.max(t.elapsed().as_secs_f64() * 1_000_000.0);
            }
            max_us
        }));
    }
    let mut worst_us = 0.0f64;
    for h in handles {
        worst_us = worst_us.max(h.join().unwrap());
    }
    let conc_ms = tc.elapsed().as_secs_f64() * 1000.0;
    println!(
        "C010_CONCURRENT_4T_READ_TX total_reads=1000 wall_ms={conc_ms:.2} reads_per_sec={:.1} max_latency_us={worst_us:.1}",
        1000.0 / (conc_ms / 1000.0)
    );

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_lg);
    let _ = fs::remove_dir_all(&cas_sm);
}
