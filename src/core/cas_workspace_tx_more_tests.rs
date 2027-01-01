// [LAYER: CORE]
#![allow(unused_imports)]
use crate::domain::interfaces::IWorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas_storage::{acquire_cas_lock, acquire_cas_shared_lock};
use crate::infrastructure::workspace_cas_tx::fault_injection::{arm_fault, arm_hook};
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

use crate::core::cas_workspace_tx_tests::{count_ws_temps, fresh_c009_ws, sha256_hex};

#[test]
fn subprocess_c009_worker_entry() {
    let Ok(mode) = std::env::var("HEAV3NS_C009_MODE") else {
        return;
    };
    let ws = PathBuf::from(std::env::var("HEAV3NS_C009_WS").unwrap());
    match mode.as_str() {
        "restore" => {
            let snap_id = std::env::var("HEAV3NS_C009_SNAP_ID").unwrap();
            let mut cas = WorkspaceSnapshotCas::open(&ws);
            let _ = cas.restore_full_snapshot(&snap_id);
        }
        "undo" => {
            let s1 = std::env::var("HEAV3NS_C009_S1").unwrap();
            let s2 = std::env::var("HEAV3NS_C009_S2").unwrap();
            let mut cas = WorkspaceSnapshotCas::open(&ws);
            let _ = cas.undo_turn_changes(&s1, &s2, true);
        }
        "reader_uncooperative" | "reader_cooperating" => {
            let stop_file = PathBuf::from(std::env::var("HEAV3NS_C009_STOP_FILE").unwrap());
            let cas = WorkspaceSnapshotCas::open(&ws);
            let mut total = 0u64;
            let mut gen1 = 0u64;
            let mut gen2 = 0u64;
            let mut mixed = 0u64;
            let mut errs = 0u64;
            println!("READER_READY");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            while !stop_file.exists() {
                let pair = if mode == "reader_uncooperative" {
                    let a = fs::read(ws.join("a_gen.txt")).ok();
                    let z = fs::read(ws.join("z_gen.txt")).ok();
                    match (a, z) {
                        (Some(a), Some(z)) => Ok((a, z)),
                        _ => Err(()),
                    }
                } else {
                    cas.read_transaction(|c| {
                        let a = c
                            .read_regular_file_bounded("a_gen.txt", 1024)?
                            .unwrap_or_default();
                        let z = c
                            .read_regular_file_bounded("z_gen.txt", 1024)?
                            .unwrap_or_default();
                        Ok((a, z))
                    })
                    .map_err(|_| ())
                };
                match pair {
                    Ok((a, z)) => {
                        total += 1;
                        if a == b"GEN1" && z == b"GEN1" {
                            gen1 += 1;
                        } else if a == b"GEN2" && z == b"GEN2" {
                            gen2 += 1;
                        } else {
                            mixed += 1;
                        }
                    }
                    Err(_) => errs += 1,
                }
            }
            println!("STATS:{total}:{gen1}:{gen2}:{mixed}:{errs}");
        }
        "hold_lock_ex" | "hold_lock_sh" => {
            let cas = WorkspaceSnapshotCas::open(&ws);
            let _guard_ex;
            let _guard_sh;
            if mode == "hold_lock_ex" {
                _guard_ex = acquire_cas_lock(cas.cas_root()).unwrap();
            } else {
                _guard_sh = acquire_cas_shared_lock(cas.cas_root()).unwrap();
            }
            println!("LOCK_HELD");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
        "schedule_worker" => {
            let role = std::env::var("HEAV3NS_C009_ROLE").unwrap();
            let s1 = std::env::var("HEAV3NS_C009_S1").unwrap();
            let s2 = std::env::var("HEAV3NS_C009_S2").unwrap();
            let mut cas = WorkspaceSnapshotCas::open(&ws);
            let mut succeeded = 0usize;
            for i in 0..4u64 {
                let res = match role.as_str() {
                    "capture" => cas
                        .capture_snapshot(&format!("cap-{i}"), i + 10)
                        .map(|_| ()),
                    "restore" => cas
                        .restore_full_snapshot(if i % 2 == 0 { &s1 } else { &s2 })
                        .map(|_| ()),
                    "undo" => cas.undo_turn_changes(&s1, &s2, true).map(|_| ()),
                    _ => Ok(()),
                };
                match res {
                    Ok(()) => succeeded += 1,
                    Err(e) => assert!(
                        e.contains("CAS_WORKSPACE_CONFLICT") || e.contains("CAS_SOURCE_MUTATED"),
                        "unexpected schedule error in role '{role}': {e}"
                    ),
                }
            }
            assert!(
                succeeded >= 1,
                "role '{role}' must complete at least 1 operation successfully"
            );
        }
        _ => panic!("unknown C009 mode: {mode}"),
    }
}

#[test]
fn test_c009_real_subprocess_sigkill_every_fsm_state() {
    let (base, ws, cas_root) = fresh_c009_ws("sigkill-fsm");
    let exe = std::env::current_exe().unwrap();

    // Create target snapshot S_TARGET (Gen 2: alpha=NEW, beta=NEW, gamma=NEW; no extra.txt)
    fs::write(ws.join("alpha.txt"), b"GEN2-ALPHA").unwrap();
    fs::write(ws.join("beta.txt"), b"GEN2-BETA").unwrap();
    fs::write(ws.join("gamma.txt"), b"GEN2-GAMMA").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let s_target = cas.capture_snapshot("gen2-target", 0).unwrap();

    // Test real OS SIGKILL at EVERY FSM transition INCLUDING mid-Phase 4B backup (`tx_backup_move` hit=2)!
    // (pause_point, hit, expect_new_gen_after_recovery, expect_partial_before_recovery)
    let states: [(&str, usize, bool, bool); 6] = [
        ("tx_state_staged", 1, false, false),
        ("tx_backup_move", 2, false, false), // KILLED MID-PHASE 4B AFTER extra.txt ALREADY MOVED TO .bak.*!
        ("tx_state_backed_up", 1, false, false),
        ("tx_state_publishing", 1, false, false),
        ("restore_rename", 2, false, true), // KILLED MID-CUTOVER AFTER alpha.txt ALREADY OVERWRITTEN!
        ("tx_state_committed", 1, true, false),
    ];

    for (point, hit, expect_new, expect_partial) in states {
        // Reset workspace to clean Gen 1 (Old Generation)
        let _ = fs::remove_file(ws.join("gamma.txt"));
        fs::write(ws.join("alpha.txt"), b"GEN1-ALPHA").unwrap();
        fs::write(ws.join("beta.txt"), b"GEN1-BETA").unwrap();
        fs::write(ws.join("extra.txt"), b"GEN1-EXTRA").unwrap();

        // Keep an ALREADY-OPEN cooperating reader handle BEFORE the crash!
        let open_reader = WorkspaceSnapshotCas::open(&ws);

        let mut child = Command::new(&exe)
            .args([
                "--exact",
                "core::cas_workspace_tx_more_tests::subprocess_c009_worker_entry",
                "--nocapture",
            ])
            .env("HEAV3NS_C009_MODE", "restore")
            .env("HEAV3NS_C009_WS", &ws)
            .env("HEAV3NS_C009_SNAP_ID", &s_target)
            .env("HEAV3NS_CAS_PAUSE_AT", point)
            .env("HEAV3NS_CAS_PAUSE_HIT", hit.to_string())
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
                "child exited before pause at {point} hit={hit}"
            );
            if line.trim() == format!("CAS_PAUSED:{point}") {
                break;
            }
        }
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());

        if expect_partial {
            // Prove we genuinely killed mid-cutover: alpha.txt WAS overwritten while beta.txt is still GEN1!
            assert_eq!(
                fs::read(ws.join("alpha.txt")).unwrap(),
                b"GEN2-ALPHA",
                "alpha.txt should be overwritten before hit=2"
            );
            assert_eq!(
                fs::read(ws.join("beta.txt")).unwrap(),
                b"GEN1-BETA",
                "beta.txt should still be GEN1 before hit=2"
            );
        }

        // Immediately query via already-open cooperating reader -> MUST auto-recover before reading (NEVER sees torn state!)
        let (a_obs, b_obs) = open_reader
            .read_transaction(|c| {
                let a = c
                    .read_regular_file_bounded("alpha.txt", 1024)?
                    .unwrap_or_default();
                let b = c
                    .read_regular_file_bounded("beta.txt", 1024)?
                    .unwrap_or_default();
                Ok((a, b))
            })
            .unwrap();

        assert_eq!(
            count_ws_temps(&ws),
            0,
            "leaked temps after recovery from {point}"
        );
        assert!(
            !cas_root.join(RESTORE_TX_JOURNAL_NAME).exists(),
            "journal left behind after recovery from {point}"
        );

        if expect_new {
            assert_eq!(
                a_obs, b"GEN2-ALPHA",
                "Committed crash must roll forward alpha"
            );
            assert_eq!(
                b_obs, b"GEN2-BETA",
                "Committed crash must roll forward beta"
            );
            assert_eq!(fs::read(ws.join("gamma.txt")).unwrap(), b"GEN2-GAMMA");
            assert!(!ws.join("extra.txt").exists());
        } else {
            assert_eq!(
                a_obs, b"GEN1-ALPHA",
                "Pre-commit crash at {point} hit={hit} must roll back alpha"
            );
            assert_eq!(
                b_obs, b"GEN1-BETA",
                "Pre-commit crash at {point} hit={hit} must roll back beta"
            );
            assert_eq!(
                fs::read(ws.join("extra.txt")).unwrap(),
                b"GEN1-EXTRA",
                "extra.txt must be restored on rollback"
            );
            assert!(
                !ws.join("gamma.txt").exists(),
                "gamma.txt must not survive pre-commit rollback"
            );
        }
    }

    // Also prove real OS SIGKILL mid-cutover during `undo_turn_changes` rolls back cleanly!
    let _ = fs::remove_file(ws.join("gamma.txt"));
    fs::write(ws.join("alpha.txt"), b"PRE-UNDO-A").unwrap();
    fs::write(ws.join("beta.txt"), b"PRE-UNDO-B").unwrap();
    let s_pre_u = cas.capture_snapshot("pre-u", 20).unwrap();
    fs::write(ws.join("alpha.txt"), b"POST-UNDO-A").unwrap();
    fs::write(ws.join("beta.txt"), b"POST-UNDO-B").unwrap();
    let s_post_u = cas.capture_snapshot("post-u", 21).unwrap();
    let mut u_child = Command::new(&exe)
        .args([
            "--exact",
            "core::cas_workspace_tx_more_tests::subprocess_c009_worker_entry",
            "--nocapture",
        ])
        .env("HEAV3NS_C009_MODE", "undo")
        .env("HEAV3NS_C009_WS", &ws)
        .env("HEAV3NS_C009_S1", &s_pre_u)
        .env("HEAV3NS_C009_S2", &s_post_u)
        .env("HEAV3NS_CAS_PAUSE_AT", "restore_rename")
        .env("HEAV3NS_CAS_PAUSE_HIT", "2")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut ur = BufReader::new(u_child.stdout.take().unwrap());
    let mut uline = String::new();
    loop {
        uline.clear();
        assert!(ur.read_line(&mut uline).unwrap() > 0);
        if uline.trim() == "CAS_PAUSED:restore_rename" {
            break;
        }
    }
    u_child.kill().unwrap();
    assert!(!u_child.wait().unwrap().success());
    let mut u_rec = WorkspaceSnapshotCas::open(&ws);
    u_rec.reconcile().unwrap();
    assert_eq!(
        fs::read(ws.join("alpha.txt")).unwrap(),
        b"POST-UNDO-A",
        "undo SIGKILL mid-cutover must roll back alpha"
    );
    assert_eq!(
        fs::read(ws.join("beta.txt")).unwrap(),
        b"POST-UNDO-B",
        "undo SIGKILL mid-cutover must roll back beta"
    );
    assert_eq!(count_ws_temps(&ws), 0);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

