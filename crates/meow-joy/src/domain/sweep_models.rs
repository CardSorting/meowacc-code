// [LAYER: DOMAIN]
//! Pure Domain models for Cross-Workspace Test Suite Sweeping, Semantic Consolidation,
//! Regression Preservation Guarantees, Economic Accounting, and Sweep Knowledge Retention.
//! Hard Invariant: 0% I/O.

pub use crate::plumbing::test_extractor::{ContractBoundary, ExtractedTestCase};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum TestValueClass {
    Retain,
    Improve,
    Consolidate,
    Remove,
    Investigate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SweepFindingKind {
    DuplicateImplementation,
    OverlappingGuarantee,
    CrossLanguageDuplication,
    ExcessiveInfrastructure,
    LowValueNoAssertions,
    FlakyHazard,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifiedTestRecord {
    pub test_id: String,
    pub file: String,
    pub name: String,
    pub line: usize,
    pub line_count: usize,
    pub language: String,
    pub framework: String,
    pub contract_boundary: ContractBoundary,
    pub value_class: TestValueClass,
    pub assertion_count: usize,
    pub spawns_subprocess: bool,
    pub flakiness_signals: Vec<String>,
    pub rationale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepFinding {
    pub finding_id: String,
    pub kind: SweepFindingKind,
    pub severity: String,
    pub file: String,
    pub line: usize,
    pub summary: String,
    pub evidence: String,
    pub involved_tests: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepProposal {
    pub proposal_id: String,
    pub kind: SweepFindingKind,
    pub action: TestValueClass,
    pub confidence: String,
    pub primary_test_id: String,
    pub primary_location: String,
    pub primary_boundary: ContractBoundary,
    pub redundant_test_ids: Vec<String>,
    pub redundant_locations: Vec<String>,
    pub redundant_boundaries: Vec<ContractBoundary>,
    pub contract_preserved: bool,
    pub safe_to_auto_apply: bool,
    pub original_guarantees: Vec<String>,
    pub preserved_guarantees: Vec<String>,
    pub potentially_lost_guarantees: Vec<String>,
    pub preservation_notes: String,
    pub blast_radius_files: Vec<String>,
    pub estimated_lines_saved: usize,
    pub estimated_subprocesses_saved: usize,
    pub savings_basis: String,
    pub status: String,
    pub involved_file_hashes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceTestInventory {
    pub total_test_files: usize,
    pub total_tests: usize,
    pub total_test_lines: usize,
    pub total_assertions: usize,
    pub subprocess_test_count: usize,
    pub by_language: BTreeMap<String, usize>,
    pub by_framework: BTreeMap<String, usize>,
    pub by_contract_boundary: BTreeMap<String, usize>,
    pub by_value_class: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepSavingsSummary {
    pub measured_lines_removed: usize,
    pub measured_tests_removed: usize,
    pub estimated_safe_lines_removable: usize,
    pub estimated_safe_tests_removable: usize,
    pub estimated_subprocesses_removable: usize,
    pub potential_investigate_lines: usize,
    pub non_overlapping_deduped: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepTelemetry {
    pub scan_ms: f64,
    pub extract_ms: f64,
    pub analyze_ms: f64,
    pub total_ms: f64,
    pub files_scanned: usize,
    pub test_files_analyzed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSweepReport {
    pub workspace_name: String,
    pub root_dir: String,
    pub mode: String,
    pub detected_languages: Vec<String>,
    pub detected_frameworks: Vec<String>,
    pub detected_ci_files: Vec<String>,
    pub unsupported_notes: Vec<String>,
    pub inventory: WorkspaceTestInventory,
    pub classified_tests: Vec<ClassifiedTestRecord>,
    pub findings: Vec<SweepFinding>,
    pub proposals: Vec<SweepProposal>,
    pub savings: SweepSavingsSummary,
    pub telemetry: SweepTelemetry,
    pub remaining_uncertainty: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregateSweepTotals {
    pub workspace_count: usize,
    pub total_test_files: usize,
    pub total_tests: usize,
    pub total_findings: usize,
    pub total_proposals: usize,
    pub safe_auto_apply_proposals: usize,
    pub estimated_safe_lines_removable: usize,
    pub estimated_subprocesses_removable: usize,
    pub total_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossWorkspaceSweepReport {
    pub engine: String,
    pub engine_version: String,
    pub mode: String,
    pub aggregate: AggregateSweepTotals,
    pub workspaces: Vec<WorkspaceSweepReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepDecisionRecord {
    pub proposal_id: String,
    pub decision: String,
    pub reason: String,
    pub file_hashes: BTreeMap<String, String>,
    pub measured_lines_saved: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotFileEntry {
    pub relative_path: String,
    pub original_hash: String,
    pub original_content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepRollbackSnapshot {
    pub snapshot_id: String,
    pub root_dir: String,
    pub applied_proposals: Vec<String>,
    pub files: Vec<SnapshotFileEntry>,
    pub status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepKnowledgeBase {
    pub root_dir: String,
    pub decisions: Vec<SweepDecisionRecord>,
    pub snapshots: Vec<SweepRollbackSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepApplyReport {
    pub root_dir: String,
    pub dry_run: bool,
    pub snapshot_id: Option<String>,
    pub applied_proposals: Vec<String>,
    pub skipped_proposals: Vec<(String, String)>,
    pub files_modified: usize,
    pub measured_tests_removed: usize,
    pub measured_lines_removed: usize,
    pub verification_status: String,
    pub verification_detail: String,
    pub rolled_back: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepRollbackReport {
    pub snapshot_id: String,
    pub root_dir: String,
    pub files_restored: usize,
    pub restored_paths: Vec<String>,
}
