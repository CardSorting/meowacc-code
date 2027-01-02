// [LAYER: UI]
//! Multi-format report emitters (Terminal, JSON, Rich SARIF 2.1.0 with CWE/security-severity/
//! help.markdown/suppressions[], Compact, GitHub Actions) for `ShieldScanReport`,
//! `BaselineDriftReport`, and rule explanations.

use crate::domain::models::{BaselineDriftReport, ShieldScanReport};
use crate::domain::rules_catalog::{SHIELD_RULES, ShieldRuleSpec};
use serde_json::json;

pub fn format_terminal_report(report: &ShieldScanReport) -> String {
    let mut out = String::new();
    let sc = &report.scorecard;
    out.push_str("======================================================================\n");
    out.push_str(&format!(
        "  HEAV3NS-SHIELD IC-001 CONTAGION & INVITE AUDIT — {} [Grade: {} | {}/100]\n",
        sc.status, sc.grade, sc.overall_score
    ));
    out.push_str("======================================================================\n");
    out.push_str(&format!(
        "Target Root     : {} (profile={})\n",
        report.repo_root,
        report.profile.as_str()
    ));
    out.push_str(&format!(
        "Files Inspected : {} ({} AST, {} surface/fallback | {} lines, {} skipped, {} inaccessible) in {:.1}ms\n",
        report.files_inspected,
        report.ast_files_parsed,
        report.regex_fallback_files,
        report.total_lines,
        report.files_skipped,
        report.files_inaccessible,
        report.duration_ms
    ));
    out.push_str(&format!(
        "Content Merkle  : {} | Governed Suppressions: {}\n",
        &report.content_merkle[..16],
        report.suppressions.len()
    ));
    out.push_str(&format!(
        "Findings        : {} critical | {} high | {} medium | {} low | {} info\n",
        sc.critical_count, sc.high_count, sc.medium_count, sc.low_count, sc.info_count
    ));
    out.push_str("----------------------------------------------------------------------\n");
    out.push_str("Pillar Readiness:\n");
    for p in &sc.pillars {
        out.push_str(&format!(
            "  - {:<20} {:>3}/100  [{:<9}]  ({} finding(s))\n",
            p.pillar.as_str(),
            p.score,
            p.status,
            p.open_findings
        ));
    }
    if !report.findings.is_empty() {
        out.push_str("----------------------------------------------------------------------\n");
        out.push_str("Findings:\n");
        for f in &report.findings {
            let loc = if f.line > 0 {
                format!("{}:{}:{}", f.file, f.line, f.column.max(1))
            } else {
                format!("{} (repo-invariant)", f.file)
            };
            out.push_str(&format!(
                "  [{}|{}|{}] {} {} — {}\n    id={} | detail={}\n    evidence={}\n    fix={}\n",
                f.severity.as_str().to_uppercase(),
                f.pillar.as_str(),
                f.cwe_id,
                f.rule_id,
                loc,
                f.title,
                f.id,
                f.message,
                f.redacted_snippet,
                f.remediation
            ));
        }
    } else {
        out.push_str("----------------------------------------------------------------------\n");
        out.push_str("Findings (0): Zero contagion isolation, invite-admission, memory immortality, or silent-loop defects detected.\n");
    }
    if !report.suppressions.is_empty() {
        out.push_str("----------------------------------------------------------------------\n");
        out.push_str("Audited Governed Suppressions:\n");
        for s in &report.suppressions {
            out.push_str(&format!(
                "  ~ {} {}:{} owner={} reason=\"{}\"\n",
                s.rule_id, s.file, s.line, s.owner, s.reason
            ));
        }
    }
    out.push_str("----------------------------------------------------------------------\n");
    out.push_str(&format!("Coverage Caveat: {}\n", report.coverage_caveat));
    out.push_str("======================================================================\n");
    out
}

pub fn format_compact_report(report: &ShieldScanReport) -> String {
    let mut out = format!(
        "heav3ns-shield status={} grade={} score={} crit={} high={} med={} low={} sup={} ast={} ms={:.1}\n",
        report.scorecard.status,
        report.scorecard.grade,
        report.scorecard.overall_score,
        report.scorecard.critical_count,
        report.scorecard.high_count,
        report.scorecard.medium_count,
        report.scorecard.low_count,
        report.suppressions.len(),
        report.ast_files_parsed,
        report.duration_ms
    );
    for f in &report.findings {
        out.push_str(&format!(
            "{} {} {}:{}:{} {} ({})\n",
            f.severity.as_str(),
            f.rule_id,
            f.file,
            f.line,
            f.column,
            f.title,
            f.id
        ));
    }
    out
}

