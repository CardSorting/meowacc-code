// [LAYER: CORE]
//! Round-4 Zenith Adversarial Proofs for GEN-3 Executive Authority:
//! - Loaded tampered hash chain latches `EXEC_LEDGER_INTEGRITY_COMPROMISED` (blocks mutations & dispatch)
//! - Forged self-consistent `Approved` `OperationalPlan` (without CEO approval event) caught
//! - Forged self-consistent `ExecutiveAssessment` (without ledger event) caught
//! - Plan-skip closeout bypass blocked (`EXEC_CLOSE_WITHOUT_APPROVED_PLAN`)
//! - Explicit `inspectedEpoch` enforced on `bot_coordinate` (`EXEC_EPOCH_REQUIRED`)
//! - Strict boolean `met` parsing rejects `"met": "true"` (`EXEC_EVAL_INVALID`)
//! - Multiple corrupt on-disk files preserve unique timestamped `.jsonb.corrupt.*` artifacts.

use crate::core::engine::AgentEngine;
use crate::core::executive_governance::{
    ExecutiveGovernanceEngine, IssueMandateRequest, IssueOrderRequest,
};
use crate::core::executive_governance_ops::{SubmitAssessmentRequest, SubmitOperationalPlanRequest};
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::IExecutiveDirectiveStore;
use crate::domain::memory::MemoryStore;
use crate::domain::types::autopilot_types::{DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID};
use crate::domain::types::executive_ledger_types::{CriterionEvaluation, ExecutiveAssessment};
use crate::domain::types::executive_mandate_types::{
    ExecutiveDisposition, OperationalPlan, OperationalPlanStatus,
};
use crate::domain::types::executive_types::{DirectiveWeight, ExecutiveCriterion};
use crate::domain::types::runtime::AgentConfig;
use crate::infrastructure::executive_directive_store::FileExecutiveDirectiveStore;
use crate::plumbing::executive_governance::{
    compute_assessment_content_digest, compute_plan_content_digest,
};
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_p4_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("heav3ns_exec_p4_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn make_p4_engine(ws: PathBuf) -> Arc<AgentEngine> {
    crate::ensure_core_runtime();
    let rt = crate::domain::interfaces::runtime_port::core_runtime();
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

#[test]
fn pass4_loaded_tampered_chain_locks_mutations_and_dispatch() {
    let ws = temp_p4_dir("tampered_load");
    let engine = make_p4_engine(ws.clone());
    let store = FileExecutiveDirectiveStore::open_for_workspace(&ws, None);
    let exec = ExecutiveGovernanceEngine::new(
        Arc::new(store),
        Arc::clone(engine.bot_roster()),
    );
    let _ = exec.inspect_directives(DEFAULT_CEO_BOT_ID, "Tamper load test", &[]);
    exec.issue_executive_order(
        DEFAULT_CEO_BOT_ID,
        IssueOrderRequest {
            id: Some("EO-TL-1".into()),
            weight: DirectiveWeight::Substantial,
            title: "Original".into(),
            mission_and_outcome: "Clean chain".into(),
            strategic_objectives: vec![],
            priority: "normal".into(),
            institutional_requirements: vec![],
            authority_and_responsibilities: vec![],
            constraints: vec![],
            prohibitions: vec![],
            required_deliverables: vec![],
            acceptance_criteria: vec![ExecutiveCriterion {
                id: "AC-1".into(),
                statement: "Done".into(),
                mandatory: true,
                verification_hint: None,
            }],
            reporting_and_escalation: String::new(),
            completion_conditions: String::new(),
            scope_domains: vec!["tl".into()],
            standing: false,
            supersedes_id: None,
            linked_commission_ids: vec![],
            mission_id: None,
            inspected_epoch: exec.current_epoch(),
        },
    )
    .expect("issue clean eo");

    // Tamper event chain on disk before reload!
    let mut forged = exec.snapshot();
    forged.events[0].chain_hash = "deadbeef_forged".into();
    let store_write = FileExecutiveDirectiveStore::open_for_workspace(&ws, None);
    store_write.save_snapshot(&forged).expect("save tampered");

    let reloaded = ExecutiveGovernanceEngine::new(
        Arc::new(FileExecutiveDirectiveStore::open_for_workspace(&ws, None)),
        Arc::clone(engine.bot_roster()),
    );
    let _ = reloaded.inspect_directives(DEFAULT_CEO_BOT_ID, "After tamper", &[]);
    let mut_err = reloaded
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-TL-2".into()),
                weight: DirectiveWeight::Substantial,
                title: "Should Fail".into(),
                mission_and_outcome: "Blocked".into(),
                strategic_objectives: vec![],
                priority: "normal".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec![],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Done".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["tl2".into()],
                standing: false,
                supersedes_id: None,
                linked_commission_ids: vec![],
                mission_id: None,
                inspected_epoch: reloaded.current_epoch(),
            },
        )
        .expect_err("must refuse appending to tampered chain");
    assert!(mut_err.contains("EXEC_LEDGER_INTEGRITY_COMPROMISED"));

    let disp_err = reloaded
        .validate_specialist_dispatch_gate("any-mission", true)
        .expect_err("dispatch must fail closed on compromised chain");
    assert!(disp_err.contains("EXEC_LEDGER_INTEGRITY_COMPROMISED"));

    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn pass4_plan_skip_closeout_forged_plan_assessment_and_strict_parsing() {
    let ws = temp_p4_dir("forged_and_strict");
    let engine = make_p4_engine(ws.clone());
    let ap = engine.autopilot();
    let exec = ap.executive_governance().expect("exec attached");

    let (mission, _) = ap
        .start_mission_governed(
            "Foundational zero-shortcut verification",
            Some(ws.to_string_lossy().to_string()),
            Some(4),
            Some(DirectiveWeight::Foundational),
        )
        .expect("start governed");

    // 1. Explicit inspectedEpoch REQUIRED on bot_coordinate!
    let ep_err = ap
        .dispatch_executive_coordinate_action(
            DEFAULT_CEO_BOT_ID,
            "ceo_deliberate",
            json!({
                "missionId": mission.id,
                "decision": "issue_order",
                "intendedOutcome": "Strict epoch",
                "governingDirectionSummary": "Check epoch",
                "delegationScope": "PM"
            })
            .as_object()
            .unwrap(),
        )
        .unwrap()
        .expect_err("missing inspectedEpoch must fail");
    assert!(ep_err.contains("EXEC_EPOCH_REQUIRED"));

    // 2. Strict boolean `met` parsing rejects string `"true"`!
    let bad_bool = ap
        .dispatch_executive_coordinate_action(
            DEFAULT_CEO_BOT_ID,
            "submit_executive_assessment",
            json!({
                "missionId": mission.id,
                "mandateId": "MANDATE-X",
                "mandateDigest": "abc",
                "disposition": "close",
                "summary": "bad bool",
                "criterionEvaluations": [{
                    "criterionId": "AC-1",
                    "met": "true",
                    "evidenceRef": "test:check"
                }]
            })
            .as_object()
            .unwrap(),
        )
        .unwrap()
        .expect_err("string met must fail");
    assert!(bad_bool.contains("EXEC_EVAL_INVALID"));

    // 3. Skipping PM Operational Plan and closing a Foundational mandate MUST fail closed!
    let _ = exec.inspect_directives(DEFAULT_CEO_BOT_ID, &mission.objective, &[]);
    let mandate = exec
        .issue_mandate(
            DEFAULT_CEO_BOT_ID,
            IssueMandateRequest {
                mission_id: mission.id.clone(),
                order_id: None,
                commission_ids: vec![],
                weight: DirectiveWeight::Foundational,
                intended_outcome: "Require approved PM plan".into(),
                priority: "p0".into(),
                constraints: vec![],
                prohibitions: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Approved plan exists".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                authority_boundaries: vec![],
                deliberation_id: None,
                target_pm_bot_id: None,
                requires_pm_plan_approval: None,
            },
        )
        .expect("mandate");
    let skip_plan_err = exec
        .submit_executive_assessment(
            DEFAULT_CEO_BOT_ID,
            SubmitAssessmentRequest {
                mission_id: mission.id.clone(),
                mandate_id: mandate.id.clone(),
                mandate_digest: mandate.mandate_digest.clone(),
                criterion_evaluations: vec![CriterionEvaluation {
                    criterion_id: "AC-1".into(),
                    met: true,
                    evidence_ref: "test:skipped_plan".into(),
                    verification_note: "tried skipping PM".into(),
                }],
                disposition: ExecutiveDisposition::Close,
                unresolved_risks: vec![],
                deviations: vec![],
                continuity_notes: String::new(),
                resulting_amendment_ids: vec![],
                founder_waiver_note: None,
                summary: "Skipped PM".into(),
            },
        )
        .expect_err("close without approved plan must fail");
    assert!(skip_plan_err.contains("EXEC_CLOSE_WITHOUT_APPROVED_PLAN"));

    // 4. Forged Approved OperationalPlan (no ceo_approve event) & forged Assessment caught!
    let forged_plan_digest = compute_plan_content_digest(
        "OPLAN-FORGED-1",
        &mandate.id,
        &mandate.mandate_digest,
        "Forged approval",
        &["Work".into()],
        &["AC-1".into()],
        &[],
    );
    let forged_ass_digest = compute_assessment_content_digest(
        "ASSESS-FORGED-1",
        &mandate.id,
        &mandate.mandate_digest,
        "Close",
        "Forged close",
    );
    {
        let mut st = crate::plumbing::hash_and_math::lock_unpoison(&exec.state);
        st.operational_plans.push(OperationalPlan {
            id: "OPLAN-FORGED-1".into(),
            mission_id: mission.id.clone(),
            mandate_id: mandate.id.clone(),
            mandate_digest: mandate.mandate_digest.clone(),
            order_id: None,
            order_version: None,
            author_bot_id: DEFAULT_PM_BOT_ID.into(),
            restated_objective: "Forged approval".into(),
            preserved_criteria_ids: vec!["AC-1".into()],
            preserved_constraint_ids: vec![],
            workstreams: vec!["Work".into()],
            dependencies: vec![],
            assumptions: vec![],
            risks: vec![],
            escalations: vec![],
            status: OperationalPlanStatus::Approved,
            review_feedback: None,
            reviewed_by_bot_id: Some(DEFAULT_CEO_BOT_ID.into()),
            content_digest: forged_plan_digest,
            created_at_ms: 0,
            updated_at_ms: 0,
        });
        st.assessments.push(ExecutiveAssessment {
            id: "ASSESS-FORGED-1".into(),
            mission_id: mission.id.clone(),
            mandate_id: mandate.id.clone(),
            mandate_digest: mandate.mandate_digest.clone(),
            assessor_bot_id: DEFAULT_CEO_BOT_ID.into(),
            criterion_evaluations: vec![],
            disposition: ExecutiveDisposition::Close,
            unresolved_risks: vec![],
            deviations: vec![],
            continuity_notes: String::new(),
            resulting_amendment_ids: vec![],
            founder_waiver_note: None,
            summary: "Forged close".into(),
            content_digest: forged_ass_digest,
            created_at_ms: 0,
        });
    }
    let audit = exec.verify_ledger_integrity();
    let disc = audit["discrepancies"].to_string();
    assert_eq!(audit["healthy"], json!(false));
    assert!(disc.contains("EXEC_FORGED_PLAN_APPROVAL:OPLAN-FORGED-1"), "got: {disc}");
    assert!(disc.contains("EXEC_FORGED_ENTITY_WITHOUT_EVENT:OPLAN-FORGED-1"), "got: {disc}");
    assert!(disc.contains("EXEC_FORGED_ENTITY_WITHOUT_EVENT:ASSESS-FORGED-1"), "got: {disc}");

    // 5. Multiple corrupt files preserve UNIQUE timestamped quarantine artifacts!
    let ws2 = temp_p4_dir("multi_corrupt");
    let dir2 = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws2).join("bots");
    fs::create_dir_all(&dir2).unwrap();
    let store2 = FileExecutiveDirectiveStore::open_for_workspace(&ws2, None);
    fs::write(dir2.join("executive_directives.jsonb"), b"corrupt-1").unwrap();
    assert!(store2.load_snapshot().1);
    fs::write(dir2.join("executive_directives.jsonb"), b"corrupt-2").unwrap();
    assert!(store2.load_snapshot().1);
    let corrupt_count = fs::read_dir(&dir2)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains("executive_directives.jsonb.corrupt"))
        .count();
    assert_eq!(corrupt_count, 2, "must preserve BOTH corrupt forensic snapshots");
    assert!(!ws2.join(".heav3ns").exists());

    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&ws2);
}

