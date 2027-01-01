// [LAYER: DOMAIN]
//! Pure Domain rule engine for TRUST & INTEGRITY — Zenith Assurance Architecture.
//! Handles deterministic finding IDs, epistemic rigor (Observed-first), ledger reconciliation
//! (No Duplicate Work + regression contradiction detection), Evidence-Based Decision Records (§7),
//! Separation-of-Duties verification gates (§20-§22), and the `SEC-xxx` / `TRUST` explain catalog.
//! Hard Invariant: 0% I/O.

use crate::domain::trust_assessment::{
    build_completeness_argument, build_coverage_statement, build_failure_modes, build_scorecard,
    build_system_discovery, build_threat_model, group_systemic_root_causes,
    select_adaptive_disciplines,
};
pub use crate::domain::trust_diff::{
    SecurityRuleExplanation, explain_security_rule, list_security_rules,
};
use crate::domain::trust_diff::{
    extract_critical_asset_hashes, seal_ledger_mutation, verify_ledger_integrity,
};
use crate::domain::trust_models::{
    AssuranceArgument, EvidenceClassification, EvidenceConfidence, EvidenceDecisionRecord,
    FindingDisposition, FindingSeverity, RemediationPriority, SystemDiscovery,
    TrustDecisionRequest, TrustFinding, TrustLedger, TrustMode, TrustScanReport,
    TrustVerifyRequest, TrustWorkspaceSnapshot, VerificationLevel, VerificationRecord,
};
use crate::plumbing::rot_healer::blake3_hex;
use crate::plumbing::security_scanner::RawSecuritySignal;
use crate::plumbing::trust_manifests::InlineSuppression;
use std::collections::{BTreeMap, BTreeSet};

pub const TRUST_SCHEMA_VERSION: &str = "trust-integrity/zenith-v1";

/// Deterministic stable finding identifier (`TF-<12 hex>`), anchored to rule + component + snippet hash.
pub fn stable_finding_id(rule_id: &str, component: &str, redacted_snippet: &str) -> String {
    let seed = format!("{rule_id}::{component}::{redacted_snippet}");
    let hex = blake3_hex(seed.as_bytes());
    format!("TF-{}", &hex[..12])
}

/// Computes remediation priority keeping severity and evidence confidence explicitly distinct (§13).
pub fn compute_remediation_priority(
    severity: FindingSeverity,
    confidence: EvidenceConfidence,
) -> RemediationPriority {
    match (severity, confidence) {
        (FindingSeverity::Critical, EvidenceConfidence::High | EvidenceConfidence::Medium) => {
            RemediationPriority::P0
        }
        (FindingSeverity::Critical, EvidenceConfidence::Low)
        | (FindingSeverity::High, EvidenceConfidence::High) => RemediationPriority::P1,
        (FindingSeverity::High, EvidenceConfidence::Medium | EvidenceConfidence::Low)
        | (FindingSeverity::Medium, EvidenceConfidence::High | EvidenceConfidence::Medium) => {
            RemediationPriority::P2
        }
        _ => RemediationPriority::P3,
    }
}

fn determine_assurance_status(
    snapshot: &TrustWorkspaceSnapshot,
    findings: &[TrustFinding],
    qualified: bool,
) -> (String, Vec<String>) {
    let open_crit_high = findings
        .iter()
        .filter(|f| {
            matches!(
                f.disposition,
                FindingDisposition::Open | FindingDisposition::InInvestigation
            ) && matches!(
                f.severity,
                FindingSeverity::Critical | FindingSeverity::High
            )
        })
        .count();

    let mut stop_conditions = Vec::new();
    if snapshot.files_inspected == 0 {
        stop_conditions.push(
            "STOP-DISCOVERY-EMPTY: Zero files were inspected within the authorized boundary."
                .to_string(),
        );
    }
    if snapshot.files_inaccessible > 0 {
        stop_conditions.push(format!(
            "STOP-PARTIAL-VISIBILITY: {} file(s) were inaccessible due to OS permissions; findings may be incomplete.",
            snapshot.files_inaccessible
        ));
    }

    let status = if !stop_conditions.is_empty() {
        "INCOMPLETE"
    } else if open_crit_high > 0 {
        "ACTION_REQUIRED"
    } else if qualified {
        "QUALIFIED"
    } else {
        "VERIFIED_PARTIAL"
    };
    (status.to_string(), stop_conditions)
}

