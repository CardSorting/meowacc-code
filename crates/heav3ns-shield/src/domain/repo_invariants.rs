// [LAYER: DOMAIN]
//! Cross-file architectural invariant synthesizer, scan-profile filter, 6-pillar scorecard
//! evaluator, and BLAKE3 tamper-evident baseline drift comparator (0% I/O, 0 structs).

use crate::domain::baseline_models::{ShieldBaseline, ShieldScanReport, ShieldScorecard};
use crate::domain::drift_models::BaselineDriftReport;
use crate::domain::interfaces::ScannedRepoSnapshot;
use crate::domain::core_enums::{
    Confidence, Pillar, SHIELD_SCHEMA_VERSION, ScanProfile, Severity,
};
use crate::domain::rules_catalog::{SHIELD_RULES, lookup_rule};
use crate::domain::scan_models::{Finding, PillarScore, ScanOptions};
use crate::plumbing::code_scanner::{FileDefenseSignals, FileRole};
use crate::plumbing::hashing::blake3_hex;
use std::collections::{BTreeMap, BTreeSet};

pub fn stable_finding_id(rule_id: &str, file: &str, snippet: &str) -> String {
    let seed = format!("{rule_id}::{file}::{snippet}");
    format!("HS-{}", &blake3_hex(seed.as_bytes())[..12])
}

/// Computes a deterministic BLAKE3 tamper-detection checksum over a `ShieldBaseline` payload.
pub fn compute_baseline_integrity_hash(b: &ShieldBaseline) -> String {
    let seed = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}",
        b.schema_version,
        b.engine_version,
        b.rule_count,
        b.repo_root,
        b.content_merkle,
        b.overall_score,
        b.critical_count,
        b.high_count,
        b.finding_ids.join(",")
    );
    blake3_hex(seed.as_bytes())
}

pub fn verify_baseline_integrity(b: &ShieldBaseline) -> Result<(), String> {
    if b.integrity_hash.is_empty() {
        return Ok(());
    }
    let expected = compute_baseline_integrity_hash(b);
    if b.integrity_hash != expected {
        return Err(format!(
            "baseline_tamper_detected: stored integrity_hash '{}' does not match recomputed '{}'",
            b.integrity_hash, expected
        ));
    }
    Ok(())
}

fn push_arch_gap(findings: &mut Vec<Finding>, rule_id: &str, anchor_file: &str, detail: &str) {
    let Some(spec) = lookup_rule(rule_id) else {
        return;
    };
    let id = stable_finding_id(spec.id, "<repo-architecture>", detail);
    findings.push(Finding {
        id,
        rule_id: spec.id.to_string(),
        pillar: spec.pillar,
        severity: spec.severity,
        confidence: spec.confidence,
        cwe_id: spec.cwe_id.to_string(),
        security_severity: spec.security_severity.to_string(),
        architectural_gap: true,
        file: anchor_file.to_string(),
        line: 0,
        column: 0,
        role: FileRole::RuntimeCore,
        title: spec.title.to_string(),
        message: detail.to_string(),
        redacted_snippet: detail.to_string(),
        remediation: spec.remediation.to_string(),
        detection_limitation: spec.detection_limitation.to_string(),
    });
}

fn evaluate_architectural_invariants(
    d: &FileDefenseSignals,
    profile: ScanProfile,
    anchor_file: &str,
    findings: &mut Vec<Finding>,
) {
    if matches!(profile, ScanProfile::Library | ScanProfile::Minimal | ScanProfile::Workspace) {
        return;
    }

    if d.has_bot_invite_surfaces && !d.has_invite_admission_preflight {
        push_arch_gap(
            findings,
            "INV-006",
            anchor_file,
            "Agent invitation/trigger surfaces exist without a centralized fail-closed `evaluate_agent_invite` admission preflight gate.",
        );
    }

    if d.has_shared_state_bridge && !d.has_source_isolation_manifest_check {
        push_arch_gap(
            findings,
            "CTG-006",
            anchor_file,
            "Persistent shared state bridges exist without an IC-001 `verify_session_isolation_manifest` guard preventing raw/retired source leakage into downstream sessions.",
        );
    }

    if d.has_context_pool_or_kb && !d.has_stale_memory_quarantine_sweep {
        push_arch_gap(
            findings,
            "MEM-005",
            anchor_file,
            "Persistent context pools / knowledge bases exist without a periodic `quarantine_stale_unverified_memory` epistemic freshness sweep.",
        );
    }

    if d.has_agent_orchestration {
        if !d.has_claim_echo_breaker {
            push_arch_gap(
                findings,
                "SLD-004",
                anchor_file,
                "Multi-agent orchestration lacks a cross-session unverified claim-echo amplification circuit breaker (`CrossSessionLoopTracker` / `trace_contagion_chain`).",
            );
        }
        if !d.has_non_regression_drift_monitor {
            push_arch_gap(
                findings,
                "SLD-005",
                anchor_file,
                "Multi-agent orchestration lacks a non-regression epistemic drift monitor detecting spec-vs-claim divergence when unit tests pass 100%.",
            );
        }
    }
}

