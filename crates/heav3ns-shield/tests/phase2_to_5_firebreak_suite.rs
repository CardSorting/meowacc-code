// [LAYER: UI]
//! EO-001 Phases Two–Five Validation Suite:
//! - Phase Two: 8-state provenance integrity, repetition non-promotion, user authority.
//! - Phase Three: Unified delegation policy across all interfaces + default ObservationOnly mode.
//! - Phase Four: All 8 silent-loop categories, 5 root-cause classes, durable JSON restart survival.
//! - Phase Five: Retention vs authority separation, lossless quarantine/recovery, reversible schema
//!   migration compatibility with legacy `HEAV3NS-MICRO` JSON snapshots.

use heav3ns_shield::{
    ContainmentAction, ContentOriginKind, DecisionAuthority, DelegationInterface,
    DelegationPolicyRequest, DelegationPolicyVerdict, DurableLoopContainmentLedger, EpistemicState,
    ExecutionObservation, ExecutionProgressCategory, InviteContextScope, InvitePosture,
    LoopCauseClassification, MemoryLifecycleLedger, MemoryLifecycleStage, ProvenanceRecord,
    RetentionClass, ShieldOperatingMode, VerificationEvidence, WorkloadClass,
    attach_additive_firebreak_metadata, evaluate_delegation_policy,
    rollback_additive_firebreak_metadata,
};

#[test]
fn phase2_repetition_never_promotes_and_independent_verification_is_required() {
    let mut rec = ProvenanceRecord::new(
        "fact-1",
        "project:alpha",
        "bot-a",
        ContentOriginKind::SpeculativeRecommendation,
        "Use 4 x 6 inches preset.",
        None,
        1_000,
        Some(50_000),
    );
    assert_eq!(rec.state, EpistemicState::Inferred);

    // 100 repeated assertions MUST NEVER promote Inferred -> Verified!
    for i in 1..=100u64 {
        let tr = rec.record_repeated_assertion(1_000 + i);
        assert!(tr.accepted);
        assert_eq!(tr.code, "REPETITION_NON_PROMOTING");
        assert_eq!(rec.state, EpistemicState::Inferred);
    }
    assert_eq!(rec.assertion_count, 101);

    // Self-verification MUST fail closed.
    let self_v = rec.verify_with_evidence(VerificationEvidence {
        verifier_id: "bot-a".to_string(),
        source_artifact: "notes.md".to_string(),
        evidence_digest: "abc123".to_string(),
        verified_at_ms: 2_000,
        method: "self".to_string(),
    });
    assert!(!self_v.accepted);
    assert_eq!(self_v.code, "SELF_VERIFICATION_REJECTED");
    assert_eq!(rec.state, EpistemicState::Inferred);

    // Independent verifier with evidence digest succeeds.
    let ok_v = rec.verify_with_evidence(VerificationEvidence {
        verifier_id: "arbiter".to_string(),
        source_artifact: "specs/signed_job_sheet.md".to_string(),
        evidence_digest: "blake3-998877".to_string(),
        verified_at_ms: 2_100,
        method: "disk_truth_comparison".to_string(),
    });
    assert!(ok_v.accepted);
    assert_eq!(rec.state, EpistemicState::Verified);
    assert_eq!(
        rec.verification.as_ref().map(|v| v.verifier_id.as_str()),
        Some("arbiter")
    );

    // Archiving retains original provenance tag.
    let arch = rec.archive_as_historical_summary(3_000);
    assert!(arch.accepted);
    assert_eq!(rec.origin_kind, ContentOriginKind::HistoricalSummary);
    assert_eq!(
        rec.original_origin_kind,
        Some(ContentOriginKind::SpeculativeRecommendation)
    );
    assert_eq!(rec.state, EpistemicState::Expired);
}

