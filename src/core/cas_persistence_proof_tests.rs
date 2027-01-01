// [LAYER: CORE]
#![allow(unused_imports)]
use crate::domain::interfaces::IWorkspaceSnapshotCas;
use crate::domain::types::tick_result::TurnReceipt;
use crate::domain::ProviderTokenUsage;
use crate::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas_storage::{acquire_cas_lock, committed_cas_bytes_locked};
use crate::infrastructure::workspace_cas_tx::{cas_telemetry, fault_injection::arm_fault};
use crate::infrastructure::workspace_fs_confined::ConfinedWorkspaceDir;
use crate::infrastructure::workspace_restore_tx::{
    persist_restore_tx_journal, recover_restore_tx_journal, DestinationInventoryEntry,
    RestoreTxJournal, RestoreTxState, RESTORE_TX_JOURNAL_NAME, RESTORE_TX_JOURNAL_VERSION,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) fn fresh_c010_ws(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("heav3ns-c010-{tag}-{}-{id}", std::process::id()));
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

pub(crate) fn count_matching(dir: &Path, needle: &str) -> usize {
    fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().contains(needle))
                .count()
        })
        .unwrap_or(0)
}

pub(crate) fn actual_cas_disk_bytes(cas_root: &Path) -> u64 {
    let mut total = 0u64;
    for sub in ["blobs", "manifests"] {
        if let Ok(rd) = fs::read_dir(cas_root.join(sub)) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.contains(".tmp.") || name.starts_with(".tmp_") {
                    continue;
                }
                if let Ok(m) = e.metadata() {
                    if m.is_file() {
                        total = total.saturating_add(m.len());
                    }
                }
            }
        }
    }
    total
}

