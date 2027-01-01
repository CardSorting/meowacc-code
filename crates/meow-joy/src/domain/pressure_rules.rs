// [LAYER: DOMAIN]
//! Pure Domain rule engine for PRESSURE-COOKER (HEAV3NS Transferable Adversarial Engineering Skill).
//! Enforces BLAKE3 tamper-evidence, Principle 2 evidence anti-promotion, Principle 4 mandatory
//! dispositions, Principle 5 no-self-certification, Principle 7 complexity justification, Stage 7
//! recursive reviewer scrutiny, Section VI termination gating, and `explain` doctrine lookup.
//! Hard Invariant: 0% I/O.

use crate::domain::pressure_models::{
    AdversarialScenario, ComplexityJustification, EvidenceLedgerEntry, EvidenceLevel,
    FindingDispositionAction, MAX_EVIDENCE_ENTRIES, PostRemediationCheck, PressureCeilingRequest,
    PressureDispositionRequest, PressureFinding, PressureFindingRequest, PressureLedgerIntegrity,
    PressureLevel, PressureRecursiveRequest, PressureScenarioRequest, PressureSession,
    PressureStage, PressureTerminateRequest, PressureTribunalRequest, PressureVerifyRequest,
    QualityCeilingAnalysis, RecursiveAuditEntry, RemediationCompletionStatus,
    TerminationConditionCheck, TerminationGateReport, TerminationReason, TribunalChallenge,
};
use crate::domain::trust_models::FindingSeverity;
use crate::plumbing::rot_healer::blake3_hex;
use std::collections::HashSet;

fn mark_stage(stages: &mut Vec<u8>, stage: PressureStage) {
    let n = stage.numeric();
    if !stages.contains(&n) {
        stages.push(n);
        stages.sort_unstable();
    }
}

fn push_bounded_evidence(session: &mut PressureSession, entry: EvidenceLedgerEntry) {
    if session.evidence_entries.len() >= MAX_EVIDENCE_ENTRIES {
        let drop_n = session.evidence_entries.len() + 1 - MAX_EVIDENCE_ENTRIES;
        session.evidence_entries.drain(0..drop_n);
    }
    session.evidence_entries.push(entry);
}

pub fn stable_pressure_id(prefix: &str, seed: &str) -> String {
    let hex = blake3_hex(seed.as_bytes());
    format!("{prefix}-{}", &hex[..12])
}

/// Priority formula weighing severity, likelihood, blast radius, reversibility, and remediation cost.
pub fn compute_priority_score(
    severity: FindingSeverity,
    likelihood: &str,
    blast_radius: &str,
    reversibility: &str,
    cost: &str,
) -> u32 {
    let sev_pts = match severity {
        FindingSeverity::Critical => 50,
        FindingSeverity::High => 35,
        FindingSeverity::Medium => 20,
        FindingSeverity::Low => 10,
        FindingSeverity::Info => 3,
    };
    let rank = |s: &str| match s.trim().to_ascii_lowercase().as_str() {
        "critical" | "very-high" | "system-wide" | "irreversible" => 20,
        "high" | "wide" | "hard" => 15,
        "medium" | "moderate" | "subsystem" => 10,
        "low" | "localized" | "easy" | "trivial" => 5,
        _ => 8,
    };
    let cost_bonus = match cost.trim().to_ascii_lowercase().as_str() {
        "low" | "trivial" => 10,
        "medium" | "moderate" => 6,
        _ => 2,
    };
    sev_pts + rank(likelihood) + rank(blast_radius) + (rank(reversibility) / 2) + cost_bonus
}

pub fn compute_pressure_ledger_hash(session: &PressureSession) -> String {
    let mut clone = session.clone();
    clone.ledger_hash.clear();
    let payload = serde_json::to_vec(&clone).unwrap_or_default();
    blake3_hex(&payload)
}

pub fn seal_pressure_session(session: &mut PressureSession, updated_at_ms: u64) {
    session.updated_at_ms = updated_at_ms;
    session.mutation_count += 1;
    session.ledger_hash = compute_pressure_ledger_hash(session);
}

