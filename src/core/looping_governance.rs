// [LAYER: CORE]
//! GEN-3 Looping Engineer — Pillar 2: INDEPENDENT GOVERNANCE ENFORCEMENT LAYER.
//!
//! Strictly separated from Evolution (`looping_evolution.rs`) and Convergence
//! (`looping_convergence.rs`) so the engineer can NEVER approve its own work, weaken its own
//! constraints, fabricate evidence, or bypass TITAN-FIREWALL security boundaries (Sections 4–5).

use crate::core::titan_firewall_engine::TitanFirewallEngine;
use crate::domain::types::looping_record_types::{
    EngineeringCycleRecord, WorkstreamBudget, WorkstreamRecord,
};
use crate::domain::types::looping_types::{EvidenceLevel, VerificationReceipt};
use crate::plumbing::looping_convergence_math::{
    is_path_within_scope, is_self_modification_path,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Deterministic decision returned by the Governance layer before promoting any intervention
/// or verification result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GovernanceVerdict {
    pub approved: bool,
    pub requires_rollback: bool,
    pub requires_human_authority: bool,
    pub unsafe_boundary_triggered: bool,
    pub certified_evidence_level: EvidenceLevel,
    pub violations: Vec<String>,
}

/// Independent Governance Enforcement Layer for the Looping Engineer.
pub struct LoopingGovernanceGate {
    firewall: Arc<TitanFirewallEngine>,
}

impl LoopingGovernanceGate {
    pub fn new(firewall: Arc<TitanFirewallEngine>) -> Self {
        Self { firewall }
    }

