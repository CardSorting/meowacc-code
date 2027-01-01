// [LAYER: UI]
//! Presentation formatters for TRUST & INTEGRITY — Zenith Assurance Architecture:
//! human text, compact CI, SARIF 2.1.0, persistent ledger summary, skill deploy summary,
//! and three audience-specific Markdown assurance reports (§38 Engineering, §39 Executive,
//! §40 Sanitized Public/Stakeholder).
//! Hard Invariant: Zero `infrastructure` imports; Public reports strictly strip sensitive paths/snippets.

use crate::domain::trust_models::{
    FindingSeverity, ReportAudience, SkillDeployReport, TrustDiffReport, TrustLedger,
    TrustScanReport, ZenithReviewReport,
};
use crate::domain::trust_rules::SecurityRuleExplanation;
use serde_json::json;

pub fn format_trust_scan_text(report: &TrustScanReport) -> String {
    let mut out = format!(
        "MEOW-JOY v{} — TRUST & INTEGRITY Zenith Scan ({})\nEngagement: {} | Mode: {} | Status: {} | Assurance Ceiling: {}\nMerkle: {} | Files Inspected: {} (excluded {}, binary {}, oversized {}, inaccessible {}) | {:.1}ms\nEcosystems: [{}] | Surfaces: [{}] | Findings: {} | Root-Cause Groups: {}\n",
        report.engine_version,
        report.root_dir,
        report.engagement_id,
        report.mode.as_str(),
        report.assurance_status,
        report.achieved_assurance_ceiling.label(),
        &report.merkle_root[..16.min(report.merkle_root.len())],
        report.coverage.files_inspected,
        report.coverage.files_skipped_excluded,
        report.coverage.files_skipped_binary,
        report.coverage.files_skipped_oversized,
        report.coverage.files_inaccessible,
        report.duration_ms,
        report.discovery.ecosystems.join(", "),
        report.discovery.detected_surfaces.join(", "),
        report.findings.len(),
        report.root_cause_groups.len()
    );
    if !report.stop_conditions_triggered.is_empty() {
        out.push_str("\nSTOP CONDITIONS TRIGGERED (§34):\n");
        for sc in &report.stop_conditions_triggered {
            out.push_str(&format!("  ! {sc}\n"));
        }
    }
    append_scan_groups_and_findings(report, &mut out);
    out.push_str(&format!(
        "\nCoverage Caveat (§10 / §37):\n  {}\n",
        report.coverage.coverage_caveat
    ));
    if report.ledger_saved {
        out.push_str(
            "  [Ledger persisted externally — run `meow-joy trust ledger` or `trust report`]\n",
        );
    }
    out
}

fn append_scan_groups_and_findings(report: &TrustScanReport, out: &mut String) {
    if !report.root_cause_groups.is_empty() {
        out.push_str("\nSystemic Root-Cause Groups (§16):\n");
        for g in &report.root_cause_groups {
            out.push_str(&format!(
                "  - {} [max:{}] ({} finding(s) across {} component(s)): {}\n",
                g.root_cause_class,
                g.highest_severity.as_str(),
                g.finding_count,
                g.affected_components.len(),
                g.systemic_remediation_strategy
            ));
        }
    }
    if report.findings.is_empty() {
        out.push_str(
            "\nFindings: 0 static observations matched in inspected repository boundary.\n",
        );
        return;
    }
    out.push_str("\nFindings (Epistemic Rigor: severity / confidence / priority kept distinct):\n");
    for f in report.findings.iter().take(40) {
        out.push_str(&format!(
            "  [{}|sev:{}|conf:{}|{:?}|{}] {} {}:{} — {}\n      id={} | evidence={} | caveat={}\n",
            f.remediation_priority.as_str(),
            f.severity.as_str(),
            f.confidence.as_str(),
            f.classification,
            f.disposition.as_str(),
            f.rule_id,
            f.component,
            f.line,
            f.title,
            f.id,
            f.redacted_snippet,
            f.detection_limitation
        ));
    }
    if report.findings.len() > 40 {
        out.push_str(&format!(
            "  ... and {} more finding(s); use --format json or `trust report` for full register.\n",
            report.findings.len() - 40
        ));
    }
}

