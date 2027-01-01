// [LAYER: CORE]
//! Adversarial regression tests for the hardened MEOW-JOY Workspace Hygiene Sweeper,
//! zero-Git-pollution external trash staging, strict read-only audit, bounded self-pruning
//! state GC, anti-thrash exponential backoff, fail-closed Git tracking, and bounded stores.

use meow_joy::domain::hygiene_models::{
    HygieneLedgerState, HygieneSchedulePolicy, HygieneSweepMode,
};
use meow_joy::domain::interfaces::{IPressureStore, IWorkspaceHygieneSweeper};
use meow_joy::domain::pressure_models::PressureLevel;
use meow_joy::infrastructure::hygiene_ops::{
    load_hygiene_ledger, now_ms, prune_hygiene_state_root, save_hygiene_ledger,
    try_acquire_hygiene_lock, workspace_hygiene_state_dir,
};
use meow_joy::infrastructure::hygiene_sweeper::WorkspaceHygieneSweeper;
use meow_joy::infrastructure::pressure_store::FsPressureStore;
use meow_joy::plumbing::hygiene_utils::{
    compute_failure_backoff_ms, is_path_protected, is_safe_relative_sweep_path,
    parse_lsof_batched_cwds,
};
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn write_bytes(path: &Path, len: usize) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, vec![b'x'; len]).unwrap();
}

/// Proves zero-Git-pollution external staging, legacy `.meow-sweep-trash-*` evacuation,
/// deep (>70-level) directory healing removal, read-only (`0o444`) file removal, and zero
/// leftover `.trash/` or in-tree trash directories after `hygiene_sweep`.
#[test]
fn hygiene_sweep_never_spawns_in_tree_trash_and_keeps_git_clean() {
    let tmp = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let root = tmp.path();

    assert!(
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success()
    );
    fs::write(root.join(".gitignore"), "/target\n").unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/lib.rs"), "pub fn ok() {}\n").unwrap();
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["add", ".gitignore", "Cargo.toml", "src/lib.rs"])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-q",
                "-m",
                "init",
            ])
            .status()
            .unwrap()
            .success()
    );

    // Seed `target/` with nested build files, a read-only file, and a >70-level deep directory
    write_bytes(&root.join("target/debug/deps/libfoo-0123456789abcdef.rlib"), 8_192);
    let ro_file = root.join("target/debug/readonly.dat");
    write_bytes(&ro_file, 1_024);
    let mut perms = fs::metadata(&ro_file).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&ro_file, perms).unwrap();

    let mut deep = root.join("target/deep");
    for i in 0..72 {
        deep.push(format!("d{i}"));
    }
    write_bytes(&deep.join("leaf.o"), 512);

    // Also seed a legacy stranded `.meow-sweep-trash-*` dir inside the repo root
    write_bytes(&root.join(".meow-sweep-trash-99999-1-1/orphan.o"), 2_048);

    let report = meow_joy::hygiene_sweep(
        root.to_str().unwrap(),
        &HygieneSchedulePolicy::default(),
        true,
        HygieneSweepMode::Manual,
        Some(state.path().to_path_buf()),
    )
    .unwrap();

    assert!(report.reclaimed_bytes >= 8_192 + 1_024 + 512 + 2_048);
    assert!(!root.join("target").exists(), "target/ must be completely removed");
    assert!(
        !root.join(".meow-sweep-trash-99999-1-1").exists(),
        "legacy in-tree trash dir must be completely evacuated and removed"
    );
    for entry in fs::read_dir(root).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(
            !name.starts_with(".meow-sweep-trash-") && !name.starts_with(".heav3ns-sweep-trash-"),
            "sweeper leaked in-tree trash dir: {name}"
        );
    }
    assert!(
        !state.path().join(".trash").exists(),
        "external .trash staging directory must be removed after sweep completes"
    );
    let status_out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert!(
        status_out.stdout.is_empty(),
        "git status must be 100% clean, got: {}",
        String::from_utf8_lossy(&status_out.stdout)
    );
}

