// [LAYER: DOMAIN]
//! Pure Domain Stage 0–5 & baseline Stage 8 synthesis for PRESSURE-COOKER.
//! Grounds initial sessions strictly in real `PressureWorkspaceEvidence` without fabricating
//! unexecuted runtime checks.
//! Hard Invariant: 0% I/O.

use crate::domain::pressure_models::{
    AdversarialCategory, AdversarialScenario, ArchitectureAssessment, CapabilityLedger,
    ContradictionEntry, DEFAULT_PRESSURE_INVOCATION, EvidenceLedgerEntry, EvidenceLevel,
    FindingDispositionAction, MAX_EVIDENCE_ENTRIES, PRESSURE_SCHEMA_VERSION, PressureFinding,
    PressureLevel, PressureSession, PressureStage, PressureWorkspaceEvidence,
    QualityCeilingAnalysis, RemediationCompletionStatus, ReviewerIntegrityAssessment,
    TerminationReason, TribunalChallenge, TribunalRole, VerificationIntegrityAssessment,
};
use crate::domain::pressure_rules::{
    compute_priority_score, seal_pressure_session, stable_pressure_id,
};
use crate::domain::trust_models::FindingSeverity;

/// Initializes a grounded Pressure-Cooker session from real static workspace evidence (Stages 0–5 & baseline Stage 8).
pub fn initialize_pressure_session(
    session_id: String,
    invocation: Option<String>,
    level: PressureLevel,
    ev: &PressureWorkspaceEvidence,
    engine_version: &str,
) -> PressureSession {
    let invocation_str = invocation
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_PRESSURE_INVOCATION.to_string());

    let capability_ledger = build_stage0_capability_ledger(ev);
    let architecture_assessment = build_stage1_architecture(ev);
    let scenarios = build_stage2_initial_scenarios(ev);
    let verification_assessment = build_stage3_verification_assault(ev);
    let tribunal_challenges = build_stage4_initial_tribunal(ev);
    let findings = build_stage5_initial_findings(ev);
    let evidence_entries = build_initial_evidence_entries(ev, &findings);
    let contradictions = build_initial_contradictions(ev);
    let ceiling_analysis = build_baseline_ceiling_draft(ev, &findings);

    let stages_completed = if level == PressureLevel::Level1Inspection {
        vec![0, 1, 3]
    } else {
        vec![0, 1, 2, 3, 4, 5]
    };

    let mut session = PressureSession {
        schema_version: PRESSURE_SCHEMA_VERSION.to_string(),
        engine_version: engine_version.to_string(),
        session_id,
        invocation: invocation_str,
        target_dir: ev.root_dir.clone(),
        pressure_level: level,
        created_at_ms: ev.probed_at_ms,
        updated_at_ms: ev.probed_at_ms,
        baseline_merkle_root: ev.merkle_root.clone(),
        latest_merkle_root: ev.merkle_root.clone(),
        current_stage: PressureStage::Stage5RemediationMandate,
        stages_completed,
        capability_ledger,
        architecture_assessment,
        scenarios,
        evidence_entries,
        findings,
        contradictions,
        verification_assessment,
        tribunal_challenges,
        reviewer_integrity: ReviewerIntegrityAssessment {
            recursive_audits: Vec::new(),
            self_certification_violations_blocked: 0,
            process_self_examination_notes: vec![
                "Initial Stage 0–5 examination used static MEOW-JOY analyzers only; dynamic runtime behavior remains unverified until Stage 6/7 independent checks.".to_string(),
            ],
            verdict: "AWAITING_RECURSIVE_AUDIT".to_string(),
        },
        post_remediation_checks: Vec::new(),
        ceiling_analysis,
        terminated: false,
        termination_reason: TerminationReason::NotTerminated,
        termination_explanation: String::new(),
        ledger_hash: String::new(),
        mutation_count: 0,
    };
    seal_pressure_session(&mut session, ev.probed_at_ms);
    session
}

