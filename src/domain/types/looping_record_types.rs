// [LAYER: DOMAIN]
//! Workstream, Budget, and 15-field Traceable Improvement Cycle Records for the GEN-3
//! Looping Engineer (`<= 3` structs, 0% I/O; Section 6 & Section 10).

use crate::domain::types::looping_types::{
    ConvergenceAssessment, EngineeringFinding, EvidenceLevel, LifecycleStage, ReopenTriggerKind,
    TerminalState, VerificationReceipt,
};
use serde::{Deserialize, Serialize};

/// Authorized resource and governance thresholds for a Looping Engineer workstream.
/// Cannot be silently weakened by the Evolution engine (Section 4 & Section 6.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkstreamBudget {
    pub max_cycles: u32,
    pub max_tool_calls: u32,
    pub max_wall_time_ms: u64,
    pub diminishing_return_window: usize,
    pub acceptance_threshold: f64,
    pub complexity_line_threshold: usize,
    pub require_independent_verifier: bool,
}

impl Default for WorkstreamBudget {
    fn default() -> Self {
        Self {
            max_cycles: 8,
            max_tool_calls: 250,
            max_wall_time_ms: 3_600_000,
            diminishing_return_window: 2,
            acceptance_threshold: 0.15,
            complexity_line_threshold: 250,
            require_independent_verifier: true,
        }
    }
}

/// Complete 15-field traceable operational record for a single improvement cycle (Section 10).
/// Append-only: historical cycle records are never overwritten.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineeringCycleRecord {
    pub cycle_number: u32,
    /// 1. Workstream and scope
    pub workstream_id: String,
    pub scope_paths: Vec<String>,
    /// 2. Baseline condition & recoverable snapshot handle
    pub baseline_condition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_snapshot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_recovery_strategy: Option<String>,
    /// 3. Identified limitations (IDs referenced in workstream findings)
    pub identified_finding_ids: Vec<String>,
    /// 4. Evidence classification
    pub claimed_evidence_level: EvidenceLevel,
    pub certified_evidence_level: EvidenceLevel,
    /// 5. Root-cause analysis
    pub root_cause_analysis: String,
    /// 6. Prioritization rationale
    pub prioritization_rationale: String,
    /// 7. Proposed intervention
    pub proposed_intervention: String,
    pub implementer_id: String,
    /// 8. Actual implementation changes
    pub changed_files: Vec<String>,
    pub net_lines_added: i64,
    pub new_modules_added: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complexity_justification: Option<String>,
    /// 9. Verification performed
    pub verification_receipts: Vec<VerificationReceipt>,
    /// 10. Independent review findings
    pub independent_review_notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub independent_reviewer_id: Option<String>,
    /// 11. Regression results
    pub regression_passed: bool,
    pub rolled_back: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback_reason: Option<String>,
    /// 12. Residual risks
    pub residual_risks: Vec<String>,
    /// 13. Updated quality assessment & marginal benefit metrics
    pub expected_improvement: f64,
    pub measured_improvement: f64,
    pub implementation_cost: f64,
    pub regression_probability: f64,
    pub maintenance_burden: f64,
    pub operational_complexity: f64,
    pub remaining_uncertainty: f64,
    pub risk_adjusted_net_benefit: f64,
    pub updated_quality_assessment: String,
    /// 14. Next-cycle decision
    pub next_cycle_decision: String,
    /// 15. Convergence or escalation disposition
    pub disposition_summary: String,
    pub is_self_modification: bool,
    pub governance_approved: bool,
    pub started_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at_ms: Option<u64>,
}

/// Persistent entrusted workstream managed by the GEN-3 Looping Engineer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkstreamRecord {
    pub id: String,
    pub title: String,
    pub objective: String,
    pub allowed_scopes: Vec<String>,
    pub mandatory_requirements: Vec<String>,
    pub satisfied_requirements: Vec<String>,
    pub current_stage: LifecycleStage,
    pub active_cycle_number: u32,
    pub tool_calls_used: u32,
    pub budget: WorkstreamBudget,
    pub baseline_summary: String,
    pub findings: Vec<EngineeringFinding>,
    pub cycle_history: Vec<EngineeringCycleRecord>,
    pub residual_limitations: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_state: Option<TerminalState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_convergence: Option<ConvergenceAssessment>,
    #[serde(default)]
    pub reopen_history: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reopen_trigger: Option<ReopenTriggerKind>,
    #[serde(default)]
    pub security_constraints_satisfied: bool,
    #[serde(default)]
    pub missing_dependency_blocker: Option<String>,
    #[serde(default)]
    pub requires_authority_reason: Option<String>,
    #[serde(default)]
    pub unsafe_boundary_reason: Option<String>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}