pub fn verify_pressure_ledger_integrity(session: &PressureSession) -> PressureLedgerIntegrity {
    let actual = compute_pressure_ledger_hash(session);
    let verified = !session.ledger_hash.is_empty() && session.ledger_hash == actual;
    PressureLedgerIntegrity {
        verified,
        expected_hash: session.ledger_hash.clone(),
        actual_hash: actual,
        detail: if verified {
            format!(
                "BLAKE3 session seal verified ({} mutations, {} finding(s))",
                session.mutation_count,
                session.findings.len()
            )
        } else {
            "Session ledger hash mismatch: persisted Pressure-Cooker state was modified outside engine".to_string()
        },
    }
}

pub fn validate_complexity_justification(cj: &ComplexityJustification) -> Result<(), String> {
    if cj.failure_prevented.trim().is_empty()
        || cj.why_existing_insufficient.trim().is_empty()
        || cj.operational_cost.trim().is_empty()
        || cj.new_failure_modes.trim().is_empty()
        || cj.verification_method.trim().is_empty()
    {
        return Err(
            "Principle 7 violation (Complexity must earn its existence): all 5 complexity justification fields must be non-empty"
                .to_string(),
        );
    }
    Ok(())
}

pub fn add_scenario_to_session(
    session: &mut PressureSession,
    req: &PressureScenarioRequest,
    now_ms: u64,
) -> Result<AdversarialScenario, String> {
    if req.title.trim().is_empty() || req.triggering_condition.trim().is_empty() {
        return Err("Scenario requires non-empty `title` and `triggering_condition`".to_string());
    }
    if req.evidence_level == EvidenceLevel::E4 {
        return Err(
            "Principle 2 violation: scenarios cannot be created directly at E4 without an independent verification path"
                .to_string(),
        );
    }
    let seed = format!(
        "{}:{}:{}:{}",
        req.category.as_str(),
        req.affected_component,
        req.title,
        session.scenarios.len()
    );
    let scenario = AdversarialScenario {
        scenario_id: stable_pressure_id("SC", &seed),
        category: req.category,
        title: req.title.trim().to_string(),
        affected_component: req.affected_component.trim().to_string(),
        triggering_condition: req.triggering_condition.trim().to_string(),
        expected_behavior: req.expected_behavior.trim().to_string(),
        potential_impact: req.potential_impact.trim().to_string(),
        detection_mechanism: req.detection_mechanism.trim().to_string(),
        recovery_behavior: req.recovery_behavior.trim().to_string(),
        evidence_level: req.evidence_level,
        evidence_detail: req.evidence_detail.trim().to_string(),
    };
    session.scenarios.push(scenario.clone());
    push_bounded_evidence(
        session,
        EvidenceLedgerEntry {
            entry_id: stable_pressure_id("EV", &scenario.scenario_id),
            evidence_level: scenario.evidence_level,
            source: format!("Stage 2 Scenario ({})", scenario.category.as_str()),
            claim: format!("[{}] {} — {}", scenario.scenario_id, scenario.title, scenario.evidence_detail),
        },
    );
    mark_stage(&mut session.stages_completed, PressureStage::Stage2AdversarialAssault);
    seal_pressure_session(session, now_ms);
    Ok(scenario)
}

pub fn add_tribunal_challenge(
    session: &mut PressureSession,
    req: &PressureTribunalRequest,
    now_ms: u64,
) -> Result<TribunalChallenge, String> {
    if req.challenge.trim().is_empty() || req.counterargument.trim().is_empty() {
        return Err(
            "Stage 4 Tribunal violation: substantive `challenge` and `counterargument` are both required"
                .to_string(),
        );
    }
    let seed = format!(
        "{}:{}:{}:{}",
        req.role.slug(),
        req.affected_component,
        req.challenge,
        session.tribunal_challenges.len()
    );
    let ch = TribunalChallenge {
        challenge_id: stable_pressure_id("TR", &seed),
        role: req.role,
        affected_component: req.affected_component.trim().to_string(),
        strongest_target_version: req.strongest_target_version.trim().to_string(),
        challenge: req.challenge.trim().to_string(),
        counterargument: req.counterargument.trim().to_string(),
        evidence_level: req.evidence_level,
        evidence_basis: req.evidence_basis.trim().to_string(),
    };
    session.tribunal_challenges.push(ch.clone());
    mark_stage(&mut session.stages_completed, PressureStage::Stage4Tribunal);
    seal_pressure_session(session, now_ms);
    Ok(ch)
}