pub fn format_trust_scan_compact(report: &TrustScanReport) -> String {
    let mut out = format!(
        "TRUST {} mode={} status={} files={} findings={} merkle={}\n",
        report.root_dir,
        report.mode.as_str(),
        report.assurance_status,
        report.coverage.files_inspected,
        report.findings.len(),
        &report.merkle_root[..12.min(report.merkle_root.len())]
    );
    for f in &report.findings {
        out.push_str(&format!(
            "{} {} {} {}:{} [sev={} conf={} disp={}] {}\n",
            f.remediation_priority.as_str(),
            f.id,
            f.rule_id,
            f.component,
            f.line,
            f.severity.as_str(),
            f.confidence.as_str(),
            f.disposition.as_str(),
            f.title
        ));
    }
    out
}

pub fn format_trust_scan_sarif(report: &TrustScanReport) -> String {
    let results: Vec<serde_json::Value> = report
        .findings
        .iter()
        .map(|f| {
            let level = match f.severity {
                FindingSeverity::Critical | FindingSeverity::High => "error",
                FindingSeverity::Medium => "warning",
                FindingSeverity::Low | FindingSeverity::Info => "note",
            };
            json!({
                "ruleId": f.rule_id,
                "level": level,
                "message": { "text": format!("[{}] {} — {}", f.id, f.title, f.message) },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": f.component },
                        "region": { "startLine": f.line.max(1) }
                    }
                }],
                "properties": {
                    "findingId": f.id,
                    "epistemicClassification": f.classification,
                    "severity": f.severity.as_str(),
                    "confidence": f.confidence.as_str(),
                    "remediationPriority": f.remediation_priority.as_str(),
                    "verificationLevel": f.verification_level.numeric(),
                    "disposition": f.disposition.as_str(),
                    "rootCauseClass": f.root_cause_class,
                    "detectionLimitation": f.detection_limitation,
                    "evidenceHash": f.evidence_hash
                }
            })
        })
        .collect();

    let sarif = json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "MEOW-JOY TRUST & INTEGRITY",
                    "version": report.engine_version,
                    "informationUri": "https://github.com/meow-joy/meow-joy"
                }
            },
            "properties": {
                "engagementId": report.engagement_id,
                "mode": report.mode.as_str(),
                "assuranceStatus": report.assurance_status,
                "merkleRoot": report.merkle_root,
                "coverageCaveat": report.coverage.coverage_caveat
            },
            "results": results
        }]
    });
    serde_json::to_string_pretty(&sarif).unwrap_or_else(|_| "{}".to_string())
}

/// Renders structured Markdown assurance reports for Engineering (§38), Executive (§39), or Public (§40) audiences.
pub fn format_trust_report_markdown(
    report: &TrustScanReport,
    ledger: Option<&TrustLedger>,
    audience: ReportAudience,
) -> String {
    match audience {
        ReportAudience::Public => format_public_assurance_report(report, ledger),
        ReportAudience::Executive => format_executive_assurance_report(report, ledger),
        ReportAudience::Engineering => format_engineering_record(report, ledger),
    }
}

fn format_engineering_record(report: &TrustScanReport, ledger: Option<&TrustLedger>) -> String {
    let mut out = String::new();
    out.push_str("<!-- [LAYER: UI] -->\n");
    out.push_str("# TRUST & INTEGRITY — Engineering Engagement Record (§38)\n\n");
    out.push_str(&format!(
        "- **Engagement ID**: `{}`\n- **Authorized Scope**: {}\n- **Mode**: `{}`\n- **Workspace Merkle Root**: `{}`\n- **Assurance Status**: `{}`\n- **Achieved Assurance Ceiling**: {}\n\n",
        report.engagement_id,
        report.coverage.assessment_boundary,
        report.mode.as_str(),
        report.merkle_root,
        report.assurance_status,
        report.achieved_assurance_ceiling.label()
    ));
    append_discovery_and_disciplines(report, &mut out);
    append_threats_and_findings(report, &mut out);
    append_ledger_and_scorecard(report, ledger, &mut out);
    out
}

