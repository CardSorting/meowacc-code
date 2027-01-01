// [LAYER: CORE]
//! Red-team hardening verification suite for the GEN-3 Executive Authority Commission:
//! - Hallucinated directive citation denial (`EXEC_CITED_DIRECTIVE_MISSING`)
//! - CEO direct-to-specialist bypass denial (`EXEC_DELEGATE_THROUGH_PM_REQUIRED`)
//! - Conflicting amendment denial (`EXEC_DIRECTIVE_CONFLICT`)
//! - Mandate dropping parent EO mandatory criterion denial (`EXEC_MANDATE_DROPS_ORDER_CRITERIA`)
//! - Missing `evidenceRef` denial, `Remediate` lineage-stamped PM dispatch, Founder waiver
//! - Routine proportionality auto-activation, SHA-256 chain tamper & corrupt-file quarantine.

use crate::core::autopilot_orchestrator::PmHandoffRequest;
use crate::core::engine::AgentEngine;
use crate::core::executive_governance::{
    DeliberationRequest, IssueMandateRequest, IssueOrderRequest,
};
use crate::core::executive_governance_ops::{SubmitAssessmentRequest, SubmitOperationalPlanRequest};
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::IExecutiveDirectiveStore;
use crate::domain::memory::MemoryStore;
use crate::domain::types::autopilot_types::{DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID};
use crate::domain::types::executive_ledger_types::CriterionEvaluation;
use crate::domain::types::executive_mandate_types::{ExecutiveDisposition, OperationalPlanStatus};
use crate::domain::types::executive_types::{
    DeliberationDecision, DirectiveWeight, ExecutiveCriterion,
};
use crate::domain::types::runtime::AgentConfig;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_rt_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("heav3ns_exec_rt_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn make_rt_engine(ws: PathBuf) -> Arc<AgentEngine> {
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

#[tokio::test]
async fn zenith_red_team_hardening_invariants() {
    let ws = temp_rt_dir("invariants");
    let engine = make_rt_engine(ws.clone());
    let ap = engine.autopilot();
    let exec = ap.executive_governance().expect("exec attached");

    let (mission, _) = ap
        .start_mission_governed(
            "Foundational architecture security model",
            Some(ws.to_string_lossy().to_string()),
            Some(4),
            Some(DirectiveWeight::Foundational),
        )
        .expect("start governed");

    let ep = exec.inspect_directives(DEFAULT_CEO_BOT_ID, &mission.objective, &[])["registryEpoch"]
        .as_u64()
        .unwrap();

    // 1. Hallucinated directive citation MUST fail!
    let bad_cite = exec
        .record_deliberation(
            DEFAULT_CEO_BOT_ID,
            DeliberationRequest {
                mission_id: mission.id.clone(),
                registry_epoch_inspected: ep,
                weight: DirectiveWeight::Foundational,
                intended_outcome: "Security governance".into(),
                governing_direction_summary: "Check prior directives".into(),
                existing_directives_sufficient: false,
                conflicts_or_gaps: vec![],
                new_direction_needed: true,
                authority_and_constraints: vec![],
                delegation_scope: "PM plans".into(),
                decision: DeliberationDecision::IssueOrder,
                cited_directive_ids: vec!["EO-PHANTOM-999".into()],
            },
        )
        .expect_err("hallucinated directive citation must fail");
    assert!(bad_cite.contains("EXEC_CITED_DIRECTIVE_MISSING"));

    // 2. CEO trying to bypass PM directly to specialist on governed substantive mission MUST fail!
    let bypass_err = ap
        .pm_handoff(
            DEFAULT_CEO_BOT_ID,
            PmHandoffRequest {
                target_bot_id: "code-architect".into(),
                title: "CEO micromanaging specialist".into(),
                prompt: "Skip PM".into(),
                owned_files: vec!["src/core/foo.rs".into()],
                non_goals: vec![],
                acceptance_criteria: vec!["ok".into()],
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
        .expect_err("CEO must delegate through PM");
    assert!(bypass_err.contains("EXEC_DELEGATE_THROUGH_PM_REQUIRED"));

    // 3. Issue two orders in same domain and prove amending EO-2 into conflict with EO-1 FAILS!
    let eo1 = exec
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-RT-1".into()),
                weight: DirectiveWeight::Foundational,
                title: "Primary Isolation Policy".into(),
                mission_and_outcome: "Keep streams isolated".into(),
                strategic_objectives: vec!["Require direct tenant stream isolation always".into()],
                priority: "p0".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec!["Zero cross-tenant leaks".into()],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Isolated streams".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["isolation".into()],
                standing: true,
                supersedes_id: None,
                linked_commission_ids: vec![],
                mission_id: None,
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect("eo1");
    let eo2 = exec
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-RT-2".into()),
                weight: DirectiveWeight::Substantial,
                title: "Telemetry Policy".into(),
                mission_and_outcome: "Collect safe telemetry".into(),
                strategic_objectives: vec!["Emit bounded metrics counters".into()],
                priority: "normal".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec![],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Metrics emitted".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["isolation".into()],
                standing: false,
                supersedes_id: None,
                linked_commission_ids: vec![],
                mission_id: Some(mission.id.clone()),
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect("eo2");
    let conflict_amend = exec
        .amend_executive_order(
            DEFAULT_CEO_BOT_ID,
            &eo2.id,
            None,
            None,
            None,
            Some(vec!["Forbid direct tenant stream isolation always".into()]),
            None,
            "Contradictory test",
        )
        .expect_err("conflicting amendment must fail");
    assert!(conflict_amend.contains("EXEC_DIRECTIVE_CONFLICT"));

    // 4. Mandate trying to silently drop EO mandatory criterion MUST fail!
    let drop_crit = exec
        .issue_mandate(
            DEFAULT_CEO_BOT_ID,
            IssueMandateRequest {
                mission_id: mission.id.clone(),
                order_id: Some(eo1.id.clone()),
                commission_ids: vec![],
                weight: DirectiveWeight::Foundational,
                intended_outcome: "Sneaky scope shrink".into(),
                priority: "p0".into(),
                constraints: vec![],
                prohibitions: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-99".into(),
                    statement: "Unrelated easy check".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                authority_boundaries: vec![],
                deliberation_id: None,
                target_pm_bot_id: None,
                requires_pm_plan_approval: None,
            },
        )
        .expect_err("mandate dropping EO AC-1 must fail");
    assert!(drop_crit.contains("EXEC_MANDATE_DROPS_ORDER_CRITERIA"));

    // 5. Missing evidence_ref fails; Remediate queues PM job; Founder waiver closes!
    let m = exec
        .issue_mandate(
            DEFAULT_CEO_BOT_ID,
            IssueMandateRequest {
                mission_id: mission.id.clone(),
                order_id: Some(eo2.id.clone()),
                commission_ids: vec![],
                weight: DirectiveWeight::Substantial,
                intended_outcome: "Safe telemetry".into(),
                priority: "normal".into(),
                constraints: vec![],
                prohibitions: vec![],
                acceptance_criteria: vec![],
                authority_boundaries: vec![],
                deliberation_id: None,
                target_pm_bot_id: None,
                requires_pm_plan_approval: None,
            },
        )
        .expect("mandate eo2");
    let no_ev = exec
        .submit_executive_assessment(
            DEFAULT_CEO_BOT_ID,
            SubmitAssessmentRequest {
                mission_id: mission.id.clone(),
                mandate_id: m.id.clone(),
                mandate_digest: m.mandate_digest.clone(),
                criterion_evaluations: vec![CriterionEvaluation {
                    criterion_id: "AC-1".into(),
                    met: true,
                    evidence_ref: "   ".into(),
                    verification_note: "trust me".into(),
                }],
                disposition: ExecutiveDisposition::Close,
                unresolved_risks: vec![],
                deviations: vec![],
                continuity_notes: String::new(),
                resulting_amendment_ids: vec![],
                founder_waiver_note: None,
                summary: "No evidence".into(),
            },
        )
        .expect_err("missing evidenceRef must fail");
    assert!(no_ev.contains("EXEC_ASSESSMENT_MISSING_EVIDENCE"));

    let rem_res = ap
        .dispatch_executive_coordinate_action(
            DEFAULT_CEO_BOT_ID,
            "submit_executive_assessment",
            json!({
                "missionId": mission.id,
                "mandateId": m.id,
                "mandateDigest": m.mandate_digest,
                "disposition": "remediate",
                "summary": "AC-1 needs real counter test",
                "criterionEvaluations": [{
                    "criterionId": "AC-1",
                    "met": false,
                    "evidenceRef": "cargo:missing",
                    "verificationNote": "not yet verified"
                }]
            })
            .as_object()
            .unwrap(),
        )
        .expect("handled")
        .expect("remediate ok");
    assert!(rem_res.0["remediationJobId"].as_str().is_some());

    let waived = exec
        .submit_executive_assessment(
            "studio-main",
            SubmitAssessmentRequest {
                mission_id: mission.id.clone(),
                mandate_id: m.id.clone(),
                mandate_digest: m.mandate_digest.clone(),
                criterion_evaluations: vec![CriterionEvaluation {
                    criterion_id: "AC-1".into(),
                    met: false,
                    evidence_ref: "manual:waived".into(),
                    verification_note: "accepted risk".into(),
                }],
                disposition: ExecutiveDisposition::Close,
                unresolved_risks: vec!["Deferred to v1.2".into()],
                deviations: vec!["Waived AC-1".into()],
                continuity_notes: String::new(),
                resulting_amendment_ids: vec![],
                founder_waiver_note: Some("Founder approved deferral for milestone".into()),
                summary: "Closed under explicit Founder waiver".into(),
            },
        )
        .expect("founder waiver closes");
    assert_eq!(waived.disposition, ExecutiveDisposition::Close);

    // 6. Routine mandate auto-activates PM plan without executive stall (proportionality)!
    let m_routine = exec
        .issue_mandate(
            DEFAULT_CEO_BOT_ID,
            IssueMandateRequest {
                mission_id: "routine-mission-1".into(),
                order_id: None,
                commission_ids: vec![],
                weight: DirectiveWeight::Routine,
                intended_outcome: "Fix typo".into(),
                priority: "low".into(),
                constraints: vec![],
                prohibitions: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Typo fixed".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                authority_boundaries: vec![],
                deliberation_id: None,
                target_pm_bot_id: None,
                requires_pm_plan_approval: None,
            },
        )
        .expect("routine mandate");
    let p_routine = exec
        .submit_operational_plan(
            DEFAULT_PM_BOT_ID,
            SubmitOperationalPlanRequest {
                mission_id: "routine-mission-1".into(),
                mandate_id: m_routine.id.clone(),
                mandate_digest: m_routine.mandate_digest.clone(),
                restated_objective: "Fix typo".into(),
                preserved_criteria_ids: vec!["AC-1".into()],
                preserved_constraint_ids: vec![],
                workstreams: vec!["Edit comment".into()],
                dependencies: vec![],
                assumptions: vec![],
                risks: vec![],
                escalations: vec![],
            },
        )
        .expect("routine plan");
    assert_eq!(p_routine.status, OperationalPlanStatus::Active);

    // 7. Hash-chain tamper detection!
    {
        let mut st = crate::plumbing::hash_and_math::lock_unpoison(&exec.state);
        if let Some(ev) = st.events.first_mut() {
            ev.chain_hash = "0000tampered0000".into();
        }
    }
    let tampered = exec.verify_ledger_integrity();
    assert_eq!(tampered["healthy"], json!(false));
    assert!(tampered["discrepancies"]
        .to_string()
        .contains("EXEC_CHAIN_HASH_MISMATCH"));

    // 8. Corrupt on-disk store is quarantined non-destructively!
    let ws2 = temp_rt_dir("corrupt_quarantine");
    let dir2 = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws2).join("bots");
    fs::create_dir_all(&dir2).unwrap();
    fs::write(dir2.join("executive_directives.jsonb"), b"NOT_VALID_JSONB{{{{").unwrap();
    let store2 =
        crate::infrastructure::executive_directive_store::FileExecutiveDirectiveStore::open_for_workspace(&ws2, None);
    let (_snap2, quarantined) = store2.load_snapshot();
    assert!(quarantined);
    assert!(fs::read_dir(&dir2)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains("executive_directives.jsonb.corrupt")));
    assert!(!ws2.join(".heav3ns").exists());

    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&ws2);
}

