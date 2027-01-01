// [LAYER: CORE]
//! Adversarial & End-to-End Verification Suite for the GEN-3 Executive Authority Commission:
//! - Separation of powers (`EXEC_AUTHORITY_CEO_ONLY`, `EXEC_AUTHORITY_PM_ONLY`, `EXEC_LAW_IMPERSONATION_DENIED`)
//! - Informed authoring (`EXEC_DIRECTIVES_NOT_INSPECTED`, `EXEC_DIRECTIVES_INSPECTION_STALE`)
//! - Anti-bureaucracy proportionality (`EXEC_DISPROPORTIONATE_COMMISSION`)
//! - Conflict & supersession-cycle detection (`EXEC_DIRECTIVE_CONFLICT`, `EXEC_SUPERSESSION_CYCLE`)
//! - Mandate fidelity & PM interpretation review gate (`PM_MANDATE_DRIFT_DENIED`, `PM_INTERPRETATION_REVIEW_REQUIRED`)
//! - Side-door bypass prevention (`handoff_job` blocked identically to `pm_handoff`)
//! - Amendment stale propagation (`EXEC_MANDATE_VERSION_STALE`, `EXEC_PLAN_STALE`)
//! - Closeout integrity (`ExecutiveAssessment` required; `Close` denied on unmet/un-evidenced criteria)
//! - Tamper-evident hash chain verification & disk crash-restart persistence.

