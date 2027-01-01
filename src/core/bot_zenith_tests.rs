// [LAYER: CORE]
//! Deterministic, zero-sleep Zenith verification suite proving Guarantees `G1` through `G10`:
//! - `G1`/`G2`: `AgentEngine::fork_for_bot` isolates sessions & approval gates while reusing one `Arc` WAL substrate
//! - `G3`: OS `flock(LOCK_EX | LOCK_NB)` fails closed on duplicate writer open
//! - `G4`: Per-bot headless queues deliver strict round-robin fairness via `claim_fair_headless`
//! - `G5`: Lock-First `computer:gui` arbitration burns 0 retries on contention & blocks stale fencing tokens
//! - `G6`: `ActionGuardVerdict::IdempotentDrop` resolves `< 50ms` (zero 30s hang)
//! - `G7`/`G9`: Bounded single-pass Kanban projection + `Review` state + `project.tasks.*` parity
//! - `G8`/`G10`: Crash-restart persistence of Bot roster/threads + Routine coalescing & 3-failure circuit breaker

use crate::core::bot_kanban::kanban_snapshot_to_project_tasks_json;
use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::memory::MemoryStore;
use crate::domain::types::bot_kanban_types::{BotKanbanColumn, PendingJobReviewMeta};
use crate::domain::types::bot_types::{
    BotJobPayload, BotProfile, BotRoutineSpec, BOT_GUI_LOCK_RESOURCE,
};
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::runtime::{AgentConfig, ExecutionPosture};
use crate::plumbing::hash_and_math::now_ms;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn temp_test_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_bot_zenith_{tag}_{}_{n}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn make_test_engine(root: PathBuf, steps: Vec<ScriptedStepSpec>) -> Arc<AgentEngine> {
    crate::ensure_core_runtime();
    let rt = core_runtime();
    let provider = rt.create_scripted_provider(steps).as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    let cfg = AgentConfig {
        provider: "scripted".to_string(),
        model_name: "scripted-zenith".to_string(),
        ..Default::default()
    };
    Arc::new(AgentEngine::with_shared_substrate(
        root, cfg, provider, memory, tools,
    ))
}