pub fn add_finding_to_session(
    session: &mut PressureSession,
    req: &PressureFindingRequest,
    now_ms: u64,
) -> Result<PressureFinding, String> {
    if req.affected_component.trim().is_empty()
        || req.failure_mechanism.trim().is_empty()
        || req.root_cause.trim().is_empty()
        || req.recommended_remediation.trim().is_empty()
    {
        return Err(
            "Stage 5 Finding requires non-empty `affected_component`, `failure_mechanism`, `root_cause`, and `recommended_remediation`"
                .to_string(),
        );
    }
    if req.evidence_level == EvidenceLevel::E4 {
        return Err(
            "Principle 2 & 5 violation: cannot create a finding directly at E4; independent Stage 6 verification is required for E4"
                .to_string(),
        );
    }
    if let Some(ref cj) = req.complexity_justification {
        validate_complexity_justification(cj)?;
    }
    let seed = format!(
        "{}:{}:{}:{}",
        req.affected_component,
        req.failure_mechanism,
        req.root_cause,
        session.findings.len()
    );
    let finding = PressureFinding {
        finding_id: stable_pressure_id("PC", &seed),
        severity: req.severity,
        evidence_level: req.evidence_level,
        affected_component: req.affected_component.trim().to_string(),
        failure_mechanism: req.failure_mechanism.trim().to_string(),
        root_cause: req.root_cause.trim().to_string(),
        recommended_remediation: req.recommended_remediation.trim().to_string(),
        strongest_counterargument: req.strongest_counterargument.trim().to_string(),
        potential_side_effects: req.potential_side_effects.trim().to_string(),
        verification_procedure: req.verification_procedure.trim().to_string(),
        disposition: FindingDispositionAction::Open,
        completion_status: RemediationCompletionStatus::Open,
        likelihood: req.likelihood.trim().to_string(),
        blast_radius: req.blast_radius.trim().to_string(),
        reversibility: req.reversibility.trim().to_string(),
        remediation_cost: req.remediation_cost.trim().to_string(),
        priority_score: compute_priority_score(
            req.severity,
            &req.likelihood,
            &req.blast_radius,
            &req.reversibility,
            &req.remediation_cost,
        ),
        disposition_justification: None,
        owner: None,
        defer_condition: None,
        rejection_counterevidence: None,
        implementer: None,
        complexity_justification: req.complexity_justification.clone(),
        source_signal: "manual:stage5".to_string(),
    };
    session.findings.push(finding.clone());
    session.findings.sort_by(|a, b| {
        b.priority_score
            .cmp(&a.priority_score)
            .then_with(|| a.finding_id.cmp(&b.finding_id))
    });
    push_bounded_evidence(
        session,
        EvidenceLedgerEntry {
            entry_id: stable_pressure_id("EV", &finding.finding_id),
            evidence_level: finding.evidence_level,
            source: "Stage 5 Finding".to_string(),
            claim: format!(
                "[{}] ({}) {} — {}",
                finding.finding_id,
                finding.severity.as_str(),
                finding.affected_component,
                finding.failure_mechanism
            ),
        },
    );
    mark_stage(&mut session.stages_completed, PressureStage::Stage5RemediationMandate);
    seal_pressure_session(session, now_ms);
    Ok(finding)
}

