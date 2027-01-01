// [LAYER: DOMAIN]
//! Pure Domain State Machine for the Bounded Self-Observing / Self-Judging Zenith Loop.
//! Escalates rigor (`EXCAVATE` -> `FORTIFY` -> `TRANSCEND` -> `CONVERGE`), quantifies Pass Gravity,
//! catches regressions/oscillations/bypass-evasion, and stops cleanly when gravity plateaus.
//! Hard Invariant: 0% I/O.

use crate::domain::models::{AuditReport, ZenithObservation, ZenithPolicy, ZenithSession};
use crate::domain::rot_rules::is_rot_code;
use std::collections::{HashMap, HashSet};

const NON_ACTIONABLE_TELEMETRY_CODES: &[&str] = &["SPI-207", "SPI-202", "SPI-300"];

pub struct ZenithTierSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub mandate: &'static str,
}

pub const ZENITH_TIERS: &[ZenithTierSpec] = &[
    ZenithTierSpec {
        id: "EXCAVATE",
        title: "Pass 1 — Structural Conformance & Repo Rot Eradication",
        mandate: "Eliminate every blocking violation, dead import, unused class, zombie export, dead feature island, legacy shim, and hollow barrel class. Delete dead code outright; never hide fixes behind wrappers or lenient waivers.",
    },
    ZenithTierSpec {
        id: "FORTIFY",
        title: "Pass 2 — Guarantees, Edge Cases, & Anti-Whack-a-Mole Hardening",
        mandate: "Inspect every assumption and boundary condition. Replace loose guesses with explicit invariants, extract concrete infrastructure leaks behind Domain traits, and simplify high-complexity hotspots.",
    },
    ZenithTierSpec {
        id: "TRANSCEND",
        title: "Pass 3 — Ceiling-Raising & Architectural Simplification",
        mandate: "Find the remaining technical ceiling, determine why it exists, and raise it. Preserve what works, cut unnecessary complexity and indirection, and prove zero regressions with full verification.",
    },
    ZenithTierSpec {
        id: "CONVERGE",
        title: "Pass 4 — Focused Regression Recovery & Final Proof",
        mandate: "Resolve only verified regressions or residual high-gravity defects. Do not churn stable code; prove convergence with clean verification evidence.",
    },
];

pub fn normalize_zenith_policy(mut policy: ZenithPolicy) -> ZenithPolicy {
    policy.max_passes = policy.max_passes.clamp(1, 8);
    policy.max_regression_retries = policy.max_regression_retries.clamp(1, 3);
    policy.min_gravity = policy.min_gravity.clamp(0.1, 50.0);
    policy.plateau_limit = policy.plateau_limit.clamp(1, 3);
    policy.target_quality = policy.target_quality.clamp(70.0, 100.0);
    policy
}

pub fn compute_composite_quality(report: &AuditReport) -> (f64, usize, usize, usize, Vec<String>) {
    let blockers: Vec<&crate::domain::models::Diagnostic> = report
        .violations
        .iter()
        .filter(|d| !NON_ACTIONABLE_TELEMETRY_CODES.contains(&d.code.as_str()))
        .collect();
    let actionable_advisories: Vec<&crate::domain::models::Diagnostic> = report
        .advisories
        .iter()
        .filter(|d| !NON_ACTIONABLE_TELEMETRY_CODES.contains(&d.code.as_str()))
        .collect();

    let rot_count = report
        .violations
        .iter()
        .chain(report.advisories.iter())
        .filter(|d| is_rot_code(&d.code))
        .count();

    let mut finding_ids: Vec<String> = blockers
        .iter()
        .chain(actionable_advisories.iter())
        .map(|d| d.finding_id.clone())
        .collect();
    finding_ids.sort();
    finding_ids.dedup();

    let base = 0.55 * report.summary.stability_score + 0.45 * report.summary.rot_index;
    let penalty = (blockers.len() as f64) * 2.5
        + (actionable_advisories.len() as f64) * 0.4
        + (report.summary.bypassed_count as f64) * 3.0;
    let quality = (base - penalty).clamp(0.0, 100.0);

    (
        (quality * 100.0).round() / 100.0,
        blockers.len(),
        rot_count,
        actionable_advisories.len(),
        finding_ids,
    )
}