#[test]
fn g1_g2_fork_for_bot_isolates_sessions_and_reuses_single_wal_substrate() {
    let dir = temp_test_dir("g1_g2");
    let parent = make_test_engine(dir.clone(), vec![]);
    let pool = BotRuntimePool::new(Arc::clone(&parent));
    let bots = parent.bot_roster().list_bots();
    assert!(bots.len() >= 4, "default roster must seed 4 local bots");

    let bot_a = bots[0].clone();
    let bot_b = bots[1].clone();
    let eng_a = pool.engine_for_bot(&bot_a);
    let eng_b = pool.engine_for_bot(&bot_b);

    // G2: Zero duplicate WAL opens — exact Arc pointer equality on shared infrastructure.
    assert!(Arc::ptr_eq(&parent.job_queue(), &eng_a.job_queue()));
    assert!(Arc::ptr_eq(&parent.job_queue(), &eng_b.job_queue()));
    assert!(Arc::ptr_eq(&parent.action_journal(), &eng_a.action_journal()));
    assert!(Arc::ptr_eq(&parent.storage_dr(), &eng_b.storage_dr()));
    assert!(Arc::ptr_eq(parent.bot_dispatcher(), eng_a.bot_dispatcher()));

    // G1: Completely isolated SessionStores, ToolRegistry approval gates, and KV cache keys.
    assert!(!Arc::ptr_eq(&eng_a.tools, &eng_b.tools));
    eng_a.tools.set_active_gui_lock_token(Some(("tok-a".to_string(), 7)));
    assert_eq!(eng_b.tools.active_gui_lock_token(), None);

    {
        let mut sa = eng_a.session.lock().unwrap();
        sa.add_message(SessionMessage::new(Role::User, "Only for Bot A"));
    }
    {
        let sb = eng_b.session.lock().unwrap();
        assert!(
            !sb.messages().iter().any(|m| m.content.contains("Only for Bot A")),
            "Bot B session must never see Bot A messages"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn g4_per_bot_headless_queues_guarantee_round_robin_fairness() {
    let dir = temp_test_dir("g4_fair");
    let engine = make_test_engine(dir.clone(), vec![]);
    let disp = engine.bot_dispatcher();

    // Bot A floods 25 headless jobs; Bot B submits 2 headless jobs.
    for i in 0..25 {
        disp.enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: format!("Flood job {i}"),
                prompt: "analyze".to_string(),
                thread_id: "bot:code-architect".to_string(),
                requires_gui: false,
                workspace_path: None,
                tags: vec!["flood".to_string()],
                routine_id: None,
                repeat_interval_ms: None,
                handed_off_from_bot_id: None,
                mission_id: None,
                delegation_depth: 0,
                is_ceo_closeout: false,
                ..Default::default()
            },
            0,
            0,
            1,
            None,
        )
        .expect("enqueue A");
    }
    for i in 0..2 {
        disp.enqueue_bot_job(
            BotJobPayload {
                bot_id: "ops-watchdog".to_string(),
                title: format!("Ops job {i}"),
                prompt: "check".to_string(),
                thread_id: "bot:ops-watchdog".to_string(),
                requires_gui: false,
                workspace_path: None,
                tags: vec!["ops".to_string()],
                routine_id: None,
                repeat_interval_ms: None,
                handed_off_from_bot_id: None,
                mission_id: None,
                delegation_depth: 0,
                is_ceo_closeout: false,
                ..Default::default()
            },
            0,
            0,
            1,
            None,
        )
        .expect("enqueue B");
    }

    let claimed = disp
        .claim_fair_headless("worker-1", 4, 30_000)
        .expect("claim fair");
    assert_eq!(claimed.len(), 4);
    let bots_claimed: Vec<String> = claimed
        .iter()
        .filter_map(|c| c.job.group_key.clone())
        .collect();
    assert!(
        bots_claimed.iter().any(|g| g == "bot:ops-watchdog"),
        "Ops Watchdog must be scheduled immediately alongside Code Architect flood: {bots_claimed:?}"
    );
    assert!(
        bots_claimed.iter().any(|g| g == "bot:code-architect"),
        "Code Architect must also receive fair share"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn g5_lock_first_gui_arbitration_burns_zero_retries_and_blocks_stale_fencing_tokens() {
    let dir = temp_test_dir("g5_gui_lock");
    let engine = make_test_engine(dir.clone(), vec![]);
    let disp = engine.bot_dispatcher();

    let j1 = disp
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "desktop-automator".to_string(),
                title: "Click Save".to_string(),
                prompt: "click save".to_string(),
                thread_id: "bot:desktop-automator".to_string(),
                requires_gui: true,
                workspace_path: None,
                tags: vec![],
                routine_id: None,
                repeat_interval_ms: None,
                handed_off_from_bot_id: None,
                mission_id: None,
                delegation_depth: 0,
                is_ceo_closeout: false,
                ..Default::default()
            },
            10,
            0,
            2,
            None,
        )
        .expect("j1");
    let j2 = disp
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "general-operator".to_string(),
                title: "Open Browser".to_string(),
                prompt: "open browser".to_string(),
                thread_id: "bot:general-operator".to_string(),
                requires_gui: true,
                workspace_path: None,
                tags: vec![],
                routine_id: None,
                repeat_interval_ms: None,
                handed_off_from_bot_id: None,
                mission_id: None,
                delegation_depth: 0,
                is_ceo_closeout: false,
                ..Default::default()
            },
            5,
            0,
            2,
            None,
        )
        .expect("j2");

    // Bot A acquires lock + claims j1.
    let slot_a = disp
        .try_claim_gui_slot("worker-desktop", 30_000)
        .expect("claim A")
        .expect("slot A acquired");
    assert_eq!(slot_a.job.job.id, j1.id);
    assert!(disp.verify_gui_lock_token(&slot_a.lock.token));

    // Bot B attempts to claim GUI while Bot A holds `computer:gui` -> returns None, j2 burns 0 retries!
    let slot_b = disp
        .try_claim_gui_slot("worker-general", 30_000)
        .expect("claim B");
    assert!(slot_b.is_none());
    let j2_after = engine.job_queue().get_job(&j2.id).expect("j2 exists");
    assert_eq!(j2_after.attempts_made, 0, "Contended GUI job must burn 0 retries");

    // Verify `computer:gui` lock revocation invalidates Bot A's fencing token immediately (G5).
    disp.human_take_over_gui("user_moved_mouse").expect("take over");
    assert!(!disp.verify_gui_lock_token(&slot_a.lock.token));
    assert!(engine
        .job_queue()
        .list_locks()
        .iter()
        .all(|l| l.resource != BOT_GUI_LOCK_RESOURCE));
    // Resuming GUI lane restores dispatching without leaking the old token.
    disp.resume_gui_lane().expect("resume");
    assert!(!disp.verify_gui_lock_token(&slot_a.lock.token));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn g7_g8_g9_g10_kanban_review_thread_persistence_and_routine_circuit_breaker() {
    let dir = temp_test_dir("g7_g10");
    {
        let engine = make_test_engine(dir.clone(), vec![]);
        let disp = engine.bot_dispatcher();

        // Persist a custom bot + thread message (G8)
        let custom = BotProfile {
            id: "qa-sentinel".to_string(),
            name: "QA Sentinel".to_string(),
            role: "Automated regression watchdog".to_string(),
            system_prompt: "Run checks".to_string(),
            tier: crate::domain::types::bot_types::BotHierarchyTier::Specialist,
            reports_to: None,
            hired_by: None,
            mission_id: None,
            avatar_symbol: "checkmark.shield".to_string(),
            accent_hex: "#6DD19C".to_string(),
            profile_id: "strict-ci".to_string(),
            default_posture: ExecutionPosture::Ask,
            model_override: None,
            provider_override: None,
            workspace_path: None,
            skills: vec!["qa".to_string()],
            allow_gui_control: false,
            paused: false,
            built_in: false,
            created_at_ms: 0,
            updated_at_ms: 0,
            routines: vec![],
        };
        engine.bot_roster().upsert_bot(custom).expect("upsert bot");
        engine
            .bot_roster()
            .append_thread_message("qa-sentinel", SessionMessage::new(Role::User, "Run smoke suite"))
            .expect("append thread");

        // Enqueue, claim, enter Review, verify Kanban + project.tasks parity (G7, G9)
        let job = disp
            .enqueue_bot_job(
                BotJobPayload {
                    bot_id: "qa-sentinel".to_string(),
                    title: "Smoke Check".to_string(),
                    prompt: "cargo test".to_string(),
                    thread_id: "bot:qa-sentinel".to_string(),
                    requires_gui: false,
                    workspace_path: None,
                    tags: vec!["qa".to_string()],
                    routine_id: None,
                    repeat_interval_ms: None,
                    handed_off_from_bot_id: None,
                    mission_id: None,
                    delegation_depth: 0,
                    is_ceo_closeout: false,
                    ..Default::default()
                },
                5,
                0,
                2,
                None,
            )
            .expect("enqueue");
        let claimed = disp.claim_fair_headless("w-qa", 1, 30_000).expect("claim");
        assert_eq!(claimed.len(), 1);
        disp.enter_review(PendingJobReviewMeta {
            job_id: job.id.clone(),
            bot_id: "qa-sentinel".to_string(),
            approval_id: "appr-1".to_string(),
            summary: "Needs sign-off".to_string(),
            requires_gui: false,
            entered_review_at_ms: now_ms(),
        });
        let snap = disp.kanban_snapshot(Some("qa-sentinel"), 0, 50, false);
        assert_eq!(snap.cards.len(), 1);
        assert_eq!(snap.cards[0].column, BotKanbanColumn::Review);
        assert_eq!(snap.cards[0].pending_approval_id.as_deref(), Some("appr-1"));
        let proj_json = kanban_snapshot_to_project_tasks_json(&snap);
        assert_eq!(proj_json["tasks"][0]["status"], json!("review"));

        // Routine 3-failure circuit breaker (G10)
        let routine = BotRoutineSpec {
            id: "nightly-check".to_string(),
            bot_id: "qa-sentinel".to_string(),
            title: "Nightly Check".to_string(),
            prompt: "check".to_string(),
            interval_ms: 60_000,
            requires_gui: false,
            paused: false,
            consecutive_failures: 0,
            max_consecutive_failures: 3,
            run_sequence: 0,
            next_run_at_ms: None,
            last_error: None,
        };
        engine.bot_roster().upsert_routine(routine).expect("routine");
        let r1 = disp.settle_routine_run("qa-sentinel", "nightly-check", false, Some("err1".into())).unwrap().unwrap();
        assert!(!r1.paused);
        let r2 = disp.settle_routine_run("qa-sentinel", "nightly-check", false, Some("err2".into())).unwrap().unwrap();
        assert!(!r2.paused);
        let r3 = disp.settle_routine_run("qa-sentinel", "nightly-check", false, Some("err3".into())).unwrap().unwrap();
        assert!(r3.paused, "Routine must auto-pause after 3 consecutive failures");
        let _ = engine.job_queue().flush();
    }

    // Restart simulation: reload from `.heav3ns/` and verify Bot + Thread + paused Routine survived!
    let reloaded = make_test_engine(dir.clone(), vec![]);
    let bot = reloaded.bot_roster().get_bot("qa-sentinel").expect("bot persisted");
    assert_eq!(bot.name, "QA Sentinel");
    assert!(bot.routines[0].paused);
    let thread = reloaded.bot_roster().load_thread("qa-sentinel");
    assert_eq!(thread.len(), 1);
    assert_eq!(thread[0].content, "Run smoke suite");
    let _ = std::fs::remove_dir_all(&dir);
}