/// Synthesizes a complete `TrustScanReport` from a scanned workspace snapshot and optional prior ledger.
#[allow(clippy::too_many_arguments)]
pub fn build_trust_scan_report(
    snapshot: &TrustWorkspaceSnapshot,
    mode: TrustMode,
    engagement_id: String,
    scope_filter: &[String],
    existing_ledger: Option<&TrustLedger>,
    engine_version: &str,
    duration_ms: f64,
    ledger_saved: bool,
) -> TrustScanReport {
    let discovery = build_system_discovery(snapshot);
    let coverage = build_coverage_statement(snapshot, &discovery, scope_filter);
    let mut findings = synthesize_findings(snapshot, &discovery, mode, scope_filter);
    if let Some(ledger) = existing_ledger {
        reconcile_with_ledger(&mut findings, ledger);
    }
    findings.sort_by(|a, b| {
        a.remediation_priority
            .cmp(&b.remediation_priority)
            .then_with(|| a.severity.cmp(&b.severity))
            .then_with(|| a.component.cmp(&b.component))
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.id.cmp(&b.id))
    });

    let root_cause_groups = group_systemic_root_causes(&findings);
    let disciplines = select_adaptive_disciplines(&discovery, mode);
    let threat_model = build_threat_model(&discovery, &findings);
    let failure_modes = build_failure_modes(&discovery);
    let scorecard = build_scorecard(&discovery, &coverage, &findings, existing_ledger);
    let completeness = build_completeness_argument(
        &discovery,
        &coverage,
        &disciplines,
        &threat_model,
        &findings,
        existing_ledger,
    );
    let ledger_integrity = existing_ledger.map(verify_ledger_integrity);
    let (assurance_status, mut stop_conditions_triggered) =
        determine_assurance_status(snapshot, &findings, completeness.qualified);
    let mut final_status = assurance_status;
    if let Some(ref li) = ledger_integrity {
        if !li.verified {
            stop_conditions_triggered.push(li.detail.clone());
            final_status = "INCOMPLETE".to_string();
        }
    }
    let achieved_assurance_ceiling = findings
        .iter()
        .map(|f| f.verification_level)
        .max()
        .unwrap_or(VerificationLevel::Level1ImplementationInspected);

    TrustScanReport {
        schema_version: TRUST_SCHEMA_VERSION.to_string(),
        engine: "meow-joy".to_string(),
        engine_version: engine_version.to_string(),
        engagement_id,
        mode,
        root_dir: snapshot.root_dir.clone(),
        merkle_root: snapshot.merkle_root.clone(),
        scanned_at_ms: snapshot.scanned_at_ms,
        assurance_status: final_status,
        achieved_assurance_ceiling,
        stop_conditions_triggered,
        discovery,
        coverage,
        disciplines,
        threat_model,
        failure_modes,
        findings,
        suppressions: snapshot.inline_suppressions.clone(),
        root_cause_groups,
        scorecard,
        completeness,
        ledger_integrity,
        ledger_saved,
        duration_ms,
    }
}

fn mode_matches_category(mode: TrustMode, category: &str) -> bool {
    match mode {
        TrustMode::FullAudit
        | TrustMode::Harden
        | TrustMode::DeepReview
        | TrustMode::Verify
        | TrustMode::TrustReport
        | TrustMode::ContinuousAssurance
        | TrustMode::WorkspaceHygiene => true,
        TrustMode::RedTeam => matches!(
            category,
            "secret_exposure"
                | "injection_and_execution"
                | "auth_and_configuration"
                | "agentic_threats"
                | "cryptography_and_transport"
        ),
        TrustMode::SupplyChain => matches!(category, "supply_chain" | "secret_exposure"),
        TrustMode::Resilience => {
            matches!(category, "observability_and_resilience" | "supply_chain")
        }
    }
}

fn is_validly_suppressed(sig: &RawSecuritySignal, suppressions: &[InlineSuppression]) -> bool {
    suppressions.iter().any(|s| {
        s.valid
            && s.file == sig.file
            && s.rule_id.eq_ignore_ascii_case(&sig.rule_id)
            && (s.line == sig.line || s.line + 1 == sig.line)
    })
}