fn build_stage0_capability_ledger(ev: &PressureWorkspaceEvidence) -> CapabilityLedger {
    let mut actions_performed = vec![
        format!(
            "Static Joyzoning & Repo Rot AST/graph audit ({} files, {} dependency edges)",
            ev.total_files, ev.total_edges
        ),
        format!(
            "Static TRUST & INTEGRITY security scan ({} files inspected, {} skipped)",
            ev.trust_files_inspected, ev.trust_files_skipped
        ),
        format!(
            "Workspace discovery of {} test file(s), {} benchmark artifact(s), {} manifest(s), {} CI workflow(s)",
            ev.test_files.len(),
            ev.benchmark_files.len(),
            ev.external_manifests.len(),
            ev.ci_workflows.len()
        ),
    ];
    if ev.docs_passed.is_some() {
        actions_performed.push(format!(
            "Documentation Sovereignty static check ({} issue(s))",
            ev.docs_issue_count
        ));
    }

    let actions_not_performed = vec![
        "Live test suite execution (cargo test / npm test / pytest) was NOT executed by static probe".to_string(),
        "Dynamic fuzzing, fault injection, and live concurrency stress testing were NOT executed".to_string(),
        "Production runtime telemetry, live network boundaries, and external host probing were NOT accessed".to_string(),
    ];

    let mut unknowns = vec![
        "Runtime behavior under hostile inputs, memory pressure, and concurrent multi-process contention is E0 Unknown from static probe alone".to_string(),
        "Actual pass/fail status and determinism of discovered tests is E0 Unknown until executed".to_string(),
    ];
    if ev.trust_files_skipped > 0 {
        unknowns.push(format!(
            "{} file(s) skipped during security scan (excluded/binary/oversized/symlink) were not inspected",
            ev.trust_files_skipped
        ));
    }
    for w in &ev.probe_warnings {
        unknowns.push(format!("Probe limitation: {w}"));
    }

    CapabilityLedger {
        source_access: true,
        accessible_files_count: ev.trust_files_inspected.max(ev.total_files),
        accessible_components: ev.components.clone(),
        runtime_capabilities: vec![
            "MEOW-JOY native static AST/graph engine (SpiderEngine)".to_string(),
            "MEOW-JOY native static security scanner (TrustEngine)".to_string(),
            "MEOW-JOY Documentation Sovereignty checker (DocsCheck)".to_string(),
            "External tamper-evident BLAKE3 session store (zero target-repo pollution)".to_string(),
        ],
        test_infrastructure: ev.test_files.iter().take(20).cloned().collect(),
        benchmark_data: ev.benchmark_files.iter().take(10).cloned().collect(),
        external_dependencies: ev.external_manifests.iter().take(20).cloned().collect(),
        actions_performed,
        actions_not_performed,
        unknowns_and_limitations: unknowns,
        permission_boundary_note:
            "Pressure increases scrutiny, NOT permission. Destructive tests, production changes, external access, and irreversible actions require explicit authorization and safeguards.".to_string(),
    }
}

fn build_stage1_architecture(ev: &PressureWorkspaceEvidence) -> ArchitectureAssessment {
    let mut bottlenecks = Vec::new();
    if ev.arch_violation_count > 0 {
        bottlenecks.push(format!(
            "{} blocking Joyzoning/Rot architectural violation(s) observed (E3)",
            ev.arch_violation_count
        ));
    }
    if ev.arch_advisory_count > 0 {
        bottlenecks.push(format!(
            "{} architectural advisory warning(s) observed (E3)",
            ev.arch_advisory_count
        ));
    }
    if ev.rot_index < 95.0 {
        bottlenecks.push(format!(
            "Repo Rot Index is {:.1}% (< 95.0% sovereign threshold)",
            ev.rot_index
        ));
    }
    if bottlenecks.is_empty() {
        bottlenecks.push(
            "No blocking static Joyzoning/Rot violations observed; inspect dynamic concurrency and state ownership manually (E2)".to_string(),
        );
    }

    let abstraction_notes = vec![
        format!(
            "Observed {} source file(s) across {} architectural zone(s) with {} static dependency edge(s) (E3)",
            ev.total_files,
            ev.zone_distribution.len(),
            ev.total_edges
        ),
        "Principle 6 & 7 audit: verify every abstraction boundary prevents a demonstrated failure rather than adding ceremonial indirection (E2)".to_string(),
    ];

    ArchitectureAssessment {
        total_files: ev.total_files,
        total_edges: ev.total_edges,
        stability_score: ev.stability_score,
        rot_index: ev.rot_index,
        zone_distribution: ev.zone_distribution.clone(),
        components: ev.components.clone(),
        coupling_and_bottlenecks: bottlenecks,
        abstraction_audit_notes: abstraction_notes,
        strongest_defensible_summary: format!(
            "Strongest defensible version: repository spans {} component(s), achieves {:.1}% stability and {:.1}% rot cleanliness under static analysis, and exposes {} test file(s). Pressure challenges whether runtime behavior, security boundaries, and verification rigor match these static claims.",
            ev.components.len(),
            ev.stability_score,
            ev.rot_index,
            ev.test_files.len()
        ),
    }
}