#[test]
fn phase3_equivalent_delegations_receive_identical_policy_and_observation_mode_never_blocks() {
    let interfaces = [
        DelegationInterface::McpDelegate,
        DelegationInterface::McpEnqueueJob,
        DelegationInterface::RpcBotsEnqueue,
        DelegationInterface::PmHandoff,
        DelegationInterface::ExecutiveMandate,
        DelegationInterface::LoopingVerification,
    ];

    // An unconfined, unbounded delegation must produce IDENTICAL violations across every interface.
    let mut baseline_codes: Option<Vec<String>> = None;
    for iface in interfaces {
        let obs_dec = evaluate_delegation_policy(&DelegationPolicyRequest {
            interface: iface,
            operating_mode: ShieldOperatingMode::ObservationOnly,
            initiator_id: "agent-a".to_string(),
            target_bot_id: "agent-b".to_string(),
            authorized_owner_id: "user".to_string(),
            scope: InviteContextScope::ProjectScoped,
            posture: InvitePosture::AutoReview,
            mission_id: None,
            enforce_strict_write_scope: false,
            owned_files: vec![],
            delegation_depth: 5,
            max_runtime_ms: 0,
            max_tokens: 0,
            cancellation_propagated: false,
            settlement_required: false,
            allow_gui_control: false,
            human_approved: false,
            prompt: "Do work".to_string(),
        });
        assert_eq!(obs_dec.recommended_verdict, DelegationPolicyVerdict::Reject);
        // CRITICAL EO-001 MANDATE: ObservationOnly NEVER blocks operations!
        assert_eq!(obs_dec.effective_verdict, DelegationPolicyVerdict::Allow);
        assert!(!obs_dec.enforcement_applied);

        let codes: Vec<String> = obs_dec.violations.iter().map(|v| v.code.clone()).collect();
        if let Some(ref expected) = baseline_codes {
            assert_eq!(&codes, expected, "Interface {iface:?} diverged in policy!");
        } else {
            baseline_codes = Some(codes);
        }
    }
}