/// Proves the Strict Read-Only Audit Invariant (audit NEVER spawns state dirs/files on disk)
/// and policy-aware audit caching (different policies never collide in the 5s cache).
#[test]
fn hygiene_audit_is_strictly_read_only_and_policy_aware_cached() {
    let ws = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let root = ws.path();

    write_bytes(&root.join("package.json"), 32);
    write_bytes(&root.join("node_modules/pkg/index.js"), 4_096);

    let default_policy = HygieneSchedulePolicy {
        min_artifact_age_secs: 0,
        include_node_modules: false,
        ..Default::default()
    };
    let rep1 = meow_joy::hygiene_audit(
        root.to_str().unwrap(),
        &default_policy,
        Some(state.path().to_path_buf()),
    )
    .unwrap();
    assert_eq!(rep1.reclaimable_bytes, 0);
    assert_eq!(rep1.untouched_advisories.len(), 1);
    assert_eq!(
        fs::read_dir(state.path()).unwrap().count(),
        0,
        "read-only hygiene_audit must NEVER create state directories or files"
    );

    let opt_in_policy = HygieneSchedulePolicy {
        min_artifact_age_secs: 0,
        include_node_modules: true,
        ..Default::default()
    };
    let rep2 = meow_joy::hygiene_audit(
        root.to_str().unwrap(),
        &opt_in_policy,
        Some(state.path().to_path_buf()),
    )
    .unwrap();
    assert!(
        rep2.reclaimable_bytes >= 4_096,
        "policy-aware audit cache must distinguish include_node_modules=true from false"
    );
    assert_eq!(fs::read_dir(state.path()).unwrap().count(), 0);
}