/// Principle 4 (No Ceremonial Criticism): enforces explicit, justified disposition on every finding.
pub fn apply_finding_disposition(
    session: &mut PressureSession,
    req: &PressureDispositionRequest,
    now_ms: u64,
) -> Result<PressureFinding, String> {
    if let Some(ref cj) = req.complexity_justification {
        validate_complexity_justification(cj)?;
    }
    let clean_opt = |o: &Option<String>| {
        o.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let justification = clean_opt(&req.justification);
    let owner = clean_opt(&req.owner);
    let condition = clean_opt(&req.condition);
    let counterevidence = clean_opt(&req.counterevidence);
    let implementer = clean_opt(&req.implementer);

    match req.action {
        FindingDispositionAction::Accept if justification.is_none() => {
            return Err("Principle 4 violation: `accept` disposition requires an explicit `--justification`".to_string());
        }
        FindingDispositionAction::Defer if owner.is_none() || condition.is_none() => {
            return Err("Principle 4 violation: `defer` disposition requires BOTH `--owner` and `--condition`".to_string());
        }
        FindingDispositionAction::Reject if counterevidence.is_none() => {
            return Err("Principle 4 violation: `reject` disposition requires concrete `--counterevidence`".to_string());
        }
        _ => {}
    }

    let finding = session
        .findings
        .iter_mut()
        .find(|f| f.finding_id == req.finding_id)
        .ok_or_else(|| format!("Finding `{}` not found in session `{}`", req.finding_id, session.session_id))?;

    finding.disposition = req.action;
    finding.disposition_justification = justification.or_else(|| finding.disposition_justification.clone());
    if owner.is_some() { finding.owner = owner; }
    if condition.is_some() { finding.defer_condition = condition; }
    if counterevidence.is_some() { finding.rejection_counterevidence = counterevidence; }
    if implementer.is_some() { finding.implementer = implementer; }
    if req.complexity_justification.is_some() {
        finding.complexity_justification = req.complexity_justification.clone();
    }
    finding.completion_status = match req.action {
        FindingDispositionAction::Open => RemediationCompletionStatus::Open,
        FindingDispositionAction::Remediate => RemediationCompletionStatus::RemediatedUnverified,
        FindingDispositionAction::Accept => RemediationCompletionStatus::AcceptedResidual,
        FindingDispositionAction::Defer => RemediationCompletionStatus::Deferred,
        FindingDispositionAction::Reject => RemediationCompletionStatus::Rejected,
    };

    let updated = finding.clone();
    mark_stage(&mut session.stages_completed, PressureStage::Stage5RemediationMandate);
    seal_pressure_session(session, now_ms);
    Ok(updated)
}

/// Stage 6 (Post-Remediation Assault): strictly enforces Principle 5 (No Self-Certification).
pub fn apply_post_remediation_check(
    session: &mut PressureSession,
    req: &PressureVerifyRequest,
    latest_merkle_root: String,
    workspace_delta_note: String,
    now_ms: u64,
) -> Result<PostRemediationCheck, String> {
    let verifier = req.verifier.trim().to_string();
    if verifier.is_empty() {
        return Err("Stage 6 requires non-empty `--verifier` identity".to_string());
    }
    if req.evidence_summary.trim().is_empty() {
        return Err("Principle 2 violation: Stage 6 verification requires non-empty `--evidence` supporting the claim".to_string());
    }
    let finding_idx = session
        .findings
        .iter()
        .position(|f| f.finding_id == req.finding_id)
        .ok_or_else(|| format!("Finding `{}` not found in session `{}`", req.finding_id, session.session_id))?;

    let implementer = req
        .implementer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| session.findings[finding_idx].implementer.clone())
        .ok_or_else(|| {
            "Principle 5 violation: `--implementer` must be specified (or recorded during `dispose`) to enforce No Self-Certification"
                .to_string()
        })?;

    if verifier.eq_ignore_ascii_case(&implementer) {
        session.reviewer_integrity.self_certification_violations_blocked += 1;
        return Err(format!(
            "Principle 5 violation (No Self-Certification): verifier `{verifier}` cannot independently certify work implemented by `{implementer}`"
        ));
    }

    let passed = req.defect_addressed
        && req.existing_behavior_intact
        && req.no_new_regressions
        && req.no_worse_failure_mode
        && req.tests_exercise_fix
        && req.reproducible;
    let evidence_level = if passed { EvidenceLevel::E4 } else { EvidenceLevel::E3 };

    let check = PostRemediationCheck {
        check_id: stable_pressure_id("VR", &format!("{}:{}:{now_ms}", req.finding_id, verifier)),
        finding_id: req.finding_id.clone(),
        verifier: verifier.clone(),
        implementer: implementer.clone(),
        checked_at_ms: now_ms,
        defect_addressed: req.defect_addressed,
        existing_behavior_intact: req.existing_behavior_intact,
        no_new_regressions: req.no_new_regressions,
        no_worse_failure_mode: req.no_worse_failure_mode,
        tests_exercise_fix: req.tests_exercise_fix,
        reproducible: req.reproducible,
        evidence_level,
        evidence_summary: req.evidence_summary.trim().to_string(),
        workspace_merkle_root: latest_merkle_root.clone(),
        workspace_delta_note,
        passed,
    };

    let f = &mut session.findings[finding_idx];
    f.implementer = Some(implementer);
    f.disposition = FindingDispositionAction::Remediate;
    if passed {
        f.completion_status = RemediationCompletionStatus::VerifiedClosed;
        f.evidence_level = EvidenceLevel::E4;
    } else {
        f.completion_status = RemediationCompletionStatus::RemediatedUnverified;
        if f.evidence_level < EvidenceLevel::E3 {
            f.evidence_level = EvidenceLevel::E3;
        }
    }

    session.latest_merkle_root = latest_merkle_root;
    session.post_remediation_checks.push(check.clone());
    push_bounded_evidence(
        session,
        EvidenceLedgerEntry {
            entry_id: stable_pressure_id("EV", &check.check_id),
            evidence_level,
            source: format!("Stage 6 Post-Remediation Assault by {verifier}"),
            claim: format!(
                "[{}] Post-remediation check {}: {}",
                check.finding_id,
                if passed { "PASSED (E4)" } else { "FAILED_REEXAMINATION" },
                check.evidence_summary
            ),
        },
    );
    session.current_stage = PressureStage::Stage6PostRemediationAssault;
    mark_stage(&mut session.stages_completed, PressureStage::Stage6PostRemediationAssault);
    seal_pressure_session(session, now_ms);
    Ok(check)
}