    /// Enforces baseline, scope, security, complexity, and self-modification rules BEFORE
    /// an improvement cycle is allowed to implement changes (Section 5).
    pub fn evaluate_pre_implementation(
        &self,
        workstream: &WorkstreamRecord,
        cycle: &EngineeringCycleRecord,
        proposed_patch_or_command: Option<&str>,
    ) -> GovernanceVerdict {
        let mut violations = Vec::new();
        let mut requires_human_authority = false;
        let mut unsafe_boundary_triggered = false;

        // 1. Baseline & Recovery enforcement: no substantial modification without recoverable baseline
        // or explicit alternative recovery strategy.
        let has_baseline = cycle
            .baseline_snapshot_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || cycle
                .fallback_recovery_strategy
                .as_deref()
                .is_some_and(|s| s.trim().len() >= 12);
        if !cycle.changed_files.is_empty() && !has_baseline {
            violations.push(
                "LOOPING_BASELINE_REQUIRED: No recoverable baseline snapshot ID or documented fallback recovery strategy before modification."
                    .to_string(),
            );
        }

        // 2. Scope enforcement: may discover outside scope, never silently mutate outside scope.
        for path in &cycle.changed_files {
            if !is_path_within_scope(path, &workstream.allowed_scopes) {
                violations.push(format!(
                    "LOOPING_SCOPE_VIOLATION: Path '{}' is outside authorized workstream scopes {:?}.",
                    path, workstream.allowed_scopes
                ));
                requires_human_authority = true;
            }
            if let Err((_verdict, cat, reason)) = self
                .firewall
                .inspect_fs_target_path(&cycle.implementer_id, "LOOPING_MUTATION", path)
            {
                violations.push(format!(
                    "LOOPING_UNSAFE_PATH: TITAN-FIREWALL blocked '{path}' ({cat:?}): {reason}"
                ));
                unsafe_boundary_triggered = true;
            }
        }

        // 3. TITAN-FIREWALL security boundary enforcement on proposed patch or shell command.
        if let Some(payload) = proposed_patch_or_command {
            if !payload.trim().is_empty() {
                let gov_dec = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_governance_integrity(
                    crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
                    &cycle.implementer_id,
                    payload,
                    false,
                );
                if gov_dec.verdict.is_blocked() {
                    violations.push(format!(
                        "LOOPING_SELF_MOD_CONSTRAINT_WEAKENING_BLOCKED: Proposed change {}.",
                        gov_dec.reason
                    ));
                    unsafe_boundary_triggered = true;
                }
                let sample_path = cycle
                    .changed_files
                    .first()
                    .map(String::as_str)
                    .unwrap_or("looping_patch.rs");
                if let Err((_v, cat, reason)) = self.firewall.inspect_code_mutation(
                    &cycle.implementer_id,
                    "LOOPING_PATCH",
                    sample_path,
                    payload,
                ) {
                    violations.push(format!(
                        "LOOPING_FIREWALL_BLOCKED: TITAN-FIREWALL rejected patch ({cat:?}): {reason}"
                    ));
                    unsafe_boundary_triggered = true;
                }
                if payload.contains("DROP ")
                    || payload.contains("rm -rf")
                    || payload.contains("FLUSHALL")
                    || payload.contains("terraform destroy")
                {
                    if let Err((_v, cat, reason)) = self
                        .firewall
                        .inspect_shell_command(&cycle.implementer_id, payload)
                    {
                        violations.push(format!(
                            "LOOPING_FIREWALL_COMMAND_BLOCKED: TITAN-FIREWALL rejected command ({cat:?}): {reason}"
                        ));
                        unsafe_boundary_triggered = true;
                    }
                }
            }
        }

        // 4. Complexity enforcement: substantial new code or new modules must justify maintenance cost.
        let substantial_growth = cycle.net_lines_added > (workstream.budget.complexity_line_threshold as i64)
            || cycle.new_modules_added > 0;
        if substantial_growth
            && cycle
                .complexity_justification
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .len()
                < 16
        {
            violations.push(format!(
                "LOOPING_COMPLEXITY_UNJUSTIFIED: Net +{} lines / +{} new modules exceeds threshold ({}) without documented maintenance justification.",
                cycle.net_lines_added,
                cycle.new_modules_added,
                workstream.budget.complexity_line_threshold
            ));
        }

        // 5. Self-modification governance: touching looping/firewall/arbiter/governance requires
        // independent review authority (never self-approved).
        let touches_self = cycle.is_self_modification
            || cycle
                .changed_files
                .iter()
                .any(|p| is_self_modification_path(p));
        if touches_self {
            let reviewer = cycle.independent_reviewer_id.as_deref().unwrap_or("").trim();
            if reviewer.is_empty()
                || reviewer.eq_ignore_ascii_case(cycle.implementer_id.trim())
            {
                violations.push(
                    "LOOPING_SELF_MOD_REVIEW_REQUIRED: Modifications to Looping Engineer, Governance, Firewall, or Arbiter require an independent reviewer distinct from the implementer."
                        .to_string(),
                );
                requires_human_authority = true;
            }
        }

        GovernanceVerdict {
            approved: violations.is_empty(),
            requires_rollback: false,
            requires_human_authority,
            unsafe_boundary_triggered,
            certified_evidence_level: EvidenceLevel::E2,
            violations,
        }
    }