fn append_discovery_and_disciplines(report: &TrustScanReport, out: &mut String) {
    out.push_str("## 1. Universal System Discovery & Coverage Statement (§8–§10)\n\n");
    out.push_str(&format!(
        "- **Assets**: {}\n- **Ecosystems**: {}\n- **Surfaces**: {}\n- **Coverage Caveat**: {}\n\n",
        report.completeness.discovered_assets_summary,
        report.discovery.ecosystems.join(", "),
        report.discovery.detected_surfaces.join(", "),
        report.coverage.coverage_caveat
    ));
    out.push_str("### Inaccessible Boundaries & Unknowns\n");
    for b in &report.coverage.inaccessible_boundaries {
        out.push_str(&format!("- [Inaccessible] {b}\n"));
    }
    for u in &report.coverage.unknowns {
        out.push_str(&format!("- [Unknown] {u}\n"));
    }
    out.push_str("\n## 2. Adaptive Discipline Selection (§14)\n\n");
    out.push_str("| Discipline | Selected | Rationale |\n| :--- | :---: | :--- |\n");
    for d in &report.disciplines {
        out.push_str(&format!(
            "| `{}` | {} | {} |\n",
            d.discipline,
            if d.selected { "Yes" } else { "Excluded" },
            d.rationale
        ));
    }
}

fn append_threats_and_findings(report: &TrustScanReport, out: &mut String) {
    out.push_str("\n## 3. Multi-Dimensional Threat Model (§11) & Failure Modes (§12)\n\n");
    for t in &report.threat_model {
        out.push_str(&format!(
            "- **{}** ({}) — {} observation(s): {}\n",
            t.dimension,
            t.applicability,
            t.observed_finding_count,
            t.key_scenarios.join("; ")
        ));
    }
    out.push('\n');
    for fm in &report.failure_modes {
        out.push_str(&format!(
            "- **FMEA — {}** (`{:?}`): {} | Trigger: {} | Recovery: {}\n",
            fm.component,
            fm.evidence_classification,
            fm.failure_mode,
            fm.trigger,
            fm.containment_or_recovery
        ));
    }
    out.push_str("\n## 4. Systemic Root-Cause Groups (§16)\n\n");
    if report.root_cause_groups.is_empty() {
        out.push_str("No systemic finding clusters observed in static scan.\n");
    } else {
        for g in &report.root_cause_groups {
            out.push_str(&format!(
                "- **{}** (`{}` max, {} finding(s)): {} (IDs: {})\n",
                g.root_cause_class,
                g.highest_severity.as_str(),
                g.finding_count,
                g.systemic_remediation_strategy,
                g.finding_ids.join(", ")
            ));
        }
    }
    out.push_str("\n## 5. Findings & Evidence Register (§4–§5)\n\n");
    if report.findings.is_empty() {
        out.push_str("0 static findings observed within the inspected repository boundary.\n");
    } else {
        out.push_str("| ID | Rule | Component | Epistemic | Sev / Conf / Pri | Verif | Disposition | Limitation |\n");
        out.push_str("| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |\n");
        for f in &report.findings {
            out.push_str(&format!(
                "| `{}` | `{}` | `{}:{}` | `{:?}` | `{}/{}/{}` | L{} | `{}` | {} |\n",
                f.id,
                f.rule_id,
                f.component,
                f.line,
                f.classification,
                f.severity.as_str(),
                f.confidence.as_str(),
                f.remediation_priority.as_str(),
                f.verification_level.numeric(),
                f.disposition.as_str(),
                f.detection_limitation
            ));
        }
    }
}

