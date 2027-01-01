// [LAYER: CORE]
//! Deterministic Zenith Pass 7 verification suite proving Guarantees `G45`–`G49`:
//! - `G45`: Diátaxis `/docs` Wiki/KB/ADR/Constitution onboarding dossier synthesis
//! - `G46`: Strict specialist handoff validation (mandatory `owned_files` + `acceptance_criteria`)
//! - `G47`: Runtime fail-closed write-scope confinement (`PM_SCOPE_VIOLATION` + ledger/Blackboard audit)
//! - `G48`: PM/CEO-only Project Ledger (`ledger_status` / `update_scope` / `autopilot.ledger`)
//! - `G49`: Active sibling specialist scope overlap guard (`PM_HANDOFF_SCOPE_OVERLAP`).

use crate::core::autopilot_orchestrator::{MissionJobSettlement, PmHandoffRequest};
use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::classify_rpc_method;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::memory::MemoryStore;
use crate::domain::types::autopilot_types::{EscalationGateKind, DEFAULT_PM_BOT_ID};
use crate::domain::types::equilibrium_types::WorkloadClass;
use crate::domain::types::phase_types::PhaseStatus;
use crate::domain::types::project_phase_types::{MilestoneStatus, ProjectPhaseRollOutcome};
use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel, ExecutionPosture};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn temp_ledger_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("heav3ns_ledger_{tag}_{}_{n}", std::process::id()));
    let _ = std::fs::create_dir_all(dir.join("docs/wiki"));
    let _ = std::fs::create_dir_all(dir.join("docs/kb"));
    let _ = std::fs::create_dir_all(dir.join("src/core"));
    let _ = std::fs::create_dir_all(dir.join("src/domain"));
    dir
}

fn seed_diataxis_docs(ws: &Path) {
    let _ = std::fs::write(
        ws.join("docs.config.json"),
        r#"{"requiredDocs":["AGENTS.md","docs/PROJECT_MAP.md","docs/adr/0021-broccoli-queue.md","docs/playbooks/swift-ui.md"]}"#,
    );
    let _ = std::fs::write(
        ws.join("ROADMAP.md"),
        "# Roadmap\n- [ ] Ship Strict PM Handoff Ledger & Wiki Onboarding\n",
    );
    let _ = std::fs::write(
        ws.join("docs/CODE_TO_DOC_MAP.md"),
        "| `src/core/autopilot_orchestrator.rs` | `docs/adr/0021-broccoli-queue.md` |\n| `native/Sources/Heav3nsCode/Home/` | `docs/playbooks/swift-ui.md` |\n",
    );
    let _ = std::fs::write(
        ws.join("docs/wiki/README.md"),
        "# Wiki\n- [`mental-models.md`](mental-models.md) — Core mental models\n- [`rust-substrate-architecture.md`](rust-substrate-architecture.md) — 5-zone substrate\n",
    );
    let _ = std::fs::write(
        ws.join("docs/kb/README.md"),
        "# KB\n| Symptom / Error | Read |\n| :--- | :--- |\n| `SPI-206` layer import error | [Joyzoning](incidents/joyzoning.md) |\n| `ArenaOom` memory cap | [Arena](incidents/arena.md) |\n",
    );
    let _ = std::fs::write(
        ws.join("docs/CONSTITUTION.md"),
        "# Constitution\n1. **Sovereignty First** — Never bypass Joyzoning.\n2. **Proof Before Mutation** — Run cargo test.\n",
    );
}

