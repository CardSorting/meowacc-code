// [LAYER: CORE]
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::IWorkspaceHygieneSweeper;
use crate::domain::types::posture_eval::evaluate_tool_posture;
use crate::domain::types::posture_types::{AuthorizationVerdict, ExecutionPosture};
use crate::domain::types::runtime::{EngineTickInput, ExecutionAuthorityLevel};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::domain::types::workspace_hygiene::{
    DiskPressureLevel, HygieneArtifactKind, HygieneCandidateAction, HygieneSchedulePolicy,
    HygieneSweepMode, DEFAULT_HYGIENE_INTERVAL_SECS,
};
use crate::infrastructure::workspace_sweeper::WorkspaceHygieneSweeper;
use crate::infrastructure::workspace_sweeper_ops::{
    load_hygiene_ledger, run_command_with_timeout, save_hygiene_ledger,
};
use crate::plumbing::workspace_hygiene::{
    classify_disk_pressure_slug, format_bytes_human, is_safe_relative_sweep_path,
    is_schedule_interval_elapsed, parse_df_pk_output, parse_du_sk_output, parse_lsof_cwd_output,
    parse_rust_hashed_artifact_stem,
};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn unique_hygiene_ws(tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "heav3ns-hygiene-{tag}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn write_bytes(path: &Path, len: usize) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, vec![b'x'; len]).unwrap();
}

#[test]
fn test_plumbing_hygiene_parsers_and_safety_guards() {
    assert_eq!(format_bytes_human(512), "512 B");
    assert_eq!(format_bytes_human(2048), "2 KB");
    assert_eq!(format_bytes_human(3 * 1024 * 1024 + 512 * 1024), "3.5 MB");
    assert_eq!(
        format_bytes_human(27 * 1024 * 1024 * 1024),
        "27.0 GB"
    );

    let df_macos = "Filesystem   1024-blocks      Used Available Capacity  Mounted on\n/dev/disk3s5   971350180 800000000 171350180    83%    /System/Volumes/Data\n";
    let (free, total) = parse_df_pk_output(df_macos).expect("parse macOS df -Pk");
    assert_eq!(free, 171_350_180 * 1024);
    assert_eq!(total, 971_350_180 * 1024);

    let df_spaced = "Filesystem 1024-blocks Used Available Capacity Mounted on\nMacintosh HD   1000000   950000   50000   95%   /\n";
    let (free2, total2) = parse_df_pk_output(df_spaced).expect("parse spaced fs df -Pk");
    assert_eq!(free2, 50_000 * 1024);
    assert_eq!(total2, 1_000_000 * 1024);

    assert_eq!(
        classify_disk_pressure_slug(500 * 1024 * 1024, 100 * 1024 * 1024 * 1024, 10 * 1024 * 1024 * 1024),
        "critical"
    );
    assert_eq!(
        classify_disk_pressure_slug(4 * 1024 * 1024 * 1024, 200 * 1024 * 1024 * 1024, 10 * 1024 * 1024 * 1024),
        "high"
    );
    assert_eq!(
        classify_disk_pressure_slug(150 * 1024 * 1024 * 1024, 500 * 1024 * 1024 * 1024, 10 * 1024 * 1024 * 1024),
        "healthy"
    );

    assert!(is_safe_relative_sweep_path("target"));
    assert!(is_safe_relative_sweep_path("HEAV3NS-MICRO/target"));
    assert!(is_safe_relative_sweep_path("frontend/tsconfig.tsbuildinfo"));
    assert!(!is_safe_relative_sweep_path(""));
    assert!(!is_safe_relative_sweep_path(".."));
    assert!(!is_safe_relative_sweep_path("../outside"));
    assert!(!is_safe_relative_sweep_path("/etc/passwd"));
    assert!(!is_safe_relative_sweep_path(".git"));
    assert!(!is_safe_relative_sweep_path("sub/.git/objects"));
    assert!(!is_safe_relative_sweep_path("src"));
    assert!(!is_safe_relative_sweep_path(".env"));

    assert!(is_schedule_interval_elapsed(0, 100_000, 3600, 0));
    assert!(!is_schedule_interval_elapsed(100_000, 200_000, 3600, 0));
    assert!(is_schedule_interval_elapsed(100_000, 100_000 + 3_600_000, 3600, 0));
    assert!(!is_schedule_interval_elapsed(0, 100_000, 3600, 200_000));
}

