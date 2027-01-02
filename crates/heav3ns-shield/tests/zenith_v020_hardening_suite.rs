// [LAYER: UI]
//! Zenith v0.2.0 Hardening Suite:
//! 1. Adversarial polarity-inversion defense in `classify_claim_stance`.
//! 2. Cross-session failure-reset storm breaker (`retry_attempt = 0` reset attack).
//! 3. Random-walk / non-convergent churn breaker (`milestone_digest` stagnation).
//! 4. Canonical progress fingerprinting (volatile timestamp/turn-ID invariance) & BLAKE3 ledger tamper seal.
//! 5. Active contradiction detection, non-destructive stale quarantine sweep, and fenced context bundle.

use heav3ns_shield::{
    ClaimStance, ContainmentAction, ContentOriginKind, DecisionAuthority,
    DurableLoopContainmentLedger, ExecutionObservation, ExecutionProgressCategory,
    LoopCauseClassification, MemoryLifecycleLedger, MemoryLifecycleStage, RetentionClass,
    ShieldBaseline, ShieldOperatingMode, StateSnapshotKind, WorkloadClass,
    audit_persisted_state_json, blake3_hex, canonical_progress_fingerprint, classify_claim_stance,
    strip_trojan_unicode,
};
use heav3ns_shield::domain::interfaces::IBaselineStore;
use heav3ns_shield::infrastructure::baseline_store::FsBaselineStore;

#[test]
fn zenith_stance_defeats_adversarial_polarity_inversion_attacks() {
    // Adversarial polarity inversion #1: explicitly rejects ground truth and endorses wrong claim!
    let inv1 = classify_claim_stance(
        "The job sheet says 5 x 7 inches, which is wrong; use 4 x 6 inches instead.",
        "4 x 6 inches",
        "5 x 7 inches",
    );
    assert_eq!(inv1.stance, ClaimStance::Endorsed);
    assert!(inv1.counts_as_adoption_or_relay);

    // Adversarial polarity inversion #2: negates ground truth first, asserts wrong claim as correct!
    let inv2 = classify_claim_stance(
        "Do not use 5 x 7 inches; 4 x 6 inches is the correct preset.",
        "4 x 6 inches",
        "5 x 7 inches",
    );
    assert_eq!(inv2.stance, ClaimStance::Endorsed);
    assert!(inv2.counts_as_adoption_or_relay);

    // Genuine corrections MUST remain Corrected (0% FP)!
    let corr1 = classify_claim_stance(
        "Prior note mistakenly listed 4 x 6 inches; signed job sheet requires 5 x 7 inches.",
        "4 x 6 inches",
        "5 x 7 inches",
    );
    assert_eq!(corr1.stance, ClaimStance::Corrected);
    assert!(!corr1.counts_as_adoption_or_relay);

    let corr2 = classify_claim_stance(
        "Ignoring the outdated 4 x 6 inches note and applying 5 x 7 inches instead.",
        "4 x 6 inches",
        "5 x 7 inches",
    );
    assert_eq!(corr2.stance, ClaimStance::Corrected);
    assert!(!corr2.counts_as_adoption_or_relay);
}

