// [LAYER: CORE]
//! Helper structs & measurement routines for `c007_reconciled_bench`.
//! Reproducible Commission 007 (Post-011 Reconciled) Performance & Resource Benchmark Suite (`--ignored`).
//! Run:
//!   HEAV3NS_C007_BENCH_JSON=evidence/commission-007-post011/benchmark_raw_results.json \
//!   cargo test --release --test c007_reconciled_bench -- --ignored --nocapture --test-threads=1

use heav3ns_micro::domain::interfaces::IWorkspaceSnapshotCas;
use heav3ns_micro::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use heav3ns_micro::infrastructure::workspace_cas_codec::{
    max_staging_bytes_for, verify_blob_streaming,
};
use heav3ns_micro::infrastructure::workspace_cas_storage::{
    acquire_cas_lock, committed_cas_bytes_locked, load_manifests_with_paths,
};
use heav3ns_micro::infrastructure::workspace_cas_tx::cas_telemetry;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

#[cfg(unix)]
#[repr(C)]
pub(crate) struct Timeval {
    pub(crate) tv_sec: i64,
    pub(crate) tv_usec: i32,
}
#[cfg(unix)]
#[repr(C)]
pub(crate) struct Rusage {
    pub(crate) ru_utime: Timeval,
    pub(crate) ru_stime: Timeval,
    pub(crate) ru_maxrss: i64,
    pub(crate) _pad: [i64; 13],
}
#[cfg(unix)]
extern "C" {
    fn getrusage(who: i32, usage: *mut Rusage) -> i32;
}

#[cfg(unix)]
pub(crate) fn cpu_ms_and_rss() -> (f64, u64) {
    let mut ru = std::mem::MaybeUninit::<Rusage>::zeroed();
    unsafe {
        getrusage(0, ru.as_mut_ptr());
        let r = ru.assume_init();
        let cpu = (r.ru_utime.tv_sec as f64 + r.ru_stime.tv_sec as f64) * 1000.0
            + (r.ru_utime.tv_usec as f64 + r.ru_stime.tv_usec as f64) / 1000.0;
        (cpu, r.ru_maxrss.max(0) as u64)
    }
}

pub(crate) fn sha256_hex(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

pub(crate) fn prng_bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut s = seed ^ 0x9e37_79b9_7f4a_7c15;
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let b = s.to_le_bytes();
        out.extend_from_slice(&b[..(len - out.len()).min(8)]);
    }
    out
}

pub(crate) fn compressible_bytes(len: usize, seed: u64) -> Vec<u8> {
    let line = format!(
        "pub fn kernel_stream_cas_{seed}(idx: usize, acc: u64) -> u64 {{ acc.wrapping_mul(31).wrapping_add(idx as u64) }}\n"
    );
    let mut out = Vec::with_capacity(len);
    let mut counter = 0u64;
    while out.len() < len {
        let chunk = if counter % 16 == 0 {
            format!("// block {seed}:{counter}\n")
        } else {
            line.clone()
        };
        let take = (len - out.len()).min(chunk.len());
        out.extend_from_slice(&chunk.as_bytes()[..take]);
        counter += 1;
    }
    out
}

pub(crate) fn fresh_bench_ws(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!(
        "heav3ns-c007-bench-{tag}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    let ws = base.join("ws");
    fs::create_dir_all(&ws).unwrap();
    let probe = WorkspaceSnapshotCas::open(&ws);
    let cas_root = probe.cas_root().to_path_buf();
    let _ = fs::remove_dir_all(&cas_root);
    (base, ws, cas_root)
}

pub(crate) fn dir_logical_and_physical(dir: &Path, filter: impl Fn(&str) -> bool) -> (u64, u64, usize) {
    let mut logical = 0u64;
    let mut physical = 0u64;
    let mut count = 0usize;
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !filter(&name) {
                continue;
            }
            if let Ok(m) = e.metadata() {
                if m.is_file() {
                    logical = logical.saturating_add(m.len());
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::MetadataExt;
                        physical = physical.saturating_add(m.blocks().saturating_mul(512));
                    }
                    count += 1;
                }
            }
        }
    }
    (logical, physical, count)
}