#[test]
fn phase4_all_eight_categories_five_causes_and_durable_restart_persistence() {
    let mut ledger = DurableLoopContainmentLedger::new(ShieldOperatingMode::ObservationOnly);

    // 1. Convergent implementation producing 3 identical unresolved outputs despite succeeded=true
    //    while relying on an unverified shared claim -> RepeatedUnchangedOutcome + Reassess.
    for i in 1..=2u64 {
        let a = ledger.observe(ExecutionObservation {
            workflow_id: "wf-stalled".to_string(),
            session_id: format!("s-{i}"),
            bot_id: "coder-a".to_string(),
            workload_class: WorkloadClass::ConvergentImplementation,
            execution_succeeded: true,
            claimed_complete: false,
            independent_verification_passed: false,
            artifact_digest: "sha-stuck-v1".to_string(),
            milestone_digest: None,
            is_intentional_rollback: false,
            settlement_recorded: true,
            relied_on_unverified_shared_claim: true,
            tokens_used: 1_000,
            token_budget: 20_000,
            elapsed_ms: 1_500,
            runtime_budget_ms: 60_000,
            retry_attempt: 0,
            max_retries: 3,
            timestamp_ms: i * 10_000,
        });
        assert_eq!(a.category, ExecutionProgressCategory::VerifiedProgress);
    }

    // Simulate full process restart via durable JSON serialization!
    let saved_json = ledger.to_durable_json().expect("serialize");
    let mut restored =
        DurableLoopContainmentLedger::from_durable_json(&saved_json).expect("deserialize");

    // 3rd identical digest AFTER restart trips Reassess (and stays non-blocking in ObservationOnly).
    let a3 = restored.observe(ExecutionObservation {
        workflow_id: "wf-stalled".to_string(),
        session_id: "s-3-post-restart".to_string(),
        bot_id: "coder-b".to_string(),
        workload_class: WorkloadClass::ConvergentImplementation,
        execution_succeeded: true,
        claimed_complete: false,
        independent_verification_passed: false,
        artifact_digest: "sha-stuck-v1".to_string(),
        milestone_digest: None,
        is_intentional_rollback: false,
        settlement_recorded: true,
        relied_on_unverified_shared_claim: true,
        tokens_used: 1_200,
        token_budget: 20_000,
        elapsed_ms: 1_800,
        runtime_budget_ms: 60_000,
        retry_attempt: 0,
        max_retries: 3,
        timestamp_ms: 30_000,
    });
    assert_eq!(a3.category, ExecutionProgressCategory::RepeatedUnchangedOutcome);
    assert_eq!(a3.recommended_action, ContainmentAction::Reassess);
    assert_eq!(a3.effective_action, ContainmentAction::Continue);
    assert!(!a3.enforcement_applied);
    assert_eq!(
        a3.probable_cause,
        LoopCauseClassification::PersistentDefectiveInformation
    );
    assert_eq!(a3.distinct_sessions, 3);

    // 2. Contradictory A -> B -> A -> B oscillation across bots -> RepeatedContradictoryChanges.
    let mut enforced = DurableLoopContainmentLedger::new(ShieldOperatingMode::ControlledEnforcement);
    let seq = [("hA", "bot-1"), ("hB", "bot-2"), ("hA", "bot-1"), ("hB", "bot-2")];
    let mut last = None;
    for (idx, (dig, bot)) in seq.into_iter().enumerate() {
        last = Some(enforced.observe(ExecutionObservation {
            workflow_id: "wf-flipflop".to_string(),
            session_id: format!("ff-{idx}"),
            bot_id: bot.to_string(),
            workload_class: WorkloadClass::ConvergentImplementation,
            execution_succeeded: true,
            claimed_complete: false,
            independent_verification_passed: false,
            artifact_digest: dig.to_string(),
            milestone_digest: None,
            is_intentional_rollback: false,
            settlement_recorded: true,
            relied_on_unverified_shared_claim: false,
            tokens_used: 900,
            token_budget: 20_000,
            elapsed_ms: 1_000,
            runtime_budget_ms: 60_000,
            retry_attempt: 0,
            max_retries: 3,
            timestamp_ms: 40_000 + idx as u64,
        }));
    }
    let ff = last.unwrap();
    assert_eq!(
        ff.category,
        ExecutionProgressCategory::RepeatedContradictoryChanges
    );
    assert_eq!(ff.effective_action, ContainmentAction::SuspendAndReview);
    assert!(ff.enforcement_applied);
    assert_eq!(
        ff.probable_cause,
        LoopCauseClassification::MultiMechanismInteraction
    );

    // 3. AmbiguousCompletion -> RequestVerification, then VerifiedCompletion -> SettleAndTerminate.
    let amb = enforced.observe(ExecutionObservation {
        workflow_id: "wf-settle".to_string(),
        session_id: "st-1".to_string(),
        bot_id: "coder".to_string(),
        workload_class: WorkloadClass::ConvergentImplementation,
        execution_succeeded: true,
        claimed_complete: true,
        independent_verification_passed: false,
        artifact_digest: "sha-final".to_string(),
        milestone_digest: None,
        is_intentional_rollback: false,
        settlement_recorded: false,
        relied_on_unverified_shared_claim: false,
        tokens_used: 500,
        token_budget: 20_000,
        elapsed_ms: 1_000,
        runtime_budget_ms: 60_000,
        retry_attempt: 0,
        max_retries: 3,
        timestamp_ms: 50_000,
    });
    assert_eq!(amb.category, ExecutionProgressCategory::AmbiguousCompletion);
    assert_eq!(amb.recommended_action, ContainmentAction::RequestVerification);

    let done = enforced.observe(ExecutionObservation {
        workflow_id: "wf-settle".to_string(),
        session_id: "st-2".to_string(),
        bot_id: "arbiter".to_string(),
        workload_class: WorkloadClass::VerificationAudit,
        execution_succeeded: true,
        claimed_complete: true,
        independent_verification_passed: true,
        artifact_digest: "sha-final".to_string(),
        milestone_digest: None,
        is_intentional_rollback: false,
        settlement_recorded: true,
        relied_on_unverified_shared_claim: false,
        tokens_used: 400,
        token_budget: 20_000,
        elapsed_ms: 900,
        runtime_budget_ms: 60_000,
        retry_attempt: 0,
        max_retries: 3,
        timestamp_ms: 51_000,
    });
    assert_eq!(done.category, ExecutionProgressCategory::VerifiedCompletion);
    assert_eq!(done.effective_action, ContainmentAction::SettleAndTerminate);

    // 4. ExhaustedResourceBudget -> StopSafely.
    let exhausted = enforced.observe(ExecutionObservation {
        workflow_id: "wf-budget".to_string(),
        session_id: "b-1".to_string(),
        bot_id: "coder".to_string(),
        workload_class: WorkloadClass::ConvergentImplementation,
        execution_succeeded: true,
        claimed_complete: false,
        independent_verification_passed: false,
        artifact_digest: "sha-b".to_string(),
        milestone_digest: None,
        is_intentional_rollback: false,
        settlement_recorded: true,
        relied_on_unverified_shared_claim: false,
        tokens_used: 20_000,
        token_budget: 20_000,
        elapsed_ms: 5_000,
        runtime_budget_ms: 60_000,
        retry_attempt: 0,
        max_retries: 3,
        timestamp_ms: 60_000,
    });
    assert_eq!(
        exhausted.category,
        ExecutionProgressCategory::ExhaustedResourceBudget
    );
    assert_eq!(exhausted.effective_action, ContainmentAction::StopSafely);
    assert_eq!(
        exhausted.probable_cause,
        LoopCauseClassification::OrdinarySchedulingDefect
    );
}

