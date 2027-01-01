// [LAYER: UI]
//! Renderers for PRESSURE-COOKER (HEAV3NS Adversarial Engineering Skill):
//! - Terminal summary & session listing
//! - Section VI Termination Gate checklist
//! - Complete 14-Section Final Dossier Markdown (Section V of PRESSURE-COOKER.MD)
//!
//! Hard Invariant: Zero direct I/O; zero `infrastructure` imports.

use crate::domain::pressure_models::{
    EvidenceLevel, FindingDispositionAction, PressureSession, RemediationCompletionStatus,
    TerminationGateReport,
};
use std::fmt::Write;

pub fn format_pressure_summary_text(
    session: &PressureSession,
    gate: &TerminationGateReport,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "PRESSURE-COOKER — {} [{}]", session.invocation, session.pressure_level.label());
    let _ = writeln!(out, "Session: {} | Target: {} | Verdict: {}", session.session_id, session.target_dir, gate.executive_verdict);
    let _ = writeln!(out, "Stage: {} | Completed: {:?} | Terminated: {} ({})", session.current_stage.label(), session.stages_completed, session.terminated, session.termination_reason.as_str());
    let _ = writeln!(
        out,
        "Findings: {} (open critical: {}, unverified remediations: {}) | Scenarios: {} | Tribunal: {}/9 roles | Recursive audits: {}",
        session.findings.len(), gate.open_critical_count, gate.unverified_remediation_count,
        session.scenarios.len(), gate.tribunal_roles_covered, gate.recursive_audit_count
    );
    let _ = writeln!(
        out,
        "Ledger Integrity: {} ({})",
        if gate.ledger_integrity.verified { "VERIFIED" } else { "TAMPERED" },
        gate.ledger_integrity.detail
    );
    if !gate.blocking_reasons.is_empty() {
        let _ = writeln!(out, "\nBlocking Termination Conditions:");
        for r in &gate.blocking_reasons {
            let _ = writeln!(out, "  [BLOCK] {r}");
        }
    }
    out
}

pub fn format_pressure_gate_text(gate: &TerminationGateReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "PRESSURE-COOKER Termination Gate — {} | Verdict: {} | Can Terminate: {}", gate.session_id, gate.executive_verdict, gate.can_terminate);
    for c in &gate.checks {
        let _ = writeln!(out, "  [{:5}] {} {} — {}", c.status, c.id, c.condition, c.detail);
    }
    if !gate.blocking_reasons.is_empty() {
        let _ = writeln!(out, "\nBlocking Reasons:");
        for b in &gate.blocking_reasons {
            let _ = writeln!(out, "  - {b}");
        }
    }
    out
}

pub fn format_pressure_list_text(sessions: &[PressureSession]) -> String {
    if sessions.is_empty() {
        return "No PRESSURE-COOKER sessions found.\n".to_string();
    }
    let mut out = format!("PRESSURE-COOKER Sessions ({}):\n", sessions.len());
    for s in sessions {
        let _ = writeln!(out, "  {} | L{} | findings={} | terminated={} | target={}", s.session_id, s.pressure_level.numeric(), s.findings.len(), s.terminated, s.target_dir);
    }
    out
}

fn write_bullets(out: &mut String, items: &[String], empty_msg: &str) {
    if items.is_empty() {
        let _ = writeln!(out, "- _{empty_msg}_");
    } else {
        for item in items {
            let _ = writeln!(out, "- {item}");
        }
    }
}