/// Initializes a new Zenith convergence session from a baseline audit report.
pub fn start_zenith_session(
    id: &str,
    root_dir: &str,
    report: &AuditReport,
    raw_policy: ZenithPolicy,
) -> ZenithSession {
    let policy = normalize_zenith_policy(raw_policy);
    let (quality, blockers, rot_count, advisories, finding_ids) = compute_composite_quality(report);

    let initial_tier = if blockers > 0 || rot_count > 0 {
        0 // EXCAVATE
    } else if advisories > 0 {
        1 // FORTIFY
    } else {
        2 // TRANSCEND
    };

    let already_zenith = !policy.deep
        && blockers == 0
        && rot_count == 0
        && advisories == 0
        && quality >= policy.target_quality;

    let (verdict, should_continue, status, reason) = if already_zenith {
        (
            "STOP_ZENITH_REACHED".to_string(),
            false,
            "completed".to_string(),
            format!(
                "Baseline already at Zenith (quality {quality:.1} >= {:.1}, 0 blockers, 0 rot).",
                policy.target_quality
            ),
        )
    } else {
        (
            "CONTINUE_ESCALATE".to_string(),
            true,
            "active".to_string(),
            format!(
                "Baseline captured (quality {quality:.1}, blockers={blockers}, rot={rot_count}, advisories={advisories}). Starting {}.",
                ZENITH_TIERS[initial_tier].id
            ),
        )
    };

    let baseline = ZenithObservation {
        pass: 0,
        tier_id: "BASELINE".to_string(),
        merkle_root: report.summary.merkle_root.clone(),
        stability_score: report.summary.stability_score,
        rot_index: report.summary.rot_index,
        composite_quality: quality,
        blocker_count: blockers,
        rot_count,
        advisory_count: advisories,
        bypassed_count: report.summary.bypassed_count,
        tests_passed: None,
        summary: "Baseline observation".to_string(),
        finding_ids,
        verdict,
        pass_gravity: 0.0,
        should_continue,
        reason,
    };

    let next_directive = if should_continue {
        Some(build_pass_directive(
            &ZENITH_TIERS[initial_tier],
            report,
            None,
        ))
    } else {
        None
    };

    ZenithSession {
        id: id.to_string(),
        root_dir: root_dir.to_string(),
        status,
        policy,
        current_tier_index: initial_tier,
        regression_streak: 0,
        plateau_streak: 0,
        passes: vec![baseline],
        next_directive,
        metadata: HashMap::new(),
    }
}

