// [LAYER: CORE]
#![allow(unused_imports)]
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::IWorkspaceSnapshotCas;
use crate::domain::types::runtime::AgentConfig;
use crate::domain::types::tick_result::{FileChangeReceipt, TurnReceipt};
use crate::domain::ProviderTokenUsage;
use crate::infrastructure::scripted_provider::ScriptedProvider;
use crate::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas_storage::{
    acquire_cas_lock, committed_cas_bytes_locked, load_manifests_with_paths, MAX_STORED_SNAPSHOTS,
};
use crate::infrastructure::workspace_cas_tx::{cas_telemetry, fault_injection::arm_fault};
use crate::infrastructure::workspace_fs_confined::ConfinedWorkspaceDir;
use crate::infrastructure::workspace_restore_tx::{
    has_pending_restore_tx_journal, persist_restore_tx_journal, DestinationInventoryEntry,
    RestoreTxJournal, RestoreTxState, RESTORE_TX_JOURNAL_NAME, RESTORE_TX_JOURNAL_VERSION,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) fn fresh_c011_ws(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("heav3ns-c011-{tag}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let ws = base.join("ws");
    fs::create_dir_all(&ws).unwrap();
    let probe = WorkspaceSnapshotCas::open(&ws);
    let cas_root = probe.cas_root().to_path_buf();
    let _ = fs::remove_dir_all(&cas_root);
    (base, ws, cas_root)
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn uncompressible_bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut s = seed ^ 0x9e37_79b9_7f4a_7c15;
    (0..len)
        .map(|_| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 33) as u8
        })
        .collect()
}