#[test]
fn test_sweeper_reclaims_nested_build_caches_and_preserves_protected_dirs() {
    let ws = unique_hygiene_ws("nested-caches");
    // Replicate realistic multi-crate + frontend + wrangler + Swift workspace layout
    write_bytes(&ws.join("Cargo.toml"), 64);
    write_bytes(&ws.join("src/main.rs"), 128);
    write_bytes(&ws.join("target/debug/deps/libhuge.rlib"), 16_384);
    write_bytes(&ws.join("HEAV3NS-MICRO/Cargo.toml"), 64);
    write_bytes(&ws.join("HEAV3NS-MICRO/target/debug/incremental/inc.bin"), 8_192);
    write_bytes(&ws.join("native/Package.swift"), 64);
    write_bytes(&ws.join("native/.build/debug/mod.o"), 4_096);
    write_bytes(&ws.join("frontend/package.json"), 64);
    write_bytes(&ws.join("frontend/dist/app.js"), 4_096);
    write_bytes(&ws.join("frontend/tsconfig.tsbuildinfo"), 2_048);
    write_bytes(&ws.join("frontend/node_modules/pkg/index.js"), 4_096);
    write_bytes(&ws.join("cloudflare/wrangler.toml"), 64);
    write_bytes(&ws.join("cloudflare/.wrangler/tmp/local.cache"), 1_024);
    write_bytes(&ws.join(".galxai-local/data/r2/state.jsonb"), 4_096);
    write_bytes(&ws.join(".DS_Store"), 128);
    write_bytes(&ws.join("docs/.DS_Store"), 128);

    let sweeper = WorkspaceHygieneSweeper::new();
    let policy = HygieneSchedulePolicy {
        min_artifact_age_secs: 0,
        stale_full_target_age_secs: 0,
        ..Default::default()
    };

    // 1. Dry-run audit must find all caches without deleting anything
    let audit = sweeper.audit_workspace(&ws, &policy).expect("audit");
    assert_eq!(audit.mode, HygieneSweepMode::Audit);
    assert_eq!(audit.reclaimed_bytes, 0);
    assert!(audit.reclaimable_bytes >= 36_096);
    assert!(ws.join("target/debug/deps/libhuge.rlib").is_file());
    assert!(audit
        .untouched_advisories
        .iter()
        .any(|c| c.relative_path == "frontend/node_modules/"));
    assert!(audit
        .untouched_advisories
        .iter()
        .any(|c| c.relative_path == ".galxai-local/"));

    // 2. Sweep removes all stale caches while leaving source, node_modules, and .galxai-local intact
    let report = sweeper
        .sweep_workspace(&ws, &policy, true, HygieneSweepMode::Manual)
        .expect("sweep");
    assert!(report.reclaimed_bytes >= 36_096);
    assert!(report.removed_count >= 8);
    assert!(!ws.join("target").exists());
    assert!(!ws.join("HEAV3NS-MICRO/target").exists());
    assert!(!ws.join("native/.build").exists());
    assert!(!ws.join("frontend/dist").exists());
    assert!(!ws.join("frontend/tsconfig.tsbuildinfo").exists());
    assert!(!ws.join("cloudflare/.wrangler").exists());
    assert!(!ws.join(".DS_Store").exists());
    assert!(!ws.join("docs/.DS_Store").exists());

    // Source & protected directories MUST remain untouched!
    assert!(ws.join("src/main.rs").is_file());
    assert!(ws.join("frontend/node_modules/pkg/index.js").is_file());
    assert!(ws.join(".galxai-local/data/r2/state.jsonb").is_file());

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn test_sweeper_never_deletes_git_tracked_files_and_compacts_git() {
    let ws = unique_hygiene_ws("git-tracked");
    let init_ok = Command::new("git")
        .arg("init")
        .arg(&ws)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !init_ok {
        let _ = fs::remove_dir_all(&ws);
        return;
    }
    let _ = Command::new("git")
        .args(["-C", ws.to_str().unwrap(), "config", "user.email", "test@heav3ns.dev"])
        .output();
    let _ = Command::new("git")
        .args(["-C", ws.to_str().unwrap(), "config", "user.name", "HEAV3NS Test"])
        .output();

    write_bytes(&ws.join("Cargo.toml"), 64);
    write_bytes(&ws.join("frontend/package.json"), 64);
    // Commit frontend/dist/tracked.js so Git tracks it!
    write_bytes(&ws.join("frontend/dist/tracked.js"), 1024);
    let _ = Command::new("git")
        .args(["-C", ws.to_str().unwrap(), "add", "Cargo.toml", "frontend/package.json", "frontend/dist/tracked.js"])
        .output();
    let _ = Command::new("git")
        .args(["-C", ws.to_str().unwrap(), "commit", "-m", "initial"])
        .output();

    // Add untracked build cache + .DS_Store
    write_bytes(&ws.join("target/debug/untracked.o"), 8_192);
    write_bytes(&ws.join(".DS_Store"), 128);

    let sweeper = WorkspaceHygieneSweeper::new();
    let policy = HygieneSchedulePolicy {
        min_artifact_age_secs: 0,
        stale_full_target_age_secs: 0,
        ..Default::default()
    };
    let report = sweeper
        .sweep_workspace(&ws, &policy, true, HygieneSweepMode::Manual)
        .expect("git sweep");

    // Tracked frontend/dist/ MUST be skipped and preserved!
    assert!(ws.join("frontend/dist/tracked.js").is_file());
    assert!(report
        .skipped_items
        .iter()
        .any(|c| c.relative_path == "frontend/dist/" && c.action == HygieneCandidateAction::SkipTracked));
    // Untracked caches MUST be cleaned and git gc should compact objects!
    assert!(!ws.join("target").exists());
    assert!(!ws.join(".DS_Store").exists());
    assert!(report.git_gc_ran);

    let status_out = Command::new("git")
        .args(["-C", ws.to_str().unwrap(), "status", "--porcelain"])
        .output()
        .expect("git status");
    assert!(
        String::from_utf8_lossy(&status_out.stdout).trim().is_empty(),
        "git status must remain clean after sweep"
    );

    let _ = fs::remove_dir_all(&ws);
}

#[cfg(unix)]
#[test]
fn test_sweeper_respects_active_cargo_lock_fresh_grace_and_symlink_safety() {
    let ws = unique_hygiene_ws("lock-and-symlink");
    let outside = unique_hygiene_ws("outside-precious");
    write_bytes(&outside.join("precious.txt"), 256);

    write_bytes(&ws.join("Cargo.toml"), 64);
    write_bytes(&ws.join("target/.cargo-lock"), 0);
    write_bytes(&ws.join("target/debug/active.o"), 4_096);
    write_bytes(&ws.join("frontend/package.json"), 64);
    write_bytes(&ws.join("frontend/dist/fresh.js"), 2_048);

    // Symlink nested cache pointing outside workspace
    fs::create_dir_all(ws.join("linked")).unwrap();
    write_bytes(&ws.join("linked/Cargo.toml"), 64);
    std::os::unix::fs::symlink(&outside, ws.join("linked/target")).unwrap();

    let lock_guard = crate::infrastructure::workspace_sweeper_ops::try_acquire_build_dir_locks(
        &ws.join("target"),
        "target",
    )
    .expect("must acquire active cargo lock");

    let sweeper = WorkspaceHygieneSweeper::new();
    let policy = HygieneSchedulePolicy {
        min_artifact_age_secs: 3_600,
        low_disk_free_bytes: 0,
        ..Default::default()
    };

    // Scheduled (non-forced) sweep must skip BOTH locked target/ and fresh frontend/dist/
    let rep = sweeper
        .sweep_workspace(&ws, &policy, false, HygieneSweepMode::Scheduled)
        .expect("scheduled sweep");
    assert!(ws.join("target/debug/active.o").is_file());
    assert!(ws.join("frontend/dist/fresh.js").is_file());
    assert!(outside.join("precious.txt").is_file());
    assert!(rep
        .skipped_items
        .iter()
        .any(|c| c.relative_path == "target/" && c.action == HygieneCandidateAction::SkipActive));
    if !rep.disk_pressure.is_urgent() {
        assert!(rep
            .skipped_items
            .iter()
            .any(|c| c.relative_path == "frontend/dist/" && c.action == HygieneCandidateAction::SkipFresh));
    }

    // Even forced sweep MUST NOT delete actively locked target/ or symlink target outside workspace
    let forced = sweeper
        .sweep_workspace(&ws, &policy, true, HygieneSweepMode::Manual)
        .expect("forced sweep");
    assert!(ws.join("target/debug/active.o").is_file());
    assert!(outside.join("precious.txt").is_file());
    assert!(forced
        .skipped_items
        .iter()
        .any(|c| c.relative_path == "target/" && c.action == HygieneCandidateAction::SkipActive));

    drop(lock_guard);
    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&outside);
}

