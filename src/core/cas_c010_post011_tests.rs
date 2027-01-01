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

pub(crate) fn fresh_repro_ws(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!(
        "heav3ns-c010-post011-{tag}-{}-{id}",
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

pub(crate) fn uncompressible(len: usize, seed: u64) -> Vec<u8> {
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

pub(crate) fn sample_receipt(turn: u64, pad: usize) -> TurnReceipt {
    TurnReceipt {
        schema: "heav3ns.receipt/v1".into(),
        turn_id: format!("turn-{turn}"),
        frame_index: turn,
        timestamp_ms: turn,
        provider: "test".into(),
        model: "m".into(),
        posture: "auto".into(),
        outcome: "completed".into(),
        duration_ms: 1,
        usage: ProviderTokenUsage::default(),
        billing_display: "0".into(),
        billing_kind: "free".into(),
        estimated_usd: None,
        prefix_hash: "x".repeat(pad),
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
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NormalizedPersistentState {
    pub(crate) ws_files: BTreeMap<String, String>,
    pub(crate) journal_state: Option<RestoreTxState>,
    pub(crate) ws_tmp_count: usize,
    pub(crate) manifests: BTreeMap<String, BTreeMap<String, String>>,
    pub(crate) blobs: BTreeSet<String>,
    pub(crate) cas_tmp_count: usize,
    pub(crate) logical_cas_bytes: u64,
    pub(crate) physical_cas_bytes: u64,
}

pub(crate) fn capture_normalized_state(ws: &Path, cas_root: &Path) -> NormalizedPersistentState {
    let mut ws_files = BTreeMap::new();
    let mut ws_tmp_count = 0usize;
    if let Ok(rd) = fs::read_dir(ws) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.contains(".heav3ns-cas-tmp-") {
                ws_tmp_count += 1;
            } else if e.file_type().is_ok_and(|t| t.is_file()) {
                ws_files.insert(name, sha256_hex(&fs::read(e.path()).unwrap()));
            }
        }
    }
    let jpath = cas_root.join(RESTORE_TX_JOURNAL_NAME);
    let journal_state = if jpath.exists() {
        serde_json::from_str::<RestoreTxJournal>(&fs::read_to_string(&jpath).unwrap())
            .ok()
            .map(|j| j.state)
    } else {
        None
    };
    let mut manifests = BTreeMap::new();
    for (_, m) in load_manifests_with_paths(cas_root) {
        let fm: BTreeMap<String, String> =
            m.files.into_iter().map(|(k, v)| (k, v.sha256)).collect();
        manifests.insert(m.id, fm);
    }
    let mut blobs = BTreeSet::new();
    let mut cas_tmp_count = 0usize;
    let mut logical_cas_bytes = 0u64;
    let mut physical_cas_bytes = 0u64;
    for sub in ["blobs", "manifests"] {
        if let Ok(rd) = fs::read_dir(cas_root.join(sub)) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.contains(".tmp.") || name.starts_with(".tmp_") {
                    cas_tmp_count += 1;
                    continue;
                }
                if let Ok(meta) = e.metadata() {
                    if meta.is_file() {
                        logical_cas_bytes = logical_cas_bytes.saturating_add(meta.len());
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::MetadataExt;
                            physical_cas_bytes = physical_cas_bytes
                                .saturating_add(meta.blocks().saturating_mul(512));
                        }
                        if sub == "blobs" {
                            blobs.insert(name);
                        }
                    }
                }
            }
        }
    }
    cas_tmp_count += count_matching(cas_root, ".restore.staging.tmp.");
    cas_tmp_count += count_matching(cas_root, ".receipts.jsonl.tmp.");
    // Verify referential integrity: every manifest blob exists on disk
    for (mid, fm) in &manifests {
        for (rel, h) in fm {
            assert!(
                blobs.contains(h),
                "Dangling blob {h} in manifest {mid} ({rel})"
            );
        }
    }
    // Verify logical accounting parity with committed_cas_bytes_locked
    let lock = acquire_cas_lock(cas_root).unwrap();
    let accounted = committed_cas_bytes_locked(cas_root, &lock);
    drop(lock);
    assert_eq!(
        accounted, logical_cas_bytes,
        "committed_cas_bytes_locked != independent logical disk sum"
    );
    NormalizedPersistentState {
        ws_files,
        journal_state,
        ws_tmp_count,
        manifests,
        blobs,
        cas_tmp_count,
        logical_cas_bytes,
        physical_cas_bytes,
    }
}

