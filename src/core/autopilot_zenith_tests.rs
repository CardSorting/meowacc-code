// [LAYER: CORE]
//! Deterministic, zero-sleep Zenith Pass 3 verification suite proving Auto-Pilot Guarantees `G20`–`G26`:
//! - `G20`: CEO Parent → PM → Specialist org hierarchy & mission lifecycle
//! - `G21`: Role-scoped hiring authority, idempotent slug reuse, hired-bot cap escalation, delegation depth cap
//! - `G22`: Sovereign `/docs` (`docs.config.json`, `ROADMAP.md`, `CODE_TO_DOC_MAP.md`) onboarding & PM handoffs
//! - `G23`: Escalation-only user gates (silent internal chatter, auto-escalation on auth error, resolve & resume)
//! - `G24`: Crash-restart persistence of missions & escalations in `.heav3ns/bots/autopilot.jsonb`
//! - `G25`: Autonomous CEO executive closeout when all delegated mission jobs settle
//! - `G26`: `autopilot.pause` / `autopilot.abort` / `autopilot.resolveEscalation` remain `ClassACritical`

use crate::core::autopilot_arbiter::ArbiterSignoffRequest;
use crate::core::autopilot_orchestrator::{
    HireBotRequest, MissionJobSettlement, MissionRunGate, MissionSettlementEffect, PmHandoffRequest,
};
use crate::domain::types::arbiter_types::{
    ArbiterEvidenceItem, ArbiterPhaseSlot, ArbiterVerdict, EvidenceClassification,
};
use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::classify_rpc_method;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::memory::MemoryStore;
use crate::domain::types::autopilot_types::{
    AutopilotMissionStatus, EscalationGateKind, EscalationStatus, DEFAULT_CEO_BOT_ID,
    DEFAULT_PM_BOT_ID,
};
use crate::domain::types::bot_types::{BotHierarchyTier, BotProfile};
use crate::domain::types::equilibrium_types::WorkloadClass;
use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel, ExecutionPosture};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn temp_ap_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_autopilot_{tag}_{}_{n}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(dir.join("docs"));
    dir
}

fn seed_sovereign_docs(ws: &Path) {
    let _ = std::fs::write(
        ws.join("docs.config.json"),
        r#"{"requiredDocs":["AGENTS.md","docs/PROJECT_MAP.md","docs/adr/0021-broccoli-queue.md","docs/playbooks/swift-ui.md"]}"#,
    );
    let _ = std::fs::write(
        ws.join("ROADMAP.md"),
        "# Roadmap\n- [x] Pass 2 complete\n- [ ] Ship Self-Driving Auto-Pilot CEO/PM Mode\n- [ ] Add Swift native escalation banner\n",
    );
    let _ = std::fs::write(
        ws.join("docs/CODE_TO_DOC_MAP.md"),
        "| `native/Sources/Heav3nsCode/Home/` | `docs/playbooks/swift-ui.md` |\n| `src/core/autopilot_orchestrator.rs` | `docs/adr/0021-broccoli-queue.md` |\n",
    );
}