fn synthesize_findings(
    snapshot: &TrustWorkspaceSnapshot,
    discovery: &SystemDiscovery,
    mode: TrustMode,
    scope_filter: &[String],
) -> Vec<TrustFinding> {
    let owners_by_path: BTreeMap<&str, &str> = snapshot
        .asset_entries
        .iter()
        .filter(|a| a.owner != "Unknown")
        .map(|a| (a.path.as_str(), a.owner.as_str()))
        .collect();
    let mut findings = Vec::new();
    let mut seen_ids = BTreeSet::new();

    for sig in &snapshot.raw_signals {
        if !scope_filter.is_empty()
            && !scope_filter
                .iter()
                .any(|s| sig.file.starts_with(s) || sig.file == *s)
        {
            continue;
        }
        if !mode_matches_category(mode, &sig.category) {
            continue;
        }
        if is_validly_suppressed(sig, &snapshot.inline_suppressions) {
            continue;
        }
        let mut finding = signal_to_finding(sig);
        if let Some(&owner) = owners_by_path.get(finding.component.as_str()) {
            finding.owner = Some(owner.to_string());
        }
        if seen_ids.insert(finding.id.clone()) {
            findings.push(finding);
        }
    }

    if scope_filter.is_empty() {
        append_structural_repo_findings(discovery, mode, &mut seen_ids, &mut findings);
    }
    findings
}

fn append_structural_repo_findings(
    discovery: &SystemDiscovery,
    mode: TrustMode,
    seen_ids: &mut BTreeSet<String>,
    findings: &mut Vec<TrustFinding>,
) {
    if let Some(f) = build_missing_lockfile_finding(discovery, mode) {
        if seen_ids.insert(f.id.clone()) {
            findings.push(f);
        }
    }
    if let Some(f) = build_missing_ci_finding(discovery, mode) {
        if seen_ids.insert(f.id.clone()) {
            findings.push(f);
        }
    }
}

fn build_missing_lockfile_finding(
    discovery: &SystemDiscovery,
    mode: TrustMode,
) -> Option<TrustFinding> {
    if discovery.manifests.is_empty()
        || !discovery.lockfiles.is_empty()
        || !mode_matches_category(mode, "supply_chain")
    {
        return None;
    }
    let comp = discovery.manifests[0].clone();
    let snippet = format!(
        "Manifests: {} (0 lockfiles discovered)",
        discovery.manifests.join(", ")
    );
    Some(TrustFinding {
        id: stable_finding_id("SEC-405", &comp, &snippet),
        rule_id: "SEC-405".to_string(),
        category: "supply_chain".to_string(),
        root_cause_class: "SupplyChainPinningGap".to_string(),
        title: "Package manifest present without committed dependency lockfile".to_string(),
        message: "Build manifest(s) exist without a discovered lockfile, weakening build reproducibility and transitive provenance.".to_string(),
        component: comp,
        line: 1,
        classification: EvidenceClassification::Observed,
        severity: FindingSeverity::Medium,
        confidence: EvidenceConfidence::High,
        remediation_priority: RemediationPriority::P2,
        verification_level: VerificationLevel::Level0Unverified,
        disposition: FindingDisposition::Open,
        evidence_source: "meow-joy::trust_discovery".to_string(),
        evidence_hash: blake3_hex(snippet.as_bytes()),
        redacted_snippet: snippet,
        detection_limitation: "Libraries sometimes intentionally omit lockfiles; verify whether this repo ships an application/CLI or a published library.".to_string(),
        reproduction_procedure: "Verify whether target repository ships a deployable application/CLI and check for a committed lockfile.".to_string(),
        remediation_hint: "Commit the canonical lockfile for deployable applications/CLIs and enforce frozen/locked installs in CI (`--locked` / `npm ci`).".to_string(),
        regression_test_ref: None,
        owner: None,
    })
}

