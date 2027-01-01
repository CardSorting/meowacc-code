// [LAYER: DOMAIN]
//! Pure domain models for Executive Deliberation, Mandates, and PM Operational Plans
//! enforcing non-bypassable CEO→PM interpretation fidelity (`<= 3` structs per file, 0% I/O).

use crate::domain::types::executive_types::{
    DeliberationDecision, DirectiveWeight, ExecutiveCriterion,
};
use serde::{Deserialize, Serialize};

/// Lifecycle state of a PM-submitted Operational Plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OperationalPlanStatus {
    #[default]
    PendingExecutiveReview,
    Approved,
    RevisionRequested,
    Active,
    Stale,
}

impl OperationalPlanStatus {
    pub fn allows_specialist_dispatch(self) -> bool {
        matches!(self, Self::Approved | Self::Active)
    }
}

/// Final executive disposition following mandate-vs.-outcome evaluation (Section 3 Level 4 & Phase G).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExecutiveDisposition {
    #[default]
    Close,
    Remediate,
    AmendDirection,
}

impl ExecutiveDisposition {
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "close" | "closed" | "accept" | "approved" => Some(Self::Close),
            "remediate" | "remediation" | "fix" => Some(Self::Remediate),
            "amend" | "amend_direction" => Some(Self::AmendDirection),
            _ => None,
        }
    }
}

/// Recorded pre-delegation CEO Executive Deliberation answering the 7 questions of Section 2.2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutiveDeliberation {
    pub id: String,
    pub mission_id: String,
    pub author_bot_id: String,
    pub registry_epoch_inspected: u64,
    pub weight: DirectiveWeight,
    #[serde(default)]
    pub weight_reasons: Vec<String>,
    pub intended_outcome: String,
    pub governing_direction_summary: String,
    pub existing_directives_sufficient: bool,
    #[serde(default)]
    pub conflicts_or_gaps: Vec<String>,
    pub new_direction_needed: bool,
    #[serde(default)]
    pub authority_and_constraints: Vec<String>,
    pub delegation_scope: String,
    pub decision: DeliberationDecision,
    #[serde(default)]
    pub cited_directive_ids: Vec<String>,
    pub created_at_ms: u64,
}

/// Formal Executive Mandate issued by the CEO to the PM binding exact directive versions & digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutiveMandate {
    pub id: String,
    pub mission_id: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_version: Option<u32>,
    #[serde(default)]
    pub commission_ids: Vec<String>,
    #[serde(default)]
    pub commission_versions: Vec<(String, u32)>,
    pub weight: DirectiveWeight,
    pub intended_outcome: String,
    pub priority: String,
    #[serde(default)]
    pub constraints: Vec<String>,
    #[serde(default)]
    pub prohibitions: Vec<String>,
    #[serde(default)]
    pub constraint_ids: Vec<String>,
    #[serde(default)]
    pub acceptance_criteria: Vec<ExecutiveCriterion>,
    #[serde(default)]
    pub authority_boundaries: Vec<String>,
    pub requires_pm_plan_approval: bool,
    pub active: bool,
    pub issued_by_bot_id: String,
    pub issued_to_bot_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deliberation_id: Option<String>,
    pub mandate_digest: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

/// PM-authored Operational Plan translating an Executive Mandate into executable workstreams (Section 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationalPlan {
    pub id: String,
    pub mission_id: String,
    pub mandate_id: String,
    pub mandate_digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_version: Option<u32>,
    pub author_bot_id: String,
    pub restated_objective: String,
    #[serde(default)]
    pub preserved_criteria_ids: Vec<String>,
    #[serde(default)]
    pub preserved_constraint_ids: Vec<String>,
    #[serde(default)]
    pub workstreams: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub assumptions: Vec<String>,
    #[serde(default)]
    pub risks: Vec<String>,
    #[serde(default)]
    pub escalations: Vec<String>,
    pub status: OperationalPlanStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_feedback: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_by_bot_id: Option<String>,
    pub content_digest: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}