/// Records a post-pass observation and self-judges whether to escalate, repair a regression, or stop cleanly.
pub fn judge_zenith_pass(
    session: &mut ZenithSession,
    report: &AuditReport,
    tests_passed: Option<bool>,
    summary: String,
) -> ZenithObservation {
    let prev = session
        .passes
        .last()
        .expect("ZenithSession always has at least a baseline observation")
        .clone();

    let pass_num = session.passes.len();
    let tier = &ZENITH_TIERS[session.current_tier_index.min(ZENITH_TIERS.len() - 1)];
    let (quality, blockers, rot_count, advisories, finding_ids) = compute_composite_quality(report);

    let prev_ids: HashSet<&str> = prev.finding_ids.iter().map(|s| s.as_str()).collect();
    let curr_ids: HashSet<&str> = finding_ids.iter().map(|s| s.as_str()).collect();
    let resolved_count = prev_ids.difference(&curr_ids).count();
    let introduced_count = curr_ids.difference(&prev_ids).count();

    let quality_delta = quality - prev.composite_quality;
    let blocker_delta = prev.blocker_count as isize - blockers as isize;
    let rot_delta = prev.rot_count as isize - rot_count as isize;

    // Pass Gravity G_k measures objective marginal value of the pass
    let raw_gravity = quality_delta
        + (blocker_delta.max(0) as f64) * 2.0
        + (rot_delta.max(0) as f64) * 1.5
        + (resolved_count as f64) * 0.5
        - (introduced_count as f64) * 1.5;
    let pass_gravity = (raw_gravity * 100.0).round() / 100.0;

    // Regression checks (tests failed, blockers/rot increased, bypass evasion added, or quality dropped)
    let bypass_evasion = report.summary.bypassed_count > prev.bypassed_count;
    let is_regression = tests_passed == Some(false)
        || blockers > prev.blocker_count
        || rot_count > prev.rot_count
        || bypass_evasion
        || quality < prev.composite_quality - 0.5;

    let unchanged_tree = report.summary.merkle_root == prev.merkle_root;

    // Whack-a-mole oscillation check: tree actually changed and reverted to an earlier pass state (A -> B -> A)
    let is_oscillation = !unchanged_tree
        && session.passes.len() >= 2
        && session.passes[..session.passes.len() - 1]
            .iter()
            .any(|p| p.merkle_root == report.summary.merkle_root);

    let (verdict, should_continue, reason, next_tier_idx) = if is_oscillation {
        (
            "HALT_OSCILLATION".to_string(),
            false,
            format!(
                "Circuit breaker tripped: workspace Merkle root {} reverted to an earlier pass state (whack-a-mole oscillation).",
                &report.summary.merkle_root[..12.min(report.summary.merkle_root.len())]
            ),
            session.current_tier_index,
        )
    } else if is_regression {
        session.regression_streak += 1;
        if session.regression_streak >= session.policy.max_regression_retries
            || prev.verdict == "CONTINUE_REGRESSION"
        {
            (
                "HALT_ROLLBACK".to_string(),
                false,
                format!(
                    "Regression persisted across {} repair pass(es) (tests_passed={:?}, blockers={}, rot={}, bypasses={}); rollback recommended.",
                    session.regression_streak,
                    tests_passed,
                    blockers,
                    rot_count,
                    report.summary.bypassed_count
                ),
                session.current_tier_index,
            )
        } else {
            (
                "CONTINUE_REGRESSION".to_string(),
                true,
                format!(
                    "Regression detected (tests_passed={:?}, blockers {}->{}, rot {}->{}, bypasses {}->{}); mandatory focused repair pass required.",
                    tests_passed,
                    prev.blocker_count,
                    blockers,
                    prev.rot_count,
                    rot_count,
                    prev.bypassed_count,
                    report.summary.bypassed_count
                ),
                session.current_tier_index,
            )
        }
    } else {
        session.regression_streak = 0;

        let zenith_reached = blockers == 0
            && rot_count == 0
            && tests_passed != Some(false)
            && quality >= session.policy.target_quality
            && (!session.policy.deep || pass_num >= 2);

        if zenith_reached {
            (
                "STOP_ZENITH_REACHED".to_string(),
                false,
                format!(
                    "Zenith achieved on pass {pass_num} (quality {quality:.1}, stability {:.1}%, rot {:.1}%, 0 blockers, 0 rot).",
                    report.summary.stability_score, report.summary.rot_index
                ),
                session.current_tier_index,
            )
        } else if unchanged_tree && blockers == 0 && rot_count == 0 {
            (
                "HALT_STALLED".to_string(),
                false,
                "No code changes detected since previous pass and zero blocking defects remain; stopping cleanly.".to_string(),
                session.current_tier_index,
            )
        } else if pass_num >= session.policy.max_passes {
            (
                "HALT_MAX_PASSES".to_string(),
                false,
                format!(
                    "Reached bounded max passes ({}). Stopping to prevent unbounded churn.",
                    session.policy.max_passes
                ),
                session.current_tier_index,
            )
        } else if pass_gravity < session.policy.min_gravity {
            session.plateau_streak += 1;
            if session.plateau_streak >= session.policy.plateau_limit {
                (
                    "STOP_GRAVITY_EXHAUSTED".to_string(),
                    false,
                    format!(
                        "Pass Gravity ({pass_gravity:.2}) fell below min_gravity ({:.2}) for {} pass(es); further passes lose marginal value. Stopping cleanly.",
                        session.policy.min_gravity, session.plateau_streak
                    ),
                    session.current_tier_index,
                )
            } else {
                let next_idx = (session.current_tier_index + 1).min(ZENITH_TIERS.len() - 1);
                (
                    "CONTINUE_ESCALATE".to_string(),
                    true,
                    format!(
                        "Low gravity ({pass_gravity:.2}) on pass {pass_num}; escalating to {} for one verification pass.",
                        ZENITH_TIERS[next_idx].id
                    ),
                    next_idx,
                )
            }
        } else {
            session.plateau_streak = 0;
            let next_idx = if blockers > 0 || rot_count > 0 {
                0
            } else {
                (session.current_tier_index + 1).min(ZENITH_TIERS.len() - 1)
            };
            (
                "CONTINUE_ESCALATE".to_string(),
                true,
                format!(
                    "High Pass Gravity ({pass_gravity:.2}, quality {:.1} -> {quality:.1}); escalating to {}.",
                    prev.composite_quality, ZENITH_TIERS[next_idx].id
                ),
                next_idx,
            )
        }
    };

    session.current_tier_index = next_tier_idx;
    if !should_continue {
        session.status = if verdict.starts_with("STOP_") {
            "completed".to_string()
        } else {
            "halted".to_string()
        };
        session.next_directive = None;
    } else {
        let reg_hint = if verdict == "CONTINUE_REGRESSION" {
            Some(reason.as_str())
        } else {
            None
        };
        session.next_directive = Some(build_pass_directive(
            &ZENITH_TIERS[next_tier_idx],
            report,
            reg_hint,
        ));
    }

    let obs = ZenithObservation {
        pass: pass_num,
        tier_id: tier.id.to_string(),
        merkle_root: report.summary.merkle_root.clone(),
        stability_score: report.summary.stability_score,
        rot_index: report.summary.rot_index,
        composite_quality: quality,
        blocker_count: blockers,
        rot_count,
        advisory_count: advisories,
        bypassed_count: report.summary.bypassed_count,
        tests_passed,
        summary,
        finding_ids,
        verdict,
        pass_gravity,
        should_continue,
        reason,
    };

    session.passes.push(obs.clone());
    obs
}

