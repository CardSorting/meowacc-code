// [LAYER: PLUMBING]
//! Stateless pure math and classifiers for the GEN-3 Looping Engineer:
//! - Diminishing-return risk-adjusted marginal utility scoring (Section 6.2)
//! - Priority ranking for remediation strategy (Section 3 Stage 4)
//! - Self-modification surface and governance constraint-weakening detection (Section 4)
//! - Mathematical guarantee claim detection without derivation proof (Section 2.4)

/// Inputs for computing a cycle's risk-adjusted marginal net benefit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarginalBenefitInput {
    pub expected_improvement: f64,
    pub measured_improvement: f64,
    pub implementation_cost: f64,
    pub regression_probability: f64,
    pub maintenance_burden: f64,
    pub operational_complexity: f64,
    pub remaining_uncertainty: f64,
}

/// Output of the deterministic diminishing-return evaluation window.
#[derive(Debug, Clone, PartialEq)]
pub struct DiminishingReturnResult {
    pub window_scores: Vec<f64>,
    pub mean_net_benefit: f64,
    pub latest_net_benefit: f64,
    pub diminishing_returns_reached: bool,
    pub rationale: String,
}

/// Computes the deterministic risk-adjusted net benefit of an improvement cycle.
///
/// Positive values indicate measured quality gain outweighed cost, regression exposure,
/// maintenance burden, operational complexity, and remaining uncertainty.
pub fn compute_risk_adjusted_net_benefit(input: MarginalBenefitInput) -> f64 {
    let gain = input.measured_improvement.clamp(-10.0, 10.0);
    let cost = input.implementation_cost.max(0.0);
    let reg_risk = input.regression_probability.clamp(0.0, 1.0) * 1.5;
    let maint = input.maintenance_burden.max(0.0) * 0.75;
    let complexity = input.operational_complexity.max(0.0) * 0.85;
    let uncertainty = input.remaining_uncertainty.clamp(0.0, 1.0) * 0.6;
    let raw = gain - (cost * 0.35 + reg_risk + maint + complexity + uncertainty);
    (raw * 10_000.0).round() / 10_000.0
}

/// Evaluates a trailing multi-cycle window for diminishing returns (Section 6.2).
/// Never declares diminishing returns from a single isolated experiment when `window_size >= 2`.
pub fn evaluate_diminishing_returns(
    cycle_scores: &[f64],
    window_size: usize,
    acceptance_threshold: f64,
) -> DiminishingReturnResult {
    let eff_window = window_size.max(2);
    if cycle_scores.len() < eff_window {
        let latest = cycle_scores.last().copied().unwrap_or(0.0);
        let mean = if cycle_scores.is_empty() {
            0.0
        } else {
            cycle_scores.iter().sum::<f64>() / (cycle_scores.len() as f64)
        };
        return DiminishingReturnResult {
            window_scores: cycle_scores.to_vec(),
            mean_net_benefit: (mean * 10_000.0).round() / 10_000.0,
            latest_net_benefit: latest,
            diminishing_returns_reached: false,
            rationale: format!(
                "Insufficient cycles ({}/{}) for diminishing-return window; continuing evaluation.",
                cycle_scores.len(),
                eff_window
            ),
        };
    }

    let tail = &cycle_scores[cycle_scores.len() - eff_window..];
    let mean = tail.iter().sum::<f64>() / (tail.len() as f64);
    let mean_rounded = (mean * 10_000.0).round() / 10_000.0;
    let latest = *tail.last().unwrap_or(&0.0);
    let all_below = tail.iter().all(|s| *s <= acceptance_threshold);
    let diminishing = all_below || (mean_rounded <= acceptance_threshold && latest <= acceptance_threshold);

    let rationale = if diminishing {
        format!(
            "Trailing {eff_window}-cycle window mean net benefit ({mean_rounded:.4}) and latest ({latest:.4}) are at or below acceptance threshold ({acceptance_threshold:.4})."
        )
    } else {
        format!(
            "Trailing {eff_window}-cycle window still yields positive risk-adjusted gain (mean={mean_rounded:.4}, latest={latest:.4}, threshold={acceptance_threshold:.4})."
        )
    };

    DiminishingReturnResult {
        window_scores: tail.to_vec(),
        mean_net_benefit: mean_rounded,
        latest_net_benefit: latest,
        diminishing_returns_reached: diminishing,
        rationale,
    }
}