/// Stage 7 (Recursive Pressure): scrutinizes agents, reviewers, auditors, tools, and Pressure-Cooker itself.
pub fn apply_recursive_audit(
    session: &mut PressureSession,
    req: &PressureRecursiveRequest,
    now_ms: u64,
) -> Result<RecursiveAuditEntry, String> {
    let target_agent = req.target_agent.trim();
    let meta_reviewer = req.meta_reviewer.trim();
    if target_agent.is_empty() || meta_reviewer.is_empty() || req.challenge.trim().is_empty() {
        return Err("Stage 7 Recursive Pressure requires non-empty `target_agent`, `meta_reviewer`, and `challenge`".to_string());
    }
    if meta_reviewer.eq_ignore_ascii_case(target_agent) {
        session.reviewer_integrity.self_certification_violations_blocked += 1;
        return Err(format!(
            "Principle 5 / Stage 7 violation (No Reviewer Self-Certification): meta-reviewer `{meta_reviewer}` cannot audit `{target_agent}`"
        ));
    }

    let entry = RecursiveAuditEntry {
        audit_id: stable_pressure_id("RA", &format!("{target_agent}:{meta_reviewer}:{now_ms}")),
        target_role: req.target_role.trim().to_string(),
        target_agent: target_agent.to_string(),
        meta_reviewer: meta_reviewer.to_string(),
        audited_at_ms: now_ms,
        challenge: req.challenge.trim().to_string(),
        shared_assumptions: req.shared_assumptions.clone(),
        tool_failures: req.tool_failures.clone(),
        overstated_evidence: req.overstated_evidence.clone(),
        complexity_added: req.complexity_added.clone(),
        verification_limitations: req.verification_limitations.clone(),
        evidence_level: req.evidence_level,
    };

    session.reviewer_integrity.recursive_audits.push(entry.clone());
    session.reviewer_integrity.verdict = if !entry.overstated_evidence.is_empty() || !entry.tool_failures.is_empty() {
        "REVIEW_GAPS_EXPOSED".to_string()
    } else {
        "RECURSIVELY_EXAMINED".to_string()
    };
    push_bounded_evidence(
        session,
        EvidenceLedgerEntry {
            entry_id: stable_pressure_id("EV", &entry.audit_id),
            evidence_level: entry.evidence_level,
            source: format!("Stage 7 Recursive Pressure by {meta_reviewer}"),
            claim: format!("Examined {} ({}): {}", entry.target_agent, entry.target_role, entry.challenge),
        },
    );
    session.current_stage = PressureStage::Stage7RecursivePressure;
    mark_stage(&mut session.stages_completed, PressureStage::Stage7RecursivePressure);
    seal_pressure_session(session, now_ms);
    Ok(entry)
}

