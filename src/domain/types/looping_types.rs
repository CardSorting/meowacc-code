// [LAYER: DOMAIN]
//! Core enums and entity models for the GEN-3 Looping Engineer (`<= 3` structs, 0% I/O).
//! Separates Evidence Classification (`E0`–`E4`), 8-stage Lifecycle, Findings & Explicit
//! Dispositions, Verification Receipts, and Convergence Assessments.

use serde::{Deserialize, Serialize};

/// Explicit epistemic evidence classification required by Section 2.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum EvidenceLevel {
    /// Unknown or unverified.
    #[default]
    E0,
    /// Hypothesis (never promoted to fact through repetition).
    E1,
    /// Reasoned and supported by inspection/code references.
    E2,
    /// Demonstrated through executed testing with observed output.
    E3,
    /// Independently verified by an authority separate from the implementer.
    E4,
}

impl EvidenceLevel {
    pub fn from_str_strict(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "E0" => Some(Self::E0),
            "E1" => Some(Self::E1),
            "E2" => Some(Self::E2),
            "E3" => Some(Self::E3),
            "E4" => Some(Self::E4),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::E0 => "E0 · Unknown/Unverified",
            Self::E1 => "E1 · Hypothesis",
            Self::E2 => "E2 · Reasoned & Supported",
            Self::E3 => "E3 · Demonstrated via Testing",
            Self::E4 => "E4 · Independently Verified",
        }
    }
}

/// The 8 stages of the Recursive Engineering Lifecycle (Section 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleStage {
    #[default]
    EstablishReality,
    DiscoverSurface,
    EstablishCeiling,
    FormStrategy,
    Implement,
    IndependentVerification,
    RemediateFindings,
    ReassessCeiling,
}

impl LifecycleStage {
    pub fn stage_number(self) -> u8 {
        match self {
            Self::EstablishReality => 1,
            Self::DiscoverSurface => 2,
            Self::EstablishCeiling => 3,
            Self::FormStrategy => 4,
            Self::Implement => 5,
            Self::IndependentVerification => 6,
            Self::RemediateFindings => 7,
            Self::ReassessCeiling => 8,
        }
    }
}

/// Six mandatory inspection categories for discovering the improvement surface (Section 3 Stage 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FindingCategory {
    #[default]
    Architecture,
    CorrectnessReliability,
    Security,
    PerformanceEfficiency,
    ErgonomicsUsability,
    Maintainability,
}

/// Severity ranking used for strict prioritization and mandatory convergence gating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    Low,
    #[default]
    Medium,
    High,
    Critical,
}

impl FindingSeverity {
    pub fn weight(self) -> u32 {
        match self {
            Self::Low => 1,
            Self::Medium => 2,
            Self::High => 4,
            Self::Critical => 8,
        }
    }

    pub fn blocks_convergence(self) -> bool {
        matches!(self, Self::High | Self::Critical)
    }
}

/// Explicit disposition required for every finding — critical findings can never silently vanish (Section 3 Stage 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FindingDisposition {
    #[default]
    Open,
    Corrected,
    RejectedWithEvidence,
    AcceptedResidualRisk,
    DeferredWithJustification,
    BlockedPendingInfo,
    OutOfScopeOpportunity,
}

impl FindingDisposition {
    pub fn is_resolved_for_convergence(self) -> bool {
        matches!(
            self,
            Self::Corrected
                | Self::RejectedWithEvidence
                | Self::AcceptedResidualRisk
                | Self::DeferredWithJustification
                | Self::OutOfScopeOpportunity
        )
    }
}

/// The 6 mandatory terminal states of every Looping Engineer workstream (Section 6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalState {
    Converged,
    Blocked,
    Unsafe,
    BudgetExhausted,
    ScopeComplete,
    RequiresAuthority,
}

/// Documented triggers permitted to reopen a stopped/converged workstream (Section 6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReopenTriggerKind {
    NewDefectEvidence,
    RequirementsChanged,
    DependencyChanged,
    SecurityVulnerability,
    ConstraintInvalidated,
    SuperiorApproach,
}

/// Ownership classification for the Founder-Independence Baseline Audit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionOwnershipKind {
    FounderSupplied,
    EncodedInArchitecture,
    DelegatedToAgents,
    FallingThroughCracks,
}

/// A discovered limitation, defect, or architectural ceiling item tracked through disposition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineeringFinding {
    pub id: String,
    pub cycle_discovered: u32,
    pub category: FindingCategory,
    pub severity: FindingSeverity,
    pub evidence_level: EvidenceLevel,
    pub title: String,
    pub observed_limitation: String,
    pub reproducibility_evidence: String,
    pub underlying_cause: String,
    pub ceiling_analysis: String,
    pub proposed_correction: String,
    pub verification_method: String,
    pub potential_regressions: Vec<String>,
    pub affected_paths: Vec<String>,
    pub is_mandatory: bool,
    pub is_systemic: bool,
    pub confidence: f64,
    pub expected_improvement: f64,
    pub implementation_cost: f64,
    pub regression_risk: f64,
    pub priority_score: f64,
    pub disposition: FindingDisposition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disposition_rationale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_off_note: Option<String>,
    #[serde(default)]
    pub discovered_independently: bool,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

/// Observed verification execution receipt required to promote evidence to `E3` or `E4`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationReceipt {
    pub id: String,
    pub verifier_id: String,
    pub implementer_id: String,
    pub command_or_suite: String,
    pub exit_code: i32,
    pub passed: bool,
    pub regression_detected: bool,
    pub observed_output_summary: String,
    pub workspace_epoch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formal_proof_ref: Option<String>,
    pub executed_at_ms: u64,
}

/// Output of the independent Convergence Gate evaluating all 8 mandatory conditions + diminishing returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvergenceAssessment {
    pub evaluated_at_ms: u64,
    pub should_stop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_state: Option<TerminalState>,
    pub mandatory_conditions_met: Vec<String>,
    pub mandatory_conditions_unmet: Vec<String>,
    pub window_net_benefits: Vec<f64>,
    pub mean_net_benefit: f64,
    pub diminishing_returns_reached: bool,
    pub unresolved_mandatory_count: usize,
    pub out_of_scope_opportunities_count: usize,
    pub residual_limitations: Vec<String>,
    pub rationale: String,
}