fn build_missing_ci_finding(discovery: &SystemDiscovery, mode: TrustMode) -> Option<TrustFinding> {
    if !discovery.ci_workflows.is_empty()
        || discovery.source_files_count == 0
        || !mode_matches_category(mode, "observability_and_resilience")
    {
        return None;
    }
    let snippet = format!(
        "{} source files inspected; 0 CI/CD workflow files found",
        discovery.source_files_count
    );
    Some(TrustFinding {
        id: stable_finding_id("SEC-602", ".", &snippet),
        rule_id: "SEC-602".to_string(),
        category: "observability_and_resilience".to_string(),
        root_cause_class: "RegressionControlGap".to_string(),
        title: "No repository CI/CD verification workflow discovered".to_string(),
        message: "No `.github/workflows`, `.gitlab-ci.yml`, or `Jenkinsfile` was found inside the repository, leaving regression gates unverified at the repo boundary.".to_string(),
        component: ".".to_string(),
        line: 1,
        classification: EvidenceClassification::Observed,
        severity: FindingSeverity::Low,
        confidence: EvidenceConfidence::Medium,
        remediation_priority: RemediationPriority::P3,
        verification_level: VerificationLevel::Level0Unverified,
        disposition: FindingDisposition::Open,
        evidence_source: "meow-joy::trust_discovery".to_string(),
        evidence_hash: blake3_hex(snippet.as_bytes()),
        redacted_snippet: snippet,
        detection_limitation: "External CI systems hosted outside the repo tree are invisible to static scanning.".to_string(),
        reproduction_procedure: "Inspect repository root for CI pipeline definitions or confirm external CI enforcement.".to_string(),
        remediation_hint: "Add reproducible CI checks running tests, linters, and `meow-joy trust scan` on every pull request.".to_string(),
        regression_test_ref: None,
        owner: None,
    })
}

fn signal_to_finding(sig: &RawSecuritySignal) -> TrustFinding {
    let sev = FindingSeverity::from_str_name(&sig.severity);
    let conf = EvidenceConfidence::from_str_name(&sig.confidence);
    let priority = compute_remediation_priority(sev, conf);
    let id = stable_finding_id(&sig.rule_id, &sig.file, &sig.redacted_snippet);
    let evidence_hash = blake3_hex(
        format!(
            "{}|{}|{}|{}",
            sig.rule_id, sig.file, sig.line, sig.redacted_snippet
        )
        .as_bytes(),
    );

    TrustFinding {
        id,
        rule_id: sig.rule_id.clone(),
        category: sig.category.clone(),
        root_cause_class: sig.root_cause_class.clone(),
        title: sig.title.clone(),
        message: sig.message.clone(),
        component: sig.file.clone(),
        line: sig.line,
        classification: EvidenceClassification::Observed,
        severity: sev,
        confidence: conf,
        remediation_priority: priority,
        verification_level: VerificationLevel::Level0Unverified,
        disposition: FindingDisposition::Open,
        evidence_source: "meow-joy::security_scanner".to_string(),
        evidence_hash,
        redacted_snippet: sig.redacted_snippet.clone(),
        detection_limitation: sig.detection_limitation.clone(),
        reproduction_procedure: format!(
            "Inspect `{}` around line {} and validate reachability across its trust boundary before promoting classification.",
            sig.file, sig.line
        ),
        remediation_hint: sig.remediation_hint.clone(),
        regression_test_ref: None,
        owner: None,
    }
}

fn reconcile_with_ledger(findings: &mut [TrustFinding], ledger: &TrustLedger) {
    for f in findings.iter_mut() {
        if let Some(prev) = ledger.findings.iter().find(|p| p.id == f.id) {
            if prev.disposition == FindingDisposition::Verified
                || prev.disposition == FindingDisposition::Remediated
            {
                f.classification = EvidenceClassification::Contradicted;
                f.disposition = FindingDisposition::Open;
                f.verification_level = VerificationLevel::Level0Unverified;
                f.message = format!(
                    "[REGRESSION: previously {} in ledger] {}",
                    prev.disposition.as_str(),
                    f.message
                );
            } else {
                f.disposition = prev.disposition;
                f.classification = prev.classification;
                f.verification_level = prev.verification_level;
                f.regression_test_ref = prev.regression_test_ref.clone();
                f.owner = prev.owner.clone();
            }
        }
    }
}

