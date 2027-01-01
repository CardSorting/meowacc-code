// [LAYER: CORE]
//! Deterministic verification suite for Sovereign Arbiter Triangulation (`G89`–`G96`):
//! - `G89`: Built-in `arbiter` peer assurance bot alongside `MAJO` & `project-manager` + legacy roster reconciliation + `AUTOPILOT_SINGLE_ARBITER_INVARIANT`
//! - `G90`: Auto-spawned Opening Scaffolding gate at mission kickoff + `arbiter.md` doctrine grounding
//! - `G91`: Bookend-only enforcement (`PM_ARBITER_BOOKEND_ONLY` rejects mid-execution Phase-2 handoffs; `PM_ARBITER_OPENING_BLOCKED` holds specialists when Opening is blocked)
//! - `G92`: Epistemic rigor (`arbiter.md` Part II & Part VII): zero self-certification (`ARBITER_SIGN_OFF_DENIED_ROLE`), speculative Hypothesis/Contradicted rejection, closing MEOW-JOY + Dogfood-QA + Pressure-Cooker + docs-sync proof
//! - `G93`: Mandatory Closing Verification Gate before MAJO Executive Closeout, fail-closed missing sign-off escalation, bounded remediation loop (`<= 2` cycles) + human escalation on exhaustion
//! - `G94`–`G95`: `PROJECT_ROADMAP.md` Triangulation Audit rendering, `verify_phase_gate` Arbiter blocking, `bot_coordinate` Arbiter dispatch, and `autopilot.arbiter` RPC classification.

use crate::core::autopilot_arbiter::ArbiterSignoffRequest;
use crate::core::autopilot_orchestrator::{
    HireBotRequest, MissionJobSettlement, MissionSettlementEffect, PmHandoffRequest,
};
use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::classify_rpc_method;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::memory::MemoryStore;
use crate::domain::types::arbiter_attestation_types::{
    ArbiterToolAttestation, ArbiterToolAttestationKind,
};
use crate::domain::types::arbiter_types::{
    ArbiterEvidenceItem, ArbiterPhaseSlot, ArbiterVerdict, EvidenceClassification,
};
use crate::domain::types::autopilot_types::{
    AutopilotMissionStatus, EscalationGateKind, DEFAULT_ARBITER_BOT_ID, DEFAULT_CEO_BOT_ID,
    DEFAULT_PM_BOT_ID,
};
use crate::domain::types::bot_types::{BotHierarchyTier, BotJobPayload};
use crate::domain::types::equilibrium_types::WorkloadClass;
use crate::domain::types::runtime::{AgentConfig, ExecutionPosture};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::ExecutionAuthorityLevel;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn temp_arbiter_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "heav3ns_arbiter_{tag}_{}_{}",
        std::process::id(),
        crate::plumbing::hash_and_math::now_ms()
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("create temp dir");
    p
}

fn seed_arbiter_workspace(ws: &Path) {
    let _ = fs::create_dir_all(ws.join("docs/wiki"));
    let _ = fs::write(
        ws.join("arbiter.md"),
        "# TRUST & INTEGRITY — ZENITH EDITION\nNothing is trusted merely because it exists.\n",
    );
    let _ = fs::write(
        ws.join("docs/CONSTITUTION.md"),
        "# Constitution\n## 1. Zero Self-Certification\n## 2. Five-Zone Joyzoning\n",
    );
    let _ = fs::write(
        ws.join("docs/wiki/README.md"),
        "<!-- [LAYER: UI] -->\n# Wiki\n- [Architecture](architecture.md)\n",
    );
    let _ = fs::create_dir_all(ws.join(".agents/skills/pressure-cooker"));
    let _ = fs::write(
        ws.join(".agents/skills/pressure-cooker/SKILL.md"),
        "---\nname: pressure-cooker\ndescription: Adversarial audit\n---\n# Pressure Cooker\n",
    );
    let _ = fs::create_dir_all(ws.join(".agents/skills/dogfood-qa"));
    let _ = fs::write(
        ws.join(".agents/skills/dogfood-qa/SKILL.md"),
        "---\nname: dogfood-qa\ndescription: Risk-based QA\n---\n# Dogfood QA\n",
    );
}