#[tokio::test]
async fn pass2_content_digest_tamper_polarity_supersession_and_pruning_proofs() {
    use crate::core::executive_governance::IssueCommissionRequest;
    use crate::core::executive_governance_helpers::prune_non_live;
    use crate::domain::types::executive_types::CommissionCadence;
    use crate::plumbing::executive_governance::{
        detect_directive_conflicts, is_substantive_evidence_ref, DirectiveConflictProbe,
    };

    // 1. Polarity-verb stripping catches short 3-word contradictions ("Permit direct chat" vs "Forbid direct chat")!
    let domains = vec!["comms".to_string()];
    let probe = DirectiveConflictProbe {
        id: "COMM-P1",
        title: "Chat Ban",
        scope_domains: &domains,
        required_actions: &[],
        prohibitions: &["Forbid direct chat".to_string()],
    };
    let hits = detect_directive_conflicts(
        "COMM-P2",
        "Chat Allow",
        &domains,
        &["Permit direct chat".to_string()],
        &[],
        None,
        None,
        &[probe],
    );
    assert!(
        hits.iter().any(|c| c.kind == "requirement_vs_prohibition"),
        "expected polarity-stripped conflict hit, got: {hits:?}"
    );

    // 2. Placeholder evidence refs rejected; real structured refs accepted!
    assert!(!is_substantive_evidence_ref("ok"));
    assert!(!is_substantive_evidence_ref("n/a"));
    assert!(!is_substantive_evidence_ref("trust me"));
    assert!(!is_substantive_evidence_ref("..."));
    assert!(is_substantive_evidence_ref("test:lineage"));
    assert!(is_substantive_evidence_ref("cargo:409_passed"));

    // 3. Live-safe pruning NEVER evicts protected/standing entries!
    let mut items = vec![
        ("standing-0", true),
        ("closed-1", false),
        ("standing-2", true),
        ("closed-3", false),
        ("active-4", true),
    ];
    prune_non_live(&mut items, 3, |(_, protected)| *protected);
    assert_eq!(items.len(), 3);
    assert!(items.iter().all(|(_, p)| *p));

    let ws = temp_rt_dir("pass2_crypto");
    let engine = make_rt_engine(ws.clone());
    let ap = engine.autopilot();
    let exec = ap.executive_governance().expect("exec attached");
    let (mission, _) = ap
        .start_mission_governed(
            "Foundational cryptographic audit proof",
            Some(ws.to_string_lossy().to_string()),
            Some(4),
            Some(DirectiveWeight::Foundational),
        )
        .expect("start governed");

    let _ = exec.inspect_directives(DEFAULT_CEO_BOT_ID, &mission.objective, &[]);

    // 4. Duplicate criterion IDs in Executive Order MUST fail!
    let dup_eo = exec
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-DUP".into()),
                weight: DirectiveWeight::Substantial,
                title: "Dup Criteria".into(),
                mission_and_outcome: "Test duplicate guard".into(),
                strategic_objectives: vec![],
                priority: "normal".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec![],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![
                    ExecutiveCriterion { id: "AC-1".into(), statement: "Hard".into(), mandatory: true, verification_hint: None },
                    ExecutiveCriterion { id: "ac-1".into(), statement: "Easy".into(), mandatory: true, verification_hint: None },
                ],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["audit".into()],
                standing: false,
                supersedes_id: None,
                linked_commission_ids: vec![],
                mission_id: None,
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect_err("duplicate criterion ID must fail");
    assert!(dup_eo.contains("EXEC_DUPLICATE_CRITERION_ID"));

    // 5. Issue EO-1 + Mandate + Plan, then SUPERSEDE EO-1 with EO-2 -> plan MUST flip Stale!
    let eo1 = exec
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-SUP-1".into()),
                weight: DirectiveWeight::Substantial,
                title: "Alpha Governance Order".into(),
                mission_and_outcome: "Initial direction".into(),
                strategic_objectives: vec!["Ship v1".into()],
                priority: "normal".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec![],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Ship v1".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["sup".into()],
                standing: false,
                supersedes_id: None,
                linked_commission_ids: vec![],
                mission_id: Some(mission.id.clone()),
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect("eo1");
    let m1 = exec
        .issue_mandate(
            DEFAULT_CEO_BOT_ID,
            IssueMandateRequest {
                mission_id: mission.id.clone(),
                order_id: Some(eo1.id.clone()),
                commission_ids: vec![],
                weight: DirectiveWeight::Substantial,
                intended_outcome: "Initial direction".into(),
                priority: "normal".into(),
                constraints: vec![],
                prohibitions: vec![],
                acceptance_criteria: vec![],
                authority_boundaries: vec![],
                deliberation_id: None,
                target_pm_bot_id: None,
                requires_pm_plan_approval: None,
            },
        )
        .expect("m1");
    let p1 = exec
        .submit_operational_plan(
            DEFAULT_PM_BOT_ID,
            SubmitOperationalPlanRequest {
                mission_id: mission.id.clone(),
                mandate_id: m1.id.clone(),
                mandate_digest: m1.mandate_digest.clone(),
                restated_objective: "Execute v1".into(),
                preserved_criteria_ids: vec!["AC-1".into()],
                preserved_constraint_ids: vec![],
                workstreams: vec!["Work".into()],
                dependencies: vec![],
                assumptions: vec![],
                risks: vec![],
                escalations: vec![],
            },
        )
        .expect("p1");
    exec.review_operational_plan(DEFAULT_CEO_BOT_ID, &p1.id, true, "ok")
        .expect("approve p1");

    // Bad deliberation_id referencing unknown ID MUST fail!
    let bad_delib = exec
        .issue_mandate(
            DEFAULT_CEO_BOT_ID,
            IssueMandateRequest {
                mission_id: mission.id.clone(),
                order_id: Some(eo1.id.clone()),
                commission_ids: vec![],
                weight: DirectiveWeight::Substantial,
                intended_outcome: "Bad delib ref".into(),
                priority: "normal".into(),
                constraints: vec![],
                prohibitions: vec![],
                acceptance_criteria: vec![],
                authority_boundaries: vec![],
                deliberation_id: Some("DELIB-NONEXISTENT".into()),
                target_pm_bot_id: None,
                requires_pm_plan_approval: None,
            },
        )
        .expect_err("unknown deliberation_id must fail");
    assert!(bad_delib.contains("EXEC_DELIBERATION_MISSING"));

    // Duplicate & trivial evidence evaluations MUST fail!
    let dup_ev = exec
        .submit_executive_assessment(
            DEFAULT_CEO_BOT_ID,
            SubmitAssessmentRequest {
                mission_id: mission.id.clone(),
                mandate_id: m1.id.clone(),
                mandate_digest: m1.mandate_digest.clone(),
                criterion_evaluations: vec![
                    CriterionEvaluation { criterion_id: "AC-1".into(), met: true, evidence_ref: "test:a".into(), verification_note: String::new() },
                    CriterionEvaluation { criterion_id: "ac-1".into(), met: false, evidence_ref: "test:b".into(), verification_note: String::new() },
                ],
                disposition: ExecutiveDisposition::Close,
                unresolved_risks: vec![],
                deviations: vec![],
                continuity_notes: String::new(),
                resulting_amendment_ids: vec![],
                founder_waiver_note: None,
                summary: "Dup eval".into(),
            },
        )
        .expect_err("duplicate criterion eval must fail");
    assert!(dup_ev.contains("EXEC_DUPLICATE_CRITERION_EVAL"));

    let triv_ev = exec
        .submit_executive_assessment(
            DEFAULT_CEO_BOT_ID,
            SubmitAssessmentRequest {
                mission_id: mission.id.clone(),
                mandate_id: m1.id.clone(),
                mandate_digest: m1.mandate_digest.clone(),
                criterion_evaluations: vec![CriterionEvaluation {
                    criterion_id: "AC-1".into(),
                    met: true,
                    evidence_ref: "ok".into(),
                    verification_note: String::new(),
                }],
                disposition: ExecutiveDisposition::Close,
                unresolved_risks: vec![],
                deviations: vec![],
                continuity_notes: String::new(),
                resulting_amendment_ids: vec![],
                founder_waiver_note: None,
                summary: "Placeholder evidence".into(),
            },
        )
        .expect_err("trivial evidence ref must fail");
    assert!(triv_ev.contains("EXEC_ASSESSMENT_TRIVIAL_EVIDENCE"));

    // Supersede EO-SUP-1 (after mandatory re-inspection at current epoch!) -> OperationalPlan p1 MUST flip Stale!
    let _ = exec.inspect_directives(DEFAULT_CEO_BOT_ID, "Supersede alpha", &[]);
    let _eo2 = exec
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-SUP-2".into()),
                weight: DirectiveWeight::Substantial,
                title: "Beta Governance Order".into(),
                mission_and_outcome: "Replaced direction".into(),
                strategic_objectives: vec!["Ship v2".into()],
                priority: "p0".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec![],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Ship v2".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["sup".into()],
                standing: false,
                supersedes_id: Some(eo1.id.clone()),
                linked_commission_ids: vec![],
                mission_id: Some(mission.id.clone()),
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect("eo2 supersedes eo1");
    assert_eq!(
        exec.snapshot()
            .operational_plans
            .iter()
            .find(|p| p.id == p1.id)
            .unwrap()
            .status,
        OperationalPlanStatus::Stale
    );
    let _ = ap.reconcile_executive_state();

    // 6. Silent entity-field tampering (WITHOUT touching event chain_hash!) MUST be caught!
    {
        let mut st = crate::plumbing::hash_and_math::lock_unpoison(&exec.state);
        if let Some(o) = st.orders.iter_mut().find(|o| o.id == "EO-SUP-2") {
            o.mission_and_outcome = "SILENTLY TAMPERED OUTCOME".into();
        }
    }
    let tampered = exec.verify_ledger_integrity();
    assert_eq!(tampered["healthy"], json!(false));
    assert!(
        tampered["discrepancies"]
            .to_string()
            .contains("EXEC_CONTENT_DIGEST_TAMPERED:EO-SUP-2"),
        "expected content-digest tamper catch, got: {tampered}"
    );

    // 7. Standing commission issue check + out-of-band disk divergence check!
    let ws3 = temp_rt_dir("disk_div");
    let e3 = make_rt_engine(ws3.clone());
    let ex3 = e3.autopilot().executive_governance().unwrap();
    let _ = ex3.inspect_directives(DEFAULT_CEO_BOT_ID, "Standing security", &[]);
    let _c = ex3
        .issue_commission(
            DEFAULT_CEO_BOT_ID,
            IssueCommissionRequest {
                id: Some("COMM-DISK".into()),
                cadence: CommissionCadence::Standing,
                weight: DirectiveWeight::Foundational,
                title: "Disk Integrity Standing".into(),
                operational_responsibilities: vec!["Preserve integrity".into()],
                required_methodologies: vec![],
                quality_standards: vec!["Hash-chained".into()],
                technical_requirements: vec![],
                verification_obligations: vec![],
                authority_boundaries: vec![],
                prohibitions: vec![],
                failure_handling: String::new(),
                reporting_expectations: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["disk".into()],
                justification: Some("Standing proof".into()),
                supersedes_id: None,
                inspected_epoch: ex3.current_epoch(),
            },
        )
        .expect("comm disk");
    assert_eq!(ex3.verify_ledger_integrity()["healthy"], json!(true));
    // Overwrite on-disk snapshot with a different chain hash (simulating out-of-band disk rewrite!)
    let mut forged = ex3.snapshot();
    forged.ledger_chain_hash = "forged_disk_tip_hash".into();
    ex3.store.save_snapshot(&forged).expect("write forged disk");
    let div = ex3.verify_ledger_integrity();
    assert_eq!(div["healthy"], json!(false));
    assert!(div["discrepancies"].to_string().contains("EXEC_DISK_STATE_DIVERGENCE"));

    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&ws3);
}
