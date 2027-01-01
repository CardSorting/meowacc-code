// [LAYER: CORE]
#![allow(unused_imports)]
use crate::domain::interfaces::IWorkspaceSnapshotCas;
use crate::domain::types::tick_result::TurnReceipt;
use crate::domain::ProviderTokenUsage;
use crate::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas_storage::{
    acquire_cas_lock, committed_cas_bytes_locked, load_manifests_with_paths, MAX_STORED_SNAPSHOTS,
};
use crate::infrastructure::workspace_cas_tx::{
    cas_telemetry,
    fault_injection::{arm_fault, arm_hook},
};
use crate::infrastructure::workspace_restore_tx::{
    has_pending_restore_tx_journal, persist_restore_tx_journal, RestoreTxJournal, RestoreTxState,
    RESTORE_TX_JOURNAL_NAME,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::core::cas_c010_post011_tests::{assert_recover_fixed_point, capture_normalized_state, count_matching, fresh_repro_ws, sample_receipt, sha256_hex, uncompressible};

#[test]
fn test_c010_post011_order6_compound_schedules_1_to_8() {
    let exe = std::env::current_exe().unwrap();

    // --- SCHEDULE 1 & 3 (Both ambiguous crash-recovered observations: Committed vs prior Publishing) ---
    {
        let (base, ws, cas_root) = fresh_repro_ws("sched1-3");
        fs::write(ws.join("a.txt"), b"NEW-A-S1").unwrap();
        fs::write(ws.join("b.txt"), b"NEW-B-S1").unwrap();
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        let s_new = cas.capture_snapshot("new", 0).unwrap();
        fs::write(ws.join("a.txt"), b"OLD-A-S1").unwrap();
        fs::write(ws.join("b.txt"), b"OLD-B-S1").unwrap();

        // Schedule 1: journal rename succeeds, journal_dir_sync fails (hit 4 = Committed), process alive!
        let _f = arm_fault("journal_dir_sync", 4);
        let err = cas
            .restore_full_snapshot(&s_new)
            .expect_err("must report ambiguous commit durability");
        drop(_f);
        assert!(
            err.contains("CAS_COMMIT_DURABILITY_AMBIGUOUS"),
            "got: {err}"
        );
        let jpath = cas_root.join(RESTORE_TX_JOURNAL_NAME);
        let committed_json = fs::read_to_string(&jpath).unwrap();
        let committed_j: RestoreTxJournal = serde_json::from_str(&committed_json).unwrap();
        assert_eq!(committed_j.state, RestoreTxState::Committed);
        assert_eq!(count_matching(&ws, ".bak."), 2);

        // Schedule 3A: Recovery observes Committed -> converges to 100% NEW Gen!
        let st_3a = assert_recover_fixed_point(&ws, &cas_root, "SCHED_1_AND_3A_COMMITTED");
        assert_eq!(st_3a.ws_files["a.txt"], sha256_hex(b"NEW-A-S1"));
        assert_eq!(st_3a.ws_files["b.txt"], sha256_hex(b"NEW-B-S1"));

        // Schedule 3B: Re-create exact post-rename ambiguous state, then simulate OS crash dropping unsynced
        // Committed rename (prior Publishing journal observed while New Gen + intact .bak.* sit on disk)!
        fs::write(ws.join("a.txt"), b"OLD-A-S3B").unwrap();
        fs::write(ws.join("b.txt"), b"OLD-B-S3B").unwrap();
        let _f2 = arm_fault("journal_dir_sync", 4);
        assert!(cas
            .restore_full_snapshot(&s_new)
            .unwrap_err()
            .contains("CAS_COMMIT_DURABILITY_AMBIGUOUS"));
        drop(_f2);
        let mut prior_pub: RestoreTxJournal =
            serde_json::from_str(&fs::read_to_string(&jpath).unwrap()).unwrap();
        prior_pub.state = RestoreTxState::Publishing;
        persist_restore_tx_journal(&cas_root, &prior_pub).unwrap();
        let st_3b =
            assert_recover_fixed_point(&ws, &cas_root, "SCHED_3B_SIMULATED_PRIOR_PUBLISHING");
        assert_eq!(st_3b.ws_files["a.txt"], sha256_hex(b"OLD-A-S3B"));
        assert_eq!(st_3b.ws_files["b.txt"], sha256_hex(b"OLD-B-S3B"));

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // --- SCHEDULE 2: Real OS subprocess SIGKILL right AFTER Committed rename, BEFORE sync_dir_strict(cas_root)! ---
    {
        let (base, ws, cas_root) = fresh_repro_ws("sched2-sigkill");
        fs::write(ws.join("k1.txt"), b"SIGKILL-NEW-1").unwrap();
        fs::write(ws.join("k2.txt"), b"SIGKILL-NEW-2").unwrap();
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        let s_new = cas.capture_snapshot("new", 0).unwrap();
        fs::write(ws.join("k1.txt"), b"SIGKILL-OLD-1").unwrap();
        fs::write(ws.join("k2.txt"), b"SIGKILL-OLD-2").unwrap();

        let mut child = Command::new(&exe)
            .args([
                "--exact",
                "core::cas_c010_post011_tests::c010_post011_sigkill_worker_entry",
                "--ignored",
                "--nocapture",
            ])
            .env("HEAV3NS_C10P_WS", &ws)
            .env("HEAV3NS_C10P_SNAP", &s_new)
            .env("HEAV3NS_CAS_PAUSE_AT", "journal_dir_sync")
            .env("HEAV3NS_CAS_PAUSE_HIT", "4") // 1=Staged, 2=BackedUp, 3=Publishing, 4=Committed!
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut br = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        loop {
            line.clear();
            assert!(
                br.read_line(&mut line).unwrap() > 0,
                "child exited before pausing at journal_dir_sync hit 4"
            );
            if line.contains("CAS_PAUSED:journal_dir_sync") {
                break;
            }
        }
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());

        // Inspect preserved crash state BEFORE restart: Committed journal + 2 intact backups!
        let j: RestoreTxJournal = serde_json::from_str(
            &fs::read_to_string(cas_root.join(RESTORE_TX_JOURNAL_NAME)).unwrap(),
        )
        .unwrap();
        assert_eq!(j.state, RestoreTxState::Committed);
        assert_eq!(count_matching(&ws, ".bak."), 2);

        // Restart via production WorkspaceSnapshotCas::open(&ws) + fixed-point check!
        let st_2 =
            assert_recover_fixed_point(&ws, &cas_root, "SCHED_2_REAL_SIGKILL_JOURNAL_DIR_SYNC");
        assert_eq!(st_2.ws_files["k1.txt"], sha256_hex(b"SIGKILL-NEW-1"));
        assert_eq!(st_2.ws_files["k2.txt"], sha256_hex(b"SIGKILL-NEW-2"));

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // --- SCHEDULE 4: Recovery cleanup fails mid-way and is interrupted AGAIN before converging ---
    {
        let (base, ws, cas_root) = fresh_repro_ws("sched4-rec-int");
        fs::write(ws.join("f1.txt"), b"S4-NEW-1").unwrap();
        fs::write(ws.join("f2.txt"), b"S4-NEW-2").unwrap();
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        let s_new = cas.capture_snapshot("new", 0).unwrap();
        fs::write(ws.join("f1.txt"), b"S4-OLD-1").unwrap();
        fs::write(ws.join("f2.txt"), b"S4-OLD-2").unwrap();
        let _f = arm_fault("journal_dir_sync", 4);
        assert!(cas
            .restore_full_snapshot(&s_new)
            .unwrap_err()
            .contains("CAS_COMMIT_DURABILITY_AMBIGUOUS"));
        drop(_f);

        // Interrupt recovery attempt 1 mid-Committed cleanup (hit 2 -> 1st backup unlinked, 2nd still on disk)
        let _r1 = arm_fault("tx_recovery_committed_step", 2);
        assert!(cas
            .reconcile()
            .unwrap_err()
            .contains("tx_recovery_committed_step"));
        drop(_r1);
        assert_eq!(count_matching(&ws, ".bak."), 1);
        assert!(has_pending_restore_tx_journal(&cas_root).unwrap());

        // Interrupt recovery attempt 2 at tx_recovery_pre_sync (both backups unlinked, dir sync blocked)
        let _r2 = arm_fault("tx_recovery_pre_sync", 1);
        assert!(cas
            .reconcile()
            .unwrap_err()
            .contains("tx_recovery_pre_sync"));
        drop(_r2);
        assert!(has_pending_restore_tx_journal(&cas_root).unwrap());

        let st_4 =
            assert_recover_fixed_point(&ws, &cas_root, "SCHED_4_DOUBLE_INTERRUPTED_RECOVERY");
        assert_eq!(st_4.ws_files["f1.txt"], sha256_hex(b"S4-NEW-1"));
        assert_eq!(st_4.ws_files["f2.txt"], sha256_hex(b"S4-NEW-2"));

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // --- SCHEDULE 5: GC after incomplete reconciliation (C2.1 barrier enforced across Attempt 1 AND Retry Attempt 2) ---
    {
        let (base, ws, cas_root) = fresh_repro_ws("sched5-gc-incomplete");
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        for i in 0..MAX_STORED_SNAPSHOTS {
            fs::write(ws.join("d.txt"), format!("gen-{i}")).unwrap();
            cas.capture_snapshot(&format!("g{i}"), i as u64).unwrap();
        }
        let m_dir = cas_root.join("manifests");
        let sample_m = fs::read_dir(&m_dir)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().contains("snap_0_"))
            .unwrap()
            .path();
        let mut extra_m: crate::infrastructure::workspace_cas_storage::CasSnapshotManifest =
            serde_json::from_str(&fs::read_to_string(&sample_m).unwrap()).unwrap();
        extra_m.id = format!("z_ex_{}", extra_m.id);
        extra_m.timestamp_ms = u64::MAX / 2;
        fs::write(
            m_dir.join("9999999999999_z_extra.json"),
            serde_json::to_string_pretty(&extra_m).unwrap(),
        )
        .unwrap();
        let evicted_sha = load_manifests_with_paths(&cas_root)[1].1.files["d.txt"]
            .sha256
            .clone();
        let evicted_blob = cas_root.join("blobs").join(&evicted_sha);
        assert!(evicted_blob.exists());
        let orphan = cas_root
            .join("blobs")
            .join("1111111111111111111111111111111111111111111111111111111111111111");
        fs::write(&orphan, b"orphan-s5").unwrap();

        // Attempt 1: evicts snap_1 manifest in page cache, fails manifests/ dir sync -> BOTH blobs survive!
        let _f = arm_fault("reconcile_manifests_dir_sync", 1);
        assert!(cas
            .reconcile()
            .unwrap_err()
            .contains("reconcile_manifests_dir_sync"));
        drop(_f);
        assert!(
            evicted_blob.exists(),
            "Attempt 1: evicted manifest's blob MUST NOT be GC'd before manifests/ sync"
        );
        assert!(
            orphan.exists(),
            "Attempt 1: orphan blob MUST NOT be GC'd before manifests/ sync"
        );

        // Attempt 2: evicted_any == false, yet retry barrier MUST STILL enforce manifests/ dir sync before GC!
        let _f2 = arm_fault("reconcile_manifests_dir_sync", 1);
        assert!(cas
            .reconcile()
            .unwrap_err()
            .contains("reconcile_manifests_dir_sync"));
        drop(_f2);
        assert!(
            evicted_blob.exists(),
            "Attempt 2: evicted_blob MUST survive repeated manifests/ sync failure"
        );
        assert!(
            orphan.exists(),
            "Attempt 2: orphan blob MUST survive repeated manifests/ sync failure"
        );

        // Attempt 3: manifests/ dir sync succeeds -> both unreferenced blobs reclaimed cleanly!
        let st_5 =
            assert_recover_fixed_point(&ws, &cas_root, "SCHED_5_GC_AFTER_INCOMPLETE_RECONCILE");
        assert!(!evicted_blob.exists());
        assert!(!orphan.exists());
        assert_eq!(st_5.manifests.len(), MAX_STORED_SNAPSHOTS);

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // --- SCHEDULE 6: 4 Pre-opened concurrent cooperating readers upgrading locks during ambiguous Committed recovery ---
    {
        let (base, ws, cas_root) = fresh_repro_ws("sched6-readers");
        fs::write(ws.join("r1.txt"), b"R-NEW-1").unwrap();
        fs::write(ws.join("r2.txt"), b"R-NEW-2").unwrap();
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        let s_new = cas.capture_snapshot("rnew", 0).unwrap();
        // Pre-open 4 reader handles BEFORE the fault so threads exercise acquire_clean_shared_lock upgrade directly!
        let readers: Vec<WorkspaceSnapshotCas> =
            (0..4).map(|_| WorkspaceSnapshotCas::open(&ws)).collect();
        fs::write(ws.join("r1.txt"), b"R-OLD-1").unwrap();
        fs::write(ws.join("r2.txt"), b"R-OLD-2").unwrap();
        let _f = arm_fault("journal_dir_sync", 4);
        assert!(cas
            .restore_full_snapshot(&s_new)
            .unwrap_err()
            .contains("CAS_COMMIT_DURABILITY_AMBIGUOUS"));
        drop(_f);

        let mut threads = Vec::new();
        for reader in readers {
            threads.push(std::thread::spawn(move || {
                reader
                    .read_transaction(|c| {
                        let b1 = c
                            .read_regular_file_bounded("r1.txt", 1024)?
                            .unwrap_or_default();
                        let b2 = c
                            .read_regular_file_bounded("r2.txt", 1024)?
                            .unwrap_or_default();
                        Ok((b1, b2))
                    })
                    .unwrap()
            }));
        }
        for h in threads {
            let (b1, b2) = h.join().unwrap();
            assert_eq!(b1, b"R-NEW-1");
            assert_eq!(b2, b"R-NEW-2");
        }
        assert_recover_fixed_point(&ws, &cas_root, "SCHED_6_CONCURRENT_READERS_DURING_RECOVERY");

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // --- SCHEDULE 7: Receipt compaction encounters file-sync and dir-sync failure ---
    {
        let (base, ws, cas_root) = fresh_repro_ws("sched7-receipt-sync");
        let cas = WorkspaceSnapshotCas::open(&ws).with_max_receipts_bytes(1200);
        cas.append_turn_receipt(&sample_receipt(1, 200));
        cas.append_turn_receipt(&sample_receipt(2, 200));
        let before_ids: Vec<String> = cas
            .load_recent_receipts(10)
            .into_iter()
            .map(|r| r.turn_id)
            .collect();
        assert!(!before_ids.is_empty());
        let _fs = arm_fault("receipt_compact_sync", 1);
        cas.append_turn_receipt(&sample_receipt(3, 200));
        drop(_fs);
        assert_eq!(
            count_matching(&cas_root, ".receipts.jsonl.tmp."),
            0,
            "failed compaction must unlink temp"
        );
        let after_fail_ids: Vec<String> = cas
            .load_recent_receipts(10)
            .into_iter()
            .map(|r| r.turn_id)
            .collect();
        assert_eq!(
            after_fail_ids, before_ids,
            "prior receipts preserved identically on sync failure"
        );

        let _fd = arm_fault("receipt_compact_dir_sync", 1);
        cas.append_turn_receipt(&sample_receipt(3, 200));
        drop(_fd);
        assert!(cas
            .load_recent_receipts(10)
            .iter()
            .any(|r| r.turn_id == "turn-3"));
        assert_recover_fixed_point(&ws, &cas_root, "SCHED_7_RECEIPT_COMPACTION_SYNC_FAILURES");

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }

    // --- SCHEDULE 8: Budget admission overlaps recovery AND target-snapshot pinning ---
    {
        let (base, ws, cas_root) = fresh_repro_ws("sched8-budget-pin-rec");
        fs::write(ws.join("keep.bin"), uncompressible(8_000, 1)).unwrap();
        fs::write(ws.join("var.bin"), uncompressible(8_000, 2)).unwrap();
        let mut cas = WorkspaceSnapshotCas::open(&ws);
        let _s0 = cas.capture_snapshot("s0", 0).unwrap();
        let var_s1 = uncompressible(8_000, 3);
        fs::write(ws.join("var.bin"), &var_s1).unwrap();
        let s1 = cas.capture_snapshot("s1", 1).unwrap();
        fs::write(ws.join("var.bin"), uncompressible(8_000, 4)).unwrap();
        let _s2 = cas.capture_snapshot("s2", 2).unwrap();

        let cur = {
            let lk = acquire_cas_lock(&cas_root).unwrap();
            committed_cas_bytes_locked(&cas_root, &lk)
        };
        let budget = cur + 10_000;
        let mut tight = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(budget);
        // Trigger ambiguous Committed dir-sync failure while restoring pinned S1 under tight budget + planted orphan blob!
        let orphan = cas_root
            .join("blobs")
            .join("2222222222222222222222222222222222222222222222222222222222222222");
        fs::write(&orphan, vec![0xabu8; 4096]).unwrap();
        let _f = arm_fault("journal_dir_sync", 4);
        assert!(tight
            .restore_full_snapshot(&s1)
            .unwrap_err()
            .contains("CAS_COMMIT_DURABILITY_AMBIGUOUS"));
        drop(_f);

        let st_8 =
            assert_recover_fixed_point(&ws, &cas_root, "SCHED_8_BUDGET_RECOVERY_AND_PINNING");
        assert!(!orphan.exists(), "orphan blob reclaimed after recovery");
        assert!(
            st_8.manifests.contains_key(&s1),
            "pinned target S1 survived tight-budget restore + recovery"
        );
        assert!(
            st_8.logical_cas_bytes <= budget,
            "logical bytes {} exceeded budget {}",
            st_8.logical_cas_bytes,
            budget
        );
        assert_eq!(st_8.ws_files["var.bin"], sha256_hex(&var_s1));

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&cas_root);
    }
}