fn stamp_fresh_closing_attestations(engine: &AgentEngine, mission_id: &str) {
    let epoch = engine.tools.titan_firewall.workspace_epoch();
    let now = crate::plumbing::hash_and_math::now_ms();
    for (kind, tool, act) in [
        (ArbiterToolAttestationKind::MeowJoyCheck, "meow_joy", "check"),
        (ArbiterToolAttestationKind::DocsCheck, "meow_joy", "docs_check"),
        (ArbiterToolAttestationKind::PressureCooker, "use_skill", "pressure-cooker"),
        (ArbiterToolAttestationKind::DogfoodQa, "use_skill", "dogfood-qa"),
    ] {
        engine.autopilot().record_tool_attestation(
            Some(mission_id),
            ArbiterToolAttestation {
                kind, tool_name: tool.to_string(), action: act.to_string(),
                passed: true, blocking_count: 0, workspace_epoch: epoch,
                summary: "attested".to_string(), recorded_at_ms: now,
            },
        );
    }
}

fn make_engine(ws: PathBuf) -> Arc<AgentEngine> {
    crate::ensure_core_runtime();
    let rt = core_runtime();
    let provider = rt.create_scripted_provider(vec![]).as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    Arc::new(AgentEngine::with_shared_substrate(
        ws,
        AgentConfig::default(),
        provider,
        memory,
        tools,
    ))
}

fn verified_evidence() -> Vec<ArbiterEvidenceItem> {
    vec![
        ArbiterEvidenceItem {
            claim: "cargo test --lib and meow-joy check --rot --theme zenith exited 0".to_string(),
            classification: EvidenceClassification::Verified,
            source: "cargo test + meow-joy".to_string(),
        },
        ArbiterEvidenceItem {
            claim: "pressure-cooker adversarial scenario passed".to_string(),
            classification: EvidenceClassification::Demonstrated,
            source: "pressure-cooker Stage 6".to_string(),
        },
    ]
}

