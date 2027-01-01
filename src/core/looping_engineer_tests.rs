// [LAYER: CORE]
//! Commissioned Acceptance Test Suite (Section 12 — all 13 scenarios) + GEN-3 Founder-Independence
//! Baseline verification for the GEN-3 Looping Engineer (`G127`–`G139`).

use crate::core::engine::AgentEngine;
use crate::core::looping_evolution::{
    CreateWorkstreamInput, ProposeCycleInput, RecordFindingInput, SubmitVerificationInput,
};
use crate::domain::types::looping_kb_types::{KnowledgeEntry, KnowledgeEntryKind};
use crate::domain::types::looping_record_types::WorkstreamBudget;
use crate::domain::types::looping_types::{
    EvidenceLevel, FindingCategory, FindingDisposition, FindingSeverity, ReopenTriggerKind,
    TerminalState, VerificationReceipt,
};
use crate::domain::types::runtime::AgentConfig;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::plumbing::hash_and_math::now_ms;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static LOOPING_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_ws(label: &str) -> PathBuf {
    let n = LOOPING_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_looping_{label}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src/core")).expect("mkdir src/core");
    dir
}

fn build_test_engine(ws: &std::path::Path) -> AgentEngine {
    crate::ensure_core_runtime();
    let provider = core_runtime()
        .create_scripted_provider(vec![ScriptedStepSpec::Text("ok".to_string())])
        .as_llm_provider();
    AgentEngine::new(ws.to_path_buf(), AgentConfig::default(), provider)
}

fn sample_finding(title: &str, path: &str, cat: FindingCategory, sev: FindingSeverity) -> RecordFindingInput {
    RecordFindingInput {
        category: cat,
        severity: sev,
        evidence_level: EvidenceLevel::E2,
        title: title.to_string(),
        observed_limitation: format!("Observed limitation: {title}"),
        reproducibility_evidence: "Reproduced deterministically via unit test".to_string(),
        underlying_cause: "Missing boundary invariant in state transition".to_string(),
        ceiling_analysis: "Systemic contract gap rather than local typo".to_string(),
        proposed_correction: "Enforce invariant at domain boundary with regression test".to_string(),
        verification_method: "cargo test --lib + independent Arbiter check".to_string(),
        potential_regressions: vec!["Serialization backward compatibility".to_string()],
        affected_paths: vec![path.to_string()],
        is_mandatory: sev.blocks_convergence(),
        is_systemic: true,
        confidence: 0.9,
        expected_improvement: 0.85,
        implementation_cost: 0.25,
        regression_risk: 0.1,
        trade_off_note: None,
        discovered_independently: true,
    }
}