fn build_pass_directive(
    tier: &ZenithTierSpec,
    report: &AuditReport,
    regression_note: Option<&str>,
) -> String {
    let mut lines = vec![
        format!("=== {} ===", tier.title),
        format!("Mandate: {}", tier.mandate),
    ];
    if let Some(note) = regression_note {
        lines.push(format!("REGRESSION REPAIR REQUIRED: {note}"));
    }
    let top: Vec<String> = report
        .violations
        .iter()
        .chain(report.advisories.iter())
        .filter(|d| !NON_ACTIONABLE_TELEMETRY_CODES.contains(&d.code.as_str()))
        .take(10)
        .map(|d| format!("  - [{}] {}:{} — {}", d.code, d.file, d.line, d.message))
        .collect();
    if !top.is_empty() {
        lines.push("Top concrete targets:".to_string());
        lines.extend(top);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::models::{
        AuditSummary, Diagnostic, DoctorSummary, RotSummary, Severity, TelemetryStats,
    };
    use std::collections::BTreeMap;

    fn mock_report(
        merkle: &str,
        stability: f64,
        rot: f64,
        blockers: usize,
        bypassed: usize,
    ) -> AuditReport {
        let violations = (0..blockers)
            .map(|i| Diagnostic {
                finding_id: format!("f_{i}_{merkle}"),
                code: "SPI-112".into(),
                severity: Severity::Error,
                file: format!("src/f{i}.ts"),
                line: 1,
                message: "unused".into(),
                sop: "SOP".into(),
                remediation: "fix".into(),
            })
            .collect();
        AuditReport {
            engine: "meow-joy".into(),
            engine_version: "0.1.0".into(),
            root_dir: ".".into(),
            summary: AuditSummary {
                passed: blockers == 0,
                theme: "zenith".into(),
                status: if blockers == 0 {
                    "SOVEREIGN".into()
                } else {
                    "VIOLATION".into()
                },
                stability_score: stability,
                rot_index: rot,
                total_files: 5,
                total_edges: 2,
                violation_count: blockers,
                advisory_count: 0,
                bypassed_count: bypassed,
                merkle_root: merkle.into(),
                zone_counts: BTreeMap::new(),
            },
            violations,
            advisories: Vec::new(),
            rot: RotSummary::default(),
            doctor: DoctorSummary::default(),
            telemetry: TelemetryStats::default(),
        }
    }

    #[test]
    fn enforces_oscillation_bypass_evasion_stalled_gravity_and_deep_mode() {
        // 1. Deep mode does not stop on clean baseline; stalled unchanged tree halts cleanly
        let clean = mock_report("m0_aaaaaaaaaaaa", 100.0, 100.0, 0, 0);
        let mut s_deep = start_zenith_session(
            "deep",
            ".",
            &clean,
            ZenithPolicy {
                deep: true,
                ..ZenithPolicy::default()
            },
        );
        assert_eq!(s_deep.status, "active");
        let obs_stalled = judge_zenith_pass(&mut s_deep, &clean, Some(true), "no-op".into());
        assert_eq!(obs_stalled.verdict, "HALT_STALLED");

        // 2. True oscillation A -> B -> A trips HALT_OSCILLATION
        let r_a = mock_report("mA_aaaaaaaaaaaa", 70.0, 70.0, 3, 0);
        let r_b = mock_report("mB_bbbbbbbbbbbb", 80.0, 80.0, 2, 0);
        let mut s_osc = start_zenith_session("osc", ".", &r_a, ZenithPolicy::default());
        let o1 = judge_zenith_pass(&mut s_osc, &r_b, Some(true), "progress".into());
        assert_eq!(o1.verdict, "CONTINUE_ESCALATE");
        let o2 = judge_zenith_pass(&mut s_osc, &r_a, Some(true), "revert".into());
        assert_eq!(o2.verdict, "HALT_OSCILLATION");

        // 3. Bypass evasion trips CONTINUE_REGRESSION even if blockers drop
        let mut s_byp = start_zenith_session("byp", ".", &r_a, ZenithPolicy::default());
        let r_evade = mock_report("mC_cccccccccccc", 90.0, 90.0, 1, 2);
        let ob = judge_zenith_pass(&mut s_byp, &r_evade, Some(true), "added bypass".into());
        assert_eq!(ob.verdict, "CONTINUE_REGRESSION");

        // 4. Gravity exhaustion stops cleanly
        let mut s_grav = start_zenith_session(
            "grav",
            ".",
            &r_a,
            ZenithPolicy {
                min_gravity: 50.0,
                plateau_limit: 1,
                ..ZenithPolicy::default()
            },
        );
        let og = judge_zenith_pass(&mut s_grav, &r_b, Some(true), "small gain".into());
        assert_eq!(og.verdict, "STOP_GRAVITY_EXHAUSTED");

        // 5. Max passes halts bounded loop
        let mut s_max = start_zenith_session(
            "max",
            ".",
            &r_a,
            ZenithPolicy {
                max_passes: 1,
                ..ZenithPolicy::default()
            },
        );
        let om = judge_zenith_pass(&mut s_max, &r_b, Some(true), "pass 1".into());
        assert_eq!(om.verdict, "HALT_MAX_PASSES");
    }
}
