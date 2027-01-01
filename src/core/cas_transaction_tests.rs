// [LAYER: CORE]
use crate::domain::interfaces::IWorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas_codec::{max_staging_bytes_for, verify_blob_streaming};
use crate::infrastructure::workspace_cas_storage::{
    acquire_cas_lock, committed_cas_bytes_locked, MAX_STORED_SNAPSHOTS,
};
use crate::infrastructure::workspace_cas_tx::{fault_injection::arm_fault, CasBudgetLedger};
use crate::infrastructure::workspace_fs_confined::ConfinedWorkspaceDir;
use crate::infrastructure::workspace_restore_tx::{
    persist_restore_tx_journal, DestinationInventoryEntry, RestoreTxJournal, RestoreTxState,
    RESTORE_TX_JOURNAL_VERSION,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn fresh_ws(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("heav3ns-c008-{tag}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let ws = base.join("ws");
    fs::create_dir_all(&ws).unwrap();
    let probe = WorkspaceSnapshotCas::open(&ws);
    let cas_root = probe.cas_root().to_path_buf();
    let _ = fs::remove_dir_all(&cas_root);
    (base, ws, cas_root)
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

fn count_tmp_files(dir: &PathBuf, needle: &str) -> usize {
    fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().contains(needle))
                .count()
        })
        .unwrap_or(0)
}