#[test]
fn test_c010_contradictory_journals_cross_ws_escape_and_budget_receipts() {
    let (base, ws, cas_root) = fresh_c010_ws("contradictory-and-guards");
    fs::create_dir_all(ws.join("src")).unwrap();
    fs::create_dir_all(ws.join("unrelated_empty_dir")).unwrap();
    fs::write(ws.join("README.md"), b"IMPORTANT-USER-DATA").unwrap();
    fs::write(ws.join("src/main.rs"), b"fn main() {}").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let _s0 = cas.capture_snapshot("s0", 0).unwrap();
    let root_id = ConfinedWorkspaceDir::open(&ws).unwrap().root_id();
    let valid_h = sha256_hex(b"valid");
    let readme_h = sha256_hex(b"IMPORTANT-USER-DATA");
    let jpath = cas_root.join(RESTORE_TX_JOURNAL_NAME);

    let mk = |rel: &str,
              old_h: Option<String>,
              old_sz: Option<u64>,
              was_dir: bool,
              tgt_h: Option<String>,
              tgt_sz: Option<u64>,
              stg: Option<&str>,
              bak: Option<&str>| {
        DestinationInventoryEntry {
            rel_path: rel.to_string(),
            expected_old_sha256: old_h,
            expected_old_size: old_sz,
            expected_old_was_dir: was_dir,
            target_sha256: tgt_h,
            target_size: tgt_sz,
            staged_tmp_rel: stg.map(ToString::to_string),
            backup_tmp_rel: bak.map(ToString::to_string),
        }
    };

    // D3: ALL contradictory valid-JSON v2 journals must fail closed with CAS_JOURNAL_CORRUPT
    //     and NEVER touch README.md, src/main.rs, or unrelated_empty_dir!
    let bad_journals = vec![
        // 1. User file masquerading as staged_tmp_rel
        RestoreTxJournal {
            version: 2,
            tx_id: "b1".into(),
            workspace_root: ws.clone(),
            root_id,
            state: RestoreTxState::Staged,
            entries: vec![mk(
                "a.txt",
                None,
                None,
                false,
                Some(valid_h.clone()),
                Some(5),
                Some("README.md"),
                None,
            )],
            created_dirs: vec![],
        },
        // 2. User file masquerading as backup_tmp_rel
        RestoreTxJournal {
            version: 2,
            tx_id: "b2".into(),
            workspace_root: ws.clone(),
            root_id,
            state: RestoreTxState::Committed,
            entries: vec![mk(
                "a.txt",
                Some(valid_h.clone()),
                Some(5),
                false,
                Some(valid_h.clone()),
                Some(5),
                Some(".s.heav3ns-cas-tmp-1"),
                Some("src/main.rs"),
            )],
            created_dirs: vec![],
        },
        // 3. D3 Counterexample #1: expected_old_sha256=Some with backup_tmp_rel=None (would have unlinked README.md!)
        RestoreTxJournal {
            version: 2,
            tx_id: "b3".into(),
            workspace_root: ws.clone(),
            root_id,
            state: RestoreTxState::Publishing,
            entries: vec![mk(
                "README.md",
                Some(valid_h.clone()),
                Some(5),
                false,
                Some(readme_h),
                Some(19),
                Some(".s.heav3ns-cas-tmp-1"),
                None,
            )],
            created_dirs: vec![],
        },
        // 4. D3 Counterexample #2: unrelated created_dirs (would have rmdir'd unrelated_empty_dir!)
        RestoreTxJournal {
            version: 2,
            tx_id: "b4".into(),
            workspace_root: ws.clone(),
            root_id,
            state: RestoreTxState::Publishing,
            entries: vec![mk(
                "a.txt",
                None,
                None,
                false,
                Some(valid_h.clone()),
                Some(5),
                Some(".s.heav3ns-cas-tmp-1"),
                None,
            )],
            created_dirs: vec!["unrelated_empty_dir".into()],
        },
        // 5. Duplicate rel_path
        RestoreTxJournal {
            version: 2,
            tx_id: "b5".into(),
            workspace_root: ws.clone(),
            root_id,
            state: RestoreTxState::Staged,
            entries: vec![
                mk(
                    "a.txt",
                    None,
                    None,
                    false,
                    Some(valid_h.clone()),
                    Some(5),
                    Some(".s1.heav3ns-cas-tmp-1"),
                    None,
                ),
                mk(
                    "a.txt",
                    None,
                    None,
                    false,
                    Some(valid_h.clone()),
                    Some(5),
                    Some(".s2.heav3ns-cas-tmp-2"),
                    None,
                ),
            ],
            created_dirs: vec![],
        },
        // 6. target_sha256=Some with staged_tmp_rel=None
        RestoreTxJournal {
            version: 2,
            tx_id: "b6".into(),
            workspace_root: ws.clone(),
            root_id,
            state: RestoreTxState::Publishing,
            entries: vec![mk(
                "a.txt",
                None,
                None,
                false,
                Some(valid_h.clone()),
                Some(5),
                None,
                None,
            )],
            created_dirs: vec![],
        },
        // 7. Invalid hex SHA-256 & empty entries
        RestoreTxJournal {
            version: 2,
            tx_id: "b7".into(),
            workspace_root: ws.clone(),
            root_id,
            state: RestoreTxState::Staged,
            entries: vec![],
            created_dirs: vec![],
        },
    ];
    for (idx, bj) in bad_journals.iter().enumerate() {
        persist_restore_tx_journal(&cas_root, bj).unwrap();
        let err = cas
            .reconcile()
            .expect_err(&format!("bad journal #{idx} must fail closed"));
        assert!(
            err.contains("CAS_JOURNAL_CORRUPT"),
            "bad journal #{idx} got: {err}"
        );
        assert!(jpath.exists(), "corrupt journal must stay intact");
        assert_eq!(
            fs::read(ws.join("README.md")).unwrap(),
            b"IMPORTANT-USER-DATA"
        );
        assert_eq!(fs::read(ws.join("src/main.rs")).unwrap(), b"fn main() {}");
        assert!(
            ws.join("unrelated_empty_dir").is_dir(),
            "unrelated empty user dir must NEVER be removed"
        );
    }
    fs::remove_file(&jpath).unwrap();

    // D4 + R2: WorkspaceSnapshotCas::open(&ws_a) — BOTH when ws_a is a valid dir AND when ws_a is
    //          deleted/unopenable (confined=None) — MUST NEVER follow a crafted journal pointing to ws_b!
    let ws_b = base.join("ws_b_victim");
    fs::create_dir_all(&ws_b).unwrap();
    let victim_tmp = ".victim.heav3ns-cas-tmp-1-1-1";
    fs::write(ws_b.join(victim_tmp), b"DO-NOT-TOUCH-WS-B").unwrap();
    let root_b = ConfinedWorkspaceDir::open(&ws_b).unwrap().root_id();
    let cross_j = RestoreTxJournal {
        version: RESTORE_TX_JOURNAL_VERSION,
        tx_id: "cross-ws-escape".to_string(),
        workspace_root: ws_b.clone(),
        root_id: root_b,
        state: RestoreTxState::Staged,
        entries: vec![mk(
            "x.txt",
            None,
            None,
            false,
            Some(valid_h.clone()),
            Some(5),
            Some(victim_tmp),
            None,
        )],
        created_dirs: Vec::new(),
    };
    persist_restore_tx_journal(&cas_root, &cross_j).unwrap();
    let mut reopened_a = WorkspaceSnapshotCas::open(&ws);
    assert!(
        ws_b.join(victim_tmp).exists(),
        "open(&ws_a) MUST NEVER unlink files inside ws_b!"
    );
    assert!(reopened_a
        .reconcile()
        .unwrap_err()
        .contains("CAS_WORKSPACE_IDENTITY_CHANGED"));
    // R2: Even when `ws_missing` cannot be opened by ConfinedWorkspaceDir (confined=None), open() must fail closed!
    let ws_missing = base.join("ws_missing_dir");
    let probe_m = WorkspaceSnapshotCas::open(&ws_missing);
    let cas_missing = probe_m.cas_root().to_path_buf();
    persist_restore_tx_journal(&cas_missing, &cross_j).unwrap();
    let _reopened_m = WorkspaceSnapshotCas::open(&ws_missing);
    assert!(
        ws_b.join(victim_tmp).exists(),
        "R2: open(&missing_ws) with confined=None MUST NEVER touch ws_b!"
    );
    let _ = fs::remove_dir_all(&cas_missing);
    fs::remove_file(&jpath).unwrap();

    // D7: JSON-escaped control bytes in snapshot label MUST NOT trigger destructive eviction of S1!
    let ws_bgt = base.join("ws_bgt");
    fs::create_dir_all(&ws_bgt).unwrap();
    let probe_bgt = WorkspaceSnapshotCas::open(&ws_bgt);
    let cas_bgt = probe_bgt.cas_root().to_path_buf();
    let _ = fs::remove_dir_all(&cas_bgt);
    drop(probe_bgt);
    let mut c_bgt = WorkspaceSnapshotCas::open(&ws_bgt).with_max_cas_bytes(9_500);
    let prng = |len: usize, mut s: u64| -> Vec<u8> {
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
    };
    fs::write(ws_bgt.join("base.txt"), prng(200, 11)).unwrap();
    let _b0 = c_bgt.capture_snapshot("b0", 0).unwrap();
    fs::write(ws_bgt.join("eph.bin"), prng(4500, 22)).unwrap();
    let _b1 = c_bgt.capture_snapshot("b1", 1).unwrap();
    fs::remove_file(ws_bgt.join("eph.bin")).unwrap();
    fs::write(ws_bgt.join("big.bin"), prng(8200, 33)).unwrap();
    let ctrl_label = "\x01".repeat(250); // expands 6x to 1500 bytes in JSON!
    assert!(c_bgt
        .capture_snapshot(&ctrl_label, 2)
        .unwrap_err()
        .contains("CAS_BUDGET_EXCEEDED"));
    assert_eq!(
        c_bgt.snapshots().len(),
        2,
        "S1 must NOT be evicted due to JSON-escaped label underestimation"
    );
    let _ = fs::remove_dir_all(&cas_bgt);

    // D8: Torn trailing line (no newline) in receipts.jsonl must be healed on next append_turn_receipt!
    let rpath = cas_root.join("receipts.jsonl");
    fs::write(&rpath, b"{\"truncated_torn_line\":true").unwrap();
    let receipt = TurnReceipt {
        schema: "heav3ns.turn_receipt.v1".into(),
        turn_id: "healed-receipt".into(),
        frame_index: 7,
        timestamp_ms: 12345,
        provider: "test".into(),
        model: "test".into(),
        posture: "auto".into(),
        outcome: "completed".into(),
        duration_ms: 1,
        usage: ProviderTokenUsage::default(),
        billing_display: "0".into(),
        billing_kind: "free".into(),
        estimated_usd: None,
        prefix_hash: "abcd".into(),
        prefix_status: "stable".into(),
        snapshot_before: Some("s0".into()),
        snapshot_after: Some("s1".into()),
        file_changes: Vec::new(),
        commands: Vec::new(),
        approvals: Vec::new(),
        tools_run: 0,
        not_recorded: Vec::new(),
        claim_ceiling: Vec::new(),
        ci_gate: None,
        orchestration: None,
        diagnostics: None,
    };
    cas.append_turn_receipt(&receipt);
    let loaded = cas.load_recent_receipts(10);
    assert_eq!(
        loaded.len(),
        1,
        "post-torn receipt must NOT be fused onto torn line"
    );
    assert_eq!(loaded[0].turn_id, "healed-receipt");

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c010_ambiguous_outcomes_post_commit_edit_and_nonempty_dir_rollback() {
    let (base, ws, cas_root) = fresh_c010_ws("ambiguous-and-d2");
    fs::write(ws.join("a.txt"), b"OLD-A").unwrap();
    fs::write(ws.join("b.txt"), b"OLD-B").unwrap();
    fs::write(ws.join("extra.txt"), b"OLD-EXTRA").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let _s_old = cas.capture_snapshot("old", 0).unwrap();
    let root_id = ConfinedWorkspaceDir::open(&ws).unwrap().root_id();

    // 1. Ambiguous Phase 4B (BackedUp) + leftover .restore.staging.tmp.* coexisting
    let bak_a = ".baka.heav3ns-cas-tmp-10-1-1";
    let bak_extra = ".bakx.heav3ns-cas-tmp-10-1-2";
    let bak_b = ".bakb.heav3ns-cas-tmp-10-1-3";
    let stg_a = ".stga.heav3ns-cas-tmp-10-1-4";
    let stg_b = ".stgb.heav3ns-cas-tmp-10-1-5";
    fs::hard_link(ws.join("a.txt"), ws.join(bak_a)).unwrap();
    fs::rename(ws.join("extra.txt"), ws.join(bak_extra)).unwrap();
    fs::write(ws.join(stg_a), b"NEW-A").unwrap();
    fs::write(ws.join(stg_b), b"NEW-B").unwrap();
    let orphan_jtmp = cas_root.join(".restore.staging.tmp.99999.1.0");
    fs::write(&orphan_jtmp, b"{truncated").unwrap();
    let amb_j = RestoreTxJournal {
        version: RESTORE_TX_JOURNAL_VERSION,
        tx_id: "rtx-amb-4b".into(),
        workspace_root: ws.clone(),
        root_id,
        state: RestoreTxState::BackedUp,
        entries: vec![
            DestinationInventoryEntry {
                rel_path: "a.txt".into(),
                expected_old_sha256: Some(sha256_hex(b"OLD-A")),
                expected_old_size: Some(5),
                expected_old_was_dir: false,
                target_sha256: Some(sha256_hex(b"NEW-A")),
                target_size: Some(5),
                staged_tmp_rel: Some(stg_a.into()),
                backup_tmp_rel: Some(bak_a.into()),
            },
            DestinationInventoryEntry {
                rel_path: "extra.txt".into(),
                expected_old_sha256: Some(sha256_hex(b"OLD-EXTRA")),
                expected_old_size: Some(9),
                expected_old_was_dir: false,
                target_sha256: None,
                target_size: None,
                staged_tmp_rel: None,
                backup_tmp_rel: Some(bak_extra.into()),
            },
            DestinationInventoryEntry {
                rel_path: "b.txt".into(),
                expected_old_sha256: Some(sha256_hex(b"OLD-B")),
                expected_old_size: Some(5),
                expected_old_was_dir: false,
                target_sha256: Some(sha256_hex(b"NEW-B")),
                target_size: Some(5),
                staged_tmp_rel: Some(stg_b.into()),
                backup_tmp_rel: Some(bak_b.into()),
            },
        ],
        created_dirs: Vec::new(),
    };
    persist_restore_tx_journal(&cas_root, &amb_j).unwrap();
    cas.reconcile().unwrap();
    assert!(!orphan_jtmp.exists());
    assert_eq!(fs::read(ws.join("a.txt")).unwrap(), b"OLD-A");
    assert_eq!(fs::read(ws.join("b.txt")).unwrap(), b"OLD-B");
    assert_eq!(fs::read(ws.join("extra.txt")).unwrap(), b"OLD-EXTRA");
    assert_eq!(count_matching(&ws, ".heav3ns-cas-tmp-"), 0);

    // 2. D2 + MP5: Post-commit cleanup fault returns Ok -> user legitimately edits a.txt ->
    //    subsequent capture_snapshot & read_transaction succeed WITHOUT bricking CAS!
    fs::write(ws.join("a.txt"), b"GEN2-A").unwrap();
    fs::write(ws.join("b.txt"), b"GEN2-B").unwrap();
    let s_gen2 = cas.capture_snapshot("gen2", 1).unwrap();
    fs::write(ws.join("a.txt"), b"OLD-A").unwrap();
    fs::write(ws.join("b.txt"), b"OLD-B").unwrap();
    let _fc = arm_fault("tx_post_commit_cleanup", 2);
    cas.restore_full_snapshot(&s_gen2)
        .expect("Committed restore must return Ok even if cleanup fails");
    drop(_fc);
    assert!(cas_root.join(RESTORE_TX_JOURNAL_NAME).exists());
    assert_eq!(count_matching(&ws, ".heav3ns-cas-tmp-"), 1);
    // Legitimate user edit right after Ok return!
    fs::write(ws.join("a.txt"), b"USER-LEGITIMATE-POST-COMMIT-EDIT").unwrap();
    let _s_after_edit = cas
        .capture_snapshot("post-commit-edit", 2)
        .expect("MUST NOT brick on legitimate post-commit edit!");
    assert_eq!(
        fs::read(ws.join("a.txt")).unwrap(),
        b"USER-LEGITIMATE-POST-COMMIT-EDIT"
    );
    assert_eq!(count_matching(&ws, ".heav3ns-cas-tmp-"), 0);
    assert!(!cas_root.join(RESTORE_TX_JOURNAL_NAME).exists());

    // 3. MP5: Non-empty/untracked-child `dir -> file` conflict rollback preserves dir + tracked + ignored child!
    fs::write(ws.join("slot"), b"REGULAR-FILE-TARGET").unwrap();
    let s_slot_file = cas.capture_snapshot("slot-file", 3).unwrap();
    fs::remove_file(ws.join("slot")).unwrap();
    fs::create_dir_all(ws.join("slot/.build")).unwrap();
    fs::write(ws.join("slot/tracked.txt"), b"TRACKED-CHILD").unwrap();
    fs::write(ws.join("slot/.build/ignored.bin"), b"UNTRACKED-IGNORED").unwrap();
    let err = cas
        .restore_full_snapshot(&s_slot_file)
        .expect_err("dir containing untracked child must fail dir->file rename");
    assert!(err.contains("CAS_CONFINEMENT_RENAME_FAILED"), "got: {err}");
    assert_eq!(
        fs::read(ws.join("slot/tracked.txt")).unwrap(),
        b"TRACKED-CHILD",
        "rollback must restore tracked child"
    );
    assert_eq!(
        fs::read(ws.join("slot/.build/ignored.bin")).unwrap(),
        b"UNTRACKED-IGNORED",
        "untracked ignored child must remain intact"
    );
    assert_eq!(count_matching(&ws, ".heav3ns-cas-tmp-"), 0);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