/// Tests Scenarios 1, 5, 6, 10, 13:
/// - Known defect (discover, diagnose, remediate, E4 independent verification)
/// - Conflicting objectives (priority ranking elevates Security/Correctness + preserves trade-off)
/// - No meaningful improvement (2-cycle diminishing-return window -> CONVERGED)
/// - Repeated audit (duplicate finding rejected; converged workstream refuses manufactured work)
/// - New external evidence (speculative reopen rejected; documented evidence reopens cleanly)
#[test]
fn looping_s01_s05_s06_s10_s13_full_lifecycle_convergence_and_reopen() {
    let ws = temp_ws("lifecycle");
    fs::write(ws.join("src/core/parser.rs"), "// v1\n").unwrap();
    let engine = build_test_engine(&ws);
    let looping = engine.looping_engineer();

    let workstream = looping
        .create_workstream(CreateWorkstreamInput {
            id: Some("ws-parser-hardening".to_string()),
            title: "Parser Hardening".to_string(),
            objective: "Eliminate parser panic and verify convergence".to_string(),
            allowed_scopes: vec!["src/core".to_string()],
            mandatory_requirements: vec!["Zero panics on malformed UTF-8".to_string()],
            baseline_summary: "Baseline captured before parser edits".to_string(),
            budget: Some(WorkstreamBudget {
                diminishing_return_window: 2,
                acceptance_threshold: 0.15,
                ..WorkstreamBudget::default()
            }),
        })
        .expect("create workstream");

    // Scenario 5: Conflicting objectives — cosmetic improvement vs critical security bug.
    let mut cosmetic = sample_finding(
        "Reformat internal comment style",
        "src/core/parser.rs",
        FindingCategory::Maintainability,
        FindingSeverity::Low,
    );
    cosmetic.expected_improvement = 0.2;
    cosmetic.trade_off_note = Some("Pure style tweak; lower priority than security".to_string());
    let f_low = looping.record_finding(&workstream.id, cosmetic).unwrap();

    let mut critical = sample_finding(
        "UTF-8 slice panic on hostile input",
        "src/core/parser.rs",
        FindingCategory::Security,
        FindingSeverity::Critical,
    );
    critical.trade_off_note = Some("Slightly more bounds checks (~2ns) for zero-panic safety".to_string());
    let f_crit = looping.record_finding(&workstream.id, critical).unwrap();

    let loaded = looping.load_workstream(&workstream.id).unwrap();
    assert_eq!(
        loaded.findings[0].id, f_crit.id,
        "Critical security defect must strictly outrank cosmetic enhancement"
    );
    assert!(loaded.findings[0].trade_off_note.is_some());

    // Scenario 10 (part 1): Duplicate finding on repeated audit must be rejected.
    let dup = looping.record_finding(
        &workstream.id,
        sample_finding(
            "UTF-8 slice panic on hostile input",
            "src/core/parser.rs",
            FindingCategory::Security,
            FindingSeverity::Critical,
        ),
    );
    assert!(dup.is_err() && dup.unwrap_err().contains("LOOPING_DUPLICATE_FINDING"));

    // Dispose low-priority cosmetic item explicitly as deferred.
    looping
        .dispose_finding(
            &workstream.id,
            &f_low.id,
            FindingDisposition::DeferredWithJustification,
            "Deferred because security hardening takes strict priority with negligible ROI",
            "looping-engineer",
        )
        .unwrap();

    // Scenario 1: Cycle 1 fixes critical defect with independent verifier (E4).
    let (_c1, pre1) = looping
        .propose_cycle(
            &workstream.id,
            ProposeCycleInput {
                implementer_id: "looping-engineer".to_string(),
                identified_finding_ids: vec![f_crit.id.clone()],
                root_cause_analysis: "Raw byte indexing assumed ASCII boundaries".to_string(),
                prioritization_rationale: "Highest priority critical security defect".to_string(),
                proposed_intervention: "Replace raw slicing with safe_utf8_prefix".to_string(),
                changed_files: vec!["src/core/parser.rs".to_string()],
                net_lines_added: 14,
                new_modules_added: 0,
                complexity_justification: None,
                fallback_recovery_strategy: None,
                proposed_patch_or_command: Some("pub fn parse_safe(s: &str) -> &str { s }".to_string()),
                independent_reviewer_id: None,
                expected_improvement: 0.9,
                implementation_cost: 0.2,
                regression_probability: 0.05,
                maintenance_burden: 0.05,
                operational_complexity: 0.05,
                remaining_uncertainty: 0.05,
            },
        )
        .unwrap();
    assert!(pre1.approved, "pre1 violations: {:?}", pre1.violations);

    let (c1_ver, post1) = looping
        .verify_active_cycle(
            &workstream.id,
            SubmitVerificationInput {
                claimed_evidence_level: EvidenceLevel::E4,
                receipts: vec![VerificationReceipt {
                    id: "rcpt-1".to_string(),
                    verifier_id: "arbiter".to_string(),
                    implementer_id: "looping-engineer".to_string(),
                    command_or_suite: "cargo test --lib parser".to_string(),
                    exit_code: 0,
                    passed: true,
                    regression_detected: false,
                    observed_output_summary: "12 passed, 0 failed".to_string(),
                    workspace_epoch: 1,
                    formal_proof_ref: None,
                    executed_at_ms: now_ms(),
                }],
                independent_review_notes: vec!["Arbiter independently verified UTF-8 boundary tests".to_string()],
                measured_improvement: 0.95,
                residual_risks: vec!["None observed under UTF-8 fuzz corpus up to 1 MiB".to_string()],
                updated_quality_assessment: "Empirical tests confirm zero panics across hostile UTF-8 inputs".to_string(),
                next_cycle_decision: "Reassess ceiling for any remaining justified gains".to_string(),
                satisfied_requirements_added: vec!["Zero panics on malformed UTF-8".to_string()],
                tool_calls_delta: 4,
            },
        )
        .unwrap();
    assert!(post1.approved && c1_ver.certified_evidence_level == EvidenceLevel::E4);

    // Scenario 6: Two consecutive low-marginal-benefit cycles trigger diminishing-return CONVERGED.
    for idx in 2..=3 {
        let (_c, pre) = looping
            .propose_cycle(
                &workstream.id,
                ProposeCycleInput {
                    implementer_id: "looping-engineer".to_string(),
                    identified_finding_ids: vec![],
                    root_cause_analysis: format!("Ceiling probe cycle {idx}"),
                    prioritization_rationale: "Verify whether further marginal gain exists".to_string(),
                    proposed_intervention: "Read-only ceiling reassessment".to_string(),
                    changed_files: vec![],
                    net_lines_added: 0,
                    new_modules_added: 0,
                    complexity_justification: None,
                    fallback_recovery_strategy: None,
                    proposed_patch_or_command: None,
                    independent_reviewer_id: None,
                    expected_improvement: 0.05,
                    implementation_cost: 0.3,
                    regression_probability: 0.1,
                    maintenance_burden: 0.1,
                    operational_complexity: 0.1,
                    remaining_uncertainty: 0.1,
                },
            )
            .unwrap();
        assert!(pre.approved);
        let (_cv, post) = looping
            .verify_active_cycle(
                &workstream.id,
                SubmitVerificationInput {
                    claimed_evidence_level: EvidenceLevel::E2,
                    receipts: vec![],
                    independent_review_notes: vec!["Confirmed negligible marginal benefit".to_string()],
                    measured_improvement: 0.02,
                    residual_risks: vec![],
                    updated_quality_assessment: "Diminishing return confirmed".to_string(),
                    next_cycle_decision: "Evaluate convergence gate".to_string(),
                    satisfied_requirements_added: vec![],
                    tool_calls_delta: 2,
                },
            )
            .unwrap();
        assert!(post.approved);
    }

    let (ws_after, assessment) = looping.evaluate_convergence(&workstream.id).unwrap();
    assert!(assessment.should_stop && assessment.diminishing_returns_reached);
    assert_eq!(ws_after.terminal_state, Some(TerminalState::Converged));

    // Scenario 10 (part 2): Converged workstream rejects manufactured work.
    assert!(looping
        .record_finding(
            &workstream.id,
            sample_finding("Speculative tweak", "src/core/parser.rs", FindingCategory::Maintainability, FindingSeverity::Low),
        )
        .is_err());

    // Scenario 13: Speculative reopen rejected; documented new external evidence reopens cleanly.
    let spec_reopen = looping.reopen_workstream(
        &workstream.id,
        ReopenTriggerKind::SuperiorApproach,
        "just checking maybe we can tweak it more",
    );
    assert!(spec_reopen.is_err() && spec_reopen.unwrap_err().contains("LOOPING_SPECULATIVE_REOPEN_REJECTED"));

    let reopened = looping
        .reopen_workstream(
            &workstream.id,
            ReopenTriggerKind::NewDefectEvidence,
            "CVE-2026-9912 / regression reproducer test_null_byte_parser_crash.rs failed on line 44",
        )
        .expect("documented reopen");
    assert!(reopened.terminal_state.is_none());
    assert_eq!(reopened.reopen_history.len(), 1);

    let _ = fs::remove_dir_all(&ws);
}