/// Merges newly scanned findings into the persistent `TrustLedger` without duplicating IDs,
/// preserving tamper-evident history and recording critical asset hashes for §42 drift triggers.
pub fn merge_into_ledger(
    existing: Option<TrustLedger>,
    report: &TrustScanReport,
    snapshot: &TrustWorkspaceSnapshot,
) -> TrustLedger {
    let mut ledger = existing.unwrap_or_else(|| TrustLedger {
        schema_version: TRUST_SCHEMA_VERSION.to_string(),
        root_dir: report.root_dir.clone(),
        last_merkle_root: report.merkle_root.clone(),
        updated_at_ms: report.scanned_at_ms,
        revision: 0,
        ledger_chain_hash: String::new(),
        tracked_critical_assets: BTreeMap::new(),
        engagement_ids: Vec::new(),
        findings: Vec::new(),
        decisions: Vec::new(),
        verifications: Vec::new(),
        audit_log: Vec::new(),
    });

    ledger.last_merkle_root = report.merkle_root.clone();
    ledger.tracked_critical_assets = extract_critical_asset_hashes(snapshot);
    if !ledger.engagement_ids.contains(&report.engagement_id) {
        ledger.engagement_ids.push(report.engagement_id.clone());
    }

    let current_ids: BTreeSet<&str> = report.findings.iter().map(|f| f.id.as_str()).collect();
    let mut new_count = 0usize;
    let mut regressed_count = 0usize;
    for f in &report.findings {
        if f.classification == EvidenceClassification::Contradicted {
            regressed_count += 1;
        }
        if let Some(slot) = ledger.findings.iter_mut().find(|p| p.id == f.id) {
            *slot = f.clone();
        } else {
            new_count += 1;
            ledger.findings.push(f.clone());
        }
    }

    let mut auto_remediated = 0usize;
    if report.mode == TrustMode::FullAudit {
        for prev in &mut ledger.findings {
            if !current_ids.contains(prev.id.as_str())
                && prev.disposition == FindingDisposition::Open
            {
                prev.disposition = FindingDisposition::Remediated;
                if prev.verification_level < VerificationLevel::Level2AutomatedValidation {
                    prev.verification_level = VerificationLevel::Level2AutomatedValidation;
                }
                auto_remediated += 1;
            }
        }
    }

    seal_ledger_mutation(
        &mut ledger,
        "scan_merge",
        format!(
            "engagement={} mode={} findings={} new={} auto_remediated={} regressed={}",
            report.engagement_id,
            report.mode.as_str(),
            report.findings.len(),
            new_count,
            auto_remediated,
            regressed_count
        ),
        report.scanned_at_ms,
    );
    ledger
}

fn build_assurance_argument(
    finding: &TrustFinding,
    level: VerificationLevel,
    disposition: FindingDisposition,
    verifier_clean: &str,
    separated: bool,
    reproduced_before_fix: bool,
    evidence_summary: &str,
) -> AssuranceArgument {
    AssuranceArgument {
        claim: format!(
            "Finding `{}` (`{}` in `{}`) has disposition `{}` at {}.",
            finding.id,
            finding.rule_id,
            finding.component,
            disposition.as_str(),
            level.label()
        ),
        supporting_evidence: vec![
            evidence_summary.to_string(),
            format!("Original evidence hash: {}", finding.evidence_hash),
        ],
        reasoning: format!(
            "Evaluated by `{verifier_clean}` (independent_separation={separated}, reproduced_before_fix={reproduced_before_fix})."
        ),
        assumptions: vec![
            "Verification applies strictly to workspace state anchored at recorded Merkle root."
                .to_string(),
        ],
        scope: format!("{}:{}", finding.component, finding.line),
        counterarguments: vec![
            "Adjacent untested paths or runtime configuration changes could reintroduce equivalent exposure."
                .to_string(),
        ],
        known_limitations: vec![finding.detection_limitation.clone()],
        verification_level: level,
    }
}

fn validate_verification_gates(
    level: VerificationLevel,
    verifier: &str,
    implementer: Option<&str>,
    reproduced_before_fix: bool,
    evidence_summary: &str,
) -> Result<(String, bool), String> {
    let verifier_clean = verifier.trim();
    if verifier_clean.is_empty() {
        return Err("Verifier identity must not be empty (§20 Accountability).".to_string());
    }
    if evidence_summary.trim().is_empty() {
        return Err(
            "Evidence summary is required to record verification (§4 Evidence-First).".to_string(),
        );
    }
    let separated = implementer
        .map(|imp| !imp.trim().eq_ignore_ascii_case(verifier_clean))
        .unwrap_or(true);
    if level >= VerificationLevel::Level4IndependentVerification && !separated {
        return Err(format!(
            "Separation-of-Duties violation (§20): cannot claim {} when verifier `{verifier_clean}` equals implementer.",
            level.label()
        ));
    }
    if level >= VerificationLevel::Level3BehavioralReproduction && !reproduced_before_fix {
        return Err(format!(
            "Epistemic gate (§21): {} requires `--reproduced` proving pre-fix reproduction.",
            level.label()
        ));
    }
    Ok((verifier_clean.to_string(), separated))
}

