// [LAYER: CORE]
//! GEN-3 Looping Engineer — Pillar 3: INDEPENDENT CONVERGENCE GATE.
//!
//! Strictly separated from Evolution (`looping_evolution.rs`) and Governance
//! (`looping_governance.rs`). Evaluates the 8 mandatory completion conditions (Section 6.1),
//! multi-cycle diminishing-return analysis (Section 6.2), hard stopping conditions (Section 6.3),
//! the 6 terminal states (Section 6.4), and documented evidence-backed reopening (Section 6.5).

use crate::domain::types::looping_record_types::WorkstreamRecord;
use crate::domain::types::looping_types::{
    ConvergenceAssessment, EvidenceLevel, FindingDisposition, ReopenTriggerKind, TerminalState,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::looping_convergence_math::evaluate_diminishing_returns;

/// Independent Convergence Gate deciding whether a workstream should continue or stop.
pub struct LoopingConvergenceGate;

impl LoopingConvergenceGate {
    /// Evaluates a workstream against hard stops, all 8 mandatory completion criteria,
    /// and the multi-cycle diminishing-return window.
    pub fn evaluate(workstream: &WorkstreamRecord) -> ConvergenceAssessment {
        let now = now_ms();
        let mut met = Vec::new();
        let mut unmet = Vec::new();

        // Hard Stop Check 1: Unsafe security or integrity boundary threatened.
        if let Some(reason) = workstream.unsafe_boundary_reason.as_deref() {
            if !reason.trim().is_empty() {
                return Self::hard_stop(
                    now,
                    workstream,
                    TerminalState::Unsafe,
                    format!("Hard stop (UNSAFE): {reason}"),
                );
            }
        }
        if !workstream.security_constraints_satisfied {
            return Self::hard_stop(
                now,
                workstream,
                TerminalState::Unsafe,
                "Hard stop (UNSAFE): Security and integrity constraints are not satisfied."
                    .to_string(),
            );
        }

        // Hard Stop Check 2: Decision exceeds delegated authority.
        if let Some(reason) = workstream.requires_authority_reason.as_deref() {
            if !reason.trim().is_empty() {
                return Self::hard_stop(
                    now,
                    workstream,
                    TerminalState::RequiresAuthority,
                    format!("Hard stop (REQUIRES_AUTHORITY): {reason}"),
                );
            }
        }

        // Hard Stop Check 3: Missing external dependency or blocking missing info.
        let blocked_findings = workstream
            .findings
            .iter()
            .filter(|f| f.disposition == FindingDisposition::BlockedPendingInfo)
            .count();
        if let Some(blocker) = workstream.missing_dependency_blocker.as_deref() {
            if !blocker.trim().is_empty() {
                return Self::hard_stop(
                    now,
                    workstream,
                    TerminalState::Blocked,
                    format!("Hard stop (BLOCKED): {blocker}"),
                );
            }
        }

        // Hard Stop Check 4: Authorized resource budget exhausted.
        let elapsed_ms = now.saturating_sub(workstream.created_at_ms);
        let cycles_done = workstream.cycle_history.len() as u32;
        if cycles_done >= workstream.budget.max_cycles
            || workstream.tool_calls_used >= workstream.budget.max_tool_calls
            || elapsed_ms >= workstream.budget.max_wall_time_ms
        {
            return Self::hard_stop(
                now,
                workstream,
                TerminalState::BudgetExhausted,
                format!(
                    "Hard stop (BUDGET_EXHAUSTED): cycles={}/{}, tool_calls={}/{}, elapsed_ms={}/{}.",
                    cycles_done,
                    workstream.budget.max_cycles,
                    workstream.tool_calls_used,
                    workstream.budget.max_tool_calls,
                    elapsed_ms,
                    workstream.budget.max_wall_time_ms
                ),
            );
        }

        // --- Evaluate the 8 Mandatory Completion Conditions (Section 6.1) ---

        // 1. All mandatory requirements satisfied.
        let all_reqs_met = workstream
            .mandatory_requirements
            .iter()
            .all(|req| workstream.satisfied_requirements.iter().any(|s| s == req));
        if all_reqs_met {
            met.push("1. All mandatory requirements satisfied".to_string());
        } else {
            unmet.push("1. Mandatory requirements still unsatisfied".to_string());
        }

        // 2. No unresolved Critical or High-severity defect remains within agreed scope.
        let unresolved_high_or_crit = workstream
            .findings
            .iter()
            .filter(|f| {
                f.severity.blocks_convergence() && !f.disposition.is_resolved_for_convergence()
            })
            .count();
        if unresolved_high_or_crit == 0 {
            met.push("2. Zero unresolved Critical/High defects in scope".to_string());
        } else {
            unmet.push(format!(
                "2. {unresolved_high_or_crit} unresolved Critical/High defect(s) remain"
            ));
        }

        // 3. All required verification has been completed (every non-rolled-back mutating cycle
        // has E3/E4 certified evidence; E4 if independent verifier required).
        let required_level = if workstream.budget.require_independent_verifier {
            EvidenceLevel::E4
        } else {
            EvidenceLevel::E3
        };
        let mutating_cycles: Vec<_> = workstream
            .cycle_history
            .iter()
            .filter(|c| !c.changed_files.is_empty() && !c.rolled_back)
            .collect();
        let all_verified = mutating_cycles
            .iter()
            .all(|c| c.governance_approved && c.certified_evidence_level >= required_level);
        if all_verified {
            met.push(format!(
                "3. Required verification completed (>= {})",
                required_level.label()
            ));
        } else {
            unmet.push(format!(
                "3. Mutating cycle(s) missing certified verification >= {}",
                required_level.label()
            ));
        }

        // 4. Previously established capabilities remain intact (no unrecovered regressions).
        let unrecovered_regression = workstream
            .cycle_history
            .iter()
            .any(|c| !c.regression_passed && !c.rolled_back);
        if !unrecovered_regression {
            met.push("4. Established capabilities intact (0 unrecovered regressions)".to_string());
        } else {
            unmet.push("4. Unrecovered regression present in cycle history".to_string());
        }

        // 5. Security and operational constraints remain satisfied.
        met.push("5. Security and operational constraints satisfied".to_string());

        // 6. Every identified finding has an explicit disposition (no Open findings silently dropped).
        let open_findings = workstream
            .findings
            .iter()
            .filter(|f| f.disposition == FindingDisposition::Open)
            .count();
        if open_findings == 0 && blocked_findings == 0 {
            met.push("6. Every identified finding has an explicit disposition".to_string());
        } else {
            unmet.push(format!(
                "6. {open_findings} open and {blocked_findings} blocked finding(s) lack terminal disposition"
            ));
        }

        // 7. Diminishing-return & remaining justified improvement analysis (Section 6.2).
        let cycle_scores: Vec<f64> = workstream
            .cycle_history
            .iter()
            .map(|c| c.risk_adjusted_net_benefit)
            .collect();
        let dr = evaluate_diminishing_returns(
            &cycle_scores,
            workstream.budget.diminishing_return_window,
            workstream.budget.acceptance_threshold,
        );
        let remaining_justified_finding = workstream.findings.iter().any(|f| {
            f.disposition == FindingDisposition::Open
                && (f.expected_improvement - f.implementation_cost * 0.35 - f.regression_risk * 1.5)
                    > workstream.budget.acceptance_threshold
        });
        let no_justified_remaining =
            !remaining_justified_finding && (dr.diminishing_returns_reached || (open_findings == 0 && !workstream.cycle_history.is_empty()));
        if no_justified_remaining {
            met.push(format!(
                "7. No justified improvement above threshold ({})",
                dr.rationale
            ));
        } else {
            unmet.push(format!(
                "7. Justified improvement surface still active ({})",
                dr.rationale
            ));
        }

        // 8. Residual limitations documented.
        let residual_documented = !workstream.residual_limitations.is_empty()
            || workstream
                .cycle_history
                .iter()
                .any(|c| !c.residual_risks.is_empty());
        if residual_documented {
            met.push("8. Residual limitations explicitly documented".to_string());
        } else {
            unmet.push(
                "8. Residual limitations must be explicitly documented (even if 'None observed under tested scope')"
                    .to_string(),
            );
        }

        // Check blocked state if only blocked findings prevent progress and no open actionable work exists.
        if blocked_findings > 0 && open_findings == 0 {
            return ConvergenceAssessment {
                evaluated_at_ms: now,
                should_stop: true,
                terminal_state: Some(TerminalState::Blocked),
                mandatory_conditions_met: met,
                mandatory_conditions_unmet: unmet,
                window_net_benefits: dr.window_scores,
                mean_net_benefit: dr.mean_net_benefit,
                diminishing_returns_reached: dr.diminishing_returns_reached,
                unresolved_mandatory_count: unresolved_high_or_crit,
                out_of_scope_opportunities_count: Self::count_out_of_scope(workstream),
                residual_limitations: workstream.residual_limitations.clone(),
                rationale: format!(
                    "Stopping (BLOCKED): {blocked_findings} finding(s) blocked pending missing evidence/information; refusing to fabricate confidence."
                ),
            };
        }

        let out_of_scope = Self::count_out_of_scope(workstream);
        if unmet.is_empty() {
            let terminal = if out_of_scope > 0 {
                TerminalState::ScopeComplete
            } else {
                TerminalState::Converged
            };
            let rationale = match terminal {
                TerminalState::ScopeComplete => format!(
                    "All 8 completion conditions satisfied; {out_of_scope} out-of-scope opportunity(ies) recorded for future commission (SCOPE_COMPLETE)."
                ),
                _ => format!(
                    "All 8 completion conditions satisfied; diminishing-return gate confirms defensible ceiling reached (CONVERGED). {}",
                    dr.rationale
                ),
            };
            return ConvergenceAssessment {
                evaluated_at_ms: now,
                should_stop: true,
                terminal_state: Some(terminal),
                mandatory_conditions_met: met,
                mandatory_conditions_unmet: unmet,
                window_net_benefits: dr.window_scores,
                mean_net_benefit: dr.mean_net_benefit,
                diminishing_returns_reached: dr.diminishing_returns_reached,
                unresolved_mandatory_count: 0,
                out_of_scope_opportunities_count: out_of_scope,
                residual_limitations: workstream.residual_limitations.clone(),
                rationale,
            };
        }

        // Diminishing returns stop when mandatory requirements & zero Critical/High defects are met
        // even if minor non-mandatory items exist.
        if dr.diminishing_returns_reached
            && all_reqs_met
            && unresolved_high_or_crit == 0
            && all_verified
            && !unrecovered_regression
            && residual_documented
            && open_findings == 0
        {
            return ConvergenceAssessment {
                evaluated_at_ms: now,
                should_stop: true,
                terminal_state: Some(if out_of_scope > 0 {
                    TerminalState::ScopeComplete
                } else {
                    TerminalState::Converged
                }),
                mandatory_conditions_met: met,
                mandatory_conditions_unmet: unmet,
                window_net_benefits: dr.window_scores,
                mean_net_benefit: dr.mean_net_benefit,
                diminishing_returns_reached: true,
                unresolved_mandatory_count: 0,
                out_of_scope_opportunities_count: out_of_scope,
                residual_limitations: workstream.residual_limitations.clone(),
                rationale: format!("Diminishing-return ceiling reached: {}", dr.rationale),
            };
        }

        ConvergenceAssessment {
            evaluated_at_ms: now,
            should_stop: false,
            terminal_state: None,
            mandatory_conditions_met: met,
            mandatory_conditions_unmet: unmet,
            window_net_benefits: dr.window_scores,
            mean_net_benefit: dr.mean_net_benefit,
            diminishing_returns_reached: dr.diminishing_returns_reached,
            unresolved_mandatory_count: unresolved_high_or_crit,
            out_of_scope_opportunities_count: out_of_scope,
            residual_limitations: workstream.residual_limitations.clone(),
            rationale: "Continuing recursive engineering lifecycle; justified mandatory or verified work remains.".to_string(),
        }
    }

    /// Validates whether a stopped/converged workstream may reopen (Section 6.5).
    /// Rejects speculative reopening lacking a concrete documented trigger and evidence ref.
    pub fn validate_reopen(
        workstream: &WorkstreamRecord,
        trigger: ReopenTriggerKind,
        evidence_ref: &str,
    ) -> Result<String, String> {
        if workstream.terminal_state.is_none() {
            return Err("LOOPING_WORKSTREAM_NOT_STOPPED: Workstream is already active.".to_string());
        }
        let trimmed = evidence_ref.trim();
        if trimmed.len() < 12 {
            return Err(
                "LOOPING_REOPEN_EVIDENCE_REQUIRED: Reopening a converged/stopped workstream requires a concrete documented evidence reference (>= 12 chars); speculative reopening is forbidden."
                    .to_string(),
            );
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("just checking")
            || lower.contains("maybe we can")
            || lower.contains("speculative")
            || lower.contains("feel like")
        {
            return Err(
                "LOOPING_SPECULATIVE_REOPEN_REJECTED: Cannot reopen converged workstream on speculative grounds."
                    .to_string(),
            );
        }
        Ok(format!(
            "Reopened from {:?} via trigger {:?} | evidence: {}",
            workstream.terminal_state, trigger, trimmed
        ))
    }

    fn count_out_of_scope(workstream: &WorkstreamRecord) -> usize {
        workstream
            .findings
            .iter()
            .filter(|f| f.disposition == FindingDisposition::OutOfScopeOpportunity)
            .count()
    }

    fn hard_stop(
        now: u64,
        workstream: &WorkstreamRecord,
        state: TerminalState,
        rationale: String,
    ) -> ConvergenceAssessment {
        let cycle_scores: Vec<f64> = workstream
            .cycle_history
            .iter()
            .map(|c| c.risk_adjusted_net_benefit)
            .collect();
        let dr = evaluate_diminishing_returns(
            &cycle_scores,
            workstream.budget.diminishing_return_window,
            workstream.budget.acceptance_threshold,
        );
        let unresolved_mandatory = workstream
            .findings
            .iter()
            .filter(|f| {
                f.severity.blocks_convergence() && !f.disposition.is_resolved_for_convergence()
            })
            .count();
        ConvergenceAssessment {
            evaluated_at_ms: now,
            should_stop: true,
            terminal_state: Some(state),
            mandatory_conditions_met: Vec::new(),
            mandatory_conditions_unmet: vec![rationale.clone()],
            window_net_benefits: dr.window_scores,
            mean_net_benefit: dr.mean_net_benefit,
            diminishing_returns_reached: dr.diminishing_returns_reached,
            unresolved_mandatory_count: unresolved_mandatory,
            out_of_scope_opportunities_count: Self::count_out_of_scope(workstream),
            residual_limitations: workstream.residual_limitations.clone(),
            rationale,
        }
    }
}