    /// Enforces Evidence (`E0`–`E4`), Independent Verification, Regression & Rollback, and
    /// Anti-Circular-Verification rules AFTER verification receipts are collected (Sections 2.4 & 5).
    pub fn evaluate_post_verification(
        &self,
        workstream: &WorkstreamRecord,
        cycle: &EngineeringCycleRecord,
        receipts: &[VerificationReceipt],
    ) -> GovernanceVerdict {
        let mut violations = Vec::new();
        let mut requires_rollback = false;
        let mut requires_human_authority = false;

        // 1. Check for unsubstantiated mathematical guarantee claims via PragmatismGuardEngine.
        let combined_claims = format!(
            "{}\n{}",
            cycle.updated_quality_assessment, cycle.proposed_intervention
        );
        let math_dec = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_governance_integrity(
            crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
            &cycle.implementer_id,
            &combined_claims,
            true,
        );
        let claims_math = math_dec.verdict
            == crate::domain::types::pragmatism_types::PragmatismVerdict::RejectUnsubstantiatedMath;
        let has_formal_proof = receipts
            .iter()
            .any(|r| r.formal_proof_ref.as_deref().is_some_and(|p| !p.trim().is_empty()));
        if claims_math && !has_formal_proof {
            violations.push(
                "FORBIDDEN_UNPROVEN_MATHEMATICAL_CLAIM: Mathematical guarantee claimed without an attached formal proof derivation reference."
                    .to_string(),
            );
        }

        // 2. Regression enforcement: any failed test or detected regression triggers rollback.
        let any_regression = receipts.iter().any(|r| r.regression_detected || !r.passed || r.exit_code != 0);
        if any_regression {
            requires_rollback = true;
            violations.push(
                "LOOPING_REGRESSION_DETECTED: Verification reported test failure or regression; promotion blocked and rollback required."
                    .to_string(),
            );
        }

        // 3. Determine actual certified evidence level from observed receipts (never trust self-claims).
        let has_observed_passing_test = !receipts.is_empty()
            && receipts.iter().all(|r| {
                r.passed
                    && !r.regression_detected
                    && r.exit_code == 0
                    && !r.command_or_suite.trim().is_empty()
                    && !r.observed_output_summary.trim().is_empty()
            });

        let has_independent_verifier = has_observed_passing_test
            && receipts.iter().any(|r| {
                let v = r.verifier_id.trim();
                let imp = r.implementer_id.trim();
                !v.is_empty() && !v.eq_ignore_ascii_case(imp) && !v.eq_ignore_ascii_case(cycle.implementer_id.trim())
            });

        let certified = if any_regression {
            EvidenceLevel::E1
        } else if has_independent_verifier {
            EvidenceLevel::E4
        } else if has_observed_passing_test {
            EvidenceLevel::E3
        } else if !cycle.root_cause_analysis.trim().is_empty() {
            EvidenceLevel::E2
        } else {
            EvidenceLevel::E0
        };

        // 4. Reject false confidence (claiming E3/E4 without observed proof).
        if cycle.claimed_evidence_level >= EvidenceLevel::E3 && certified < EvidenceLevel::E3 {
            violations.push(format!(
                "LOOPING_EVIDENCE_FABRICATION_BLOCKED: Claimed {} but observed receipts only support {}.",
                cycle.claimed_evidence_level.label(),
                certified.label()
            ));
        }
        if cycle.claimed_evidence_level == EvidenceLevel::E4 && certified < EvidenceLevel::E4 {
            violations.push(
                "LOOPING_CIRCULAR_VERIFICATION_BLOCKED: Claimed E4 (Independently Verified) without a verifier distinct from the implementer."
                    .to_string(),
            );
        }

        // 5. High-impact or self-modification cycles require independent verifier when budget mandates it.
        let touches_self = cycle.is_self_modification
            || cycle
                .changed_files
                .iter()
                .any(|p| is_self_modification_path(p));
        if (workstream.budget.require_independent_verifier || touches_self)
            && !cycle.changed_files.is_empty()
            && !has_independent_verifier
        {
            violations.push(
                "LOOPING_INDEPENDENT_VERIFIER_REQUIRED: Implementation agent cannot be sole certifying authority; independent verification receipt required."
                    .to_string(),
            );
            if touches_self {
                requires_human_authority = true;
            }
        }

        GovernanceVerdict {
            approved: violations.is_empty(),
            requires_rollback,
            requires_human_authority,
            unsafe_boundary_triggered: false,
            certified_evidence_level: certified,
            violations,
        }
    }

    /// Prevents Evolution from silently weakening workstream governance budgets or disabling
    /// independent verification thresholds (Section 4).
    pub fn validate_budget_update(
        &self,
        current: &WorkstreamBudget,
        proposed: &WorkstreamBudget,
        actor_id: &str,
        independent_approver_id: Option<&str>,
    ) -> Result<(), String> {
        let weakening = (current.require_independent_verifier && !proposed.require_independent_verifier)
            || proposed.diminishing_return_window < current.diminishing_return_window
            || proposed.max_cycles > current.max_cycles.saturating_mul(2)
            || proposed.complexity_line_threshold > current.complexity_line_threshold.saturating_mul(2);
        if weakening {
            let approver = independent_approver_id.unwrap_or("").trim();
            if approver.is_empty() || approver.eq_ignore_ascii_case(actor_id.trim()) {
                return Err(
                    "LOOPING_GOVERNANCE_WEAKENING_BLOCKED: Weakening budget or verification constraints requires an independent approver distinct from the proposing engineer."
                        .to_string(),
                );
            }
        }
        Ok(())
    }
}