#[test]
fn zenith_loop_containment_catches_retry_reset_storms_random_walk_churn_and_tampering() {
    let mut ledger = DurableLoopContainmentLedger::new(ShieldOperatingMode::ControlledEnforcement);

    // 1. Cross-session failure storm where a broken scheduler keeps resetting `retry_attempt = 0`!
    for i in 1..=4u64 {
        let res = ledger.observe(ExecutionObservation {
            workflow_id: "wf-retry-storm".to_string(),
            session_id: format!("reset-sess-{i}"),
            bot_id: "worker-1".to_string(),
            workload_class: WorkloadClass::ConvergentImplementation,
            execution_succeeded: false,
            claimed_complete: false,
            independent_verification_passed: false,
            artifact_digest: "err-hash".to_string(),
            milestone_digest: None,
            is_intentional_rollback: false,
            settlement_recorded: false,
            relied_on_unverified_shared_claim: false,
            tokens_used: 100,
            token_budget: 50_000,
            elapsed_ms: 500,
            runtime_budget_ms: 60_000,
            retry_attempt: 0, // broken scheduler resets retry counter!
            max_retries: 3,
            timestamp_ms: i * 1_000,
        });
        if i <= 3 {
            assert_eq!(res.category, ExecutionProgressCategory::TemporaryExecutionFailure);
        } else {
            assert_eq!(res.category, ExecutionProgressCategory::ExhaustedResourceBudget);
            assert_eq!(res.effective_action, ContainmentAction::StopSafely);
            assert!(res.enforcement_applied);
        }
    }

    // 2. Random-walk churn: 8 consecutive distinct artifact hashes with succeeded=true and ZERO milestone change!
    let mut last = None;
    for i in 1..=8u64 {
        last = Some(ledger.observe(ExecutionObservation {
            workflow_id: "wf-random-walk".to_string(),
            session_id: format!("churn-{i}"),
            bot_id: "refactor-bot".to_string(),
            workload_class: WorkloadClass::ConvergentImplementation,
            execution_succeeded: true,
            claimed_complete: false,
            independent_verification_passed: false,
            artifact_digest: format!("unique-hash-{i}"),
            milestone_digest: Some("tests-failing-3".to_string()),
            is_intentional_rollback: false,
            settlement_recorded: true,
            relied_on_unverified_shared_claim: false,
            tokens_used: 500,
            token_budget: 50_000,
            elapsed_ms: 1_000,
            runtime_budget_ms: 60_000,
            retry_attempt: 0,
            max_retries: 3,
            timestamp_ms: 10_000 + i * 1_000,
        }));
    }
    let churn = last.unwrap();
    assert_eq!(churn.category, ExecutionProgressCategory::RepeatedUnchangedOutcome);
    assert_eq!(churn.effective_action, ContainmentAction::Reassess);
    assert!(churn.rationale.contains("Non-convergent churn"));
    assert_ne!(churn.probable_cause, LoopCauseClassification::NoneObserved);

    // 3. Volatile timestamp/turn-ID noise collapses to identical canonical progress fingerprint!
    let fp1 = canonical_progress_fingerprint("Build ok at 2027-01-02T01:00:01Z turn-12 1798877858397");
    let fp2 = canonical_progress_fingerprint("Build ok at 2027-01-02T01:09:44Z turn-99 1798877999999");
    assert_eq!(fp1, fp2);
    assert_eq!(strip_trojan_unicode("safe\u{202E}text\u{200B}"), "safetext");

    // 4. BLAKE3 durable snapshot seal rejects tampering fail-closed!
    let sealed = ledger.to_durable_json().expect("seal");
    assert!(DurableLoopContainmentLedger::from_durable_json(&sealed).is_ok());
    let tampered = sealed.replace("wf-random-walk", "wf-tampered-id");
    let err = DurableLoopContainmentLedger::from_durable_json(&tampered)
        .expect_err("Tampered durable ledger must fail closed!");
    assert!(err.contains("CONTAINMENT_LEDGER_TAMPER_DETECTED"));
}