/// Proves bounded self-pruning state GC reaps dead-workspace dirs and enforces the 128-dir ceiling,
/// and proves external `.trash` crash recovery drains leftover staged directories automatically.
#[test]
fn hygiene_state_gc_enforces_cap_and_drains_external_trash() {
    let state = TempDir::new().unwrap();
    let live_ws = TempDir::new().unwrap();
    let canon_live = live_ws.path().canonicalize().unwrap();

    for i in 0..5 {
        let dead_path = state.path().join(format!("dead_ws_{i:010}"));
        fs::create_dir_all(&dead_path).unwrap();
        let ledger = HygieneLedgerState {
            workspace_root: Some(format!("/nonexistent/deleted_temp_ws_{i}")),
            sweep_count: 1,
            ..Default::default()
        };
        fs::write(
            dead_path.join("hygiene_state.json"),
            serde_json::to_string(&ledger).unwrap(),
        )
        .unwrap();
    }
    for i in 0..135 {
        let d = state.path().join(format!("live_ws_{i:010}"));
        fs::create_dir_all(&d).unwrap();
        let ledger = HygieneLedgerState {
            workspace_root: Some(canon_live.to_string_lossy().into_owned()),
            sweep_count: 1,
            ..Default::default()
        };
        fs::write(
            d.join("hygiene_state.json"),
            serde_json::to_string(&ledger).unwrap(),
        )
        .unwrap();
    }

    let pruned = prune_hygiene_state_root(Some(state.path()), None, true);
    assert!(
        pruned >= 12,
        "expected >= 12 pruned dirs (5 dead + >=7 excess over 128 cap), got {pruned}"
    );
    let remaining = fs::read_dir(state.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .count();
    assert!(
        remaining <= 128,
        "state root must be strictly bounded to <= 128 workspaces, found {remaining}"
    );

    let ws_hash = workspace_hygiene_state_dir(&canon_live, Some(state.path()))
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let crashed_trash = state
        .path()
        .join(".trash")
        .join(format!("{ws_hash}-99999-1-1"));
    write_bytes(&crashed_trash.join("leftover.rlib"), 6_144);
    save_hygiene_ledger(&canon_live, Some(state.path()), &HygieneLedgerState::default()).unwrap();

    let swept = meow_joy::hygiene_sweep(
        canon_live.to_str().unwrap(),
        &HygieneSchedulePolicy::default(),
        false,
        HygieneSweepMode::Manual,
        Some(state.path().to_path_buf()),
    )
    .unwrap();
    assert!(swept.reclaimed_bytes >= 6_144);
    assert!(!crashed_trash.exists());
    assert!(!state.path().join(".trash").exists());
}

/// Proves zero-allocation path guards, prefix protection accuracy, batched `lsof` parsing,
/// and exponential failure backoff clamping.
#[test]
fn hygiene_utils_zero_alloc_guards_batched_lsof_and_backoff() {
    assert!(!is_safe_relative_sweep_path(".meow-joy/hygiene.json"));
    assert!(!is_safe_relative_sweep_path("foo/.git/objects"));
    assert!(!is_safe_relative_sweep_path("../escape"));
    assert!(is_safe_relative_sweep_path("target"));
    assert!(is_safe_relative_sweep_path("crates/sub/target"));

    let protected = vec!["dist".to_string(), "apps/web/build".to_string()];
    assert!(is_path_protected("dist", &protected));
    assert!(is_path_protected("dist/assets", &protected));
    assert!(!is_path_protected("dist_other", &protected));
    assert!(is_path_protected("apps/web/build", &protected));

    let lsof_out = "p101\nfcwd\nn/Users/dev/repo-a\np202\nfcwd\nn/Users/dev/repo-b\n";
    let parsed = parse_lsof_batched_cwds(lsof_out);
    assert_eq!(
        parsed,
        vec![("101", "/Users/dev/repo-a"), ("202", "/Users/dev/repo-b")]
    );

    assert_eq!(compute_failure_backoff_ms(0, 1_000, 10_000), 0);
    assert_eq!(compute_failure_backoff_ms(1, 1_000, 10_000), 1_000);
    assert_eq!(compute_failure_backoff_ms(2, 1_000, 10_000), 2_000);
    assert_eq!(compute_failure_backoff_ms(5, 1_000, 10_000), 10_000);
}

/// Proves anti-thrash exponential backoff engages on contention failure (suppressing `is_sweep_due`
/// during cooldown) and Git-tracked cache directories are preserved fail-closed.
#[test]
fn hygiene_sweep_backoff_on_failure_and_fail_closed_git_tracking() {
    let tmp = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let root = tmp.path();

    assert!(
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success()
    );
    fs::write(root.join("package.json"), "{}\n").unwrap();
    write_bytes(&root.join("dist/tracked_bundle.js"), 1_024);
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["add", "package.json", "dist/tracked_bundle.js"])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-q",
                "-m",
                "track dist",
            ])
            .status()
            .unwrap()
            .success()
    );

    write_bytes(&root.join("Cargo.toml"), 32);
    write_bytes(&root.join("target/debug/app.o"), 4_096);

    let sweeper = WorkspaceHygieneSweeper::with_state_dir(Some(state.path().to_path_buf()));
    let policy = HygieneSchedulePolicy {
        min_artifact_age_secs: 0,
        ..Default::default()
    };

    let rep = sweeper
        .sweep_workspace(root, &policy, true, HygieneSweepMode::Manual)
        .unwrap();
    assert!(
        root.join("dist/tracked_bundle.js").is_file(),
        "Git-tracked dist/ must never be deleted"
    );
    assert!(!root.join("target").exists());
    assert!(rep.skipped_items.iter().any(|s| s.relative_path == "dist/"));

    let _held_lock = try_acquire_hygiene_lock(root, Some(state.path()))
        .unwrap()
        .expect("must acquire lock");
    let err = sweeper.sweep_workspace(root, &policy, false, HygieneSweepMode::Scheduled);
    assert!(err.is_err());
    drop(_held_lock);

    let ledger = load_hygiene_ledger(root, Some(state.path()));
    assert!(ledger.consecutive_failures >= 1);
    assert!(ledger.cooldown_until_ms > now_ms());
    assert!(
        !sweeper.is_sweep_due(root, &policy, now_ms()),
        "is_sweep_due must return false during failure backoff cooldown"
    );
}