pub fn format_github_annotations(report: &ShieldScanReport) -> String {
    let mut out = String::new();
    for f in &report.findings {
        let level = match f.severity {
            crate::domain::models::Severity::Critical | crate::domain::models::Severity::High => {
                "error"
            }
            crate::domain::models::Severity::Medium => "warning",
            _ => "notice",
        };
        if f.line > 0 {
            out.push_str(&format!(
                "::{level} file={},line={},col={},title={} ({}) {}::{} — {}\n",
                f.file,
                f.line,
                f.column.max(1),
                f.rule_id,
                f.cwe_id,
                f.title,
                f.message,
                f.remediation
            ));
        } else {
            out.push_str(&format!(
                "::{level} file={},line=1,title={} ({}) {}::{} — {}\n",
                f.file, f.rule_id, f.cwe_id, f.title, f.message, f.remediation
            ));
        }
    }
    out
}

pub fn format_sarif_report(report: &ShieldScanReport) -> String {
    let rules_json: Vec<serde_json::Value> = SHIELD_RULES
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "name": r.title,
                "shortDescription": { "text": r.title },
                "fullDescription": { "text": r.rationale },
                "help": {
                    "text": r.remediation,
                    "markdown": format!(
                        "### {} — {}\n\n**Rationale:** {}\n\n**Remediation:** {}\n\n**Detection Scope:** {}",
                        r.id, r.title, r.rationale, r.remediation, r.detection_limitation
                    )
                },
                "defaultConfiguration": { "level": r.severity.sarif_level() },
                "properties": {
                    "tags": ["security", "agents", "ic-001", "inference-contagion", r.pillar.as_str(), r.cwe_id],
                    "security-severity": r.security_severity,
                    "precision": match r.confidence {
                        crate::domain::models::Confidence::High => "high",
                        crate::domain::models::Confidence::Medium => "medium",
                        crate::domain::models::Confidence::Low => "low",
                    }
                }
            })
        })
        .collect();

    let mut results_json: Vec<serde_json::Value> = report
        .findings
        .iter()
        .map(|f| {
            json!({
                "ruleId": f.rule_id,
                "level": f.severity.sarif_level(),
                "message": {
                    "text": format!("{} ({}) — Fix: {}", f.message, f.redacted_snippet, f.remediation)
                },
                "partialFingerprints": { "primaryLocationLineHash": f.id },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": f.file },
                        "region": {
                            "startLine": f.line.max(1),
                            "startColumn": f.column.max(1),
                            "snippet": { "text": f.redacted_snippet }
                        }
                    }
                }]
            })
        })
        .collect();

    for s in &report.suppressions {
        results_json.push(json!({
            "ruleId": s.rule_id,
            "level": "note",
            "message": { "text": format!("Suppressed in-source by {}: {}", s.owner, s.reason) },
            "locations": [{
                "physicalLocation": {
                    "artifactLocation": { "uri": s.file },
                    "region": { "startLine": s.line.max(1) }
                }
            }],
            "suppressions": [{
                "kind": "inSource",
                "status": "accepted",
                "justification": format!("owner={} reason={}", s.owner, s.reason)
            }]
        }));
    }

    serde_json::to_string_pretty(&json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "heav3ns-shield",
                    "version": report.engine_version,
                    "informationUri": "https://github.com/heav3ns/heav3ns-micro",
                    "rules": rules_json
                }
            },
            "results": results_json
        }]
    }))
    .unwrap_or_else(|_| "{}".to_string())
}

pub fn format_drift_terminal(drift: &BaselineDriftReport) -> String {
    let mut out = format!(
        "=== HEAV3NS-SHIELD DRIFT DIFF ({} -> {}) ===\nScore: {} -> {} | Regression: {}\nNew: {} | Resolved: {} | Unchanged: {}\n",
        &drift.baseline_merkle[..12],
        &drift.current_merkle[..12],
        drift.score_before,
        drift.score_after,
        drift.regression_detected,
        drift.new_findings.len(),
        drift.resolved_finding_ids.len(),
        drift.unchanged_count
    );
    for f in &drift.new_findings {
        out.push_str(&format!(
            "  + [{}|{}] {} {}:{}:{} — {}\n",
            f.severity.as_str().to_uppercase(),
            f.cwe_id,
            f.rule_id,
            f.file,
            f.line,
            f.column,
            f.title
        ));
    }
    out
}

pub fn format_rule_explanation(r: &ShieldRuleSpec) -> String {
    format!(
        "{} [{} | {} | {} | CVSS {}]\nTitle       : {}\nRationale   : {}\nRemediation : {}\nLimitation  : {}\n",
        r.id,
        r.severity.as_str().to_uppercase(),
        r.pillar.as_str(),
        r.cwe_id,
        r.security_severity,
        r.title,
        r.rationale,
        r.remediation,
        r.detection_limitation
    )
}
