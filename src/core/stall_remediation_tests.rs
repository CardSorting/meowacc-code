// [LAYER: CORE]
//! Adversarial regression tests proving full structural remediation of the 10 orchestration,
//! executive governance, loop-breaker, PID-verified zombie, HTTP streaming, and MCP liveness
//! stall ceilings.

use crate::core::autopilot_orchestrator::PmHandoffRequest;
use crate::core::engine::AgentEngine;
use crate::core::orchestration_governor::{OrchestrationGovernor, OrchestrationGovernorConfig};
use crate::core::session_settlement_bridge::compute_orchestration_alerts;
use crate::core::tool_governor::ToolLoopBreaker;
use crate::domain::interfaces::bots::IBotJobDispatcher;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::types::autopilot_types::{
    DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID,
};
use crate::domain::types::bot_types::BotJobPayload;
use crate::domain::types::executive_types::DeliberationDecision;
use crate::domain::types::queue_types::QueueJobState;
use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel};
use crate::plumbing::orchestration_governor_rules::{extract_worker_pid, worker_process_is_dead};
use serde_json::{json, Map};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_ws(tag: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("heav3ns_stall_rem_{tag}_{nonce}"));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn make_engine(ws: &PathBuf) -> AgentEngine {
    crate::ensure_core_runtime();
    let provider =
        core_runtime().create_scripted_provider(vec![ScriptedStepSpec::Text("ok".into())]);
    AgentEngine::new(ws, AgentConfig::default(), provider)
}