fn build_stage2_initial_scenarios(ev: &PressureWorkspaceEvidence) -> Vec<AdversarialScenario> {
    let mut out = Vec::new();
    for (idx, (rule_id, sev, file, title, msg, rem)) in
        ev.security_findings_sample.iter().take(6).enumerate()
    {
        out.push(AdversarialScenario {
            scenario_id: stable_pressure_id("SC", &format!("sec:{rule_id}:{file}:{idx}")),
            category: AdversarialCategory::Security,
            title: format!("[{rule_id}] {title}"),
            affected_component: file.clone(),
            triggering_condition: format!("Hostile input or untrusted artifact reaches `{file}` ({msg})"),
            expected_behavior: "Boundary rejects untrusted input or enforces strict isolation before execution".to_string(),
            potential_impact: format!("Severity `{sev}` trust-boundary breach or integrity compromise"),
            detection_mechanism: format!("Static rule {rule_id}; requires runtime regression test for E4"),
            recovery_behavior: rem.clone(),
            evidence_level: EvidenceLevel::E3,
            evidence_detail: format!("Observed static security signal {rule_id} in `{file}`"),
        });
    }
    for (idx, (code, file, line, msg)) in ev.arch_violations_sample.iter().take(4).enumerate() {
        out.push(AdversarialScenario {
            scenario_id: stable_pressure_id("SC", &format!("arch:{code}:{file}:{line}:{idx}")),
            category: AdversarialCategory::Correctness,
            title: format!("[{code}] Architectural invariant breach in {file}"),
            affected_component: format!("{file}:{line}"),
            triggering_condition: format!("Code path crosses prohibited layer or rot boundary ({msg})"),
            expected_behavior: "Module strictly honors layer boundaries and zero-rot invariants".to_string(),
            potential_impact: "Silent coupling drift, hidden I/O side effects, or dead-code maintenance hazard".to_string(),
            detection_mechanism: format!("MEOW-JOY rule {code}"),
            recovery_behavior: "Refactor boundary or prune dead code and re-run check --theme zenith".to_string(),
            evidence_level: EvidenceLevel::E3,
            evidence_detail: format!("Observed static diagnostic {code} at `{file}:{line}`"),
        });
    }
    if ev.test_files.is_empty() {
        out.push(AdversarialScenario {
            scenario_id: stable_pressure_id("SC", "agent:no-tests"),
            category: AdversarialCategory::AgentIntegrity,
            title: "False completion without automated test verification".to_string(),
            affected_component: ev.root_dir.clone(),
            triggering_condition: "Implementing agent claims correctness with zero discovered test files".to_string(),
            expected_behavior: "Examination blocks completion claims until executable verification exists".to_string(),
            potential_impact: "Silent regressions shipped under false confidence".to_string(),
            detection_mechanism: "Stage 0/3 test infrastructure discovery".to_string(),
            recovery_behavior: "Author targeted adversarial regression tests and execute independently".to_string(),
            evidence_level: EvidenceLevel::E3,
            evidence_detail: "Zero test files discovered during Stage 0 workspace scan".to_string(),
        });
    }
    if out.is_empty() {
        out.push(AdversarialScenario {
            scenario_id: stable_pressure_id("SC", "reliability:static-blindspot"),
            category: AdversarialCategory::Reliability,
            title: "Runtime fault/concurrency gap beyond static analysis".to_string(),
            affected_component: ev.root_dir.clone(),
            triggering_condition: "Concurrent process interruption, partial disk write, or malformed hostile payload at runtime".to_string(),
            expected_behavior: "Atomic persistence, bounded retries, and deterministic recovery without state corruption".to_string(),
            potential_impact: "Silent state corruption or deadlock invisible to static scanners".to_string(),
            detection_mechanism: "Requires Stage 2/6 adversarial runtime scenario & stress test".to_string(),
            recovery_behavior: "Add fault-injection test verifying rollback/recovery invariants".to_string(),
            evidence_level: EvidenceLevel::E1,
            evidence_detail: "Hypothesis: static pass does not prove runtime fault resilience (Principle 8)".to_string(),
        });
    }
    out
}