fn append_ledger_and_scorecard(
    report: &TrustScanReport,
    ledger: Option<&TrustLedger>,
    out: &mut String,
) {
    if let Some(l) = ledger {
        out.push_str("\n## 6. Evidence-Based Decision Records (§7) & Independent Verifications (§20–§22)\n\n");
        out.push_str(&format!(
            "- **Decisions Recorded**: {}\n- **Verification Records**: {}\n",
            l.decisions.len(),
            l.verifications.len()
        ));
        for d in &l.decisions {
            out.push_str(&format!(
                "- `{}` on `{}` -> `{}` (owner: `{}`) — {}\n",
                d.decision_id, d.finding_id, d.chosen_action, d.owner, d.rationale
            ));
        }
        for v in &l.verifications {
            out.push_str(&format!(
                "- `{}` verified at `{}` by `{}` (separated={}, reproduced={}) — {}\n",
                v.finding_id,
                v.verification_level.label(),
                v.verifier,
                v.independent_separation_satisfied,
                v.reproduced_before_fix,
                v.evidence_summary
            ));
        }
    }
    out.push_str(
        "\n## 7. Security & Engineering Scorecard (§36) & Completeness Argument (§37)\n\n",
    );
    for s in &report.scorecard {
        out.push_str(&format!(
            "- **{}**: `{}` — *Scope*: {} | *Limitations*: {}\n",
            s.name, s.value, s.scope, s.known_limitations
        ));
    }
    out.push_str(&format!(
        "\n- **Completion Qualified**: `{}` — {}\n- **Risk Owners**: {}\n- **Reassessment Triggers (§42)**: {}\n",
        report.completeness.qualified,
        report.completeness.qualification_reason,
        report.completeness.risk_owners.join(", "),
        report.completeness.reassessment_triggers.join("; ")
    ));
}

fn format_executive_assurance_report(
    report: &TrustScanReport,
    ledger: Option<&TrustLedger>,
) -> String {
    let mut out = String::new();
    out.push_str("<!-- [LAYER: UI] -->\n");
    out.push_str("# TRUST & INTEGRITY — Executive Assurance Report (§39)\n\n");
    out.push_str(&format!(
        "**Status**: `{}` | **Assurance Ceiling**: {} | **Mode**: `{}`\n\n",
        report.assurance_status,
        report.achieved_assurance_ceiling.label(),
        report.mode.as_str()
    ));
    out.push_str(&format!(
        "### What Was Examined\n- Boundary: {}\n- Assets: {}\n\n",
        report.coverage.assessment_boundary, report.completeness.discovered_assets_summary
    ));
    out.push_str(&format!(
        "### What Was Found\n- Total tracked static observations: **{}** across **{}** systemic root-cause group(s).\n",
        report.findings.len(),
        report.root_cause_groups.len()
    ));
    for g in &report.root_cause_groups {
        out.push_str(&format!(
            "- **{}** ({} item(s), max `{}`): {}\n",
            g.root_cause_class,
            g.finding_count,
            g.highest_severity.as_str(),
            g.systemic_remediation_strategy
        ));
    }
    let verif_count = ledger.map(|l| l.verifications.len()).unwrap_or(0);
    let dec_count = ledger.map(|l| l.decisions.len()).unwrap_or(0);
    out.push_str(&format!(
        "\n### What Was Verified & Decided\n- Evidence-Based Decision Records: **{}**\n- Verification Records: **{}** (Level 4+ independent: **{}**)\n",
        dec_count,
        verif_count,
        report.completeness.independently_verified_finding_ids.len()
    ));
    out.push_str("\n### What Remains Uncertain & Residual Risks\n");
    out.push_str(&format!("- {}\n", report.completeness.qualification_reason));
    for u in &report.coverage.unknowns {
        out.push_str(&format!("- {u}\n"));
    }
    out.push_str(&format!(
        "\n### Required Maintenance & Reassessment Triggers\n- Owners: {}\n- Reassess upon: {}\n",
        report.completeness.risk_owners.join(", "),
        report.completeness.reassessment_triggers.join("; ")
    ));
    out
}