#[test]
fn pass4_pm_plan_revision_on_closed_mandate_denied() {
    let ws = temp_p4_dir("rev_closed");
    let engine = make_p4_engine(ws.clone());
    let exec = engine.autopilot().executive_governance().unwrap();
    let mandate = exec
        .issue_mandate(
            DEFAULT_CEO_BOT_ID,
            IssueMandateRequest {
                mission_id: "m-rev-closed".into(),
                order_id: None,
                commission_ids: vec![],
                weight: DirectiveWeight::Foundational,
                intended_outcome: "Close then try revision".into(),
                priority: "normal".into(),
                constraints: vec![],
                prohibitions: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Plan reviewed".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                authority_boundaries: vec![],
                deliberation_id: None,
                target_pm_bot_id: None,
                requires_pm_plan_approval: None,
            },
        )
        .expect("mandate");
    let plan = exec
        .submit_operational_plan(
            DEFAULT_PM_BOT_ID,
            SubmitOperationalPlanRequest {
                mission_id: "m-rev-closed".into(),
                mandate_id: mandate.id.clone(),
                mandate_digest: mandate.mandate_digest.clone(),
                restated_objective: "Execute".into(),
                preserved_criteria_ids: vec!["AC-1".into()],
                preserved_constraint_ids: vec![],
                workstreams: vec!["Work".into()],
                dependencies: vec![],
                assumptions: vec![],
                risks: vec![],
                escalations: vec![],
            },
        )
        .expect("plan");
    // Founder closes with explicit waiver (making mandate inactive).
    exec.submit_executive_assessment(
        "studio-main",
        SubmitAssessmentRequest {
            mission_id: "m-rev-closed".into(),
            mandate_id: mandate.id.clone(),
            mandate_digest: mandate.mandate_digest.clone(),
            criterion_evaluations: vec![CriterionEvaluation {
                criterion_id: "AC-1".into(),
                met: false,
                evidence_ref: "manual:waived".into(),
                verification_note: "waived".into(),
            }],
            disposition: ExecutiveDisposition::Close,
            unresolved_risks: vec![],
            deviations: vec![],
            continuity_notes: String::new(),
            resulting_amendment_ids: vec![],
            founder_waiver_note: Some("Founder closed early".into()),
            summary: "Closed early".into(),
        },
    )
    .expect("founder close");

    let rev_err = exec
        .review_operational_plan(DEFAULT_CEO_BOT_ID, &plan.id, false, "revise closed mandate")
        .expect_err("cannot request revision on closed mandate");
    assert!(rev_err.contains("EXEC_MANDATE_NOT_ACTIVE"));
    let _ = fs::remove_dir_all(&ws);
}
