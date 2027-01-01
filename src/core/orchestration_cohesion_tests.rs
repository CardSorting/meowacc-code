// [LAYER: CORE]
//! Empirical tests for Multi-Agent Orchestration Cohesion (`G145`–`G152`):
//! Kanban lineage & urgency sorting, Completed->InProgress requeue, Blackboard category-scoped
//! deduplication & blocker resolution, live peer-lock awareness, unified orchestration snapshot,
//! and self-healing reconciliation (ghost Review cards, frozen-bot jobs, orphaned file locks).

use crate::core::engine::AgentEngine;
use crate::core::orchestration_cohesion::{
    build_orchestration_snapshot, format_peer_awareness_hint, reconcile_orchestration_state,
};
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::bot_kanban_types::{BotKanbanColumn, PendingJobReviewMeta};
use crate::domain::types::bot_types::BotJobPayload;
use crate::domain::types::queue_types::QueueJobState;
use crate::domain::types::runtime::AgentConfig;
use crate::plumbing::hash_and_math::now_ms;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static COHESION_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_ws(tag: &str) -> PathBuf {
    let n = COHESION_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_cohesion_{tag}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

fn build_engine(ws: &std::path::Path) -> AgentEngine {
    crate::ensure_core_runtime();
    let provider = core_runtime()
        .create_scripted_provider(vec![ScriptedStepSpec::Text("ok".to_string())])
        .as_llm_provider();
    AgentEngine::new(ws.to_path_buf(), AgentConfig::default(), provider)
}

#[test]
fn g145_to_g150_kanban_lineage_blackboard_resolution_and_self_healing_reconciler() {
    let ws = temp_ws("full");
    let engine = build_engine(&ws);

    // 1. G147: Category-scoped Blackboard deduplication + blocker resolution + compaction anchor hygiene.
    let arch = engine
        .blackboard()
        .post_contract(
            "project-manager",
            "architecture",
            "Auth Contract",
            "Use PKCE S256",
            vec!["src/plumbing/oauth_pkce.rs".to_string()],
        )
        .expect("post architecture");
    let blk = engine
        .blackboard()
        .post_contract(
            "code-architect",
            "blocker",
            "Auth Contract",
            "Missing redirect port",
            vec!["src/infrastructure/codex_oauth.rs".to_string()],
        )
        .expect("post blocker with same title in different category");
    let bb = engine.blackboard().snapshot();
    assert_eq!(bb.contracts.len(), 2, "blocker must not clobber architecture contract");
    assert!(bb.contracts.iter().any(|c| c.id == arch.id));
    assert!(bb.contracts.iter().any(|c| c.id == blk.id && !c.resolved));

    let anchor_before = engine
        .blackboard()
        .format_compaction_anchor(1024)
        .expect("anchor before");
    assert!(anchor_before.contains("[OPEN BLOCKER] Auth Contract"));

    let resolved = engine
        .blackboard()
        .resolve_contract(&blk.id, "code-architect", "Port 1455 bound cleanly")
        .expect("resolve blocker");
    assert!(resolved.resolved);
    let anchor_after = engine
        .blackboard()
        .format_compaction_anchor(1024)
        .expect("anchor after");
    assert!(!anchor_after.contains("[OPEN BLOCKER]"));
    assert!(anchor_after.contains("Auth Contract: Use PKCE S256"));

    // 2. G145 & G146: Kanban card lineage, reply->summary fallback, urgency sort, Completed->InProgress requeue.
    let done_job = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "Done Job".to_string(),
                prompt: "Finish A".to_string(),
                mission_id: Some("m-1".to_string()),
                phase_id: Some("phase-2".to_string()),
                milestone_id: Some("M2.1".to_string()),
                handed_off_from_bot_id: Some("project-manager".to_string()),
                owned_files: vec!["src/core/a.rs".to_string()],
                ..BotJobPayload::default()
            },
            1,
            0,
            2,
            None,
        )
        .unwrap();
    let claimed_done = engine
        .bot_dispatcher()
        .claim_fair_headless("w1", 1, 30_000)
        .unwrap();
    engine
        .job_queue()
        .complete_claim(
            &claimed_done[0].job.id,
            &claimed_done[0].token,
            Some(json!({ "reply": "Delivered module A cleanly" })),
        )
        .unwrap();

    let active_job = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "ops-watchdog".to_string(),
                title: "Active Job".to_string(),
                prompt: "Run B".to_string(),
                ..BotJobPayload::default()
            },
            5,
            0,
            2,
            None,
        )
        .unwrap();
    let claimed_active = engine
        .bot_dispatcher()
        .claim_fair_headless("w2", 1, 30_000)
        .unwrap();
    assert_eq!(claimed_active[0].job.id, active_job.id);

    let snap = engine.bot_dispatcher().kanban_snapshot(None, 0, 50, false);
    assert_eq!(
        snap.cards[0].id, active_job.id,
        "InProgress card must sort ahead of Done card"
    );
    let done_card = snap.cards.iter().find(|c| c.id == done_job.id).unwrap();
    assert_eq!(done_card.summary.as_deref(), Some("Delivered module A cleanly"));
    assert_eq!(done_card.mission_id.as_deref(), Some("m-1"));
    assert_eq!(done_card.phase_id.as_deref(), Some("phase-2"));
    assert_eq!(done_card.handed_off_from_bot_id.as_deref(), Some("project-manager"));
    assert_eq!(done_card.owned_files, vec!["src/core/a.rs".to_string()]);

    // G146: Moving Completed card to InProgress retries it into Waiting instead of no-op!
    assert!(engine
        .bot_dispatcher()
        .move_kanban_card(&done_job.id, BotKanbanColumn::InProgress)
        .unwrap());
    assert_eq!(
        engine.job_queue().get_job(&done_job.id).unwrap().state,
        QueueJobState::Waiting
    );

    // 3. G148–G150: Ghost review card + orphaned file lock + frozen bot job -> detected & self-healed!
    engine.bot_dispatcher().enter_review(PendingJobReviewMeta {
        job_id: "ghost-job-id".to_string(),
        bot_id: "code-architect".to_string(),
        approval_id: "ap-ghost".to_string(),
        summary: "Stale review".to_string(),
        requires_gui: false,
        entered_review_at_ms: now_ms(),
    });
    engine
        .job_queue()
        .acquire_lock("file:src/core/orphan.rs", "bot:code-architect", 60_000)
        .unwrap();

    // Live peer-awareness hint sees sibling bot's claimed file lock!
    let hint = format_peer_awareness_hint(&engine, "ops-watchdog")
        .expect("sibling bot must see peer lock hint");
    assert!(hint.contains("file:src/core/orphan.rs"));

    // Freeze ops-watchdog via TITAN-FIREWALL while it has an active job!
    let _ = engine
        .tools
        .titan_firewall
        .inspect_shell_command("ops-watchdog", "psql -c 'DROP DATABASE prod;'");

    let before_orch = build_orchestration_snapshot(&engine, false);
    assert_eq!(before_orch["healthy"], false);
    let issues = before_orch["cohesionIssues"].as_array().unwrap();
    assert!(issues
        .iter()
        .any(|i| i.as_str().unwrap_or("").contains("ORPHANED_FILE_LOCK")));
    assert!(issues
        .iter()
        .any(|i| i.as_str().unwrap_or("").contains("FROZEN_BOT_HAS_ACTIVE_JOB")));

    let rec = reconcile_orchestration_state(&engine);
    assert!(rec.changed);
    assert_eq!(rec.stale_reviews_pruned, 1);
    assert_eq!(rec.orphaned_locks_released, 1);
    assert_eq!(rec.frozen_jobs_moved_to_review, 1);

    let after_snap = engine.bot_dispatcher().kanban_snapshot(None, 0, 50, false);
    assert!(after_snap.locks.is_empty(), "orphaned file lock reclaimed");
    let ops_card = after_snap
        .cards
        .iter()
        .find(|c| c.id == active_job.id)
        .unwrap();
    assert_eq!(ops_card.column, BotKanbanColumn::Review);
    assert!(ops_card
        .summary
        .as_deref()
        .unwrap_or("")
        .contains("frozen by TITAN-FIREWALL"));

    let _ = fs::remove_dir_all(&ws);
}

