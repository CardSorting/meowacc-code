// [LAYER: DOMAIN]
//! Pure domain models for CEO Executive Assessments & per-criterion evidence evaluation
//! (Section 3 Level 4 & Section 5 Phase G–H, `<= 3` structs per file, 0% I/O).

use crate::domain::types::executive_mandate_types::ExecutiveDisposition;
use serde::{Deserialize, Serialize};

/// Per-criterion evaluation recorded during CEO Executive Reassessment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CriterionEvaluation {
    pub criterion_id: String,
    pub met: bool,
    pub evidence_ref: String,
    #[serde(default)]
    pub verification_note: String,
}

/// Executive Assessment: CEO's formal evaluation of delivered work against the original mandate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutiveAssessment {
    pub id: String,
    pub mission_id: String,
    pub mandate_id: String,
    pub mandate_digest: String,
    pub assessor_bot_id: String,
    #[serde(default)]
    pub criterion_evaluations: Vec<CriterionEvaluation>,
    pub disposition: ExecutiveDisposition,
    #[serde(default)]
    pub unresolved_risks: Vec<String>,
    #[serde(default)]
    pub deviations: Vec<String>,
    #[serde(default)]
    pub continuity_notes: String,
    #[serde(default)]
    pub resulting_amendment_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub founder_waiver_note: Option<String>,
    pub summary: String,
    pub content_digest: String,
    pub created_at_ms: u64,
}

/// Compact traceable directive lineage attached to task orders and Project Ledger entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExecutiveLineageRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mandate_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mandate_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executive_order_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executive_order_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commission_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operational_plan_id: Option<String>,
}