#[tokio::test]
async fn test_default_schedule_enabled_antithrashing_slash_commands_and_tool() {
    let ws = unique_hygiene_ws("engine-default-schedule");
    write_bytes(&ws.join("Cargo.toml"), 64);
    write_bytes(&ws.join("target/debug/stale.o"), 4_096);

    let engine = AgentEngine::with_defaults(&ws);
    // Default policy MUST be enabled out-of-the-box with a 6h schedule
    let default_policy = engine.hygiene_policy();
    assert!(default_policy.enabled);
    assert_eq!(default_policy.interval_secs, DEFAULT_HYGIENE_INTERVAL_SECS);

    // First scheduled pass runs because workspace has never been swept
    let first = engine.maybe_run_scheduled_hygiene_sweep();
    assert!(first.is_some(), "initial overdue scheduled sweep must run");
    assert!(first.unwrap().is_ok());

    // Immediate second scheduled pass MUST be skipped (anti-thrashing ledger!)
    let mut non_urgent_policy = engine.hygiene_policy();
    non_urgent_policy.low_disk_free_bytes = 0;
    engine.set_hygiene_policy(non_urgent_policy);
    if DiskPressureLevel::evaluate(
        engine.hygiene_status().unwrap()["diskFreeBytes"]
            .as_u64()
            .unwrap_or(0),
        engine.hygiene_status().unwrap()["diskTotalBytes"]
            .as_u64()
            .unwrap_or(0),
        0,
    ) == DiskPressureLevel::Healthy
    {
        assert!(
            engine.maybe_run_scheduled_hygiene_sweep().is_none(),
            "second immediate scheduled check must respect interval cooldown"
        );
    }

    // Slash commands
    let status_reply = engine.tick(EngineTickInput::new("/sweep status")).await.response;
    assert!(status_reply.contains("Auto-Sweeper: ENABLED"));
    let off_reply = engine.tick(EngineTickInput::new("/sweep off")).await.response;
    assert!(off_reply.contains("PAUSED"));
    assert!(!engine.hygiene_policy().enabled);
    let on_reply = engine.tick(EngineTickInput::new("/sweep on")).await.response;
    assert!(on_reply.contains("ENABLED"));
    assert!(engine.hygiene_policy().enabled);
    let int_reply = engine.tick(EngineTickInput::new("/sweep interval 12")).await.response;
    assert!(int_reply.contains("12 hour(s)"));
    assert_eq!(engine.hygiene_policy().interval_secs, 12 * 3600);

    // Posture gate: audit is allowed in Plan mode, while sweep is blocked in Plan mode
    let plan_audit = evaluate_tool_posture(
        ExecutionPosture::Plan,
        "workspace_hygiene",
        &json!({ "action": "audit" }),
        true,
        None,
        &[],
    );
    assert_eq!(plan_audit.verdict, AuthorizationVerdict::Allow);
    let plan_sweep = evaluate_tool_posture(
        ExecutionPosture::Plan,
        "workspace_hygiene",
        &json!({ "action": "sweep" }),
        true,
        None,
        &[],
    );
    assert_eq!(plan_sweep.verdict, AuthorizationVerdict::Deny);

    // Agent tool execution
    let call = ScheduledToolCall {
        id: "call_hygiene_1".to_string(),
        name: "workspace_hygiene".to_string(),
        args: json!({ "action": "sweep", "force": true }),
    };
    let rec = engine
        .tools()
        .execute_single(&call, &ws, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(rec.success, "workspace_hygiene sweep tool should succeed: {:?}", rec.error);
    assert!(!ws.join("target").exists());

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn test_zenith_surgical_rust_pruning_preserves_warm_newest_hash() {
    let ws = unique_hygiene_ws("surgical-rust");
    write_bytes(&ws.join("Cargo.toml"), 64);
    let old_dep = ws.join("target/debug/deps/libserde-1111111111111111.rlib");
    let new_dep = ws.join("target/debug/deps/libserde-2222222222222222.rlib");
    let non_hashed = ws.join("target/debug/deps/keep_me.txt");
    let inc_file = ws.join("target/debug/incremental/mycrate-abc/s-1-data.bin");
    write_bytes(&old_dep, 16_384);
    // Ensure distinct mtime/ordering where new_dep is newest
    std::thread::sleep(std::time::Duration::from_millis(20));
    write_bytes(&new_dep, 12_288);
    write_bytes(&non_hashed, 128);
    write_bytes(&inc_file, 8_192);

    let sweeper = WorkspaceHygieneSweeper::new();
    let policy = HygieneSchedulePolicy {
        min_artifact_age_secs: 0,
        stale_full_target_age_secs: 24 * 3600,
        low_disk_free_bytes: 0,
        ..Default::default()
    };

    // Audit identifies surgical pruning rather than nuking warm target/
    let audit = sweeper.audit_workspace(&ws, &policy).expect("surgical audit");
    assert!(
        audit.removed_items.iter().any(|c| {
            c.relative_path == "target/" && c.action == HygieneCandidateAction::PruneSurgical
        }),
        "warm target/ must schedule PruneSurgical, got: {:?}",
        audit.removed_items
    );

    // Scheduled sweep surgically prunes superseded old hash + incremental while keeping newest build warm!
    let rep = sweeper
        .sweep_workspace(&ws, &policy, false, HygieneSweepMode::Scheduled)
        .expect("surgical sweep");
    assert!(rep.reclaimed_bytes >= 16_384 + 8_192);
    assert!(!old_dep.exists(), "superseded older hash must be pruned");
    assert!(!inc_file.exists(), "stale incremental session must be pruned");
    assert!(new_dep.is_file(), "newest compiled dep hash must stay warm");
    assert!(non_hashed.is_file(), "non-hashed file must be untouched");
    assert!(ws.join("target").is_dir(), "target/ root must stay warm");

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn test_zenith_trash_crash_recovery_repo_protected_paths_and_timeout_guards() {
    // 1. Plumbing parsers for du, lsof, and cargo hashed stems
    assert_eq!(parse_du_sk_output("4096\t/tmp/target\n"), Some(4096 * 1024));
    assert_eq!(
        parse_lsof_cwd_output("p1234\nfcwd\nn/Users/dev/project\n"),
        Some("/Users/dev/project".to_string())
    );
    assert_eq!(
        parse_rust_hashed_artifact_stem("libserde-a1b2c3d4e5f60718.rlib"),
        Some(("libserde".to_string(), "rlib".to_string()))
    );
    assert_eq!(parse_rust_hashed_artifact_stem("not-a-hash.rlib"), None);

    // 2. Timeout-bounded subprocess runner kills hung children cleanly
    let mut slow = Command::new("sleep");
    slow.arg("5");
    let start = std::time::Instant::now();
    let err = run_command_with_timeout(slow, 120).expect_err("must time out");
    assert!(err.contains("timed out"));
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "timed-out command took too long: {:?}",
        start.elapsed()
    );

    // 3. Crash recovery of leftover `.heav3ns-sweep-trash-*` + repo `.heav3ns/hygiene.json` protectedPaths
    let ws = unique_hygiene_ws("crash-and-protect");
    write_bytes(&ws.join("Cargo.toml"), 64);
    write_bytes(&ws.join("target/debug/old.o"), 4_096);
    write_bytes(&ws.join("frontend/package.json"), 64);
    write_bytes(&ws.join("frontend/dist/keep-release.js"), 2_048);
    write_bytes(
        &ws.join(".heav3ns-sweep-trash-99999-1000-1/orphaned.bin"),
        4_096,
    );
    fs::create_dir_all(ws.join(".heav3ns")).unwrap();
    fs::write(
        ws.join(".heav3ns/hygiene.json"),
        r#"{ "protectedPaths": ["frontend/dist"] }"#,
    )
    .unwrap();

    let sweeper = WorkspaceHygieneSweeper::new();
    let rep = sweeper
        .sweep_workspace(
            &ws,
            &HygieneSchedulePolicy::default(),
            true,
            HygieneSweepMode::Manual,
        )
        .expect("sweep with crash recovery + protectedPaths");

    assert!(
        !ws.join(".heav3ns-sweep-trash-99999-1000-1").exists(),
        "crashed staging trash directory must be auto-reclaimed"
    );
    assert!(rep
        .removed_items
        .iter()
        .any(|c| c.kind == HygieneArtifactKind::StaleTrashRecovery));
    assert!(!ws.join("target").exists());
    // Repo-protected frontend/dist MUST survive even a forced sweep!
    assert!(ws.join("frontend/dist/keep-release.js").is_file());
    assert!(rep
        .untouched_advisories
        .iter()
        .any(|c| c.relative_path == "frontend/dist/"));

    // 4. Early runaway-bloat trigger fires inside the 6h interval once past 15m anti-thrashing gap
    let mut ledger = load_hygiene_ledger(&ws);
    let now = crate::plumbing::hash_and_math::now_ms();
    ledger.last_sweep_at_ms = now.saturating_sub(20 * 60 * 1000); // 20m ago (< 6h, > 15m)
    ledger.cooldown_until_ms = 0;
    save_hygiene_ledger(&ws, &ledger).unwrap();

    let strict_policy = HygieneSchedulePolicy {
        low_disk_free_bytes: 0,
        reclaim_threshold_bytes: 32 * 1024 * 1024,
        ..Default::default()
    };
    assert!(
        !sweeper.is_sweep_due(&ws, &strict_policy, now),
        "clean repo inside 6h interval must NOT trigger early sweep"
    );
    // Drop a leftover crash-trash dir -> triggers immediate early cleanup!
    write_bytes(
        &ws.join(".heav3ns-sweep-trash-88888-2000-1/stale.bin"),
        1024,
    );
    assert!(
        sweeper.is_sweep_due(&ws, &strict_policy, now),
        "runaway/leftover trash must trigger early sweep inside 6h interval"
    );

    // 5. Read-only (0o444 / 0o555) cache files inside target/ must be permission-healed and cleanly swept!
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ro_ws = unique_hygiene_ws("readonly-cache-heal");
        write_bytes(&ro_ws.join("Cargo.toml"), 64);
        let ro_dir = ro_ws.join("target/debug/ro_sub");
        let ro_file = ro_dir.join("locked_artifact.rlib");
        write_bytes(&ro_file, 2_048);
        fs::set_permissions(&ro_file, fs::Permissions::from_mode(0o444)).unwrap();
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();

        let ro_rep = sweeper
            .sweep_workspace(
                &ro_ws,
                &HygieneSchedulePolicy::default(),
                true,
                HygieneSweepMode::Manual,
            )
            .expect("sweep must heal read-only cache perms");
        assert!(!ro_ws.join("target").exists(), "read-only target/ must be completely removed");
        assert!(ro_rep.reclaimed_bytes >= 2_048);
        let _ = fs::remove_dir_all(&ro_ws);
    }

    // 6. Cargo co-active build cohort protection & synchronized .fingerprint/ cleanup
    {
        let co_ws = unique_hygiene_ws("cargo-cohort-fp");
        write_bytes(&co_ws.join("Cargo.toml"), 64);
        let fp_old = co_ws.join("target/debug/.fingerprint/serde-1111111111111111/lib-serde.json");
        let fp_new = co_ws.join("target/debug/.fingerprint/serde-2222222222222222/lib-serde.json");
        write_bytes(&co_ws.join("target/debug/deps/libserde-1111111111111111.rlib"), 8_192);
        write_bytes(&fp_old, 512);
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_bytes(&co_ws.join("target/debug/deps/libserde-2222222222222222.rlib"), 8_192);
        write_bytes(&fp_new, 512);

        let policy_zero = HygieneSchedulePolicy {
            min_artifact_age_secs: 0,
            stale_full_target_age_secs: 24 * 3600,
            low_disk_free_bytes: 0,
            ..Default::default()
        };
        let rep = sweeper
            .sweep_workspace(&co_ws, &policy_zero, false, HygieneSweepMode::Scheduled)
            .expect("cohort + fp surgical sweep");
        assert!(rep.reclaimed_bytes >= 8_192 + 512);
        assert!(
            !co_ws.join("target/debug/.fingerprint/serde-1111111111111111").exists(),
            "dead .fingerprint dir matching pruned dep hash must be cleaned"
        );
        assert!(
            fp_new.is_file(),
            "live .fingerprint dir for active dep hash must be preserved"
        );
        let _ = fs::remove_dir_all(&co_ws);
    }

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn test_pass5_kernel_build_lock_mutual_exclusion_and_protected_no_infinite_wake() {
    use crate::infrastructure::workspace_sweeper_ops::{
        remove_confined_target, try_acquire_build_dir_locks,
    };
    use crate::infrastructure::workspace_sweeper_surgical::surgical_rust_target_pass;

    let sweeper = WorkspaceHygieneSweeper::new();

    // 1. Protected oversized target/ must NOT trigger early runaway-bloat wakes every 15 minutes
    let prot_ws = unique_hygiene_ws("protected-no-loop");
    write_bytes(&prot_ws.join("Cargo.toml"), 64);
    write_bytes(&prot_ws.join("target/debug/blob.rlib"), 65_536);
    fs::create_dir_all(prot_ws.join(".heav3ns")).unwrap();
    fs::write(
        prot_ws.join(".heav3ns/hygiene.json"),
        r#"{ "protectedPaths": ["target"] }"#,
    )
    .unwrap();
    let policy = HygieneSchedulePolicy {
        interval_secs: 6 * 3600,
        min_artifact_age_secs: 0,
        max_target_cache_bytes: 16_384,
        reclaim_threshold_bytes: 16_384,
        low_disk_free_bytes: 0,
        ..Default::default()
    };
    let rep = sweeper
        .sweep_workspace(&prot_ws, &policy, false, HygieneSweepMode::Scheduled)
        .expect("initial sweep");
    assert!(prot_ws.join("target/debug/blob.rlib").is_file());
    let twenty_min_later = rep.started_at_ms.saturating_add(20 * 60 * 1000);
    assert!(
        !sweeper.is_sweep_due(&prot_ws, &policy, twenty_min_later),
        "protected oversized target/ must never trigger 15-minute infinite early-wake loop"
    );
    let _ = fs::remove_dir_all(&prot_ws);

    // 2. Kernel flock held on target/.cargo-lock blocks BOTH remove_confined_target and surgical prune
    #[cfg(unix)]
    {
        let lock_ws = unique_hygiene_ws("kernel-lock-toctou");
        write_bytes(&lock_ws.join("Cargo.toml"), 64);
        write_bytes(&lock_ws.join("target/.cargo-lock"), 0);
        write_bytes(&lock_ws.join("target/debug/deps/libfoo-1111111111111111.rlib"), 4_096);
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_bytes(&lock_ws.join("target/debug/deps/libfoo-2222222222222222.rlib"), 4_096);
        let canon = lock_ws.canonicalize().unwrap();
        let target_dir = canon.join("target");

        let held_locks = try_acquire_build_dir_locks(&target_dir, "target")
            .expect("must acquire build lock initially");
        assert!(
            remove_confined_target(&canon, "target").is_err(),
            "remove_confined_target must fail closed when .cargo-lock is actively held"
        );
        let (pruned_bytes, _) = surgical_rust_target_pass(&target_dir, 0, false, 4_000);
        assert_eq!(pruned_bytes, 0, "surgical prune must skip when .cargo-lock is actively held");
        assert!(target_dir.join("debug/deps/libfoo-1111111111111111.rlib").is_file());

        drop(held_locks);
        remove_confined_target(&canon, "target")
            .expect("removal must succeed cleanly once compiler releases .cargo-lock");
        assert!(!target_dir.exists());
        let _ = fs::remove_dir_all(&lock_ws);
    }
}

#[test]
fn test_pass6_cross_target_profiles_git_worktrees_and_inplace_gitignore_invalidation() {
    use crate::infrastructure::search_tools::execute_grep_search;
    use crate::infrastructure::workspace_index::{
        get_or_build_workspace_index, invalidate_all_workspace_caches,
        is_workspace_index_fresh_on_disk,
    };
    use crate::infrastructure::workspace_sweeper_ops::{
        is_git_index_locked, probe_git_objects, resolve_git_dir,
    };
    use crate::infrastructure::workspace_sweeper_surgical::surgical_rust_target_pass;

    // 1. Dynamic discovery of cross-target triples (`target/wasm32-unknown-unknown/release`)
    //    and custom profiles (`target/profiling`) in surgical_rust_target_pass
    let prof_ws = unique_hygiene_ws("pass6-multi-profile");
    let wasm_old = prof_ws.join("target/wasm32-unknown-unknown/release/deps/libapp-1111111111111111.rlib");
    let wasm_new = prof_ws.join("target/wasm32-unknown-unknown/release/deps/libapp-2222222222222222.rlib");
    let custom_inc = prof_ws.join("target/profiling/incremental/app-abc123/s-001/dep.bin");
    write_bytes(&wasm_old, 8_192);
    write_bytes(&custom_inc, 4_096);
    std::thread::sleep(std::time::Duration::from_millis(20));
    write_bytes(&wasm_new, 8_192);

    let (reclaimed, files) = surgical_rust_target_pass(&prof_ws.join("target"), 0, false, 8_000);
    assert!(reclaimed >= 8_192 + 4_096, "must prune both cross-target dep and custom profile inc: {reclaimed}");
    assert!(files >= 2);
    assert!(!wasm_old.exists(), "superseded wasm32 dep must be pruned");
    assert!(wasm_new.is_file(), "newest wasm32 dep must be preserved");
    assert!(!prof_ws.join("target/profiling/incremental/app-abc123").exists());
    let _ = fs::remove_dir_all(&prof_ws);

    // 2. Linked Git worktree (`.git` file + `commondir`) resolution, object count, gc.pid & index.lock,
    //    AND WorkspaceFileIndex immediate invalidation on worktree HEAD change
    let wt_parent = unique_hygiene_ws("pass6-git-worktree");
    let main_git = wt_parent.join("main/.git");
    let wt_gitdir = main_git.join("worktrees/feat");
    let wt_root = wt_parent.join("feat-wt");
    fs::create_dir_all(main_git.join("objects/ab")).unwrap();
    fs::create_dir_all(&wt_gitdir).unwrap();
    fs::create_dir_all(wt_root.join("src")).unwrap();
    write_bytes(&main_git.join("objects/ab/1234567890abcdef"), 512);
    fs::write(wt_gitdir.join("commondir"), "../..\n").unwrap();
    fs::write(wt_gitdir.join("HEAD"), "ref: refs/heads/feat\n").unwrap();
    fs::write(wt_root.join(".git"), format!("gitdir: {}\n", wt_gitdir.display())).unwrap();
    fs::write(wt_root.join("src/a.rs"), "pub fn wt_fn() {}\n").unwrap();

    assert_eq!(resolve_git_dir(&wt_root), Some(wt_gitdir.clone()));
    let (obj_bytes, loose) = probe_git_objects(&wt_root, 4_000);
    assert!(obj_bytes >= 512 && loose == 1, "worktree probe_git_objects must inspect commondir/objects");
    assert!(!is_git_index_locked(&wt_root));
    fs::write(main_git.join("gc.pid"), "99999 host\n").unwrap();
    assert!(is_git_index_locked(&wt_root), "gc.pid in commondir must lock out concurrent git gc");
    let _ = fs::remove_file(main_git.join("gc.pid"));
    fs::write(wt_gitdir.join("index.lock"), "").unwrap();
    assert!(is_git_index_locked(&wt_root), "index.lock in worktree gitdir must be detected");
    let _ = fs::remove_file(wt_gitdir.join("index.lock"));

    invalidate_all_workspace_caches();
    let _ = get_or_build_workspace_index(&wt_root, None);
    assert!(is_workspace_index_fresh_on_disk(&wt_root));
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(wt_gitdir.join("HEAD"), "ref: refs/heads/other\n").unwrap();
    assert!(
        !is_workspace_index_fresh_on_disk(&wt_root),
        "updating linked worktree HEAD must immediately invalidate WorkspaceFileIndex"
    );
    let _ = fs::remove_dir_all(&wt_parent);

    // 3. In-place `.gitignore` edit (without changing parent directory mtime) immediately invalidates index!
    let gi_ws = unique_hygiene_ws("pass6-inplace-gitignore");
    fs::create_dir_all(gi_ws.join("gen")).unwrap();
    fs::write(gi_ws.join(".gitignore"), "gen/\n").unwrap();
    fs::write(gi_ws.join("gen/code.rs"), "const INPLACE_GI_NEEDLE: u32 = 7;\n").unwrap();
    invalidate_all_workspace_caches();
    let h1 = execute_grep_search(&gi_ws, "INPLACE_GI_NEEDLE", false, 10).expect("grep 1");
    assert!(h1.is_empty(), "gen/ must be ignored initially");

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(gi_ws.join(".gitignore"), "# unignored\n").unwrap();
    let h2 = execute_grep_search(&gi_ws, "INPLACE_GI_NEEDLE", false, 10).expect("grep 2");
    assert_eq!(h2.len(), 1, "in-place .gitignore edit must immediately invalidate WorkspaceFileIndex");
    let _ = fs::remove_dir_all(&gi_ws);
}