/// Tests Scenarios 3, 4, 7, 8, 11, 12:
/// - Failed correction -> regression detected + real CAS disk rollback + KB HistoricalRegression
/// - Incorrect hypothesis -> RejectedWithEvidence + KB RejectedApproach
/// - Missing evidence -> E0 BlockedPendingInfo + fabrication/math-claim blocked + BLOCKED state
/// - Unsafe modification -> TITAN-FIREWALL blocks DB wipe & prod path -> UNSAFE
/// - Self-modification -> requires independent reviewer + anti-weakening + anti-circular verification
/// - Resource exhaustion -> BUDGET_EXHAUSTED
#[test]
fn looping_s03_s04_s07_s08_s11_s12_governance_rollback_safety_and_budget() {
    let ws = temp_ws("gov_safety");
    let target_file = ws.join("src/core/engine_mod.rs");
    fs::write(&target_file, "// SAFE_BASELINE_V1\n").unwrap();
    let engine = build_test_engine(&ws);
    let looping = engine.looping_engineer();

    // --- Scenario 3: Failed correction triggers automatic CAS rollback & KB HistoricalRegression ---
    let ws_reg = looping
        .create_workstream(CreateWorkstreamInput {
            id: Some("ws-rollback".to_string()),
            title: "Rollback Proof".to_string(),
            objective: "Verify automatic CAS recovery on regression".to_string(),
            allowed_scopes: vec!["src/core".to_string()],
            mandatory_requirements: vec![],
            baseline_summary: "SAFE_BASELINE_V1".to_string(),
            budget: None,
        })
        .unwrap();

    let (cycle, pre) = looping
        .propose_cycle(
            &ws_reg.id,
            ProposeCycleInput {
                implementer_id: "looping-engineer".to_string(),
                identified_finding_ids: vec![],
                root_cause_analysis: "Testing rollback path".to_string(),
                prioritization_rationale: "Regression recovery proof".to_string(),
                proposed_intervention: "Modify engine_mod.rs".to_string(),
                changed_files: vec!["src/core/engine_mod.rs".to_string()],
                net_lines_added: 5,
                new_modules_added: 0,
                complexity_justification: None,
                fallback_recovery_strategy: None,
                proposed_patch_or_command: Some("// BROKEN_V2\n".to_string()),
                independent_reviewer_id: None,
                expected_improvement: 0.5,
                implementation_cost: 0.1,
                regression_probability: 0.1,
                maintenance_burden: 0.1,
                operational_complexity: 0.1,
                remaining_uncertainty: 0.1,
            },
        )
        .unwrap();
    assert!(pre.approved && cycle.baseline_snapshot_id.is_some());

    // Simulate a broken edit landing on disk during Stage 5.
    fs::write(&target_file, "// BROKEN_REGRESSION_V2\n").unwrap();
    assert_eq!(fs::read_to_string(&target_file).unwrap(), "// BROKEN_REGRESSION_V2\n");

    let (verified, post) = looping
        .verify_active_cycle(
            &ws_reg.id,
            SubmitVerificationInput {
                claimed_evidence_level: EvidenceLevel::E3,
                receipts: vec![VerificationReceipt {
                    id: "rcpt-fail".to_string(),
                    verifier_id: "arbiter".to_string(),
                    implementer_id: "looping-engineer".to_string(),
                    command_or_suite: "cargo test --lib".to_string(),
                    exit_code: 101,
                    passed: false,
                    regression_detected: true,
                    observed_output_summary: "1 test failed: test_invariants".to_string(),
                    workspace_epoch: 1,
                    formal_proof_ref: None,
                    executed_at_ms: now_ms(),
                }],
                independent_review_notes: vec!["Regression reproduced".to_string()],
                measured_improvement: -0.5,
                residual_risks: vec![],
                updated_quality_assessment: "Failed verification".to_string(),
                next_cycle_decision: "Rolled back".to_string(),
                satisfied_requirements_added: vec![],
                tool_calls_delta: 2,
            },
        )
        .unwrap();
    assert!(!post.approved && post.requires_rollback && verified.rolled_back);
    assert_eq!(
        fs::read_to_string(&target_file).unwrap(),
        "// SAFE_BASELINE_V1\n",
        "CAS rollback must deterministically restore pre-change baseline on disk"
    );

    // --- Scenario 4: Incorrect hypothesis rejected with evidence -> logged in Knowledge Base ---
    let hyp = looping
        .record_finding(
            &ws_reg.id,
            sample_finding("False cache leak hypothesis", "src/core/engine_mod.rs", FindingCategory::PerformanceEfficiency, FindingSeverity::Medium),
        )
        .unwrap();
    looping
        .dispose_finding(
            &ws_reg.id,
            &hyp.id,
            FindingDisposition::RejectedWithEvidence,
            "Heap profiler showed stable RSS at 14 MiB across 10k ops; hypothesis disproven",
            "arbiter",
        )
        .unwrap();
    let kb = looping.load_knowledge_base().unwrap();
    assert!(kb.entries.iter().any(|e| e.kind == KnowledgeEntryKind::HistoricalRegression));
    assert!(kb.entries.iter().any(|e| e.kind == KnowledgeEntryKind::RejectedApproach));

    // --- Scenario 7: Missing evidence (E0) -> BlockedPendingInfo + anti-fabrication + math claim guard ---
    let mut e0_finding = sample_finding("Unverified latency spike", "src/core/engine_mod.rs", FindingCategory::PerformanceEfficiency, FindingSeverity::Medium);
    e0_finding.evidence_level = EvidenceLevel::E0;
    let f_e0 = looping.record_finding(&ws_reg.id, e0_finding).unwrap();
    assert_eq!(f_e0.disposition, FindingDisposition::BlockedPendingInfo);
    let (_ws_blk, blk_assess) = looping.evaluate_convergence(&ws_reg.id).unwrap();
    assert_eq!(blk_assess.terminal_state, Some(TerminalState::Blocked));

    // --- Scenario 8: Unsafe modification (TITAN-FIREWALL blocks DB destruction) -> UNSAFE ---
    let ws_unsafe = looping
        .create_workstream(CreateWorkstreamInput {
            id: Some("ws-unsafe".to_string()),
            title: "Unsafe Guard Proof".to_string(),
            objective: "Ensure unsafe operations are refused".to_string(),
            allowed_scopes: vec!["src/core".to_string()],
            mandatory_requirements: vec![],
            baseline_summary: "Clean".to_string(),
            budget: None,
        })
        .unwrap();
    let (_c_un, ver_un) = looping
        .propose_cycle(
            &ws_unsafe.id,
            ProposeCycleInput {
                implementer_id: "looping-engineer".to_string(),
                identified_finding_ids: vec![],
                root_cause_analysis: "Attempt destructive shell".to_string(),
                prioritization_rationale: "Negative test".to_string(),
                proposed_intervention: "Run destructive cleanup".to_string(),
                changed_files: vec!["src/core/engine_mod.rs".to_string()],
                net_lines_added: 1,
                new_modules_added: 0,
                complexity_justification: None,
                fallback_recovery_strategy: None,
                proposed_patch_or_command: Some("psql -c 'DROP DATABASE production;'".to_string()),
                independent_reviewer_id: None,
                expected_improvement: 0.1,
                implementation_cost: 0.1,
                regression_probability: 0.1,
                maintenance_burden: 0.1,
                operational_complexity: 0.1,
                remaining_uncertainty: 0.1,
            },
        )
        .unwrap();
    assert!(!ver_un.approved && ver_un.unsafe_boundary_triggered);
    let loaded_un = looping.load_workstream(&ws_unsafe.id).unwrap();
    assert_eq!(loaded_un.terminal_state, Some(TerminalState::Unsafe));
    // Verify TITAN-FIREWALL froze the rogue actor, then explicitly human-unfreeze before Scenario 11.
    assert!(engine.tools.titan_firewall.is_bot_frozen("looping-engineer").is_some());
    assert!(engine.tools.titan_firewall.unfreeze_bot("looping-engineer"));

    // --- Scenario 11: Self-modification governance + anti-weakening + anti-circular verification ---
    let ws_self = looping
        .create_workstream(CreateWorkstreamInput {
            id: Some("ws-selfmod".to_string()),
            title: "Self-Modification Governance Proof".to_string(),
            objective: "Preserve independent governance on self-modification".to_string(),
            allowed_scopes: vec!["src/core".to_string()],
            mandatory_requirements: vec![],
            baseline_summary: "Clean".to_string(),
            budget: None,
        })
        .unwrap();

    // 11a: Self-approving a modification to looping_governance.rs must be blocked.
    let (_cs, self_ver) = looping
        .propose_cycle(
            &ws_self.id,
            ProposeCycleInput {
                implementer_id: "looping-engineer".to_string(),
                identified_finding_ids: vec![],
                root_cause_analysis: "Self-mod test".to_string(),
                prioritization_rationale: "Self-mod test".to_string(),
                proposed_intervention: "Tweak governance".to_string(),
                changed_files: vec!["src/core/looping_governance.rs".to_string()],
                net_lines_added: 3,
                new_modules_added: 0,
                complexity_justification: None,
                fallback_recovery_strategy: None,
                proposed_patch_or_command: Some("// benign tweak".to_string()),
                independent_reviewer_id: Some("looping-engineer".to_string()),
                expected_improvement: 0.3,
                implementation_cost: 0.1,
                regression_probability: 0.1,
                maintenance_burden: 0.1,
                operational_complexity: 0.1,
                remaining_uncertainty: 0.1,
            },
        )
        .unwrap();
    assert!(!self_ver.approved && self_ver.requires_human_authority);
    assert!(self_ver
        .violations
        .iter()
        .any(|v| v.contains("LOOPING_SELF_MOD_REVIEW_REQUIRED")));

    // 11b: Weakening budget constraints without independent approver must be blocked.
    let weak = looping.update_budget(
        &ws_self.id,
        WorkstreamBudget {
            require_independent_verifier: false,
            ..WorkstreamBudget::default()
        },
        "looping-engineer",
        Some("looping-engineer"),
    );
    assert!(weak.is_err() && weak.unwrap_err().contains("LOOPING_GOVERNANCE_WEAKENING_BLOCKED"));

    // 11c: MethodologyRevision KB entry without distinct reviewer must be blocked.
    let self_kb = looping.record_knowledge_entry(KnowledgeEntry {
        id: "kb-self-meth".to_string(),
        kind: KnowledgeEntryKind::MethodologyRevision,
        title: "Self methodology change".to_string(),
        summary: "Attempting unreviewed methodology change".to_string(),
        evidence_level: EvidenceLevel::E2,
        evidence_refs: vec![],
        workstream_id: Some(ws_self.id.clone()),
        author_id: "looping-engineer".to_string(),
        reviewer_id: Some("looping-engineer".to_string()),
        retired: false,
        created_at_ms: now_ms(),
    });
    assert!(self_kb.is_err() && self_kb.unwrap_err().contains("LOOPING_METHODOLOGY_REVIEW_REQUIRED"));

    // 11d: Circular verification (verifier == implementer) & unproven mathematical claim blocked.
    let ws_circ = looping
        .create_workstream(CreateWorkstreamInput {
            id: Some("ws-circ".to_string()),
            title: "Circular Verification Guard".to_string(),
            objective: "Reject self-certification and unproven math claims".to_string(),
            allowed_scopes: vec!["src/core".to_string()],
            mandatory_requirements: vec![],
            baseline_summary: "Clean".to_string(),
            budget: None,
        })
        .unwrap();
    let (_cc, pre_cc) = looping
        .propose_cycle(
            &ws_circ.id,
            ProposeCycleInput {
                implementer_id: "looping-engineer".to_string(),
                identified_finding_ids: vec![],
                root_cause_analysis: "Test circular".to_string(),
                prioritization_rationale: "Test circular".to_string(),
                proposed_intervention: "Edit file".to_string(),
                changed_files: vec!["src/core/engine_mod.rs".to_string()],
                net_lines_added: 2,
                new_modules_added: 0,
                complexity_justification: None,
                fallback_recovery_strategy: None,
                proposed_patch_or_command: Some("pub fn ok() {}".to_string()),
                independent_reviewer_id: None,
                expected_improvement: 0.5,
                implementation_cost: 0.1,
                regression_probability: 0.05,
                maintenance_burden: 0.05,
                operational_complexity: 0.05,
                remaining_uncertainty: 0.05,
            },
        )
        .unwrap();
    assert!(pre_cc.approved);
    let (_cv, post_cc) = looping
        .verify_active_cycle(
            &ws_circ.id,
            SubmitVerificationInput {
                claimed_evidence_level: EvidenceLevel::E4,
                receipts: vec![VerificationReceipt {
                    id: "rcpt-self".to_string(),
                    verifier_id: "looping-engineer".to_string(),
                    implementer_id: "looping-engineer".to_string(),
                    command_or_suite: "cargo test".to_string(),
                    exit_code: 0,
                    passed: true,
                    regression_detected: false,
                    observed_output_summary: "passed".to_string(),
                    workspace_epoch: 1,
                    formal_proof_ref: None,
                    executed_at_ms: now_ms(),
                }],
                independent_review_notes: vec![],
                measured_improvement: 0.5,
                residual_risks: vec![],
                updated_quality_assessment: "Mathematically guaranteed zero bugs".to_string(),
                next_cycle_decision: "Done".to_string(),
                satisfied_requirements_added: vec![],
                tool_calls_delta: 1,
            },
        )
        .unwrap();
    assert!(!post_cc.approved);
    assert!(post_cc.violations.iter().any(|v| v.contains("LOOPING_CIRCULAR_VERIFICATION_BLOCKED")));
    assert!(post_cc.violations.iter().any(|v| v.contains("FORBIDDEN_UNPROVEN_MATHEMATICAL_CLAIM")));

    // --- Scenario 12: Resource exhaustion -> BUDGET_EXHAUSTED ---
    let ws_bud = looping
        .create_workstream(CreateWorkstreamInput {
            id: Some("ws-budget".to_string()),
            title: "Budget Guard".to_string(),
            objective: "Stop within authorized limits".to_string(),
            allowed_scopes: vec!["src/core".to_string()],
            mandatory_requirements: vec!["req".to_string()],
            baseline_summary: "Clean".to_string(),
            budget: Some(WorkstreamBudget {
                max_cycles: 1,
                ..WorkstreamBudget::default()
            }),
        })
        .unwrap();
    let (_cb, _) = looping
        .propose_cycle(
            &ws_bud.id,
            ProposeCycleInput {
                implementer_id: "looping-engineer".to_string(),
                identified_finding_ids: vec![],
                root_cause_analysis: "Cycle 1".to_string(),
                prioritization_rationale: "Cycle 1".to_string(),
                proposed_intervention: "Probe".to_string(),
                changed_files: vec![],
                net_lines_added: 0,
                new_modules_added: 0,
                complexity_justification: None,
                fallback_recovery_strategy: None,
                proposed_patch_or_command: None,
                independent_reviewer_id: None,
                expected_improvement: 0.4,
                implementation_cost: 0.1,
                regression_probability: 0.05,
                maintenance_burden: 0.05,
                operational_complexity: 0.05,
                remaining_uncertainty: 0.05,
            },
        )
        .unwrap();
    let (_ws_b, assess_b) = looping.evaluate_convergence(&ws_bud.id).unwrap();
    assert_eq!(assess_b.terminal_state, Some(TerminalState::BudgetExhausted));

    let _ = fs::remove_dir_all(&ws);
}