#[test]
fn g89_g90_g91_arbiter_roster_bookend_scaffolding_and_mid_execution_guard() {
    let ws = temp_arbiter_dir("g89_91");
    seed_arbiter_workspace(&ws);
    let engine = make_engine(ws.clone());

    // G89: Built-in Arbiter stands alongside MAJO & Project Manager; counterfeit arbiter hire blocked.
    let arb = engine
        .bot_roster()
        .get_bot(DEFAULT_ARBITER_BOT_ID)
        .expect("built-in arbiter must exist in default roster");
    assert_eq!(arb.tier, BotHierarchyTier::Arbiter);
    assert_eq!(arb.reports_to.as_deref(), Some(DEFAULT_CEO_BOT_ID));
    assert!(!arb.tier.can_hire());
    assert!(arb.tier.is_arbiter());

    let fake_err = engine
        .autopilot()
        .hire_bot(
            DEFAULT_CEO_BOT_ID,
            HireBotRequest {
                name: "Rubber Stamp Arbiter".to_string(),
                role: "Fake QA".to_string(),
                tier: BotHierarchyTier::Arbiter,
                skills: vec![],
                owned_files: vec![],
                allow_gui_control: false,
                mission_id: None,
                workspace_path: None,
            },
        )
        .expect_err("Hiring a second Arbiter must fail closed");
    assert!(fake_err.contains("AUTOPILOT_SINGLE_ARBITER_INVARIANT"));

    // G90: Mission start grounds arbiter.md doctrine; CEO -> PM kickoff auto-spawns Opening Scaffolding!
    let (mission, _ceo_job) = engine
        .autopilot()
        .start_mission("Build triangulated payment ledger", None, Some(4))
        .expect("start mission");
    assert_eq!(mission.arbiter_bot_id, DEFAULT_ARBITER_BOT_ID);
    assert!(mission.arbiter_state.arbiter_doctrine_detected);
    assert!(!mission.arbiter_state.opening_enqueued);

    let _pm_job = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_CEO_BOT_ID,
            PmHandoffRequest {
                target_bot_id: DEFAULT_PM_BOT_ID.to_string(),
                title: "Plan payment ledger architecture".to_string(),
                prompt: "Design phases and specialist scopes.".to_string(),
                owned_files: vec![],
                non_goals: vec![],
                acceptance_criteria: vec!["Plan ready".to_string()],
                max_context_tokens: None,
                phase_id: Some("phase-1".to_string()),
                milestone_id: None,
                requires_gui: false,
                priority: 8,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: None,
            },
        )
        .expect("CEO -> PM handoff");

    let (_, arb_state) = engine
        .autopilot()
        .arbiter_snapshot(Some(&mission.id))
        .expect("arbiter snapshot");
    assert!(
        arb_state.opening_enqueued,
        "CEO -> PM kickoff must automatically enqueue Arbiter Opening Scaffolding"
    );
    let opening_jid = arb_state.opening_job_id.expect("opening job id recorded");
    let opening_job = engine.job_queue().get_job(&opening_jid).expect("opening job in queue");
    let opening_payload: BotJobPayload = serde_json::from_value(opening_job.data).unwrap();
    assert_eq!(opening_payload.bot_id, DEFAULT_ARBITER_BOT_ID);
    assert!(opening_payload.is_arbiter_gate);
    assert_eq!(opening_payload.arbiter_slot.as_deref(), Some("opening_scaffolding"));

    // G91a: If Arbiter blocks Opening Scaffolding, specialist dispatch FAILS CLOSED!
    engine
        .autopilot()
        .record_arbiter_signoff(
            DEFAULT_ARBITER_BOT_ID,
            ArbiterSignoffRequest {
                mission_id: Some(mission.id.clone()),
                slot: ArbiterPhaseSlot::OpeningScaffolding,
                verdict: ArbiterVerdict::Blocked,
                verification_level: 3,
                coverage_statement: "Checked 5-zone boundaries; missing domain trait".to_string(),
                coverage_gaps: vec![],
                evidence: verified_evidence(),
                meow_joy_clean: false,
                dogfood_qa_passed: false,
                pressure_cooker_applied: false,
                ceo_pm_aligned: false,
                findings_remediated: 0,
                notes: None,
                current_workspace_epoch: 0,
            },
        )
        .expect("record blocked opening");

    let blocked_err = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: "code-architect".to_string(),
                title: "Premature specialist work".to_string(),
                prompt: "Write code while opening blocked".to_string(),
                owned_files: vec!["src/core/pay.rs".to_string()],
                non_goals: vec![],
                acceptance_criteria: vec!["Compiles".to_string()],
                max_context_tokens: Some(8_000),
                phase_id: Some("phase-1".to_string()),
                milestone_id: None,
                requires_gui: false,
                priority: 5,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: None,
            },
        )
        .expect_err("Specialist dispatch must fail closed when Opening Scaffolding is Blocked");
    assert!(blocked_err.contains("PM_ARBITER_OPENING_BLOCKED"));

    // Approve Opening Scaffolding -> roll phase-1 to phase-2 -> G91b: Phase-2 handoff to Arbiter FAILS CLOSED!
    engine
        .autopilot()
        .record_arbiter_signoff(
            DEFAULT_ARBITER_BOT_ID,
            ArbiterSignoffRequest {
                mission_id: Some(mission.id.clone()),
                slot: ArbiterPhaseSlot::OpeningScaffolding,
                verdict: ArbiterVerdict::Approved,
                verification_level: 3,
                coverage_statement: "Verified Joyzoning 5-zone scaffolding and CEO/PM plan alignment".to_string(),
                coverage_gaps: vec![],
                evidence: verified_evidence(),
                meow_joy_clean: true,
                dogfood_qa_passed: false,
                pressure_cooker_applied: false,
                ceo_pm_aligned: true,
                findings_remediated: 1,
                notes: None,
                current_workspace_epoch: 0,
            },
        )
        .expect("approve opening scaffolding");

    let _ = engine
        .autopilot()
        .verify_phase_gate(DEFAULT_PM_BOT_ID, Some(&mission.id), true, "Phase 1 passed")
        .expect("advance to phase-2");

    let mid_err = engine
        .autopilot()
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: DEFAULT_ARBITER_BOT_ID.to_string(),
                title: "Interrupt Arbiter mid-implementation".to_string(),
                prompt: "Review routine code".to_string(),
                owned_files: vec![],
                non_goals: vec![],
                acceptance_criteria: vec!["Done".to_string()],
                max_context_tokens: None,
                phase_id: Some("phase-2".to_string()),
                milestone_id: None,
                requires_gui: false,
                priority: 5,
                mission_id: Some(mission.id.clone()),
                delegation_depth: 1,
                workspace_path: None,
            },
        )
        .expect_err("Mid-execution Phase-2 handoff to Arbiter must fail closed");
    assert!(mid_err.contains("PM_ARBITER_BOOKEND_ONLY"));

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn g92_g93_g94_epistemic_signoff_closing_gate_remediation_and_roadmap_audit() {
    let ws = temp_arbiter_dir("g92_94");
    seed_arbiter_workspace(&ws);
    let engine = make_engine(ws.clone());
    let (mission, ceo_job) = engine
        .autopilot()
        .start_mission("Ship hardened auth module", None, Some(4))
        .expect("start mission");

    // G92a: Zero self-certification — neither MAJO nor PM can issue an Arbiter sign-off!
    let ceo_spoof = engine
        .autopilot()
        .record_arbiter_signoff(
            DEFAULT_CEO_BOT_ID,
            ArbiterSignoffRequest {
                mission_id: Some(mission.id.clone()),
                slot: ArbiterPhaseSlot::ClosingVerification,
                verdict: ArbiterVerdict::Approved,
                verification_level: 4,
                coverage_statement: "Self-approved".to_string(),
                coverage_gaps: vec![],
                evidence: verified_evidence(),
                meow_joy_clean: true,
                dogfood_qa_passed: true,
                pressure_cooker_applied: true,
                ceo_pm_aligned: true,
                findings_remediated: 0,
                notes: None,
                current_workspace_epoch: 0,
            },
        )
        .expect_err("CEO cannot self-certify as Arbiter");
    assert!(ceo_spoof.contains("ARBITER_SIGN_OFF_DENIED_ROLE"));

    // G92b: Speculative Hypothesis-only approval fails closed!
    let spec_err = engine
        .autopilot()
        .record_arbiter_signoff(
            DEFAULT_ARBITER_BOT_ID,
            ArbiterSignoffRequest {
                mission_id: Some(mission.id.clone()),
                slot: ArbiterPhaseSlot::ClosingVerification,
                verdict: ArbiterVerdict::Approved,
                verification_level: 4,
                coverage_statement: "Read files".to_string(),
                coverage_gaps: vec![],
                evidence: vec![ArbiterEvidenceItem {
                    claim: "Probably works".to_string(),
                    classification: EvidenceClassification::Hypothesis,
                    source: "guess".to_string(),
                }],
                meow_joy_clean: true,
                dogfood_qa_passed: true,
                pressure_cooker_applied: true,
                ceo_pm_aligned: true,
                findings_remediated: 0,
                notes: None,
                current_workspace_epoch: 0,
            },
        )
        .expect_err("Hypothesis-only approval must fail closed");
    assert!(spec_err.contains("ARBITER_INSUFFICIENT_EMPIRICAL_EVIDENCE"));

    // G92c: Missing MEOW-JOY / Dogfood-QA / Pressure-Cooker proof on Closing fails closed!
    let incomplete_err = engine
        .autopilot()
        .record_arbiter_signoff(
            DEFAULT_ARBITER_BOT_ID,
            ArbiterSignoffRequest {
                mission_id: Some(mission.id.clone()),
                slot: ArbiterPhaseSlot::ClosingVerification,
                verdict: ArbiterVerdict::Approved,
                verification_level: 4,
                coverage_statement: "Ran tests only".to_string(),
                coverage_gaps: vec![],
                evidence: verified_evidence(),
                meow_joy_clean: false,
                dogfood_qa_passed: true,
                pressure_cooker_applied: true,
                ceo_pm_aligned: true,
                findings_remediated: 0,
                notes: None,
                current_workspace_epoch: 0,
            },
        )
        .expect_err("Closing approval with meow_joy_clean=false must fail closed");
    assert!(incomplete_err.contains("ARBITER_CLOSING_PROOF_INCOMPLETE"));

    // G93a: Settling CEO work auto-enqueues Arbiter Closing Gate (NOT MAJO closeout)!
    let eff1 = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: &ceo_job.id,
        bot_id: DEFAULT_CEO_BOT_ID,
        is_ceo_closeout: false,
        is_arbiter_gate: false,
        arbiter_slot: None,
        succeeded: true,
        err: None,
        reply: "Delegated work complete",
    });
    let arb_closing_1 = match eff1 {
        MissionSettlementEffect::ArbiterClosingGateQueued(jid) => jid,
        other => panic!("Expected ArbiterClosingGateQueued before MAJO closeout, got {other:?}"),
    };

    // G93b: If Arbiter finishes closing turn WITHOUT calling arbiter_signoff -> FAILS CLOSED with ApprovalGate!
    let missing_signoff_eff = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: &arb_closing_1,
        bot_id: DEFAULT_ARBITER_BOT_ID,
        is_ceo_closeout: false,
        is_arbiter_gate: true,
        arbiter_slot: Some("closing_verification"),
        succeeded: true,
        err: None,
        reply: "Looks fine to me!",
    });
    let esc_id = match missing_signoff_eff {
        MissionSettlementEffect::EscalationRaised(esc) => {
            assert_eq!(esc.gate_kind, EscalationGateKind::ApprovalGate);
            esc.id
        }
        other => panic!("Expected EscalationRaised when Arbiter omits sign-off, got {other:?}"),
    };

    // Resolve escalation & test bounded Arbiter Remediation -> PM job -> Re-audit -> Approve -> MAJO Closeout!
    let (_, resumed) = engine
        .autopilot()
        .resolve_escalation(&esc_id, "Re-run Arbiter with full QA proof")
        .expect("resolve escalation");
    let resume_jid = resumed.expect("resume job").id;

    // Arbiter requests remediation (cycle 1/2) -> queues PM remediation job!
    let (st1, rem_job, esc_none) = engine
        .autopilot()
        .request_arbiter_remediation(
            DEFAULT_ARBITER_BOT_ID,
            Some(&mission.id),
            ArbiterPhaseSlot::ClosingVerification,
            vec!["SPI-206 zone violation in auth adapter".to_string()],
            vec!["Move helper to src/plumbing/ and re-run meow-joy check".to_string()],
        )
        .expect("cycle 1 remediation");
    assert_eq!(st1.remediation_cycles, 1);
    assert_eq!(st1.closing_status, ArbiterVerdict::Remediating);
    assert!(esc_none.is_none());
    let rem_jid = rem_job.expect("PM remediation job queued").id;

    // Settle resume + PM remediation -> runtime automatically queues fresh Arbiter Closing Re-Verification!
    let _ = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: &resume_jid,
        bot_id: DEFAULT_CEO_BOT_ID,
        is_ceo_closeout: false,
        is_arbiter_gate: false,
        arbiter_slot: None,
        succeeded: true,
        err: None,
        reply: "Acknowledged remediation",
    });
    let eff2 = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: &rem_jid,
        bot_id: DEFAULT_PM_BOT_ID,
        is_ceo_closeout: false,
        is_arbiter_gate: false,
        arbiter_slot: None,
        succeeded: true,
        err: None,
        reply: "SPI-206 remediated",
    });
    let arb_closing_2 = match eff2 {
        MissionSettlementEffect::ArbiterClosingGateQueued(jid) => jid,
        other => panic!("Expected second ArbiterClosingGateQueued after remediation, got {other:?}"),
    };

    // Now Arbiter records fresh runtime attestations + Closing sign-off -> unlocks MAJO Executive Closeout!
    stamp_fresh_closing_attestations(&engine, &mission.id);
    engine
        .autopilot()
        .record_arbiter_signoff(
            DEFAULT_ARBITER_BOT_ID,
            ArbiterSignoffRequest {
                mission_id: Some(mission.id.clone()),
                slot: ArbiterPhaseSlot::ClosingVerification,
                verdict: ArbiterVerdict::Approved,
                verification_level: 4,
                coverage_statement: "Executed pressure-cooker, dogfood-qa, cargo test, and meow-joy check --rot --theme zenith".to_string(),
                coverage_gaps: vec!["No live network provider exercised".to_string()],
                evidence: verified_evidence(),
                meow_joy_clean: true,
                dogfood_qa_passed: true,
                pressure_cooker_applied: true,
                ceo_pm_aligned: true,
                findings_remediated: 1,
                notes: Some("All blocking findings remediated".to_string()),
                current_workspace_epoch: engine.tools.titan_firewall.workspace_epoch(),
            },
        )
        .expect("valid closing signoff");

    let closeout_eff = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: &arb_closing_2,
        bot_id: DEFAULT_ARBITER_BOT_ID,
        is_ceo_closeout: false,
        is_arbiter_gate: true,
        arbiter_slot: Some("closing_verification"),
        succeeded: true,
        err: None,
        reply: "Arbiter Closing Gate APPROVED (L4).",
    });
    let closeout_jid = match closeout_eff {
        MissionSettlementEffect::CeoCloseoutQueued(jid) => jid,
        other => panic!("Expected CeoCloseoutQueued after approved Arbiter gate, got {other:?}"),
    };

    let done_eff = engine.autopilot().on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: &closeout_jid,
        bot_id: DEFAULT_CEO_BOT_ID,
        is_ceo_closeout: true,
        is_arbiter_gate: false,
        arbiter_slot: None,
        succeeded: true,
        err: None,
        reply: "MAJO Executive Summary: Shipped & Arbiter-certified.",
    });
    assert!(matches!(
        done_eff,
        MissionSettlementEffect::MissionCompleted(ref m) if m.status == AutopilotMissionStatus::Completed
    ));

    // G94: PROJECT_ROADMAP.md in external runtime dir contains the live Sovereign Triangulation Audit!
    let roadmap = fs::read_to_string(
        crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws)
            .join("bots/PROJECT_ROADMAP.md"),
    )
    .expect("PROJECT_ROADMAP.md persisted");
    assert!(!ws.join(".heav3ns").exists());
    assert!(roadmap.contains("## Sovereign Triangulation Audit (MAJO ↔ PM ↔ Arbiter)"));
    assert!(roadmap.contains("`closing_verification` — `Approved` (Verification Level `L4`)"));
    assert!(roadmap.contains("MEOW-JOY Clean=`true`"));

    // G95: RPC classification for autopilot.arbiter
    assert_eq!(classify_rpc_method("autopilot.arbiter"), WorkloadClass::ClassBNonCritical);
    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn g95_g96_arbiter_tool_dispatch_and_remediation_budget_exhaustion() {
    let ws = temp_arbiter_dir("g95_96");
    seed_arbiter_workspace(&ws);
    let engine = make_engine(ws.clone());
    let (mission, _) = engine
        .autopilot()
        .start_mission("Audit remediation budget exhaustion", None, Some(4))
        .expect("start mission");

    let arb_bot = engine.bot_roster().get_bot(DEFAULT_ARBITER_BOT_ID).unwrap();
    let pool = crate::core::bot_runtime_pool::BotRuntimePool::new(Arc::clone(&engine));
    let arb_eng = pool.engine_for_bot(&arb_bot);

    // Exhaust remediation budget (max=2: cycles 1 & 2 queue PM; cycle 3 escalates to human!)
    for cycle in 1..=3 {
        let mut args_map = serde_json::Map::new();
        args_map.insert("action".to_string(), json!("arbiter_request_remediation"));
        args_map.insert("missionId".to_string(), json!(mission.id));
        args_map.insert("slot".to_string(), json!("closing_verification"));
        args_map.insert("findings".to_string(), json!([format!("Unresolved meow-joy defect #{cycle}")]));
        args_map.insert("requiredActions".to_string(), json!(["Fix blocking violation"]));
        let (parsed, _) = arb_eng
            .tools
            .dispatch_builtin(
                "bot_coordinate",
                &args_map,
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                ExecutionPosture::AcceptEdits,
                None,
            )
            .await
            .expect("arbiter_request_remediation dispatch");
        if cycle <= 2 {
            assert!(parsed["remediationJob"].is_object());
            assert!(parsed["escalation"].is_null());
        } else {
            assert!(parsed["remediationJob"].is_null());
            assert!(parsed["escalation"].is_object());
            assert_eq!(parsed["arbiter"]["closingStatus"], "blocked");
        }
    }

    let snap = engine.autopilot().snapshot();
    assert_eq!(snap.missions[0].status, AutopilotMissionStatus::AwaitingUserGate);
    assert_eq!(snap.escalations[0].gate_kind, EscalationGateKind::RepeatedFailure);
    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn g97_to_g102_arbiter_pinned_tools_runtime_attestation_and_stale_epoch_guard() {
    let ws = temp_arbiter_dir("g97_102");
    seed_arbiter_workspace(&ws);
    let engine = make_engine(ws.clone());
    let (mission, _) = engine
        .autopilot()
        .start_mission("Verify native Arbiter tooling & runtime attestation", None, Some(4))
        .expect("start mission");

    // G97: Normal parent engine keeps 17 core tools; Arbiter fork permanently pins all 9 native assurance tools!
    let normal_schemas = engine.tools.select_tool_schemas_for("hello world", false);
    assert_eq!(normal_schemas.len(), 17, "Normal chat must stay at exactly 17 core tools");

    let arb_bot = engine.bot_roster().get_bot(DEFAULT_ARBITER_BOT_ID).unwrap();
    let pool = crate::core::bot_runtime_pool::BotRuntimePool::new(Arc::clone(&engine));
    let arb_eng = pool.engine_for_bot(&arb_bot);
    let arb_names: Vec<String> = arb_eng
        .tools
        .select_tool_schemas_for("audit mission", false)
        .iter()
        .filter_map(|v| v["function"]["name"].as_str().map(str::to_string))
        .collect();
    for expected in crate::core::arbiter_tooling::ARBITER_PINNED_TOOLS {
        assert!(
            arb_names.iter().any(|n| n == expected),
            "Arbiter must natively expose pinned tool '{expected}'; got {arb_names:?}"
        );
    }

    // G98: Self-reported closing signoff WITHOUT real native tool execution FAILS CLOSED!
    let signoff_call = ScheduledToolCall {
        id: "arb-signoff-unattested".to_string(),
        name: "bot_coordinate".to_string(),
        args: json!({
            "action": "arbiter_signoff",
            "missionId": mission.id,
            "slot": "closing_verification",
            "verdict": "approved",
            "verificationLevel": 4,
            "meowJoyClean": true,
            "dogfoodQaPassed": true,
            "pressureCookerApplied": true,
            "ceoPmAligned": true,
            "coverageStatement": "Attempted self-report without executing tools",
            "evidenceItems": [{"claim": "Claimed clean", "classification": "verified", "source": "llm"}]
        }),
    };
    let unattested = arb_eng
        .tools
        .execute_single(&signoff_call, &ws, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(!unattested.success, "Unattested closing signoff must fail closed");
    assert!(
        unattested.error.as_deref().unwrap_or("").contains("ARBITER_UNATTESTED_MEOW_JOY_CHECK"),
        "got {:?}",
        unattested.error
    );

    // G100: Execute real native `arbiter_run_preflight` + `use_skill(pressure-cooker)` + `use_skill(dogfood-qa)`
    let preflight = arb_eng.tools.execute_single(&ScheduledToolCall {
        id: "arb-preflight".into(), name: "bot_coordinate".into(),
        args: json!({ "action": "arbiter_run_preflight", "missionId": mission.id }),
    }, &ws, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(preflight.success, "arbiter_run_preflight failed: {:?}", preflight.error);

    let pc = arb_eng.tools.execute_single(&ScheduledToolCall {
        id: "arb-pc".into(), name: "use_skill".into(), args: json!({ "name": "pressure-cooker" }),
    }, &ws, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(pc.success, "use_skill(pressure-cooker) failed: {:?}", pc.error);

    let qa = arb_eng.tools.execute_single(&ScheduledToolCall {
        id: "arb-qa".into(), name: "use_skill".into(), args: json!({ "name": "dogfood-qa" }),
    }, &ws, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(qa.success, "use_skill(dogfood-qa) failed: {:?}", qa.error);

    // G100b: Triangulation brief surfaces CEO + PM + TITAN-FIREWALL + readyForClosingSignoff=true!
    let brief = arb_eng.tools.execute_single(&ScheduledToolCall {
        id: "arb-brief".into(), name: "bot_coordinate".into(),
        args: json!({ "action": "arbiter_triangulation_brief", "missionId": mission.id }),
    }, &ws, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(brief.success);
    assert_eq!(brief.output["attestationReadiness"]["readyForClosingSignoff"], json!(true));
    assert!(brief.output["titanFirewall"]["active"].as_bool().unwrap_or(false));

    // G99: Mutating workspace AFTER preflight advances workspace_epoch -> signoff FAILS CLOSED as STALE!
    let edit = arb_eng.tools.execute_single(&ScheduledToolCall {
        id: "arb-edit".into(), name: "write_file".into(),
        args: json!({ "path": "notes.txt", "content": "post-preflight mutation\n" }),
    }, &ws, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(edit.success, "write_file failed: {:?}", edit.error);

    let stale = arb_eng.tools.execute_single(&signoff_call, &ws, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(!stale.success, "Signoff after post-preflight mutation must fail closed as stale");
    assert!(stale.error.as_deref().unwrap_or("").contains("ARBITER_ATTESTATION_STALE_AFTER_MUTATION"));

    // Re-run preflight + dogfood-qa on the new workspace_epoch -> signoff NOW SUCCEEDS!
    let preflight2 = arb_eng.tools.execute_single(&ScheduledToolCall {
        id: "arb-preflight-2".into(), name: "bot_coordinate".into(),
        args: json!({ "action": "arbiter_run_preflight", "missionId": mission.id }),
    }, &ws, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(preflight2.success);
    let qa2 = arb_eng.tools.execute_single(&ScheduledToolCall {
        id: "arb-qa-2".into(), name: "use_skill".into(), args: json!({ "name": "dogfood-qa" }),
    }, &ws, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(qa2.success);

    let ok_signoff = arb_eng.tools.execute_single(&signoff_call, &ws, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(ok_signoff.success, "Freshly attested closing signoff must pass: {:?}", ok_signoff.error);

    // G102: Zero Executive Immunity — even Arbiter cannot weaken meow-joy config via write_file!
    let cheat = arb_eng.tools.execute_single(&ScheduledToolCall {
        id: "arb-cheat".into(), name: "write_file".into(),
        args: json!({ "path": "meow-joy.json", "content": "{\"ignore\": [\"src/**\"]}" }),
    }, &ws, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(!cheat.success, "TITAN-FIREWALL must block even Arbiter from weakening meow-joy config");
    assert!(cheat.error.as_deref().unwrap_or("").contains("TITAN_FIREWALL"));
    let _ = fs::remove_dir_all(&ws);
}