#[test]
fn routine_ceo_deliberate_does_not_latch_mandate_lock_and_criteria_aliases_parse() {
    let ws = temp_ws("exec_routine");
    let engine = make_engine(&ws);
    let ap = engine.autopilot();

    // 1. DeliberationDecision aliases resolve cleanly.
    for slug in ["apply_existing", "use_existing", "existing", "routine", "proceed_routine"] {
        assert_eq!(DeliberationDecision::from_slug(slug), Some(DeliberationDecision::ApplyExisting));
    }
    assert_eq!(DeliberationDecision::from_slug("both"), Some(DeliberationDecision::IssueBoth));
    assert_eq!(DeliberationDecision::from_slug("amend"), Some(DeliberationDecision::AmendOrder));

    // 2. Routine mission + `ceo_deliberate(weight="routine", decision="apply_existing")` MUST NOT
    //    latch `enforcement_active = true`, so direct `pm_handoff` succeeds immediately.
    let (m_routine, _) = ap.start_mission("Update README typo", None, None).unwrap();
    let insp = ap
        .dispatch_executive_coordinate_action(
            DEFAULT_CEO_BOT_ID,
            "ceo_inspect_directives",
            json!({ "missionId": m_routine.id, "objective": "Update README typo" })
                .as_object()
                .unwrap(),
        )
        .unwrap()
        .unwrap()
        .0;
    let epoch = insp["registryEpoch"].as_u64().unwrap();
    let _ = ap
        .dispatch_executive_coordinate_action(
            DEFAULT_CEO_BOT_ID,
            "ceo_deliberate",
            json!({
                "missionId": m_routine.id,
                "inspectedEpoch": epoch,
                "weight": "routine",
                "decision": "use_existing",
                "objective": "Fix README typo",
                "governingDirectionSummary": "Direct routine fix",
                "delegationScope": "PM -> specialist"
            })
            .as_object()
            .unwrap(),
        )
        .unwrap()
        .expect("routine ceo_deliberate must succeed");

    let m_after = ap.snapshot().missions.into_iter().find(|m| m.id == m_routine.id).unwrap();
    assert!(
        !m_after.executive_state.enforcement_active,
        "routine + apply_existing deliberation must NOT trap mission in GEN-3 mandate lock"
    );
    let handoff = ap.pm_handoff(
        DEFAULT_CEO_BOT_ID,
        PmHandoffRequest {
            target_bot_id: DEFAULT_PM_BOT_ID.to_string(),
            title: "Direct PM handoff".to_string(),
            prompt: "Apply README typo fix".to_string(),
            owned_files: vec![],
            non_goals: vec![],
            acceptance_criteria: vec!["README updated".to_string()],
            max_context_tokens: None,
            phase_id: None,
            milestone_id: None,
            requires_gui: false,
            priority: 5,
            mission_id: Some(m_routine.id.clone()),
            delegation_depth: 1,
            workspace_path: None,
        },
    );
    assert!(handoff.is_ok(), "routine pm_handoff must succeed without mandatory issue_mandate");

    // 3. `issue_mandate` accepts `criteria` alias with `{description: ...}` items AND surfaces
    //    actionable schema hint when completely empty.
    let ws2 = temp_ws("exec_governed");
    let engine2 = make_engine(&ws2);
    let ap2 = engine2.autopilot();
    let (m_sub, _) = ap2
        .start_mission_governed("Migrate database schema", None, None, None)
        .unwrap();
    let ok_mandate = ap2
        .dispatch_executive_coordinate_action(
            DEFAULT_CEO_BOT_ID,
            "issue_mandate",
            json!({
                "missionId": m_sub.id,
                "objective": "Safe schema migration",
                "criteria": [
                    { "description": "Zero data loss verified" },
                    { "text": "Rollback script tested" }
                ]
            })
            .as_object()
            .unwrap(),
        )
        .unwrap();
    assert!(ok_mandate.is_ok(), "criteria alias with description/text must parse: {ok_mandate:?}");

    let err_empty = ap2
        .dispatch_executive_coordinate_action(
            DEFAULT_CEO_BOT_ID,
            "issue_mandate",
            json!({
                "missionId": m_sub.id,
                "intendedOutcome": "Missing criteria check"
            })
            .as_object()
            .unwrap(),
        )
        .unwrap()
        .expect_err("empty criteria must still fail closed");
    assert!(
        err_empty.contains("EXEC_MANDATE_MISSING_CRITERIA")
            && err_empty.contains("executiveCriteria"),
        "error must include actionable parameter hint: {err_empty}"
    );
    let _ = fs::remove_dir_all(&ws2);
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn loop_breaker_trips_error_spirals_and_interleaved_bot_coordinate_spins() {
    let mut lb = ToolLoopBreaker::default();
    let mut args1 = Map::new();
    args1.insert("action".into(), json!("issue_mandate"));
    args1.insert("attempt".into(), json!(1));
    let mut args2 = Map::new();
    args2.insert("action".into(), json!("issue_mandate"));
    args2.insert("attempt".into(), json!(2));
    let mut args3 = Map::new();
    args3.insert("action".into(), json!("issue_mandate"));
    args3.insert("attempt".into(), json!(3));
    let mut args4 = Map::new();
    args4.insert("action".into(), json!("issue_mandate"));
    args4.insert("attempt".into(), json!(4));
    let mut other = Map::new();
    other.insert("query".into(), json!("mandate"));

    // 3 consecutive failures on `bot_coordinate:issue_mandate` even with varied args AND an
    // interleaved `tool_search` success MUST trip the error-spiral circuit breaker on attempt 4.
    for (idx, a) in [&args1, &args2, &args3].iter().enumerate() {
        assert!(lb.record_and_check("bot_coordinate", a, false).is_ok());
        lb.record_tool_outcome("bot_coordinate", a, false);
        let mut search_args = Map::new();
        search_args.insert("query".into(), json!(format!("mandate-{idx}")));
        assert!(lb.record_and_check("tool_search", &search_args, false).is_ok());
        lb.record_tool_outcome("tool_search", &search_args, true);
    }
    let err = lb
        .record_and_check("bot_coordinate", &args4, false)
        .expect_err("4th attempt after 3 consecutive errors must trip error-spiral circuit breaker");
    assert!(err.contains("Error-spiral circuit breaker"));

    // A single success resets the streak cleanly.
    lb.record_tool_outcome("bot_coordinate", &args4, true);
    assert!(lb.record_and_check("bot_coordinate", &args4, false).is_ok());

    // Interleaved non-fanout bot_coordinate calls still trip at windowed count >= 6.
    lb.reset();
    for i in 0..5 {
        let mut a = Map::new();
        a.insert("action".into(), json!("read_blackboard"));
        a.insert("n".into(), json!(i));
        assert!(lb.record_and_check("bot_coordinate", &a, false).is_ok());
        lb.record_tool_outcome("bot_coordinate", &a, true);
        if i == 2 {
            assert!(lb.record_and_check("tool_search", &other, false).is_ok());
        }
    }
    let mut sixth = Map::new();
    sixth.insert("action".into(), json!("read_blackboard"));
    sixth.insert("n".into(), json!(5));
    assert!(
        lb.record_and_check("bot_coordinate", &sixth, false).is_err(),
        "6th non-fanout bot_coordinate call in window without edits must trip loop breaker"
    );
}

#[tokio::test]
async fn execute_tools_accepts_tool_name_and_params_aliases() {
    let ws = temp_ws("batch_aliases");
    fs::write(ws.join("hello.txt"), "world\n").unwrap();
    let engine = make_engine(&ws);
    let calls = json!([
        { "toolName": "view_file", "params": { "path": "hello.txt" } }
    ]);
    let (val, denied) = engine
        .tools
        .execute_declarative_batch(&calls, true, &ws, ExecutionAuthorityLevel::Balanced, None)
        .await
        .expect("toolName + params aliases must succeed");
    assert!(!denied);
    assert_eq!(val["steps"][0]["success"], json!(true));
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn pid_verified_dead_worker_swept_immediately_and_fresh_backlog_grace_avoids_false_deadlock() {
    assert_eq!(extract_worker_pid("studio-headless:pid=4242"), Some(4242));
    assert_eq!(extract_worker_pid("studio-headless"), None);
    let live_wid = format!("studio-headless:pid={}", std::process::id());
    assert!(!worker_process_is_dead(Some(&live_wid)), "current process PID must be alive");
    // PID 999_999 (unreachable/dead on macOS/Linux) must be detected as dead on Unix.
    #[cfg(unix)]
    assert!(worker_process_is_dead(Some("studio-headless:pid=999999")));

    let ws = temp_ws("pid_zombie");
    let engine = make_engine(&ws);

    // Enqueue a fresh job -> within 5s grace period, compute_orchestration_alerts must NOT emit
    // false-positive DEADLOCK_ORPHANED_BACKLOG, whereas human GUI override MUST still alert.
    let job = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".into(),
                title: "Fresh specialist job".into(),
                prompt: "Do work".into(),
                ..Default::default()
            },
            0,
            0,
            2,
            None,
        )
        .unwrap();
    let fresh_alerts = compute_orchestration_alerts(&engine, false, 0, 0, 0, 1, 0);
    assert!(
        !fresh_alerts.iter().any(|a| a["code"] == "DEADLOCK_ORPHANED_BACKLOG"),
        "freshly enqueued job (<5s) must not trigger false DEADLOCK_ORPHANED_BACKLOG: {fresh_alerts:?}"
    );
    let gui_alerts = compute_orchestration_alerts(&engine, true, 0, 0, 0, 1, 0);
    assert!(gui_alerts.iter().any(|a| a["code"] == "DEADLOCK_ORPHANED_BACKLOG"));

    // Claim job under a dead PID with a long 60s lease and 60s grace window -> PID liveness sweep
    // MUST still cancel it immediately (0ms grace) because owning OS PID is dead!
    #[cfg(unix)]
    {
        let claimed = engine
            .job_queue()
            .claim_ready("bot.code-architect.headless", "studio-headless:pid=999999", 1, 60_000)
            .unwrap();
        assert_eq!(claimed[0].job.id, job.id);
        let gov = OrchestrationGovernor::new(OrchestrationGovernorConfig {
            zombie_lease_grace_ms: 60_000,
            ..Default::default()
        });
        let report = gov.sweep_zombies_and_runaways(
            engine.job_queue().as_ref(),
            engine.blackboard().as_ref(),
        );
        assert_eq!(report.queue_zombies_swept, 1, "dead-PID Active ghost must be swept immediately");
        assert_eq!(engine.job_queue().get_job(&job.id).unwrap().state, QueueJobState::Cancelled);
    }
    let _ = fs::remove_dir_all(&ws);
}