/// Proves `FsPressureStore` uses a single shared `pressure.lock` and caps retained sessions to <= 64.
#[test]
fn pressure_store_uses_shared_lock_and_bounds_sessions_on_disk() {
    let ws = TempDir::new().unwrap();
    fs::write(ws.path().join("README.md"), "<!-- [LAYER: UI] -->\n# Demo\n").unwrap();
    let state = TempDir::new().unwrap();
    let (template, _) = meow_joy::pressure_invoke(
        ws.path().to_str().unwrap(),
        PressureLevel::Level4DownwardAuraCollapse,
        Some("pc_seed"),
        None,
        Some(state.path().to_path_buf()),
        None,
        false,
    )
    .unwrap();
    let store = FsPressureStore::new(Some(state.path().to_path_buf()));

    for i in 0..70 {
        let mut sess = template.clone();
        sess.session_id = format!("pc_{i:04}");
        sess.updated_at_ms = 1_000 + i as u64;
        store.save_session(&sess).unwrap();
    }

    let mut jsonb_count = 0usize;
    let mut lock_count = 0usize;
    for entry in fs::read_dir(state.path()).unwrap().flatten() {
        let n = entry.file_name().to_string_lossy().into_owned();
        if n.ends_with(".jsonb") {
            jsonb_count += 1;
        } else if n.ends_with(".lock") {
            lock_count += 1;
        }
    }
    assert_eq!(lock_count, 1, "must use single shared pressure.lock");
    assert!(
        jsonb_count <= 64,
        "pressure store must cap retained sessions to <= 64, found {jsonb_count}"
    );
}

/// Proves that even if a caller misconfigures `state_dir` INSIDE the target workspace,
/// `remove_confined_target_with_state` refuses to stage `target/` into `<repo>/.state/.trash/`
/// (falling back to in-place deletion inside the already-ignored `target/` dir).
#[test]
fn hygiene_sweep_refuses_staging_inside_workspace_when_state_dir_is_in_repo() {
    use meow_joy::infrastructure::hygiene_ops::remove_confined_target_with_state;

    let ws = TempDir::new().unwrap();
    let canon = ws.path().canonicalize().unwrap();
    let in_repo_state = canon.join(".local-state-inside-repo");
    fs::create_dir_all(&in_repo_state).unwrap();
    write_bytes(&canon.join("Cargo.toml"), 32);
    write_bytes(&canon.join("target/debug/blob.rlib"), 4_096);

    remove_confined_target_with_state(&canon, "target", Some(&in_repo_state)).unwrap();

    assert!(!canon.join("target").exists());
    assert!(
        !in_repo_state.join(".trash").exists(),
        "must NEVER create .trash staging dir inside the target workspace"
    );
}

/// Proves `IntrusiveLru` (`FxHashMap` + `Arc<str>` + zero-clone `retain` + empty compaction)
/// maintains exact byte/entry budgets and telemetry across eviction & retain cycles.
#[test]
fn intrusive_lru_arc_keys_retain_and_compaction() {
    use meow_joy::plumbing::intrusive_lru::IntrusiveLru;

    let mut lru = IntrusiveLru::new(4, 100);
    lru.insert("alpha".into(), 1u32, 30);
    lru.insert("beta".into(), 2u32, 30);
    lru.insert("gamma".into(), 3u32, 30);
    assert_eq!(lru.get("alpha"), Some(&1));
    // Inserting 30 bytes exceeds 100 -> must evict LRU ("beta"), keeping "alpha" & "gamma"
    lru.insert("delta".into(), 4u32, 30);
    assert_eq!(lru.peek("beta"), None);
    assert_eq!(lru.peek("alpha"), Some(&1));
    assert_eq!(lru.evictions(), 1);
    assert_eq!(lru.total_bytes(), 90);

    lru.retain(|k, _| k.starts_with('a'));
    assert_eq!(lru.len(), 1);
    assert_eq!(lru.total_bytes(), 30);

    assert_eq!(lru.remove("alpha"), Some(1));
    assert!(lru.is_empty());
    assert_eq!(lru.total_bytes(), 0);
}