/// Empirical proof for Pass 20 (`G153`–`G159`):
/// - Shared cross-bot coherent ToolExecutionCache + SingleFlightCoalescer (zero stale reads, zero storms)
/// - Action-aware MEOW DAG classification for `bot_coordinate` (`claim_files` -> `write_file` -> `post_contract`
///   strictly serialized; duplicate read-only `read_blackboard` coalesced intra-batch)
/// - Automatic semantic job coalescing preventing double/triple queued work (`jobsCoalescedSaved == 2`)
/// - Cross-bot MEOW Job-DAG wavefront gating on `depends_on_job_ids` AND disjoint `owned_files`
/// - Batched Blackboard mutation coalescing & 2s rapid-edit deduplication + live coalescing telemetry.
#[tokio::test]
async fn g153_to_g159_shared_cache_meow_dag_job_coalescing_and_blackboard_batching() {
    use crate::domain::types::meow_schedule::ExecutionEffect;
    use crate::domain::types::runtime::ExecutionAuthorityLevel;
    use crate::domain::types::tool_schedule::ScheduledToolCall;
    use std::collections::BTreeSet;

    let ws = temp_ws("zenith_p20");
    fs::create_dir_all(ws.join("src")).unwrap();
    fs::write(ws.join("src/shared.rs"), "// v1\n").unwrap();
    let parent = build_engine(&ws);

    // 1. G153: Shared cross-bot coherent read cache + cross-bot write invalidation!
    let bot_a = parent.bot_roster().get_bot("code-architect").unwrap();
    let bot_b = parent.bot_roster().get_bot("ops-watchdog").unwrap();
    let eng_a = parent.fork_for_bot(&bot_a, ws.clone());
    let eng_b = parent.fork_for_bot(&bot_b, ws.clone());

    let view_call = ScheduledToolCall {
        id: "v1".to_string(),
        name: "view_file".to_string(),
        args: json!({ "path": "src/shared.rs" }),
    };
    let rec_a = eng_a
        .tools
        .execute_single(&view_call, &ws, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(rec_a.success);
    let hits_before = parent.tools.cache.lock().unwrap().hits;
    // Bot B reads exact same file -> hits Bot A's shared cache with ZERO redundant disk I/O!
    let rec_b = eng_b
        .tools
        .execute_single(&view_call, &ws, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(rec_b.success);
    assert_eq!(
        parent.tools.cache.lock().unwrap().hits,
        hits_before + 1,
        "Bot B must hit shared cross-bot ToolExecutionCache populated by Bot A"
    );
    // Bot A mutates src/shared.rs -> invalidates shared cache immediately so Bot B sees v2 (never stale v1)!
    let write_call = ScheduledToolCall {
        id: "w1".to_string(),
        name: "write_file".to_string(),
        args: json!({ "path": "src/shared.rs", "content": "// v2_fresh\n" }),
    };
    let w_rec = eng_a
        .tools
        .execute_single(&write_call, &ws, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(w_rec.success);
    let rec_b2 = eng_b
        .tools
        .execute_single(&view_call, &ws, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(
        rec_b2.output.to_string().contains("v2_fresh"),
        "Cross-bot cache invalidation failed; Bot B saw stale content: {:?}",
        rec_b2.output
    );

    // 2. G158: Action-aware MEOW DAG classification for `bot_coordinate`!
    let mk_coord = |id: &str, v: serde_json::Value| ScheduledToolCall {
        id: id.to_string(),
        name: "bot_coordinate".to_string(),
        args: v,
    };
    let calls = vec![
        mk_coord("c0", json!({ "action": "read_blackboard" })),
        mk_coord("c1", json!({ "action": "read_blackboard" })),
        mk_coord("c2", json!({ "action": "claim_files", "files": ["src/shared.rs"] })),
        ScheduledToolCall {
            id: "c3".to_string(),
            name: "write_file".to_string(),
            args: json!({ "path": "src/shared.rs", "content": "// v3\n" }),
        },
        mk_coord("c4", json!({ "action": "post_contract", "title": "T", "summary": "S" })),
    ];
    let plan = eng_a.tools.build_meow_plan(&calls, &ws);
    assert_eq!(plan.nodes[0].effect, ExecutionEffect::ReadOnly);
    assert_eq!(plan.nodes[1].effect, ExecutionEffect::ReadOnly);
    assert!(
        plan.nodes[0].coalesce_key.is_some()
            && plan.nodes[0].coalesce_key == plan.nodes[1].coalesce_key,
        "Duplicate read-only bot_coordinate(read_blackboard) must share identical coalesce_key"
    );
    assert_eq!(plan.nodes[2].effect, ExecutionEffect::TargetedMutation);
    assert!(
        plan.nodes[3].dependencies.contains(&2),
        "write_file(src/shared.rs) must depend on claim_files(src/shared.rs)"
    );
    assert_eq!(plan.nodes[4].effect, ExecutionEffect::GlobalBarrier);
    assert!(
        plan.nodes[4].dependencies.contains(&3),
        "post_contract GlobalBarrier must wait for prior write_file"
    );

    // 3. G154: Automatic semantic job coalescing prevents double/triple work!
    let mk_payload = |bot: &str, prompt: &str, files: Vec<&str>, deps: Vec<String>| BotJobPayload {
        bot_id: bot.to_string(),
        title: prompt.to_string(),
        prompt: prompt.to_string(),
        owned_files: files.into_iter().map(String::from).collect(),
        depends_on_job_ids: deps,
        ..BotJobPayload::default()
    };
    let j1 = parent
        .bot_dispatcher()
        .enqueue_bot_job(
            mk_payload("code-architect", "Refactor  auth   module", vec!["src/a.rs"], vec![]),
            5,
            0,
            2,
            None,
        )
        .unwrap();
    let j1_dup1 = parent
        .bot_dispatcher()
        .enqueue_bot_job(
            mk_payload("code-architect", "Refactor auth module", vec!["src/a.rs"], vec![]),
            5,
            0,
            2,
            None,
        )
        .unwrap();
    let j1_dup2 = parent
        .bot_dispatcher()
        .enqueue_bot_job(
            mk_payload("code-architect", "Refactor auth module", vec!["src/a.rs"], vec![]),
            5,
            0,
            2,
            None,
        )
        .unwrap();
    assert_eq!(j1.id, j1_dup1.id, "2nd identical submission must coalesce");
    assert_eq!(j1.id, j1_dup2.id, "3rd identical submission must coalesce");

    // 4. G155 & G156: Cross-Bot MEOW Job-DAG Wavefront (file conflict + upstream dependency)!
    // Bot B has overlapping file `src/a.rs` -> must be DEFERRED while Bot A holds `src/a.rs`!
    let _j_conflict = parent
        .bot_dispatcher()
        .enqueue_bot_job(
            mk_payload("ops-watchdog", "Edit overlapping a.rs", vec!["src/a.rs"], vec![]),
            5,
            0,
            2,
            None,
        )
        .unwrap();
    // Bot C depends on j1 -> must be DEFERRED until j1 completes!
    let j_downstream = parent
        .bot_dispatcher()
        .enqueue_bot_job(
            mk_payload("arbiter", "Verify a.rs", vec!["src/verify.rs"], vec![j1.id.clone()]),
            10,
            0,
            2,
            None,
        )
        .unwrap();
    // Bot D has disjoint file `src/b.rs` & no deps -> MUST BE CLAIMED IN PARALLEL in the same wavefront!
    let j_disjoint = parent
        .bot_dispatcher()
        .enqueue_bot_job(
            mk_payload("looping-engineer", "Audit disjoint b.rs", vec!["src/b.rs"], vec![]),
            5,
            0,
            2,
            None,
        )
        .unwrap();

    let wave1 = parent
        .bot_dispatcher()
        .claim_fair_headless_dag_aware("w-dag", 4, 30_000, &BTreeSet::new())
        .unwrap();
    let claimed_ids: Vec<&str> = wave1.iter().map(|c| c.job.id.as_str()).collect();
    assert!(claimed_ids.contains(&j_disjoint.id.as_str()), "Disjoint job must run in parallel: {claimed_ids:?}");
    assert!(!claimed_ids.contains(&j_downstream.id.as_str()), "Downstream DAG job must wait for upstream j1");
    assert!(
        claimed_ids.len() == 2,
        "Only 2 non-conflicting jobs (one of src/a.rs + disjoint src/b.rs) may run simultaneously: {claimed_ids:?}"
    );

    // Complete wave1 jobs -> now downstream job `j_downstream` becomes DAG-ready and is claimed!
    for c in wave1 {
        parent
            .job_queue()
            .complete_claim(&c.job.id, &c.token, Some(json!({ "summary": "done" })))
            .unwrap();
    }
    // If conflict job won src/a.rs first, drain j1 too so j_downstream's dependency is Completed.
    if parent.job_queue().get_job(&j1.id).unwrap().state != QueueJobState::Completed {
        let extra = parent
            .bot_dispatcher()
            .claim_fair_headless_dag_aware("w-dag", 4, 30_000, &BTreeSet::new())
            .unwrap();
        for c in extra {
            parent
                .job_queue()
                .complete_claim(&c.job.id, &c.token, Some(json!({ "summary": "done" })))
                .unwrap();
        }
    }
    let wave_next = parent
        .bot_dispatcher()
        .claim_fair_headless_dag_aware("w-dag", 4, 30_000, &BTreeSet::new())
        .unwrap();
    assert!(
        wave_next.iter().any(|c| c.job.id == j_downstream.id),
        "Downstream job must unlock immediately after upstream completes"
    );

    // 5. G157 & G159: Batched Blackboard coalescing + 2s rapid dedup + live coalescing telemetry!
    let ep_before = parent.blackboard().current_epoch();
    let batch_count = parent
        .blackboard()
        .record_mutations_batch(
            "code-architect",
            &[
                ("src/x.rs".to_string(), "apply_unified_diff".to_string(), "edit x".to_string()),
                ("src/y.rs".to_string(), "apply_unified_diff".to_string(), "edit y".to_string()),
                ("src/x.rs".to_string(), "apply_unified_diff".to_string(), "dup x".to_string()),
            ],
        )
        .unwrap();
    assert_eq!(batch_count, 2);
    assert_eq!(
        parent.blackboard().current_epoch(),
        ep_before + 1,
        "Multi-file batch must coalesce into a single Blackboard epoch bump & fsync"
    );

    let orch = build_orchestration_snapshot(&parent, false);
    assert_eq!(orch["coalescing"]["jobsCoalescedSaved"], 2);
    assert!(orch["coalescing"]["dagDependencyDeferrals"].as_u64().unwrap_or(0) >= 1);
    assert!(orch["coalescing"]["dagConflictDeferrals"].as_u64().unwrap_or(0) >= 1);
    assert!(orch["coalescing"]["blackboardMutationsCoalesced"].as_u64().unwrap_or(0) >= 2);
    assert!(orch["coalescing"]["sharedCacheHits"].as_u64().unwrap_or(0) >= 1);

    let _ = fs::remove_dir_all(&ws);
}