#[test]
fn test_c008_fault_injection_every_transaction_boundary() {
    let (base, ws, cas_root) = fresh_ws("fault-matrix");
    let mut cas = WorkspaceSnapshotCas::open(&ws);

    let base_small = b"baseline-small-content".to_vec();
    let base_large = "baseline-large-compressible-line\n"
        .repeat(3000)
        .into_bytes();
    fs::write(ws.join("small.txt"), &base_small).unwrap();
    fs::write(ws.join("large.rs"), &base_large).unwrap();
    let base_snap = cas.capture_snapshot("baseline", 0).unwrap();

    // 1. Fault injection across EVERY ingestion boundary, including hit=2 mid-stream,
    //    hit=2 multi-blob publish, compressed-winner stage_sync, and <=64 KiB small file path.
    let cases: [(&str, usize, bool, bool); 16] = [
        ("reservation_update", 1, false, false),
        ("stage_temp_create", 1, false, false),
        ("stage_header_write", 1, false, false),
        ("stage_write_raw", 2, false, false), // mid-stream chunk (not just 60B header!)
        ("stage_write_comp", 2, false, false), // mid-stream compressed write
        ("codec_finalize", 1, false, false),
        ("stage_sync", 1, false, false),          // raw-winner sync
        ("stage_sync", 1, true, false),           // compressed-winner sync
        ("stage_sync", 1, false, true),           // <= 64 KiB small-file path
        ("blob_publish_rename", 2, false, false), // 2nd blob after 1st already published!
        ("blob_dir_sync", 1, false, false),
        ("manifest_create", 1, false, false),
        ("manifest_publish_rename", 1, false, false),
        ("stage_temp_create", 1, false, true), // small-file temp create
        ("stage_write_raw", 1, false, true),   // small-file budgeted write
        ("codec_finalize", 1, true, true),     // small-file compressible finalize
    ];
    for (idx, (point, hit, compressible, small)) in cases.iter().enumerate() {
        let payload = if *small {
            if *compressible {
                "small-comp-line\n".repeat(100).into_bytes()
            } else {
                pseudo_random(4096, 200 + idx as u64)
            }
        } else if *compressible {
            format!("comp-{idx}-").repeat(12_000).into_bytes()
        } else {
            pseudo_random(80 * 1024, 100 + idx as u64)
        };
        fs::write(ws.join("incoming_a.bin"), &payload).unwrap();
        if *hit == 2 && *point == "blob_publish_rename" {
            fs::write(ws.join("incoming_b.bin"), pseudo_random(4096, 999)).unwrap();
        }
        let _guard = arm_fault(point, *hit);
        let err = cas
            .capture_snapshot(&format!("fault-{point}-{idx}"), (idx + 1) as u64)
            .expect_err(&format!("fault '{point}' hit={hit} must fail"));
        assert!(err.contains(point), "expected fault '{point}', got: {err}");
        drop(_guard);

        assert_eq!(
            count_tmp_files(&cas_root.join("blobs"), ".tmp."),
            0,
            "leaked blob tmp after {point}"
        );
        assert_eq!(
            count_tmp_files(&cas_root.join("manifests"), ".tmp_"),
            0,
            "leaked manifest tmp after {point}"
        );
        assert_eq!(
            cas.snapshots().len(),
            1,
            "failed capture at {point} must not commit manifest"
        );
        let _ = fs::remove_file(ws.join("incoming_a.bin"));
        let _ = fs::remove_file(ws.join("incoming_b.bin"));
    }

    // 2. Restore & Undo fault boundaries (including partial write temp cleanup, non-empty to_remove rollback, and hit=2)
    for (point, hit) in [
        ("restore_temp_write", 1),
        ("restore_sync", 1),
        ("restore_rename", 1),
    ] {
        fs::write(ws.join("small.txt"), b"current-untouched").unwrap();
        fs::write(ws.join("large.rs"), b"current-large-untouched").unwrap();
        fs::write(ws.join("extra_keep.txt"), b"must-not-be-lost").unwrap();
        let _guard = arm_fault(point, hit);
        let err = cas
            .restore_full_snapshot(&base_snap)
            .expect_err(&format!("fault '{point}' must fail"));
        assert!(err.contains(point), "got: {err}");
        drop(_guard);

        assert_eq!(
            count_tmp_files(&ws, ".heav3ns-cas-tmp-"),
            0,
            "leaked workspace tmp after {point}"
        );
        assert_eq!(
            fs::read(ws.join("small.txt")).unwrap(),
            b"current-untouched"
        );
        assert_eq!(
            fs::read(ws.join("large.rs")).unwrap(),
            b"current-large-untouched"
        );
        assert_eq!(
            fs::read(ws.join("extra_keep.txt")).unwrap(),
            b"must-not-be-lost",
            "to_remove must be rolled back on {point}"
        );
        let _ = fs::remove_file(ws.join("extra_keep.txt"));
    }

    // Verify undo_turn_changes under restore_rename fault rolls back cleanly
    fs::write(ws.join("small.txt"), b"turn-1-edit").unwrap();
    fs::write(ws.join("created_in_t1.txt"), b"created").unwrap();
    let t1_snap = cas.capture_snapshot("t1", 100).unwrap();
    let _g = arm_fault("restore_rename", 1);
    assert!(cas
        .undo_turn_changes(&base_snap, &t1_snap, true)
        .unwrap_err()
        .contains("restore_rename"));
    drop(_g);
    assert_eq!(
        fs::read(ws.join("created_in_t1.txt")).unwrap(),
        b"created",
        "undo must roll back removal on rename error"
    );
    assert_eq!(count_tmp_files(&ws, ".heav3ns-cas-tmp-"), 0);

    // Clean restore succeeds byte-for-byte
    cas.restore_full_snapshot(&base_snap).unwrap();
    assert_eq!(fs::read(ws.join("small.txt")).unwrap(), base_small);
    assert_eq!(fs::read(ws.join("large.rs")).unwrap(), base_large);

    // Verify CasBudgetLedger exact transition invariant
    let mut ledger = CasBudgetLedger::new(1000, 5000);
    let r = ledger.reserve(2000).unwrap();
    assert_eq!(ledger.total_accounted(), 3000);
    assert!(ledger.reserve(2001).is_err());
    ledger.finish_stage(r, 800);
    assert_eq!(ledger.reserved(), 0);
    assert_eq!(ledger.staged(), 800);
    assert_eq!(ledger.total_accounted(), 1800);
    assert_eq!(max_staging_bytes_for(1024), 60 + 1024);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c008_regression_non_destructive_budget_and_dedup_admission() {
    // Regression 1A (Finding 1.1): Omitted manifest_len must NOT evict S1 when total + manifest > budget
    let (base1, ws1, cas1) = fresh_ws("reg-manifest-budget");
    let mut c1 = WorkspaceSnapshotCas::open(&ws1).with_max_cas_bytes(12_000);
    fs::write(ws1.join("base.txt"), pseudo_random(100, 1)).unwrap();
    let _s0 = c1.capture_snapshot("s0", 0).unwrap();
    fs::write(ws1.join("ephemeral.bin"), pseudo_random(6_000, 2)).unwrap();
    let s1 = c1.capture_snapshot("s1", 1).unwrap();
    fs::remove_file(ws1.join("ephemeral.bin")).unwrap();
    fs::write(ws1.join("new.bin"), pseudo_random(11_500, 3)).unwrap();
    let err = c1
        .capture_snapshot("infeasible", 2)
        .expect_err("must reject infeasible snapshot");
    assert!(err.contains("CAS_BUDGET_EXCEEDED"), "got: {err}");
    assert_eq!(
        c1.snapshots().len(),
        2,
        "S1 must NOT be evicted on infeasible capture"
    );
    fs::remove_file(ws1.join("new.bin")).unwrap();
    c1.restore_full_snapshot(&s1).unwrap();
    assert!(
        ws1.join("ephemeral.bin").is_file(),
        "S1 must remain intact and restorable"
    );
    let _ = fs::remove_dir_all(&base1);
    let _ = fs::remove_dir_all(&cas1);

    // Regression 1C (Re-review Finding 1): Multi-file infeasible snapshot (two 12 KiB incompressible files
    // on 20 KiB budget) must NOT destructively evict committed non-baseline snapshot S1!
    let (base1c, ws1c, cas1c) = fresh_ws("reg-multifile-infeasible");
    let mut c1c = WorkspaceSnapshotCas::open(&ws1c).with_max_cas_bytes(20_000);
    fs::write(ws1c.join("base.txt"), pseudo_random(100, 31)).unwrap();
    let _s0c = c1c.capture_snapshot("s0", 0).unwrap();
    fs::write(ws1c.join("ephemeral.bin"), pseudo_random(10_000, 32)).unwrap();
    let s1c = c1c.capture_snapshot("s1", 1).unwrap();
    fs::remove_file(ws1c.join("ephemeral.bin")).unwrap();
    fs::write(ws1c.join("file_a.bin"), pseudo_random(12_000, 33)).unwrap();
    fs::write(ws1c.join("file_b.bin"), pseudo_random(12_000, 34)).unwrap();
    let err_mf = c1c
        .capture_snapshot("infeasible-2files", 2)
        .expect_err("must reject 24 KiB on 20 KiB budget");
    assert!(err_mf.contains("CAS_BUDGET_EXCEEDED"), "got: {err_mf}");
    assert_eq!(
        c1c.snapshots().len(),
        2,
        "S1 must NOT be evicted for multi-file infeasible capture"
    );
    fs::remove_file(ws1c.join("file_a.bin")).unwrap();
    fs::remove_file(ws1c.join("file_b.bin")).unwrap();
    c1c.restore_full_snapshot(&s1c).unwrap();
    assert!(
        ws1c.join("ephemeral.bin").is_file(),
        "S1 must remain intact and restorable"
    );
    let _ = fs::remove_dir_all(&base1c);
    let _ = fs::remove_dir_all(&cas1c);

    // Regression 1B (Finding 1.2 & 2.1): Unchanged >64 KiB & unhinted duplicate >64 KiB under tight budget
    // must deduplicate WITHOUT false rejection and WITHOUT evicting S1!
    let (base2, ws2, cas2) = fresh_ws("reg-tight-dedup");
    let mut c2 = WorkspaceSnapshotCas::open(&ws2).with_max_cas_bytes(320 * 1024);
    let orig_100k = pseudo_random(100 * 1024, 10);
    fs::write(ws2.join("orig.bin"), &orig_100k).unwrap();
    let _s0 = c2.capture_snapshot("s0", 0).unwrap();
    fs::write(ws2.join("eph.bin"), pseudo_random(100 * 1024, 11)).unwrap();
    let _s1 = c2.capture_snapshot("s1", 1).unwrap();
    // Unchanged snapshot must succeed and keep S1 intact
    c2.capture_snapshot("unchanged", 2).unwrap();
    assert_eq!(
        c2.snapshots().len(),
        3,
        "unchanged snapshot must not evict S1"
    );
    // Unhinted duplicate z_copy.bin (same 100 KiB as orig.bin) + 60 KiB new file after dropping eph.bin
    fs::remove_file(ws2.join("eph.bin")).unwrap();
    fs::write(ws2.join("a_extra.bin"), pseudo_random(60 * 1024, 12)).unwrap();
    fs::write(ws2.join("z_copy.bin"), &orig_100k).unwrap();
    c2.capture_snapshot("with-unhinted-dup", 3).unwrap();
    let _ = fs::remove_dir_all(&base2);
    let _ = fs::remove_dir_all(&cas2);

    // Regression 2B (Finding 2.2): Two 70 KiB compressible files on 200 KiB budget must succeed!
    let (base3, ws3, cas3) = fresh_ws("reg-two-70k");
    let mut c3 = WorkspaceSnapshotCas::open(&ws3).with_max_cas_bytes(200 * 1024);
    fs::write(ws3.join("base.txt"), "base").unwrap();
    let _s0 = c3.capture_snapshot("s0", 0).unwrap();
    fs::write(ws3.join("eph.bin"), pseudo_random(64 * 1024, 21)).unwrap();
    let _s1 = c3.capture_snapshot("s1", 1).unwrap();
    fs::remove_file(ws3.join("eph.bin")).unwrap();
    fs::write(ws3.join("a.rs"), "fn alpha() {}\n".repeat(5_000)).unwrap();
    fs::write(ws3.join("b.rs"), "fn beta() {}\n".repeat(5_500)).unwrap();
    c3.capture_snapshot("two-70k-comp", 2).unwrap();
    let _ = fs::remove_dir_all(&base3);
    let _ = fs::remove_dir_all(&cas3);

    // Regression 7: >64 KiB latest_hints same-size-different-content miss path (seek(0) + dual-stage)
    let (base4, ws4, cas4) = fresh_ws("reg-hint-miss");
    let mut c4 = WorkspaceSnapshotCas::open(&ws4);
    let v1 = pseudo_random(80 * 1024, 41);
    let v2 = pseudo_random(80 * 1024, 42);
    fs::write(ws4.join("same_len.bin"), &v1).unwrap();
    let s0 = c4.capture_snapshot("v1", 0).unwrap();
    fs::write(ws4.join("same_len.bin"), &v2).unwrap();
    let s1 = c4.capture_snapshot("v2", 1).unwrap();
    assert_ne!(
        c4.snapshots().first().unwrap().files["same_len.bin"].sha256,
        c4.snapshots().last().unwrap().files["same_len.bin"].sha256
    );
    c4.restore_full_snapshot(&s0).unwrap();
    assert_eq!(fs::read(ws4.join("same_len.bin")).unwrap(), v1);
    c4.restore_full_snapshot(&s1).unwrap();
    assert_eq!(fs::read(ws4.join("same_len.bin")).unwrap(), v2);
    let _ = fs::remove_dir_all(&base4);
    let _ = fs::remove_dir_all(&cas4);
}

#[test]
fn test_c008_regression_restore_file_dir_multi_handle_and_legacy_heal() {
    // Regression 4 & 5: File <-> directory restore, zero empty dir pollution on failed restore,
    // and already-open handle B reclaiming crashed handle A's .restore.staging.json!
    let (base, ws, cas_root) = fresh_ws("reg-restore-edge");
    fs::create_dir_all(ws.join("a")).unwrap();
    fs::write(ws.join("a/b.txt"), "nested-content").unwrap();
    let mut handle_a = WorkspaceSnapshotCas::open(&ws);
    let mut handle_b = WorkspaceSnapshotCas::open(&ws);
    let s0 = handle_a.capture_snapshot("nested", 0).unwrap();

    // Replace dir `a/` with regular file `a` -> restore_full_snapshot(s0) (file -> dir) must succeed!
    fs::remove_dir_all(ws.join("a")).unwrap();
    fs::write(ws.join("a"), "regular-file-blocking-dir").unwrap();
    handle_a.restore_full_snapshot(&s0).unwrap();
    assert_eq!(
        fs::read_to_string(ws.join("a/b.txt")).unwrap(),
        "nested-content"
    );

    // Reverse transition: dir -> file (`a/b.txt` -> regular file `a`) must ALSO succeed!
    fs::remove_dir_all(ws.join("a")).unwrap();
    fs::write(ws.join("a"), "regular-file-target").unwrap();
    let s_file = handle_a.capture_snapshot("as-file", 1).unwrap();
    fs::remove_file(ws.join("a")).unwrap();
    fs::create_dir_all(ws.join("a")).unwrap();
    fs::write(ws.join("a/b.txt"), "blocking-dir-content").unwrap();
    handle_a.restore_full_snapshot(&s_file).unwrap();
    assert_eq!(
        fs::read_to_string(ws.join("a")).unwrap(),
        "regular-file-target"
    );

    // Nested `file -> a/b/c.txt` rollback on `restore_rename` fault must remove created `a/b/` and restore file `a`!
    fs::remove_file(ws.join("a")).unwrap();
    fs::create_dir_all(ws.join("a/b")).unwrap();
    fs::write(ws.join("a/b/c.txt"), "deep-nested").unwrap();
    let s_deep = handle_a.capture_snapshot("deep", 2).unwrap();
    fs::remove_dir_all(ws.join("a")).unwrap();
    fs::write(ws.join("a"), "preserve-me-on-rollback").unwrap();
    let _g_deep = arm_fault("restore_rename", 1);
    assert!(handle_a
        .restore_full_snapshot(&s_deep)
        .unwrap_err()
        .contains("restore_rename"));
    drop(_g_deep);
    assert_eq!(
        fs::read_to_string(ws.join("a")).unwrap(),
        "preserve-me-on-rollback"
    );
    assert_eq!(count_tmp_files(&ws, ".heav3ns-cas-tmp-"), 0);
    // Restore s0 state for subsequent checks
    handle_a.restore_full_snapshot(&s0).unwrap();

    // Failed restore into non-existent subdir must NOT create empty dir in workspace!
    fs::remove_dir_all(ws.join("a")).unwrap();
    let sha = handle_a.snapshots()[0].files["a/b.txt"].sha256.clone();
    let valid_blob = fs::read(cas_root.join("blobs").join(&sha)).unwrap();
    fs::write(cas_root.join("blobs").join(&sha), b"HCASOBJ\0corrupt").unwrap();
    assert!(handle_a.restore_full_snapshot(&s0).is_err());
    assert!(
        !ws.join("a").exists(),
        "failed restore must NOT leave empty subdir behind"
    );
    fs::write(cas_root.join("blobs").join(&sha), &valid_blob).unwrap();

    // Multi-handle crashed journal reclamation: simulate crashed handle A temp + journal,
    // then already-open handle B calls restore_full_snapshot -> must reclaim A's temp!
    let crashed_name = ".stale.heav3ns-cas-tmp-99999-1-1";
    let crashed_tmp = ws.join(crashed_name);
    fs::write(&crashed_tmp, b"orphaned-restore-temp").unwrap();
    let root_id = ConfinedWorkspaceDir::open(&ws).unwrap().root_id();
    let crashed_journal = RestoreTxJournal {
        version: RESTORE_TX_JOURNAL_VERSION,
        tx_id: "rtx-crashed-handle-a".to_string(),
        workspace_root: ws.clone(),
        root_id,
        state: RestoreTxState::Staged,
        entries: vec![DestinationInventoryEntry {
            rel_path: "a/b.txt".to_string(),
            expected_old_sha256: None,
            expected_old_size: None,
            expected_old_was_dir: false,
            target_sha256: Some("0".repeat(64)),
            target_size: Some(0),
            staged_tmp_rel: Some(crashed_name.to_string()),
            backup_tmp_rel: None,
        }],
        created_dirs: Vec::new(),
    };
    persist_restore_tx_journal(&cas_root, &crashed_journal).unwrap();
    handle_b.restore_full_snapshot(&s0).unwrap();
    assert!(
        !crashed_tmp.exists(),
        "already-open handle B must reclaim crashed handle A temp"
    );

    // Regression 6: Corrupted legacy raw blob (zeroed garbage of exact same length) must NOT pass dedup
    // and MUST be healed by capturing the clean source file!
    let clean = b"clean-legacy-source-content-xyz".to_vec();
    let clean_sha = format!("{:x}", Sha256::digest(&clean));
    fs::write(
        cas_root.join("blobs").join(&clean_sha),
        vec![0u8; clean.len()],
    )
    .unwrap();
    fs::write(ws.join("heal.txt"), &clean).unwrap();
    let s_healed = handle_a.capture_snapshot("heal", 2).unwrap();
    fs::write(ws.join("heal.txt"), b"mutated").unwrap();
    handle_a.restore_full_snapshot(&s_healed).unwrap();
    assert_eq!(
        fs::read(ws.join("heal.txt")).unwrap(),
        clean,
        "corrupted legacy blob must be healed on ingest"
    );

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn subprocess_c008_worker_entry() {
    let Ok(mode) = std::env::var("HEAV3NS_C008_SUBPROC_MODE") else {
        return;
    };
    let ws = PathBuf::from(std::env::var("HEAV3NS_C008_WS").unwrap());
    match mode.as_str() {
        "capture" => {
            let mut cas = WorkspaceSnapshotCas::open(&ws);
            let _ = cas.capture_snapshot("subproc-cap", 99);
        }
        "restore" => {
            let target_id = std::env::var("HEAV3NS_C008_SNAP_ID").unwrap();
            let mut cas = WorkspaceSnapshotCas::open(&ws);
            let _ = cas.restore_full_snapshot(&target_id);
        }
        "reconcile" => {
            let mut cas = WorkspaceSnapshotCas::open(&ws);
            let _ = cas.reconcile();
        }
        "concurrent_admission" => {
            let worker_id: usize = std::env::var("HEAV3NS_C008_WORKER_ID")
                .unwrap()
                .parse()
                .unwrap();
            let budget: u64 = std::env::var("HEAV3NS_C008_BUDGET")
                .unwrap()
                .parse()
                .unwrap();
            let mut cas = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(budget);
            for round in 0..5usize {
                let data = pseudo_random(12 * 1024, (worker_id * 100 + round) as u64);
                let _ = fs::write(ws.join(format!("proc_{worker_id}.bin")), &data);
                let _ = cas.capture_snapshot(
                    &format!("p{worker_id}-r{round}"),
                    (worker_id * 10 + round) as u64,
                );
            }
        }
        _ => panic!("unknown mode: {mode}"),
    }
}

#[test]
fn test_c008_real_subprocess_sigkill_at_inflight_tx_boundaries() {
    let (base, ws, cas_root) = fresh_ws("inflight-sigkill");
    let orig_data = "durable-c008-content\n".repeat(4000).into_bytes();
    fs::write(ws.join("keep.rs"), &orig_data).unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let base_snap = cas.capture_snapshot("base", 0).unwrap();

    let exe = std::env::current_exe().unwrap();

    // 1. Real SIGKILL across capture & reconcile boundaries (including manifest_publish_rename, manifest_dir_sync, gc_or_reconcile)
    for (mode, pause_point, expect_committed) in [
        ("capture", "stage_write_comp", false),
        ("capture", "blob_publish_rename", false),
        ("capture", "manifest_create", false),
        ("capture", "manifest_publish_rename", false),
        ("capture", "manifest_dir_sync", true),
        ("reconcile", "gc_or_reconcile", false),
    ] {
        if mode == "capture" {
            fs::write(ws.join("new_large.bin"), pseudo_random(96 * 1024, 555)).unwrap();
        }
        let before_count = WorkspaceSnapshotCas::open(&ws).snapshots().len();
        let mut child = Command::new(&exe)
            .args([
                "--exact",
                "core::cas_transaction_tests::subprocess_c008_worker_entry",
                "--nocapture",
            ])
            .env("HEAV3NS_C008_SUBPROC_MODE", mode)
            .env("HEAV3NS_C008_WS", &ws)
            .env("HEAV3NS_CAS_PAUSE_AT", pause_point)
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
                "child exited before pause at {pause_point}"
            );
            if line.trim() == format!("CAS_PAUSED:{pause_point}") {
                break;
            }
        }
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());

        let restarted = WorkspaceSnapshotCas::open(&ws);
        assert_eq!(count_tmp_files(&cas_root.join("blobs"), ".tmp."), 0);
        assert_eq!(count_tmp_files(&cas_root.join("manifests"), ".tmp_"), 0);
        if expect_committed {
            assert_eq!(restarted.snapshots().len(), before_count + 1);
        } else {
            assert_eq!(restarted.snapshots().len(), before_count);
        }
        for snap in restarted.snapshots() {
            for entry in snap.files.values() {
                verify_blob_streaming(
                    &cas_root.join("blobs").join(&entry.sha256),
                    &entry.sha256,
                    Some(entry.size),
                )
                .unwrap();
            }
        }
        let _ = fs::remove_file(ws.join("new_large.bin"));
    }

    // 2. Real SIGKILL during actual in-flight restore_full_snapshot BEFORE rename (with non-empty to_remove!)
    for pause_point in ["restore_sync", "restore_rename"] {
        fs::write(ws.join("keep.rs"), b"untouched-before-rename").unwrap();
        fs::write(
            ws.join("extra_uncommitted.txt"),
            b"survive-sigkill-before-commit",
        )
        .unwrap();
        let mut child = Command::new(&exe)
            .args([
                "--exact",
                "core::cas_transaction_tests::subprocess_c008_worker_entry",
                "--nocapture",
            ])
            .env("HEAV3NS_C008_SUBPROC_MODE", "restore")
            .env("HEAV3NS_C008_WS", &ws)
            .env("HEAV3NS_C008_SNAP_ID", &base_snap)
            .env("HEAV3NS_CAS_PAUSE_AT", pause_point)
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
                "child exited before pause at {pause_point}"
            );
            if line.trim() == format!("CAS_PAUSED:{pause_point}") {
                break;
            }
        }
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());

        assert_eq!(
            fs::read(ws.join("keep.rs")).unwrap(),
            b"untouched-before-rename"
        );
        let mut restarted = WorkspaceSnapshotCas::open(&ws);
        assert_eq!(count_tmp_files(&ws, ".heav3ns-cas-tmp-"), 0);
        assert!(!cas_root.join(".restore.staging.json").exists());
        assert_eq!(
            fs::read(ws.join("extra_uncommitted.txt")).unwrap(),
            b"survive-sigkill-before-commit",
            "moved-aside to_remove file must be recovered on restart after SIGKILL at {pause_point}"
        );
        let _ = fs::remove_file(ws.join("extra_uncommitted.txt"));
        restarted.restore_full_snapshot(&base_snap).unwrap();
        assert_eq!(fs::read(ws.join("keep.rs")).unwrap(), orig_data);
    }

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c008_multi_process_concurrent_admission_and_source_mutation() {
    let (base, ws, cas_root) = fresh_ws("multiproc-admit");
    let budget = 96 * 1024u64;
    fs::write(ws.join("seed.txt"), "seed").unwrap();
    let mut init = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(budget);
    init.capture_snapshot("seed", 0).unwrap();
    drop(init);

    let exe = std::env::current_exe().unwrap();
    let mut children = Vec::new();
    for worker_id in 0..6usize {
        children.push(
            Command::new(&exe)
                .args([
                    "--exact",
                    "core::cas_transaction_tests::subprocess_c008_worker_entry",
                    "--nocapture",
                ])
                .env("HEAV3NS_C008_SUBPROC_MODE", "concurrent_admission")
                .env("HEAV3NS_C008_WS", &ws)
                .env("HEAV3NS_C008_WORKER_ID", worker_id.to_string())
                .env("HEAV3NS_C008_BUDGET", budget.to_string())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
    }
    for mut c in children {
        assert!(c.wait().unwrap().success());
    }

    let final_cas = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(budget);
    let lock = acquire_cas_lock(&cas_root).unwrap();
    let committed = committed_cas_bytes_locked(&cas_root, &lock);
    drop(lock);
    assert!(
        committed <= budget,
        "multi-process committed ({committed}) exceeded budget ({budget})"
    );
    assert!(
        final_cas.snapshots().len() > 1,
        "at least one concurrent OS worker must commit a new snapshot"
    );
    assert!(final_cas.snapshots().len() <= MAX_STORED_SNAPSHOTS);
    assert_eq!(count_tmp_files(&cas_root.join("blobs"), ".tmp."), 0);
    for snap in final_cas.snapshots() {
        for entry in snap.files.values() {
            verify_blob_streaming(
                &cas_root.join("blobs").join(&entry.sha256),
                &entry.sha256,
                Some(entry.size),
            )
            .unwrap();
        }
    }

    // Non-tautological concurrent source mutation test: MUST trigger CAS_SOURCE_MUTATED at least once!
    let (base_m, ws_m, cas_root_m) = fresh_ws("source-mutate");
    let target = ws_m.join("mutating.bin");
    fs::write(&target, pseudo_random(1024 * 1024, 1)).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let target_c = target.clone();
    let mutator = std::thread::spawn(move || {
        let mut tick = 0u64;
        while !stop_c.load(Ordering::Relaxed) {
            tick += 1;
            let len = if tick % 2 == 0 {
                1024 * 1024
            } else {
                512 * 1024
            };
            let _ = fs::write(&target_c, vec![(tick & 0xff) as u8; len]);
        }
    });
    let mut cas_m = WorkspaceSnapshotCas::open(&ws_m);
    let mut saw_mutated = false;
    for i in 0..40u64 {
        match cas_m.capture_snapshot(&format!("mut-{i}"), i) {
            Ok(_) => {}
            Err(e) => {
                assert!(
                    e.contains("CAS_SOURCE_MUTATED") || e.contains("CAS_SOURCE_UNREADABLE"),
                    "unexpected: {e}"
                );
                if e.contains("CAS_SOURCE_MUTATED") {
                    saw_mutated = true;
                    break;
                }
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    mutator.join().unwrap();
    assert!(
        saw_mutated,
        "must deterministically detect CAS_SOURCE_MUTATED during concurrent mutation"
    );
    assert_eq!(count_tmp_files(&cas_root_m.join("blobs"), ".tmp."), 0);
    for snap in cas_m.snapshots() {
        for entry in snap.files.values() {
            verify_blob_streaming(
                &cas_root_m.join("blobs").join(&entry.sha256),
                &entry.sha256,
                Some(entry.size),
            )
            .unwrap();
        }
    }

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
    let _ = fs::remove_dir_all(&base_m);
    let _ = fs::remove_dir_all(&cas_root_m);
}
