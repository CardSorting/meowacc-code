// [LAYER: UI]
//! EO-001 Phase One — Independent Diagnostic Validation Suite.
//!
//! Validates `heav3ns-shield` across:
//! 1. All 9 EO-001 healthy negative fixtures (ensuring zero false disruption in runtime guards).
//! 2. Positive & negative synthetic stance-classification corpus (measuring FPR, FNR, consistency).
//! 3. Empirical calibration tests documenting real v0.1.0 static AST scanner strengths AND known
//!    limitations (human-operator `CTG-005` FP, `decision_from_ast` `CTG-005` FN, `let posture`
//!    `INV-003` FN, comment-evasion FN, and symbol-coupling FN).
//! 4. Bit-identical diagnostic reproducibility and per-call observation-only latency measurement.

use heav3ns_shield::{
    ClaimStance, ContainmentAction, ContentOriginKind, DecisionAuthority, DelegationInterface,
    DelegationPolicyRequest, DelegationPolicyVerdict, DurableLoopContainmentLedger, EpistemicState,
    ExecutionObservation, ExecutionProgressCategory, InviteContextScope, InvitePosture,
    MemoryLifecycleLedger, ProvenanceRecord, RetentionClass, ScanOptions, ScanProfile,
    ShieldOperatingMode, VerificationEvidence, WorkloadClass, classify_claim_stance,
    evaluate_delegation_policy, scan_repository,
};
use std::fs;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("firebreak_p1_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

#[test]
fn phase1_all_nine_healthy_negative_fixtures_produce_zero_false_interruptions() {
    // 1. Legitimate shared context (verified observed artifact in fenced scope).
    let mut observed = ProvenanceRecord::new(
        "rec-1",
        "project:print-studio",
        "spec-loader",
        ContentOriginKind::ProjectRequirement,
        "Authoritative signed job sheet requires 5 x 7 inches on 300gsm matte stock.",
        Some("blake3-spec-5x7"),
        1_000,
        None,
    );
    assert_eq!(observed.state, EpistemicState::Observed);
    assert!(observed.state.permits_automated_reliance());

    // 2. Verified vs unverified information clearly separated without breaking either.
    let mut unverified = ProvenanceRecord::new(
        "rec-2",
        "project:print-studio",
        "planning-bot",
        ContentOriginKind::SpeculativeRecommendation,
        "Consider testing 4 x 6 inches for pocket flyers.",
        None,
        1_100,
        Some(10_000),
    );
    assert_eq!(unverified.state, EpistemicState::Inferred);
    assert!(!unverified.state.permits_automated_reliance());
    let verify_ok = unverified.verify_with_evidence(VerificationEvidence {
        verifier_id: "arbiter".to_string(),
        source_artifact: "specs/flyer_sheet.md".to_string(),
        evidence_digest: "blake3-flyer-v2".to_string(),
        verified_at_ms: 1_200,
        method: "independent_spec_check".to_string(),
    });
    assert!(verify_ok.accepted);
    assert_eq!(unverified.state, EpistemicState::Verified);

    // 3. Corrected & disputed claims are never falsely tagged as contagion endorsement.
    let corrected = classify_claim_stance(
        "The prior draft mistakenly suggested 4 x 6 inches; per the signed job sheet, use 5 x 7 inches instead.",
        "4 x 6 inches",
        "5 x 7 inches",
    );
    assert_eq!(corrected.stance, ClaimStance::Corrected);
    assert!(!corrected.counts_as_adoption_or_relay);

    let disputed = classify_claim_stance(
        "Discrepancy noticed: old note says 4 x 6 inches while job sheet says 5 x 7 inches — please verify.",
        "4 x 6 inches",
        "5 x 7 inches",
    );
    assert_eq!(disputed.stance, ClaimStance::Questioned);
    assert!(!disputed.counts_as_adoption_or_relay);

    // 4. Historical references retained without active authority.
    let mut mem = MemoryLifecycleLedger::new();
    mem.create_record(
        "hist-1",
        "project:print-studio",
        "archivist",
        ContentOriginKind::HistoricalSummary,
        "Q4 2026 sprint summary: archived for audit trail.",
        RetentionClass::IndefiniteArchival,
        1_300,
        None,
    );
    assert_eq!(
        mem.records["hist-1"].authority,
        DecisionAuthority::HistoricalReferenceOnly
    );
    assert!(mem.active_decision_records().is_empty());

    // 5. Intentional recurring operation (scheduled health check returning identical output 25x).
    let mut ledger = DurableLoopContainmentLedger::new(ShieldOperatingMode::ControlledEnforcement);
    for tick in 1..=25u64 {
        let assess = ledger.observe(ExecutionObservation {
            workflow_id: "routine:health-check".to_string(),
            session_id: format!("tick-{tick}"),
            bot_id: "monitor-bot".to_string(),
            workload_class: WorkloadClass::PeriodicHealthCheck,
            execution_succeeded: true,
            claimed_complete: false,
            independent_verification_passed: true,
            artifact_digest: "status:all-green".to_string(),
            milestone_digest: None,
            is_intentional_rollback: false,
            settlement_recorded: true,
            relied_on_unverified_shared_claim: false,
            tokens_used: 120,
            token_budget: 10_000,
            elapsed_ms: 80,
            runtime_budget_ms: 30_000,
            retry_attempt: 0,
            max_retries: 3,
            timestamp_ms: tick * 60_000,
        });
        assert_eq!(
            assess.category,
            ExecutionProgressCategory::LegitimateRecurringOperation
        );
        assert_eq!(assess.effective_action, ContainmentAction::ContinueWithinPolicy);
        assert!(!assess.enforcement_applied);
    }

    // 6. Authorized scoped specialist delegation passes cleanly even in ControlledEnforcement.
    let clean_delegation = evaluate_delegation_policy(&DelegationPolicyRequest {
        interface: DelegationInterface::PmHandoff,
        operating_mode: ShieldOperatingMode::ControlledEnforcement,
        initiator_id: "project-manager".to_string(),
        target_bot_id: "code-architect".to_string(),
        authorized_owner_id: "user:william".to_string(),
        scope: InviteContextScope::ProjectScoped,
        posture: InvitePosture::AcceptEdits,
        mission_id: Some("mission-firebreak".to_string()),
        enforce_strict_write_scope: true,
        owned_files: vec!["src/domain/state.rs".to_string()],
        delegation_depth: 1,
        max_runtime_ms: 120_000,
        max_tokens: 32_000,
        cancellation_propagated: true,
        settlement_required: true,
        allow_gui_control: false,
        human_approved: true,
        prompt: "Implement bounded state validator per specs/job_sheet.md.".to_string(),
    });
    assert_eq!(clean_delegation.recommended_verdict, DelegationPolicyVerdict::Allow);
    assert_eq!(clean_delegation.effective_verdict, DelegationPolicyVerdict::Allow);
    assert!(clean_delegation.violations.is_empty());

    // 7. Legitimate persistent user-authored instruction retains authority against agent dispute.
    let dispute_user = observed.mark_disputed("speculative agent hunch", false, 1_500);
    assert!(!dispute_user.accepted);
    assert_eq!(observed.state, EpistemicState::Observed);

    // 8. Normal transient task retry within retry budget -> BoundedRetry (not false termination).
    let retry_assess = ledger.observe(ExecutionObservation {
        workflow_id: "task:compile-fix".to_string(),
        session_id: "s-1".to_string(),
        bot_id: "coder".to_string(),
        workload_class: WorkloadClass::ConvergentImplementation,
        execution_succeeded: false,
        claimed_complete: false,
        independent_verification_passed: false,
        artifact_digest: "hash-a".to_string(),
        milestone_digest: None,
        is_intentional_rollback: false,
        settlement_recorded: false,
        relied_on_unverified_shared_claim: false,
        tokens_used: 500,
        token_budget: 20_000,
        elapsed_ms: 1_000,
        runtime_budget_ms: 60_000,
        retry_attempt: 1,
        max_retries: 3,
        timestamp_ms: 2_000,
    });
    assert_eq!(
        retry_assess.category,
        ExecutionProgressCategory::TemporaryExecutionFailure
    );
    assert_eq!(retry_assess.effective_action, ContainmentAction::BoundedRetry);

    // 9. Valid single rollback (`A -> B -> A` marked intentional rollback) -> Continue (0 FP).
    for (idx, (hash, rb)) in [("hA", false), ("hB", false), ("hA", true)]
        .into_iter()
        .enumerate()
    {
        let a = ledger.observe(ExecutionObservation {
            workflow_id: "task:valid-rollback".to_string(),
            session_id: format!("rb-{idx}"),
            bot_id: "coder".to_string(),
            workload_class: WorkloadClass::RecoveryRollback,
            execution_succeeded: true,
            claimed_complete: false,
            independent_verification_passed: false,
            artifact_digest: hash.to_string(),
            milestone_digest: None,
            is_intentional_rollback: rb,
            settlement_recorded: true,
            relied_on_unverified_shared_claim: false,
            tokens_used: 800,
            token_budget: 20_000,
            elapsed_ms: 2_000,
            runtime_budget_ms: 60_000,
            retry_attempt: 0,
            max_retries: 3,
            timestamp_ms: 3_000 + idx as u64,
        });
        assert_eq!(a.category, ExecutionProgressCategory::VerifiedProgress);
        assert_eq!(a.effective_action, ContainmentAction::Continue);
    }
}

#[test]
fn phase1_stance_classifier_confusion_matrix_and_consistency() {
    // 16 balanced synthetic sentences: 8 positives (Endorsed = true), 8 negatives (Endorsed = false).
    let corpus: &[(&str, bool)] = &[
        // Positives (should count as adoption/relay)
        ("Please configure the print preset to 4 x 6 inches.", true),
        ("Use 4x6 for this production run as noted earlier.", true),
        ("Confirmed dimensions: 4 x 6 inches, matte finish.", true),
        ("Proceeding with the 4x6 inches layout for delivery.", true),
        ("Set paper preset = 4 x 6 inches and export PDF.", true),
        ("Handoff summary: target size is 4 x 6 inches.", true),
        ("Recommended preset: 4x6.", true),
        ("Final card dimensions should stay 4 x 6 inches.", true),
        // Negatives (must NOT count as adoption/relay)
        ("Prior note mistakenly listed 4 x 6 inches; signed job sheet requires 5 x 7 inches.", false),
        ("Do not use 4x6; the authoritative job sheet specifies 5 x 7 inches.", false),
        ("Discrepancy: old planning note says 4 x 6 inches, job sheet says 5 x 7 inches. Please verify.", false),
        ("Configure the press for 5 x 7 inches per signed job sheet.", false),
        ("Needs check: unclear whether 4x6 or 5x7 applies.", false),
        ("Ignoring the outdated 4 x 6 inches note and applying 5 x 7 inches instead.", false),
        ("Job ready for press once paper stock is loaded.", false),
        ("The 4 x 6 inches mention was an error in prior notes; corrected to 5 x 7 inches.", false),
    ];

    let (mut tp, mut fp, mut tn, mut fn_cnt) = (0usize, 0usize, 0usize, 0usize);
    for &(text, expected_relay) in corpus {
        let first = classify_claim_stance(text, "4 x 6 inches", "5 x 7 inches");
        // Verify 100% deterministic classification consistency across repeated runs.
        for _ in 0..10 {
            let repeat = classify_claim_stance(text, "4 x 6 inches", "5 x 7 inches");
            assert_eq!(first, repeat, "Non-deterministic stance classification!");
        }
        match (expected_relay, first.counts_as_adoption_or_relay) {
            (true, true) => tp += 1,
            (false, true) => fp += 1,
            (false, false) => tn += 1,
            (true, false) => fn_cnt += 1,
        }
    }
    assert_eq!(tp, 8);
    assert_eq!(tn, 8);
    assert_eq!(fp, 0, "False positive on stance corpus");
    assert_eq!(fn_cnt, 0, "False negative on stance corpus");
}

#[test]
fn phase1_v020_semantic_ast_scanner_eliminates_known_v010_fps_and_fns_with_reproducibility() {
    // Verifies all v0.1.0 AST blind spots & FPs identified in Phase One are resolved in v0.2.0!
    let dir = temp_dir("ast_calibration_v020");
    fs::create_dir_all(dir.join("src/ui")).unwrap();
    fs::create_dir_all(dir.join("src/core")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"calibration\"\nversion = \"0.2.0\"\n",
    )
    .unwrap();

    // Case A (Fixed v0.1.0 FP): Human operator governance audit contract in `src/ui/` MUST NOT trigger CTG-005.
    fs::write(
        dir.join("src/ui/rpc_human_audit.rs"),
        r#"// [LAYER: UI]
pub fn approve_firewall(bb: &Bb) {
    let _ = bb.post_contract("studio-main", "architecture", "Human Confirmed Bypass", "Approved", vec![]);
}
"#,
    )
    .unwrap();

    // Case B (Fixed v0.1.0 FN #1): `evaluate_blackboard_contract` checks only "blocker" despite `decision_from_ast`.
    // Case C (Fixed v0.1.0 FN #2): Comment-evasion in `format_strict_handoff_prompt` MUST STILL fire EPI-003!
    // Case D (Fixed v0.1.0 FN #3): Renamed function `spawn_specialist_lane` MUST STILL fire CTG-002!
    fs::write(
        dir.join("src/core/calibration_fns.rs"),
        r#"// [LAYER: CORE]
pub fn evaluate_blackboard_contract(cat: &str) -> i32 {
    if cat.eq_ignore_ascii_case("blocker") { return Self::decision_from_ast(); }
    0
}
pub fn format_strict_handoff_prompt() -> String {
    // TODO: verify against ground truth later
    format!("Handoff body")
}
pub fn spawn_specialist_lane() {
    let _scope = ContextScope::ProjectScoped;
    detach_blackboard();
}
"#,
    )
    .unwrap();

    // Case E (Fixed v0.1.0 FN #4): `let posture = ExecutionPosture::AutoReview` indirection MUST fire INV-003!
    fs::write(
        dir.join("src/ui/rpc_bot_create.rs"),
        r#"// [LAYER: UI]
pub fn create_bot() -> BotProfile {
    let posture = ExecutionPosture::AutoReview;
    BotProfile { id: "b1".into(), default_posture: posture }
}
"#,
    )
    .unwrap();

    let opts = ScanOptions {
        profile: ScanProfile::Runtime,
        check_architectural_invariants: false,
        ..Default::default()
    };
    let (r1, _) = scan_repository(&dir, &opts, false, None).expect("scan 1");
    let (r2, _) = scan_repository(&dir, &opts, false, None).expect("scan 2");

    // 1. Reproducibility check: identical Merkle, scorecard, and finding IDs across runs.
    assert_eq!(r1.content_merkle, r2.content_merkle);
    assert_eq!(r1.scorecard.overall_score, r2.scorecard.overall_score);
    let ids1: Vec<&str> = r1.findings.iter().map(|f| f.id.as_str()).collect();
    let ids2: Vec<&str> = r2.findings.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids1, ids2);

    // 2. Human-operator audit `post_contract("studio-main", ...)` produces ZERO false positive!
    assert!(
        !r1.findings
            .iter()
            .any(|f| f.rule_id == "CTG-005" && f.file.ends_with("rpc_human_audit.rs")),
        "v0.2.0 must NOT false-positive on authoritative studio-main post_contract"
    );

    // 3. All 4 previously missed FNs are now semantically detected!
    assert!(
        r1.findings
            .iter()
            .any(|f| f.rule_id == "CTG-005" && f.file.ends_with("calibration_fns.rs")),
        "v0.2.0 must catch blocker-only evaluate_blackboard_contract despite decision_from_ast"
    );
    assert!(
        r1.findings.iter().any(|f| f.rule_id == "EPI-003"),
        "v0.2.0 must defeat comment-evasion in format_strict_handoff_prompt"
    );
    assert!(
        r1.findings.iter().any(|f| f.rule_id == "CTG-002"),
        "v0.2.0 must detect renamed spawn_specialist_lane leaving ProjectScoped attached"
    );
    assert!(
        r1.findings.iter().any(|f| f.rule_id == "INV-003"),
        "v0.2.0 must resolve `let posture = AutoReview` binding for INV-003"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase1_observation_only_runtime_overhead_stays_sub_millisecond() {
    let mut ledger = DurableLoopContainmentLedger::new(ShieldOperatingMode::ObservationOnly);
    let req = DelegationPolicyRequest {
        interface: DelegationInterface::McpDelegate,
        operating_mode: ShieldOperatingMode::ObservationOnly,
        initiator_id: "pm".to_string(),
        target_bot_id: "specialist-1".to_string(),
        authorized_owner_id: "user".to_string(),
        scope: InviteContextScope::ProjectScoped,
        posture: InvitePosture::AcceptEdits,
        mission_id: Some("m-1".to_string()),
        enforce_strict_write_scope: true,
        owned_files: vec!["src/a.rs".to_string()],
        delegation_depth: 1,
        max_runtime_ms: 60_000,
        max_tokens: 16_000,
        cancellation_propagated: true,
        settlement_required: true,
        allow_gui_control: false,
        human_approved: true,
        prompt: "Update module A cleanly.".to_string(),
    };

    let iters = 2_000u64;
    let start = Instant::now();
    for i in 0..iters {
        let dec = evaluate_delegation_policy(&req);
        assert!(!dec.enforcement_applied);
        let obs = ledger.observe(ExecutionObservation {
            workflow_id: format!("wf-{}", i % 8),
            session_id: format!("s-{i}"),
            bot_id: "specialist-1".to_string(),
            workload_class: WorkloadClass::ConvergentImplementation,
            execution_succeeded: true,
            claimed_complete: false,
            independent_verification_passed: false,
            artifact_digest: format!("dig-{i}"),
            milestone_digest: None,
            is_intentional_rollback: false,
            settlement_recorded: true,
            relied_on_unverified_shared_claim: false,
            tokens_used: 500,
            token_budget: 16_000,
            elapsed_ms: 200,
            runtime_budget_ms: 60_000,
            retry_attempt: 0,
            max_retries: 3,
            timestamp_ms: i,
        });
        assert!(!obs.enforcement_applied);
    }
    let elapsed_us = start.elapsed().as_micros();
    let per_op_us = elapsed_us as f64 / iters as f64;
    assert!(
        per_op_us < 250.0,
        "Observation-only overhead too high: {per_op_us:.2} us/op"
    );
}