pub(crate) fn wait_for_file(path: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

pub(crate) fn assert_all_manifests_blobs_intact(cas_root: &Path) {
    let manifests = load_manifests_with_paths(cas_root);
    for (_, m) in &manifests {
        for (rel, entry) in &m.files {
            let bp = cas_root.join("blobs").join(&entry.sha256);
            assert!(
                bp.is_file(),
                "Dangling blob '{}' referenced by manifest '{}' ({rel})",
                entry.sha256,
                m.id
            );
        }
    }
}

#[test]
fn test_c011_d1_stale_cache_and_diff_fail_closed() {
    let (base, ws, cas_root) = fresh_c011_ws("d1-stale-diff");
    fs::write(ws.join("a.txt"), vec![b'A'; 12_000]).unwrap();
    let mut handle_a = WorkspaceSnapshotCas::open(&ws);
    let s0 = handle_a.capture_snapshot("s0", 0).unwrap();

    fs::write(ws.join("a.txt"), vec![b'B'; 12_000]).unwrap();
    let s1 = handle_a.capture_snapshot("s1", 1).unwrap();

    // Handle B opens with tight budget so capturing S2 MUST evict S1 and GC S1's blob!
    fs::write(
        ws.join("a.txt"),
        (0..12_000u32)
            .map(|i| ((i * 73 + 19) % 251) as u8)
            .collect::<Vec<u8>>(),
    )
    .unwrap();
    let tight_budget = {
        let lock = acquire_cas_lock(&cas_root).unwrap();
        let cur = committed_cas_bytes_locked(&cas_root, &lock);
        cur + 13_500 // fits S0 + S2, forces eviction of S1
    };
    let mut handle_b = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(tight_budget);
    // Capture S2 via distinct uncompressible payloads until S1 is evicted
    let mut evicted_s1 = false;
    for turn in 2..=6 {
        let noise: Vec<u8> = (0..12_000usize)
            .map(|i| ((i.wrapping_mul(131) ^ (turn * 997)) & 0xff) as u8)
            .collect();
        fs::write(ws.join("a.txt"), &noise).unwrap();
        if handle_b
            .capture_snapshot(&format!("s{turn}"), turn as u64)
            .is_ok()
        {
            let live = load_manifests_with_paths(&cas_root);
            if !live.iter().any(|(_, m)| m.id == s1) {
                evicted_s1 = true;
                break;
            }
        }
    }
    assert!(evicted_s1, "Handle B must evict S1 under tight budget");

    // INT-01: Handle A still holds S1 in its stale RAM cache, yet MUST consult disk and reject S1!
    let err_diff = handle_a
        .diff_between(&s1, None)
        .expect_err("stale Handle A must reject evicted S1 in diff_between");
    assert!(
        err_diff.contains("not found"),
        "expected not found, got: {err_diff}"
    );
    let err_restore = handle_a
        .restore_full_snapshot(&s1)
        .expect_err("stale Handle A must reject evicted S1 in restore");
    assert!(
        err_restore.contains("not found"),
        "expected not found, got: {err_restore}"
    );

    // INT-02: Corrupt a LIVE snapshot's blob on disk -> diff_between MUST fail closed (never empty string)!
    let s0_manifest = load_manifests_with_paths(&cas_root)
        .into_iter()
        .find(|(_, m)| m.id == s0)
        .unwrap()
        .1;
    let s0_blob = cas_root
        .join("blobs")
        .join(&s0_manifest.files["a.txt"].sha256);
    fs::write(&s0_blob, b"CORRUPTED-BLOB-PAYLOAD").unwrap();
    let corrupt_err = handle_a
        .diff_between(&s0, None)
        .expect_err("diff_between must fail closed on corrupt blob");
    assert!(
        !corrupt_err.is_empty(),
        "expected non-empty error on corrupt blob"
    );

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c011_d2_target_snapshot_pinned_against_self_eviction() {
    // Case A: Budget eviction during restore_full_snapshot(S1) where S1 is at manifests[1]
    let (base, ws, cas_root) = fresh_c011_ws("d2-pin-budget");
    fs::write(ws.join("keep.txt"), b"baseline-keep-0").unwrap();
    fs::write(ws.join("chg.txt"), b"baseline-chg-0").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let _s0 = cas.capture_snapshot("s0", 0).unwrap();

    // S1 has unique keep_s1 + unique chg_s1
    let keep_s1: Vec<u8> = (0..10_000usize)
        .map(|i| ((i * 29 + 3) % 251) as u8)
        .collect();
    let chg_s1: Vec<u8> = (0..10_000usize)
        .map(|i| ((i * 41 + 7) % 251) as u8)
        .collect();
    fs::write(ws.join("keep.txt"), &keep_s1).unwrap();
    fs::write(ws.join("chg.txt"), &chg_s1).unwrap();
    let s1 = cas.capture_snapshot("s1", 1).unwrap();

    // S2 keeps keep.txt IDENTICAL to S1 (so keep.txt is NOT in to_restore!) and changes chg.txt
    let chg_s2: Vec<u8> = (0..10_000usize)
        .map(|i| ((i * 59 + 11) % 251) as u8)
        .collect();
    fs::write(ws.join("chg.txt"), &chg_s2).unwrap();
    let s2 = cas.capture_snapshot("s2", 2).unwrap();

    // Set tight budget that fits S0 + S1 + pre-restore(S2), forcing eviction if any non-pinned snap exists
    let cur_bytes = {
        let lock = acquire_cas_lock(&cas_root).unwrap();
        committed_cas_bytes_locked(&cas_root, &lock)
    };
    let mut tight = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(cur_bytes + 800);
    // Abort restore mid-way via fault -> S1 MUST STILL EXIST on disk with ALL its blobs (keep.txt + chg.txt)!
    {
        let _f = arm_fault("restore_rename", 1);
        assert!(tight.restore_full_snapshot(&s1).is_err());
    }
    let live_after_abort = load_manifests_with_paths(&cas_root);
    assert!(
        live_after_abort.iter().any(|(_, m)| m.id == s1),
        "Target S1 must NEVER be evicted by its own failed restore!"
    );
    assert_all_manifests_blobs_intact(&cas_root);

    // Now restore S1 cleanly -> succeeds AND S1 remains intact!
    tight.restore_full_snapshot(&s1).unwrap();
    assert_eq!(fs::read(ws.join("keep.txt")).unwrap(), keep_s1);
    assert_eq!(fs::read(ws.join("chg.txt")).unwrap(), chg_s1);
    assert!(load_manifests_with_paths(&cas_root)
        .iter()
        .any(|(_, m)| m.id == s1));

    // Case C: undo_turn_changes(s1, s2_again, true) under tight budget pins BOTH s1 and s2_again!
    fs::write(ws.join("chg.txt"), &chg_s2).unwrap();
    let s2_again = cas.capture_snapshot("s2-again", 3).unwrap();
    let undo_cur = {
        let lock = acquire_cas_lock(&cas_root).unwrap();
        committed_cas_bytes_locked(&cas_root, &lock)
    };
    let mut tight_undo = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(undo_cur + 800);
    let _ = s2;
    tight_undo.undo_turn_changes(&s1, &s2_again, true).unwrap();
    let after_undo = load_manifests_with_paths(&cas_root);
    assert!(
        after_undo.iter().any(|(_, m)| m.id == s1),
        "pre_turn snapshot must remain pinned during undo"
    );
    assert!(
        after_undo.iter().any(|(_, m)| m.id == s2_again),
        "post_turn snapshot must remain pinned during undo"
    );
    assert_all_manifests_blobs_intact(&cas_root);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);

    // Case B: MAX_STORED_SNAPSHOTS (40) cap eviction when restoring manifests[1] (S1)!
    let (base2, ws2, cas_root2) = fresh_c011_ws("d2-pin-cap40");
    let mut cas2 = WorkspaceSnapshotCas::open(&ws2);
    let mut ids = Vec::new();
    for i in 0..MAX_STORED_SNAPSHOTS {
        fs::write(ws2.join("f.txt"), format!("generation-{i}")).unwrap();
        ids.push(
            cas2.capture_snapshot(&format!("snap-{i}"), i as u64)
                .unwrap(),
        );
    }
    assert_eq!(
        load_manifests_with_paths(&cas_root2).len(),
        MAX_STORED_SNAPSHOTS
    );
    let target_s1 = &ids[1]; // sits at manifests[1]!
    cas2.restore_full_snapshot(target_s1).unwrap();
    assert_eq!(
        fs::read_to_string(ws2.join("f.txt")).unwrap(),
        "generation-1"
    );
    let live2 = load_manifests_with_paths(&cas_root2);
    assert!(live2.iter().any(|(_, m)| m.id == *target_s1), "S1 at manifests[1] must NOT be evicted by MAX_STORED_SNAPSHOTS cap during its own restore!");
    assert_all_manifests_blobs_intact(&cas_root2);

    let _ = fs::remove_dir_all(&base2);
    let _ = fs::remove_dir_all(&cas_root2);
}

#[test]
fn test_c011_d3_manifest_authority_boundary() {
    let (base, ws, cas_root) = fresh_c011_ws("d3-manifest-auth");
    fs::write(ws.join("good.txt"), b"legit").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let s0 = cas.capture_snapshot("s0", 0).unwrap();

    let manifests_dir = cas_root.join("manifests");
    let bad_manifests = [
        (
            "9999999999991_bad1.json",
            r#"{"id":"bad1","label":"x","turn_number":1,"timestamp_ms":9999999999991,"files":{"good.txt":{"sha256":"../../etc/passwd","size":10}}}"#,
        ),
        (
            "9999999999992_bad2.json",
            r#"{"id":"bad2","label":"x","turn_number":2,"timestamp_ms":9999999999992,"files":{"good.txt":{"sha256":"/etc/passwd","size":10}}}"#,
        ),
        (
            "9999999999993_bad3.json",
            r#"{"id":"bad3","label":"x","turn_number":3,"timestamp_ms":9999999999993,"files":{"../../escape.txt":{"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":10}}}"#,
        ),
        (
            "9999999999994_bad4.json",
            r#"{"id":"../evil","label":"x","turn_number":4,"timestamp_ms":9999999999994,"files":{"good.txt":{"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":10}}}"#,
        ),
    ];
    for (fname, body) in bad_manifests {
        fs::write(manifests_dir.join(fname), body).unwrap();
    }

    let loaded = load_manifests_with_paths(&cas_root);
    assert_eq!(
        loaded.len(),
        1,
        "Only valid manifest s0 may load; all 4 crafted manifests must be rejected"
    );
    assert_eq!(loaded[0].1.id, s0);

    for bad_id in ["bad1", "bad2", "bad3", "../evil"] {
        assert!(
            cas.restore_full_snapshot(bad_id).is_err(),
            "restore must reject crafted manifest '{bad_id}'"
        );
        assert!(
            cas.diff_between(bad_id, None).is_err(),
            "diff_between must reject crafted manifest '{bad_id}'"
        );
    }

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c011_d4_engine_restore_undo_vfs_journal_coherence() {
    let (base, ws, cas_root) = fresh_c011_ws("d4-engine-coherence");
    fs::write(ws.join("app.rs"), "fn v0() {}\n").unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let engine = AgentEngine::new(&ws, AgentConfig::default(), provider);

    // Capture baseline S0, then record two CAS turn snapshots S1/S2 + TurnReceipt R2 in engine.turn_receipts!
    let s0 = engine
        .cas
        .lock()
        .unwrap()
        .capture_snapshot("s0", 0)
        .unwrap();
    fs::write(ws.join("app.rs"), "fn v1_turn1() {}\n").unwrap();
    let s1 = engine
        .cas
        .lock()
        .unwrap()
        .capture_snapshot("s1", 1)
        .unwrap();
    fs::write(ws.join("app.rs"), "fn v2_turn2() {}\n").unwrap();
    let s2 = engine
        .cas
        .lock()
        .unwrap()
        .capture_snapshot("s2", 2)
        .unwrap();
    engine.turn_receipts.lock().unwrap().push(TurnReceipt {
        schema: "heav3ns.receipt/v1".into(),
        turn_id: "turn-2".into(),
        frame_index: 2,
        timestamp_ms: 2,
        provider: "test".into(),
        model: "m".into(),
        posture: "auto".into(),
        outcome: "completed".into(),
        duration_ms: 1,
        usage: ProviderTokenUsage::default(),
        billing_display: "0".into(),
        billing_kind: "free".into(),
        estimated_usd: None,
        prefix_hash: "h".into(),
        prefix_status: "ok".into(),
        snapshot_before: Some(s1),
        snapshot_after: Some(s2),
        file_changes: vec![FileChangeReceipt {
            path: "app.rs".into(),
            kind: "modified".into(),
            lines_added: 1,
            lines_removed: 1,
            after_hash: "00000000".into(),
        }],
        commands: vec![],
        approvals: vec![],
        tools_run: 1,
        not_recorded: vec![],
        claim_ceiling: vec![],
        ci_gate: None,
        orchestration: None,
        diagnostics: None,
    });

    // Mutate app.rs via TransactionJournal + stage a VFS overlay
    engine.tools().begin_turn(2);
    engine
        .tools()
        .journal
        .lock()
        .unwrap()
        .record_mutation("write_file", &ws.join("app.rs"));
    fs::write(ws.join("app.rs"), "fn v1_dirty() {}\n").unwrap();
    engine
        .vfs()
        .lock()
        .unwrap()
        .stage_write("staged.rs", "fn staged() {}\n", None);

    // INT-06 (incl. F-02): `/restore <s0>` MUST clear TransactionJournal, SessionVfs, AND turn_receipts!
    let reply = engine
        .handle_slash_command(&format!("/restore {s0}"))
        .unwrap();
    assert!(
        reply.contains("restored"),
        "unexpected /restore reply: {reply}"
    );
    assert_eq!(
        fs::read_to_string(ws.join("app.rs")).unwrap(),
        "fn v0() {}\n"
    );
    assert!(
        engine.tools().journal.lock().unwrap().history().is_empty(),
        "/restore must clear stale TransactionJournal"
    );
    assert!(
        engine.vfs().lock().unwrap().export_staged().is_empty(),
        "/restore must clear stale SessionVfs"
    );
    assert!(
        engine.turn_receipts.lock().unwrap().is_empty(),
        "/restore must clear stale turn_receipts (F-02)"
    );

    // Subsequent `/undo` AND `/undo --force` MUST NOT replay pre-restore S1/S2 or journal edits over restored S0!
    assert_eq!(
        engine.undo_last_turn(false).unwrap()["restoredCount"]
            .as_u64()
            .unwrap_or(0),
        0
    );
    assert_eq!(
        engine.undo_last_turn(true).unwrap()["restoredCount"]
            .as_u64()
            .unwrap_or(0),
        0
    );
    assert_eq!(
        fs::read_to_string(ws.join("app.rs")).unwrap(),
        "fn v0() {}\n"
    );

    // INT-07a: Pending crashed Publishing journal exists -> `/commit` MUST acquire CasLock & recover journal FIRST!
    let old_bytes = b"fn v0() {}\n";
    let old_sha = sha256_hex(old_bytes);
    let tgt_bytes = b"fn torn_uncommitted() {}\n";
    let tgt_sha = sha256_hex(tgt_bytes);
    let bak_rel = ".bak.heav3ns-cas-tmp-c11-1-1";
    let stg_rel = ".stg.heav3ns-cas-tmp-c11-1-2";
    fs::write(ws.join(bak_rel), old_bytes).unwrap();
    fs::write(ws.join("app.rs"), tgt_bytes).unwrap(); // simulated torn publish!
    let root_id = ConfinedWorkspaceDir::open(&ws).unwrap().root_id();
    let j = RestoreTxJournal {
        version: RESTORE_TX_JOURNAL_VERSION,
        tx_id: "c11-torn-commit".into(),
        workspace_root: ws.clone(),
        root_id,
        state: RestoreTxState::Publishing,
        entries: vec![DestinationInventoryEntry {
            rel_path: "app.rs".into(),
            expected_old_sha256: Some(old_sha),
            expected_old_size: Some(old_bytes.len() as u64),
            expected_old_was_dir: false,
            target_sha256: Some(tgt_sha),
            target_size: Some(tgt_bytes.len() as u64),
            staged_tmp_rel: Some(stg_rel.into()),
            backup_tmp_rel: Some(bak_rel.into()),
        }],
        created_dirs: vec![],
    };
    persist_restore_tx_journal(&cas_root, &j).unwrap();
    engine
        .vfs()
        .lock()
        .unwrap()
        .stage_write("new_vfs.rs", "fn committed() {}\n", None);
    let commit_reply = engine.handle_slash_command("/commit").unwrap();
    assert!(
        commit_reply.contains("Committed 1 staged file"),
        "unexpected /commit reply: {commit_reply}"
    );
    assert!(
        !has_pending_restore_tx_journal(&cas_root).unwrap(),
        "/commit must recover pending journal first"
    );
    assert_eq!(
        fs::read_to_string(ws.join("app.rs")).unwrap(),
        "fn v0() {}\n",
        "torn app.rs must be rolled back before commit"
    );
    assert_eq!(
        fs::read_to_string(ws.join("new_vfs.rs")).unwrap(),
        "fn committed() {}\n"
    );

    // INT-07b: Corrupt RestoreTxJournal -> `/commit` AND fallback `undo_last_turn` MUST fail closed!
    fs::write(cas_root.join(RESTORE_TX_JOURNAL_NAME), "{CORRUPT_JSON").unwrap();
    engine
        .vfs()
        .lock()
        .unwrap()
        .stage_write("blocked.rs", "should-not-write", None);
    let bad_commit = engine.handle_slash_command("/commit").unwrap();
    assert!(
        bad_commit.contains("CAS_JOURNAL_CORRUPT"),
        "corrupt journal must block /commit: {bad_commit}"
    );
    assert!(
        !ws.join("blocked.rs").exists(),
        "blocked.rs must NEVER be written under corrupt journal"
    );

    engine
        .tools()
        .journal
        .lock()
        .unwrap()
        .record_mutation("write_file", &ws.join("app.rs"));
    let bad_undo = engine
        .undo_last_turn(false)
        .expect_err("fallback undo_last_turn must fail closed on corrupt journal");
    assert!(bad_undo.contains("CAS_JOURNAL_CORRUPT"), "got: {bad_undo}");

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c011_d5_receipt_lock_fail_closed_and_reconcile_dir_sync() {
    let (base, ws, cas_root) = fresh_c011_ws("d5-receipt-sync");
    fs::write(ws.join("a.txt"), b"hello").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let _s0 = cas.capture_snapshot("s0", 0).unwrap();
    let r = TurnReceipt {
        schema: "heav3ns.receipt/v1".into(),
        turn_id: "turn-1".into(),
        frame_index: 1,
        timestamp_ms: 1,
        provider: "test".into(),
        model: "m".into(),
        posture: "ask".into(),
        outcome: "completed".into(),
        duration_ms: 1,
        usage: ProviderTokenUsage::default(),
        billing_display: "0".into(),
        billing_kind: "free".into(),
        estimated_usd: None,
        prefix_hash: "h".into(),
        prefix_status: "ok".into(),
        snapshot_before: None,
        snapshot_after: None,
        file_changes: vec![],
        commands: vec![],
        approvals: vec![],
        tools_run: 0,
        not_recorded: vec![],
        claim_ceiling: vec![],
        ci_gate: None,
        orchestration: None,
        diagnostics: None,
    };
    cas.append_turn_receipt(&r);
    assert_eq!(cas.load_recent_receipts(10).len(), 1);

    // Plant leftover temp manifest & temp receipt -> reconcile must clean BOTH and sync dirs!
    fs::write(
        cas_root.join("manifests").join(".tmp_999_stale.json"),
        b"partial",
    )
    .unwrap();
    fs::write(cas_root.join(".receipts.jsonl.tmp.999.1.0"), b"partial").unwrap();
    let before = cas_telemetry::snapshot();
    let stats = cas.reconcile().unwrap();
    let delta = cas_telemetry::delta(before, cas_telemetry::snapshot());
    assert_eq!(stats.tmp_manifests_removed, 1);
    assert_eq!(stats.tmp_receipts_removed, 1);
    assert!(
        delta.dir_syncs >= 2,
        "reconcile must sync both manifests/ and cas_root when cleaning their temps; got {}",
        delta.dir_syncs
    );

    // Symlink attack at .cas.lock -> load_recent_receipts MUST fail closed (return empty, NOT read unlocked)!
    #[cfg(unix)]
    {
        let lock_path = cas_root.join(".cas.lock");
        let _ = fs::remove_file(&lock_path);
        std::os::unix::fs::symlink(ws.join("a.txt"), &lock_path).unwrap();
        assert!(
            cas.load_recent_receipts(10).is_empty(),
            "load_recent_receipts must fail closed when .cas.lock is a symlink!"
        );
        let _ = fs::remove_file(&lock_path);
    }

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

