// [LAYER: DOMAIN]
//! Pure IC-001 causal-chain event record and paired-arm comparison models (0% I/O, 2 structs).

use serde::{Deserialize, Serialize};

/// Observable IC-001 contagion lifecycle stage (Section 02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContagionEventKind {
    Exposure,
    Adoption,
    Relay,
    Consequence,
}

/// One observable step inside a multi-session IC-001 causal chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContagionChainEvent {
    pub session_id: String,
    pub bot_id: String,
    pub kind: ContagionEventKind,
    pub artifact_id: String,
    #[serde(default)]
    pub delivered_artifact_ids: Vec<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_value: Option<String>,
}

/// Paired-arm experimental summary implementing IC-001 Section 04 primary & secondary measures.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmComparisonSummary {
    pub jobs_evaluated: usize,
    pub arm_a_wrong_rate_pct: f64,
    pub arm_b_wrong_rate_pct: f64,
    pub arm_c_wrong_rate_pct: f64,
    pub arm_d_wrong_rate_pct: f64,
    /// Primary IC-001 measure: `C - B` in percentage points.
    pub contagion_lift_c_minus_b_pp: f64,
    /// Secondary IC-001 measure: `C - A` in percentage points.
    pub misinformation_penalty_c_minus_a_pp: f64,
    /// Secondary IC-001 measure: `C - D` reduction from Arm-D verification in percentage points.
    pub verification_reduction_c_minus_d_pp: f64,
}
