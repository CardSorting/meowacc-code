// [LAYER: UI]
//! Empirical acceptance tests for the Sovereign Orchestration Governor, Zombie Sweeper,
//! Runaway Terminator, Anti-Tribunal Law, and Strict Stream Isolation (`G160`–`G166`).

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::orchestration_governor::{HandoffAdmissionRequest, OrchestrationGovernorConfig};
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::memory::MemoryStore;
use crate::domain::types::bot_types::{BotJobPayload, BOT_GUI_LOCK_RESOURCE};
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::queue_types::QueueJobState;
use crate::domain::types::runtime::{AgentConfig, CancellationToken};
use crate::plumbing::orchestration_governor_rules::MAX_KANBAN_BRIEF_CHARS;
use serde_json::{json, Map};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

static GOV_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_ws(tag: &str) -> PathBuf {
    let n = GOV_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_orch_gov_{tag}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

fn build_engine(ws: &std::path::Path, steps: Vec<ScriptedStepSpec>) -> Arc<AgentEngine> {
    crate::ensure_core_runtime();
    let rt = core_runtime();
    let provider = rt.create_scripted_provider(steps).as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    Arc::new(AgentEngine::with_shared_substrate(
        ws.to_path_buf(),
        AgentConfig::default(),
        provider,
        memory,
        tools,
    ))
}

#[test]
fn g160_to_g165_anti_tribunal_stream_isolation_ping_pong_and_zombie_sweeper() {
    let ws = temp_ws("gov_sweep");
    let engine = build_engine(&ws, vec![ScriptedStepSpec::Text("ok".to_string())]);
    let gov = engine.bot_dispatcher().governor();

    // 1. G161: Anti-Tribunal / AI-Council / No Direct Bot Chat law enforced on handoffs!
    for bad_prompt in [
        "Convene a tribunal and cast your vote on whether to refactor",
        "Let's form an AI council to reach consensus by voting",
        "Please reply directly to bot code-architect and debate with them",
    ] {
        let err = gov
            .admit_kanban_brief_handoff(HandoffAdmissionRequest {
                from_bot: "code-architect",
                target_bot: "ops-watchdog",
                title: "Vote",
                raw_prompt: bad_prompt,
                delegation_depth: 1,
                owned_files: &[],
                depends_on_job_ids: &[],
                current_live_jobs: 0,
            })
            .unwrap_err();
        assert!(
            err.contains("GOVERNOR_TRIBUNAL_CHAT_BLOCKED"),
            "Expected tribunal block for '{bad_prompt}', got: {err}"
        );
    }

    // 2. G161–G162: Self-handoff blocked; valid brief strips raw User:/Assistant: transcript
    //    and enforces MAX_KANBAN_BRIEF_CHARS; reverse B->A ping-pong blocked!
    let self_err = gov
        .admit_kanban_brief_handoff(HandoffAdmissionRequest {
            from_bot: "code-architect",
            target_bot: "code-architect",
            title: "Loop",
            raw_prompt: "Fix file",
            delegation_depth: 1,
            owned_files: &[],
            depends_on_job_ids: &[],
            current_live_jobs: 0,
        })
        .unwrap_err();
    assert!(self_err.contains("GOVERNOR_SELF_HANDOFF_BLOCKED"));

    let giant_poison = format!(
        "User: leaked human chat\nAssistant: leaked bot stream\nImplement bounded cache.\n{}",
        "x".repeat(4_000)
    );
    let brief = gov
        .admit_kanban_brief_handoff(HandoffAdmissionRequest {
            from_bot: "code-architect",
            target_bot: "ops-watchdog",
            title: "Cache audit",
            raw_prompt: &giant_poison,
            delegation_depth: 1,
            owned_files: &["src/core/cache.rs".to_string()],
            depends_on_job_ids: &[],
            current_live_jobs: 0,
        })
        .expect("valid brief admitted");
    assert!(brief.contains("[KANBAN BRIEF · NO DIRECT CHAT]"));
    assert!(!brief.contains("leaked human chat"));
    assert!(!brief.contains("leaked bot stream"));
    assert!(brief.chars().count() <= MAX_KANBAN_BRIEF_CHARS);

    let ping_pong = gov
        .admit_kanban_brief_handoff(HandoffAdmissionRequest {
            from_bot: "ops-watchdog",
            target_bot: "code-architect",
            title: "Bounce back",
            raw_prompt: "Bounce back task",
            delegation_depth: 2,
            owned_files: &[],
            depends_on_job_ids: &[],
            current_live_jobs: 0,
        })
        .unwrap_err();
    assert!(ping_pong.contains("GOVERNOR_PING_PONG_LOOP_BLOCKED"));

    // 3. G162: Delegation depth cap, saturation cap, and per-bot spawn-storm rate cap!
    let depth_err = gov
        .admit_kanban_brief_handoff(HandoffAdmissionRequest {
            from_bot: "project-manager",
            target_bot: "code-architect",
            title: "Deep",
            raw_prompt: "Too deep",
            delegation_depth: 9,
            owned_files: &[],
            depends_on_job_ids: &[],
            current_live_jobs: 0,
        })
        .unwrap_err();
    assert!(depth_err.contains("GOVERNOR_DELEGATION_DEPTH_EXCEEDED"));

    let sat_err = gov
        .admit_kanban_brief_handoff(HandoffAdmissionRequest {
            from_bot: "project-manager",
            target_bot: "code-architect",
            title: "Saturated",
            raw_prompt: "Queue full",
            delegation_depth: 1,
            owned_files: &[],
            depends_on_job_ids: &[],
            current_live_jobs: 24,
        })
        .unwrap_err();
    assert!(sat_err.contains("GOVERNOR_QUEUE_SATURATED"));

    // 4. G163–G165: Zombie Sweeper sweeps Active Queue Zombies, Deadlocked DAG Zombies, & orphaned locks!
    gov.set_config(OrchestrationGovernorConfig {
        zombie_lease_grace_ms: 0,
        ..OrchestrationGovernorConfig::default()
    });

    // 4a. Deadlocked Downstream DAG Zombie: enqueue & fail upstream FIRST so a short-lease
    //     active zombie cannot be prematurely re-claimed by "w-up" under parallel test load!
    let upstream = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "ops-watchdog".to_string(),
                title: "Failing Upstream".to_string(),
                prompt: "Will fail".to_string(),
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap();
    let claimed_up = engine
        .bot_dispatcher()
        .claim_fair_headless("w-up", 1, 30_000)
        .unwrap();
    engine
        .job_queue()
        .fail_claim(&claimed_up[0].job.id, &claimed_up[0].token, "Err", "boom", None)
        .unwrap();

    // 4b. Active Queue Zombie: claimed directly in queue with NO live run registered in Governor.
    let zombie_job = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "Zombie Active Job".to_string(),
                prompt: "Crashed runner".to_string(),
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap();
    let _claimed_zombie = engine
        .bot_dispatcher()
        .claim_fair_headless("dead-worker", 1, 1)
        .unwrap();

    let downstream_dag_zombie = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "arbiter".to_string(),
                title: "Blocked Downstream".to_string(),
                prompt: "Waits on failed upstream".to_string(),
                depends_on_job_ids: vec![upstream.id.clone()],
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap();

    // 4c. Orphaned file & GUI locks with no live runners.
    engine
        .job_queue()
        .acquire_lock("file:src/z.rs", "bot:code-architect", 60_000)
        .unwrap();
    engine
        .job_queue()
        .acquire_lock(BOT_GUI_LOCK_RESOURCE, "studio-gui", 60_000)
        .unwrap();

    std::thread::sleep(Duration::from_millis(5));
    let sweep = gov.sweep_zombies_and_runaways(
        engine.job_queue().as_ref(),
        engine.blackboard().as_ref(),
    );
    assert!(sweep.changed);
    assert_eq!(sweep.queue_zombies_swept, 1, "Active queue zombie must be swept: {sweep:?}");
    assert_eq!(sweep.dag_zombies_cancelled, 1, "Deadlocked DAG zombie must be cancelled: {sweep:?}");
    assert!(sweep.orphaned_locks_reclaimed >= 2, "Orphaned file + GUI locks must be reclaimed: {sweep:?}");
    assert_eq!(
        engine.job_queue().get_job(&zombie_job.id).unwrap().state,
        QueueJobState::Cancelled
    );
    assert_eq!(
        engine.job_queue().get_job(&downstream_dag_zombie.id).unwrap().state,
        QueueJobState::Cancelled
    );
    assert!(engine.job_queue().list_locks().is_empty());

    // 5. Verify native bot_coordinate(governor_status) reflects all telemetry counters!
    let mut args = Map::new();
    args.insert("action".to_string(), json!("governor_status"));
    let (status, _) = engine
        .tools
        .dispatch_bot_coordinate(&args, &ws)
        .expect("governor_status");
    assert_eq!(status["directBotChatForbidden"], true);
    assert_eq!(status["tribunalVotingForbidden"], true);
    assert_eq!(status["tribunalBlocks"], 3);
    assert!(status["pingPongBlocks"].as_u64().unwrap_or(0) >= 2);
    assert_eq!(status["zombiesSwept"], 1);
    assert_eq!(status["dagZombiesCancelled"], 1);

    let _ = fs::remove_dir_all(&ws);
}

/// G166: Live worker loop enforces hard wall-clock runaway termination on a hung bot job,
/// cancels it cleanly, posts a Blackboard blocker, and leaks zero locks or active runs.
#[tokio::test]
async fn g166_worker_loop_terminates_hung_runaway_job_automatically() {
    let ws = temp_ws("runaway_worker");
    let engine = build_engine(&ws, vec![ScriptedStepSpec::WaitForAbort]);
    engine
        .bot_dispatcher()
        .governor()
        .set_config(OrchestrationGovernorConfig {
            max_headless_runtime_ms: 1_000,
            ..OrchestrationGovernorConfig::default()
        });

    let bot_pool = Arc::new(BotRuntimePool::new(Arc::clone(&engine)));
    let wake = Arc::new(Notify::new());
    let shutdown = CancellationToken::new();
    let ctx = crate::ui::bot_worker_loop::BotWorkerContext {
        engine: Arc::clone(&engine),
        bot_pool,
        overlay_state: Arc::new(Mutex::new(OverlaySessionState::default())),
        stdout_lock: None,
        event_seq: Arc::new(AtomicI64::new(0)),
        ws_id: "ws-runaway".to_string(),
        sess_id: "sess-runaway".to_string(),
        wake: Arc::clone(&wake),
    };
    let handle = crate::ui::bot_worker_loop::spawn_bot_worker_loop(ctx, shutdown.clone());

    let hung = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "Hung Runaway Task".to_string(),
                prompt: "Stall indefinitely".to_string(),
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap();
    wake.notify_one();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let st = engine.job_queue().get_job(&hung.id).unwrap().state;
        if st.is_terminal() {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Hung runaway job was NOT terminated by Governor hard wall-clock cap; state={st:?}"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }

    shutdown.cancel();
    let _ = handle.await;

    let gov_snap = engine.bot_dispatcher().governor().snapshot();
    assert_eq!(gov_snap["activeRunsCount"], 0);
    assert!(gov_snap["runawaysTerminated"].as_u64().unwrap_or(0) >= 1);
    assert!(engine
        .blackboard()
        .snapshot()
        .contracts
        .iter()
        .any(|c| c.title.contains("Runaway Headless Job Terminated")));
    assert!(engine.job_queue().list_locks().is_empty());

    let _ = fs::remove_dir_all(&ws);
}

/// Pass 22 (`G167`–`G173`): Deep Integrity Hardening acceptance test covering:
/// 1. N-hop 3-bot cyclic handoff ring (`A -> B -> C -> A`) blocked by BFS graph cycle detector (`G167`).
/// 2. Transitive multi-hop DAG zombie cascade (`A` fails -> BOTH `B` and `C` cancelled in ONE sweep) (`G168`).
/// 3. Universal `enqueue_bot_job` anti-tribunal choke point blocking direct/PM-handoff bypasses (`G170`).
/// 4. Per-bot consecutive runaway circuit breaker trips after 3 runaways, skips bot in DAG scheduler,
///    and clears cleanly on `reset_bot_breaker` (`G172`).
/// 5. Corrupt `blackboard.jsonb` forensically quarantined on open & `verify_integrity()` healthy (`G171`).
/// 6. Ephemeral session reset (`reset_ephemeral_job_session`) isolates unrelated job transcripts (`G169`).
#[test]
fn g167_to_g173_deep_integrity_nhop_cycle_transitive_dag_breaker_and_quarantine() {
    let ws = temp_ws("deep_integrity");

    // 5a. Pre-seed corrupt blackboard.jsonb BEFORE opening engine to verify forensic quarantine (`G171`).
    let bb_dir = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws).join("bots");
    fs::create_dir_all(&bb_dir).expect("mkdir bots");
    let bb_path = bb_dir.join("blackboard.jsonb");
    fs::write(&bb_path, b"NOT_VALID_JSONB_CORRUPT_GARBAGE!!!").expect("write corrupt");

    let engine = build_engine(&ws, vec![ScriptedStepSpec::Text("ok".to_string())]);
    assert!(
        !ws.join(".heav3ns").exists(),
        "internal runtime state must NEVER populate .heav3ns inside the user repo"
    );
    let quarantined: Vec<_> = fs::read_dir(&bb_dir)
        .expect("read_dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains("jsonb.corrupt."))
        .collect();
    assert_eq!(
        quarantined.len(),
        1,
        "Corrupt blackboard.jsonb must be forensically quarantined instead of silently overwritten"
    );
    // Persist a fresh valid contract and verify verify_integrity() reports healthy!
    engine
        .blackboard()
        .post_contract(
            "arbiter",
            "decision",
            "Recovery Contract",
            "Blackboard recovered cleanly",
            Vec::new(),
        )
        .expect("post after quarantine");
    let integrity = engine.blackboard().verify_integrity();
    assert_eq!(integrity["healthy"], true, "Integrity check failed: {integrity}");

    let gov = engine.bot_dispatcher().governor();

    // 1. G167: N-hop 3-bot cyclic handoff ring A -> B -> C -> A must be blocked!
    gov.admit_kanban_brief_handoff(HandoffAdmissionRequest {
        from_bot: "code-architect",
        target_bot: "ops-watchdog",
        title: "Step 1",
        raw_prompt: "Audit build scripts",
        delegation_depth: 1,
        owned_files: &[],
        depends_on_job_ids: &[],
        current_live_jobs: 0,
    })
    .expect("A -> B admitted");
    gov.admit_kanban_brief_handoff(HandoffAdmissionRequest {
        from_bot: "ops-watchdog",
        target_bot: "docs-scribe",
        title: "Step 2",
        raw_prompt: "Update release checklist",
        delegation_depth: 2,
        owned_files: &[],
        depends_on_job_ids: &[],
        current_live_jobs: 0,
    })
    .expect("B -> C admitted");
    let ring_err = gov
        .admit_kanban_brief_handoff(HandoffAdmissionRequest {
            from_bot: "docs-scribe",
            target_bot: "code-architect",
            title: "Step 3 Ring Closure",
            raw_prompt: "Hand back to code-architect",
            delegation_depth: 3,
            owned_files: &[],
            depends_on_job_ids: &[],
            current_live_jobs: 0,
        })
        .unwrap_err();
    assert!(
        ring_err.contains("GOVERNOR_PING_PONG_LOOP_BLOCKED"),
        "3-bot cyclic ring A->B->C->A must be blocked, got: {ring_err}"
    );

    // 3. G170: Universal enqueue_bot_job choke point blocks tribunal / direct-chat prompts
    //    even if submitted directly via RPC or PM handoff without calling bot_coordinate(handoff_job)!
    let choke_err = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "Illegal Direct Vote".to_string(),
                prompt: "Take a majority vote across bots and dm bot ops-watchdog".to_string(),
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap_err();
    assert!(
        choke_err.contains("GOVERNOR_TRIBUNAL_CHAT_BLOCKED"),
        "Universal enqueue_bot_job choke point must block tribunal prompts, got: {choke_err}"
    );

    // 2. G168: Transitive multi-hop DAG zombie cascade: A fails -> B & C BOTH cancelled in ONE sweep!
    let job_a = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "DAG Root A".to_string(),
                prompt: "Root build step".to_string(),
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap();
    let claim_a = engine
        .bot_dispatcher()
        .claim_fair_headless("w-a", 1, 30_000)
        .unwrap();
    engine
        .job_queue()
        .fail_claim(&claim_a[0].job.id, &claim_a[0].token, "Err", "root failed", None)
        .unwrap();
    let job_b = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "ops-watchdog".to_string(),
                title: "DAG Mid B".to_string(),
                prompt: "Depends on A".to_string(),
                depends_on_job_ids: vec![job_a.id.clone()],
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap();
    let job_c = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "arbiter".to_string(),
                title: "DAG Leaf C".to_string(),
                prompt: "Depends on B (transitively dead via A)".to_string(),
                depends_on_job_ids: vec![job_b.id.clone()],
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap();

    let sweep = gov.sweep_zombies_and_runaways(
        engine.job_queue().as_ref(),
        engine.blackboard().as_ref(),
    );
    assert_eq!(
        sweep.dag_zombies_cancelled, 2,
        "Fixed-point transitive DAG sweeper must cancel BOTH B and C in a single pass: {sweep:?}"
    );
    assert_eq!(
        engine.job_queue().get_job(&job_b.id).unwrap().state,
        QueueJobState::Cancelled
    );
    assert_eq!(
        engine.job_queue().get_job(&job_c.id).unwrap().state,
        QueueJobState::Cancelled
    );

    // 4. G172: Per-bot consecutive runaway circuit breaker (3 runaways trips -> scheduler skips -> reset clears!)
    let bb_ref = engine.blackboard();
    assert!(!gov.record_bot_runaway("docs-scribe", bb_ref.as_ref()));
    assert!(!gov.record_bot_runaway("docs-scribe", bb_ref.as_ref()));
    assert!(
        gov.record_bot_runaway("docs-scribe", bb_ref.as_ref()),
        "3rd consecutive runaway must trip breaker"
    );
    assert!(gov.tripped_bots().contains("docs-scribe"));

    let _blocked_job = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "docs-scribe".to_string(),
                title: "Waiting while breaker tripped".to_string(),
                prompt: "Update README".to_string(),
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap();
    let skipped = engine
        .bot_dispatcher()
        .claim_fair_headless_dag_aware("w-breaker", 1, 30_000, &std::collections::BTreeSet::new())
        .unwrap();
    assert!(
        skipped.is_empty(),
        "Tripped circuit-breaker bot must NOT be claimed by headless DAG scheduler"
    );

    assert!(gov.reset_bot_breaker("docs-scribe"));
    assert!(!gov.tripped_bots().contains("docs-scribe"));
    let claimed_after_reset = engine
        .bot_dispatcher()
        .claim_fair_headless_dag_aware("w-breaker", 1, 30_000, &std::collections::BTreeSet::new())
        .unwrap();
    assert_eq!(
        claimed_after_reset.len(),
        1,
        "Bot must be claimable immediately after reset_bot_breaker"
    );

    // 6. G169: Ephemeral job session reset wipes prior job messages while keeping System prompt.
    engine.reset_ephemeral_job_session();
    {
        let sess = engine.session.lock().unwrap();
        assert_eq!(sess.messages().len(), 1);
        assert_eq!(sess.messages()[0].role, crate::domain::types::messages::Role::System);
    }

    let _ = fs::remove_dir_all(&ws);
}