fn severity_penalty(sev: Severity) -> u32 {
    match sev {
        Severity::Critical => 25,
        Severity::High => 12,
        Severity::Medium => 5,
        Severity::Low => 2,
        Severity::Info => 0,
    }
}

fn compute_grade(score: u32, crit: usize, high: usize) -> String {
    if crit > 0 {
        return "F".to_string();
    }
    if high > 0 {
        return if score >= 75 { "C" } else { "D" }.to_string();
    }
    match score {
        98..=100 => "A+".to_string(),
        90..=97 => "A".to_string(),
        80..=89 => "B".to_string(),
        70..=79 => "C".to_string(),
        _ => "D".to_string(),
    }
}

pub fn synthesize_scan_report(
    snapshot: &ScannedRepoSnapshot,
    options: &ScanOptions,
    engine_version: &str,
    duration_ms: f64,
) -> ShieldScanReport {
    let disabled: BTreeSet<String> = options
        .disabled_rules
        .iter()
        .map(|r| r.trim().to_ascii_uppercase())
        .collect();
    let anchor_file = if snapshot.anchor_file.is_empty() {
        "Cargo.toml".to_string()
    } else {
        snapshot.anchor_file.clone()
    };

    let mut findings = Vec::with_capacity(snapshot.raw_signals.len() + 12);
    for sig in &snapshot.raw_signals {
        if let Some(spec) = lookup_rule(&sig.rule_id) {
            // Respect Workspace vs Runtime profile scoping.
            if options.profile == ScanProfile::Workspace && sig.role.is_runtime_code() {
                continue;
            }
            if options.profile == ScanProfile::Runtime && sig.role.is_workspace_surface() {
                continue;
            }
            let confidence = if sig.low_confidence {
                Confidence::Low
            } else {
                spec.confidence
            };
            let message = if sig.detail.is_empty() {
                spec.rationale.to_string()
            } else {
                sig.detail.clone()
            };
            findings.push(Finding {
                id: stable_finding_id(spec.id, &sig.file, &sig.redacted_snippet),
                rule_id: spec.id.to_string(),
                pillar: spec.pillar,
                severity: spec.severity,
                confidence,
                cwe_id: spec.cwe_id.to_string(),
                security_severity: spec.security_severity.to_string(),
                architectural_gap: false,
                file: sig.file.clone(),
                line: sig.line,
                column: sig.column,
                role: sig.role,
                title: spec.title.to_string(),
                message,
                redacted_snippet: sig.redacted_snippet.clone(),
                remediation: spec.remediation.to_string(),
                detection_limitation: spec.detection_limitation.to_string(),
            });
        }
    }

    if options.check_architectural_invariants && options.only_paths.is_empty() {
        evaluate_architectural_invariants(
            &snapshot.defense,
            options.profile,
            &anchor_file,
            &mut findings,
        );
    }

    let mut seen_ids = BTreeSet::new();
    findings.retain(|f| {
        if disabled.contains(&f.rule_id) {
            return false;
        }
        if !options.only_pillars.is_empty() && !options.only_pillars.contains(&f.pillar) {
            return false;
        }
        seen_ids.insert(format!("{}:{}:{}:{}", f.rule_id, f.file, f.line, f.message))
    });
    findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.rule_id.cmp(&b.rule_id))
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.column.cmp(&b.column))
    });

    let mut per_pillar: BTreeMap<Pillar, (u32, usize)> = BTreeMap::new();
    for &p in Pillar::all() {
        per_pillar.insert(p, (100, 0));
    }
    let (mut crit, mut high, mut med, mut low, mut info) = (0, 0, 0, 0, 0);
    for f in &findings {
        match f.severity {
            Severity::Critical => crit += 1,
            Severity::High => high += 1,
            Severity::Medium => med += 1,
            Severity::Low => low += 1,
            Severity::Info => info += 1,
        }
        if let Some((score, count)) = per_pillar.get_mut(&f.pillar) {
            *score = score.saturating_sub(severity_penalty(f.severity));
            *count += 1;
        }
    }

    let pillars: Vec<PillarScore> = Pillar::all()
        .iter()
        .map(|&pillar| {
            let (score, open_findings) = per_pillar[&pillar];
            let status = if score == 100 {
                "SOVEREIGN"
            } else if score >= 80 {
                "HARDENED"
            } else if score >= 50 {
                "AT_RISK"
            } else {
                "EXPOSED"
            };
            PillarScore {
                pillar,
                score,
                open_findings,
                status: status.to_string(),
            }
        })
        .collect();

    let overall_score = if pillars.is_empty() {
        100
    } else {
        pillars.iter().map(|p| p.score).sum::<u32>() / pillars.len() as u32
    };
    let grade = compute_grade(overall_score, crit, high);
    let status = if snapshot.files_inspected == 0 {
        "INCOMPLETE"
    } else if crit > 0 || high > 0 {
        "ACTION_REQUIRED"
    } else if med > 0 {
        "HARDENED_WITH_ADVISORIES"
    } else {
        "SOVEREIGN"
    };

    ShieldScanReport {
        schema_version: SHIELD_SCHEMA_VERSION.to_string(),
        engine: "heav3ns-shield".to_string(),
        engine_version: engine_version.to_string(),
        profile: options.profile,
        repo_root: snapshot.repo_root.clone(),
        anchor_file,
        content_merkle: snapshot.content_merkle.clone(),
        files_inspected: snapshot.files_inspected,
        ast_files_parsed: snapshot.ast_files_parsed,
        regex_fallback_files: snapshot.regex_fallback_files,
        files_skipped: snapshot.files_skipped_binary_or_large,
        files_inaccessible: snapshot.files_inaccessible,
        total_lines: snapshot.total_lines,
        duration_ms,
        defense_surface: snapshot.defense.clone(),
        suppressions: snapshot.suppressions.clone(),
        scorecard: ShieldScorecard {
            overall_score,
            grade,
            status: status.to_string(),
            critical_count: crit,
            high_count: high,
            medium_count: med,
            low_count: low,
            info_count: info,
            pillars,
        },
        findings,
        coverage_caveat: "Static AST & workspace-surface analysis verifies structural contagion isolation, invite admission gates, and memory TTL hygiene; pair with `heav3ns-shield audit-state`, `check-invite`, `check-handoff`, and `trace-chain` to guard live multi-session state.".to_string(),
    }
}