pub(crate) fn assert_recover_fixed_point(
    ws: &Path,
    cas_root: &Path,
    label: &str,
) -> NormalizedPersistentState {
    let mut cas = WorkspaceSnapshotCas::open(ws);
    let _ = cas.reconcile().unwrap();
    let s1 = capture_normalized_state(ws, cas_root);
    let st2 = cas.reconcile().unwrap();
    let s2 = capture_normalized_state(ws, cas_root);
    assert_eq!(s1, s2, "{label}: recover(recover(s)) != recover(s)!");
    assert_eq!(st2.tmp_blobs_removed, 0);
    assert_eq!(st2.tmp_manifests_removed, 0);
    assert_eq!(st2.tmp_receipts_removed, 0);
    assert_eq!(st2.tmp_restore_files_removed, 0);
    assert_eq!(st2.evicted_manifests, 0);
    assert_eq!(st2.orphan_blobs_removed, 0);
    assert_eq!(s1.journal_state, None);
    assert_eq!(s1.ws_tmp_count, 0);
    assert_eq!(s1.cas_tmp_count, 0);
    println!(
        "C010_POST011_{label}: OK logical_bytes={} physical_bytes={} manifests={} blobs={}",
        s1.logical_cas_bytes,
        s1.physical_cas_bytes,
        s1.manifests.len(),
        s1.blobs.len()
    );
    s1
}

// =============================================================================
// 1. PERMANENT REGRESSION TESTS (ORIGINALLY FAILING-FIRST ON FROZEN BASELINE)
// =============================================================================