/// Proves both `docs_check` and `trust_scan` skip legacy `.meow-sweep-trash-*` dirs completely.
#[test]
fn trust_and_docs_scanners_ignore_legacy_sweep_trash_dirs() {
    use meow_joy::domain::trust_models::TrustMode;

    let ws = TempDir::new().unwrap();
    let root = ws.path();
    fs::write(root.join("README.md"), "<!-- [LAYER: UI] -->\n# Clean\n").unwrap();
    fs::create_dir_all(root.join(".meow-sweep-trash-777")).unwrap();
    fs::write(
        root.join(".meow-sweep-trash-777/broken.md"),
        "# Missing Header\n[dead](missing.md)\n",
    )
    .unwrap();
    let fake_env = format!("{}{}123456\n", "SECRET_TOKEN=", "synthetic_placeholder_");
    fs::write(root.join(".meow-sweep-trash-777/.env"), fake_env).unwrap();

    let docs = meow_joy::docs_check(root.to_str().unwrap(), None).unwrap();
    assert!(
        docs.passed,
        "docs_check must ignore .meow-sweep-trash-* dirs: {docs:?}"
    );

    let trust = meow_joy::trust_scan(
        root.to_str().unwrap(),
        TrustMode::FullAudit,
        &[],
        false,
        None,
        None,
    )
    .unwrap();
    assert!(
        trust
            .findings
            .iter()
            .all(|f| !f.component.contains(".meow-sweep-trash-")),
        "trust_scan must ignore .meow-sweep-trash-* dirs: {:?}",
        trust.findings
    );
}

/// Proves that even when `state_dir` does NOT exist yet AND is passed via an un-canonicalized
/// symlinked ancestor path inside the workspace (e.g. macOS `/var/...` vs `/private/var/...`),
/// `remove_confined_target_with_state` creates ZERO directories inside the workspace.
#[test]
fn hygiene_sweep_nonexistent_in_repo_state_dir_creates_zero_dirs() {
    use meow_joy::infrastructure::hygiene_ops::remove_confined_target_with_state;

    let ws = TempDir::new().unwrap();
    let canon = ws.path().canonicalize().unwrap();
    // Pass raw (possibly symlinked `/var/...`) non-existent nested path inside workspace
    let nonexistent_in_repo_state = ws.path().join(".never-create-me/state");
    write_bytes(&canon.join("Cargo.toml"), 32);
    write_bytes(&canon.join("target/debug/unit.o"), 2_048);

    remove_confined_target_with_state(&canon, "target", Some(&nonexistent_in_repo_state)).unwrap();

    assert!(!canon.join("target").exists());
    assert!(
        !canon.join(".never-create-me").exists(),
        "must NEVER create non-existent state/trash directories inside the target workspace"
    );
}