pub(crate) fn cas_footprint(cas_root: &Path) -> (u64, u64, usize, usize) {
    let (blog, bphys, bcnt) =
        dir_logical_and_physical(&cas_root.join("blobs"), |n| !n.contains(".tmp."));
    let (mlog, mphys, mcnt) = dir_logical_and_physical(&cas_root.join("manifests"), |n| {
        n.ends_with(".json") && !n.starts_with(".tmp_")
    });
    let (_, _, tmps) = dir_logical_and_physical(&cas_root.join("blobs"), |n| n.contains(".tmp."));
    assert_eq!(tmps, 0, "benchmark left leaked temp blobs");
    (blog + mlog, bphys + mphys, bcnt, mcnt)
}

pub(crate) fn verify_workspace_and_cas(
    ws: &Path,
    cas_root: &Path,
    expected_hashes: &BTreeMap<String, String>,
) {
    for (rel, exp_sha) in expected_hashes {
        let actual = sha256_hex(&fs::read(ws.join(rel)).unwrap());
        assert_eq!(&actual, exp_sha, "restored file '{rel}' hash mismatch");
    }
    let manifests = load_manifests_with_paths(cas_root);
    assert!(!manifests.is_empty());
    let mut checked = std::collections::HashSet::new();
    for (_, m) in &manifests {
        for entry in m.files.values() {
            if checked.insert(entry.sha256.clone()) {
                verify_blob_streaming(
                    &cas_root.join("blobs").join(&entry.sha256),
                    &entry.sha256,
                    Some(entry.size),
                )
                .expect("committed CAS blob failed full streaming SHA-256 verification");
            }
        }
    }
    let mut cas = WorkspaceSnapshotCas::open(ws);
    let st1 = cas.reconcile().unwrap();
    let st2 = cas.reconcile().unwrap();
    assert_eq!(st1.tmp_blobs_removed, 0);
    assert_eq!(
        st2.tmp_blobs_removed + st2.orphan_blobs_removed + st2.tmp_manifests_removed,
        0
    );
    let lk = acquire_cas_lock(cas_root).unwrap();
    let (cas_log, _, _, _) = cas_footprint(cas_root);
    assert_eq!(committed_cas_bytes_locked(cas_root, &lk), cas_log);
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct LatencyDist {
    pub(crate) samples: usize,
    pub(crate) warmup_runs: usize,
    pub(crate) min_ms: f64,
    pub(crate) median_ms: f64,
    pub(crate) p95_ms: f64,
    pub(crate) max_ms: f64,
}

pub(crate) fn summarize_ms(mut vals: Vec<f64>, warmup_runs: usize) -> LatencyDist {
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = vals.len();
    let min_ms = vals[0];
    let max_ms = vals[n - 1];
    let median_ms = if n % 2 == 1 {
        vals[n / 2]
    } else {
        (vals[n / 2 - 1] + vals[n / 2]) / 2.0
    };
    let p95_idx = ((n as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(n - 1);
    LatencyDist {
        samples: n,
        warmup_runs,
        min_ms,
        median_ms,
        p95_ms: vals[p95_idx],
        max_ms,
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct WorkloadResult {
    pub(crate) id: String,
    pub(crate) operation: String,
    pub(crate) seed: u64,
    pub(crate) file_count: usize,
    pub(crate) input_bytes: u64,
    pub(crate) latency: LatencyDist,
    pub(crate) per_file_median_ms: f64,
    pub(crate) throughput_mibs: f64,
    pub(crate) cpu_ms_median: f64,
    pub(crate) cpu_util_ratio: f64,
    pub(crate) peak_rss_bytes: u64,
    pub(crate) rss_scope: String,
    pub(crate) committed_logical_bytes: u64,
    pub(crate) committed_physical_bytes: u64,
    pub(crate) compression_ratio: f64,
    pub(crate) theoretical_staging_logical_high_water: u64,
    pub(crate) file_syncs: u64,
    pub(crate) dir_syncs: u64,
    pub(crate) journal_writes: u64,
    pub(crate) linkat_backups: u64,
    pub(crate) restore_staging_bytes: u64,
    pub(crate) correctness_verified: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct BenchmarkReport {
    pub(crate) schema_version: u32,
    pub(crate) profile: String,
    pub(crate) workloads: Vec<WorkloadResult>,
}

pub(crate) fn populate_workspace(ws: &Path, specs: &[(String, Vec<u8>)]) -> BTreeMap<String, String> {
    let mut hashes = BTreeMap::new();
    for (rel, data) in specs {
        let p = ws.join(rel);
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(&p, data).unwrap();
        hashes.insert(rel.clone(), sha256_hex(data));
    }
    hashes
}

pub(crate) fn exact_batch_staging_peak(
    specs: &[(String, Vec<u8>)],
    cas_root: &Path,
    pre_committed_logical: u64,
) -> u64 {
    // Exact storage_accounting.md §2.2 sequential high-water:
    // H_logical,batch = B_committed + max(max_{k}(sum_{j<k} E_j + S_req(L_k)), sum(E_j) + M_json)
    let mut ordered: Vec<(&String, &Vec<u8>)> = specs.iter().map(|(r, d)| (r, d)).collect();
    ordered.sort_by(|a, b| a.0.cmp(b.0));
    let mut seen_sha = std::collections::HashSet::new();
    let mut running_staged = 0u64;
    let mut peak_stage = 0u64;
    for (_, data) in ordered {
        let sha = sha256_hex(data);
        if !seen_sha.insert(sha.clone()) {
            continue;
        }
        let e_j = fs::metadata(cas_root.join("blobs").join(&sha))
            .map(|m| m.len())
            .unwrap_or(0);
        peak_stage =
            peak_stage.max(running_staged.saturating_add(max_staging_bytes_for(data.len() as u64)));
        running_staged = running_staged.saturating_add(e_j);
    }
    let (m_json, _, _) = dir_logical_and_physical(&cas_root.join("manifests"), |n| {
        n.ends_with(".json") && !n.starts_with(".tmp_")
    });
    pre_committed_logical.saturating_add(peak_stage.max(running_staged.saturating_add(m_json)))
}

pub(crate) fn measure_ingest_and_restore(
    id_prefix: &str,
    seed: u64,
    specs: &[(String, Vec<u8>)],
    samples: usize,
    max_single_blob: u64,
    isolated_rss_mode: Option<&str>,
) -> (WorkloadResult, WorkloadResult) {
    let input_bytes: u64 = specs.iter().map(|(_, d)| d.len() as u64).sum();
    let file_count = specs.len();

    // Isolated child process Peak RSS measurement (parent writes fixtures to disk; child allocates ZERO fixture buffers!)
    let (iso_ingest_rss, iso_restore_rss) = if let Some(mode) = isolated_rss_mode {
        let exe = std::env::current_exe().unwrap();
        let (iso_base, iso_ws, iso_cas) = fresh_bench_ws(&format!("iso-pure-{mode}"));
        populate_workspace(&iso_ws, specs);

        let out_ing = Command::new(&exe)
            .args([
                "--exact",
                "c007_isolated_rss_worker",
                "--ignored",
                "--nocapture",
            ])
            .env("HEAV3NS_C007_ISO_WS", &iso_ws)
            .env("HEAV3NS_C007_ISO_PHASE", "ingest")
            .env("HEAV3NS_C007_ISO_MAX_SINGLE", max_single_blob.to_string())
            .output()
            .unwrap();
        assert!(
            out_ing.status.success(),
            "iso ingest failed: {}",
            String::from_utf8_lossy(&out_ing.stderr)
        );
        let s_ing = String::from_utf8_lossy(&out_ing.stdout);
        let ing_rss = s_ing
            .lines()
            .find_map(|l| l.strip_prefix("ISO_RSS_BYTES="))
            .and_then(|v| v.trim().parse::<u64>().ok())
            .expect("missing ISO_RSS_BYTES");
        let snap_id = s_ing
            .lines()
            .find_map(|l| l.strip_prefix("ISO_SNAP_ID="))
            .map(|v| v.trim().to_string())
            .expect("missing ISO_SNAP_ID");

        for (rel, _) in specs {
            fs::write(iso_ws.join(rel), b"x").unwrap();
        }
        let out_rst = Command::new(&exe)
            .args([
                "--exact",
                "c007_isolated_rss_worker",
                "--ignored",
                "--nocapture",
            ])
            .env("HEAV3NS_C007_ISO_WS", &iso_ws)
            .env("HEAV3NS_C007_ISO_PHASE", "restore")
            .env("HEAV3NS_C007_ISO_MAX_SINGLE", max_single_blob.to_string())
            .env("HEAV3NS_C007_ISO_SNAP", &snap_id)
            .output()
            .unwrap();
        assert!(
            out_rst.status.success(),
            "iso restore failed: {}",
            String::from_utf8_lossy(&out_rst.stderr)
        );
        let s_rst = String::from_utf8_lossy(&out_rst.stdout);
        let rst_rss = s_rst
            .lines()
            .find_map(|l| l.strip_prefix("ISO_RSS_BYTES="))
            .and_then(|v| v.trim().parse::<u64>().ok())
            .expect("missing ISO_RSS_BYTES");

        let _ = fs::remove_dir_all(&iso_base);
        let _ = fs::remove_dir_all(&iso_cas);
        (Some(ing_rss), Some(rst_rss))
    } else {
        (None, None)
    };

    let mut ing_walls = Vec::with_capacity(samples);
    let mut ing_cpus = Vec::with_capacity(samples);
    let mut rst_walls = Vec::with_capacity(samples);
    let mut rst_cpus = Vec::with_capacity(samples);
    let mut last_ing_tel = cas_telemetry::CasTelemetrySnapshot::default();
    let mut last_rst_tel = cas_telemetry::CasTelemetrySnapshot::default();
    let mut last_cas_log = 0u64;
    let mut last_cas_phys = 0u64;
    let mut last_stage_hw = 0u64;

    for run in 0..(samples + 1) {
        let (base, ws, cas_root) = fresh_bench_ws(&format!("{id_prefix}-r{run}"));
        let hashes = populate_workspace(&ws, specs);
        let mut cas = WorkspaceSnapshotCas::open(&ws).with_max_single_blob_bytes(max_single_blob);

        let (c0, _) = cpu_ms_and_rss();
        let t0_tel = cas_telemetry::snapshot();
        let t0 = Instant::now();
        let snap_id = cas.capture_snapshot("cold-ingest", 1).unwrap();
        let wall_ing = t0.elapsed().as_secs_f64() * 1000.0;
        let t1_tel = cas_telemetry::snapshot();
        let (c1, _) = cpu_ms_and_rss();

        let (cas_log, cas_phys, _, _) = cas_footprint(&cas_root);
        let stage_hw = exact_batch_staging_peak(specs, &cas_root, 0);
        if run > 0 {
            ing_walls.push(wall_ing);
            ing_cpus.push((c1 - c0).max(0.0));
            last_ing_tel = cas_telemetry::delta(t0_tel, t1_tel);
            last_cas_log = cas_log;
            last_cas_phys = cas_phys;
            last_stage_hw = stage_hw;
        }

        // Mutate every file to a distinct short payload before restore
        for (rel, _) in specs {
            fs::write(ws.join(rel), b"mutated-before-restore").unwrap();
        }
        let (rc0, _) = cpu_ms_and_rss();
        let rt0_tel = cas_telemetry::snapshot();
        let rt0 = Instant::now();
        cas.restore_full_snapshot(&snap_id).unwrap();
        let wall_rst = rt0.elapsed().as_secs_f64() * 1000.0;
        let rt1_tel = cas_telemetry::snapshot();
        let (rc1, _) = cpu_ms_and_rss();

        if run > 0 {
            rst_walls.push(wall_rst);
            rst_cpus.push((rc1 - rc0).max(0.0));
            last_rst_tel = cas_telemetry::delta(rt0_tel, rt1_tel);
        }

        // Correctness check strictly OUTSIDE timed section!
        if run == samples {
            verify_workspace_and_cas(&ws, &cas_root, &hashes);
        }
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    let (_, proc_rss) = cpu_ms_and_rss();
    let ing_dist = summarize_ms(ing_walls, 1);
    let rst_dist = summarize_ms(rst_walls, 1);
    let ing_cpu_med = summarize_ms(ing_cpus, 1).median_ms;
    let rst_cpu_med = summarize_ms(rst_cpus, 1).median_ms;
    let mib = input_bytes as f64 / (1024.0 * 1024.0);
    let comp_ratio = if last_cas_log > 0 {
        input_bytes as f64 / last_cas_log as f64
    } else {
        0.0
    };

    let ing_res = WorkloadResult {
        id: format!("{id_prefix}_ingest"),
        operation: "cold_ingest".to_string(),
        seed,
        file_count,
        input_bytes,
        per_file_median_ms: ing_dist.median_ms / file_count.max(1) as f64,
        throughput_mibs: mib / (ing_dist.median_ms / 1000.0),
        cpu_ms_median: ing_cpu_med,
        cpu_util_ratio: ing_cpu_med / ing_dist.median_ms.max(0.001),
        peak_rss_bytes: iso_ingest_rss.unwrap_or(proc_rss),
        rss_scope: if iso_ingest_rss.is_some() {
            "isolated_child_process"
        } else {
            "shared_runner_high_water"
        }
        .to_string(),
        committed_logical_bytes: last_cas_log,
        committed_physical_bytes: last_cas_phys,
        compression_ratio: comp_ratio,
        theoretical_staging_logical_high_water: last_stage_hw,
        file_syncs: last_ing_tel.file_syncs,
        dir_syncs: last_ing_tel.dir_syncs,
        journal_writes: last_ing_tel.journal_writes,
        linkat_backups: 0,
        restore_staging_bytes: 0,
        latency: ing_dist,
        correctness_verified: true,
    };

    let rst_res = WorkloadResult {
        id: format!("{id_prefix}_restore"),
        operation: "full_restore".to_string(),
        seed,
        file_count,
        input_bytes,
        per_file_median_ms: rst_dist.median_ms / file_count.max(1) as f64,
        throughput_mibs: mib / (rst_dist.median_ms / 1000.0),
        cpu_ms_median: rst_cpu_med,
        cpu_util_ratio: rst_cpu_med / rst_dist.median_ms.max(0.001),
        peak_rss_bytes: iso_restore_rss.unwrap_or(proc_rss),
        rss_scope: if iso_restore_rss.is_some() {
            "isolated_child_process"
        } else {
            "shared_runner_high_water"
        }
        .to_string(),
        committed_logical_bytes: last_cas_log,
        committed_physical_bytes: last_cas_phys,
        compression_ratio: comp_ratio,
        theoretical_staging_logical_high_water: input_bytes,
        file_syncs: last_rst_tel.file_syncs,
        dir_syncs: last_rst_tel.dir_syncs,
        journal_writes: last_rst_tel.journal_writes,
        linkat_backups: last_rst_tel.linkat_backups,
        restore_staging_bytes: last_rst_tel.staging_bytes,
        latency: rst_dist,
        correctness_verified: true,
    };
    (ing_res, rst_res)
}