#[cfg(unix)]
#[test]
fn repro_c010_d2_committed_dir_sync_illegal_rollback() {
    use std::os::unix::fs::PermissionsExt;
    let (base, ws, cas_root) = fresh_repro_ws("d2-committed-dirsync");
    fs::write(ws.join("a.txt"), b"GEN1-A").unwrap();
    fs::write(ws.join("b.txt"), b"GEN1-B").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let s_gen1 = cas.capture_snapshot("gen1", 0).unwrap();
    fs::write(ws.join("a.txt"), b"OLD-A").unwrap();
    fs::write(ws.join("b.txt"), b"OLD-B").unwrap();

    // Real kernel EACCES on sync_dir_strict(cas_root) right AFTER fs::rename published Committed
    let cas_root_hook = cas_root.clone();
    let _hook = arm_hook("tx_state_publishing", 1, move || {
        fs::set_permissions(&cas_root_hook, fs::Permissions::from_mode(0o300)).unwrap();
    });
    let res = cas.restore_full_snapshot(&s_gen1);
    drop(_hook);
    fs::set_permissions(&cas_root, fs::Permissions::from_mode(0o700)).unwrap();

    let err = res.expect_err("failed directory sync after Committed rename MUST return Err");
    assert!(
        err.contains("CAS_COMMIT_DURABILITY_AMBIGUOUS"),
        "got: {err}"
    );
    let jpath = cas_root.join(RESTORE_TX_JOURNAL_NAME);
    assert!(
        jpath.exists(),
        "Committed journal MUST remain preserved on disk"
    );
    let j: RestoreTxJournal = serde_json::from_str(&fs::read_to_string(&jpath).unwrap()).unwrap();
    assert_eq!(j.state, RestoreTxState::Committed);
    assert_eq!(fs::read(ws.join("a.txt")).unwrap(), b"GEN1-A");
    assert_eq!(fs::read(ws.join("b.txt")).unwrap(), b"GEN1-B");
    assert_eq!(count_matching(&ws, ".bak."), 2);

    // Pre-rename failure on Committed (hit 4 = Committed write BEFORE rename) MUST STILL roll back cleanly to OLD!
    let s_after = assert_recover_fixed_point(&ws, &cas_root, "FIX_A_AMBIGUOUS_COMMITTED");
    assert_eq!(s_after.ws_files["a.txt"], sha256_hex(b"GEN1-A"));
    fs::write(ws.join("a.txt"), b"OLD2-A").unwrap();
    fs::write(ws.join("b.txt"), b"OLD2-B").unwrap();
    let _pre = arm_fault("journal_write_before_rename", 4);
    let err_pre = cas
        .restore_full_snapshot(&s_gen1)
        .expect_err("pre-rename Committed failure must fail");
    drop(_pre);
    assert!(
        !err_pre.contains("CAS_COMMIT_DURABILITY_AMBIGUOUS"),
        "pre-rename failure is not ambiguous: {err_pre}"
    );
    assert_eq!(fs::read(ws.join("a.txt")).unwrap(), b"OLD2-A");
    assert_eq!(fs::read(ws.join("b.txt")).unwrap(), b"OLD2-B");
    assert!(!has_pending_restore_tx_journal(&cas_root).unwrap());
    assert_eq!(count_matching(&ws, ".heav3ns-cas-tmp-"), 0);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn repro_c010_d3a_reconcile_swallows_dir_sync_failure() {
    let (base, ws, cas_root) = fresh_repro_ws("d3a-reconcile-sync");
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    for i in 0..MAX_STORED_SNAPSHOTS {
        fs::write(ws.join("f.txt"), format!("v-{i}")).unwrap();
        cas.capture_snapshot(&format!("s{i}"), i as u64).unwrap();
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
    extra_m.id = format!("z_extra_{}", extra_m.id);
    extra_m.timestamp_ms = u64::MAX / 2;
    fs::write(
        m_dir.join("9999999999999_z_extra.json"),
        serde_json::to_string_pretty(&extra_m).unwrap(),
    )
    .unwrap();
    // Index 1 in sorted manifest order (now that z_extra is at index 40) is the exact evicted manifest!
    let evicted_sha = load_manifests_with_paths(&cas_root)[1].1.files["f.txt"]
        .sha256
        .clone();
    let evicted_blob = cas_root.join("blobs").join(&evicted_sha);
    assert!(
        evicted_blob.exists(),
        "evictable manifests[1] blob must exist before eviction"
    );
    let orphan_blob = cas_root
        .join("blobs")
        .join("0000000000000000000000000000000000000000000000000000000000000000");
    fs::write(&orphan_blob, b"orphan").unwrap();
    fs::write(cas_root.join(".receipts.jsonl.tmp.9.9.9"), b"tmp").unwrap();

    // 1. gc_or_reconcile fault propagates Err
    let _f0 = arm_fault("gc_or_reconcile", 1);
    assert!(cas.reconcile().unwrap_err().contains("gc_or_reconcile"));
    drop(_f0);

    // 2. Attempt 1: reconcile_manifests_dir_sync failure MUST return Err AND defer blob GC (both evicted_blob & orphan_blob MUST survive!)
    let _f1 = arm_fault("reconcile_manifests_dir_sync", 1);
    assert!(cas
        .reconcile()
        .unwrap_err()
        .contains("reconcile_manifests_dir_sync"));
    drop(_f1);
    assert!(
        evicted_blob.exists(),
        "C2.1 Attempt 1: evicted manifest's blob MUST NOT be GC'd before manifests/ sync!"
    );
    assert!(
        orphan_blob.exists(),
        "C2.1 Attempt 1: orphan blob MUST NOT be GC'd before manifests/ sync!"
    );

    // 2b. Attempt 2 (retry barrier after manifest already unlinked in page cache):
    // manifests.len() is now == MAX_STORED_SNAPSHOTS (evicted_any == false), yet reconcile MUST STILL
    // run reconcile_manifests_dir_sync strictly BEFORE unlinking evicted_blob or orphan_blob!
    let _f1_retry = arm_fault("reconcile_manifests_dir_sync", 1);
    assert!(cas
        .reconcile()
        .unwrap_err()
        .contains("reconcile_manifests_dir_sync"));
    drop(_f1_retry);
    assert!(
        evicted_blob.exists(),
        "C2.1 Attempt 2 retry barrier: evicted_blob MUST survive until manifests/ sync succeeds!"
    );
    assert!(
        orphan_blob.exists(),
        "C2.1 Attempt 2 retry barrier: orphan_blob MUST survive until manifests/ sync succeeds!"
    );

    // 3. reconcile_cas_root_dir_sync failure propagates Err (plant fresh temp receipt since step 2 already unlinked the first)
    fs::write(cas_root.join(".receipts.jsonl.tmp.10.10.10"), b"tmp2").unwrap();
    let _f2 = arm_fault("reconcile_cas_root_dir_sync", 1);
    assert!(cas
        .reconcile()
        .unwrap_err()
        .contains("reconcile_cas_root_dir_sync"));
    drop(_f2);

    // 4. reconcile_blobs_dir_sync failure propagates Err (unreferenced blobs exist until step 4 unlinks them after manifests/ sync succeeds!)
    let _f3 = arm_fault("reconcile_blobs_dir_sync", 1);
    assert!(cas
        .reconcile()
        .unwrap_err()
        .contains("reconcile_blobs_dir_sync"));
    drop(_f3);

    // 5. Retry succeeds cleanly and converges to exact fixed point with MAX_STORED_SNAPSHOTS manifests!
    let st = assert_recover_fixed_point(&ws, &cas_root, "FIX_B_RECONCILE_SYNC_RETRY");
    assert_eq!(st.manifests.len(), MAX_STORED_SNAPSHOTS);
    assert!(!evicted_blob.exists());
    assert!(!orphan_blob.exists());

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn repro_c010_d3b_manifest_dir_sync_fault_ignored() {
    let (base, ws, cas_root) = fresh_repro_ws("d3b-manifest-dirsync");
    fs::write(ws.join("a.txt"), b"hello").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let _f = arm_fault("manifest_dir_sync", 1);
    let err = cas
        .capture_snapshot("s0", 0)
        .expect_err("manifest_dir_sync fault MUST propagate");
    drop(_f);
    assert!(err.contains("manifest_dir_sync"), "got: {err}");
    // Post-fault recovery converges cleanly (manifest was already renamed after blobs synced)
    let st = assert_recover_fixed_point(&ws, &cas_root, "FIX_C_MANIFEST_DIR_SYNC");
    assert_eq!(st.manifests.len(), 1);
    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

fn run_d3c_receipt_telemetry_isolated() {
    let (base, ws, cas_root) = fresh_repro_ws("d3c-receipt-telemetry");
    let cas = WorkspaceSnapshotCas::open(&ws).with_max_receipts_bytes(1200);
    cas.append_turn_receipt(&sample_receipt(1, 200));
    cas.append_turn_receipt(&sample_receipt(2, 200));

    // 1. Failed sync during compaction MUST record file_syncs == 0
    let b_fail = cas_telemetry::snapshot();
    let _f = arm_fault("receipt_compact_sync", 1);
    cas.append_turn_receipt(&sample_receipt(3, 200));
    drop(_f);
    let d_fail = cas_telemetry::delta(b_fail, cas_telemetry::snapshot());
    assert_eq!(
        d_fail.file_syncs, 0,
        "failed sync_all must NOT increment file_syncs"
    );
    assert_eq!(d_fail.dir_syncs, 0);

    // 2. Successful compaction MUST record file_syncs == 1 and dir_syncs == 1
    let b_ok = cas_telemetry::snapshot();
    cas.append_turn_receipt(&sample_receipt(3, 200));
    let d_ok = cas_telemetry::delta(b_ok, cas_telemetry::snapshot());
    assert_eq!(d_ok.file_syncs, 1);
    assert_eq!(d_ok.dir_syncs, 1);

    // 3. Repeated compactions record exact 1-to-1 syncs (3 compactions -> 3 file_syncs, 3 dir_syncs)
    let b_rep = cas_telemetry::snapshot();
    for t in 4..=6 {
        cas.append_turn_receipt(&sample_receipt(t, 200));
    }
    let d_rep = cas_telemetry::delta(b_rep, cas_telemetry::snapshot());
    assert_eq!(d_rep.file_syncs, 3);
    assert_eq!(d_rep.dir_syncs, 3);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn repro_c010_d3c_compact_receipts_telemetry_undercount() {
    // Run in an isolated child process so exact process-global cas_telemetry assertions
    // (`== 0`, `== 1`, `== 3`) cannot observe increments from parallel sibling tests.
    let exe = std::env::current_exe().unwrap();
    let out = Command::new(&exe)
        .args([
            "--exact",
            "core::cas_c010_post011_tests::c010_post011_sigkill_worker_entry",
            "--ignored",
            "--nocapture",
        ])
        .env("HEAV3NS_C10P_MODE", "receipt_telemetry")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "isolated receipt telemetry subprocess failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
}

// =============================================================================
// 2. ORDER 6 — ALL 8 COMPOUND FAILURE SCHEDULES & REAL SUBPROCESS SIGKILL
// =============================================================================

#[test]
#[ignore]
fn c010_post011_sigkill_worker_entry() {
    if std::env::var("HEAV3NS_C10P_MODE").ok().as_deref() == Some("receipt_telemetry") {
        run_d3c_receipt_telemetry_isolated();
        return;
    }
    let ws = PathBuf::from(std::env::var("HEAV3NS_C10P_WS").unwrap());
    let snap = std::env::var("HEAV3NS_C10P_SNAP").unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let _ = cas.restore_full_snapshot(&snap);
}