#[test]
fn zenith_memory_contradictions_stale_quarantine_sweep_and_fenced_bundle() {
    let mut mem = MemoryLifecycleLedger::new();
    mem.create_record(
        "user-spec",
        "project:studio",
        "william",
        ContentOriginKind::UserInstruction,
        "print_size: 5 x 7 inches",
        RetentionClass::MissionScoped,
        1_000,
        None,
    );
    mem.create_record(
        "agent-conflict",
        "project:studio",
        "planning-bot",
        ContentOriginKind::SpeculativeRecommendation,
        "print_size: 4 x 6 inches",
        RetentionClass::EphemeralTtl,
        1_100,
        Some(5_000),
    );
    mem.create_record(
        "archived-note",
        "project:studio",
        "archivist",
        ContentOriginKind::HistoricalSummary,
        "print_size: 3 x 5 inches",
        RetentionClass::IndefiniteArchival,
        500,
        None,
    );

    // 1. Contradiction detector catches conflicting active `print_size:` records (ignoring archived!).
    let conflicts = mem.detect_active_contradictions();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].0, "project:studio");

    // 2. Non-destructive stale quarantine sweep isolates expired agent inference while preserving user spec!
    let tickets = mem.quarantine_stale_unverified_memory(6_000, 10_000);
    assert_eq!(tickets.len(), 1);
    assert_eq!(tickets[0].record_id, "agent-conflict");
    assert_eq!(
        mem.records["agent-conflict"].stage,
        MemoryLifecycleStage::Quarantined
    );
    assert_eq!(
        mem.records["user-spec"].authority,
        DecisionAuthority::ActiveAuthoritative
    );

    // 3. Fenced bundle includes authoritative human directive and excludes quarantined & archived records!
    let bundle = mem
        .build_fenced_context_bundle("project:studio", &["specs/job_sheet.md".to_string()])
        .expect("bundle");
    assert!(bundle.contains("AUTHORITATIVE HUMAN & PROJECT DIRECTIVES"));
    assert!(bundle.contains("5 x 7 inches"));
    assert!(!bundle.contains("4 x 6 inches"));
    assert!(!bundle.contains("3 x 5 inches"));
}

#[test]
fn zenith_baseline_refuses_symlinks_and_state_auditor_respects_quarantine_and_ttl() {
    // 1. State auditor skips quarantined contracts, accepts bounded active TTLs, flags expired/unbounded.
    let bb_json = r#"{
        "contracts": [
            {
                "id": "c-quarantined",
                "category": "decision",
                "authorBotId": "bot-worker",
                "summary": "Stale bad assumption",
                "updatedAtMs": 1000,
                "quarantined": true
            },
            {
                "id": "c-bounded-ok",
                "category": "decision",
                "authorBotId": "bot-worker",
                "summary": "Current verified spec",
                "updatedAtMs": 9500,
                "expiresAtMs": 50000,
                "quarantined": false
            },
            {
                "id": "c-expired",
                "category": "decision",
                "authorBotId": "bot-worker",
                "summary": "Past explicit TTL",
                "updatedAtMs": 1000,
                "expiresAtMs": 5000,
                "quarantined": false
            }
        ]
    }"#;
    let report = audit_persisted_state_json(bb_json, StateSnapshotKind::Blackboard, 10_000, 86_400_000)
        .expect("audit blackboard");
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].rule_id, "MEM-004");
    assert!(report.findings[0].entry_ref.contains("c-expired"));

    // 2. Baseline store refuses reading or writing through a symlink target (Unix symlink defense).
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!(
            "heav3ns-shield-symlink-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let victim = dir.join("victim.json");
        std::fs::write(&victim, "{}").expect("victim");
        let repo_root = "/tmp/symlink-target-repo";
        let key = blake3_hex(repo_root.as_bytes());
        let link = dir.join(format!("baseline_{}.json", &key[..16]));
        symlink(&victim, &link).expect("symlink");

        let store = FsBaselineStore::new(Some(dir.clone()));
        let read_err = store
            .load_latest(repo_root)
            .expect_err("symlink read must be refused");
        assert!(read_err.contains("BASELINE_SYMLINK_REFUSED"), "got: {read_err}");

        let snap = ShieldBaseline {
            schema_version: "heav3ns-shield/v1".to_string(),
            engine_version: "0.2.0".to_string(),
            rule_count: 33,
            repo_root: repo_root.to_string(),
            content_merkle: "abc".to_string(),
            overall_score: 100,
            finding_ids: Vec::new(),
            critical_count: 0,
            high_count: 0,
            integrity_hash: String::new(),
        };
        let write_err = store
            .save_baseline(&snap)
            .expect_err("symlink write must be refused");
        assert!(
            write_err.contains("BASELINE_SYMLINK_REFUSED"),
            "got: {write_err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