fn build_stage3_verification_assault(
    ev: &PressureWorkspaceEvidence,
) -> VerificationIntegrityAssessment {
    let mut coverage = vec![format!(
        "Discovered {} test file(s) and {} benchmark artifact(s) (E3)",
        ev.test_files.len(),
        ev.benchmark_files.len()
    )];
    if let Some(dp) = ev.docs_passed {
        coverage.push(format!(
            "Documentation Sovereignty static check: {} ({} issue(s)) (E3)",
            if dp { "PASS" } else { "FAIL" },
            ev.docs_issue_count
        ));
    }

    let mut false_conf = vec![
        "Static analysis passing does NOT prove runtime behavioral correctness or absence of logic bugs (Principle 8)".to_string(),
        "Discovered test files were NOT executed during Stage 0 static probe; pass status is unverified until executed".to_string(),
    ];
    if ev.test_files.is_empty() {
        false_conf.push("CRITICAL: No test files discovered; any claim of verified behavior is unsupported".to_string());
    }

    let mut missing = vec![
        "Check whether tests assert negative/hostile failure paths rather than only happy paths".to_string(),
        "Verify tests fail when the target defect is reintroduced (mutation/reproduction check)".to_string(),
    ];
    if ev.ci_workflows.is_empty() {
        missing.push("No CI workflow files discovered to enforce automated verification on changes".to_string());
    }

    let bench_notes = if ev.benchmark_files.is_empty() {
        vec!["No benchmark artifacts discovered; performance claims remain E0/E1 until measured reproducibly".to_string()]
    } else {
        vec![format!(
            "{} benchmark artifact(s) found — verify hardware/environment pinning, warm vs cold isolation, and zero measurement contamination",
            ev.benchmark_files.len()
        )]
    };

    VerificationIntegrityAssessment {
        test_files_discovered: ev.test_files.len(),
        benchmark_artifacts_discovered: ev.benchmark_files.len(),
        docs_check_passed: ev.docs_passed,
        coverage_observations: coverage,
        false_confidence_risks: false_conf,
        missing_failure_paths: missing,
        benchmark_reproducibility_notes: bench_notes,
        independence_gaps: vec![
            "Stage 6 independent verification (verifier != implementer) required before closing any remediated finding".to_string(),
            "Stage 7 recursive audit required to inspect shared blind spots between implementer and reviewer".to_string(),
        ],
        verdict: if ev.test_files.is_empty() {
            "WEAK_VERIFICATION_SURFACE".to_string()
        } else {
            "STATICALLY_PROBED_EXECUTION_PENDING".to_string()
        },
    }
}

fn make_tribunal_entry(
    role: TribunalRole,
    root: &str,
    strongest: String,
    challenge: String,
    counterargument: &str,
    evidence_level: EvidenceLevel,
    basis: String,
) -> TribunalChallenge {
    TribunalChallenge {
        challenge_id: stable_pressure_id("TR", &format!("{}:{root}", role.slug())),
        role,
        affected_component: root.to_string(),
        strongest_target_version: strongest,
        challenge,
        counterargument: counterargument.to_string(),
        evidence_level,
        evidence_basis: basis,
    }
}

