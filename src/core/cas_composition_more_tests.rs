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

use crate::core::cas_composition_tests::{assert_all_manifests_blobs_intact, fresh_c011_ws, sha256_hex, uncompressible_bytes, wait_for_file};

#[test]
fn test_c011_recovery_interruption_between_stages() {
    let (base, ws, cas_root) = fresh_c011_ws("inter-stage-recovery");
    fs::write(ws.join("f1.txt"), b"old-1").unwrap();
    fs::write(ws.join("f2.txt"), b"old-2").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    // Create 40 snapshots + manually clone 2 extra manifests to trigger R7 cap eviction + orphan blob GC
    for i in 0..MAX_STORED_SNAPSHOTS {
        fs::write(ws.join("f1.txt"), format!("v-{i}")).unwrap();
        cas.capture_snapshot(&format!("s{i}"), i as u64).unwrap();
    }
    let m_dir = cas_root.join("manifests");
    let mut manifest_paths: Vec<PathBuf> = fs::read_dir(&m_dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    manifest_paths.sort();
    // Clone the NEWEST manifest deterministically so extra1/extra2 never pin evicted oldest blobs.
    let newest_m = manifest_paths.last().unwrap();
    let raw_m = fs::read_to_string(newest_m).unwrap();
    fs::write(
        m_dir.join("9999999999998_extra1.json"),
        raw_m.replace("snap_", "extra1_"),
    )
    .unwrap();
    fs::write(
        m_dir.join("9999999999999_extra2.json"),
        raw_m.replace("snap_", "extra2_"),
    )
    .unwrap();
    // Plant uncommitted temps + orphan blob
    fs::write(cas_root.join("blobs").join(".dead.tmp.1"), b"tmp").unwrap();
    fs::write(
        cas_root
            .join("blobs")
            .join("0000000000000000000000000000000000000000000000000000000000000000"),
        b"orphan",
    )
    .unwrap();
    fs::write(m_dir.join(".tmp_partial.json"), b"partial").unwrap();
    fs::write(cas_root.join(".receipts.jsonl.tmp.1.1.1"), b"partial").unwrap();

    // Plant crashed Publishing restore journal over f1.txt + f2.txt
    let old1 = fs::read(ws.join("f1.txt")).unwrap();
    let old2 = fs::read(ws.join("f2.txt")).unwrap();
    let bak1 = ".bak.heav3ns-cas-tmp-s-1-1";
    let bak2 = ".bak.heav3ns-cas-tmp-s-1-2";
    fs::write(ws.join(bak1), &old1).unwrap();
    fs::write(ws.join(bak2), &old2).unwrap();
    fs::write(ws.join("f1.txt"), b"torn-new-1").unwrap();
    let root_id = ConfinedWorkspaceDir::open(&ws).unwrap().root_id();
    let j = RestoreTxJournal {
        version: RESTORE_TX_JOURNAL_VERSION,
        tx_id: "rtx-stage-chain".into(),
        workspace_root: ws.clone(),
        root_id,
        state: RestoreTxState::Publishing,
        entries: vec![
            DestinationInventoryEntry {
                rel_path: "f1.txt".into(),
                expected_old_sha256: Some(sha256_hex(&old1)),
                expected_old_size: Some(old1.len() as u64),
                expected_old_was_dir: false,
                target_sha256: Some(sha256_hex(b"torn-new-1")),
                target_size: Some(10),
                staged_tmp_rel: Some(".stg.heav3ns-cas-tmp-s-1-3".into()),
                backup_tmp_rel: Some(bak1.into()),
            },
            DestinationInventoryEntry {
                rel_path: "f2.txt".into(),
                expected_old_sha256: Some(sha256_hex(&old2)),
                expected_old_size: Some(old2.len() as u64),
                expected_old_was_dir: false,
                target_sha256: Some(sha256_hex(b"torn-new-2")),
                target_size: Some(10),
                staged_tmp_rel: Some(".stg.heav3ns-cas-tmp-s-1-4".into()),
                backup_tmp_rel: Some(bak2.into()),
            },
        ],
        created_dirs: vec![],
    };
    persist_restore_tx_journal(&cas_root, &j).unwrap();

    // Stage interruption 1: crash mid-R4 (rollback step 2) -> journal stays, NO GC ran yet!
    {
        let _f = arm_fault("tx_recovery_rollback_step", 2);
        assert!(cas
            .reconcile()
            .unwrap_err()
            .contains("tx_recovery_rollback_step"));
    }
    assert!(has_pending_restore_tx_journal(&cas_root).unwrap());
    assert!(
        cas_root.join("blobs").join(".dead.tmp.1").exists(),
        "R6 temp cleanup MUST NOT run before R4-R5 complete"
    );

    // Stage interruption 2: crash between R4 and R5 (`tx_recovery_pre_sync`) -> journal stays, NO GC ran yet!
    {
        let _f = arm_fault("tx_recovery_pre_sync", 1);
        assert!(cas
            .reconcile()
            .unwrap_err()
            .contains("tx_recovery_pre_sync"));
    }
    assert!(has_pending_restore_tx_journal(&cas_root).unwrap());
    assert!(cas_root
        .join("blobs")
        .join("0000000000000000000000000000000000000000000000000000000000000000")
        .exists());

    // Final recovery run completes R4 -> R5 -> R6 -> R7 -> R8 -> R9!
    let stats1 = cas.reconcile().unwrap();
    assert!(!has_pending_restore_tx_journal(&cas_root).unwrap());
    assert_eq!(fs::read(ws.join("f1.txt")).unwrap(), old1);
    assert_eq!(fs::read(ws.join("f2.txt")).unwrap(), old2);
    assert_eq!(stats1.tmp_blobs_removed, 1);
    assert_eq!(stats1.tmp_manifests_removed, 1);
    assert_eq!(stats1.tmp_receipts_removed, 1);
    assert_eq!(stats1.evicted_manifests, 2);
    assert_eq!(stats1.orphan_blobs_removed, 3); // 2 blobs from the 2 evicted manifests + 1 planted orphan blob
    assert!(!cas_root
        .join("blobs")
        .join("0000000000000000000000000000000000000000000000000000000000000000")
        .exists());
    assert_eq!(
        load_manifests_with_paths(&cas_root).len(),
        MAX_STORED_SNAPSHOTS
    );
    assert_all_manifests_blobs_intact(&cas_root);

    // Fixed-point convergence proof: R(R(s)) == R(s) with ZERO mutations!
    let stats2 = cas.reconcile().unwrap();
    assert_eq!(stats2.tmp_blobs_removed, 0);
    assert_eq!(stats2.tmp_manifests_removed, 0);
    assert_eq!(stats2.tmp_receipts_removed, 0);
    assert_eq!(stats2.tmp_restore_files_removed, 0);
    assert_eq!(stats2.evicted_manifests, 0);
    assert_eq!(stats2.orphan_blobs_removed, 0);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c011_concurrent_engine_lock_stress() {
    let (base, ws, cas_root) = fresh_c011_ws("lock-dag-stress");
    fs::write(ws.join("main.rs"), "fn main() {}\n").unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let engine = Arc::new(AgentEngine::new(&ws, AgentConfig::default(), provider));
    let s0 = engine
        .cas
        .lock()
        .unwrap()
        .capture_snapshot("s0", 0)
        .unwrap();
    let _ = engine.create_snapshot(); // index 0 snapshot so concurrent rewind_to_snapshot(0) exercises F-01!

    let mut handles = Vec::new();
    for tid in 0..8usize {
        let eng = Arc::clone(&engine);
        let s0_id = s0.clone();
        handles.push(std::thread::spawn(move || {
            for iter in 0..25usize {
                match (tid + iter) % 7 {
                    0 => {
                        let _ = eng.handle_slash_command("/stats");
                    }
                    1 => {
                        let _ = eng.handle_slash_command("/diff");
                    }
                    2 => {
                        let _ = eng.create_snapshot();
                    }
                    3 => {
                        let _ = eng.rewind_to_snapshot(0);
                    }
                    4 => {
                        eng.vfs().lock().unwrap().stage_write(
                            &format!("t{tid}.txt"),
                            &format!("v{iter}"),
                            None,
                        );
                        let _ = eng.handle_slash_command("/commit");
                    }
                    5 => {
                        let _ = eng.handle_slash_command(&format!("/restore {s0_id}"));
                    }
                    _ => {
                        let _ = eng.undo_last_turn(false);
                    }
                }
            }
        }));
    }
    for h in handles {
        h.join().expect("lock stress thread panicked");
    }
    assert!(!has_pending_restore_tx_journal(&cas_root).unwrap());
    assert_all_manifests_blobs_intact(&cas_root);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

// =============================================================================
// REAL MULTI-PROCESS ADVERSARIAL SCHEDULES WITH DETERMINISTIC BARRIERS (GATE K)
// =============================================================================

#[test]
#[ignore]
fn c011_mp_worker_entry() {
    let role = std::env::var("HEAV3NS_C11_ROLE").unwrap_or_default();
    let ws = PathBuf::from(std::env::var("HEAV3NS_C11_WS").unwrap());
    let ready = std::env::var("HEAV3NS_C11_READY").ok().map(PathBuf::from);
    let go = std::env::var("HEAV3NS_C11_GO").ok().map(PathBuf::from);
    let arg = std::env::var("HEAV3NS_C11_ARG").unwrap_or_default();

    let signal_and_wait = || {
        if let Some(ref r) = ready {
            let _ = fs::write(r, b"ready");
        }
        if let Some(ref g) = go {
            assert!(
                wait_for_file(g, Duration::from_secs(15)),
                "timed out waiting for GO barrier"
            );
        }
    };

    match role.as_str() {
        "evictor" => {
            let budget: u64 = arg.parse().unwrap();
            let mut cas = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(budget);
            signal_and_wait();
            let mut ok_count = 0usize;
            for i in 1..=10u64 {
                let payload = uncompressible_bytes(10_000, i * 101 + 7);
                let _ = fs::write(ws.join("data.bin"), &payload);
                if cas.capture_snapshot(&format!("evict-{i}"), i).is_ok() {
                    ok_count += 1;
                }
            }
            assert!(
                ok_count >= 1,
                "evictor must complete at least 1 budgeted capture/eviction"
            );
        }
        "stale_handle" => {
            let mut parts = arg.splitn(2, ',');
            let s1 = parts.next().unwrap().to_string();
            let budget: u64 = parts.next().unwrap().parse().unwrap();
            let mut cas = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(budget);
            signal_and_wait();
            let mut observed_eviction = false;
            for i in 1..=60u64 {
                if let Err(e) = cas.diff_between(&s1, None) {
                    assert!(
                        e.contains("not found"),
                        "evicted S1 diff must report not found, got: {e}"
                    );
                    let r_err = cas
                        .restore_full_snapshot(&s1)
                        .expect_err("evicted S1 restore must fail");
                    assert!(
                        r_err.contains("not found"),
                        "evicted S1 restore must report not found, got: {r_err}"
                    );
                    observed_eviction = true;
                    break;
                }
                if i % 3 == 0 {
                    let _ = cas.capture_snapshot(&format!("stale-{i}"), 100 + i);
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            assert!(
                observed_eviction,
                "stale_handle must observe and reject evicted S1"
            );
        }
        "restore_loop" => {
            let parts: Vec<&str> = arg.split(',').collect();
            let (s0, s1) = (parts[0], parts[1]);
            let mut cas = WorkspaceSnapshotCas::open(&ws);
            signal_and_wait();
            for i in 0..8usize {
                let tgt = if i % 2 == 0 { s0 } else { s1 };
                cas.restore_full_snapshot(tgt).unwrap();
            }
        }
        "capture_loop" => {
            let mut cas = WorkspaceSnapshotCas::open(&ws);
            signal_and_wait();
            for i in 0..10u64 {
                let _ = cas.capture_snapshot(&format!("conc-{i}"), 50 + i);
            }
        }
        "crash_restore" => {
            let mut cas = WorkspaceSnapshotCas::open(&ws);
            signal_and_wait();
            let _ = cas.restore_full_snapshot(&arg);
        }
        "waiting_reader" => {
            let cas = WorkspaceSnapshotCas::open(&ws);
            signal_and_wait();
            let vals: Vec<String> = cas
                .read_transaction(|confined| {
                    let mut out = Vec::new();
                    for idx in 0..4 {
                        let bytes = confined
                            .read_regular_file_bounded(&format!("f{idx}.txt"), 4096)?
                            .unwrap_or_default();
                        out.push(String::from_utf8_lossy(&bytes).into_owned());
                    }
                    Ok(out)
                })
                .expect("waiting reader must recover cleanly after lock holder SIGKILL");
            assert!(
                vals.iter().all(|v| v == "GEN-OLD"),
                "reader observed mixed generation: {vals:?}"
            );
        }
        "reconciler" => {
            let mut cas = WorkspaceSnapshotCas::open(&ws);
            signal_and_wait();
            cas.reconcile().unwrap();
        }
        "admitter" => {
            let budget: u64 = arg.parse().unwrap();
            let mut cas = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(budget);
            signal_and_wait();
            let _ = cas.capture_snapshot("post-recovery-admit", 99);
        }
        _ => panic!("unknown C11 role: {role}"),
    }
}

fn spawn_c11_worker(
    role: &str,
    ws: &Path,
    ready: &Path,
    go: &Path,
    arg: &str,
    pause_at: Option<(&str, usize)>,
) -> std::process::Child {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--exact",
        "core::cas_composition_more_tests::c011_mp_worker_entry",
        "--ignored",
        "--nocapture",
    ])
    .env("HEAV3NS_C11_ROLE", role)
    .env("HEAV3NS_C11_WS", ws)
    .env("HEAV3NS_C11_READY", ready)
    .env("HEAV3NS_C11_GO", go)
    .env("HEAV3NS_C11_ARG", arg)
    .stderr(Stdio::null());
    if let Some((pt, hit)) = pause_at {
        cmd.env("HEAV3NS_CAS_PAUSE_AT", pt)
            .env("HEAV3NS_CAS_PAUSE_HIT", hit.to_string())
            .stdout(Stdio::piped());
    } else {
        cmd.stdout(Stdio::null());
    }
    cmd.spawn()
        .expect("failed spawning C11 multiprocess worker")
}

fn wait_until_paused_and_sigkill(child: &mut std::process::Child, expected_point: &str) {
    use std::io::{BufRead, BufReader};
    let mut reader = BufReader::new(child.stdout.take().expect("paused child must pipe stdout"));
    let mut line = String::new();
    let needle = format!("CAS_PAUSED:{expected_point}");
    loop {
        line.clear();
        assert!(
            reader
                .read_line(&mut line)
                .expect("reading paused child stdout")
                > 0,
            "child exited before reaching {needle}"
        );
        if line.contains(&needle) {
            break;
        }
    }
    child.kill().expect("OS SIGKILL failed");
    assert!(
        !child.wait().expect("wait after SIGKILL").success(),
        "killed child must terminate abnormally"
    );
}

#[test]
fn test_c011_multiprocess_eviction_and_gc_under_capture() {
    let (base, ws, cas_root) = fresh_c011_ws("mp-evict-gc");
    fs::write(ws.join("data.bin"), uncompressible_bytes(10_000, 1)).unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let _s0 = cas.capture_snapshot("s0", 0).unwrap();
    fs::write(ws.join("data.bin"), uncompressible_bytes(10_000, 2)).unwrap();
    let s1 = cas.capture_snapshot("s1", 1).unwrap();
    let budget = {
        let lock = acquire_cas_lock(&cas_root).unwrap();
        committed_cas_bytes_locked(&cas_root, &lock) + 6_000 // fits S0 + 1 rolling snap (~21 KiB); next capture MUST evict S1!
    };

    let r1 = base.join("r1");
    let r2 = base.join("r2");
    let go = base.join("go");
    let mut c1 = spawn_c11_worker("evictor", &ws, &r1, &go, &budget.to_string(), None);
    let mut c2 = spawn_c11_worker(
        "stale_handle",
        &ws,
        &r2,
        &go,
        &format!("{s1},{budget}"),
        None,
    );
    assert!(wait_for_file(&r1, Duration::from_secs(10)));
    assert!(wait_for_file(&r2, Duration::from_secs(10)));
    fs::write(&go, b"go").unwrap();
    assert!(c1.wait().unwrap().success());
    assert!(c2.wait().unwrap().success());

    assert_all_manifests_blobs_intact(&cas_root);
    let lock = acquire_cas_lock(&cas_root).unwrap();
    let final_bytes = committed_cas_bytes_locked(&cas_root, &lock);
    assert!(
        final_bytes > 0 && final_bytes <= budget,
        "final_bytes ({final_bytes}) must stay within budget ({budget})"
    );
    drop(lock);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c011_multiprocess_restore_vs_capture_and_post_commit_edit() {
    // Part 1 (INT-12): Multi-process concurrent restore_full_snapshot vs capture_snapshot
    let (base, ws, cas_root) = fresh_c011_ws("mp-restore-capture");
    for i in 0..6 {
        fs::write(ws.join(format!("f{i}.txt")), "GEN-0").unwrap();
    }
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let s0 = cas.capture_snapshot("g0", 0).unwrap();
    for i in 0..6 {
        fs::write(ws.join(format!("f{i}.txt")), "GEN-1").unwrap();
    }
    let s1 = cas.capture_snapshot("g1", 1).unwrap();

    let r1 = base.join("r1");
    let r2 = base.join("r2");
    let go = base.join("go");
    let mut c1 = spawn_c11_worker("restore_loop", &ws, &r1, &go, &format!("{s0},{s1}"), None);
    let mut c2 = spawn_c11_worker("capture_loop", &ws, &r2, &go, "", None);
    assert!(wait_for_file(&r1, Duration::from_secs(10)));
    assert!(wait_for_file(&r2, Duration::from_secs(10)));
    fs::write(&go, b"go").unwrap();
    assert!(c1.wait().unwrap().success());
    assert!(c2.wait().unwrap().success());

    let h0 = sha256_hex(b"GEN-0");
    let h1 = sha256_hex(b"GEN-1");
    for (_, m) in load_manifests_with_paths(&cas_root) {
        let hashes: Vec<&str> = (0..6)
            .map(|i| m.files[&format!("f{i}.txt")].sha256.as_str())
            .collect();
        let all_g0 = hashes.iter().all(|&h| h == h0);
        let all_g1 = hashes.iter().all(|&h| h == h1);
        assert!(
            all_g0 || all_g1,
            "Captured manifest '{}' observed MIXED generation: {hashes:?}",
            m.id
        );
    }
    assert_all_manifests_blobs_intact(&cas_root);

    // Part 2 (INT-15): Real OS SIGKILL after Committed journal persisted -> external user edit -> Child B recovery preserves edit!
    let r3 = base.join("r3");
    let go3 = base.join("go3");
    fs::write(&go3, b"go").unwrap();
    let mut c3 = spawn_c11_worker(
        "crash_restore",
        &ws,
        &r3,
        &go3,
        &s0,
        Some(("tx_state_committed", 1)),
    );
    wait_until_paused_and_sigkill(&mut c3, "tx_state_committed");
    assert!(
        has_pending_restore_tx_journal(&cas_root).unwrap(),
        "Committed journal must remain on disk"
    );
    // Legitimate external user edit AFTER Committed!
    fs::write(ws.join("f0.txt"), "LEGIT-POST-COMMIT-USER-EDIT").unwrap();

    let r4 = base.join("r4");
    let go4 = base.join("go4");
    fs::write(&go4, b"go").unwrap();
    let mut c4 = spawn_c11_worker("reconciler", &ws, &r4, &go4, "", None);
    assert!(c4.wait().unwrap().success());
    assert!(!has_pending_restore_tx_journal(&cas_root).unwrap());
    assert_eq!(
        fs::read_to_string(ws.join("f0.txt")).unwrap(),
        "LEGIT-POST-COMMIT-USER-EDIT"
    );
    assert_eq!(fs::read_to_string(ws.join("f1.txt")).unwrap(), "GEN-0");

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c011_multiprocess_lock_holder_sigkill_and_reader_upgrade() {
    use std::io::{BufRead, BufReader};
    let (base, ws, cas_root) = fresh_c011_ws("mp-sigkill-reader");
    for i in 0..4 {
        fs::write(ws.join(format!("f{i}.txt")), "GEN-NEW").unwrap();
    }
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let s_new = cas.capture_snapshot("new", 0).unwrap();
    for i in 0..4 {
        fs::write(ws.join(format!("f{i}.txt")), "GEN-OLD").unwrap();
    }

    // 1. Pre-open Child B reader while workspace is clean; it signals `r2` then blocks on `go2`.
    let r2 = base.join("r2");
    let go2 = base.join("go2");
    let mut reader = spawn_c11_worker("waiting_reader", &ws, &r2, &go2, "", None);
    assert!(wait_for_file(&r2, Duration::from_secs(10)));

    // 2. Child A acquires flock(LOCK_EX) and pauses mid-Publishing (hit 2 of restore_rename -> f0 published, f1..f3 still GEN-OLD!)
    let r1 = base.join("r1");
    let go1 = base.join("go1");
    fs::write(&go1, b"go").unwrap();
    let mut crasher = spawn_c11_worker(
        "crash_restore",
        &ws,
        &r1,
        &go1,
        &s_new,
        Some(("restore_rename", 2)),
    );
    let stdout = crasher.stdout.take().unwrap();
    let mut br = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        assert!(
            br.read_line(&mut line).unwrap() > 0,
            "crasher exited before pause"
        );
        if line.contains("CAS_PAUSED:restore_rename") {
            break;
        }
    }

    // 3. Release Child B reader so it actively contends on flock(LOCK_SH) while Child A still holds flock(LOCK_EX)!
    fs::write(&go2, b"go").unwrap();
    std::thread::sleep(Duration::from_millis(80));

    // 4. Send REAL OS SIGKILL to lock-holder Child A! Kernel releases flock -> Child B wakes, upgrades LOCK_SH->LOCK_EX, recovers GEN-OLD!
    crasher.kill().unwrap();
    assert!(!crasher.wait().unwrap().success());
    assert!(
        reader.wait().unwrap().success(),
        "waiting reader upgrade recovery must succeed and see 100% GEN-OLD"
    );
    assert!(!has_pending_restore_tx_journal(&cas_root).unwrap());
    for i in 0..4 {
        assert_eq!(
            fs::read_to_string(ws.join(format!("f{i}.txt"))).unwrap(),
            "GEN-OLD"
        );
    }

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c011_multiprocess_recovery_and_admission() {
    let (base, ws, cas_root) = fresh_c011_ws("mp-recover-admit");
    for i in 0..4 {
        fs::write(ws.join(format!("f{i}.txt")), "GEN-TGT").unwrap();
    }
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let s_tgt = cas.capture_snapshot("tgt", 0).unwrap();
    for i in 0..4 {
        fs::write(ws.join(format!("f{i}.txt")), "GEN-ORIG").unwrap();
    }
    let r0 = base.join("r0");
    let go0 = base.join("go0");
    fs::write(&go0, b"go").unwrap();
    let mut crasher = spawn_c11_worker(
        "crash_restore",
        &ws,
        &r0,
        &go0,
        &s_tgt,
        Some(("restore_rename", 2)),
    );
    wait_until_paused_and_sigkill(&mut crasher, "restore_rename");
    assert!(has_pending_restore_tx_journal(&cas_root).unwrap());

    // Plant orphan blob so reconciler has GC work while admitter competes for CasLock under budget
    fs::write(
        cas_root
            .join("blobs")
            .join("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"),
        vec![0u8; 4096],
    )
    .unwrap();
    let budget = 64 * 1024u64;

    let r1 = base.join("r1");
    let r2 = base.join("r2");
    let go = base.join("go");
    let mut c1 = spawn_c11_worker("reconciler", &ws, &r1, &go, "", None);
    let mut c2 = spawn_c11_worker("admitter", &ws, &r2, &go, &budget.to_string(), None);
    assert!(wait_for_file(&r1, Duration::from_secs(10)));
    assert!(wait_for_file(&r2, Duration::from_secs(10)));
    fs::write(&go, b"go").unwrap();
    assert!(c1.wait().unwrap().success());
    assert!(c2.wait().unwrap().success());

    assert!(!has_pending_restore_tx_journal(&cas_root).unwrap());
    for i in 0..4 {
        assert_eq!(
            fs::read_to_string(ws.join(format!("f{i}.txt"))).unwrap(),
            "GEN-ORIG"
        );
    }
    assert_all_manifests_blobs_intact(&cas_root);
    let lock = acquire_cas_lock(&cas_root).unwrap();
    assert!(committed_cas_bytes_locked(&cas_root, &lock) <= budget);
    drop(lock);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}