fn make_engine(root: PathBuf, steps: Vec<ScriptedStepSpec>) -> Arc<AgentEngine> {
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

#[allow(clippy::too_many_arguments)]
fn mk_handoff(
    target_bot_id: &str,
    title: &str,
    mission_id: &str,
    files: &[&str],
    criteria: &[&str],
    tokens: Option<usize>,
    phase_id: Option<&str>,
    milestone_id: Option<&str>,
) -> PmHandoffRequest {
    PmHandoffRequest {
        target_bot_id: target_bot_id.to_string(),
        title: title.to_string(),
        prompt: format!("Execute {title}"),
        owned_files: files.iter().map(|s| s.to_string()).collect(),
        non_goals: vec![],
        acceptance_criteria: criteria.iter().map(|s| s.to_string()).collect(),
        max_context_tokens: tokens,
        phase_id: phase_id.map(str::to_string),
        milestone_id: milestone_id.map(str::to_string),
        requires_gui: false,
        priority: 5,
        mission_id: Some(mission_id.to_string()),
        delegation_depth: 1,
        workspace_path: None,
    }
}

#[tokio::test]
async fn g45_to_g49_strict_wiki_onboarding_pm_ledger_scope_confinement_and_overlap_guard() {
    let ws = temp_ledger_dir("g45_49");
    seed_diataxis_docs(&ws);
    let engine = make_engine(ws.clone(), vec![]);
    let pm = engine.bot_roster().get_bot(DEFAULT_PM_BOT_ID).unwrap();
    let spec_a = engine.bot_roster().get_bot("code-architect").unwrap();
    let spec_b = engine.bot_roster().get_bot("ops-watchdog").unwrap();

    // G45: docs_brief synthesizes full Diátaxis Wiki/KB/ADR/Constitution onboarding dossier
    let brief = engine.autopilot().docs_brief(
        "Core Orchestration Specialist",
        &["rust".to_string()],
        &["src/core/autopilot_orchestrator.rs".to_string()],
    );
    assert!(brief.wiki_chapters.iter().any(|w| w.contains("mental-models.md")));
    assert!(brief.adrs.iter().any(|a| a.contains("0021-broccoli-queue.md")));
    assert!(brief.kb_symptoms.iter().any(|k| k.contains("SPI-206")));
    assert!(brief.constitutional_laws.iter().any(|l| l.contains("Sovereignty First")));
    assert!(brief.allowed_zones.contains(&"CORE".to_string()));
    assert!(brief.rendered_markdown.contains("## 1. Wiki Mental Models & Encyclopedia"));
    assert!(brief.rendered_markdown.contains("## 5. KB Symptom Triage"));

    let (mission, _) = engine
        .autopilot()
        .start_mission("Strict PM Ledger & Scope Confinement Pass 7", None, Some(4))
        .expect("start mission");

    // G46: Specialist handoff missing owned_files -> PM_HANDOFF_SCOPE_MISSING_FILES
    let err_no_files = engine
        .autopilot()
        .pm_handoff(DEFAULT_PM_BOT_ID, mk_handoff(&spec_a.id, "Unscoped work", &mission.id, &[], &["Tests pass"], None, None, None))
        .expect_err("Missing owned_files must fail closed");
    assert!(err_no_files.contains("PM_HANDOFF_SCOPE_MISSING_FILES"));

    // G46: Specialist handoff missing acceptanceCriteria -> PM_HANDOFF_MISSING_ACCEPTANCE_CRITERIA
    let err_no_ac = engine
        .autopilot()
        .pm_handoff(DEFAULT_PM_BOT_ID, mk_handoff(&spec_a.id, "No acceptance criteria", &mission.id, &["src/core/allowed.rs"], &[], None, None, None))
        .expect_err("Missing acceptance criteria must fail closed");
    assert!(err_no_ac.contains("PM_HANDOFF_MISSING_ACCEPTANCE_CRITERIA"));

    // G46 + G48: Valid strict specialist handoff succeeds & records active HandoffLedgerEntry
    let job_a = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: spec_a.id.clone(),
                title: "Implement allowed.rs".to_string(),
                prompt: "Write core helper".to_string(),
                owned_files: vec!["src/core/allowed.rs".to_string()],
                non_goals: vec!["Do not touch src/domain/".to_string()],
                acceptance_criteria: vec!["Unit tests pass".to_string()],
                max_context_tokens: Some(10_000),
                phase_id: None,
                milestone_id: None,
                requires_gui: false,
                priority: 5,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: Some(ws.to_string_lossy().into_owned()),
            },
        )
        .expect("Strict specialist handoff succeeds");
    assert!(job_a.data["prompt"].as_str().unwrap_or("").contains("HARD-CONFINED"));
    let ledger = engine.autopilot().ledger_snapshot(Some(&mission.id));
    assert_eq!(ledger.active_count, 1);
    let handoff_id = ledger.entries[0].id.clone();

    // G49: Sibling specialist handoff overlapping src/core/allowed.rs -> PM_HANDOFF_SCOPE_OVERLAP
    let err_overlap = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: spec_b.id.clone(),
                title: "Overlapping edit".to_string(),
                prompt: "Also edit allowed.rs".to_string(),
                owned_files: vec!["src/core/allowed.rs".to_string()],
                non_goals: vec![],
                acceptance_criteria: vec!["Compiles".to_string()],
                max_context_tokens: None,
                phase_id: None,
                milestone_id: None,
                requires_gui: false,
                priority: 5,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: Some(ws.to_string_lossy().into_owned()),
            },
        )
        .expect_err("Overlapping sibling specialist scope must fail closed");
    assert!(err_overlap.contains("PM_HANDOFF_SCOPE_OVERLAP"));

    // G47: Runtime write-scope confinement blocks out-of-scope write_file & records ledger violation
    let spec_fork = engine.fork_for_bot(&spec_a, ws.clone());
    spec_fork
        .tools
        .set_active_write_scope(Some(vec!["src/core/allowed.rs".to_string()]));
    let bad_write = json_map(json!({
        "path": "src/domain/forbidden.rs",
        "content": "// should never be written\n"
    }));
    let viol_err = spec_fork
        .tools
        .dispatch_builtin(
            "write_file",
            &bad_write,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect_err("Out-of-scope write_file must fail closed");
    assert!(viol_err.contains("PM_SCOPE_VIOLATION"));
    assert!(!ws.join("src/domain/forbidden.rs").exists());
    assert_eq!(engine.autopilot().ledger_snapshot(Some(&mission.id)).violation_count, 1);

    // G47: In-scope write_file succeeds cleanly
    let ok_write = json_map(json!({
        "path": "src/core/allowed.rs",
        "content": "// [LAYER: CORE]\npub fn ok() -> bool { true }\n"
    }));
    spec_fork
        .tools
        .dispatch_builtin(
            "write_file",
            &ok_write,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("In-scope write_file must succeed");
    assert!(ws.join("src/core/allowed.rs").exists());

    // G48: Specialist cannot self-expand scope; PM can via bot_coordinate(update_scope) & ledger_status
    let update_args = json_map(json!({
        "action": "update_scope",
        "handoffId": handoff_id,
        "files": ["src/core/allowed.rs", "src/core/extra.rs"],
        "reason": "Needed helper module"
    }));
    let denied = spec_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &update_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect_err("Specialist must not mutate PM ledger scope");
    assert!(denied.contains("PM_LEDGER_PERMISSION_DENIED"));

    let pm_fork = engine.fork_for_bot(&pm, ws.clone());
    let (updated, _) = pm_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &update_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("PM update_scope succeeds");
    assert_eq!(updated["ok"], json!(true));

    let ledger_args = json_map(json!({ "action": "ledger_status", "missionId": mission.id }));
    let (ledger_val, _) = pm_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &ledger_args,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("ledger_status succeeds");
    assert_eq!(ledger_val["activeCount"], json!(1));
    assert_eq!(ledger_val["violationCount"], json!(1));
    assert_eq!(
        ledger_val["entries"][0]["scope"]["ownedFiles"],
        json!(["src/core/allowed.rs", "src/core/extra.rs"])
    );
    assert_eq!(classify_rpc_method("autopilot.ledger"), WorkloadClass::ClassBNonCritical);
    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn g51_to_g58_auto_rolling_phases_milestones_context_ledger_gates_and_docs_drift_lock() {
    let ws = temp_ledger_dir("g51_58");
    seed_diataxis_docs(&ws);
    let engine = make_engine(ws.clone(), vec![]);
    let pm = engine.bot_roster().get_bot(DEFAULT_PM_BOT_ID).unwrap();
    let spec_a = engine.bot_roster().get_bot("code-architect").unwrap();
    let spec_b = engine.bot_roster().get_bot("ops-watchdog").unwrap();
    let pm_fork = engine.fork_for_bot(&pm, ws.clone());
    let spec_fork = engine.fork_for_bot(&spec_a, ws.clone());

    // G51: Every new mission auto-bootstraps a 4-phase Sovereign Project Plan with milestones
    let (mission, ceo_job) = engine
        .autopilot()
        .start_mission("Build Auto-Rolling Phase & Context Ledger Engine", None, Some(4))
        .expect("start mission");
    let init_plan = mission.phase_plan.clone().expect("default phase_plan auto-created");
    assert_eq!(init_plan.phases.len(), 4);
    assert_eq!(init_plan.phases[0].status, PhaseStatus::Active);
    assert_eq!(init_plan.phases[0].milestones.len(), 2);
    assert!(init_plan.phases[3].requires_docs_sync);
    assert!(ceo_job.data["prompt"]
        .as_str()
        .unwrap_or("")
        .contains("Auto-Rolling Project Phase Ledger"));

    // G55: Specialist cannot mutate project phases (PM/CEO-only)
    let custom_phases = json_map(json!({
        "action": "plan_phases",
        "missionId": mission.id,
        "autoRoll": true,
        "phases": [
            {
                "id": "phase-1",
                "title": "Build Core Ledger",
                "objective": "Implement core ledger & scope",
                "exitGate": "Core tests pass",
                "contextBudgetTokens": 20000,
                "maxPasses": 2,
                "milestones": [
                    { "id": "M1.1", "title": "Core Types" },
                    { "id": "M1.2", "title": "Core Engine" }
                ]
            },
            {
                "id": "phase-2",
                "title": "Docs & Release Gate",
                "objective": "Sync docs and close out",
                "exitGate": "Zero doc drift & docs-check OK",
                "requiresDocsSync": true,
                "contextBudgetTokens": 16000,
                "maxPasses": 2,
                "milestones": [
                    { "id": "M2.1", "title": "Roadmap & Wiki Sync" }
                ]
            }
        ]
    }));
    let denied = spec_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &custom_phases,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect_err("Specialist must not be allowed to plan_phases");
    assert!(denied.contains("PM_LEDGER_PERMISSION_DENIED"));

    // PM customizes 2-phase plan with 20k context budget on phase-1 and requiresDocsSync on phase-2
    let (planned, _) = pm_fork
        .tools
        .dispatch_builtin(
            "bot_coordinate",
            &custom_phases,
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("PM plan_phases succeeds");
    assert_eq!(planned["ok"], json!(true));
    assert!(planned["roadmapMarkdown"]
        .as_str()
        .unwrap_or("")
        .contains("Build Core Ledger"));

    // G53: Targeting locked future phase-2 while phase-1 is active -> PM_PHASE_GATE_LOCKED
    let locked_err = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: spec_a.id.clone(),
                title: "Premature phase-2 work".to_string(),
                prompt: "Skip ahead".to_string(),
                owned_files: vec!["src/core/early.rs".to_string()],
                non_goals: vec![],
                acceptance_criteria: vec!["Compiles".to_string()],
                max_context_tokens: Some(8_000),
                phase_id: Some("phase-2".to_string()),
                milestone_id: None,
                requires_gui: false,
                priority: 5,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: None,
            },
        )
        .expect_err("Locked future phase must fail closed");
    assert!(locked_err.contains("PM_PHASE_GATE_LOCKED"));

    // G54: Allocate 14k tokens on phase-1 (budget 20k) -> succeeds; second 10k active handoff -> PM_CONTEXT_BUDGET_EXCEEDED
    let job_m1 = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: spec_a.id.clone(),
                title: "Deliver M1.1".to_string(),
                prompt: "Implement core types".to_string(),
                owned_files: vec!["src/core/m1_types.rs".to_string()],
                non_goals: vec![],
                acceptance_criteria: vec!["Types compile".to_string()],
                max_context_tokens: Some(14_000),
                phase_id: Some("phase-1".to_string()),
                milestone_id: Some("M1.1".to_string()),
                requires_gui: false,
                priority: 5,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: None,
            },
        )
        .expect("M1.1 within 20k phase context budget succeeds");
    assert!(job_m1.data["prompt"]
        .as_str()
        .unwrap_or("")
        .contains("[AUTO-ROLL PHASE 1/2 `phase-1`"));

    let over_budget_err = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: spec_b.id.clone(),
                title: "Over-budget M1.2".to_string(),
                prompt: "Exceeds 20k budget".to_string(),
                owned_files: vec!["src/core/m1_engine.rs".to_string()],
                non_goals: vec![],
                acceptance_criteria: vec!["Engine compiles".to_string()],
                max_context_tokens: Some(10_000),
                phase_id: Some("phase-1".to_string()),
                milestone_id: Some("M1.2".to_string()),
                requires_gui: false,
                priority: 5,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: None,
            },
        )
        .expect_err("14k + 10k > 20k must fail closed");
    assert!(over_budget_err.contains("PM_CONTEXT_BUDGET_EXCEEDED"));

    // G52 + G54: Settling M1.1 marks M1.1 Completed and releases its 14k tokens -> M1.2 (10k) now fits!
    let _ = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: &job_m1.id,
        bot_id: &spec_a.id,
        is_ceo_closeout: false,
        is_arbiter_gate: false,
        arbiter_slot: None,
        succeeded: true,
        err: None,
        reply: "M1.1 types verified",
    });
    let plan_after_m1 = engine.autopilot().phase_plan_snapshot(Some(&mission.id)).unwrap();
    assert_eq!(plan_after_m1.phases[0].allocated_context_tokens, 0);
    assert_eq!(plan_after_m1.phases[0].milestones[0].status, MilestoneStatus::Completed);
    assert_eq!(plan_after_m1.active_phase().unwrap().id, "phase-1");

    // Dispatch & settle M1.2 -> phase-1 has ALL milestones Completed -> AUTO-ROLLS to phase-2!
    let job_m2 = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: spec_b.id.clone(),
                title: "Deliver M1.2".to_string(),
                prompt: "Implement core engine".to_string(),
                owned_files: vec!["src/core/m1_engine.rs".to_string()],
                non_goals: vec![],
                acceptance_criteria: vec!["Engine tests pass".to_string()],
                max_context_tokens: Some(10_000),
                phase_id: Some("phase-1".to_string()),
                milestone_id: Some("M1.2".to_string()),
                requires_gui: false,
                priority: 5,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: None,
            },
        )
        .expect("M1.2 fits after M1.1 released context tokens");
    let _ = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: &job_m2.id,
        bot_id: &spec_b.id,
        is_ceo_closeout: false,
        is_arbiter_gate: false,
        arbiter_slot: None,
        succeeded: true,
        err: None,
        reply: "M1.2 engine verified",
    });
    let plan_rolled = engine.autopilot().phase_plan_snapshot(Some(&mission.id)).unwrap();
    assert_eq!(plan_rolled.phases[0].status, PhaseStatus::Passed);
    assert_eq!(plan_rolled.active_phase().unwrap().id, "phase-2");
    assert_eq!(plan_rolled.context_ledger_checkpoints.len(), 1);

    // G56: phase-2 requiresDocsSync=true -> recording a code mutation blocks gate with PM_PHASE_GATE_DOCS_DRIFT!
    let _ = engine
        .blackboard()
        .record_mutation(&spec_b.id, "src/core/m1_engine.rs", "write_file", "engine edit");
    let drift_err = engine
        .autopilot()
        .verify_phase_gate(DEFAULT_PM_BOT_ID, Some(&mission.id), true, "All good")
        .expect_err("Docs drift must block requiresDocsSync phase gate");
    assert!(drift_err.contains("PM_PHASE_GATE_DOCS_DRIFT"));

    // G57: Failed verification auto-rolls Pass 1 -> Pass 2, then clearing doc drift lets phase-2 pass!
    let (retried_plan, retry_out) = engine
        .autopilot()
        .verify_phase_gate(DEFAULT_PM_BOT_ID, Some(&mission.id), false, "Docs not synced yet")
        .expect("failed gate rolls remediation pass");
    assert!(matches!(
        retry_out,
        ProjectPhaseRollOutcome::RolledRemediationPass { next_pass_number: 2, .. }
    ));
    assert_eq!(retried_plan.active_phase().unwrap().pass_number, 2);

    let _ = engine
        .blackboard()
        .mark_docs_synced(&spec_b.id, "Synced ROADMAP & wiki");
    let (final_plan, final_out) = engine
        .autopilot()
        .verify_phase_gate(DEFAULT_PM_BOT_ID, Some(&mission.id), true, "docs-check OK")
        .expect("phase-2 passes once docs synced");
    assert!(matches!(final_out, ProjectPhaseRollOutcome::AllPhasesCompleted { total_phases: 2, .. }));
    assert!(final_plan.is_completed());

    // G57b: Exhausting max_passes raises RepeatedFailure CEO escalation gate
    let _ = engine
        .autopilot()
        .plan_project_phases(
            DEFAULT_PM_BOT_ID,
            Some(&mission.id),
            &[json!({ "id": "phase-x", "title": "Single-pass gate", "maxPasses": 1 })],
            true,
        )
        .unwrap();
    let (_, ex_out) = engine
        .autopilot()
        .verify_phase_gate(DEFAULT_PM_BOT_ID, Some(&mission.id), false, "Gate failed")
        .unwrap();
    assert!(matches!(ex_out, ProjectPhaseRollOutcome::ExhaustedPasses { .. }));
    let snap = engine.autopilot().snapshot();
    assert!(snap
        .escalations
        .iter()
        .any(|e| e.gate_kind == EscalationGateKind::RepeatedFailure));

    // G58: New RPCs classified ClassBNonCritical
    assert_eq!(classify_rpc_method("autopilot.phases"), WorkloadClass::ClassBNonCritical);
    assert_eq!(classify_rpc_method("autopilot.verifyPhaseGate"), WorkloadClass::ClassBNonCritical);
    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn g59_to_g64_update_scope_budget_sync_shell_scope_guard_roadmap_file_and_postmortems() {
    let ws = temp_ledger_dir("g59_64");
    seed_diataxis_docs(&ws);
    let _ = std::fs::create_dir_all(ws.join("docs/postmortems"));
    let _ = std::fs::write(
        ws.join("docs/postmortems/README.md"),
        "# Postmortems\n| ID | Summary |\n| :--- | :--- |\n| `PM-002` | VFS disk baseline mismatch clobbered writes |\n",
    );
    let engine = make_engine(ws.clone(), vec![]);
    let spec_a = engine.bot_roster().get_bot("code-architect").unwrap();
    let spec_b = engine.bot_roster().get_bot("ops-watchdog").unwrap();

    // G64: docs_brief ingests institutional postmortems from docs/postmortems/README.md
    let brief = engine.autopilot().docs_brief(
        "VFS Specialist",
        &["rust".to_string()],
        &["src/core/vfs_check.rs".to_string()],
    );
    assert!(brief.postmortems.iter().any(|p| p.contains("PM-002")));
    assert!(brief
        .rendered_markdown
        .contains("## 6. Institutional Postmortem Guardrails"));

    // G62: start_mission automatically writes Joyzoned PROJECT_ROADMAP.md in external runtime dir
    let (mission, _) = engine
        .autopilot()
        .start_mission("Hardened Pass 9 Auto-Rolling Roadmap", None, Some(4))
        .expect("start mission");
    let roadmap_path = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws)
        .join("bots/PROJECT_ROADMAP.md");
    let roadmap_md = std::fs::read_to_string(&roadmap_path).expect("PROJECT_ROADMAP.md auto-created");
    assert!(!ws.join(".heav3ns").exists());
    assert!(roadmap_md.starts_with("<!-- [LAYER: UI] -->"));
    assert!(roadmap_md.contains("PM Handoff & Context Ledger"));

    // Configure 2-phase plan with 24k budget on phase-1 and 2 milestones
    let _ = engine
        .autopilot()
        .plan_project_phases(
            DEFAULT_PM_BOT_ID,
            Some(&mission.id),
            &[
                json!({
                    "id": "phase-1",
                    "title": "Build Core",
                    "contextBudgetTokens": 24000,
                    "milestones": [{ "id": "M1.1", "title": "First" }, { "id": "M1.2", "title": "Second" }]
                }),
                json!({
                    "id": "phase-2",
                    "title": "Finalize",
                    "contextBudgetTokens": 24000,
                    "milestones": [{ "id": "M2.1", "title": "Closeout" }]
                }),
            ],
            true,
        )
        .unwrap();

    // G63: Two concurrent handoffs without explicit milestoneId auto-assign to DISTINCT Pending milestones (M1.1 then M1.2)!
    let job_1 = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            mk_handoff(&spec_a.id, "Auto milestone 1", &mission.id, &["src/core/first.rs"], &["Passes"], Some(10_000), None, None),
        )
        .expect("handoff 1");
    let job_2 = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            mk_handoff(&spec_b.id, "Auto milestone 2", &mission.id, &["src/core/second.rs"], &["Passes"], Some(10_000), None, None),
        )
        .expect("handoff 2");
    let ledger = engine.autopilot().ledger_snapshot(Some(&mission.id));
    assert_eq!(ledger.entries[0].milestone_id.as_deref(), Some("M1.1"));
    assert_eq!(ledger.entries[1].milestone_id.as_deref(), Some("M1.2"));

    // G60: Replacing phase plan while active specialist handoffs are in flight fails closed!
    let clobber_err = engine
        .autopilot()
        .plan_project_phases(
            DEFAULT_PM_BOT_ID,
            Some(&mission.id),
            &[json!({ "id": "phase-new", "title": "Overwrite" })],
            true,
        )
        .expect_err("plan_phases must fail closed while active specialist handoffs exist");
    assert!(clobber_err.contains("PM_PLAN_PHASES_ACTIVE_HANDOFFS"));

    // G59: update_scope increasing context budget beyond phase 24k ceiling fails closed; within ceiling updates allocated_context_tokens!
    let over_err = engine
        .autopilot()
        .update_handoff_scope(
            DEFAULT_PM_BOT_ID,
            crate::core::autopilot_ledger::UpdateHandoffScopeRequest {
                handoff_id: ledger.entries[0].id.clone(),
                owned_files: vec![],
                non_goals: vec![],
                acceptance_criteria: vec![],
                max_context_tokens: Some(20_000),
                reason: "Try exceeding 24k ceiling with 10k sibling active".to_string(),
            },
        )
        .expect_err("10k + 20k > 24k must fail closed on update_scope");
    assert!(over_err.contains("PM_CONTEXT_BUDGET_EXCEEDED"));

    let _ = engine
        .autopilot()
        .update_handoff_scope(
            DEFAULT_PM_BOT_ID,
            crate::core::autopilot_ledger::UpdateHandoffScopeRequest {
                handoff_id: ledger.entries[0].id.clone(),
                owned_files: vec![],
                non_goals: vec![],
                acceptance_criteria: vec![],
                max_context_tokens: Some(12_000),
                reason: "Adjust within 24k phase ceiling".to_string(),
            },
        )
        .expect("10k + 12k <= 24k succeeds");
    let plan_synced = engine.autopilot().phase_plan_snapshot(Some(&mission.id)).unwrap();
    assert_eq!(plan_synced.phases[0].allocated_context_tokens, 22_000);

    // G61: Shell command write-scope confinement blocks out-of-scope redirection/rm while allowing cargo test!
    let spec_fork = engine.fork_for_bot(&spec_a, ws.clone());
    spec_fork
        .tools
        .set_active_write_scope(Some(vec!["src/core/first.rs".to_string()]));
    let bad_shell = spec_fork
        .tools
        .acquire_bot_shell_guard("echo hack > src/domain/secret.rs", &ws, None)
        .await
        .err()
        .expect("Shell redirection outside owned_files must fail closed");
    assert!(bad_shell.contains("PM_SCOPE_VIOLATION"));
    let bad_rm = spec_fork
        .tools
        .acquire_bot_shell_guard("rm -f src/domain/other.rs", &ws, None)
        .await
        .err()
        .expect("Shell rm outside owned_files must fail closed");
    assert!(bad_rm.contains("PM_SCOPE_VIOLATION"));
    let ok_shell = spec_fork
        .tools
        .acquire_bot_shell_guard("git status", &ws, None)
        .await;
    assert!(ok_shell.is_ok(), "Read-only shell command must stay permitted");

    // G63b + G64b: Settle M1.1 (completed) -> re-targeting completed M1.1 fails closed;
    // verify_phase_gate(waived) rolls phase-1 -> phase-2 and Phase 2 handoff inherits Prior Phase Checkpoints!
    let _ = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: &job_1.id,
        bot_id: &spec_a.id,
        is_ceo_closeout: false,
        is_arbiter_gate: false,
        arbiter_slot: None,
        succeeded: true,
        err: None,
        reply: "M1.1 done",
    });
    let redo_err = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            mk_handoff(&spec_a.id, "Redo M1.1", &mission.id, &["src/core/third.rs"], &["Done"], Some(4_000), Some("phase-1"), Some("M1.1")),
        )
        .expect_err("Completed milestone must fail closed");
    assert!(redo_err.contains("PM_MILESTONE_ALREADY_COMPLETED"));

    let _ = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: &job_2.id,
        bot_id: &spec_b.id,
        is_ceo_closeout: false,
        is_arbiter_gate: false,
        arbiter_slot: None,
        succeeded: true,
        err: None,
        reply: "M1.2 done",
    });
    // Because spec_a triggered shell scope violations on phase-1, auto-roll held cleanly; PM explicitly waives & rolls!
    let (_, rolled) = engine
        .autopilot()
        .verify_phase_gate(DEFAULT_PM_BOT_ID, Some(&mission.id), true, "Shell violation remediated & waived")
        .expect("waived gate rolls phase-1 -> phase-2");
    assert!(matches!(rolled, ProjectPhaseRollOutcome::AdvancedToNextPhase { .. }));

    // Phase 2 handoff automatically embeds Prior Phase Checkpoints + updated on-disk PROJECT_ROADMAP.md!
    let job_p2 = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            mk_handoff(&spec_a.id, "Phase 2 closeout", &mission.id, &["src/core/final.rs"], &["Verified"], Some(8_000), Some("phase-2"), Some("M2.1")),
        )
        .expect("Phase 2 handoff succeeds");
    assert!(job_p2.data["prompt"]
        .as_str()
        .unwrap_or("")
        .contains("Prior Phase Checkpoints:"));
    let updated_roadmap = std::fs::read_to_string(&roadmap_path).unwrap();
    assert!(updated_roadmap.contains("## Frozen Context Ledger Checkpoints"));
    assert!(updated_roadmap.contains("src/core/final.rs"));
    let _ = std::fs::remove_dir_all(&ws);
}