/// Stage 8 (Ceiling Determination): requires all 8 explicit ceiling elements.
pub fn apply_ceiling_analysis(
    session: &mut PressureSession,
    req: &PressureCeilingRequest,
    now_ms: u64,
) -> Result<QualityCeilingAnalysis, String> {
    let clean = |v: &[String]| -> Vec<String> {
        v.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
    };
    let analysis = QualityCeilingAnalysis {
        demonstrably_strong: clean(&req.demonstrably_strong),
        remains_weak: clean(&req.remains_weak),
        unknowns: clean(&req.unknowns),
        prevents_further_improvement: clean(&req.prevents_further_improvement),
        fundamental_limitations: clean(&req.fundamental_limitations),
        implementation_choice_limitations: clean(&req.implementation_choice_limitations),
        highest_leverage_improvements: clean(&req.highest_leverage_improvements),
        evidence_to_raise_assessment: clean(&req.evidence_to_raise_assessment),
        explicitly_authored: true,
    };
    if analysis.demonstrably_strong.is_empty()
        || analysis.remains_weak.is_empty()
        || analysis.unknowns.is_empty()
        || analysis.fundamental_limitations.is_empty()
        || analysis.highest_leverage_improvements.is_empty()
        || analysis.evidence_to_raise_assessment.is_empty()
    {
        return Err(
            "Stage 8 Ceiling Determination requires non-empty strong, weak, unknowns, fundamental limitations, highest-leverage improvements, and evidence needed"
                .to_string(),
        );
    }
    session.ceiling_analysis = analysis.clone();
    session.current_stage = PressureStage::Stage8CeilingDetermination;
    mark_stage(&mut session.stages_completed, PressureStage::Stage8CeilingDetermination);
    seal_pressure_session(session, now_ms);
    Ok(analysis)
}

fn push_gate_check(
    checks: &mut Vec<TerminationConditionCheck>,
    blocking: &mut Vec<String>,
    id: &str,
    condition: &str,
    status: &str,
    detail: String,
    block_msg: Option<String>,
) {
    if status == "BLOCK" {
        if let Some(m) = block_msg {
            blocking.push(m);
        }
    }
    checks.push(TerminationConditionCheck {
        id: id.to_string(),
        condition: condition.to_string(),
        status: status.to_string(),
        detail,
    });
}