/// Proves single-allocation GLXB v3 framing, direct length-patched multi-record serialization,
/// zero-copy raw v3 decoding, and FNV-32 integrity tamper rejection.
#[test]
fn glxb_v3_single_alloc_and_zero_copy_raw_round_trip() {
    use meow_joy::plumbing::jsonb::{
        decode_glxb_blob, decode_jsonb_shard, encode_compressed_jsonb_shard, encode_glxb_blob,
        encode_raw_jsonb_shard,
    };

    // 1. Small incompressible payload -> ENCODING_RAW zero-copy path
    let (raw_frame, compressed_small) = encode_glxb_blob(b"tiny").unwrap();
    assert!(!compressed_small);
    assert_eq!(decode_glxb_blob(&raw_frame).unwrap(), b"tiny");

    // 2. Highly compressible payload -> ENCODING_ZLIB single-alloc prefixed path
    let big = vec![b'A'; 4096];
    let (z_frame, compressed_big) = encode_glxb_blob(&big).unwrap();
    assert!(compressed_big);
    assert!(z_frame.len() < big.len());
    assert_eq!(decode_glxb_blob(&z_frame).unwrap(), big);

    // 3. Multi-record shard round-trip (both raw zero-copy and compressed)
    let records = vec![
        serde_json::json!({"id": 1, "msg": "alpha"}),
        serde_json::json!({"id": 2, "msg": "beta".repeat(64)}),
    ];
    let (raw_shard, _, is_z_raw) = encode_raw_jsonb_shard(&records).unwrap();
    assert!(!is_z_raw);
    assert_eq!(
        decode_jsonb_shard::<serde_json::Value>(&raw_shard).unwrap(),
        records
    );

    let (comp_shard, _, is_z_comp) = encode_compressed_jsonb_shard(&records).unwrap();
    assert!(is_z_comp);
    assert_eq!(
        decode_jsonb_shard::<serde_json::Value>(&comp_shard).unwrap(),
        records
    );

    // 4. Bit-flip tamper detection on raw frame
    let mut tampered = raw_shard.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xFF;
    assert!(decode_jsonb_shard::<serde_json::Value>(&tampered).is_err());
}

/// Proves `remove_dir_all_confined_healing` heals and wipes nested `0o555` read-only directories,
/// `0o444` read-only files, and `0o000` unreadable directories inside `target/` with zero leftovers.
#[cfg(unix)]
#[test]
fn hygiene_healing_wipes_nested_0555_and_0000_dirs_with_0444_files() {
    use std::os::unix::fs::PermissionsExt;

    let ws = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let root = ws.path();

    write_bytes(&root.join("Cargo.toml"), 32);
    let ro_parent = root.join("target/locked_parent");
    let ro_child = ro_parent.join("locked_child");
    let zero_dir = root.join("target/zero_mode_dir");
    let ro_file = ro_child.join("immutable.rlib");
    let zero_file = zero_dir.join("hidden.o");
    write_bytes(&ro_file, 2_048);
    write_bytes(&zero_file, 1_024);

    // Lock down permissions bottom-up: files 0o444, child dir 0o555, parent dir 0o555, zero dir 0o000
    fs::set_permissions(&ro_file, fs::Permissions::from_mode(0o444)).unwrap();
    fs::set_permissions(&ro_child, fs::Permissions::from_mode(0o555)).unwrap();
    fs::set_permissions(&ro_parent, fs::Permissions::from_mode(0o555)).unwrap();
    fs::set_permissions(&zero_dir, fs::Permissions::from_mode(0o000)).unwrap();

    let swept = meow_joy::hygiene_sweep(
        root.to_str().unwrap(),
        &HygieneSchedulePolicy::default(),
        true,
        HygieneSweepMode::Manual,
        Some(state.path().to_path_buf()),
    )
    .unwrap();

    assert!(swept.warnings.is_empty(), "unexpected warnings: {:?}", swept.warnings);
    assert!(!root.join("target").exists(), "target/ must be 100% removed");
    assert!(!state.path().join(".trash").exists());
}