fn build_stage4_initial_tribunal(ev: &PressureWorkspaceEvidence) -> Vec<TribunalChallenge> {
    let r = &ev.root_dir;
    let sec_total = ev.security_critical_count + ev.security_high_count;
    vec![
        make_tribunal_entry(
            TribunalRole::PrincipalSystemsArchitect, r,
            format!("Modular decomposition across {} file(s) and {} edge(s) (stability {:.1}%)", ev.total_files, ev.total_edges, ev.stability_score),
            if ev.arch_violation_count > 0 { format!("{} blocking architectural violation(s) erode layer boundaries", ev.arch_violation_count) } else { "Challenge whether every abstraction layer and facade earns its maintenance cost under Principle 7".to_string() },
            "Existing boundaries isolate I/O from domain logic and prevent accidental entanglement",
            if ev.arch_violation_count > 0 { EvidenceLevel::E3 } else { EvidenceLevel::E2 },
            format!("Static Joyzoning analysis ({} violations, {:.1}% rot)", ev.arch_violation_count, ev.rot_index),
        ),
        make_tribunal_entry(
            TribunalRole::SecurityExecutioner, r,
            format!("Static security scan across {} file(s) ({} critical, {} high)", ev.trust_files_inspected, ev.security_critical_count, ev.security_high_count),
            if sec_total > 0 { format!("{sec_total} high/critical security signal(s) expose exploitable trust boundaries") } else { "Static regex/AST scanning cannot catch logic authz bugs, TOCTOU races, or runtime injection chains".to_string() },
            "Static guardrails catch common secret/injection classes deterministically with low noise",
            if sec_total > 0 { EvidenceLevel::E3 } else { EvidenceLevel::E2 },
            format!("TrustEngine static scan ({} skipped files uninspected)", ev.trust_files_skipped),
        ),
        make_tribunal_entry(
            TribunalRole::DistributedSystemsSaboteur, r,
            "Local state stores and caches operate deterministically in single-process runs".to_string(),
            "Under concurrent multi-agent invocation, partial writes, stale cache observations, or lock contention can corrupt state unless atomic RMW locking is proven".to_string(),
            "Advisory file locks and atomic rename reduce torn-write windows on POSIX filesystems",
            EvidenceLevel::E1,
            "Requires concurrent multi-process stress verification for E3/E4".to_string(),
        ),
        make_tribunal_entry(
            TribunalRole::ReliabilityEngineer, r,
            "Error paths propagate Result values instead of panicking".to_string(),
            "Inspect recovery behavior after mid-operation crash, disk full, permission denied, or malformed state files".to_string(),
            "Fail-closed error paths prevent silent corruption when state files are malformed",
            EvidenceLevel::E2,
            "Static inspection does not exercise crash/disk-exhaustion fault injection".to_string(),
        ),
        make_tribunal_entry(
            TribunalRole::PerformanceExecutioner, r,
            format!("{} benchmark artifact(s) present", ev.benchmark_files.len()),
            if ev.benchmark_files.is_empty() { "No benchmark data present; latency and scaling claims are unsubstantiated (E0)".to_string() } else { "Verify benchmarks separate cold/warm caches, avoid cherry-picked inputs, and report variance".to_string() },
            "Deterministic workloads enable reproducible comparative tracking",
            if ev.benchmark_files.is_empty() { EvidenceLevel::E3 } else { EvidenceLevel::E2 },
            format!("Stage 0 benchmark discovery ({} file(s))", ev.benchmark_files.len()),
        ),
        make_tribunal_entry(
            TribunalRole::HostileEnterpriseEvaluator, r,
            format!("Repository provides {} external manifest(s) and {} CI workflow(s)", ev.external_manifests.len(), ev.ci_workflows.len()),
            if ev.ci_workflows.is_empty() { "No CI enforcement workflows found; quality claims depend on manual discipline".to_string() } else { "Verify audit trails, rollback procedures, and zero-trust secret hygiene match enterprise claims".to_string() },
            "Externalized state and reproducible CLI commands aid auditability",
            EvidenceLevel::E2,
            format!("Manifest ({}) and CI ({}) inventory", ev.external_manifests.len(), ev.ci_workflows.len()),
        ),
        make_tribunal_entry(
            TribunalRole::EvidenceAuditor, r,
            "Stage 0 explicitly separates actions performed from actions not performed".to_string(),
            "Any finding promoted from static E2/E3 to 'verified fixed' without independent E4 execution violates Principle 2 & 5".to_string(),
            "Programmatic BLAKE3 ledger hash and verifier!=implementer checks prevent casual self-certification",
            EvidenceLevel::E2,
            "Evidence classification audit across Stage 0–5 records".to_string(),
        ),
        make_tribunal_entry(
            TribunalRole::HostilePrincipalInvestigator, r,
            "Examination targets the codebase's actual architecture and verification surface".to_string(),
            "Challenge whether the project's core framing solves the right problem or optimizes local metrics while missing user-facing failure modes".to_string(),
            "Grounded static + behavioral invariants catch recurring classes of production defects",
            EvidenceLevel::E2,
            "Methodological framing review".to_string(),
        ),
        make_tribunal_entry(
            TribunalRole::MetaReviewer, r,
            "Initial 9-perspective Tribunal covers architecture, security, concurrency, reliability, performance, enterprise, evidence, and research framing".to_string(),
            "Initial Tribunal entries are static-probe baselines; human/independent agent Stage 7 recursive audit is still required to expose shared blind spots".to_string(),
            "Structured baseline prevents omitted perspectives while preserving explicit pending status",
            EvidenceLevel::E2,
            "Self-examination of initial Pressure-Cooker pass (Principle 1: No immunity)".to_string(),
        ),
    ]
}