fn make_ap_engine(root: PathBuf, steps: Vec<ScriptedStepSpec>) -> Arc<AgentEngine> {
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
async fn g20_g21_g22_ceo_pm_hiring_authority_caps_and_sovereign_docs_grounding() {
    let ws = temp_ap_dir("g20_22");
    seed_sovereign_docs(&ws);
    let engine = make_ap_engine(ws.clone(), vec![]);

    // G20: Default roster includes Parent CEO and Project Manager reporting to CEO
    let ceo = engine.bot_roster().get_bot(DEFAULT_CEO_BOT_ID).expect("ceo-parent");
    let pm = engine.bot_roster().get_bot(DEFAULT_PM_BOT_ID).expect("project-manager");
    let specialist = engine.bot_roster().get_bot("code-architect").expect("code-architect");
    assert_eq!(ceo.tier, BotHierarchyTier::Ceo);
    assert_eq!(pm.tier, BotHierarchyTier::Pm);
    assert_eq!(pm.reports_to.as_deref(), Some(DEFAULT_CEO_BOT_ID));
    assert_eq!(specialist.tier, BotHierarchyTier::Specialist);

    let (mission, initial_job) = engine
        .autopilot()
        .start_mission("Build Swift Auto-Pilot escalation banner", None, Some(1))
        .expect("start mission");
    assert_eq!(mission.status, AutopilotMissionStatus::Running);
    assert!(initial_job.data["prompt"]
        .as_str()
        .unwrap_or("")
        .contains("Ship Self-Driving Auto-Pilot CEO/PM Mode"));

    // G21: Specialist bot MUST be denied hiring authority (fail-closed)
    let spec_fork = engine.fork_for_bot(&specialist, ws.clone());
    let hire_args = json_map(json!({
        "action": "hire_bot",
        "name": "Swift UI Engineer",
        "role": "Native macOS Swift AppKit specialist",
        "skills": ["swift", "appkit"],
        "files": ["native/Sources/Heav3nsCode/Home/HomeBotChatView.swift"],
        "missionId": mission.id
    }));
    let err = spec_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &hire_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect_err("Specialist must not be allowed to hire");
    assert!(err.contains("AUTOPILOT_HIRE_DENIED_ROLE"));

    // G21 + G22: PM hires Swift UI Engineer -> grounded in /docs & includes swift test gate
    let pm_fork = engine.fork_for_bot(&pm, ws.clone());
    let (hired_val, _) = pm_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &hire_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("PM hires specialist");
    assert_eq!(hired_val["ok"], json!(true));
    let hired_id = hired_val["bot"]["id"].as_str().unwrap().to_string();
    let hired_prompt = hired_val["bot"]["systemPrompt"].as_str().unwrap();
    assert!(hired_prompt.contains("docs/playbooks/swift-ui.md"));
    assert!(hired_prompt.contains("cd native && swift test"));

    // G21: Idempotent hiring of the same name reuses existing bot without hitting cap
    let (reused_val, _) = pm_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &hire_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("idempotent re-hire succeeds");
    assert_eq!(reused_val["bot"]["id"].as_str().unwrap(), hired_id);

    // G21: Hiring a SECOND distinct specialist hits max_hired_bots=1 and auto-escalates to user!
    let hire2 = json_map(json!({
        "action": "hire_bot",
        "name": "Security Auditor",
        "role": "Red-team auditor",
        "missionId": mission.id
    }));
    let cap_err = pm_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &hire2,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect_err("Hiring past cap must fail closed");
    assert!(cap_err.contains("AUTOPILOT_HIRE_CAP_REACHED"));
    let snap = engine.autopilot().snapshot();
    assert_eq!(snap.escalations.len(), 1);
    assert_eq!(snap.escalations[0].gate_kind, EscalationGateKind::BudgetOrCapReached);

    // G21: Delegation depth >= 4 MUST fail closed
    let deep_handoff = json_map(json!({
        "action": "pm_handoff",
        "targetBotId": hired_id,
        "title": "Deep recursion",
        "prompt": "Should fail",
        "delegationDepth": 4,
        "missionId": mission.id
    }));
    let depth_err = pm_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &deep_handoff,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect_err("depth >= 4 must be rejected");
    assert!(depth_err.contains("AUTOPILOT_DELEGATION_DEPTH_EXCEEDED"));
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn g23_g24_g25_g26_escalation_gate_persistence_closeout_and_critical_rpc_classification() {
    let ws = temp_ap_dir("g23_26");
    seed_sovereign_docs(&ws);
    let esc_id: String;
    let mission_id: String;
    let initial_job_id: String;

    // 1. Start mission, verify internal chatter suppression, trigger auth escalation, drop engine
    {
        let engine = make_ap_engine(ws.clone(), vec![]);
        let (mission, job) = engine
            .autopilot()
            .start_mission("Ship end-to-end autopilot", None, None)
            .expect("start mission");
        mission_id = mission.id.clone();
        initial_job_id = job.id.clone();

        // G23: Routine internal work stays silent while mission is Running; CEO closeout is never silent
        assert!(engine
            .autopilot()
            .should_suppress_user_notification(Some(&mission_id), false));
        assert!(!engine
            .autopilot()
            .should_suppress_user_notification(Some(&mission_id), true));

        // G23 + G25: Auth failure automatically raises AuthRequired escalation and pauses for user
        let effect = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
            mission_id: &mission_id,
            job_id: &initial_job_id,
            bot_id: DEFAULT_CEO_BOT_ID,
            is_ceo_closeout: false,
            is_arbiter_gate: false,
            arbiter_slot: None,
            succeeded: false,
            err: Some("401 Unauthorized: OAuth token expired"),
            reply: "",
        });
        match effect {
            MissionSettlementEffect::EscalationRaised(e) => {
                assert_eq!(e.gate_kind, EscalationGateKind::AuthRequired);
                esc_id = e.id;
            }
            other => panic!("Expected EscalationRaised, got {other:?}"),
        }
    }

    // 2. G24: Crash-restart reopen reloads mission & open escalation from `.heav3ns/bots/autopilot.jsonb`
    {
        let reopened = make_ap_engine(ws.clone(), vec![]);
        let snap = reopened.autopilot().snapshot();
        assert_eq!(snap.active_mission_id.as_deref(), Some(mission_id.as_str()));
        assert_eq!(snap.missions[0].status, AutopilotMissionStatus::AwaitingUserGate);
        assert_eq!(snap.escalations.len(), 1);
        assert_eq!(snap.escalations[0].status, EscalationStatus::Open);

        // G23: User resolves escalation -> mission returns to Running and enqueues CEO resume job
        let (resolved, resumed_job) = reopened
            .autopilot()
            .resolve_escalation(&esc_id, "Refreshed ChatGPT OAuth session")
            .expect("resolve escalation");
        assert_eq!(resolved.status, EscalationStatus::Resolved);
        let resume_id = resumed_job.expect("resume job queued").id;

        // G25 + G93: Settling last active job auto-enqueues Arbiter Closing Gate BEFORE CEO closeout!
        let arb_eff = reopened.autopilot().on_mission_job_settled(MissionJobSettlement {
            mission_id: &mission_id,
            job_id: &resume_id,
            bot_id: DEFAULT_CEO_BOT_ID,
            is_ceo_closeout: false,
            is_arbiter_gate: false,
            arbiter_slot: None,
            succeeded: true,
            err: None,
            reply: "All tasks done",
        });
        let arb_job_id = match arb_eff {
            MissionSettlementEffect::ArbiterClosingGateQueued(jid) => jid,
            other => panic!("Expected ArbiterClosingGateQueued, got {other:?}"),
        };
        reopened
            .autopilot()
            .record_arbiter_signoff(
                "studio-main",
                ArbiterSignoffRequest {
                    mission_id: Some(mission_id.clone()),
                    slot: ArbiterPhaseSlot::ClosingVerification,
                    verdict: ArbiterVerdict::Approved,
                    verification_level: 4,
                    coverage_statement: "Pressure-cooker, dogfood-qa, and meow-joy verified".to_string(),
                    coverage_gaps: vec![],
                    evidence: vec![ArbiterEvidenceItem {
                        claim: "All checks green".to_string(),
                        classification: EvidenceClassification::Verified,
                        source: "cargo test + meow-joy".to_string(),
                    }],
                    meow_joy_clean: true,
                    dogfood_qa_passed: true,
                    pressure_cooker_applied: true,
                    ceo_pm_aligned: true,
                    findings_remediated: 0,
                    notes: None,
                    current_workspace_epoch: reopened.tools.titan_firewall.workspace_epoch(),
                },
            )
            .expect("arbiter closing signoff");
        let closeout_eff = reopened.autopilot().on_mission_job_settled(MissionJobSettlement {
            mission_id: &mission_id,
            job_id: &arb_job_id,
            bot_id: "arbiter",
            is_ceo_closeout: false,
            is_arbiter_gate: true,
            arbiter_slot: Some("closing_verification"),
            succeeded: true,
            err: None,
            reply: "Arbiter Closing Approved",
        });
        let closeout_job_id = match closeout_eff {
            MissionSettlementEffect::CeoCloseoutQueued(jid) => jid,
            other => panic!("Expected CeoCloseoutQueued, got {other:?}"),
        };

        // G25: Settling the CEO closeout job marks the mission Completed with executive summary
        let done_eff = reopened.autopilot().on_mission_job_settled(MissionJobSettlement {
            mission_id: &mission_id,
            job_id: &closeout_job_id,
            bot_id: DEFAULT_CEO_BOT_ID,
            is_ceo_closeout: true,
            is_arbiter_gate: false,
            arbiter_slot: None,
            succeeded: true,
            err: None,
            reply: "Executive Summary: shipped with 0 failures.",
        });
        match done_eff {
            MissionSettlementEffect::MissionCompleted(m) => {
                assert_eq!(m.status, AutopilotMissionStatus::Completed);
                assert!(m
                    .executive_summary
                    .as_deref()
                    .unwrap_or("")
                    .contains("Executive Summary"));
            }
            other => panic!("Expected MissionCompleted, got {other:?}"),
        }
    }

    // G26: Auto-Pilot user safety controls are ClassACritical (never load-shed)
    for critical in ["autopilot.pause", "autopilot.abort", "autopilot.resolveEscalation"] {
        assert_eq!(classify_rpc_method(critical), WorkloadClass::ClassACritical);
    }
    assert_eq!(classify_rpc_method("autopilot.status"), WorkloadClass::ClassBNonCritical);
    assert_eq!(classify_rpc_method("autopilot.docsBrief"), WorkloadClass::ClassBNonCritical);
    let _ = BotProfile::default_roster(1_000);
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn g28_to_g31_majo_ceo_migration_single_ceo_dedup_escalations_and_pause_abort_gates() {
    let ws = temp_ap_dir("g28_31");
    seed_sovereign_docs(&ws);

    // G28: Legacy workspace with an old "Parent CEO" entry & missing project-manager
    let legacy_bots_dir = ws.join(".heav3ns").join("bots");
    let _ = std::fs::create_dir_all(&legacy_bots_dir);
    let mut legacy_ceo = BotProfile::default_roster(1_000)
        .into_iter()
        .find(|b| b.id == DEFAULT_CEO_BOT_ID)
        .unwrap();
    legacy_ceo.name = "Parent CEO".to_string();
    let legacy_json = serde_json::json!({ "bots": [legacy_ceo] });
    let _ = std::fs::write(
        legacy_bots_dir.join("roster.jsonb"),
        serde_json::to_vec(&legacy_json).unwrap(),
    );

    let engine = make_ap_engine(ws.clone(), vec![]);
    let majo = engine.bot_roster().get_bot(DEFAULT_CEO_BOT_ID).expect("MAJO migrated");
    assert_eq!(majo.name, "MAJO", "Legacy 'Parent CEO' built-in must migrate to 'MAJO'");
    assert!(
        engine.bot_roster().get_bot(DEFAULT_PM_BOT_ID).is_some(),
        "Missing built-in project-manager must be reconciled into existing workspaces"
    );

    // G30: Concurrent second Running mission is rejected fail-closed
    let (mission, initial_job) = engine
        .autopilot()
        .start_mission("MAJO Pass 4 verification", None, Some(4))
        .expect("start first mission");
    let dup_err = engine
        .autopilot()
        .start_mission("Competing CEO mission", None, None)
        .expect_err("Second concurrent Running mission must fail closed");
    assert!(dup_err.contains("AUTOPILOT_MISSION_ALREADY_RUNNING"));

    // G31: Single-CEO invariant rejects hiring another Ceo tier bot
    let ceo_hire_err = engine
        .autopilot()
        .hire_bot(
            DEFAULT_CEO_BOT_ID,
            HireBotRequest {
                name: "Shadow CEO".to_string(),
                role: "Rogue CEO".to_string(),
                tier: BotHierarchyTier::Ceo,
                skills: vec![],
                owned_files: vec![],
                allow_gui_control: false,
                mission_id: Some(mission.id.clone()),
                workspace_path: None,
            },
        )
        .expect_err("Hiring a second CEO must fail closed");
    assert!(ceo_hire_err.contains("AUTOPILOT_SINGLE_CEO_INVARIANT"));

    // G30: Paused target bot is rejected fail-closed on pm_handoff
    let mut paused_spec = engine.bot_roster().get_bot("code-architect").unwrap();
    paused_spec.paused = true;
    engine.bot_roster().upsert_bot(paused_spec).unwrap();
    let paused_err = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: "code-architect".to_string(),
                title: "Should fail".to_string(),
                prompt: "Do work".to_string(),
                owned_files: vec![],
                non_goals: vec![],
                acceptance_criteria: vec!["Verify".to_string()],
                max_context_tokens: None,
                phase_id: None,
                milestone_id: None,
                requires_gui: false,
                priority: 5,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: None,
            },
        )
        .expect_err("Paused target bot must fail closed");
    assert!(paused_err.contains("AUTOPILOT_TARGET_BOT_PAUSED"));

    // G30: Duplicate open escalations deduplicate to a single user gate
    let e1 = engine
        .autopilot()
        .raise_escalation(
            &mission.id,
            "code-architect",
            EscalationGateKind::AuthRequired,
            "OAuth Expired",
            "401 Unauthorized",
            None,
        )
        .unwrap();
    let e2 = engine
        .autopilot()
        .raise_escalation(
            &mission.id,
            "ops-watchdog",
            EscalationGateKind::AuthRequired,
            "OAuth Expired",
            "401 Unauthorized",
            None,
        )
        .unwrap();
    assert_eq!(e1.id, e2.id, "Duplicate open escalations must deduplicate");
    assert_eq!(engine.autopilot().snapshot().escalations.len(), 1);

    // G29: Pause/AwaitingUserGate -> PauseRelease; Abort -> AbortCancel & cancels queue job
    assert_eq!(
        engine.autopilot().check_mission_run_gate(Some(&mission.id)),
        MissionRunGate::PauseRelease
    );
    engine
        .autopilot()
        .set_mission_status(&mission.id, AutopilotMissionStatus::Aborted)
        .unwrap();
    assert_eq!(
        engine.autopilot().check_mission_run_gate(Some(&mission.id)),
        MissionRunGate::AbortCancel
    );
    let rec = engine.job_queue().get_job(&initial_job.id).unwrap();
    assert_eq!(
        rec.state,
        crate::domain::types::queue_types::QueueJobState::Cancelled,
        "Aborting mission must cancel queued/active mission jobs immediately"
    );
    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn g35_g36_g37_zero_spin_pause_parking_server_depth_enforcement_and_gate_isolation() {
    let ws = temp_ap_dir("g35_37");
    seed_sovereign_docs(&ws);
    let engine = make_ap_engine(ws.clone(), vec![]);
    let (mission, initial_job) = engine
        .autopilot()
        .start_mission("Verify zero-spin parking & depth enforcement", None, Some(4))
        .expect("start mission");

    // G36: Server-side delegation depth cannot be spoofed by LLM passing delegationDepth=0
    let pm = engine.bot_roster().get_bot(DEFAULT_PM_BOT_ID).unwrap();
    let pm_fork = engine.fork_for_bot(&pm, ws.clone());
    pm_fork.tools.set_active_delegation_depth(3);
    let spoof_args = json_map(json!({
        "action": "pm_handoff",
        "targetBotId": "code-architect",
        "title": "Spoofed depth 0",
        "prompt": "Try to bypass depth cap",
        "delegationDepth": 0,
        "missionId": mission.id
    }));
    let depth_err = pm_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &spoof_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect_err("Server-side depth 3+1=4 must reject spoofed delegationDepth=0");
    assert!(depth_err.contains("AUTOPILOT_DELEGATION_DEPTH_EXCEEDED"));
    pm_fork.tools.set_active_delegation_depth(0);

    // G35: Durable pause parking + atomic unpark on resume
    let payload: crate::domain::types::bot_types::BotJobPayload =
        serde_json::from_value(initial_job.data.clone()).unwrap();
    engine
        .autopilot()
        .set_mission_status(&mission.id, AutopilotMissionStatus::Paused)
        .unwrap();
    engine
        .autopilot()
        .park_paused_job(&mission.id, &initial_job.id, &payload);
    let _ = engine.job_queue().cancel(&initial_job.id);
    assert_eq!(engine.autopilot().snapshot().missions[0].parked_jobs.len(), 1);

    // Resume unparks the job back into BroccoliJobQueue and clears parked_jobs
    engine
        .autopilot()
        .set_mission_status(&mission.id, AutopilotMissionStatus::Running)
        .unwrap();
    let after_resume = engine.autopilot().snapshot();
    assert!(after_resume.missions[0].parked_jobs.is_empty());
    assert_eq!(after_resume.missions[0].active_job_ids.len(), 1);

    // G37: pm_handoff fails closed when mission is AwaitingUserGate
    engine
        .autopilot()
        .raise_escalation(
            &mission.id,
            DEFAULT_CEO_BOT_ID,
            EscalationGateKind::AuthRequired,
            "Need OAuth",
            "Token expired",
            None,
        )
        .unwrap();
    let gate_err = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: "code-architect".to_string(),
                title: "Blocked handoff".to_string(),
                prompt: "Should fail while awaiting user gate".to_string(),
                owned_files: vec![],
                non_goals: vec![],
                acceptance_criteria: vec!["Verify".to_string()],
                max_context_tokens: None,
                phase_id: None,
                milestone_id: None,
                requires_gui: false,
                priority: 5,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: None,
            },
        )
        .expect_err("pm_handoff must fail closed while AwaitingUserGate");
    assert!(gate_err.contains("AUTOPILOT_MISSION_NOT_RUNNING"));
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn g40_g41_crash_reconciliation_self_handoff_and_upward_ceo_denial() {
    let ws = temp_ap_dir("g40_41");
    seed_sovereign_docs(&ws);
    let mission_id: String;
    let initial_job_id: String;

    {
        let engine = make_ap_engine(ws.clone(), vec![]);
        let (mission, job) = engine
            .autopilot()
            .start_mission("Verify G40 crash reconciliation & G41 anti-loop handoffs", None, Some(4))
            .expect("start mission");
        mission_id = mission.id.clone();
        initial_job_id = job.id.clone();

        // G41: Self-handoff (PM -> PM) fails closed
        let self_err = engine
            .autopilot()
            .pm_handoff(
                DEFAULT_PM_BOT_ID,
                PmHandoffRequest {
                    target_bot_id: DEFAULT_PM_BOT_ID.to_string(),
                    title: "Self loop".to_string(),
                    prompt: "Loop forever".to_string(),
                    owned_files: vec![],
                    non_goals: vec![],
                    acceptance_criteria: vec!["Verify".to_string()],
                    max_context_tokens: None,
                    phase_id: None,
                    milestone_id: None,
                    requires_gui: false,
                    priority: 5,
                    mission_id: Some(mission_id.clone()),
                    delegation_depth: 1,
                    workspace_path: None,
                },
            )
            .expect_err("Self-handoff must fail closed");
        assert!(self_err.contains("AUTOPILOT_SELF_HANDOFF_DENIED"));

        // G41: Upward delegation to MAJO (PM -> ceo-parent) fails closed
        let upward_err = engine
            .autopilot()
            .pm_handoff(
                DEFAULT_PM_BOT_ID,
                PmHandoffRequest {
                    target_bot_id: DEFAULT_CEO_BOT_ID.to_string(),
                    title: "Delegate up to CEO".to_string(),
                    prompt: "Inversion".to_string(),
                    owned_files: vec![],
                    non_goals: vec![],
                    acceptance_criteria: vec!["Verify".to_string()],
                    max_context_tokens: None,
                    phase_id: None,
                    milestone_id: None,
                    requires_gui: false,
                    priority: 5,
                    mission_id: Some(mission_id.clone()),
                    delegation_depth: 1,
                    workspace_path: None,
                },
            )
            .expect_err("Upward delegation to MAJO must fail closed");
        assert!(upward_err.contains("AUTOPILOT_UPWARD_CEO_HANDOFF_DENIED"));

        // G40: Simulate out-of-band cancellation / crash where a mission with ZERO completed work
        // has its sole active job cancelled in BroccoliJobQueue while autopilot.jsonb lists it active.
        let _ = engine.job_queue().cancel(&initial_job_id);
    }

    // Reopening engine runs `reconcile_active_jobs` automatically -> prunes orphaned job and ABORTS
    // the zero-work dead mission cleanly WITHOUT spawning an uninvited Arbiter Closing Gate!
    let reopened = make_ap_engine(ws.clone(), vec![]);
    let snap = reopened.autopilot().snapshot();
    let m = snap.missions.iter().find(|m| m.id == mission_id).unwrap();
    assert_eq!(
        m.status,
        AutopilotMissionStatus::Aborted,
        "Zero-work cancelled mission must abort cleanly instead of running Arbiter Closing Gate"
    );
    assert!(
        !m.arbiter_state.closing_enqueued && !m.closeout_enqueued,
        "Zero-work cancelled mission must NOT enqueue Arbiter Closing Gate or MAJO closeout"
    );
    assert!(
        !m.active_job_ids.contains(&initial_job_id),
        "Orphaned cancelled job must be pruned from active_job_ids"
    );

    // G40b: Conversely, when a mission ALREADY has completed work and a trailing orphaned job is
    // cancelled out-of-band, crash reconciliation MUST still auto-queue Arbiter Closing Gate!
    let mission2_id: String;
    let trailing_job_id: String;
    {
        let (m2, ceo_job) = reopened
            .autopilot()
            .start_mission("Verify G40b completed-work crash reconciliation", None, Some(4))
            .expect("start mission 2");
        mission2_id = m2.id.clone();
        let pm_job = reopened
            .autopilot()
            .pm_handoff(
                DEFAULT_CEO_BOT_ID,
                PmHandoffRequest {
                    target_bot_id: DEFAULT_PM_BOT_ID.to_string(),
                    title: "PM slice".to_string(),
                    prompt: "Execute work".to_string(),
                    owned_files: vec![],
                    non_goals: vec![],
                    acceptance_criteria: vec!["Verify".to_string()],
                    max_context_tokens: None,
                    phase_id: None,
                    milestone_id: None,
                    requires_gui: false,
                    priority: 5,
                    mission_id: Some(mission2_id.clone()),
                    delegation_depth: 1,
                    workspace_path: None,
                },
            )
            .expect("pm handoff");
        trailing_job_id = pm_job.id.clone();
        let claimed = reopened
            .job_queue()
            .claim_ready("bot.ceo-parent.headless", "w-g40b", 1, 30_000)
            .unwrap();
        assert_eq!(claimed[0].job.id, ceo_job.id);
        reopened
            .job_queue()
            .complete_claim(&ceo_job.id, &claimed[0].token, Some(serde_json::json!({"ok": true})))
            .unwrap();
        let _ = reopened.job_queue().cancel(&trailing_job_id);
        for rec in reopened
            .job_queue()
            .list_job_records(&crate::domain::types::queue_ops_types::QueueJobQuery {
                queue_name: Some("bot.arbiter.headless".to_string()),
                states: None,
                limit: Some(32),
                offset: Some(0),
                before_id: None,
            })
            .unwrap_or_default()
        {
            let _ = reopened.job_queue().cancel(&rec.id);
        }
    }
    let reopened2 = make_ap_engine(ws.clone(), vec![]);
    let m2_after = reopened2
        .autopilot()
        .snapshot()
        .missions
        .into_iter()
        .find(|m| m.id == mission2_id)
        .unwrap();
    assert!(
        m2_after.arbiter_state.closing_enqueued && !m2_after.closeout_enqueued,
        "Mission with completed work must still auto-queue Arbiter Closing Gate before MAJO closeout"
    );
    let _ = std::fs::remove_dir_all(&ws);
}