/// §40 Sanitized Public / Stakeholder Assurance Report.
/// Strictly strips exploitable details, file paths, line numbers, code snippets, secrets, and internal infrastructure.
fn format_public_assurance_report(
    report: &TrustScanReport,
    ledger: Option<&TrustLedger>,
) -> String {
    let mut out = String::new();
    out.push_str("<!-- [LAYER: UI] -->\n");
    out.push_str("# TRUST & INTEGRITY — Public Assurance Summary (§40)\n\n");
    out.push_str("> This sanitized summary communicates the assurance methodology, scope boundaries, and verified posture without exposing internal paths, code snippets, or infrastructure topology. It does not constitute formal certification or an absolute guarantee of zero vulnerabilities.\n\n");
    out.push_str(&format!(
        "- **Assessment Process**: TRUST & INTEGRITY — Zenith Assurance Architecture (`{}`)\n",
        report.schema_version
    ));
    out.push_str(&format!(
        "- **Engagement Mode**: `{}`\n",
        report.mode.as_str()
    ));
    out.push_str(&format!(
        "- **Assurance Status**: `{}`\n",
        report.assurance_status
    ));
    out.push_str(&format!(
        "- **Achieved Verification Ceiling**: {}\n",
        report.achieved_assurance_ceiling.label()
    ));
    out.push_str(&format!(
        "- **Repository Files Inspected**: {} (with explicit accounting of excluded and inaccessible boundaries)\n",
        report.coverage.files_inspected
    ));
    out.push_str(&format!(
        "- **Evaluated Disciplines**: {}\n",
        report.completeness.disciplines_used.join(", ")
    ));
    out.push_str(&format!(
        "- **Independently Verified Remediations (Level 4+)**: {}\n",
        report.completeness.independently_verified_finding_ids.len()
    ));
    out.push_str(&format!(
        "- **Recorded Governance Decisions**: {}\n",
        ledger.map(|l| l.decisions.len()).unwrap_or(0)
    ));
    out.push_str(&format!(
        "\n### Explicit Scope Limitations\n- {}\n",
        report.coverage.coverage_caveat
    ));
    out
}

pub fn format_trust_ledger_text(ledger: &TrustLedger) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "MEOW-JOY TRUST & INTEGRITY Ledger ({})\n",
        ledger.root_dir
    ));
    out.push_str(&format!(
        "Merkle: {} | Engagements: {} | Findings: {} | Decisions: {} | Verifications: {}\n",
        &ledger.last_merkle_root[..16.min(ledger.last_merkle_root.len())],
        ledger.engagement_ids.len(),
        ledger.findings.len(),
        ledger.decisions.len(),
        ledger.verifications.len()
    ));
    for f in &ledger.findings {
        out.push_str(&format!(
            "  {} [{}|{}|L{}|{:?}] {} {}:{} — {}\n",
            f.id,
            f.remediation_priority.as_str(),
            f.disposition.as_str(),
            f.verification_level.numeric(),
            f.classification,
            f.rule_id,
            f.component,
            f.line,
            f.title
        ));
    }
    if !ledger.decisions.is_empty() {
        out.push_str("\nEvidence-Based Decision Records (§7):\n");
        for d in &ledger.decisions {
            out.push_str(&format!(
                "  {} -> {} action={} owner={} ({})\n",
                d.decision_id, d.finding_id, d.chosen_action, d.owner, d.rationale
            ));
        }
    }
    if !ledger.verifications.is_empty() {
        out.push_str("\nVerification Records (§20–§22):\n");
        for v in &ledger.verifications {
            out.push_str(&format!(
                "  {} {} verifier={} separated={} reproduced={} disp={}\n",
                v.finding_id,
                v.verification_level.label(),
                v.verifier,
                v.independent_separation_satisfied,
                v.reproduced_before_fix,
                v.disposition.as_str()
            ));
        }
    }
    out
}