/// Section VI — Evaluates all 7 Termination Conditions + BLAKE3 ledger integrity + Executive Verdict.
pub fn evaluate_termination_gate(session: &PressureSession) -> TerminationGateReport {
    let ledger_integrity = verify_pressure_ledger_integrity(session);
    let mut checks = Vec::new();
    let mut blocking_reasons = Vec::new();

    push_gate_check(
        &mut checks, &mut blocking_reasons, "T0", "Session ledger BLAKE3 integrity verified",
        if ledger_integrity.verified { "PASS" } else { "BLOCK" },
        ledger_integrity.detail.clone(),
        Some(format!("Tampered ledger: {}", ledger_integrity.detail)),
    );

    let scope_ok = session.stages_completed.contains(&0) && !session.capability_ledger.actions_performed.is_empty();
    push_gate_check(
        &mut checks, &mut blocking_reasons, "T1", "Examination scope is documented (Stage 0)",
        if scope_ok { "PASS" } else { "BLOCK" },
        format!("{} actions performed, {} not performed, {} unknowns recorded",
            session.capability_ledger.actions_performed.len(),
            session.capability_ledger.actions_not_performed.len(),
            session.capability_ledger.unknowns_and_limitations.len()),
        Some("Stage 0 examination scope & capability ledger incomplete".to_string()),
    );

    let open_critical_count = session.findings.iter().filter(|f| {
        f.severity == FindingSeverity::Critical
            && matches!(f.completion_status, RemediationCompletionStatus::Open | RemediationCompletionStatus::InProgress | RemediationCompletionStatus::RemediatedUnverified)
    }).count();
    push_gate_check(
        &mut checks, &mut blocking_reasons, "T2", "Critical findings remediated or explicitly disclosed",
        if open_critical_count == 0 { "PASS" } else { "BLOCK" },
        format!("{open_critical_count} unresolved critical finding(s)"),
        Some(format!("{open_critical_count} unresolved critical finding(s) cannot be silently marked complete")),
    );

    let unverified_remediation_count = session.findings.iter().filter(|f| f.completion_status == RemediationCompletionStatus::RemediatedUnverified).count();
    let weak_closed = session.findings.iter().filter(|f| f.completion_status == RemediationCompletionStatus::VerifiedClosed && f.evidence_level < EvidenceLevel::E3).count();
    push_gate_check(
        &mut checks, &mut blocking_reasons, "T3", "Remediation claims backed by E3/E4 independent evidence",
        if unverified_remediation_count == 0 && weak_closed == 0 { "PASS" } else { "BLOCK" },
        format!("{} post-remediation check(s); {} unverified remediation(s)", session.post_remediation_checks.len(), unverified_remediation_count),
        Some(format!("{unverified_remediation_count} remediated finding(s) await independent Stage 6 verification ({weak_closed} weakly evidenced)")),
    );

    let remediated_count = session.findings.iter().filter(|f| f.disposition == FindingDispositionAction::Remediate).count();
    let reg_ok = remediated_count == 0 || session.post_remediation_checks.iter().any(|c| c.no_new_regressions && c.existing_behavior_intact);
    push_gate_check(
        &mut checks, &mut blocking_reasons, "T4", "Regression risks examined (Stage 6)",
        if reg_ok { "PASS" } else { "BLOCK" },
        format!("{remediated_count} remediation(s) tracked against {} Stage 6 check(s)", session.post_remediation_checks.len()),
        Some("Regression risks not yet verified via Stage 6 post-remediation assault".to_string()),
    );

    let v_ok = session.stages_completed.contains(&3) && !session.verification_assessment.false_confidence_risks.is_empty();
    push_gate_check(
        &mut checks, &mut blocking_reasons, "T5", "Verification weaknesses addressed or disclosed (Stage 3)",
        if v_ok { "PASS" } else { "BLOCK" },
        format!("Verdict: {} ({} false-confidence risk(s) disclosed)", session.verification_assessment.verdict, session.verification_assessment.false_confidence_risks.len()),
        Some("Stage 3 verification assault incomplete".to_string()),
    );

    let recursive_audit_count = session.reviewer_integrity.recursive_audits.len();
    let t6_status = if recursive_audit_count > 0 || session.pressure_level < PressureLevel::Level3MaximumPressure { "PASS" } else { "WARN" };
    push_gate_check(
        &mut checks, &mut blocking_reasons, "T6", "Recursive pressure applied to reviewers/process (Stage 7)",
        t6_status,
        format!("{recursive_audit_count} recursive audit(s) recorded (verdict: {})", session.reviewer_integrity.verdict),
        None,
    );

    let ceiling_ok = !session.ceiling_analysis.demonstrably_strong.is_empty()
        && !session.ceiling_analysis.remains_weak.is_empty()
        && !session.ceiling_analysis.unknowns.is_empty()
        && !session.ceiling_analysis.fundamental_limitations.is_empty();
    let t7_status = if !ceiling_ok { "BLOCK" } else if session.ceiling_analysis.explicitly_authored { "PASS" } else { "WARN" };
    push_gate_check(
        &mut checks, &mut blocking_reasons, "T7", "Remaining limitations & quality ceiling justified (Stage 8)",
        t7_status,
        if session.ceiling_analysis.explicitly_authored { "Explicitly authored 8-point quality ceiling determination".to_string() } else { "Baseline auto-synthesized ceiling draft; author explicit Stage 8 ceiling for maximum rigor".to_string() },
        Some("Stage 8 quality ceiling analysis incomplete".to_string()),
    );

    let tribunal_roles_covered = session.tribunal_challenges.iter().map(|c| c.role).collect::<HashSet<_>>().len();
    let can_terminate = blocking_reasons.is_empty();
    let verified_closed = session.findings.iter().filter(|f| f.completion_status == RemediationCompletionStatus::VerifiedClosed).count();
    let executive_verdict = if !ledger_integrity.verified || !scope_ok {
        "INCOMPLETE_EXAMINATION"
    } else if open_critical_count > 0 {
        "CRITICAL_UNRESOLVED"
    } else if !can_terminate {
        "INCOMPLETE_EXAMINATION"
    } else if verified_closed > 0 {
        "REMEDIATED_QUALIFIED"
    } else {
        "SURVIVED_UNDER_PRESSURE"
    };

    TerminationGateReport {
        session_id: session.session_id.clone(),
        executive_verdict: executive_verdict.to_string(),
        can_terminate,
        ledger_integrity,
        checks,
        blocking_reasons,
        open_critical_count,
        unverified_remediation_count,
        tribunal_roles_covered,
        recursive_audit_count,
    }
}