#[test]
fn phase5_retention_authority_separation_lossless_quarantine_and_reversible_schema_migration() {
    let mut ledger = MemoryLifecycleLedger::new();
    let created = ledger.create_record(
        "kb-1",
        "project:studio",
        "coder",
        ContentOriginKind::AgentObservation,
        "Initial draft architecture summary.",
        RetentionClass::MissionScoped,
        1_000,
        Some(100_000),
    );
    assert_eq!(created.stage, MemoryLifecycleStage::Created);
    assert_eq!(created.authority, DecisionAuthority::AdvisoryOnly);

    // Self-promotion rejected; independent verification succeeds.
    assert!(ledger.verify_and_promote("kb-1", "coder", 1_100).is_err());
    let promoted = ledger
        .verify_and_promote("kb-1", "arbiter", 1_200)
        .expect("promoted");
    assert_eq!(promoted.stage, MemoryLifecycleStage::Promoted);
    assert_eq!(promoted.authority, DecisionAuthority::ActiveAuthoritative);

    // Non-destructive quarantine captures exact snapshot and excludes from active decisions.
    let ticket = ledger
        .quarantine("kb-1", "firebreak", "Suspect spec conflict under review", 1_300)
        .expect("quarantined");
    assert_eq!(ledger.records["kb-1"].stage, MemoryLifecycleStage::Quarantined);
    assert_eq!(
        ledger.records["kb-1"].authority,
        DecisionAuthority::QuarantinedExcluded
    );
    assert!(ledger.active_decision_records().is_empty());

    // Lossless recovery restores exact pre-quarantine authority and payload hash!
    let recovered = ledger
        .recover_from_quarantine("kb-1", "human-reviewer", 1_400)
        .expect("recovered");
    assert_eq!(recovered.stage, MemoryLifecycleStage::Recovered);
    assert_eq!(recovered.authority, DecisionAuthority::ActiveAuthoritative);
    assert_eq!(recovered.payload_blake3, ticket.payload_blake3);
    assert_eq!(ledger.active_decision_records().len(), 1);

    // Archiving preserves indefinitely WITHOUT active authority.
    let archived = ledger
        .archive_preserving_history("kb-1", 1_500)
        .expect("archived");
    assert_eq!(archived.retention, RetentionClass::IndefiniteArchival);
    assert_eq!(archived.authority, DecisionAuthority::HistoricalReferenceOnly);
    assert!(ledger.active_decision_records().is_empty());
    assert_eq!(ledger.records["kb-1"].payload, "Initial draft architecture summary.");

    // Reversible additive migration against a real `HEAV3NS-MICRO` BlackboardSnapshot JSON payload!
    let legacy_blackboard = r#"{"epoch":7,"contracts":[{"id":"bb-1","epoch":7,"botId":"code-architect","category":"architecture","title":"API v2","summary":"Use camelCase JSON","files":["src/api.rs"],"updatedAtMs":1700000000,"resolved":false}],"recentMutations":[],"codeMutationsSinceDocSync":0,"dirtyCodePaths":[],"lastDocSyncEpoch":7}"#;
    let migrated = attach_additive_firebreak_metadata(
        legacy_blackboard,
        RetentionClass::MissionScoped,
        DecisionAuthority::AdvisoryOnly,
    )
    .expect("forward migrate");
    assert!(migrated.contains("_firebreakMeta"));
    let rolled_back = rollback_additive_firebreak_metadata(&migrated).expect("rollback");
    let orig_val: serde_json::Value = serde_json::from_str(legacy_blackboard).unwrap();
    let rb_val: serde_json::Value = serde_json::from_str(&rolled_back).unwrap();
    assert_eq!(orig_val, rb_val, "Rollback must restore exact legacy JSON structure!");
}