fn write_dossier_sections_1_to_5(out: &mut String, session: &PressureSession, gate: &TerminationGateReport) {
    let _ = writeln!(out, "# PRESSURE-COOKER FINAL DOSSIER\n");
    let _ = writeln!(out, "> **Invocation:** `{}` | **Pressure Level:** {} | **Session:** `{}`", session.invocation, session.pressure_level.label(), session.session_id);
    let _ = writeln!(out, "> **Target:** `{}` | **Baseline Merkle:** `{}` | **Latest Merkle:** `{}`\n", session.target_dir, &session.baseline_merkle_root[..16.min(session.baseline_merkle_root.len())], &session.latest_merkle_root[..16.min(session.latest_merkle_root.len())]);

    let _ = writeln!(out, "## 1. Executive Verdict");
    let _ = writeln!(out, "- **Verdict:** `{}`", gate.executive_verdict);
    let _ = writeln!(out, "- **Termination Ready:** `{}` | **Terminated:** `{}` (`{}`)", gate.can_terminate, session.terminated, session.termination_reason.as_str());
    if !session.termination_explanation.is_empty() {
        let _ = writeln!(out, "- **Stopping Explanation:** {}", session.termination_explanation);
    }
    let _ = writeln!(out, "- **Ledger Integrity:** `{}` — {}", if gate.ledger_integrity.verified { "VERIFIED" } else { "TAMPERED" }, gate.ledger_integrity.detail);
    let _ = writeln!(out, "- **Findings Summary:** {} total | {} open critical | {} unverified remediations | {}/9 tribunal perspectives covered\n", session.findings.len(), gate.open_critical_count, gate.unverified_remediation_count, gate.tribunal_roles_covered);

    let cap = &session.capability_ledger;
    let _ = writeln!(out, "## 2. Scope and Capability Ledger (Stage 0)");
    let _ = writeln!(out, "- **Source Access:** `{}` ({} accessible files across {} component(s))", cap.source_access, cap.accessible_files_count, cap.accessible_components.len());
    let _ = writeln!(out, "- **Permission Boundary:** {}", cap.permission_boundary_note);
    let _ = writeln!(out, "\n### Actions Performed");
    write_bullets(out, &cap.actions_performed, "None recorded");
    let _ = writeln!(out, "\n### Actions Not Performed");
    write_bullets(out, &cap.actions_not_performed, "None recorded");
    let _ = writeln!(out, "\n### Unknowns & Access Limitations");
    write_bullets(out, &cap.unknowns_and_limitations, "None recorded");
    let _ = writeln!(out);

    let arch = &session.architecture_assessment;
    let _ = writeln!(out, "## 3. Architecture Assessment (Stage 1)");
    let _ = writeln!(out, "- **Static Metrics (E3):** {} files, {} dependency edges, {:.1}% stability, {:.1}% Repo Rot index", arch.total_files, arch.total_edges, arch.stability_score, arch.rot_index);
    let _ = writeln!(out, "- **Strongest Defensible Version (Principle 3):** {}", arch.strongest_defensible_summary);
    write_bullets(out, &arch.coupling_and_bottlenecks, "None recorded");
    write_bullets(out, &arch.abstraction_audit_notes, "None recorded");
    let _ = writeln!(out);

    let _ = writeln!(out, "## 4. Adversarial Scenario Catalogue (Stage 2)");
    for sc in &session.scenarios {
        let _ = writeln!(out, "### {} — [{}] {} ({})", sc.scenario_id, sc.category.as_str(), sc.title, sc.evidence_level.code());
        let _ = writeln!(out, "- **Component:** `{}` | **Trigger:** {} | **Impact:** {}", sc.affected_component, sc.triggering_condition, sc.potential_impact);
        let _ = writeln!(out, "- **Expected:** {} | **Detection:** {} | **Recovery:** {} | **Evidence:** {}\n", sc.expected_behavior, sc.detection_mechanism, sc.recovery_behavior, sc.evidence_detail);
    }

    let _ = writeln!(out, "## 5. Evidence Ledger");
    for (heading, levels) in [
        ("Independently Verified & Demonstrated (`E4` / `E3`)", &[EvidenceLevel::E4, EvidenceLevel::E3][..]),
        ("Reasoned (`E2`)", &[EvidenceLevel::E2][..]),
        ("Hypotheses (`E1`)", &[EvidenceLevel::E1][..]),
        ("Unknowns (`E0`)", &[EvidenceLevel::E0][..]),
    ] {
        let _ = writeln!(out, "\n### {heading}");
        let matching: Vec<_> = session.evidence_entries.iter().filter(|e| levels.contains(&e.evidence_level)).collect();
        if matching.is_empty() {
            let _ = writeln!(out, "- _None recorded._");
        } else {
            for e in matching {
                let _ = writeln!(out, "- `[{}]` **{}** ({}): {}", e.evidence_level.code(), e.entry_id, e.source, e.claim);
            }
        }
    }
    let _ = writeln!(out);
}