pub fn apply_termination(
    session: &mut PressureSession,
    req: &PressureTerminateRequest,
    now_ms: u64,
) -> Result<TerminationGateReport, String> {
    if req.explanation.trim().is_empty() {
        return Err("Section VI requires an explicit `--explanation` of why the examination stopped".to_string());
    }
    if req.reason == TerminationReason::NotTerminated {
        return Err("Invalid termination reason `not_terminated`".to_string());
    }
    let gate = evaluate_termination_gate(session);
    if !gate.can_terminate {
        let allowed_disclosed_stop = req.disclose_unresolved
            && matches!(req.reason, TerminationReason::AuthorizationOrAccessLimit | TerminationReason::EvidenceExhausted)
            && gate.ledger_integrity.verified;
        if !allowed_disclosed_stop {
            return Err(format!(
                "Termination blocked by Section VI gate: {} (remediate/verify blockers, or pass `--disclose-unresolved` with `--reason access-limit|evidence-exhausted`)",
                gate.blocking_reasons.join("; ")
            ));
        }
    }
    session.terminated = true;
    session.termination_reason = req.reason;
    session.termination_explanation = req.explanation.trim().to_string();
    mark_stage(&mut session.stages_completed, PressureStage::Stage8CeilingDetermination);
    seal_pressure_session(session, now_ms);
    Ok(evaluate_termination_gate(session))
}

/// Pure doctrine reference lookup for `meow-joy explain PRESSURE` / `MAJO` / `PC-E0..E4`.
pub fn explain_pressure_doctrine(code: &str) -> Option<String> {
    let norm = code.trim().to_ascii_uppercase().replace('_', "-");
    match norm.as_str() {
        "PRESSURE" | "PRESSURE-COOKER" | "MAJO" | "DOWNWARD-PRESSURE" | "HAKI" => Some(
            "PRESSURE-COOKER — HEAV3NS Transferable Adversarial Engineering Skill\n\
             Invocation:   MAJO: DOWNWARD PRESSURE (activates Level 4 — Downward Aura Collapse)\n\
             Doctrine:     DOWNWARD AURA COLLAPSE — NO IMMUNITY AT ANY LAYER.\n\
             9 Principles: (1) No immunity (2) Evidence before confidence [E0–E4] (3) Attack strongest version\n\
                           (4) No ceremonial criticism [remediate|accept|defer|reject] (5) No self-certification\n\
                           (6) Preserve what works (7) Complexity must earn its existence\n\
                           (8) No premature victory (9) The ceiling must be challenged\n\
             9 Stages:     Stage 0 Reality -> Stage 1 Architecture -> Stage 2 Adversarial Assault (6 categories)\n\
                           -> Stage 3 Verification Assault -> Stage 4 Downward Pressure Tribunal (9 roles)\n\
                           -> Stage 5 Remediation Mandate -> Stage 6 Post-Remediation Assault (verifier != implementer)\n\
                           -> Stage 7 Recursive Pressure (meta_reviewer != target) -> Stage 8 Ceiling Determination\n\
             4 Levels:     L1 Inspection | L2 Adversarial | L3 Maximum Pressure | L4 Downward Aura Collapse\n\
             CLI:          meow-joy pressure invoke <target> --level 4\n\
                           meow-joy pressure gate <id> && meow-joy pressure dossier <id> --out dossier.md\n"
                .to_string(),
        ),
        "PC-E0" | "E0" => Some("E0 — Unknown: no supporting evidence (uninspected code, inaccessible runtime, or unexecuted tests).\n".to_string()),
        "PC-E1" | "E1" => Some("E1 — Hypothesis: plausible failure mode or claim, not yet established.\n".to_string()),
        "PC-E2" | "E2" => Some("E2 — Reasoned: logically supported architectural or control-flow analysis.\n".to_string()),
        "PC-E3" | "E3" => Some("E3 — Demonstrated: directly observed through execution or direct code/tool inspection.\n".to_string()),
        "PC-E4" | "E4" => Some("E4 — Independently verified: reproduced and confirmed through an independent verification path (verifier != implementer).\n".to_string()),
        _ => None,
    }
}