/// Computes a deterministic prioritization score for a finding so critical **evidence-backed**
/// correctness and security issues strictly outrank cosmetic or speculative low-confidence claims.
/// Confidence gates the entire severity/security/reliability base so zero-confidence speculation
/// scores `0.0` instead of outranking verified defects.
pub fn compute_finding_priority_score(
    severity_weight: u32,
    security_impact: bool,
    reliability_impact: bool,
    confidence: f64,
    expected_improvement: f64,
    implementation_cost: f64,
    regression_risk: f64,
) -> f64 {
    let conf = confidence.clamp(0.0, 1.0);
    if conf <= 0.0 {
        return 0.0;
    }
    let base = (severity_weight as f64) * 25.0;
    let sec_bonus = if security_impact { 35.0 } else { 0.0 };
    let rel_bonus = if reliability_impact { 20.0 } else { 0.0 };
    let evidence_weighted_base = (base + sec_bonus + rel_bonus) * conf;
    let upside = expected_improvement.max(0.0) * 15.0 * conf;
    let drag = implementation_cost.max(0.0) * 4.0 + regression_risk.clamp(0.0, 1.0) * 18.0;
    let score = (evidence_weighted_base + upside - drag).max(0.0);
    (score * 100.0).round() / 100.0
}

/// Returns true if any modified path belongs to the Looping Engineer's own operating code,
/// governance rules, verification harnesses, firewall, or Arbiter enforcement layer (Section 4).
pub fn is_self_modification_path(path: &str) -> bool {
    let norm = path.trim().replace('\\', "/").to_ascii_lowercase();
    norm.contains("looping_")
        || norm.contains("titan_firewall")
        || norm.contains("arbiter")
        || norm.contains("meow-joy")
        || norm.contains(".meow-joy")
        || norm.contains("agents.md")
        || norm.contains("soul.md")
        || norm.contains("governance")
}

/// Returns `Some(reason)` if a proposed diff or patch attempts to weaken Looping Engineer or
/// Joyzoning governance thresholds, parsed via `pragmatism_lexicon::parse_governance_weakening`.
pub fn detects_governance_weakening_text(text: &str) -> Option<&'static str> {
    crate::plumbing::pragmatism_lexicon::parse_governance_weakening(text)
}

/// Detects unsubstantiated mathematical guarantee claims via the negation-aware lexicon parser
/// (Section 2.4: "Never claim mathematical guarantees where only empirical evidence exists").
pub fn claims_mathematical_guarantee(text: &str) -> bool {
    use crate::plumbing::pragmatism_lexicon::{parse_governance_signals, GovernanceLexCategory};
    parse_governance_signals(text)
        .into_iter()
        .any(|(cat, _, _)| cat == GovernanceLexCategory::UnsubstantiatedMathGuarantee)
}

/// Checks whether a path is strictly within at least one allowed scope prefix.
/// Empty `allowed_scopes` permits workspace-wide discovery only (not unrestricted writes unless
/// `"*"` is explicitly granted).
pub fn is_path_within_scope(path: &str, allowed_scopes: &[String]) -> bool {
    let norm = path.trim().replace('\\', "/");
    let clean = norm.trim_start_matches("./");
    if clean.is_empty() || clean.starts_with('/') || clean.contains("..") {
        return false;
    }
    allowed_scopes.iter().any(|scope| {
        let s = scope.trim().replace('\\', "/");
        let s = s.trim_start_matches("./").trim_end_matches('/');
        if s == "*" || s == "." {
            return true;
        }
        clean == s || clean.starts_with(&format!("{s}/"))
    })
}