fn write_dossier_sections_6_to_10(out: &mut String, session: &PressureSession, gate: &TerminationGateReport) {
    let _ = writeln!(out, "## 6. Findings and Severity Classifications (Stage 5)");
    if session.findings.is_empty() {
        let _ = writeln!(out, "_No actionable findings currently open._\n");
    } else {
        let _ = writeln!(out, "| Finding ID | Severity | Evidence | Priority | Component | Disposition | Status |");
        let _ = writeln!(out, "| :--- | :---: | :---: | :---: | :--- | :---: | :---: |");
        for f in &session.findings {
            let _ = writeln!(out, "| `{}` | `{}` | `{}` | {} | `{}` | `{}` | `{}` |", f.finding_id, f.severity.as_str(), f.evidence_level.code(), f.priority_score, f.affected_component, f.disposition.as_str(), f.completion_status.as_str());
        }
        let _ = writeln!(out);
        for f in &session.findings {
            let _ = writeln!(out, "### {} (`{}` / `{}`) — `{}`", f.finding_id, f.severity.as_str(), f.evidence_level.code(), f.affected_component);
            let _ = writeln!(out, "- **Mechanism:** {} | **Root Cause:** {} | **Remediation:** {}", f.failure_mechanism, f.root_cause, f.recommended_remediation);
            let _ = writeln!(out, "- **Counterargument:** {} | **Side Effects:** {} | **Verify:** {}\n", f.strongest_counterargument, f.potential_side_effects, f.verification_procedure);
        }
    }

    let _ = writeln!(out, "## 7. Contradictions and Unresolved Questions");
    if session.contradictions.is_empty() {
        let _ = writeln!(out, "- _No unresolved contradictions recorded._\n");
    } else {
        for c in &session.contradictions {
            let _ = writeln!(out, "- `[{}]` **{}** (`{}`, resolved={}): {}", c.id, c.topic, c.evidence_level.code(), c.resolved, c.description);
        }
        let _ = writeln!(out);
    }

    let v = &session.verification_assessment;
    let _ = writeln!(out, "## 8. Verification Integrity Assessment (Stage 3)");
    let _ = writeln!(out, "- **Verdict:** `{}` ({} test files, {} benchmark artifacts)", v.verdict, v.test_files_discovered, v.benchmark_artifacts_discovered);
    write_bullets(out, &v.false_confidence_risks, "None");
    write_bullets(out, &v.missing_failure_paths, "None");
    let _ = writeln!(out);

    let ri = &session.reviewer_integrity;
    let _ = writeln!(out, "## 9. Reviewer Integrity Assessment & Downward Pressure Tribunal (Stages 4 & 7)");
    let _ = writeln!(out, "- **Verdict:** `{}` | **Self-Certification Blocked:** {} | **Tribunal:** {}/9 perspectives", ri.verdict, ri.self_certification_violations_blocked, gate.tribunal_roles_covered);
    for t in &session.tribunal_challenges {
        let _ = writeln!(out, "- **{}** (`{}`): {} | _Counterargument:_ {}", t.role.title(), t.evidence_level.code(), t.challenge, t.counterargument);
    }
    for ra in &ri.recursive_audits {
        let _ = writeln!(out, "- `[{}]` **{}** audited **{}** ({}): {}", ra.audit_id, ra.meta_reviewer, ra.target_agent, ra.target_role, ra.challenge);
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## 10. Remediation Register");
    for f in &session.findings {
        let note = f.disposition_justification.as_deref().or(f.defer_condition.as_deref()).or(f.rejection_counterevidence.as_deref()).unwrap_or("pending");
        let _ = writeln!(out, "- `{}` -> disposition=`{}` | status=`{}` | implementer=`{}` | note={}", f.finding_id, f.disposition.as_str(), f.completion_status.as_str(), f.implementer.as_deref().unwrap_or("unassigned"), note);
    }
    let _ = writeln!(out);
}

fn write_dossier_sections_11_to_14(out: &mut String, session: &PressureSession, gate: &TerminationGateReport) {
    let _ = writeln!(out, "## 11. Post-Remediation Verification Results (Stage 6)");
    if session.post_remediation_checks.is_empty() {
        let _ = writeln!(out, "- _No Stage 6 independent post-remediation checks recorded._\n");
    } else {
        for chk in &session.post_remediation_checks {
            let _ = writeln!(out, "- `[{}]` `{}` — **{}** (`{}`) | verifier=`{}` != implementer=`{}` | delta: {} | evidence: {}", chk.check_id, chk.finding_id, if chk.passed { "PASSED" } else { "FAILED" }, chk.evidence_level.code(), chk.verifier, chk.implementer, chk.workspace_delta_note, chk.evidence_summary);
        }
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "## 12. Residual Risk Assessment");
    let residual: Vec<_> = session.findings.iter().filter(|f| !matches!(f.completion_status, RemediationCompletionStatus::VerifiedClosed | RemediationCompletionStatus::Rejected)).collect();
    if residual.is_empty() {
        let _ = writeln!(out, "- _All recorded findings are verified closed or rejected with counterevidence._\n");
    } else {
        for f in residual {
            let reason = match f.disposition {
                FindingDispositionAction::Accept => f.disposition_justification.as_deref().unwrap_or("accepted"),
                FindingDispositionAction::Defer => f.defer_condition.as_deref().unwrap_or("deferred"),
                _ => "unresolved",
            };
            let _ = writeln!(out, "- `{}` (`{}` / `{}`) [{}] — {} ({reason})", f.finding_id, f.severity.as_str(), f.completion_status.as_str(), f.affected_component, f.failure_mechanism);
        }
        let _ = writeln!(out);
    }

    let c = &session.ceiling_analysis;
    let _ = writeln!(out, "## 13. Quality Ceiling Analysis (Stage 8)");
    let _ = writeln!(out, "- **Explicitly Authored:** `{}`", c.explicitly_authored);
    for (label, items) in [
        ("1. Demonstrably Strong", &c.demonstrably_strong),
        ("2. Remains Weak", &c.remains_weak),
        ("3. Unknowns", &c.unknowns),
        ("4. Prevents Further Improvement", &c.prevents_further_improvement),
        ("5. Fundamental Limitations", &c.fundamental_limitations),
        ("6. Implementation Choice Limitations", &c.implementation_choice_limitations),
        ("7. Highest-Leverage Improvements", &c.highest_leverage_improvements),
        ("8. Evidence Needed to Raise Assessment", &c.evidence_to_raise_assessment),
    ] {
        let _ = writeln!(out, "\n**{label}:**");
        write_bullets(out, items, "None");
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## 14. Explicit Limitations and Confidence");
    for chk in &gate.checks {
        let _ = writeln!(out, "- `[{}]` **{}** — {} ({})", chk.status, chk.id, chk.condition, chk.detail);
    }
    let _ = writeln!(out, "- **Calibration Statement:** Conclusions strictly separate `E4`/`E3` directly observed or independently verified facts from `E2` reasoned analysis, `E1` hypotheses, and `E0` unknowns.");
}

/// Renders the mandatory 14-Section Final Dossier (Section V of PRESSURE-COOKER.MD).
pub fn format_pressure_dossier_markdown(
    session: &PressureSession,
    gate: &TerminationGateReport,
) -> String {
    let mut out = String::new();
    write_dossier_sections_1_to_5(&mut out, session, gate);
    write_dossier_sections_6_to_10(&mut out, session, gate);
    write_dossier_sections_11_to_14(&mut out, session, gate);
    out
}