use crate::core::autopilot_orchestrator::{MissionJobSettlement, MissionSettlementEffect, PmHandoffRequest};
use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::executive_governance::{
    DeliberationRequest, IssueCommissionRequest, IssueMandateRequest, IssueOrderRequest,
};
use crate::core::executive_governance_ops::{SubmitAssessmentRequest, SubmitOperationalPlanRequest};
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::IExecutiveDirectiveStore;
use crate::domain::memory::MemoryStore;
use crate::domain::types::autopilot_types::{
    AutopilotMissionStatus, DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID,
};
use crate::domain::types::executive_ledger_types::CriterionEvaluation;
use crate::domain::types::executive_mandate_types::{ExecutiveDisposition, OperationalPlanStatus};
use crate::domain::types::executive_types::{
    CommissionCadence, DeliberationDecision, DirectiveStatus, DirectiveWeight, ExecutiveCriterion,
};
use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::executive_governance::{
    classify_directive_weight, detect_directive_conflicts, detect_supersession_cycle,
    is_impersonating_executive_law_id, DirectiveConflictProbe,
};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_exec_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("heav3ns_exec_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn make_exec_engine(ws: PathBuf) -> Arc<AgentEngine> {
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

async fn coord(
    engine: &AgentEngine,
    ws: &std::path::Path,
    call_id: &str,
    args: Value,
) -> (bool, Value, Option<String>) {
    let rec = engine
        .tools
        .execute_single(
            &ScheduledToolCall {
                id: call_id.to_string(),
                name: "bot_coordinate".to_string(),
                args,
            },
            ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    (rec.success, rec.output, rec.error)
}

#[test]
fn plumbing_proportionality_conflicts_cycles_and_impersonation() {
    let (w_routine, _) = classify_directive_weight("Fix minor typo in comment", &[], false);
    assert_eq!(w_routine, "routine");
    let (w_found, _) = classify_directive_weight(
        "Foundational governance separation of powers and security model redesign",
        &["DOMAIN".into(), "CORE".into(), "INFRASTRUCTURE".into()],
        false,
    );
    assert_eq!(w_found, "foundational");

    // Supersession cycle detection: A -> B already exists; adding B -> A must fail!
    let edges = vec![("EO-2".to_string(), "EO-1".to_string())];
    assert!(detect_supersession_cycle(&edges, "EO-1", "EO-2"));
    assert!(detect_supersession_cycle(&edges, "EO-3", "EO-3"));
    assert!(!detect_supersession_cycle(&edges, "EO-3", "EO-2"));

    // Polarity conflict detection
    let reqs = vec!["Allow direct specialist chat messages across tenants".to_string()];
    let prohs = vec!["Forbid direct specialist chat messages across tenants".to_string()];
    let domains = vec!["orchestration".to_string()];
    let probe = DirectiveConflictProbe {
        id: "COMM-0001",
        title: "Stream Isolation",
        scope_domains: &domains,
        required_actions: &[],
        prohibitions: &prohs,
    };
    let conflicts = detect_directive_conflicts(
        "COMM-0002",
        "Fast Messaging",
        &domains,
        &reqs,
        &[],
        None,
        None,
        &[probe],
    );
    assert!(
        conflicts.iter().any(|c| c.kind == "requirement_vs_prohibition"),
        "expected polarity conflict, got: {conflicts:?}"
    );

    // Impersonation prefix guard
    assert!(is_impersonating_executive_law_id("EO-001"));
    assert!(is_impersonating_executive_law_id("comm-security"));
    assert!(is_impersonating_executive_law_id("COMMISSION-9"));
    assert!(is_impersonating_executive_law_id("MANDATE-X"));
    assert!(!is_impersonating_executive_law_id("ADR-099"));
    assert!(!is_impersonating_executive_law_id("DOC-STD-01"));
}

#[tokio::test]
async fn separation_of_powers_inspection_gate_and_proportionality_enforced() {
    let ws = temp_exec_dir("auth_gates");
    let engine = make_exec_engine(ws.clone());
    let pool = BotRuntimePool::new(Arc::clone(&engine));
    let ceo = pool.engine_for_bot(&engine.bot_roster().get_bot(DEFAULT_CEO_BOT_ID).unwrap());
    let pm = pool.engine_for_bot(&engine.bot_roster().get_bot(DEFAULT_PM_BOT_ID).unwrap());
    let spec = pool.engine_for_bot(&engine.bot_roster().get_bot("code-architect").unwrap());
    let exec = engine.autopilot().executive_governance().expect("exec engine attached");

    // 1. PM and Specialist CANNOT issue Executive Orders or Commissions.
    let pm_err = exec
        .issue_executive_order(
            DEFAULT_PM_BOT_ID,
            IssueOrderRequest {
                id: None,
                weight: DirectiveWeight::Substantial,
                title: "PM rogue order".into(),
                mission_and_outcome: "Take over executive intent".into(),
                strategic_objectives: vec![],
                priority: "high".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec![],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "done".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["core".into()],
                standing: false,
                supersedes_id: None,
                linked_commission_ids: vec![],
                mission_id: None,
                inspected_epoch: 0,
            },
        )
        .expect_err("PM must not issue EO");
    assert!(pm_err.contains("EXEC_AUTHORITY_CEO_ONLY"));

    let (ok_imp, _, err_imp) = coord(
        &pm,
        &ws,
        "pm-imp",
        json!({ "action": "pm_codify_law", "lawId": "EO-999", "lawText": "Fake executive order" }),
    )
    .await;
    assert!(!ok_imp);
    assert!(err_imp.as_deref().unwrap_or("").contains("EXEC_LAW_IMPERSONATION_DENIED"));

    // 2. CEO CANNOT author directives before inspecting existing directives!
    let blind_err = exec
        .issue_commission(
            DEFAULT_CEO_BOT_ID,
            IssueCommissionRequest {
                id: None,
                cadence: CommissionCadence::Standing,
                weight: DirectiveWeight::Foundational,
                title: "Blind Commission".into(),
                operational_responsibilities: vec![],
                required_methodologies: vec![],
                quality_standards: vec![],
                technical_requirements: vec![],
                verification_obligations: vec![],
                authority_boundaries: vec![],
                prohibitions: vec![],
                failure_handling: String::new(),
                reporting_expectations: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["governance".into()],
                justification: None,
                supersedes_id: None,
                inspected_epoch: 0,
            },
        )
        .expect_err("must inspect directives first");
    assert!(blind_err.contains("EXEC_DIRECTIVES_NOT_INSPECTED"));

    // 3. After inspection, routine commission WITHOUT justification MUST be denied!
    let inspect = exec.inspect_directives(DEFAULT_CEO_BOT_ID, "Fix typo", &[]);
    let epoch = inspect["registryEpoch"].as_u64().unwrap();
    let trivial_err = exec
        .issue_commission(
            DEFAULT_CEO_BOT_ID,
            IssueCommissionRequest {
                id: None,
                cadence: CommissionCadence::Undertaking,
                weight: DirectiveWeight::Routine,
                title: "32-page Typo Commission".into(),
                operational_responsibilities: vec![],
                required_methodologies: vec![],
                quality_standards: vec![],
                technical_requirements: vec![],
                verification_obligations: vec![],
                authority_boundaries: vec![],
                prohibitions: vec![],
                failure_handling: String::new(),
                reporting_expectations: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec![],
                justification: None,
                supersedes_id: None,
                inspected_epoch: epoch,
            },
        )
        .expect_err("routine commission without justification must fail");
    assert!(trivial_err.contains("EXEC_DISPROPORTIONATE_COMMISSION"));

    // 4. Specialist cannot submit Operational Plan or review it.
    let (ok_sp, _, err_sp) = coord(
        &spec,
        &ws,
        "sp-plan",
        json!({ "action": "pm_submit_operational_plan", "mandateId": "M-1", "mandateDigest": "abc", "restatedObjective": "x", "workstreams": ["w"] }),
    )
    .await;
    assert!(!ok_sp);
    assert!(err_sp.as_deref().unwrap_or("").contains("EXEC_AUTHORITY_PM_ONLY"));

    let (ok_ceo_ok, _, _) = coord(&ceo, &ws, "ceo-stat", json!({ "action": "executive_status" })).await;
    assert!(ok_ceo_ok);
    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn full_governed_lifecycle_drift_guard_amendment_stale_and_honest_closeout() {
    let ws = temp_exec_dir("full_lifecycle");
    let engine = make_exec_engine(ws.clone());
    let pool = BotRuntimePool::new(Arc::clone(&engine));
    let pm = pool.engine_for_bot(&engine.bot_roster().get_bot(DEFAULT_PM_BOT_ID).unwrap());
    let ap = engine.autopilot();
    let exec = ap.executive_governance().expect("exec engine attached");

    // Start governed mission — enforcement locked ON from tick 0!
    let (mission, _) = ap
        .start_mission_governed(
            "Foundational GEN-3 executive governance rollout",
            Some(ws.to_string_lossy().to_string()),
            Some(4),
            Some(DirectiveWeight::Foundational),
        )
        .expect("start governed mission");

    // Specialist dispatch MUST fail before Mandate exists!
    let pre_mandate_err = ap
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: "code-architect".into(),
                title: "Premature work".into(),
                prompt: "Do work without mandate".into(),
                owned_files: vec!["src/core/x.rs".into()],
                non_goals: vec![],
                acceptance_criteria: vec!["builds".into()],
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
        .expect_err("must block specialist without mandate");
    assert!(pre_mandate_err.contains("EXEC_MANDATE_REQUIRED_FOR_MISSION"));

    // Side-door `handoff_job` MUST also be blocked!
    let (ok_side, _, err_side) = coord(
        &pm,
        &ws,
        "side-door",
        json!({
            "action": "handoff_job",
            "targetBotId": "code-architect",
            "title": "Bypass attempt",
            "prompt": "Try bypassing executive gate",
            "missionId": mission.id,
            "files": ["src/core/x.rs"]
        }),
    )
    .await;
    assert!(!ok_side);
    assert!(err_side.as_deref().unwrap_or("").contains("EXEC_MANDATE_REQUIRED_FOR_MISSION"));

    // Phase B: CEO inspects directives
    let insp = exec.inspect_directives(DEFAULT_CEO_BOT_ID, &mission.objective, &["CORE".into()]);
    let ep0 = insp["registryEpoch"].as_u64().unwrap();

    // Phase C: CEO deliberates + authors Standing Commission + Executive Order
    let delib = exec
        .record_deliberation(
            DEFAULT_CEO_BOT_ID,
            DeliberationRequest {
                mission_id: mission.id.clone(),
                registry_epoch_inspected: ep0,
                weight: DirectiveWeight::Foundational,
                intended_outcome: "Enforce real executive command chain".into(),
                governing_direction_summary: "Author standing commission and rollout EO".into(),
                existing_directives_sufficient: false,
                conflicts_or_gaps: vec!["Missing EO/Commission schemas".into()],
                new_direction_needed: true,
                authority_and_constraints: vec!["Zero I/O in domain".into()],
                delegation_scope: "PM decomposes operational plan; specialists execute".into(),
                decision: DeliberationDecision::IssueBoth,
                cited_directive_ids: vec![],
            },
        )
        .expect("deliberate");
    let comm = exec
        .issue_commission(
            DEFAULT_CEO_BOT_ID,
            IssueCommissionRequest {
                id: Some("COMM-EXEC-01".into()),
                cadence: CommissionCadence::Standing,
                weight: DirectiveWeight::Foundational,
                title: "GEN-3 Executive Authority Commission".into(),
                operational_responsibilities: vec!["Maintain coherent executive direction".into()],
                required_methodologies: vec!["Evidence-bound verification".into()],
                quality_standards: vec!["Tier-1 Optimal < 800 lines".into()],
                technical_requirements: vec!["SHA-256 content digests".into()],
                verification_obligations: vec!["Independent Arbiter signoff".into()],
                authority_boundaries: vec!["PM may not override EO objectives".into()],
                prohibitions: vec!["Never fake completion without assessment".into()],
                failure_handling: "Escalate conflicts".into(),
                reporting_expectations: "Evidence-backed".into(),
                completion_conditions: "Standing".into(),
                scope_domains: vec!["governance".into()],
                justification: Some("Foundational standing governance".into()),
                supersedes_id: None,
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect("issue standing commission");
    let order = exec
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-001".into()),
                weight: DirectiveWeight::Foundational,
                title: "Implement Executive Governance Layer".into(),
                mission_and_outcome: "Deliver verified EO/Commission/Plan/Assessment engine".into(),
                strategic_objectives: vec!["Fail-closed authority separation".into()],
                priority: "p0".into(),
                institutional_requirements: vec!["Zero Joyzoning regressions".into()],
                authority_and_responsibilities: vec!["CEO owns direction; PM owns plans".into()],
                constraints: vec!["Preserve existing Arbiter bookends".into()],
                prohibitions: vec!["Do not allow silent mandate drift".into()],
                required_deliverables: vec!["Engine + tests".into()],
                acceptance_criteria: vec![
                    ExecutiveCriterion {
                        id: "AC-1".into(),
                        statement: "Mandate lineage stamped on specialist jobs".into(),
                        mandatory: true,
                        verification_hint: None,
                    },
                    ExecutiveCriterion {
                        id: "AC-2".into(),
                        statement: "Closeout requires evidence-backed ExecutiveAssessment".into(),
                        mandatory: true,
                        verification_hint: None,
                    },
                ],
                reporting_and_escalation: "Escalate MandateConflict".into(),
                completion_conditions: "All mandatory criteria verified".into(),
                scope_domains: vec!["governance".into()],
                standing: false,
                supersedes_id: None,
                linked_commission_ids: vec![comm.id.clone()],
                mission_id: Some(mission.id.clone()),
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect("issue order");

    // Phase D: CEO issues Mandate v1
    let mandate = exec
        .issue_mandate(
            DEFAULT_CEO_BOT_ID,
            IssueMandateRequest {
                mission_id: mission.id.clone(),
                order_id: Some(order.id.clone()),
                commission_ids: vec![comm.id.clone()],
                weight: DirectiveWeight::Foundational,
                intended_outcome: order.mission_and_outcome.clone(),
                priority: "p0".into(),
                constraints: vec![],
                prohibitions: vec![],
                acceptance_criteria: vec![],
                authority_boundaries: vec!["PM plans execution only".into()],
                deliberation_id: Some(delib.id),
                target_pm_bot_id: None,
                requires_pm_plan_approval: None,
            },
        )
        .expect("issue mandate");

    // Phase E1: PM tries silently dropping AC-2 -> MUST fail with PM_MANDATE_DRIFT_DENIED!
    let drift_err = exec
        .submit_operational_plan(
            DEFAULT_PM_BOT_ID,
            SubmitOperationalPlanRequest {
                mission_id: mission.id.clone(),
                mandate_id: mandate.id.clone(),
                mandate_digest: mandate.mandate_digest.clone(),
                restated_objective: "Deliver engine".into(),
                preserved_criteria_ids: vec!["AC-1".into()], // DROPPED AC-2!
                preserved_constraint_ids: mandate.constraint_ids.clone(),
                workstreams: vec!["Core engine".into()],
                dependencies: vec![],
                assumptions: vec![],
                risks: vec![],
                escalations: vec![],
            },
        )
        .expect_err("PM silently dropping AC-2 must fail");
    assert!(drift_err.contains("PM_MANDATE_DRIFT_DENIED"));

    // Phase E2: PM submits faithful Operational Plan -> PendingExecutiveReview blocks dispatch!
    let plan = exec
        .submit_operational_plan(
            DEFAULT_PM_BOT_ID,
            SubmitOperationalPlanRequest {
                mission_id: mission.id.clone(),
                mandate_id: mandate.id.clone(),
                mandate_digest: mandate.mandate_digest.clone(),
                restated_objective: "Deliver verified EO/Commission/Plan/Assessment engine".into(),
                preserved_criteria_ids: vec!["AC-1".into(), "AC-2".into()],
                preserved_constraint_ids: mandate.constraint_ids.clone(),
                workstreams: vec!["Core engine".into(), "Tests".into()],
                dependencies: vec![],
                assumptions: vec![],
                risks: vec![],
                escalations: vec![],
            },
        )
        .expect("faithful plan accepted for review");
    assert_eq!(plan.status, OperationalPlanStatus::PendingExecutiveReview);

    let unapproved_err = exec
        .validate_specialist_dispatch_gate(&mission.id, true)
        .expect_err("unapproved plan must block specialist");
    assert!(unapproved_err.contains("PM_INTERPRETATION_REVIEW_REQUIRED"));

    // CEO approves plan -> Specialist dispatch now SUCCEEDS with full traceable lineage!
    let approved = exec
        .review_operational_plan(DEFAULT_CEO_BOT_ID, &plan.id, true, "Aligned with intent.")
        .expect("CEO approves plan");
    assert_eq!(approved.status, OperationalPlanStatus::Approved);

    let spec_job = ap
        .pm_handoff(
            DEFAULT_PM_BOT_ID,
            PmHandoffRequest {
                target_bot_id: "code-architect".into(),
                title: "Implement core governance".into(),
                prompt: "Implement within scope".into(),
                owned_files: vec!["src/core/exec_demo.rs".into()],
                non_goals: vec![],
                acceptance_criteria: vec!["AC-1 and AC-2 verified".into()],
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
        .expect("approved specialist handoff succeeds");
    let lin = spec_job.data.get("executiveLineage").expect("lineage stamped on job");
    assert_eq!(lin["mandateId"], json!(mandate.id));
    assert_eq!(lin["executiveOrderId"], json!(order.id));
    assert_eq!(lin["operationalPlanId"], json!(plan.id));

    // Closeout WITHOUT ExecutiveAssessment MUST FAIL CLOSED (never fake Completed)!
    let eff = ap.on_mission_job_settled(MissionJobSettlement {
        mission_id: &mission.id,
        job_id: "fake-closeout-job",
        bot_id: DEFAULT_CEO_BOT_ID,
        is_ceo_closeout: true,
        is_arbiter_gate: false,
        arbiter_slot: None,
        succeeded: true,
        err: None,
        reply: "Looks great, ship it!",
    });
    assert!(matches!(eff, MissionSettlementEffect::EscalationRaised(_)));
    let still_open = ap
        .snapshot()
        .missions
        .into_iter()
        .find(|m| m.id == mission.id)
        .unwrap();
    assert_ne!(still_open.status, AutopilotMissionStatus::Completed);

    // Mid-mission amendment invalidates stale mandate & blocks new specialist dispatch!
    let (_order_v2, stale_mids) = exec
        .amend_executive_order(
            DEFAULT_CEO_BOT_ID,
            &order.id,
            None,
            Some("p0-urgent".into()),
            None,
            None,
            None,
            "Tightened priority",
        )
        .expect("amend EO");
    assert!(stale_mids.contains(&mission.id));
    let stale_err = exec
        .validate_specialist_dispatch_gate(&mission.id, true)
        .expect_err("stale mandate must fail closed");
    assert!(stale_err.contains("EXEC_MANDATE_VERSION_STALE"));

    // Re-issue Mandate v2 + faithful Plan v2 + CEO approval
    let m2 = exec
        .issue_mandate(
            DEFAULT_CEO_BOT_ID,
            IssueMandateRequest {
                mission_id: mission.id.clone(),
                order_id: Some(order.id.clone()),
                commission_ids: vec![comm.id.clone()],
                weight: DirectiveWeight::Foundational,
                intended_outcome: order.mission_and_outcome.clone(),
                priority: "p0-urgent".into(),
                constraints: vec![],
                prohibitions: vec![],
                acceptance_criteria: vec![],
                authority_boundaries: vec![],
                deliberation_id: None,
                target_pm_bot_id: None,
                requires_pm_plan_approval: None,
            },
        )
        .expect("reissue mandate v2");
    let p2 = exec
        .submit_operational_plan(
            DEFAULT_PM_BOT_ID,
            SubmitOperationalPlanRequest {
                mission_id: mission.id.clone(),
                mandate_id: m2.id.clone(),
                mandate_digest: m2.mandate_digest.clone(),
                restated_objective: "Re-aligned under EO v2".into(),
                preserved_criteria_ids: vec!["AC-1".into(), "AC-2".into()],
                preserved_constraint_ids: m2.constraint_ids.clone(),
                workstreams: vec!["Finalize".into()],
                dependencies: vec![],
                assumptions: vec![],
                risks: vec![],
                escalations: vec![],
            },
        )
        .expect("plan v2");
    exec.review_operational_plan(DEFAULT_CEO_BOT_ID, &p2.id, true, "Approved v2")
        .expect("approve v2");

    // Assessment trying to Close with unmet AC-2 MUST be denied!
    let deny_close = exec
        .submit_executive_assessment(
            DEFAULT_CEO_BOT_ID,
            SubmitAssessmentRequest {
                mission_id: mission.id.clone(),
                mandate_id: m2.id.clone(),
                mandate_digest: m2.mandate_digest.clone(),
                criterion_evaluations: vec![
                    CriterionEvaluation {
                        criterion_id: "AC-1".into(),
                        met: true,
                        evidence_ref: "test:lineage".into(),
                        verification_note: "passed".into(),
                    },
                    CriterionEvaluation {
                        criterion_id: "AC-2".into(),
                        met: false,
                        evidence_ref: "test:closeout".into(),
                        verification_note: "pending".into(),
                    },
                ],
                disposition: ExecutiveDisposition::Close,
                unresolved_risks: vec![],
                deviations: vec![],
                continuity_notes: String::new(),
                resulting_amendment_ids: vec![],
                founder_waiver_note: None,
                summary: "Premature close attempt".into(),
            },
        )
        .expect_err("Close with unmet mandatory criterion must fail");
    assert!(deny_close.contains("EXEC_ASSESSMENT_CLOSE_DENIED"));

    // Honest evidence-backed Close succeeds, closes non-standing EO, keeps standing Commission Active!
    let ass = exec
        .submit_executive_assessment(
            DEFAULT_CEO_BOT_ID,
            SubmitAssessmentRequest {
                mission_id: mission.id.clone(),
                mandate_id: m2.id.clone(),
                mandate_digest: m2.mandate_digest.clone(),
                criterion_evaluations: vec![
                    CriterionEvaluation {
                        criterion_id: "AC-1".into(),
                        met: true,
                        evidence_ref: "test:lineage".into(),
                        verification_note: "verified on job payload".into(),
                    },
                    CriterionEvaluation {
                        criterion_id: "AC-2".into(),
                        met: true,
                        evidence_ref: "test:closeout_gate".into(),
                        verification_note: "verified fail-closed".into(),
                    },
                ],
                disposition: ExecutiveDisposition::Close,
                unresolved_risks: vec![],
                deviations: vec![],
                continuity_notes: "Standing commission retained for future missions.".into(),
                resulting_amendment_ids: vec![],
                founder_waiver_note: None,
                summary: "All criteria satisfied with evidence.".into(),
            },
        )
        .expect("close assessment");
    assert_eq!(ass.disposition, ExecutiveDisposition::Close);

    // Check continuity & hash chain integrity + disk reload persistence!
    let snap = exec.snapshot();
    assert_eq!(
        snap.orders.iter().find(|o| o.id == order.id).unwrap().status,
        DirectiveStatus::Closed
    );
    assert_eq!(
        snap.commissions.iter().find(|c| c.id == comm.id).unwrap().status,
        DirectiveStatus::Active
    );
    let audit = exec.verify_ledger_integrity();
    assert_eq!(audit["healthy"], json!(true), "audit={audit}");

    // Reload from disk and verify hash chain survives restart!
    let reloaded_store = crate::infrastructure::executive_directive_store::FileExecutiveDirectiveStore::open_for_workspace(&ws, None);
    let (reloaded, quarantined) = reloaded_store.load_snapshot();
    assert!(!quarantined);
    assert_eq!(reloaded.ledger_chain_hash, snap.ledger_chain_hash);
    assert_eq!(reloaded.assessments.len(), 1);
    let _ = fs::remove_dir_all(&ws);
}

