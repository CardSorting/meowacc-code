// [LAYER: CORE]
use crate::domain::interfaces::IWorkspaceSnapshotCas;
use crate::domain::types::tick_result::TurnReceipt;
use crate::domain::ProviderTokenUsage;
use crate::infrastructure::workspace_cas::{
    WorkspaceSnapshotCas, MAX_RECEIPTS_BYTES, MAX_STORED_SNAPSHOTS,
};
use crate::infrastructure::workspace_cas_storage::acquire_cas_lock;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn unique_ws(tag: &str) -> (PathBuf, PathBuf) {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("heav3ns-c006-{tag}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let ws = base.join("ws");
    fs::create_dir_all(&ws).unwrap();
    let probe = WorkspaceSnapshotCas::open(&ws);
    let cas_root = probe.cas_root().to_path_buf();
    let _ = fs::remove_dir_all(&cas_root);
    (base, ws)
}

fn dir_disk_stats(root: &Path) -> (usize, u64, u64) {
    let mut files = 0usize;
    let mut logical = 0u64;
    let mut alloc = 0u64;
    fn walk(p: &Path, files: &mut usize, logical: &mut u64, alloc: &mut u64) {
        let Ok(rd) = fs::read_dir(p) else { return };
        for e in rd.flatten() {
            let Ok(m) = fs::symlink_metadata(e.path()) else {
                continue;
            };
            if m.is_dir() {
                walk(&e.path(), files, logical, alloc);
            } else if m.is_file() {
                *files += 1;
                *logical += m.len();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    *alloc += m.blocks() * 512;
                }
                #[cfg(not(unix))]
                {
                    *alloc += m.len();
                }
            }
        }
    }
    walk(root, &mut files, &mut logical, &mut alloc);
    (files, logical, alloc)
}

fn sample_receipt(frame: u64, payload_len: usize) -> TurnReceipt {
    TurnReceipt {
        schema: "heav3ns.turn_receipt.v1".to_string(),
        turn_id: format!("turn-{frame}"),
        frame_index: frame,
        timestamp_ms: 1_700_000_000_000 + frame,
        provider: "test".to_string(),
        model: "test".to_string(),
        posture: "auto".to_string(),
        outcome: "completed".to_string(),
        duration_ms: 1,
        usage: ProviderTokenUsage::default(),
        billing_display: "0".to_string(),
        billing_kind: "free".to_string(),
        estimated_usd: None,
        prefix_hash: "abcd".to_string(),
        prefix_status: "stable".to_string(),
        snapshot_before: None,
        snapshot_after: None,
        file_changes: Vec::new(),
        commands: Vec::new(),
        approvals: vec!["A".repeat(payload_len), "B".repeat(payload_len)],
        tools_run: 0,
        not_recorded: Vec::new(),
        claim_ceiling: Vec::new(),
        ci_gate: None,
        orchestration: None,
        diagnostics: None,
    }
}

#[test]
fn subprocess_sigkill_worker_entry() {
    let Ok(mode) = std::env::var("HEAV3NS_C006_SUBPROCESS_MODE") else {
        return;
    };
    let cas_root = PathBuf::from(std::env::var("HEAV3NS_C006_CAS_ROOT").unwrap());
    let _lock = acquire_cas_lock(&cas_root).unwrap();
    match mode.as_str() {
        "hold_lock_with_tmp" => {
            fs::write(
                cas_root.join("blobs").join("deadbeef0011.tmp.99999.1000.1"),
                vec![b'X'; 65_536],
            )
            .unwrap();
            fs::write(
                cas_root
                    .join("manifests")
                    .join(".tmp_1000_snap_9_99999_1.json"),
                vec![b'Y'; 4_096],
            )
            .unwrap();
            fs::write(
                cas_root.join(".receipts.jsonl.tmp.99999.1000.1"),
                b"partial-receipt\n",
            )
            .unwrap();
        }
        "orphan_blob_before_manifest" => {
            // Simulates crash after blob rename but before manifest commit
            fs::write(
                cas_root
                    .join("blobs")
                    .join("000000000000000000000000000000000000000000000000000000000000cafe"),
                vec![b'Z'; 32_768],
            )
            .unwrap();
        }
        _ => panic!("unknown subprocess mode: {mode}"),
    }
    println!("READY");
    let _ = std::io::stdout().flush();
    std::thread::sleep(std::time::Duration::from_secs(60));
}

