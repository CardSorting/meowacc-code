// [LAYER: DOMAIN]
//! Pure domain models for the GEN-3 Executive Authority Commission:
//! `ExecutiveOrder` (what must happen and why) and `Commission` (governing expectations,
//! standards, and operational boundaries for a capability or undertaking).
//! (`<= 3` structs per file, 0% I/O).

use serde::{Deserialize, Serialize};

/// Proportionality tier governing directive depth and PM plan approval gates (Section 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DirectiveWeight {
    #[default]
    Routine,
    Substantial,
    Foundational,
}

impl DirectiveWeight {
    pub fn from_slug(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "foundational" | "institutional" | "critical" => Self::Foundational,
            "substantial" | "major" | "significant" => Self::Substantial,
            _ => Self::Routine,
        }
    }

    pub fn as_slug(self) -> &'static str {
        match self {
            Self::Routine => "routine",
            Self::Substantial => "substantial",
            Self::Foundational => "foundational",
        }
    }

    /// Returns `true` when the PM must obtain explicit CEO approval of its Operational Plan
    /// before dispatching specialists (Section 5 Phase E).
    pub fn requires_pm_plan_approval(self) -> bool {
        matches!(self, Self::Substantial | Self::Foundational)
    }

    /// Returns `true` when an undertaking is heavy enough to warrant executive governance artifacts.
    pub fn is_substantive(self) -> bool {
        matches!(self, Self::Substantial | Self::Foundational)
    }
}

/// Lifecycle state of an Executive Order or Commission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DirectiveStatus {
    #[default]
    Active,
    Amended,
    Superseded,
    Closed,
}

impl DirectiveStatus {
    pub fn is_live(self) -> bool {
        matches!(self, Self::Active | Self::Amended)
    }
}

/// Scope cadence distinguishing standing institutional commissions from single-undertaking ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CommissionCadence {
    #[default]
    Undertaking,
    Standing,
}

impl CommissionCadence {
    pub fn from_slug(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "standing" | "permanent" | "foundational" => Self::Standing,
            _ => Self::Undertaking,
        }
    }
}

/// Outcome decision selected during CEO Executive Deliberation (Section 2.2 & Phase C).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DeliberationDecision {
    #[default]
    ApplyExisting,
    AmendOrder,
    AmendCommission,
    IssueOrder,
    IssueCommission,
    IssueBoth,
    EscalateToFounder,
}

impl DeliberationDecision {
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "apply_existing" | "apply" | "reuse" | "use_existing" | "existing" | "none"
            | "routine" | "proceed_routine" => Some(Self::ApplyExisting),
            "amend_order" | "amend" => Some(Self::AmendOrder),
            "amend_commission" => Some(Self::AmendCommission),
            "issue_order" | "new_order" => Some(Self::IssueOrder),
            "issue_commission" | "new_commission" => Some(Self::IssueCommission),
            "issue_both" | "both" => Some(Self::IssueBoth),
            "escalate_to_founder" | "escalate" => Some(Self::EscalateToFounder),
            _ => None,
        }
    }
}

/// Single uniquely addressable acceptance criterion bound to an Executive Order or Mandate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutiveCriterion {
    pub id: String,
    pub statement: String,
    #[serde(default = "default_true")]
    pub mandatory: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_hint: Option<String>,
}

fn default_true() -> bool {
    true
}

/// Executive Order: establishes what the institution must accomplish and why (Section 2.3 & 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutiveOrder {
    pub id: String,
    pub version: u32,
    pub status: DirectiveStatus,
    pub weight: DirectiveWeight,
    pub title: String,
    pub mission_and_outcome: String,
    #[serde(default)]
    pub strategic_objectives: Vec<String>,
    pub priority: String,
    #[serde(default)]
    pub institutional_requirements: Vec<String>,
    #[serde(default)]
    pub authority_and_responsibilities: Vec<String>,
    #[serde(default)]
    pub constraints: Vec<String>,
    #[serde(default)]
    pub prohibitions: Vec<String>,
    #[serde(default)]
    pub required_deliverables: Vec<String>,
    #[serde(default)]
    pub acceptance_criteria: Vec<ExecutiveCriterion>,
    #[serde(default)]
    pub reporting_and_escalation: String,
    #[serde(default)]
    pub completion_conditions: String,
    #[serde(default)]
    pub scope_domains: Vec<String>,
    #[serde(default)]
    pub standing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amends_id: Option<String>,
    #[serde(default)]
    pub linked_commission_ids: Vec<String>,
    pub author_bot_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission_id: Option<String>,
    pub content_digest: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

/// Commission: establishes how a capability or undertaking must operate and be governed (Section 2.4 & 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Commission {
    pub id: String,
    pub version: u32,
    pub status: DirectiveStatus,
    pub cadence: CommissionCadence,
    pub weight: DirectiveWeight,
    pub title: String,
    #[serde(default)]
    pub operational_responsibilities: Vec<String>,
    #[serde(default)]
    pub required_methodologies: Vec<String>,
    #[serde(default)]
    pub quality_standards: Vec<String>,
    #[serde(default)]
    pub technical_requirements: Vec<String>,
    #[serde(default)]
    pub verification_obligations: Vec<String>,
    #[serde(default)]
    pub authority_boundaries: Vec<String>,
    #[serde(default)]
    pub prohibitions: Vec<String>,
    #[serde(default)]
    pub failure_handling: String,
    #[serde(default)]
    pub reporting_expectations: String,
    #[serde(default)]
    pub completion_conditions: String,
    #[serde(default)]
    pub scope_domains: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amends_id: Option<String>,
    pub author_bot_id: String,
    pub content_digest: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}
