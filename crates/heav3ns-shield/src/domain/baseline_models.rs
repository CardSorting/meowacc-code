// [LAYER: DOMAIN]
//! Scorecard, full scan report, and tamper-evident BLAKE3 baseline DTOs (0% I/O, 3 structs).

use crate::domain::core_enums::ScanProfile;
use crate::domain::scan_models::{Finding, PillarScore};
use crate::plumbing::code_scanner::{FileDefenseSignals, SuppressionRecord};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShieldScorecard {
    pub overall_score: u32,
    pub grade: String,
    pub status: String,
    pub critical_count: usize,
    pub high_count: usize,
    pub medium_count: usize,
    pub low_count: usize,
    pub info_count: usize,
    pub pillars: Vec<PillarScore>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShieldScanReport {
    pub schema_version: String,
    pub engine: String,
    pub engine_version: String,
    pub profile: ScanProfile,
    pub repo_root: String,
    pub anchor_file: String,
    pub content_merkle: String,
    pub files_inspected: usize,
    pub ast_files_parsed: usize,
    pub regex_fallback_files: usize,
    pub files_skipped: usize,
    pub files_inaccessible: usize,
    pub total_lines: usize,
    pub duration_ms: f64,
    pub defense_surface: FileDefenseSignals,
    pub suppressions: Vec<SuppressionRecord>,
    pub scorecard: ShieldScorecard,
    pub findings: Vec<Finding>,
    pub coverage_caveat: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShieldBaseline {
    pub schema_version: String,
    #[serde(default)]
    pub engine_version: String,
    #[serde(default)]
    pub rule_count: usize,
    pub repo_root: String,
    pub content_merkle: String,
    pub overall_score: u32,
    pub finding_ids: Vec<String>,
    pub critical_count: usize,
    pub high_count: usize,
    #[serde(default)]
    pub integrity_hash: String,
}
