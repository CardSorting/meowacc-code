// [LAYER: CORE]
use crate::domain::interfaces::IWorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas_codec::{
    max_staging_bytes_for, verify_blob_streaming, CAS_ENCODING_COMPRESSED, CAS_ENCODING_RAW,
    CAS_HEADER_LEN,
};
use crate::infrastructure::workspace_cas_storage::{
    acquire_cas_lock, committed_cas_bytes_locked, load_manifests_with_paths,
};
use crate::infrastructure::workspace_cas_tx::fault_injection::{arm_fault, arm_hook};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

fn fresh_c007_ws(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!(
        "heav3ns-c007-p11-{tag}-{}-{id}",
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

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn prng_bytes(len: usize, seed: u64) -> Vec<u8> {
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

fn measure_dir_logical_and_physical(
    dir: &Path,
    filter: impl Fn(&str) -> bool,
) -> (u64, u64, usize) {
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

fn assert_c007_fixed_point(ws: &Path, cas_root: &Path, label: &str) {
    let mut cas = WorkspaceSnapshotCas::open(ws);
    let _ = cas.reconcile().unwrap();
    let (log1, phys1, blobs1) =
        measure_dir_logical_and_physical(&cas_root.join("blobs"), |n| !n.contains(".tmp."));
    let (_, _, tmps1) =
        measure_dir_logical_and_physical(&cas_root.join("blobs"), |n| n.contains(".tmp."));
    assert_eq!(tmps1, 0, "{label}: leaked blob temps after reconcile");
    let st2 = cas.reconcile().unwrap();
    assert_eq!(st2.tmp_blobs_removed, 0);
    assert_eq!(st2.tmp_manifests_removed, 0);
    assert_eq!(st2.tmp_restore_files_removed, 0);
    assert_eq!(st2.orphan_blobs_removed, 0);
    let (log2, phys2, blobs2) =
        measure_dir_logical_and_physical(&cas_root.join("blobs"), |n| !n.contains(".tmp."));
    assert_eq!(
        (log1, phys1, blobs1),
        (log2, phys2, blobs2),
        "{label}: recover(recover(s)) != recover(s)"
    );
    let lk = acquire_cas_lock(cas_root).unwrap();
    let committed = committed_cas_bytes_locked(cas_root, &lk);
    let (mlog, mphys, mcnt) = measure_dir_logical_and_physical(&cas_root.join("manifests"), |n| {
        n.ends_with(".json") && !n.starts_with(".tmp_")
    });
    assert_eq!(
        committed,
        log1 + mlog,
        "{label}: committed_cas_bytes_locked mismatch"
    );
    println!(
        "C007_P11_{label}: OK blobs={blobs1} manifests={mcnt} logical_bytes={} physical_bytes={}",
        log1 + mlog,
        phys1 + mphys
    );
}

// =============================================================================
// SUBPROCESS SIGKILL ENTRY FOR R1 ACTIVE DUAL-STAGING CRASH PROOF
// =============================================================================
#[test]
#[ignore]
fn c007_post011_sigkill_worker_entry() {
    let ws = PathBuf::from(std::env::var("HEAV3NS_C07P_WS").unwrap());
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let _ = cas.capture_snapshot("sigkill-dual-stage", 1);
}

// =============================================================================
// R1 — TRANSIENT STAGING-DISK HIGH-WATER, ADMISSION, PHYSICAL BLOCKS & SIGKILL
// =============================================================================
#[test]
fn test_c007_r1_staging_high_water_admission_physical_and_sigkill() {
    let (base, ws, cas_root) = fresh_c007_ws("r1-staging");

    // 1. Direct live measurement of coexisting .raw + .z logical & APFS physical bytes during dual-staging
    let rand_256k = prng_bytes(256 * 1024, 101);
    let comp_256k = "pub fn deterministic_cas_payload() -> u64 { 0xdeadbeef }\n"
        .repeat(4800)
        .into_bytes();
    fs::write(ws.join("rand_256k.bin"), &rand_256k).unwrap();
    fs::write(ws.join("comp_256k.rs"), &comp_256k).unwrap();

    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let observed = Arc::new(Mutex::new(Vec::<(u64, u64, usize)>::new()));
    let obs_c = Arc::clone(&observed);
    let blobs_dir = cas_root.join("blobs");
    let blobs_c = blobs_dir.clone();
    // Hook codec_finalize (hit 1 = first >64KiB file right when BOTH .raw and .z are written and flushed!)
    let _hook = arm_hook("codec_finalize", 1, move || {
        let m = measure_dir_logical_and_physical(&blobs_c, |n| n.contains(".tmp."));
        obs_c.lock().unwrap().push(m);
    });
    let s0 = cas.capture_snapshot("r1-live", 0).unwrap();
    drop(_hook);
    let snap = observed.lock().unwrap().clone();
    assert_eq!(
        snap.len(),
        1,
        "must observe dual-staging peak at codec_finalize"
    );
    let (peak_log, peak_phys, tmp_cnt) = snap[0];
    assert_eq!(
        tmp_cnt, 2,
        "R1: both .raw and .z MUST coexist at codec_finalize"
    );
    let bound_max = max_staging_bytes_for(rand_256k.len().max(comp_256k.len()) as u64);
    assert!(
        peak_log <= bound_max,
        "observed logical staging {peak_log} exceeded analytical bound {bound_max}"
    );
    println!(
        "C007_R1_DUAL_STAGE_PEAK: tmp_files={tmp_cnt} logical_bytes={peak_log} bound_bytes={bound_max} physical_bytes={peak_phys}"
    );
    // After commit, 0 staging temps remain
    let (_, _, post_tmps) = measure_dir_logical_and_physical(&blobs_dir, |n| n.contains(".tmp."));
    assert_eq!(post_tmps, 0);
    assert!(!s0.is_empty());

    // 2. Tight admission boundary: raw_limit fits, raw_limit + comp_limit does NOT -> rejected BEFORE creating any temp!
    let (b2, ws2, cr2) = fresh_c007_ws("r1-tight-admission");
    let big_200k = prng_bytes(200 * 1024, 202);
    fs::write(ws2.join("big.bin"), &big_200k).unwrap();
    let raw_only_budget = (CAS_HEADER_LEN as u64) + (big_200k.len() as u64) + 10_000;
    assert!(raw_only_budget < max_staging_bytes_for(big_200k.len() as u64));
    let mut cas_tight = WorkspaceSnapshotCas::open(&ws2).with_max_cas_bytes(raw_only_budget);
    let err = cas_tight
        .capture_snapshot("too-tight", 1)
        .expect_err("dual-staging budget must reject pre-write");
    assert!(err.contains("CAS_BUDGET_EXCEEDED"), "got: {err}");
    let (_, _, leaked) =
        measure_dir_logical_and_physical(&cr2.join("blobs"), |n| n.contains(".tmp."));
    assert_eq!(leaked, 0, "rejected dual-staging must leave 0 temp files");
    let _ = fs::remove_dir_all(&b2);
    let _ = fs::remove_dir_all(&cr2);

    // 3. Real OS subprocess SIGKILL right at codec_finalize while BOTH .raw and .z coexist on disk!
    let (b3, ws3, cr3) = fresh_c007_ws("r1-sigkill-dual");
    fs::write(ws3.join("base.txt"), b"baseline").unwrap();
    let mut cas3 = WorkspaceSnapshotCas::open(&ws3);
    let s_base = cas3.capture_snapshot("base", 0).unwrap();
    fs::write(ws3.join("large_incomp.bin"), prng_bytes(512 * 1024, 303)).unwrap();

    let exe = std::env::current_exe().unwrap();
    let mut child = Command::new(&exe)
        .args([
            "--exact",
            "core::cas_c007_post011_tests::c007_post011_sigkill_worker_entry",
            "--ignored",
            "--nocapture",
        ])
        .env("HEAV3NS_C07P_WS", &ws3)
        .env("HEAV3NS_CAS_PAUSE_AT", "codec_finalize")
        .env("HEAV3NS_CAS_PAUSE_HIT", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert!(
            reader.read_line(&mut line).unwrap() > 0,
            "worker exited before pausing at codec_finalize"
        );
        if line.trim() == "CAS_PAUSED:codec_finalize" {
            break;
        }
    }
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());

    // Inspect crashed disk state BEFORE recovery: BOTH .raw and .z MUST exist!
    let (crash_log, crash_phys, crash_cnt) =
        measure_dir_logical_and_physical(&cr3.join("blobs"), |n| n.contains(".tmp."));
    assert_eq!(
        crash_cnt, 2,
        "SIGKILL at codec_finalize must strand both .raw and .z prior to recovery"
    );
    println!("C007_R1_SIGKILL_STRANDED: tmp_files={crash_cnt} logical_bytes={crash_log} physical_bytes={crash_phys}");

    // Production open + reconcile reclaims both files and converges to fixed point!
    assert_c007_fixed_point(&ws3, &cr3, "R1_SIGKILL_RECOVERED");
    let mut cas3_re = WorkspaceSnapshotCas::open(&ws3);
    fs::write(ws3.join("base.txt"), b"mutated").unwrap();
    cas3_re.restore_full_snapshot(&s_base).unwrap();
    assert_eq!(fs::read(ws3.join("base.txt")).unwrap(), b"baseline");

    // 4. 4 concurrent distinct workspaces ingesting 256 KiB files simultaneously
    let mut handles = Vec::new();
    for wid in 0..4u64 {
        handles.push(std::thread::spawn(move || {
            let (bw, wsw, crw) = fresh_c007_ws(&format!("r1-conc-{wid}"));
            fs::write(wsw.join("data.bin"), prng_bytes(256 * 1024, 400 + wid)).unwrap();
            let mut c = WorkspaceSnapshotCas::open(&wsw);
            let sid = c.capture_snapshot("conc", wid).unwrap();
            assert!(!sid.is_empty());
            let (_, _, tmps) =
                measure_dir_logical_and_physical(&crw.join("blobs"), |n| n.contains(".tmp."));
            assert_eq!(tmps, 0);
            let _ = fs::remove_dir_all(&bw);
            let _ = fs::remove_dir_all(&crw);
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let _ = fs::remove_dir_all(&b3);
    let _ = fs::remove_dir_all(&cr3);
    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

// =============================================================================
// R2 — COMPRESSED & RAW HCASOBJ v1 HOT-DEDUP INTEGRITY (FAILING-FIRST TARGET!)
// =============================================================================
#[test]
fn repro_c007_r2_corrupted_hcasobj_hot_dedup_integrity() {
    let (base, ws, cas_root) = fresh_c007_ws("r2-hot-dedup");
    let mut cas = WorkspaceSnapshotCas::open(&ws);

    // Prepare 3 payloads:
    // (a) Small compressible (<= 64 KiB, hits ingest_small_file_bounded dedup)
    // (b) Large compressible (> 64 KiB, hits hint-guided & post-stage dedup)
    // (c) Large incompressible HCASOBJ v1 RAW (> 64 KiB, encoding == 0)
    let small_comp = "small-compressible-line-for-r2-dedup-test\n"
        .repeat(400)
        .into_bytes(); // ~16.8 KiB
    let large_comp = "large-compressible-line-for-r2-dedup-integrity-proof\n"
        .repeat(2500)
        .into_bytes(); // ~132.5 KiB
    let large_raw = prng_bytes(96 * 1024, 505); // 96 KiB incompressible -> HCASOBJ v1 RAW

    fs::write(ws.join("small_comp.txt"), &small_comp).unwrap();
    fs::write(ws.join("large_comp.txt"), &large_comp).unwrap();
    fs::write(ws.join("large_raw.bin"), &large_raw).unwrap();

    let _s0 = cas.capture_snapshot("s0", 0).unwrap();
    let sc_sha = sha256_hex(&small_comp);
    let lc_sha = sha256_hex(&large_comp);
    let lr_sha = sha256_hex(&large_raw);

    let sc_path = cas_root.join("blobs").join(&sc_sha);
    let lc_path = cas_root.join("blobs").join(&lc_sha);
    let lr_path = cas_root.join("blobs").join(&lr_sha);

    let sc_valid = fs::read(&sc_path).unwrap();
    let lc_valid = fs::read(&lc_path).unwrap();
    let lr_valid = fs::read(&lr_path).unwrap();
    assert_eq!(sc_valid[9], CAS_ENCODING_COMPRESSED);
    assert_eq!(lc_valid[9], CAS_ENCODING_COMPRESSED);
    assert_eq!(lr_valid[9], CAS_ENCODING_RAW);

    // 1. Header corruption, truncation, invalid length, header SHA mismatch (control group: MUST heal)
    let mut bad_hdr = sc_valid.clone();
    bad_hdr[8] = 99; // invalid version
    fs::write(&sc_path, &bad_hdr).unwrap();
    let s_hdr = cas.capture_snapshot("heal-hdr", 1).unwrap();
    verify_blob_streaming(&sc_path, &sc_sha, Some(small_comp.len() as u64))
        .expect("header-corrupted blob must be healed on capture");
    assert!(!s_hdr.is_empty());

    // 2. Truncated compressed blob (control group: MUST heal)
    fs::write(&lc_path, &lc_valid[..lc_valid.len() - 4]).unwrap();
    let _s_trunc = cas.capture_snapshot("heal-trunc", 2).unwrap();
    verify_blob_streaming(&lc_path, &lc_sha, Some(large_comp.len() as u64))
        .expect("truncated compressed blob must be healed on capture");

    // 3. CRITICAL R2 ATTACK A: Bit-flip inside COMPRESSED payload (valid 60B header, identical file_len!)
    //    Hits >64 KiB hint-guided dedup path AND <=64 KiB dedup path!
    let mut lc_corrupt = lc_valid.clone();
    let mid_lc = CAS_HEADER_LEN + (lc_corrupt.len() - CAS_HEADER_LEN) / 2;
    lc_corrupt[mid_lc] ^= 0xff;
    fs::write(&lc_path, &lc_corrupt).unwrap();

    let mut sc_corrupt = sc_valid.clone();
    for b in &mut sc_corrupt[CAS_HEADER_LEN..] {
        *b = 0x00; // Zero entire compressed payload while preserving valid 60-byte header & file_len!
    }
    fs::write(&sc_path, &sc_corrupt).unwrap();

    // 4. CRITICAL R2 ATTACK B: Bit-flip inside HCASOBJ v1 RAW payload (valid 60B header, identical file_len!)
    let mut lr_corrupt = lr_valid.clone();
    let mid_lr = CAS_HEADER_LEN + (lr_corrupt.len() - CAS_HEADER_LEN) / 2;
    lr_corrupt[mid_lr] ^= 0xff;
    fs::write(&lr_path, &lr_corrupt).unwrap();

    // Now capture a new snapshot from the CLEAN workspace files!
    // Invariant: capture_snapshot MUST NOT accept any corrupted blob as a valid dedup hit;
    // it MUST detect payload corruption and heal all 3 blobs BEFORE reporting Ok(s_healed)!
    let s_healed = cas.capture_snapshot("heal-payloads", 3).unwrap();

    verify_blob_streaming(&lc_path, &lc_sha, Some(large_comp.len() as u64))
        .expect("R2 DEFECT: corrupted HCASOBJ v1 COMPRESSED (>64KiB) blob was accepted as dedup hit and NOT healed!");
    verify_blob_streaming(&sc_path, &sc_sha, Some(small_comp.len() as u64))
        .expect("R2 DEFECT: zeroed HCASOBJ v1 COMPRESSED (<=64KiB) blob was accepted as dedup hit and NOT healed!");
    verify_blob_streaming(&lr_path, &lr_sha, Some(large_raw.len() as u64))
        .expect("R2 DEFECT: corrupted HCASOBJ v1 RAW (>64KiB) blob was accepted as dedup hit and NOT healed!");

    // Mutate workspace and prove restore of s_healed succeeds byte-for-byte!
    fs::write(ws.join("small_comp.txt"), b"x").unwrap();
    fs::write(ws.join("large_comp.txt"), b"x").unwrap();
    fs::write(ws.join("large_raw.bin"), b"x").unwrap();
    cas.restore_full_snapshot(&s_healed)
        .expect("restore of newly captured snapshot MUST succeed");
    assert_eq!(fs::read(ws.join("small_comp.txt")).unwrap(), small_comp);
    assert_eq!(fs::read(ws.join("large_comp.txt")).unwrap(), large_comp);
    assert_eq!(fs::read(ws.join("large_raw.bin")).unwrap(), large_raw);

    // 5. CRITICAL R2 ATTACK C: Tight-budget dedup fast-path (`workspace_cas.rs:325`) with corrupted compressed blob!
    let cur = {
        let lk = acquire_cas_lock(&cas_root).unwrap();
        committed_cas_bytes_locked(&cas_root, &lk)
    };
    // Budget tight enough that `tight_budget` is true for large_comp (>64 KiB)
    let mut cas_tight = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(cur + 64 * 1024);
    fs::write(&lc_path, &lc_corrupt).unwrap();
    let res_tight = cas_tight.capture_snapshot("tight-corrupt-dedup", 4);
    // Must either heal (if eviction frees enough room) OR fail closed with CAS_BUDGET_EXCEEDED —
    // NEVER report Ok while leaving lc_path corrupted on disk!
    match res_tight {
        Ok(_) => {
            verify_blob_streaming(&lc_path, &lc_sha, Some(large_comp.len() as u64))
                .expect("R2 DEFECT: tight-budget dedup fast-path reported Ok while leaving compressed blob corrupted!");
        }
        Err(e) => {
            assert!(
                e.contains("CAS_BUDGET_EXCEEDED"),
                "tight-budget rejection must fail closed with CAS_BUDGET_EXCEEDED, got: {e}"
            );
        }
    }

    // 6. CRITICAL R2 ATTACK D: Post-dual-stage dedup (`workspace_cas_codec.rs:502`) + publication (`workspace_cas.rs:477`)
    //    New filename `large_comp_renamed.txt` has `may_already_exist_hint = false`, dual-stages cleanly,
    //    encounters corrupted existing blob at `lc_path`, MUST NOT discard clean staged blob — MUST heal!
    fs::write(&lc_path, &lc_corrupt).unwrap();
    fs::remove_file(ws.join("large_comp.txt")).unwrap();
    fs::write(ws.join("large_comp_renamed.txt"), &large_comp).unwrap();
    let s_post_stage = cas.capture_snapshot("heal-post-dual-stage", 5).unwrap();
    verify_blob_streaming(&lc_path, &lc_sha, Some(large_comp.len() as u64))
        .expect("R2 DEFECT: post-dual-stage dedup discarded clean staged blob for corrupt on-disk compressed blob!");
    fs::write(ws.join("large_comp_renamed.txt"), b"mutated").unwrap();
    cas.restore_full_snapshot(&s_post_stage).unwrap();
    assert_eq!(
        fs::read(ws.join("large_comp_renamed.txt")).unwrap(),
        large_comp
    );

    // 7. Symmetric legacy raw healing check
    let legacy_data = b"legacy-raw-payload-for-r2-symmetry-check\n".to_vec();
    let legacy_sha = sha256_hex(&legacy_data);
    let legacy_path = cas_root.join("blobs").join(&legacy_sha);
    let mut bad_legacy = legacy_data.clone();
    bad_legacy[0] ^= 0xff;
    fs::write(&legacy_path, &bad_legacy).unwrap();
    fs::write(ws.join("legacy_sym.txt"), &legacy_data).unwrap();
    let _s_leg = cas.capture_snapshot("heal-legacy-raw", 6).unwrap();
    verify_blob_streaming(&legacy_path, &legacy_sha, Some(legacy_data.len() as u64))
        .expect("corrupted legacy raw blob must be healed symmetrically");

    assert_c007_fixed_point(&ws, &cas_root, "R2_ALL_DEDUP_PATHS_HEALED");

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

// =============================================================================
// R3 — FILEIDENTITY MUTATION DETECTION, GRANULARITY & BOUNDARIES
// =============================================================================
#[test]
fn test_c007_r3_file_identity_mutation_granularity_and_boundaries() {
    let (base, ws, cas_root) = fresh_c007_ws("r3-fileid");
    let mut cas = WorkspaceSnapshotCas::open(&ws);

    // 1. Same-length in-place overwrite mid-stream during stage_write_raw -> APFS mtime/ctime catches it!
    let payload_a = vec![b'A'; 128 * 1024];
    let payload_b = vec![b'B'; 128 * 1024];
    let fpath = ws.join("same_len.bin");
    fs::write(&fpath, &payload_a).unwrap();
    let p_hook = fpath.clone();
    let b_copy = payload_b.clone();
    let _h1 = arm_hook("stage_write_raw", 2, move || {
        let mut f = fs::OpenOptions::new().write(true).open(&p_hook).unwrap();
        f.seek(SeekFrom::Start(0)).unwrap();
        f.write_all(&b_copy).unwrap();
        f.flush().unwrap();
    });
    let err1 = cas
        .capture_snapshot("same-len-overwrite", 1)
        .expect_err("mid-stream same-len overwrite must be caught on APFS");
    drop(_h1);
    assert!(err1.contains("CAS_SOURCE_MUTATED"), "got: {err1}");

    // 2. Same-length in-place overwrite + EXPLICIT mtime restoration via set_modified -> Unix ctime STILL catches it!
    fs::write(&fpath, &payload_a).unwrap();
    let orig_mtime = fs::metadata(&fpath).unwrap().modified().unwrap();
    let p_hook2 = fpath.clone();
    let b_copy2 = payload_b.clone();
    let _h2 = arm_hook("stage_write_raw", 2, move || {
        let mut f = fs::OpenOptions::new().write(true).open(&p_hook2).unwrap();
        f.seek(SeekFrom::Start(0)).unwrap();
        f.write_all(&b_copy2).unwrap();
        let _ = f.set_modified(orig_mtime);
    });
    let err2 = cas
        .capture_snapshot("same-len-restored-mtime", 2)
        .expect_err("Unix ctime must catch mtime-restored overwrite");
    drop(_h2);
    assert!(err2.contains("CAS_SOURCE_MUTATED"), "got: {err2}");

    // 3. Atomic same-length rename replacement with identical mtime -> Unix (dev, ino) catches it!
    fs::write(&fpath, &payload_a).unwrap();
    let orig_mtime3 = fs::metadata(&fpath).unwrap().modified().unwrap();
    let p_hook3 = fpath.clone();
    let tmp_rep = base.join("replacement.bin");
    let b_copy3 = payload_b.clone();
    let _h3 = arm_hook("stage_write_raw", 2, move || {
        let mut f = fs::File::create(&tmp_rep).unwrap();
        f.write_all(&b_copy3).unwrap();
        let _ = f.set_modified(orig_mtime3);
        drop(f);
        fs::rename(&tmp_rep, &p_hook3).unwrap();
    });
    let err3 = cas
        .capture_snapshot("atomic-replace-same-mtime", 3)
        .expect_err("Unix ino must catch atomic replacement");
    drop(_h3);
    assert!(err3.contains("CAS_SOURCE_MUTATED"), "got: {err3}");

    // 4. Empirical APFS timestamp granularity probe (100 consecutive same-length overwrites)
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let probe = base.join("ts_probe.bin");
        fs::write(&probe, b"0123456789abcdef").unwrap();
        let mut same_tick = 0usize;
        let mut prev = {
            let m = fs::metadata(&probe).unwrap();
            (m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec())
        };
        for i in 0u8..100 {
            let mut f = fs::OpenOptions::new().write(true).open(&probe).unwrap();
            f.write_all(&[i; 16]).unwrap();
            drop(f);
            let m = fs::metadata(&probe).unwrap();
            let cur = (m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec());
            if cur == prev {
                same_tick += 1;
            }
            prev = cur;
        }
        println!("C007_R3_APFS_GRANULARITY_PROBE: same_tick_collisions={same_tick}/100");
    }

    // 5. Concurrent uncooperative writer hammering a 512 KiB file: every committed snapshot MUST have 100% valid CAS integrity!
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_w = Arc::clone(&stop);
    let hammer_path = ws.join("hammer.bin");
    fs::write(&hammer_path, vec![0x11u8; 512 * 1024]).unwrap();
    let hp = hammer_path.clone();
    let writer = std::thread::spawn(move || {
        let mut v = 0u8;
        while !stop_w.load(std::sync::atomic::Ordering::Relaxed) {
            v = v.wrapping_add(1);
            if let Ok(mut f) = fs::OpenOptions::new().write(true).open(&hp) {
                let _ = f.seek(SeekFrom::Start(0));
                let _ = f.write_all(&vec![v; 512 * 1024]);
            }
        }
    });
    let (mut ok_snaps, mut mutated_errs) = (0usize, 0usize);
    for t in 10..25 {
        match cas.capture_snapshot(&format!("hammer-{t}"), t) {
            Ok(_) => ok_snaps += 1,
            Err(e) if e.contains("CAS_SOURCE_MUTATED") => mutated_errs += 1,
            Err(e) => panic!("unexpected error under concurrent writer: {e}"),
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    writer.join().unwrap();
    for (_, m) in load_manifests_with_paths(&cas_root) {
        for entry in m.files.values() {
            verify_blob_streaming(&cas_root.join("blobs").join(&entry.sha256), &entry.sha256, Some(entry.size))
                .expect("every committed blob under concurrent hammering must pass cryptographic verification");
        }
    }
    let (_, _, tmps) =
        measure_dir_logical_and_physical(&cas_root.join("blobs"), |n| n.contains(".tmp."));
    assert_eq!(tmps, 0);
    println!("C007_R3_CONCURRENT_HAMMER: committed={ok_snaps} caught_mutated={mutated_errs} leaked_tmps=0");

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

// =============================================================================
// R4 — HOST-VERIFIABLE KERNEL EACCES (EROFS-ANALOG) & FAULT BOUNDARIES
// =============================================================================
#[cfg(unix)]
#[test]
fn test_c007_r4_platform_and_host_verifiable_failure_boundaries() {
    use std::os::unix::fs::PermissionsExt;
    let (base, ws, cas_root) = fresh_c007_ws("r4-boundaries");
    fs::write(ws.join("init.rs"), "fn init() {}\n".repeat(100)).unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let s0 = cas.capture_snapshot("s0", 0).unwrap();

    // 1. Real kernel EACCES on read-only blobs/ (unprivileged EROFS-analog)
    fs::write(ws.join("new_large.bin"), prng_bytes(128 * 1024, 606)).unwrap();
    let blobs_dir = cas_root.join("blobs");
    fs::set_permissions(&blobs_dir, fs::Permissions::from_mode(0o500)).unwrap();
    let err_ro_blobs = cas
        .capture_snapshot("ro-blobs", 1)
        .expect_err("read-only blobs/ must fail");
    fs::set_permissions(&blobs_dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        err_ro_blobs.contains("CAS_STAGE_RAW_FAILED") || err_ro_blobs.contains("Permission denied"),
        "got: {err_ro_blobs}"
    );

    // 2. Real kernel EACCES on read-only manifests/ (unprivileged EROFS-analog after blob publication!)
    let manifests_dir = cas_root.join("manifests");
    fs::set_permissions(&manifests_dir, fs::Permissions::from_mode(0o500)).unwrap();
    let err_ro_man = cas
        .capture_snapshot("ro-manifests", 2)
        .expect_err("read-only manifests/ must fail");
    fs::set_permissions(&manifests_dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        err_ro_man.contains("CAS_MANIFEST") || err_ro_man.contains("CAS manifest create failed"),
        "got: {err_ro_man}"
    );

    // Verify zero leaked temps, zero orphan blobs, baseline snapshot s0 intact & restorable!
    assert_c007_fixed_point(&ws, &cas_root, "R4_RO_DIRS_RECOVERED");

    // 3. Deterministic fault seams across write/sync/publish/restore leave 0 leaked temps & preserve s0
    let mut seam_results: BTreeMap<&str, bool> = BTreeMap::new();
    for seam in [
        "stage_write_raw",
        "stage_write_comp",
        "stage_sync",
        "blob_publish_rename",
        "manifest_create",
    ] {
        fs::write(
            ws.join("seam.bin"),
            prng_bytes(96 * 1024, 700 + seam.len() as u64),
        )
        .unwrap();
        let _f = arm_fault(seam, 1);
        let res = cas.capture_snapshot(seam, 10);
        drop(_f);
        assert!(res.is_err(), "fault seam {seam} must fail");
        let (_, _, tmps) = measure_dir_logical_and_physical(&blobs_dir, |n| n.contains(".tmp."));
        assert_eq!(tmps, 0, "seam {seam} leaked temp files");
        seam_results.insert(seam, true);
    }
    fs::write(ws.join("init.rs"), b"corrupted").unwrap();
    cas.restore_full_snapshot(&s0).unwrap();
    assert_eq!(
        fs::read_to_string(ws.join("init.rs")).unwrap(),
        "fn init() {}\n".repeat(100)
    );
    println!("C007_R4_SEAMS_VERIFIED: count={}", seam_results.len());

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}
