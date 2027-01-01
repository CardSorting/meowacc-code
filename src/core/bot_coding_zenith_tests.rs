// [LAYER: CORE]
//! Deterministic, zero-sleep Zenith Pass 2 verification suite proving Guarantees `G13`–`G19`:
//! - `G13`: Lexicographically sorted RAII file write locks & fail-closed `FILE_LEASE_HELD_BY_BOT`
//! - `G14`: Shell build/VCS serialization (`cargo`, `swift`, `git` mutations) with lock-free reads
//! - `G15`: Append-only sibling mutation & contract delta injection preserving KV-cache prefix
//! - `G16`: Multi-bot doc-drift ledger, serialized `mark_docs_synced`, and `handoff_job`
//! - `G17`: Compaction-resilient blackboard contract & doc-drift anchor
//! - `G19`: Kill-switch (`overlay.humanOverride`, `kanban.takeOver`) stays `ClassACritical` under `HardShed`

use crate::core::bot_coordinate_tool::{
    acquire_sorted_file_write_guard, try_acquire_shell_resource_lock_now,
};
use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::{classify_rpc_method, EquilibriumController};
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::memory::MemoryStore;
use crate::domain::types::bot_types::BotProfile;
use crate::domain::types::equilibrium_types::{LoadShedState, WorkloadClass};
use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel, ExecutionPosture};
use crate::plumbing::bot_coordination::{classify_shell_resource_lock, ShellLockKind};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Barrier;

fn temp_coding_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_bot_coding_{tag}_{}_{n}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn make_coding_engine(root: PathBuf, steps: Vec<ScriptedStepSpec>) -> Arc<AgentEngine> {
    crate::ensure_core_runtime();
    let rt = core_runtime();
    let provider = rt.create_scripted_provider(steps).as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    Arc::new(AgentEngine::with_shared_substrate(
        root,
        AgentConfig::default(),
        provider,
        memory,
        tools,
    ))
}

