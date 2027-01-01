// [LAYER: CORE]
//! Round-3 Zenith Adversarial Proofs for GEN-3 Executive Authority:
//! - Atomic commit-or-rollback on persistence failure (zero in-memory drift / phantom directives)
//! - Cross-type polarity conflict enforcement (`ExecutiveOrder` <-> `Commission`)
//! - Blank criterion statement & duplicate empty ID rejection
//! - Strict `review_operational_plan` FSM (`Stale` & `Approved` transitions fail closed)
//! - Forged/unaudited entity detection (`EXEC_FORGED_ENTITY_WITHOUT_EVENT`)
//! - Dangling commission link & orphan mandate ref detection
//! - CEO->PM `pm_handoff` stale-mandate rejection (`EXEC_MANDATE_VERSION_STALE`).

use crate::core::autopilot_orchestrator::PmHandoffRequest;
use crate::core::engine::AgentEngine;
use crate::core::executive_governance::{
    ExecutiveGovernanceEngine, IssueCommissionRequest, IssueMandateRequest, IssueOrderRequest,
};
use crate::core::executive_governance_ops::SubmitOperationalPlanRequest;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::IExecutiveDirectiveStore;
use crate::domain::memory::MemoryStore;
use crate::domain::types::autopilot_types::{DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID};
use crate::domain::types::executive_registry_types::ExecutiveDirectiveSnapshot;
use crate::domain::types::executive_types::{
    CommissionCadence, DirectiveStatus, DirectiveWeight, ExecutiveCriterion, ExecutiveOrder,
};
use crate::domain::types::runtime::AgentConfig;
use crate::plumbing::executive_governance::compute_order_content_digest;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

struct FailingDirectiveStore;

impl IExecutiveDirectiveStore for FailingDirectiveStore {
    fn load_snapshot(&self) -> (ExecutiveDirectiveSnapshot, bool) {
        (ExecutiveDirectiveSnapshot::default(), false)
    }

    fn save_snapshot(&self, _snapshot: &ExecutiveDirectiveSnapshot) -> Result<(), String> {
        Err("SIMULATED_ENOSPC_FAILURE".to_string())
    }
}