#[test]
fn test_c006_real_subprocess_sigkill_crash_recovery() {
    let (base, ws) = unique_ws("sigkill");
    fs::write(ws.join("keep.txt"), "durable-baseline-content").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let cas_root = cas.cas_root().to_path_buf();
    let baseline_id = cas.capture_snapshot("baseline", 0).unwrap();

    // 1. Real SIGKILL while child holds flock and has staged .tmp files in blobs/, manifests/, receipts
    let exe = std::env::current_exe().unwrap();
    for mode in ["hold_lock_with_tmp", "orphan_blob_before_manifest"] {
        let mut child = Command::new(&exe)
            .args([
                "--exact",
                "core::storage_lifecycle_tests::subprocess_sigkill_worker_entry",
                "--nocapture",
            ])
            .env("HEAV3NS_C006_SUBPROCESS_MODE", mode)
            .env("HEAV3NS_C006_CAS_ROOT", &cas_root)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            let n = reader.read_line(&mut line).unwrap();
            assert!(n > 0, "subprocess exited before READY in mode {mode}");
            if line.trim() == "READY" {
                break;
            }
        }
        child.kill().unwrap(); // Real SIGKILL!
        let status = child.wait().unwrap();
        assert!(
            !status.success(),
            "child must terminate abnormally via SIGKILL"
        );

        // On restart, kernel immediately releases flock and open() deterministically reconciles!
        let mut restarted = WorkspaceSnapshotCas::open(&ws);
        let stats = restarted.reconcile().unwrap();
        assert_eq!(
            stats.tmp_blobs_removed, 0,
            "second reconcile must be idempotent"
        );
        assert_eq!(stats.tmp_manifests_removed, 0);
        assert_eq!(stats.orphan_blobs_removed, 0);
        assert!(
            !cas_root
                .join("blobs")
                .join("deadbeef0011.tmp.99999.1000.1")
                .exists(),
            "tmp blob must be reclaimed after SIGKILL"
        );
        assert!(
            !cas_root
                .join("manifests")
                .join(".tmp_1000_snap_9_99999_1.json")
                .exists(),
            "tmp manifest must be reclaimed after SIGKILL"
        );
        assert!(
            !cas_root.join(".receipts.jsonl.tmp.99999.1000.1").exists(),
            "tmp receipts must be reclaimed after SIGKILL"
        );
        assert!(
            !cas_root
                .join("blobs")
                .join("000000000000000000000000000000000000000000000000000000000000cafe")
                .exists(),
            "uncommitted orphan blob must be reclaimed after SIGKILL"
        );

        // Baseline snapshot must survive SIGKILL + reconciliation intact and restorable!
        fs::write(ws.join("keep.txt"), "mutated").unwrap();
        restarted.restore_full_snapshot(&baseline_id).unwrap();
        assert_eq!(
            fs::read_to_string(ws.join("keep.txt")).unwrap(),
            "durable-baseline-content"
        );
    }

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c006_concurrent_gc_preserves_sibling_live_blobs_and_caps_manifests() {
    let (base, ws) = unique_ws("concurrent-gc");
    let mut parent = WorkspaceSnapshotCas::open(&ws);
    let mut worker = WorkspaceSnapshotCas::open(&ws);
    let cas_root = parent.cas_root().to_path_buf();

    // Baseline + sibling worker snapshot + 30 parent snapshots (total 32 <= 40, so worker_snap stays live)
    fs::write(ws.join("shared.txt"), "baseline-v0").unwrap();
    let _base_snap = parent.capture_snapshot("base", 0).unwrap();
    fs::write(ws.join("shared.txt"), "worker-exclusive-content-v1").unwrap();
    let worker_snap = worker.capture_snapshot("worker-snap", 1).unwrap();
    for i in 0..30 {
        fs::write(ws.join("shared.txt"), format!("parent-version-{i}")).unwrap();
        parent
            .capture_snapshot(&format!("p-{i}"), (i + 2) as u64)
            .unwrap();
    }
    // Worker snapshot MUST still be restorable (not corrupted by parent's GC)!
    worker.restore_full_snapshot(&worker_snap).unwrap();
    assert_eq!(
        fs::read_to_string(ws.join("shared.txt")).unwrap(),
        "worker-exclusive-content-v1"
    );

    // Now push well past 40 manifests across both instances: on-disk manifest count MUST stay <= 40
    // AND every retained manifest's blobs MUST exist on disk!
    for i in 30..55 {
        fs::write(ws.join("shared.txt"), format!("parent-version-{i}")).unwrap();
        parent
            .capture_snapshot(&format!("p-{i}"), (i + 2) as u64)
            .unwrap();
    }
    let manifests_on_disk = fs::read_dir(cas_root.join("manifests")).unwrap().count();
    let (blob_cnt, blob_logical, blob_alloc) = dir_disk_stats(&cas_root.join("blobs"));
    assert!(
        manifests_on_disk <= MAX_STORED_SNAPSHOTS,
        "manifests_on_disk={manifests_on_disk} exceeded {MAX_STORED_SNAPSHOTS}"
    );
    let fresh = WorkspaceSnapshotCas::open(&ws);
    for snap in fresh.snapshots() {
        for (rel, entry) in &snap.files {
            assert!(
                cas_root.join("blobs").join(&entry.sha256).is_file(),
                "retained manifest {} missing blob {} for {rel}",
                snap.id,
                entry.sha256
            );
        }
    }
    println!(
        "AFTER_CONCURRENT_GC: manifests_on_disk={manifests_on_disk} blobs={blob_cnt} blob_logical={blob_logical} blob_alloc={blob_alloc}"
    );

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c006_300_concurrent_workers_enforce_budget_and_integrity() {
    let (base, ws) = unique_ws("300-workers");
    let budget = 256 * 1024u64; // 256 KiB hard ceiling
    fs::write(ws.join("seed.txt"), "seed-v0").unwrap();
    let init = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(budget);
    let cas_root = init.cas_root().to_path_buf();
    drop(init);

    let successes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut handles = Vec::new();
    for worker_id in 0..300usize {
        let ws_clone = ws.clone();
        let ok_cnt = std::sync::Arc::clone(&successes);
        handles.push(std::thread::spawn(move || {
            let mut cas = WorkspaceSnapshotCas::open(&ws_clone).with_max_cas_bytes(budget);
            let _ = fs::write(
                ws_clone.join(format!("w_{}.txt", worker_id % 8)),
                format!("worker-{worker_id}-{}", "X".repeat(512)),
            );
            if cas
                .capture_snapshot(&format!("w-{worker_id}"), worker_id as u64)
                .is_ok()
            {
                ok_cnt.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let ok_total = successes.load(std::sync::atomic::Ordering::Relaxed);
    let manifests_on_disk = fs::read_dir(cas_root.join("manifests")).unwrap().count();
    let (blob_cnt, blob_logical, blob_alloc) = dir_disk_stats(&cas_root.join("blobs"));
    let (_, manifest_logical, _) = dir_disk_stats(&cas_root.join("manifests"));
    assert!(ok_total > 0, "at least one worker capture must succeed");
    assert!(manifests_on_disk > 0, "manifests_on_disk must be > 0");
    assert!(
        manifests_on_disk <= MAX_STORED_SNAPSHOTS,
        "300 workers exceeded manifest cap: {manifests_on_disk}"
    );
    assert!(
        blob_logical + manifest_logical <= budget,
        "300 workers exceeded CAS byte budget: {} > {budget}",
        blob_logical + manifest_logical
    );
    let check = WorkspaceSnapshotCas::open(&ws);
    for snap in check.snapshots() {
        for entry in snap.files.values() {
            assert!(cas_root.join("blobs").join(&entry.sha256).is_file());
        }
    }
    println!(
        "AFTER_300_WORKERS: manifests={manifests_on_disk} blobs={blob_cnt} blob_logical={blob_logical} blob_alloc={blob_alloc} budget={budget}"
    );

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c006_prewrite_budget_exhaustion_dedup_and_shared_cas_survival() {
    let (base, ws) = unique_ws("budget-dedup");
    let budget = 32 * 1024u64; // 32 KiB
    let mut cas = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(budget);
    let cas_root = cas.cas_root().to_path_buf();

    // 1. Deduplication: 10 identical 2 KiB files must only consume ~2 KiB on disk, NOT 20 KiB!
    let dup_payload = "D".repeat(2048);
    for i in 0..10 {
        fs::write(ws.join(format!("dup_{i}.txt")), &dup_payload).unwrap();
    }
    let baseline_id = cas.capture_snapshot("baseline-dedup", 0).unwrap();
    let (blob_cnt_after_dedup, blob_logical_after_dedup, _) =
        dir_disk_stats(&cas_root.join("blobs"));
    assert_eq!(
        blob_cnt_after_dedup, 1,
        "10 identical files must deduplicate to 1 blob"
    );
    assert!(
        blob_logical_after_dedup < 2048,
        "compressible 2048-byte blob should compress smaller than raw, got {blob_logical_after_dedup}"
    );

    // 2. Non-destructive budget rejection: commit a second (non-baseline) snapshot first,
    // then attempt an oversize incompressible snapshot (baseline + incoming > budget) -> MUST reject WITHOUT
    // deleting the existing non-baseline snapshot or writing new blobs!
    let mut rng = 0x1234_5678_9abc_def0u64;
    let mut next_random = |len: usize| -> Vec<u8> {
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let b = rng.to_le_bytes();
            let take = (len - out.len()).min(8);
            out.extend_from_slice(&b[..take]);
        }
        out
    };
    fs::write(ws.join("extra.txt"), "keep-me-intact").unwrap();
    let second_snap = cas.capture_snapshot("second-turn", 1).unwrap();
    let manifests_before_reject = fs::read_dir(cas_root.join("manifests")).unwrap().count();
    assert_eq!(manifests_before_reject, 2);

    fs::write(ws.join("huge.bin"), next_random(33 * 1024)).unwrap();
    let err = cas
        .capture_snapshot("oversize-turn", 2)
        .expect_err("must reject write exceeding workspace CAS budget");
    assert!(
        err.contains("CAS_BUDGET_EXCEEDED"),
        "expected explicit CAS_BUDGET_EXCEEDED error, got: {err}"
    );
    assert_eq!(
        fs::read_dir(cas_root.join("manifests")).unwrap().count(),
        2,
        "rejected write must NOT destructively evict existing non-baseline snapshots"
    );
    fs::remove_file(ws.join("huge.bin")).unwrap();
    fs::write(ws.join("extra.txt"), "mutated").unwrap();
    cas.restore_full_snapshot(&second_snap).unwrap();
    assert_eq!(
        fs::read_to_string(ws.join("extra.txt")).unwrap(),
        "keep-me-intact"
    );

    // Baseline must also remain intact and restorable!
    fs::write(ws.join("dup_0.txt"), "corrupted").unwrap();
    cas.restore_full_snapshot(&baseline_id).unwrap();
    assert_eq!(
        fs::read_to_string(ws.join("dup_0.txt")).unwrap(),
        dup_payload
    );

    // 3. Shared CAS object survival: baseline references dup_payload; run 45 turns mutating another file
    // -> dup_payload blob MUST survive all evictions because baseline still references it!
    for i in 0..45 {
        fs::write(ws.join("rolling.txt"), format!("turn-{i}")).unwrap();
        cas.capture_snapshot(&format!("roll-{i}"), (i + 2) as u64)
            .unwrap();
    }
    fs::write(ws.join("dup_0.txt"), "changed").unwrap();
    cas.restore_full_snapshot(&baseline_id).unwrap();
    assert_eq!(
        fs::read_to_string(ws.join("dup_0.txt")).unwrap(),
        dup_payload
    );

    // 4. Budget-driven eviction must NEVER delete an existing on-disk blob pinned by the incoming snapshot!
    let (base_pin, ws_pin) = unique_ws("budget-pin");
    let mut cas_pin = WorkspaceSnapshotCas::open(&ws_pin).with_max_cas_bytes(28 * 1024);
    let cas_root_pin = cas_pin.cas_root().to_path_buf();
    fs::write(ws_pin.join("base.txt"), "base").unwrap();
    let _s0 = cas_pin.capture_snapshot("base", 0).unwrap();
    let b1_data = next_random(10 * 1024);
    fs::write(ws_pin.join("b1.bin"), &b1_data).unwrap();
    fs::write(ws_pin.join("ephemeral.bin"), next_random(10 * 1024)).unwrap();
    let _s1 = cas_pin.capture_snapshot("turn-1", 1).unwrap();
    // Turn 2 keeps b1.bin (already on disk, only in s1), drops ephemeral.bin, adds b2.bin (10 KiB)
    // -> triggers budget eviction of s1, which frees ephemeral.bin while keeping b1.bin pinned!
    fs::remove_file(ws_pin.join("ephemeral.bin")).unwrap();
    let b2_data = next_random(10 * 1024);
    fs::write(ws_pin.join("b2.bin"), &b2_data).unwrap();
    let s2 = cas_pin.capture_snapshot("turn-2", 2).unwrap();
    fs::write(ws_pin.join("b1.bin"), b"corrupted").unwrap();
    fs::write(ws_pin.join("b2.bin"), b"corrupted").unwrap();
    cas_pin.restore_full_snapshot(&s2).unwrap();
    assert_eq!(fs::read(ws_pin.join("b1.bin")).unwrap(), b1_data);
    assert_eq!(fs::read(ws_pin.join("b2.bin")).unwrap(), b2_data);
    let _ = fs::remove_dir_all(&base_pin);
    let _ = fs::remove_dir_all(&cas_root_pin);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c006_receipts_bounded_compaction_symlinks_and_workspace_isolation() {
    let (base_a, ws_a) = unique_ws("receipts-a");
    let (base_b, ws_b) = unique_ws("receipts-b");
    let mut cas_a = WorkspaceSnapshotCas::open(&ws_a);
    let mut cas_b = WorkspaceSnapshotCas::open(&ws_b);
    let cas_root_a = cas_a.cas_root().to_path_buf();
    let cas_root_b = cas_b.cas_root().to_path_buf();
    assert_ne!(cas_root_a, cas_root_b, "workspaces must be isolated");

    // 1. Exact replay of BEFORE 600-receipt workload (5.07 MiB before -> strictly <= 4 MiB after!)
    for i in 0..600 {
        cas_a.append_turn_receipt(&sample_receipt(i, 4000));
    }
    let receipts_meta = fs::metadata(cas_root_a.join("receipts.jsonl")).unwrap();
    let receipts_len = receipts_meta.len();
    assert!(
        receipts_len <= MAX_RECEIPTS_BYTES,
        "receipts.jsonl ({receipts_len}) exceeded 4 MiB cap"
    );
    let recent = cas_a.load_recent_receipts(10);
    assert_eq!(recent.len(), 10);
    assert_eq!(recent.last().unwrap().turn_id, "turn-599");
    // Oversize single receipt (> cap) must be rejected WITHOUT wiping existing receipts!
    let small_cap_cas = WorkspaceSnapshotCas::open(&ws_a).with_max_receipts_bytes(1024);
    small_cap_cas.append_turn_receipt(&sample_receipt(999, 2000));
    let after_oversize = cas_a.load_recent_receipts(10);
    assert_eq!(
        after_oversize.last().unwrap().turn_id,
        "turn-599",
        "oversize single receipt must NEVER wipe existing receipts.jsonl"
    );
    println!(
        "AFTER_RECEIPTS: receipts_jsonl_logical={receipts_len} exceeds_4mib={}",
        receipts_len > MAX_RECEIPTS_BYTES
    );

    // 2. Workspace isolation: capture snapshot in B, run 45 turns + reconcile in A -> B untouched!
    fs::write(ws_b.join("b.txt"), "workspace-b-secret").unwrap();
    let snap_b = cas_b.capture_snapshot("b-base", 0).unwrap();
    for i in 0..45 {
        fs::write(ws_a.join("a.txt"), format!("a-{i}")).unwrap();
        cas_a.capture_snapshot(&format!("a-{i}"), i as u64).unwrap();
    }
    fs::write(ws_b.join("b.txt"), "mutated-b").unwrap();
    cas_b.restore_full_snapshot(&snap_b).unwrap();
    assert_eq!(
        fs::read_to_string(ws_b.join("b.txt")).unwrap(),
        "workspace-b-secret"
    );

    // 3. Symlink boundary: symlink at receipts.jsonl must be refused without touching target!
    #[cfg(unix)]
    {
        let outside = base_b.join("outside-target.txt");
        fs::write(&outside, "do-not-overwrite").unwrap();
        let sym_receipts = cas_root_b.join("receipts.jsonl");
        let _ = fs::remove_file(&sym_receipts);
        std::os::unix::fs::symlink(&outside, &sym_receipts).unwrap();
        cas_b.append_turn_receipt(&sample_receipt(1, 32));
        assert_eq!(
            fs::read_to_string(&outside).unwrap(),
            "do-not-overwrite",
            "symlink target must never be overwritten"
        );
        assert!(
            cas_b.load_recent_receipts(5).is_empty(),
            "symlink receipts.jsonl must be refused on read"
        );
        let _ = fs::remove_file(&sym_receipts);
    }

    // 4. Repeated sessions: 5 open/work/close cycles stabilize disk usage with zero orphan growth
    let mut session_sizes = Vec::new();
    for s in 0..5 {
        let mut sess = WorkspaceSnapshotCas::open(&ws_a);
        for t in 0..15 {
            fs::write(ws_a.join("a.txt"), format!("sess-{s}-turn-{t}")).unwrap();
            sess.capture_snapshot(&format!("s{s}-t{t}"), (s * 15 + t) as u64)
                .unwrap();
        }
        let (_, logical, _) = dir_disk_stats(&cas_root_a.join("blobs"));
        session_sizes.push(logical);
    }
    assert!(
        session_sizes.last().copied().unwrap() <= 4096,
        "repeated sessions should remain bounded, got {session_sizes:?}"
    );
    println!("AFTER_REPEATED_SESSIONS_BLOB_BYTES: {session_sizes:?}");

    let _ = fs::remove_dir_all(&base_a);
    let _ = fs::remove_dir_all(&base_b);
    let _ = fs::remove_dir_all(&cas_root_a);
    let _ = fs::remove_dir_all(&cas_root_b);
}