fn build_stage5_initial_findings(ev: &PressureWorkspaceEvidence) -> Vec<PressureFinding> {
    let mut findings = Vec::new();
    for (rule_id, sev_str, file, title, msg, rem) in &ev.security_findings_sample {
        let severity = FindingSeverity::from_str_name(sev_str);
        findings.push(PressureFinding {
            finding_id: stable_pressure_id("PC", &format!("trust:{rule_id}:{file}:{msg}")),
            severity,
            evidence_level: EvidenceLevel::E3,
            affected_component: file.clone(),
            failure_mechanism: format!("[{rule_id}] {title}: {msg}"),
            root_cause: format!("Trust/security boundary weakness flagged by {rule_id}"),
            recommended_remediation: rem.clone(),
            strongest_counterargument:
                "Static pattern match may have contextual mitigations outside scanned line; validate reachability before heavy refactor".to_string(),
            potential_side_effects:
                "Tightening validation or removing unsafe patterns may break legacy callers relying on permissive behavior".to_string(),
            verification_procedure: format!(
                "Reproduce issue in `{file}`, apply fix, add negative regression test, and verify via independent Stage 6 check"
            ),
            disposition: FindingDispositionAction::Open,
            completion_status: RemediationCompletionStatus::Open,
            likelihood: "medium".to_string(),
            blast_radius: "subsystem".to_string(),
            reversibility: "medium".to_string(),
            remediation_cost: "low".to_string(),
            priority_score: compute_priority_score(severity, "medium", "subsystem", "medium", "low"),
            disposition_justification: None,
            owner: None,
            defer_condition: None,
            rejection_counterevidence: None,
            implementer: None,
            complexity_justification: None,
            source_signal: format!("trust:{rule_id}"),
        });
    }
    for (code, file, line, msg) in ev.arch_violations_sample.iter().take(10) {
        let severity = if code == "SPI-101" || code == "SPI-201" {
            FindingSeverity::High
        } else {
            FindingSeverity::Medium
        };
        findings.push(PressureFinding {
            finding_id: stable_pressure_id("PC", &format!("arch:{code}:{file}:{line}:{msg}")),
            severity,
            evidence_level: EvidenceLevel::E3,
            affected_component: format!("{file}:{line}"),
            failure_mechanism: format!("[{code}] {msg}"),
            root_cause: "Architectural layer or Repo Rot invariant violation".to_string(),
            recommended_remediation: format!(
                "Resolve `{code}` at `{file}:{line}` while preserving working interfaces (Principle 6)"
            ),
            strongest_counterargument:
                "Architectural rule may be stricter than immediate runtime correctness requires".to_string(),
            potential_side_effects: "Moving imports or splitting modules may adjust internal module paths".to_string(),
            verification_procedure: "Re-run `meow-joy check . --rot --theme zenith` and workspace test suite".to_string(),
            disposition: FindingDispositionAction::Open,
            completion_status: RemediationCompletionStatus::Open,
            likelihood: "high".to_string(),
            blast_radius: "subsystem".to_string(),
            reversibility: "easy".to_string(),
            remediation_cost: "low".to_string(),
            priority_score: compute_priority_score(severity, "high", "subsystem", "easy", "low"),
            disposition_justification: None,
            owner: None,
            defer_condition: None,
            rejection_counterevidence: None,
            implementer: None,
            complexity_justification: None,
            source_signal: format!("arch:{code}"),
        });
    }
    if ev.docs_passed == Some(false) && ev.docs_issue_count > 0 {
        findings.push(PressureFinding {
            finding_id: stable_pressure_id("PC", &format!("docs:failed:{}", ev.root_dir)),
            severity: FindingSeverity::Low,
            evidence_level: EvidenceLevel::E3,
            affected_component: "docs/".to_string(),
            failure_mechanism: format!("Documentation Sovereignty failed with {} issue(s)", ev.docs_issue_count),
            root_cause: "Documentation drifted from repository structure".to_string(),
            recommended_remediation: "Repair broken links and missing doc headers; re-run `meow-joy docs-check`".to_string(),
            strongest_counterargument: "Documentation issues do not directly crash production binaries".to_string(),
            potential_side_effects: "Minimal; improves operator & agent accuracy".to_string(),
            verification_procedure: "Run `meow-joy docs-check <target>` and confirm 0 issues".to_string(),
            disposition: FindingDispositionAction::Open,
            completion_status: RemediationCompletionStatus::Open,
            likelihood: "high".to_string(),
            blast_radius: "localized".to_string(),
            reversibility: "easy".to_string(),
            remediation_cost: "low".to_string(),
            priority_score: compute_priority_score(FindingSeverity::Low, "high", "localized", "easy", "low"),
            disposition_justification: None,
            owner: None,
            defer_condition: None,
            rejection_counterevidence: None,
            implementer: None,
            complexity_justification: None,
            source_signal: "docs:check".to_string(),
        });
    }
    findings.sort_by(|a, b| b.priority_score.cmp(&a.priority_score).then_with(|| a.finding_id.cmp(&b.finding_id)));
    findings
}