/// Validates and records a `VerificationRecord` enforcing §20 Separation of Implementation & Verification.
pub fn apply_verification_record(
    ledger: &mut TrustLedger,
    req: &TrustVerifyRequest,
    now_ms: u64,
) -> Result<VerificationRecord, String> {
    let (verifier_clean, separated) = validate_verification_gates(
        req.level,
        &req.verifier,
        req.implementer.as_deref(),
        req.reproduced_before_fix,
        &req.evidence_summary,
    )?;
    let finding = ledger
        .findings
        .iter_mut()
        .find(|f| f.id == req.finding_id)
        .ok_or_else(|| {
            format!(
                "Finding `{}` not found in ledger; run `trust scan --save` first.",
                req.finding_id
            )
        })?;

    finding.verification_level = req.level;
    finding.disposition = req.disposition;
    finding.classification = if req.level >= VerificationLevel::Level4IndependentVerification {
        EvidenceClassification::Verified
    } else if req.reproduced_before_fix {
        EvidenceClassification::Demonstrated
    } else {
        EvidenceClassification::Observed
    };
    if let Some(ref test_ref) = req.regression_test_ref {
        finding.regression_test_ref = Some(test_ref.clone());
    }
    let argument = build_assurance_argument(
        finding,
        req.level,
        req.disposition,
        &verifier_clean,
        separated,
        req.reproduced_before_fix,
        &req.evidence_summary,
    );
    let rec = VerificationRecord {
        finding_id: req.finding_id.clone(),
        merkle_root: ledger.last_merkle_root.clone(),
        recorded_at_ms: now_ms,
        verifier: verifier_clean.clone(),
        implementer: req.implementer.as_deref().map(|s| s.trim().to_string()),
        independent_separation_satisfied: separated,
        verification_level: req.level,
        reproduced_before_fix: req.reproduced_before_fix,
        evidence_summary: req.evidence_summary.trim().to_string(),
        regression_test_ref: req.regression_test_ref.clone(),
        disposition: req.disposition,
        assurance_argument: argument,
    };
    ledger.verifications.push(rec.clone());
    seal_ledger_mutation(
        ledger,
        "verification",
        format!(
            "finding={} level=L{} verifier={} disp={}",
            req.finding_id,
            req.level.numeric(),
            verifier_clean,
            req.disposition.as_str()
        ),
        now_ms,
    );
    Ok(rec)
}

/// Validates and records an Evidence-Based Decision Record (EBDR, §7).
pub fn apply_decision_record(
    ledger: &mut TrustLedger,
    req: &TrustDecisionRequest,
    now_ms: u64,
) -> Result<EvidenceDecisionRecord, String> {
    let action = req.chosen_action.trim().to_ascii_lowercase();
    if !matches!(
        action.as_str(),
        "remediate" | "isolate" | "configure" | "monitor" | "accept-risk" | "defer" | "remove"
    ) {
        return Err(format!(
            "Invalid decision action `{}` (expected remediate|isolate|configure|monitor|accept-risk|defer|remove)",
            req.chosen_action
        ));
    }
    if req.owner.trim().is_empty() || req.rationale.trim().is_empty() {
        return Err("Decision owner and rationale are mandatory (§7 EBDR).".to_string());
    }

    if let Some(finding) = ledger.findings.iter_mut().find(|f| f.id == req.finding_id) {
        finding.owner = Some(req.owner.trim().to_string());
        if action == "accept-risk" {
            finding.disposition = FindingDisposition::AcceptedRisk;
        }
    }

    let rec = EvidenceDecisionRecord {
        decision_id: req.decision_id.trim().to_string(),
        finding_id: req.finding_id.trim().to_string(),
        merkle_root: ledger.last_merkle_root.clone(),
        recorded_at_ms: now_ms,
        chosen_action: action.clone(),
        owner: req.owner.trim().to_string(),
        rationale: req.rationale.trim().to_string(),
        rejected_alternatives: req.rejected_alternatives.clone(),
        validation_requirements: if req.validation_requirements.trim().is_empty() {
            "Level 2 automated regression test + Level 4 independent verification for High/Critical."
                .to_string()
        } else {
            req.validation_requirements.trim().to_string()
        },
        review_conditions: if req.review_conditions.trim().is_empty() {
            "Reassess on dependency change, boundary change, or security incident (§42)."
                .to_string()
        } else {
            req.review_conditions.trim().to_string()
        },
    };
    ledger.decisions.push(rec.clone());
    seal_ledger_mutation(
        ledger,
        "decision",
        format!(
            "decision={} finding={} action={} owner={}",
            rec.decision_id, rec.finding_id, action, rec.owner
        ),
        now_ms,
    );
    Ok(rec)
}