fn json_map(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

#[tokio::test]
async fn g13_explicit_file_lease_blocks_sibling_bot_fail_closed_and_sorted_locks_prevent_deadlock() {
    let ws = temp_coding_dir("g13");
    let engine = make_coding_engine(ws.clone(), vec![]);
    let bots = BotProfile::default_roster(1_000);
    let bot_a = engine.fork_for_bot(&bots[1], ws.clone()); // code-architect
    let bot_b = engine.fork_for_bot(&bots[3], ws.clone()); // ops-watchdog

    // 1. Bot A claims `src/app.rs`
    let claim_args = json_map(json!({ "action": "claim_files", "files": ["src/app.rs"], "ttlMs": 30000 }));
    let (res, _) = bot_a
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &claim_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("bot A claim_files");
    assert_eq!(res["ok"], json!(true));

    // 2. Bot B attempts `write_file` on `src/app.rs` -> MUST fail closed with FILE_LEASE_HELD_BY_BOT
    let write_b = json_map(json!({ "path": "src/app.rs", "content": "// clobbered by B" }));
    let err = bot_b
        .tools
        .dispatch_builtin(
            "write_file",
            &write_b,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect_err("Bot B must be blocked by Bot A's file lease");
    assert!(
        err.contains("FILE_LEASE_HELD_BY_BOT"),
        "expected FILE_LEASE_HELD_BY_BOT, got: {err}"
    );
    assert!(!ws.join("src/app.rs").exists(), "File must remain untouched on lease conflict");

    // 3. Bot A writes `src/app.rs` -> succeeds because Bot A holds the lease
    let write_a = json_map(json!({ "path": "src/app.rs", "content": "pub fn alpha() {}\n" }));
    bot_a
        .tools
        .dispatch_builtin(
            "write_file",
            &write_a,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("Bot A owns lease so write must succeed");
    assert_eq!(std::fs::read_to_string(ws.join("src/app.rs")).unwrap(), "pub fn alpha() {}\n");

    // 4. Bot A releases lease -> Bot B can now edit cleanly
    let rel_args = json_map(json!({ "action": "release_files", "files": ["src/app.rs"] }));
    bot_a
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &rel_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("Bot A release_files");
    bot_b
        .tools
        .dispatch_builtin(
            "write_file",
            &write_b,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("Bot B succeeds after Bot A releases lease");

    // 5. Deterministic barrier test proving sorted multi-file locking avoids AB/BA deadlock
    let q = engine.job_queue();
    let barrier = Arc::new(Barrier::new(2));
    let q1 = Arc::clone(&q);
    let b1 = Arc::clone(&barrier);
    let t1 = tokio::spawn(async move {
        b1.wait().await;
        acquire_sorted_file_write_guard(&q1, "bot-1", &["src/z.rs".into(), "src/a.rs".into()])
    });
    let q2 = Arc::clone(&q);
    let b2 = Arc::clone(&barrier);
    let t2 = tokio::spawn(async move {
        b2.wait().await;
        acquire_sorted_file_write_guard(&q2, "bot-2", &["src/a.rs".into(), "src/z.rs".into()])
    });
    let (r1, r2) = tokio::join!(t1, t2);
    let (g1, g2) = (r1.unwrap(), r2.unwrap());
    // Both lock sets sort to [file:src/a.rs, file:src/z.rs], so the loser ALWAYS fails on the FIRST
    // key and never holds a partial set: exactly one winner, zero deadlock, zero partial leaks.
    assert_eq!(
        usize::from(g1.is_ok()) + usize::from(g2.is_ok()),
        1,
        "Sorted acquisition must yield exactly one winner"
    );
    let loser_err = g1.as_ref().err().or(g2.as_ref().err()).cloned().unwrap();
    assert!(loser_err.contains("FILE_LEASE_HELD_BY_BOT") && loser_err.contains("src/a.rs"));
    assert_eq!(q.list_locks().len(), 2, "Only the winner's two locks exist");
    drop(g1);
    drop(g2);
    assert!(q.list_locks().is_empty(), "RAII Drop must leave zero leaked file locks");
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn g14_shell_resource_lock_serializes_builds_and_git_mutations_while_reads_stay_lock_free() {
    let ws = temp_coding_dir("g14");
    let ws_str = ws.to_string_lossy();
    assert_eq!(
        classify_shell_resource_lock("cargo test --lib", &ws_str).map(|(k, _)| k),
        Some(ShellLockKind::CargoBuild)
    );
    assert_eq!(
        classify_shell_resource_lock("cd native && swift test", &ws_str).map(|(k, _)| k),
        Some(ShellLockKind::SwiftBuild)
    );
    assert_eq!(
        classify_shell_resource_lock("git commit -m 'fix'", &ws_str).map(|(k, _)| k),
        Some(ShellLockKind::GitMutation)
    );
    assert_eq!(
        classify_shell_resource_lock("npm install", &ws_str).map(|(k, _)| k),
        Some(ShellLockKind::NodePackageManager)
    );
    // Read-only commands MUST remain completely lock-free for full multi-bot parallelism
    assert!(classify_shell_resource_lock("git status --short", &ws_str).is_none());
    assert!(classify_shell_resource_lock("rg -n foo src/", &ws_str).is_none());
    assert!(classify_shell_resource_lock("ls -la", &ws_str).is_none());

    let engine = make_coding_engine(ws.clone(), vec![]);
    let q = engine.job_queue();
    let (_, guard_a) = try_acquire_shell_resource_lock_now(&q, "code-architect", "cargo test", &ws)
        .expect("acquire A")
        .expect("cargo test requires lock");
    assert!(guard_a.is_some(), "Bot A acquires cargo build lock");

    let (_, guard_b) = try_acquire_shell_resource_lock_now(&q, "ops-watchdog", "cargo check", &ws)
        .expect("acquire B")
        .expect("cargo check requires lock");
    assert!(guard_b.is_none(), "Bot B must see busy cargo build lock while Bot A holds it");

    drop(guard_a);
    let (_, guard_b2) = try_acquire_shell_resource_lock_now(&q, "ops-watchdog", "cargo check", &ws)
        .expect("acquire B after drop")
        .expect("cargo check requires lock");
    assert!(guard_b2.is_some(), "Bot B acquires cargo build lock immediately after RAII drop");
    drop(guard_b2);
    assert!(q.list_locks().is_empty());
    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn g15_g16_g17_blackboard_deltas_doc_drift_handoff_and_compaction_anchor() {
    let ws = temp_coding_dir("g15_17");
    let engine = make_coding_engine(ws.clone(), vec![]);
    let bots = BotProfile::default_roster(1_000);
    let bot_a = engine.fork_for_bot(&bots[1], ws.clone()); // code-architect
    let bot_b = engine.fork_for_bot(&bots[3], ws.clone()); // ops-watchdog

    // Bot A writes a source file -> automatically recorded on shared blackboard + increments doc drift
    let write_a = json_map(json!({ "path": "src/domain/new_contract.rs", "content": "pub struct X;\n" }));
    bot_a
        .tools
        .dispatch_builtin(
            "write_file",
            &write_a,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("write source");

    // Bot A posts a pinned architectural contract
    let post_args = json_map(json!({
        "action": "post_contract",
        "category": "api",
        "title": "New Contract Struct X",
        "summary": "Added src/domain/new_contract.rs exporting X for downstream UI.",
        "files": ["src/domain/new_contract.rs"]
    }));
    bot_a
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &post_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("post_contract");

    // G15: Bot B receives compact append-only sibling delta; second read at new epoch is None
    let (epoch1, delta) = bot_b
        .blackboard()
        .format_delta_for_bot(bot_b.bot_id(), 0)
        .expect("Bot B must see Bot A's contract and file mutation");
    assert!(delta.contains("New Contract Struct X"));
    assert!(delta.contains("src/domain/new_contract.rs"));
    assert!(
        bot_b.blackboard().format_delta_for_bot(bot_b.bot_id(), epoch1).is_none(),
        "No-op delta at current epoch preserves KV-cache prefix stability"
    );

    // G17: Compaction anchor preserves contracts and doc-drift count
    let anchor = bot_b
        .blackboard()
        .format_compaction_anchor(1_500)
        .expect("compaction anchor present");
    assert!(anchor.contains("New Contract Struct X"));
    assert!(anchor.contains("Pending Doc Sync: 1 code edits (src/domain/new_contract.rs)"));
    // Clipping to a tiny budget must still retain the doc-drift obligation.
    let tight = bot_b.blackboard().format_compaction_anchor(0).unwrap();
    assert!(tight.contains("Pending Doc Sync"), "doc-drift must survive clipping: {tight}");

    // G16: Doc-drift counter incremented on code mutation and clears on mark_docs_synced
    let snap_before = engine.blackboard().snapshot();
    assert_eq!(snap_before.code_mutations_since_doc_sync, 1);
    assert!(snap_before
        .dirty_code_paths
        .contains(&"src/domain/new_contract.rs".to_string()));

    let handoff_args = json_map(json!({
        "action": "handoff_job",
        "targetBotId": "ops-watchdog",
        "title": "Sync docs for struct X",
        "prompt": "Update docs and CHANGELOG for src/domain/new_contract.rs"
    }));
    let (handoff_res, _) = bot_a
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &handoff_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("handoff_job");
    assert_eq!(handoff_res["ok"], json!(true));
    let kanban = engine.bot_dispatcher().kanban_snapshot(Some("ops-watchdog"), 0, 20, false);
    assert_eq!(kanban.cards.len(), 1);
    assert_eq!(kanban.cards[0].title, "Sync docs for struct X");

    let sync_args = json_map(json!({
        "action": "mark_docs_synced",
        "summary": "Updated CHANGELOG.md & docs for struct X"
    }));
    bot_b
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &sync_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("mark_docs_synced");
    let snap_after = engine.blackboard().snapshot();
    assert_eq!(snap_after.code_mutations_since_doc_sync, 0);
    assert!(snap_after.dirty_code_paths.is_empty());
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn g16_bot_coordinate_pinned_only_on_bot_forks_and_survives_lru_and_end_task() {
    let ws = temp_coding_dir("g16_pin");
    let engine = make_coding_engine(ws.clone(), vec![]);
    let names = |schemas: Vec<Value>| -> Vec<String> {
        schemas
            .iter()
            .filter_map(|s| s.pointer("/function/name").and_then(Value::as_str).map(str::to_string))
            .collect()
    };
    // Solo main chat: zero prompt-budget regression.
    assert!(!names(engine.tools.current_active_tool_schemas(false)).contains(&"bot_coordinate".to_string()));
    let bot = engine.fork_for_bot(&BotProfile::default_roster(1_000)[1], ws.clone());
    assert!(names(bot.tools.current_active_tool_schemas(false)).contains(&"bot_coordinate".to_string()));
    // Flood the 8-slot LRU and end the task: the pin must not be evicted or cleared.
    let _ = bot.tools.search_and_unlock_tools("", 8, false);
    bot.tools.end_task();
    let after = names(bot.tools.select_tool_schemas_for("refactor regex rename browser gui image", false));
    assert!(after.contains(&"bot_coordinate".to_string()));
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn g19_kill_switch_and_human_override_rpcs_stay_class_a_critical_under_hard_shed() {
    for critical in [
        "overlay.humanOverride",
        "overlay.detachHost",
        "voice.control",
        "desktop.result",
        "kanban.takeOver",
        "kanban.resumeGui",
        "task.cancelAll",
    ] {
        assert_eq!(
            classify_rpc_method(critical),
            WorkloadClass::ClassACritical,
            "{critical} must never be load-shed"
        );
    }
    assert_eq!(classify_rpc_method("kanban.snapshot"), WorkloadClass::ClassBNonCritical);
    assert_eq!(classify_rpc_method("blackboard.snapshot"), WorkloadClass::ClassBNonCritical);

    let ctrl = EquilibriumController::default();
    // Drive the controller into SATURATED with deterministic timestamps (no wall clock).
    let mut state = LoadShedState::Normal;
    for i in 0..64u64 {
        state = ctrl.record_class_a_latency_at(150_000, 10_000 + i);
    }
    assert_eq!(state, LoadShedState::Saturated);
    // Background Class C work is shed...
    assert!(ctrl.try_acquire_class_c_at(10_100).is_err());
    // ...while Class A has no shedding path at all: admission is unconditional.
    ctrl.admit_class_a();
}

#[test]
fn g13_overlong_paths_hash_to_valid_bounded_lock_keys() {
    use crate::plumbing::bot_coordination::{file_lock_key, MAX_LOCK_RESOURCE_LEN};
    let long_a = format!("src/{}/a.rs", "d".repeat(400));
    let long_b = format!("src/{}/b.rs", "d".repeat(400));
    let (ka, kb) = (file_lock_key(&long_a), file_lock_key(&long_b));
    assert!(ka.len() <= MAX_LOCK_RESOURCE_LEN && kb.len() <= MAX_LOCK_RESOURCE_LEN);
    assert_ne!(ka, kb);
    assert_eq!(file_lock_key("src/app.rs"), "file:src/app.rs");
    let ws = temp_coding_dir("g13_long");
    let engine = make_coding_engine(ws.clone(), vec![]);
    let q = engine.job_queue();
    let guard = acquire_sorted_file_write_guard(&q, "bot-long", &[long_a]).expect("long path lock");
    assert_eq!(guard.acquired_keys().len(), 1);
    drop(guard);
    assert!(q.list_locks().is_empty());
    let _ = std::fs::remove_dir_all(&ws);
}