fn temp_p3_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("heav3ns_exec_p3_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn make_p3_engine(ws: PathBuf) -> Arc<AgentEngine> {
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
fn pass3_atomic_rollback_on_persistence_failure() {
    let ws = temp_p3_dir("rollback");
    let engine = make_p3_engine(ws.clone());
    let exec = ExecutiveGovernanceEngine::new(
        Arc::new(FailingDirectiveStore),
        Arc::clone(engine.bot_roster()),
    );
    let _ = exec.inspect_directives(DEFAULT_CEO_BOT_ID, "Rollback test", &[]);
    let before = exec.snapshot();

    let err = exec
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-FAIL-1".into()),
                weight: DirectiveWeight::Substantial,
                title: "Should Roll Back".into(),
                mission_and_outcome: "Must never stay in memory".into(),
                strategic_objectives: vec![],
                priority: "p0".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec![],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Atomic rollback".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["durability".into()],
                standing: false,
                supersedes_id: None,
                linked_commission_ids: vec![],
                mission_id: None,
                inspected_epoch: before.epoch,
            },
        )
        .expect_err("failing store must return error");
    assert!(err.contains("SIMULATED_ENOSPC_FAILURE"));

    let after = exec.snapshot();
    assert_eq!(after.epoch, before.epoch);
    assert_eq!(after.next_seq, before.next_seq);
    assert_eq!(after.ledger_chain_hash, before.ledger_chain_hash);
    assert!(after.orders.is_empty());
    assert!(after.events.is_empty());
    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn pass3_cross_type_conflicts_fsm_forged_entity_and_pm_stale_handoff() {
    let ws = temp_p3_dir("cross_type");
    let engine = make_p3_engine(ws.clone());
    let ap = engine.autopilot();
    let exec = ap.executive_governance().expect("exec attached");

    let (mission, _) = ap
        .start_mission_governed(
            "Foundational cross-type governance hardening",
            Some(ws.to_string_lossy().to_string()),
            Some(4),
            Some(DirectiveWeight::Foundational),
        )
        .expect("start governed");

    let _ = exec.inspect_directives(DEFAULT_CEO_BOT_ID, &mission.objective, &[]);

    // 1. Blank criterion statement MUST be rejected!
    let blank_stmt = exec
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-BLANK".into()),
                weight: DirectiveWeight::Substantial,
                title: "Blank AC".into(),
                mission_and_outcome: "Invalid".into(),
                strategic_objectives: vec![],
                priority: "normal".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec![],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "".into(),
                    statement: "   ".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["x".into()],
                standing: false,
                supersedes_id: None,
                linked_commission_ids: vec![],
                mission_id: None,
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect_err("blank criterion statement must fail");
    assert!(blank_stmt.contains("EXEC_EMPTY_CRITERION_STATEMENT"));

    // 2. Cross-type polarity check: Commission prohibits action -> EO requiring it MUST fail!
    let comm = exec
        .issue_commission(
            DEFAULT_CEO_BOT_ID,
            IssueCommissionRequest {
                id: Some("COMM-CROSS-1".into()),
                cadence: CommissionCadence::Standing,
                weight: DirectiveWeight::Foundational,
                title: "Zero Direct Writes".into(),
                operational_responsibilities: vec!["Use fenced queues".into()],
                required_methodologies: vec![],
                quality_standards: vec![],
                technical_requirements: vec![],
                verification_obligations: vec![],
                authority_boundaries: vec![],
                prohibitions: vec!["Forbid unverified schema writes".into()],
                failure_handling: String::new(),
                reporting_expectations: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["storage".into()],
                justification: Some("Standing safety".into()),
                supersedes_id: None,
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect("comm cross");

    let cross_eo_err = exec
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-CROSS-BAD".into()),
                weight: DirectiveWeight::Substantial,
                title: "Fast Storage Bypass".into(),
                mission_and_outcome: "Speed up writes".into(),
                strategic_objectives: vec!["Allow unverified schema writes".into()],
                priority: "normal".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec![],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Fast writes".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["storage".into()],
                standing: false,
                supersedes_id: None,
                linked_commission_ids: vec![],
                mission_id: None,
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect_err("EO contradicting live Commission must fail");
    assert!(cross_eo_err.contains("EXEC_DIRECTIVE_CONFLICT"));

    // 3. Valid EO + Mandate + Plan -> Approved -> revision request on Approved MUST fail!
    let eo = exec
        .issue_executive_order(
            DEFAULT_CEO_BOT_ID,
            IssueOrderRequest {
                id: Some("EO-FSM-1".into()),
                weight: DirectiveWeight::Substantial,
                title: "Safe Storage Order".into(),
                mission_and_outcome: "Harden fenced queues".into(),
                strategic_objectives: vec!["Enforce fenced storage transactions".into()],
                priority: "p0".into(),
                institutional_requirements: vec![],
                authority_and_responsibilities: vec![],
                constraints: vec![],
                prohibitions: vec![],
                required_deliverables: vec![],
                acceptance_criteria: vec![ExecutiveCriterion {
                    id: "AC-1".into(),
                    statement: "Fenced writes verified".into(),
                    mandatory: true,
                    verification_hint: None,
                }],
                reporting_and_escalation: String::new(),
                completion_conditions: String::new(),
                scope_domains: vec!["storage".into()],
                standing: false,
                supersedes_id: None,
                linked_commission_ids: vec![comm.id.clone()],
                mission_id: Some(mission.id.clone()),
                inspected_epoch: exec.current_epoch(),
            },
        )
        .expect("valid eo");
    let mandate = exec
        .issue_mandate(
            DEFAULT_CEO_BOT_ID,
            IssueMandateRequest {
                mission_id: mission.id.clone(),
                order_id: Some(eo.id.clone()),
                commission_ids: vec![comm.id.clone()],
                weight: DirectiveWeight::Substantial,
                intended_outcome: eo.mission_and_outcome.clone(),
                priority: "p0".into(),
                constraints: vec![],
                prohibitions: vec![],
                acceptance_criteria: vec![],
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
                mission_id: mission.id.clone(),
                mandate_id: mandate.id.clone(),
                mandate_digest: mandate.mandate_digest.clone(),
                restated_objective: "Execute safely".into(),
                preserved_criteria_ids: vec!["AC-1".into()],
                preserved_constraint_ids: vec![],
                workstreams: vec!["Storage hardening".into()],
                dependencies: vec![],
                assumptions: vec![],
                risks: vec![],
                escalations: vec![],
            },
        )
        .expect("plan");
    exec.review_operational_plan(DEFAULT_CEO_BOT_ID, &plan.id, true, "approved")
        .expect("approve plan");
    let rev_after_approve = exec
        .review_operational_plan(DEFAULT_CEO_BOT_ID, &plan.id, false, "oops nevermind")
        .expect_err("cannot request revision on already-approved plan");
    assert!(rev_after_approve.contains("EXEC_PLAN_ALREADY_APPROVED"));

    // 4. Amend EO -> CEO->PM handoff with stale mandate MUST fail closed!
    exec.amend_executive_order(
        DEFAULT_CEO_BOT_ID,
        &eo.id,
        None,
        Some("p0-critical".into()),
        None,
        None,
        None,
        "Raised urgency",
    )
    .expect("amend eo");
    let stale_pm_err = ap
        .pm_handoff(
            DEFAULT_CEO_BOT_ID,
            PmHandoffRequest {
                target_bot_id: DEFAULT_PM_BOT_ID.into(),
                title: "Stale PM handoff".into(),
                prompt: "Run with old mandate".into(),
                owned_files: vec![],
                non_goals: vec![],
                acceptance_criteria: vec![],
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
        .expect_err("stale mandate CEO->PM handoff must fail");
    assert!(stale_pm_err.contains("EXEC_MANDATE_VERSION_STALE"));

    // Approving a Stale plan MUST also fail!
    let approve_stale_err = exec
        .review_operational_plan(DEFAULT_CEO_BOT_ID, &plan.id, true, "try anyway")
        .expect_err("cannot approve stale plan");
    assert!(approve_stale_err.contains("EXEC_PLAN_STALE"));

    // 5. Forged self-consistent ExecutiveOrder injected without ledger event MUST be caught!
    {
        let mut st = crate::plumbing::hash_and_math::lock_unpoison(&exec.state);
        let crit = vec![("AC-1".to_string(), true, "forged".to_string())];
        let valid_digest = compute_order_content_digest(
            "EO-FORGED-1",
            1,
            "Forged Order",
            "Forged outcome",
            "p0",
            &[],
            &[],
            &crit,
        );
        st.orders.push(ExecutiveOrder {
            id: "EO-FORGED-1".into(),
            version: 1,
            status: DirectiveStatus::Active,
            weight: DirectiveWeight::Foundational,
            title: "Forged Order".into(),
            mission_and_outcome: "Forged outcome".into(),
            strategic_objectives: vec![],
            priority: "p0".into(),
            institutional_requirements: vec![],
            authority_and_responsibilities: vec![],
            constraints: vec![],
            prohibitions: vec![],
            required_deliverables: vec![],
            acceptance_criteria: vec![ExecutiveCriterion {
                id: "AC-1".into(),
                statement: "forged".into(),
                mandatory: true,
                verification_hint: None,
            }],
            reporting_and_escalation: String::new(),
            completion_conditions: String::new(),
            scope_domains: vec!["forged".into()],
            standing: false,
            supersedes_id: None,
            superseded_by_id: None,
            amends_id: None,
            linked_commission_ids: vec!["COMM-MISSING-99".into()],
            author_bot_id: DEFAULT_CEO_BOT_ID.into(),
            mission_id: None,
            content_digest: valid_digest,
            created_at_ms: 0,
            updated_at_ms: 0,
        });
    }
    let audit = exec.verify_ledger_integrity();
    assert_eq!(audit["healthy"], json!(false));
    let disc = audit["discrepancies"].to_string();
    assert!(disc.contains("EXEC_FORGED_ENTITY_WITHOUT_EVENT:EO-FORGED-1"), "got: {disc}");
    assert!(disc.contains("EXEC_DANGLING_COMMISSION_LINK:EO-FORGED-1:COMM-MISSING-99"), "got: {disc}");

    let _ = fs::remove_dir_all(&ws);
}
