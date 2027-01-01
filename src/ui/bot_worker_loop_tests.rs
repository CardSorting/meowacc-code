// [LAYER: UI]
//! Autonomous multi-bot worker loop and end-to-end MAJO self-driving triangulation tests (`G12`, `G39`).

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::memory::MemoryStore;
use crate::domain::types::bot_kanban_types::BotKanbanColumn;
use crate::domain::types::bot_types::BotJobPayload;
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::runtime::{AgentConfig, CancellationToken};
use crate::ui::bot_worker_loop::{spawn_bot_worker_loop, BotWorkerContext};
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "heav3ns_worker_loop_{tag}_{}_{}",
        std::process::id(),
        crate::plumbing::hash_and_math::now_ms()
    ));
    let _ = std::fs::create_dir_all(&p);
    p
}

#[tokio::test]
async fn g12_autonomous_worker_drains_parallel_headless_and_serial_gui_jobs() {
    crate::ensure_core_runtime();
    let ws = temp_dir("g12");
    let rt = core_runtime();
    let steps = vec![
        ScriptedStepSpec::Text("Headless coding task 1 done".to_string()),
        ScriptedStepSpec::Text("Headless coding task 2 done".to_string()),
        ScriptedStepSpec::Text("Shared Mac GUI automation done".to_string()),
    ];
    let provider = rt.create_scripted_provider(steps).as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    let engine = Arc::new(AgentEngine::with_shared_substrate(
        ws.clone(),
        AgentConfig::default(),
        provider,
        memory,
        tools,
    ));
    let bot_pool = Arc::new(BotRuntimePool::new(Arc::clone(&engine)));
    let wake = Arc::new(Notify::new());
    let shutdown = CancellationToken::new();

    let ctx = BotWorkerContext {
        engine: Arc::clone(&engine),
        bot_pool,
        overlay_state: Arc::new(Mutex::new(OverlaySessionState::default())),
        stdout_lock: None,
        event_seq: Arc::new(AtomicI64::new(0)),
        ws_id: "ws-test".to_string(),
        sess_id: "sess-test".to_string(),
        wake: Arc::clone(&wake),
    };
    let handle = spawn_bot_worker_loop(ctx, shutdown.clone());

    for (bot_id, title, requires_gui) in [
        ("code-architect", "Refactor module A", false),
        ("ops-watchdog", "Audit docs drift", false),
        ("desktop-automator", "Capture app screenshot", true),
    ] {
        let payload = BotJobPayload {
            bot_id: bot_id.to_string(),
            title: title.to_string(),
            prompt: format!("Execute: {title}"),
            thread_id: format!("bot:{bot_id}"),
            requires_gui,
            workspace_path: Some(ws.to_string_lossy().into_owned()),
            tags: vec!["zenith-g12".to_string()],
            routine_id: None,
            repeat_interval_ms: None,
            handed_off_from_bot_id: None,
            mission_id: None,
            delegation_depth: 0,
            is_ceo_closeout: false,
            ..Default::default()
        };
        engine
            .bot_dispatcher()
            .enqueue_bot_job(payload, 5, 0, 1, None)
            .expect("enqueue job");
    }
    wake.notify_one();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let snap = engine.bot_dispatcher().kanban_snapshot(None, 0, 50, false);
        let done_count = snap
            .cards
            .iter()
            .filter(|c| c.column == BotKanbanColumn::Done)
            .count();
        if done_count == 3 {
            // G145: Verify completed Kanban cards populate summary cleanly from bot reply!
            assert!(
                snap.cards.iter().all(|c| c.summary.as_deref().is_some_and(|s| !s.is_empty())),
                "Every completed Kanban card must expose a non-empty summary: {snap:?}"
            );
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Timed out waiting for autonomous worker loop to finish 3 jobs; snap={snap:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    shutdown.cancel();
    let _ = handle.await;

    assert!(
        engine.job_queue().list_locks().is_empty(),
        "All GUI and resource locks must be released after jobs finish"
    );
    assert!(
        !engine
            .bot_roster()
            .load_thread(&crate::plumbing::tenant_stream_seal::segregated_job_thread_key("code-architect"))
            .is_empty()
    );
    assert!(
        !engine
            .bot_roster()
            .load_thread(&crate::plumbing::tenant_stream_seal::segregated_job_thread_key("desktop-automator"))
            .is_empty()
    );
    assert!(
        engine.bot_roster().load_thread("code-architect").is_empty(),
        "Background job transcripts must stay segregated from interactive human chat threads"
    );
    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn g39_full_self_driving_majo_pm_hire_specialist_to_ceo_closeout() {
    crate::ensure_core_runtime();
    let ws = temp_dir("g39_majo_e2e");
    let rt = core_runtime();
    let steps = vec![
        ScriptedStepSpec::ToolCall {
            call_id: "c1".to_string(),
            name: "bot_coordinate".to_string(),
            args: json!({
                "action": "pm_handoff",
                "targetBotId": "project-manager",
                "title": "Plan & staff telemetry module",
                "prompt": "Hire a telemetry specialist and delegate implementation."
            }),
            content: None,
        },
        ScriptedStepSpec::Text("MAJO delegated strategy to Project Manager.".to_string()),
        ScriptedStepSpec::ToolCall {
            call_id: "c2".to_string(),
            name: "bot_coordinate".to_string(),
            args: json!({
                "action": "hire_bot",
                "name": "Telemetry Specialist",
                "role": "Rust telemetry and observability engineer",
                "skills": ["rust", "telemetry"]
            }),
            content: None,
        },
        ScriptedStepSpec::ToolCall {
            call_id: "c3".to_string(),
            name: "bot_coordinate".to_string(),
            args: json!({
                "action": "pm_handoff",
                "targetBotId": "telemetry-specialist",
                "title": "Implement telemetry collector",
                "prompt": "Build and verify telemetry metrics.",
                "files": ["src/core/telemetry.rs"],
                "acceptanceCriteria": ["Telemetry collector compiles and passes tests"]
            }),
            content: None,
        },
        ScriptedStepSpec::Text("PM hired Telemetry Specialist and delegated work.".to_string()),
        ScriptedStepSpec::Text("Telemetry Specialist completed and verified metrics.".to_string()),
        ScriptedStepSpec::ToolCall {
            call_id: "c4a".to_string(),
            name: "bot_coordinate".to_string(),
            args: json!({ "action": "arbiter_run_preflight" }),
            content: None,
        },
        ScriptedStepSpec::ToolCall {
            call_id: "c4b".to_string(),
            name: "use_skill".to_string(),
            args: json!({ "name": "pressure-cooker" }),
            content: None,
        },
        ScriptedStepSpec::ToolCall {
            call_id: "c4c".to_string(),
            name: "use_skill".to_string(),
            args: json!({ "name": "dogfood-qa" }),
            content: None,
        },
        ScriptedStepSpec::ToolCall {
            call_id: "c4d".to_string(),
            name: "bot_coordinate".to_string(),
            args: json!({
                "action": "arbiter_signoff", "slot": "closing_verification", "verdict": "approved",
                "verificationLevel": 4, "meowJoyClean": true, "dogfoodQaPassed": true,
                "pressureCookerApplied": true, "ceoPmAligned": true,
                "coverageStatement": "Native preflight, pressure-cooker, and dogfood-qa verified",
                "evidenceItems": [{"claim": "Checks passed", "classification": "verified", "source": "preflight"}]
            }),
            content: None,
        },
        ScriptedStepSpec::Text("Arbiter certified Closing Gate (L4).".to_string()),
        ScriptedStepSpec::Text("MAJO Executive Summary: Telemetry delivered with 0 blockers.".to_string()),
    ];
    let _ = std::fs::create_dir_all(ws.join(".agents/skills/pressure-cooker"));
    let _ = std::fs::write(
        ws.join(".agents/skills/pressure-cooker/SKILL.md"),
        "---\nname: pressure-cooker\ndescription: Audit\n---\n# PC\n",
    );
    let _ = std::fs::create_dir_all(ws.join(".agents/skills/dogfood-qa"));
    let _ = std::fs::write(
        ws.join(".agents/skills/dogfood-qa/SKILL.md"),
        "---\nname: dogfood-qa\ndescription: QA\n---\n# QA\n",
    );
    let provider = rt.create_scripted_provider(steps).as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    let engine = Arc::new(AgentEngine::with_shared_substrate(
        ws.clone(),
        AgentConfig::default(),
        provider,
        memory,
        tools,
    ));
    let bot_pool = Arc::new(BotRuntimePool::new(Arc::clone(&engine)));
    let wake = Arc::new(Notify::new());
    let shutdown = CancellationToken::new();
    let ctx = BotWorkerContext {
        engine: Arc::clone(&engine),
        bot_pool,
        overlay_state: Arc::new(Mutex::new(OverlaySessionState::default())),
        stdout_lock: None,
        event_seq: Arc::new(AtomicI64::new(0)),
        ws_id: "ws-majo".to_string(),
        sess_id: "sess-majo".to_string(),
        wake: Arc::clone(&wake),
    };
    let handle = spawn_bot_worker_loop(ctx, shutdown.clone());
    let (mission, _) = engine
        .autopilot()
        .start_mission("Build telemetry module end-to-end", None, Some(4))
        .expect("start MAJO mission");
    let _ = engine.autopilot().record_arbiter_signoff(
        "arbiter",
        crate::core::autopilot_arbiter::ArbiterSignoffRequest {
            mission_id: Some(mission.id.clone()),
            slot: crate::domain::types::arbiter_types::ArbiterPhaseSlot::OpeningScaffolding,
            verdict: crate::domain::types::arbiter_types::ArbiterVerdict::Approved,
            verification_level: 3,
            coverage_statement: "Opening verified".to_string(),
            coverage_gaps: vec![],
            evidence: vec![crate::domain::types::arbiter_types::ArbiterEvidenceItem {
                claim: "Zones valid".to_string(),
                classification: crate::domain::types::arbiter_types::EvidenceClassification::Verified,
                source: "meow-joy".to_string(),
            }],
            meow_joy_clean: true,
            dogfood_qa_passed: false,
            pressure_cooker_applied: false,
            ceo_pm_aligned: true,
            findings_remediated: 0,
            notes: None,
            current_workspace_epoch: 0,
        },
    );
    wake.notify_one();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let snap = engine.autopilot().snapshot();
        if let Some(m) = snap.missions.iter().find(|m| m.id == mission.id) {
            if m.status == crate::domain::types::autopilot_types::AutopilotMissionStatus::Completed {
                assert!(m.hired_bot_ids.contains(&"telemetry-specialist".to_string()));
                assert_eq!(
                    m.arbiter_state.closing_status,
                    crate::domain::types::arbiter_types::ArbiterVerdict::Approved
                );
                assert!(m.executive_summary.as_deref().unwrap_or("").contains("MAJO Executive Summary"));
                break;
            }
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Timed out waiting for MAJO E2E completion; snap={snap:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    shutdown.cancel();
    let _ = handle.await;
    assert!(engine.job_queue().list_locks().is_empty());
    let _ = std::fs::remove_dir_all(&ws);
}