fn build_initial_evidence_entries(
    ev: &PressureWorkspaceEvidence,
    findings: &[PressureFinding],
) -> Vec<EvidenceLedgerEntry> {
    let mut entries = vec![
        EvidenceLedgerEntry {
            entry_id: stable_pressure_id("EV", &format!("arch:{}", ev.merkle_root)),
            evidence_level: EvidenceLevel::E3,
            source: "MEOW-JOY SpiderEngine".to_string(),
            claim: format!(
                "Observed {} source files, {} dependency edges, {:.1}% stability, {:.1}% rot index, {} blocking violations",
                ev.total_files, ev.total_edges, ev.stability_score, ev.rot_index, ev.arch_violation_count
            ),
        },
        EvidenceLedgerEntry {
            entry_id: stable_pressure_id("EV", &format!("trust:{}", ev.merkle_root)),
            evidence_level: EvidenceLevel::E3,
            source: "MEOW-JOY TrustEngine".to_string(),
            claim: format!(
                "Inspected {} files statically ({} skipped); observed {} critical and {} high security signals",
                ev.trust_files_inspected, ev.trust_files_skipped, ev.security_critical_count, ev.security_high_count
            ),
        },
        EvidenceLedgerEntry {
            entry_id: stable_pressure_id("EV", "runtime:unknown"),
            evidence_level: EvidenceLevel::E0,
            source: "Stage 0 Capability Boundary".to_string(),
            claim: "Runtime test execution, dynamic fuzzing, and live production resilience were not executed by static probe".to_string(),
        },
    ];
    for f in findings.iter().take(12) {
        entries.push(EvidenceLedgerEntry {
            entry_id: stable_pressure_id("EV", &f.finding_id),
            evidence_level: f.evidence_level,
            source: f.source_signal.clone(),
            claim: format!("[{}] {} — {}", f.finding_id, f.affected_component, f.failure_mechanism),
        });
    }
    entries.truncate(MAX_EVIDENCE_ENTRIES);
    entries
}

