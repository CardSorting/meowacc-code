// [LAYER: CORE]
//! Live Scripted-LLM End-to-End Turn Test driving the full GEN-3 Executive Command Chain:
//!   `ceo-parent` (inspect -> deliberate -> issue EO -> issue mandate -> handoff to PM)
//!   -> `project-manager` (submit faithful Operational Plan)
//!   -> `ceo-parent` (approve Operational Plan)
//!   -> `project-manager` (dispatch scoped Task Order to `code-architect` with lineage)
//!   -> `code-architect` (execute within delegated scope & return evidence)
//!   -> `ceo-parent` (submit evidence-backed `ExecutiveAssessment(Close)` & settle mission)
//! Verifies real `AgentEngine::tick()` tool dispatch, `BotRuntimePool` identity isolation,
//! lineage propagation, hash-chain health, and honest closeout end-to-end.

use crate::core::autopilot_orchestrator::{MissionJobSettlement, MissionSettlementEffect};
use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::memory::MemoryStore;
use crate::domain::types::autopilot_types::{
    AutopilotMissionStatus, DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID,
};
use crate::domain::types::executive_mandate_types::{ExecutiveDisposition, OperationalPlanStatus};
use crate::domain::types::executive_types::{DirectiveStatus, DirectiveWeight};
use crate::domain::types::runtime::{AgentConfig, EngineTickInput};
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_e2e_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("heav3ns_exec_e2e_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[tokio::test]
async fn live_scripted_llm_command_chain_ceo_pm_specialist_closeout() {
    crate::ensure_core_runtime();
    let ws = temp_e2e_dir("chain");
    let rt = core_runtime();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    let base_prov = rt.create_scripted_provider(vec![]).as_llm_provider();
    let root_engine = Arc::new(AgentEngine::with_shared_substrate(
        ws.clone(),
        AgentConfig::default(),
        base_prov,
        Arc::clone(&memory),
        Arc::clone(&tools),
    ));
    let ap = root_engine.autopilot();
    let exec = ap.executive_governance().expect("exec attached");

    let (mission, _) = ap
        .start_mission_governed(
            "Foundational telemetry governance delivery",
            Some(ws.to_string_lossy().to_string()),
            Some(4),
            Some(DirectiveWeight::Foundational),
        )
        .expect("start governed mission");

    let pool = BotRuntimePool::new(Arc::clone(&root_engine));
    let ceo_profile = root_engine.bot_roster().get_bot(DEFAULT_CEO_BOT_ID).unwrap();
    let pm_profile = root_engine.bot_roster().get_bot(DEFAULT_PM_BOT_ID).unwrap();
    let spec_profile = root_engine.bot_roster().get_bot("code-architect").unwrap();

    // ── Turn 1: CEO inspects directives -> deliberates -> issues EO -> issues Mandate ──
    let ceo_prov = rt
        .create_scripted_provider(vec![
            ScriptedStepSpec::ToolCall {
                call_id: "ceo-1".into(),
                name: "bot_coordinate".into(),
                args: json!({
                    "action": "ceo_inspect_directives",
                    "missionId": mission.id,
                    "objective": mission.objective,
                    "affectedZones": ["CORE"]
                }),
                content: None,
            },
            ScriptedStepSpec::ToolCall {
                call_id: "ceo-2".into(),
                name: "bot_coordinate".into(),
                args: json!({
                    "action": "ceo_deliberate",
                    "missionId": mission.id,
                    "inspectedEpoch": 0,
                    "weight": "foundational",
                    "decision": "issue_order",
                    "intendedOutcome": "Ship verified telemetry governance",
                    "governingDirectionSummary": "No standing EO covers telemetry governance",
                    "existingDirectivesSufficient": false,
                    "newDirectionNeeded": true,
                    "delegationScope": "PM builds operational plan and dispatches code-architect"
                }),
                content: None,
            },
            ScriptedStepSpec::ToolCall {
                call_id: "ceo-3".into(),
                name: "bot_coordinate".into(),
                args: json!({
                    "action": "issue_executive_order",
                    "missionId": mission.id,
                    "orderId": "EO-E2E-1",
                    "inspectedEpoch": 1,
                    "weight": "foundational",
                    "title": "Telemetry Governance Order",
                    "missionAndOutcome": "Ship verified telemetry governance",
                    "strategicObjectives": ["Emit bounded telemetry counters"],
                    "executivePriority": "p0",
                    "constraints": ["Zero I/O in domain"],
                    "prohibitions": ["Never skip verification"],
                    "scopeDomains": ["telemetry"],
                    "executiveCriteria": [{
                        "id": "AC-1",
                        "statement": "Bounded telemetry verified by unit test",
                        "mandatory": true
                    }]
                }),
                content: None,
            },
            ScriptedStepSpec::ToolCall {
                call_id: "ceo-4".into(),
                name: "bot_coordinate".into(),
                args: json!({
                    "action": "issue_mandate",
                    "missionId": mission.id,
                    "orderId": "EO-E2E-1",
                    "weight": "foundational",
                    "intendedOutcome": "Ship verified telemetry governance",
                    "executivePriority": "p0"
                }),
                content: None,
            },
            ScriptedStepSpec::Text("EO-E2E-1 and Mandate issued to PM.".into()),
        ])
        .as_llm_provider();
    let ceo_eng = pool.engine_for_bot(&ceo_profile);
    *ceo_eng.provider.lock().unwrap() = ceo_prov;
    let ceo_out = ceo_eng
        .tick(EngineTickInput::new(
            "Execute CEO executive deliberation and issue mandate.",
        ))
        .await;
    assert!(ceo_out.response.contains("Mandate issued"));
    for tr in &ceo_out.tool_results {
        assert!(tr.success, "CEO tool call '{}' failed: {:?} | out={}", tr.name, tr.error, tr.output);
    }

    let snap_after_ceo = exec.snapshot();
    let mandate = snap_after_ceo
        .mandates
        .iter()
        .find(|m| m.mission_id == mission.id && m.active)
        .expect("active mandate created by CEO LLM turn");

    // ── Turn 2: PM translates Mandate into Operational Plan ──
    let pm_prov = rt
        .create_scripted_provider(vec![
            ScriptedStepSpec::ToolCall {
                call_id: "pm-1".into(),
                name: "bot_coordinate".into(),
                args: json!({
                    "action": "pm_submit_operational_plan",
                    "missionId": mission.id,
                    "mandateId": mandate.id,
                    "mandateDigest": mandate.mandate_digest,
                    "restatedObjective": "Ship verified telemetry governance",
                    "preservedCriteriaIds": ["AC-1"],
                    "preservedConstraintIds": mandate.constraint_ids,
                    "workstreams": ["Implement bounded counter", "Verify with unit test"]
                }),
                content: None,
            },
            ScriptedStepSpec::Text("Operational Plan submitted for CEO review.".into()),
        ])
        .as_llm_provider();
    let pm_eng = pool.engine_for_bot(&pm_profile);
    *pm_eng.provider.lock().unwrap() = pm_prov;
    let _ = pm_eng
        .tick(EngineTickInput::new(
            "Translate mandate into an Operational Plan.",
        ))
        .await;

    let plan = exec
        .snapshot()
        .operational_plans
        .into_iter()
        .find(|p| p.mission_id == mission.id)
        .expect("operational plan submitted by PM LLM turn");
    assert_eq!(plan.status, OperationalPlanStatus::PendingExecutiveReview);

    // ── Turn 3: CEO approves PM Operational Plan ──
    let ceo_approve_prov = rt
        .create_scripted_provider(vec![
            ScriptedStepSpec::ToolCall {
                call_id: "ceo-5".into(),
                name: "bot_coordinate".into(),
                args: json!({
                    "action": "ceo_review_operational_plan",
                    "planId": plan.id,
                    "approve": true,
                    "feedback": "Faithful interpretation approved."
                }),
                content: None,
            },
            ScriptedStepSpec::Text("Operational Plan approved.".into()),
        ])
        .as_llm_provider();
    let ceo_eng2 = pool.engine_for_bot(&ceo_profile);
    *ceo_eng2.provider.lock().unwrap() = ceo_approve_prov;
    let _ = ceo_eng2
        .tick(EngineTickInput::new(
            "Review and approve PM Operational Plan.",
        ))
        .await;

    // ── Turn 4: PM dispatches scoped Task Order to code-architect ──
    let pm_dispatch_prov = rt
        .create_scripted_provider(vec![
            ScriptedStepSpec::ToolCall {
                call_id: "pm-2".into(),
                name: "bot_coordinate".into(),
                args: json!({
                    "action": "pm_handoff",
                    "targetBotId": "code-architect",
                    "missionId": mission.id,
                    "title": "Implement bounded telemetry",
                    "prompt": "Implement and verify within scope",
                    "files": ["src/core/telemetry_e2e_demo.rs"],
                    "acceptanceCriteria": ["AC-1 verified"]
                }),
                content: None,
            },
            ScriptedStepSpec::Text("Specialist Task Order dispatched.".into()),
        ])
        .as_llm_provider();
    let pm_eng2 = pool.engine_for_bot(&pm_profile);
    *pm_eng2.provider.lock().unwrap() = pm_dispatch_prov;
    let _ = pm_eng2
        .tick(EngineTickInput::new(
            "Dispatch scoped task to code-architect.",
        ))
        .await;

    let ledger = ap.ledger_snapshot(Some(&mission.id));
    let spec_entry = ledger
        .entries
        .iter()
        .find(|e| e.target_bot_id == "code-architect")
        .expect("specialist handoff recorded");
    let lin = spec_entry
        .executive_lineage
        .as_ref()
        .expect("lineage stamped on ledger entry");
    assert_eq!(lin.mandate_id.as_deref(), Some(mandate.id.as_str()));
    assert_eq!(lin.executive_order_id.as_deref(), Some("EO-E2E-1"));
    assert_eq!(lin.operational_plan_id.as_deref(), Some(plan.id.as_str()));

    // ── Turn 5: Specialist executes scoped work and reports evidence ──
    let spec_prov = rt
        .create_scripted_provider(vec![
            ScriptedStepSpec::ToolCall {
                call_id: "spec-1".into(),
                name: "bot_coordinate".into(),
                args: json!({
                    "action": "post_contract",
                    "category": "docs",
                    "title": "E2E Telemetry Evidence",
                    "summary": "AC-1 verified via cargo:telemetry_e2e_pass",
                    "files": ["src/core/telemetry_e2e_demo.rs"]
                }),
                content: None,
            },
            ScriptedStepSpec::Text("Completed within delegated scope with evidence.".into()),
        ])
        .as_llm_provider();
    let spec_eng = pool.engine_for_bot(&spec_profile);
    *spec_eng.provider.lock().unwrap() = spec_prov;
    let spec_out = spec_eng
        .tick(EngineTickInput::new("Execute assigned scoped task."))
        .await;
    assert!(spec_out.response.contains("delegated scope"));

    // ── Turn 6: CEO performs evidence-backed Executive Assessment & closes mission ──
    let ceo_close_prov = rt
        .create_scripted_provider(vec![
            ScriptedStepSpec::ToolCall {
                call_id: "ceo-6".into(),
                name: "bot_coordinate".into(),
                args: json!({
                    "action": "submit_executive_assessment",
                    "missionId": mission.id,
                    "mandateId": mandate.id,
                    "mandateDigest": mandate.mandate_digest,
                    "disposition": "close",
                    "summary": "All mandatory mandate criteria satisfied with recorded evidence.",
                    "criterionEvaluations": [{
                        "criterionId": "AC-1",
                        "met": true,
                        "evidenceRef": "blackboard:E2E_Telemetry_Evidence",
                        "verificationNote": "Verified by code-architect execution report"
                    }]
                }),
                content: None,
            },
            ScriptedStepSpec::Text("Executive Assessment recorded: Close.".into()),
        ])
        .as_llm_provider();
    let ceo_eng3 = pool.engine_for_bot(&ceo_profile);
    *ceo_eng3.provider.lock().unwrap() = ceo_close_prov;
    let _ = ceo_eng3
        .tick(EngineTickInput::new(
            "Evaluate delivered outcomes against original mandate and close.",
        ))
        .await;

    // Settle closeout job -> mission MUST transition to Completed!
    let settled = ap.on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: "e2e-closeout-job",
        bot_id: DEFAULT_CEO_BOT_ID,
        is_ceo_closeout: true,
        is_arbiter_gate: false,
        arbiter_slot: None,
        succeeded: true,
        err: None,
        reply: "Executive Assessment Close recorded.",
    });
    assert!(matches!(settled, MissionSettlementEffect::MissionCompleted(_)));

    let final_m = ap
        .snapshot()
        .missions
        .into_iter()
        .find(|m| m.id == mission.id)
        .unwrap();
    assert_eq!(final_m.status, AutopilotMissionStatus::Completed);
    assert_eq!(
        final_m.executive_state.latest_disposition,
        Some(ExecutiveDisposition::Close)
    );
    assert_eq!(
        exec.snapshot()
            .orders
            .iter()
            .find(|o| o.id == "EO-E2E-1")
            .unwrap()
            .status,
        DirectiveStatus::Closed
    );
    let audit = exec.verify_ledger_integrity();
    assert_eq!(audit["healthy"], json!(true), "final audit: {audit}");

    let _ = fs::remove_dir_all(&ws);
}
