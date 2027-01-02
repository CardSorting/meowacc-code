// [LAYER: DOMAIN]
//! Scan finding, scan options, and per-pillar score DTOs (0% I/O, 3 structs).

use crate::domain::core_enums::{Confidence, Pillar, ScanProfile, Severity};
use crate::plumbing::code_scanner::FileRole;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub rule_id: String,
    pub pillar: Pillar,
    pub severity: Severity,
    pub confidence: Confidence,
    pub cwe_id: String,
    pub security_severity: String,
    pub architectural_gap: bool,
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub role: FileRole,
    pub title: String,
    pub message: String,
    pub redacted_snippet: String,
    pub remediation: String,
    pub detection_limitation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanOptions {
    pub profile: ScanProfile,
    pub include_tests: bool,
    pub check_architectural_invariants: bool,
    pub exclude_paths: Vec<String>,
    pub disabled_rules: Vec<String>,
    pub only_pillars: Vec<Pillar>,
    pub only_paths: Vec<String>,
    pub max_file_bytes: usize,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            profile: ScanProfile::Full,
            include_tests: false,
            check_architectural_invariants: true,
            exclude_paths: vec![
                "target".to_string(),
                "node_modules".to_string(),
                ".git".to_string(),
                "dist".to_string(),
                "build".to_string(),
                "crates/meow-joy".to_string(),
                "crates/heav3ns-shield".to_string(),
            ],
            disabled_rules: Vec::new(),
            only_pillars: Vec::new(),
            only_paths: Vec::new(),
            max_file_bytes: 2 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PillarScore {
    pub pillar: Pillar,
    pub score: u32,
    pub open_findings: usize,
    pub status: String,
}