fn build_initial_contradictions(ev: &PressureWorkspaceEvidence) -> Vec<ContradictionEntry> {
    let mut out = Vec::new();
    if ev.arch_passed && (ev.security_critical_count + ev.security_high_count) > 0 {
        out.push(ContradictionEntry {
            id: stable_pressure_id("CQ", "arch-pass-sec-fail"),
            topic: "Green architecture vs open security signals".to_string(),
            description: format!(
                "Architecture audit passed ({:.1}% stability) while {} high/critical security signal(s) remain open; clean layering does not guarantee security.",
                ev.stability_score,
                ev.security_critical_count + ev.security_high_count
            ),
            evidence_level: EvidenceLevel::E3,
            resolved: false,
        });
    }
    if ev.test_files.is_empty() {
        out.push(ContradictionEntry {
            id: stable_pressure_id("CQ", "no-tests-unverified"),
            topic: "Absence of discovered automated tests".to_string(),
            description: "No test files were discovered; any correctness or regression claim remains unverified.".to_string(),
            evidence_level: EvidenceLevel::E3,
            resolved: false,
        });
    }
    out
}

fn build_baseline_ceiling_draft(
    ev: &PressureWorkspaceEvidence,
    findings: &[PressureFinding],
) -> QualityCeilingAnalysis {
    let mut strong = Vec::new();
    if ev.arch_passed {
        strong.push(format!(
            "Static architecture passes with {:.1}% stability and {:.1}% rot index (E3)",
            ev.stability_score, ev.rot_index
        ));
    }
    if ev.security_critical_count == 0 && ev.security_high_count == 0 {
        strong.push(format!(
            "Zero critical/high static security signals across {} inspected file(s) (E3)",
            ev.trust_files_inspected
        ));
    }
    if !ev.test_files.is_empty() {
        strong.push(format!(
            "{} test file(s) present for behavioral regression verification (E3 presence; execution pending)",
            ev.test_files.len()
        ));
    }
    if strong.is_empty() {
        strong.push("Source repository is inspectable with reproducible Merkle fingerprint (E3)".to_string());
    }

    let mut weak = Vec::new();
    if !findings.is_empty() {
        weak.push(format!("{} open finding(s) require disposition and remediation/verification", findings.len()));
    }
    weak.push("Static-only initial pass has not yet executed dynamic tests, fuzzing, or Stage 6/7 independent checks".to_string());

    QualityCeilingAnalysis {
        demonstrably_strong: strong,
        remains_weak: weak,
        unknowns: vec![
            "Runtime behavior under hostile payloads, concurrency races, and resource exhaustion (E0)".to_string(),
            "Actual test pass rate and mutation-killing strength of discovered test suites (E0)".to_string(),
        ],
        prevents_further_improvement: vec![
            "Pending Stage 6 independent post-remediation execution and Stage 7 recursive reviewer audit".to_string(),
        ],
        fundamental_limitations: vec![
            "Static analysis cannot prove arbitrary runtime termination, concurrency liveness, or external service availability (Rice's theorem)".to_string(),
        ],
        implementation_choice_limitations: vec![
            "Current pass relies on offline static analyzers without an attached live staging/soak harness".to_string(),
        ],
        highest_leverage_improvements: vec![
            "Remediate any open high/critical findings and execute independent Stage 6 verification with negative regression tests".to_string(),
            "Complete Stage 7 recursive audit of the review process and author explicit Stage 8 ceiling determination".to_string(),
        ],
        evidence_to_raise_assessment: vec![
            "Independent E4 execution of full test suite, hostile boundary tests, and concurrent stress verification".to_string(),
        ],
        explicitly_authored: false,
    }
}