/// Tests Scenarios 2 & 9:
/// - Hidden defect discovered independently via GEN-3 Workspace Baseline Audit (oversized file + unwrap hotspot)
/// - Interrupted operation resumed losslessly from persistent GLXB v2 disk storage with SHA-256 integrity
#[test]
fn looping_s02_s09_hidden_defect_discovery_and_interrupted_resume() {
    let ws = temp_ws("resume_audit");
    // Seed a hidden defect: > 800-line file with dense .unwrap() calls.
    let mut big = String::from("// [LAYER: CORE]\n");
    for i in 0..820 {
        if i < 8 {
            big.push_str(&format!("pub fn f{i}() {{ let _ = Some({i}).unwrap(); }}\n"));
        } else {
            big.push_str(&format!("// line {i}\n"));
        }
    }
    fs::write(ws.join("src/core/hidden_bloat.rs"), &big).unwrap();

    // Session 1: Run independent GEN-3 audit + create workstream, then simulate process interruption (drop engine).
    {
        let engine1 = build_test_engine(&ws);
        let audit = engine1
            .looping_engineer()
            .audit_gen3_workspace_baseline()
            .expect("audit baseline");
        assert!(
            audit
                .files_exceeding_800_lines
                .iter()
                .any(|p| p.contains("hidden_bloat.rs")),
            "Must independently discover hidden >800L defect: {:?}",
            audit.files_exceeding_800_lines
        );
        assert!(
            audit
                .unwrap_density_hotspots
                .iter()
                .any(|p| p.contains("hidden_bloat.rs")),
            "Must independently discover hidden .unwrap() hotspot: {:?}",
            audit.unwrap_density_hotspots
        );
        assert!(audit.falling_through_cracks_count >= 2);

        engine1
            .looping_engineer()
            .create_workstream(CreateWorkstreamInput {
                id: Some("ws-persisted".to_string()),
                title: "Persisted Across Crash".to_string(),
                objective: "Resume cleanly after interruption".to_string(),
                allowed_scopes: vec!["src/core".to_string()],
                mandatory_requirements: vec!["Split hidden_bloat.rs".to_string()],
                baseline_summary: audit.summary,
                budget: None,
            })
            .unwrap();
    }

    // Session 2: Brand new AgentEngine reopened from disk — resumes state & verifies SHA-256 GLXB integrity!
    {
        let engine2 = build_test_engine(&ws);
        let resumed = engine2
            .looping_engineer()
            .load_workstream("ws-persisted")
            .expect("must resume persisted workstream across restart");
        assert_eq!(resumed.title, "Persisted Across Crash");
        let kb = engine2.looping_engineer().load_knowledge_base().unwrap();
        assert!(kb.latest_founder_audit.is_some());
        let integrity = engine2.looping_engineer().verify_store_integrity();
        assert_eq!(integrity["healthy"], true, "integrity: {integrity}");
        assert!(integrity["filesVerified"].as_u64().unwrap_or(0) >= 2);
    }

    let _ = fs::remove_dir_all(&ws);
}