fn run_visibility_experiment(
    exe: &Path,
    ws: &Path,
    s1: &str,
    s2: &str,
    mode: &str,
) -> (u64, u64, u64, u64, u64) {
    let stop_file = ws.parent().unwrap().join(format!("stop-{mode}"));
    let _ = fs::remove_file(&stop_file);
    let mut child = Command::new(exe)
        .args([
            "--exact",
            "core::cas_workspace_tx_more_tests::subprocess_c009_worker_entry",
            "--nocapture",
        ])
        .env("HEAV3NS_C009_MODE", mode)
        .env("HEAV3NS_C009_WS", ws)
        .env("HEAV3NS_C009_STOP_FILE", &stop_file)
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
            "reader exited early"
        );
        if line.trim() == "READER_READY" {
            break;
        }
    }
    let mut writer = WorkspaceSnapshotCas::open(ws);
    for round in 0..6usize {
        let target = if round % 2 == 0 { s2 } else { s1 };
        writer.restore_full_snapshot(target).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    fs::write(&stop_file, b"stop").unwrap();
    let mut stats = (0, 0, 0, 0, 0);
    loop {
        line.clear();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        if let Some(rest) = line.trim().strip_prefix("STATS:") {
            let p: Vec<u64> = rest.split(':').map(|x| x.parse().unwrap()).collect();
            stats = (p[0], p[1], p[2], p[3], p[4]);
        }
    }
    assert!(child.wait().unwrap().success());
    let _ = fs::remove_file(&stop_file);
    stats
}