pub fn format_skill_deploy_text(report: &SkillDeployReport) -> String {
    let mut out = format!(
        "MEOW-JOY Skill Deploy -> {}\nDeployed skills: [{}] | Written: {} file(s) | Skipped existing: {} file(s) | Scaffold: {}\n",
        report.target_dir,
        report.deployed_skills.join(", "),
        report.written_files.len(),
        report.skipped_existing_files.len(),
        if report.scaffold_created { "yes" } else { "no" }
    );
    for f in &report.written_files {
        out.push_str(&format!("  + {f}\n"));
    }
    for f in &report.skipped_existing_files {
        out.push_str(&format!("  = {f} (preserved; pass --force to overwrite)\n"));
    }
    out
}

pub fn format_trust_diff_text(diff: &TrustDiffReport) -> String {
    let mut out = format!(
        "MEOW-JOY TRUST & INTEGRITY Drift Diff ({})\nBaseline: {} -> Current: {} | Ledger Integrity: {}\nNew: {} | Resolved: {} | Regressed (Contradicted): {} | Persistent Open: {} | §42 Triggers: {}\n",
        diff.root_dir,
        &diff.baseline_merkle_root[..12.min(diff.baseline_merkle_root.len())],
        &diff.current_merkle_root[..12.min(diff.current_merkle_root.len())],
        if diff.ledger_integrity.verified {
            "VERIFIED"
        } else {
            "TAMPERED"
        },
        diff.new_findings.len(),
        diff.resolved_finding_ids.len(),
        diff.regressed_findings.len(),
        diff.persistent_open_count,
        diff.reassessment_triggers.len()
    );
    for f in &diff.new_findings {
        out.push_str(&format!(
            "  + [NEW|{}] {} {}:{} — {}\n",
            f.severity.as_str(),
            f.rule_id,
            f.component,
            f.line,
            f.title
        ));
    }
    for f in &diff.regressed_findings {
        out.push_str(&format!(
            "  ! [REGRESSED|{}] {} {}:{} — {}\n",
            f.severity.as_str(),
            f.rule_id,
            f.component,
            f.line,
            f.title
        ));
    }
    for t in &diff.reassessment_triggers {
        out.push_str(&format!(
            "  ~ [§42 {}] {} — {}\n",
            t.trigger_kind, t.asset_path, t.detail
        ));
    }
    out
}

pub fn format_zenith_review_text(rev: &ZenithReviewReport) -> String {
    let mut out = format!(
        "MEOW-JOY TRUST & INTEGRITY — §43 Zenith Review ({})\nVerdict: {} | Assurance Ceiling: {} | Merkle: {}\n",
        rev.root_dir,
        rev.verdict,
        rev.achieved_assurance_ceiling.label(),
        &rev.merkle_root[..16.min(rev.merkle_root.len())]
    );
    for c in &rev.checks {
        out.push_str(&format!(
            "  [{}] {} {} — {}\n",
            c.status, c.id, c.criterion, c.detail
        ));
    }
    if !rev.blocking_reasons.is_empty() {
        out.push_str("\nBlocking Reasons:\n");
        for b in &rev.blocking_reasons {
            out.push_str(&format!("  ! {b}\n"));
        }
    }
    out
}

pub fn format_trust_rules_text(rules: &[SecurityRuleExplanation]) -> String {
    let mut out = format!(
        "MEOW-JOY TRUST & INTEGRITY Security Rule Catalog ({} rules)\n",
        rules.len()
    );
    for r in rules {
        out.push_str(&format!(
            "  {:<8} [{:<28}] {}\n",
            r.code, r.category, r.title
        ));
    }
    out
}