pub fn to_baseline(report: &ShieldScanReport) -> ShieldBaseline {
    let mut ids: Vec<String> = report.findings.iter().map(|f| f.id.clone()).collect();
    ids.sort();
    ids.dedup();
    let mut baseline = ShieldBaseline {
        schema_version: report.schema_version.clone(),
        engine_version: report.engine_version.clone(),
        rule_count: SHIELD_RULES.len(),
        repo_root: report.repo_root.clone(),
        content_merkle: report.content_merkle.clone(),
        overall_score: report.scorecard.overall_score,
        finding_ids: ids,
        critical_count: report.scorecard.critical_count,
        high_count: report.scorecard.high_count,
        integrity_hash: String::new(),
    };
    baseline.integrity_hash = compute_baseline_integrity_hash(&baseline);
    baseline
}

pub fn diff_against_baseline(
    baseline: &ShieldBaseline,
    current: &ShieldScanReport,
) -> BaselineDriftReport {
    let base_set: BTreeSet<&str> = baseline.finding_ids.iter().map(String::as_str).collect();
    let curr_set: BTreeSet<&str> = current.findings.iter().map(|f| f.id.as_str()).collect();
    let new_findings: Vec<Finding> = current
        .findings
        .iter()
        .filter(|f| !base_set.contains(f.id.as_str()))
        .cloned()
        .collect();
    let resolved_finding_ids: Vec<String> = baseline
        .finding_ids
        .iter()
        .filter(|id| !curr_set.contains(id.as_str()))
        .cloned()
        .collect();
    let unchanged_count = current.findings.len().saturating_sub(new_findings.len());
    let regression_detected =
        !new_findings.is_empty() || current.scorecard.overall_score < baseline.overall_score;

    BaselineDriftReport {
        baseline_merkle: baseline.content_merkle.clone(),
        current_merkle: current.content_merkle.clone(),
        score_before: baseline.overall_score,
        score_after: current.scorecard.overall_score,
        new_findings,
        resolved_finding_ids,
        unchanged_count,
        regression_detected,
    }
}