#[test]
fn test_c009_visibility_uncooperative_vs_cooperating_readers() {
    let (base, ws, cas_root) = fresh_c009_ws("visibility");
    let exe = std::env::current_exe().unwrap();

    // Populate a_gen.txt + 12 middle files (16 KiB each) + z_gen.txt so multi-file publish spans real wall time
    fs::write(ws.join("a_gen.txt"), b"GEN1").unwrap();
    for i in 0..12usize {
        fs::write(ws.join(format!("m_{i:02}.bin")), vec![b'1'; 16 * 1024]).unwrap();
    }
    fs::write(ws.join("z_gen.txt"), b"GEN1").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let s1 = cas.capture_snapshot("gen1", 0).unwrap();

    fs::write(ws.join("a_gen.txt"), b"GEN2").unwrap();
    for i in 0..12usize {
        fs::write(ws.join(format!("m_{i:02}.bin")), vec![b'2'; 16 * 1024]).unwrap();
    }
    fs::write(ws.join("z_gen.txt"), b"GEN2").unwrap();
    let s2 = cas.capture_snapshot("gen2", 1).unwrap();
    cas.restore_full_snapshot(&s1).unwrap();

    // Experiment A: Uncooperative external reader (NO lock) -> honest measurement of torn observations
    let (u_total, u_g1, u_g2, u_mixed, u_errs) =
        run_visibility_experiment(&exe, &ws, &s1, &s2, "reader_uncooperative");
    println!("C009_VIS_UNCOOPERATIVE total={u_total} gen1={u_g1} gen2={u_g2} mixed={u_mixed} errs={u_errs}");
    assert!(u_total > 0, "uncooperative reader must complete reads");

    // Experiment B: Cooperating reader (`read_transaction` under flock(LOCK_SH)) -> ZERO mixed observations!
    let (c_total, c_g1, c_g2, c_mixed, c_errs) =
        run_visibility_experiment(&exe, &ws, &s1, &s2, "reader_cooperating");
    println!("C009_VIS_COOPERATING total={c_total} gen1={c_g1} gen2={c_g2} mixed={c_mixed} errs={c_errs}");
    assert!(
        c_total > 0 && c_g1 > 0 && c_g2 > 0,
        "cooperating reader must observe both generations"
    );
    assert_eq!(
        c_mixed, 0,
        "cooperating reader MUST NEVER observe mixed generations!"
    );
    assert_eq!(
        c_errs, 0,
        "cooperating reader MUST NOT fail during clean concurrent restores"
    );

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c009_multiprocess_lock_schedules_and_crash_release() {
    let (base, ws, cas_root) = fresh_c009_ws("multiproc-locks");
    let exe = std::env::current_exe().unwrap();

    fs::write(ws.join("doc.txt"), b"state-1").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let s1 = cas.capture_snapshot("s1", 0).unwrap();
    fs::write(ws.join("doc.txt"), b"state-2").unwrap();
    let s2 = cas.capture_snapshot("s2", 1).unwrap();

    // 1. Real OS SIGKILL while holding LOCK_EX and LOCK_SH -> OS kernel releases flock immediately!
    for mode in ["hold_lock_ex", "hold_lock_sh"] {
        let mut holder = Command::new(&exe)
            .args([
                "--exact",
                "core::cas_workspace_tx_more_tests::subprocess_c009_worker_entry",
                "--nocapture",
            ])
            .env("HEAV3NS_C009_MODE", mode)
            .env("HEAV3NS_C009_WS", &ws)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut r = BufReader::new(holder.stdout.take().unwrap());
        let mut line = String::new();
        loop {
            line.clear();
            assert!(r.read_line(&mut line).unwrap() > 0);
            if line.trim() == "LOCK_HELD" {
                break;
            }
        }
        holder.kill().unwrap();
        assert!(!holder.wait().unwrap().success());
        // Must immediately acquire exclusive lock without deadlock
        let lock = acquire_cas_lock(&cas_root).unwrap();
        drop(lock);
    }

    // 2. Concurrent multi-process schedule: capture + restore + undo simultaneously across 3 real OS processes
    let mut workers = Vec::new();
    for role in ["capture", "restore", "undo"] {
        workers.push(
            Command::new(&exe)
                .args([
                    "--exact",
                    "core::cas_workspace_tx_more_tests::subprocess_c009_worker_entry",
                    "--nocapture",
                ])
                .env("HEAV3NS_C009_MODE", "schedule_worker")
                .env("HEAV3NS_C009_ROLE", role)
                .env("HEAV3NS_C009_WS", &ws)
                .env("HEAV3NS_C009_S1", &s1)
                .env("HEAV3NS_C009_S2", &s2)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
    }
    for mut w in workers {
        assert!(
            w.wait().unwrap().success(),
            "concurrent schedule worker crashed"
        );
    }

    // Post-schedule verification: clean state, zero temp leaks, valid snapshots, clean restore
    let mut final_cas = WorkspaceSnapshotCas::open(&ws);
    final_cas.reconcile().unwrap();
    assert_eq!(count_ws_temps(&ws), 0);
    assert!(!cas_root.join(RESTORE_TX_JOURNAL_NAME).exists());
    final_cas.restore_full_snapshot(&s1).unwrap();
    assert_eq!(fs::read(ws.join("doc.txt")).unwrap(), b"state-1");

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}