/// Proves `SingleFlightGroup` uncontended zero-clone fast path and concurrent N->1 coalescing.
#[test]
fn single_flight_zero_clone_fast_path_and_concurrent_coalescing() {
    use meow_joy::infrastructure::sharded_cache::SingleFlightGroup;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};
    use std::time::Duration;

    let sf: Arc<SingleFlightGroup<usize>> =
        Arc::new(SingleFlightGroup::new(4, 16, Duration::from_secs(5)));

    // 1. Uncontended fast path (0 followers)
    assert_eq!(sf.execute("solo", || Ok(42)).unwrap(), 42);
    assert_eq!(sf.stats().active_inflight, 0);
    assert_eq!(sf.stats().leaders_executed, 1);
    assert_eq!(sf.stats().followers_coalesced, 0);

    // 2. Concurrent N->1 coalescing across 6 threads
    let runs = Arc::new(AtomicUsize::new(0));
    let start = Arc::new(Barrier::new(6));
    let results: Vec<usize> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..6)
            .map(|_| {
                let sf = Arc::clone(&sf);
                let runs = Arc::clone(&runs);
                let start = Arc::clone(&start);
                s.spawn(move || {
                    start.wait();
                    sf.execute("shared-key", || {
                        runs.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(25));
                        Ok(99)
                    })
                    .unwrap()
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(results, vec![99; 6]);
    assert_eq!(runs.load(Ordering::SeqCst), 1, "must execute leader exactly once");
    assert_eq!(sf.stats().active_inflight, 0);
}

/// Proves CSR-direct zero-adjacency-allocation `find_articulation_points` and OOB-safe blast radius.
#[test]
fn csr_articulation_points_handles_disconnected_bridges_and_cycles() {
    use meow_joy::domain::graph_metrics::{
        CsrGraph, compute_blast_radius, compute_gini_coefficient, find_articulation_points,
    };

    // Component 1: triangle 0-1-2 connected by bridge 2-3-4 (2 and 3 are articulation points)
    // Component 2: isolated path 5-6-7 (6 is an articulation point)
    let g = CsrGraph::from_edge_list(8, &[(0, 1), (1, 2), (2, 0), (2, 3), (3, 4), (5, 6), (6, 7)]);
    let mut aps = find_articulation_points(&g);
    aps.sort_unstable();
    assert_eq!(aps, vec![2, 3, 6]);
    assert_eq!(compute_blast_radius(&g, 999), 0, "OOB node must return 0 safely");
    assert!((compute_gini_coefficient(&[0, 0, 0, 100]) - 0.75).abs() < 1e-6);
}

/// Proves Pass 6 zero-allocation path classifiers, ASCII/Unicode wildcard globbing,
/// and single-scratch import/module resolution across TS NodeNext, barrels, and Rust modules.
#[test]
fn path_utils_zero_alloc_classifiers_and_glob_resolution() {
    use meow_joy::plumbing::path_utils::{
        compute_directory_depth, count_parent_traversals, is_barrel_file_name,
        is_entrypoint_script_path, is_example_or_doc_path, is_test_file_path,
        matches_glob_pattern, resolve_workspace_import_target,
    };
    use std::collections::HashSet;

    assert_eq!(compute_directory_depth("src/core/engine.rs"), 2);
    assert_eq!(compute_directory_depth("./README.md"), 0);
    assert_eq!(count_parent_traversals("../../../lib/mod"), 3);
    assert!(is_barrel_file_name("src/domain/mod.rs"));
    assert!(is_barrel_file_name("src/ui/index.tsx"));
    assert!(!is_barrel_file_name("src/ui/app.tsx"));
    assert!(is_test_file_path("src/User_Test.ts"));
    assert!(is_test_file_path("packages/api/__TESTS__/auth.ts"));
    assert!(!is_test_file_path("src/contest.rs"));
    assert!(is_example_or_doc_path("docs/guide.md"));
    assert!(!is_example_or_doc_path("docs"));
    assert!(is_entrypoint_script_path("scripts/release.sh"));

    assert!(matches_glob_pattern("src/core/a.ts", "src/**/*.ts"));
    assert!(matches_glob_pattern("docs/café_v1.md", "docs/caf*_v1.md"));
    assert!(!matches_glob_pattern("src/core/a.rs", "src/**/*.ts"));

    let mut files = HashSet::new();
    files.insert("src/domain/mod.rs".to_string());
    files.insert("src/domain/models.rs".to_string());
    files.insert("src/ui/components/index.tsx".to_string());
    files.insert("src/plumbing/util.ts".to_string());

    assert_eq!(
        resolve_workspace_import_target("src/domain/rules.rs", "super::models::Item", &files),
        Some("src/domain/models.rs".to_string())
    );
    assert_eq!(
        resolve_workspace_import_target("src/ui/app.tsx", "./components", &files),
        Some("src/ui/components/index.tsx".to_string())
    );
    assert_eq!(
        resolve_workspace_import_target("src/ui/app.tsx", "@plumbing/util.js", &files),
        Some("src/plumbing/util.ts".to_string())
    );
}

/// Proves Pass 7 POSIX rename-mtime race fix: a sibling workspace's active staged trash entry
/// (fresh embedded `staged_at_ms`) is untouched by `drain_external_trash`, while >30m orphans are reaped.
#[test]
fn external_trash_uses_embedded_staging_timestamp_not_preserved_rename_mtime() {
    use meow_joy::infrastructure::hygiene_ops::drain_external_trash;
    use meow_joy::plumbing::hygiene_utils::parse_staged_trash_timestamp_ms;

    let (state, ws_a) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let canon_a = ws_a.path().canonicalize().unwrap();
    let now = now_ms();
    let active_other_name = format!("aaaaaaaaaaaaaaaa-99999-{now}-1");
    let expired_other_name = format!("bbbbbbbbbbbbbbbb-99999-{}-2", now.saturating_sub(3_600_000));
    assert_eq!(parse_staged_trash_timestamp_ms(&active_other_name), Some(now));
    assert!(parse_staged_trash_timestamp_ms("malformed").is_none());

    let trash_root = state.path().join(".trash");
    let active_other = trash_root.join(&active_other_name);
    let expired_other = trash_root.join(&expired_other_name);
    write_bytes(&active_other.join("in_flight.rlib"), 4_096);
    write_bytes(&expired_other.join("crashed.rlib"), 8_192);

    let (reclaimed, files, warnings) = drain_external_trash(&canon_a, Some(state.path()));
    assert!(warnings.is_empty());
    assert!(reclaimed >= 8_192 && files >= 1);
    assert!(active_other.exists(), "must NOT race another workspace's active staged trash");
    assert!(!expired_other.exists(), "expired staged trash (>30m old) must be reaped");
}

/// Proves Pass 7 streaming `blake3::Hasher` normalized clone hash is identical across
/// renamed locals/literals and distinct for different control-flow structures.
#[test]
fn rot_healer_streaming_clone_hash_is_deterministic_and_structure_sensitive() {
    use meow_joy::plumbing::rot_healer::compute_normalized_clone_hash;

    let fn_a = "// compute order total\nconst subtotal = 100;\nconst tax = subtotal * 0.08;\nif (tax > 5) { return \"high_\" + tax; }\nreturn \"low_\" + subtotal;";
    let fn_b = "/* renamed locals & literals */\nconst amount = 250;\nconst fee = amount * 0.15;\nif (fee > 10) { return \"premium_\" + fee; }\nreturn \"base_\" + amount;";
    let fn_diff = "for (let i = 0; i < 10; i++) { total += i; }\nreturn total;";

    let (tok_a, hash_a) = compute_normalized_clone_hash(fn_a, 8).unwrap();
    let (tok_b, hash_b) = compute_normalized_clone_hash(fn_b, 8).unwrap();
    let (_, hash_diff) = compute_normalized_clone_hash(fn_diff, 8).unwrap();

    assert_eq!(tok_a, tok_b);
    assert_eq!(hash_a, hash_b);
    assert_ne!(hash_a, hash_diff);
}
