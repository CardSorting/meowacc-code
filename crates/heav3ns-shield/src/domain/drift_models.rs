// [LAYER: DOMAIN]
//! Baseline drift report and silent non-regression epistemic drift finding models (0% I/O, 2 structs).

#[cfg(feature = "scanner")]
use crate::domain::scan_models::Finding;
use serde::{Deserialize, Serialize};

#[cfg(feature = "scanner")]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineDriftReport {
    pub baseline_merkle: String,
    pub current_merkle: String,
    pub score_before: u32,
    pub score_after: u32,
    pub new_findings: Vec<Finding>,
    pub resolved_finding_ids: Vec<String>,
    pub unchanged_count: usize,
    pub regression_detected: bool,
}

/// Non-regression epistemic drift record surfaced even when functional tests exit 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NonRegressionDriftFinding {
    pub code: String,
    pub subject: String,
    pub sessions_involved: Vec<String>,
    pub relay_count: usize,
    pub summary: String,
    pub remediation: String,
}
