// [LAYER: DOMAIN]
//! Canonical Architectural Intelligence Models: workspace/subsystem/class/function baselines,
//! responsibility & ownership maps, kernel bloat & boundary findings, evidence-gated
//! remediation proposals, 12-dimension quantitative complexity economics, and historical diffs.
//! Hard Invariant: 0% I/O.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceLevel {
    Observed,
    Corroborated,
    Inferred,
    Unknown,
    Contradicted,
}

impl EvidenceLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            EvidenceLevel::Observed => "observed",
            EvidenceLevel::Corroborated => "corroborated",
            EvidenceLevel::Inferred => "inferred",
            EvidenceLevel::Unknown => "unknown",
            EvidenceLevel::Contradicted => "contradicted",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceItem {
    pub level: EvidenceLevel,
    pub source_file: String,
    pub line: usize,
    pub claim: String,
    pub provenance: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImprovementClassification {
    Measured,
    StatisticallySupported,
    Estimated,
    Potential,
    Unverified,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComplexityDistribution {
    pub count: usize,
    pub min: usize,
    pub p50: usize,
    pub p90: usize,
    pub p99: usize,
    pub max: usize,
    pub mean: f64,
    pub outlier_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionOutlierRef {
    pub function_id: String,
    pub qualified_name: String,
    pub file: String,
    pub line: usize,
    pub cyclomatic: usize,
    pub cognitive: usize,
    pub nesting_depth: usize,
    pub line_count: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceBaselineMetrics {
    pub total_files: usize,
    pub total_lines: usize,
    pub total_code_lines: usize,
    pub total_subsystems: usize,
    pub total_classes: usize,
    pub total_functions: usize,
    pub total_internal_edges: usize,
    pub total_external_dependencies: usize,
    pub language_distribution: BTreeMap<String, usize>,
    pub framework_distribution: BTreeMap<String, usize>,
    pub zone_distribution: BTreeMap<String, usize>,
    pub critical_execution_paths: Vec<String>,
    pub unresolved_relationships: usize,
    pub generated_or_vendored_files: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsystemProfile {
    pub name: String,
    pub zone: String,
    pub stated_purpose: String,
    pub observed_responsibilities: Vec<String>,
    pub exceeds_intended_boundary: bool,
    pub files: Vec<String>,
    pub class_count: usize,
    pub function_count: usize,
    pub internal_edges: usize,
    pub inbound_edges: usize,
    pub outbound_edges: usize,
    pub external_dependencies: Vec<String>,
    pub cross_subsystem_coupling: BTreeMap<String, usize>,
    pub cycle_count: usize,
    pub shared_state_count: usize,
    pub persistence_and_cache_count: usize,
    pub test_file_count: usize,
    pub test_case_count: usize,
    pub test_coverage_ratio: f64,
    pub is_critical_path: bool,
    pub change_propagation_potential: usize,
    pub function_complexity: ComplexityDistribution,
    pub expensive_functions: Vec<FunctionOutlierRef>,
    pub documentation_and_ownership_gaps: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassProfile {
    pub class_id: String,
    pub name: String,
    pub kind: String,
    pub subsystem: String,
    pub file: String,
    pub start_line: usize,
    pub end_line: usize,
    pub visibility: String,
    pub responsibility_count: usize,
    pub responsibilities: Vec<String>,
    pub orchestrated_subsystems: Vec<String>,
    pub is_legitimate_orchestrator: bool,
    pub is_dumping_ground: bool,
    pub public_method_count: usize,
    pub private_method_count: usize,
    pub constructor_complexity: usize,
    pub mean_method_complexity: f64,
    pub max_method_complexity: usize,
    pub extends: Vec<String>,
    pub implements: Vec<String>,
    pub injected_deps: Vec<String>,
    pub mutable_fields: Vec<String>,
    pub state_signals: Vec<String>,
    pub cache_signals: Vec<String>,
    pub persistence_signals: Vec<String>,
    pub concurrency_signals: Vec<String>,
    pub error_handling_signals: Vec<String>,
    pub resource_signals: Vec<String>,
    pub fan_in: usize,
    pub fan_out: usize,
    pub cohesion_score: f64,
    pub blast_radius: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionProfile {
    pub function_id: String,
    pub name: String,
    pub qualified_name: String,
    pub owner_class: Option<String>,
    pub subsystem: String,
    pub file: String,
    pub start_line: usize,
    pub end_line: usize,
    pub line_count: usize,
    pub visibility: String,
    pub is_async: bool,
    pub param_count: usize,
    pub local_var_count: usize,
    pub cyclomatic_complexity: usize,
    pub cognitive_complexity: usize,
    pub max_nesting_depth: usize,
    pub branch_count: usize,
    pub error_path_count: usize,
    pub return_count: usize,
    pub is_recursive: bool,
    pub direct_callers: Vec<String>,
    pub direct_callees: Vec<String>,
    pub mutable_state_accesses: Vec<String>,
    pub global_state_accesses: Vec<String>,
    pub io_ops: Vec<String>,
    pub persistence_ops: Vec<String>,
    pub concurrency_ops: Vec<String>,
    pub blocking_ops: Vec<String>,
    pub allocation_signals: usize,
    pub resource_ops: Vec<String>,
    pub responsibility_tags: Vec<String>,
    pub test_contracts: Vec<String>,
    pub uncertainty_signals: Vec<String>,
    pub is_complexity_outlier: bool,
    pub outlier_reasons: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnershipStatus {
    Established,
    Fragmented,
    Concentrated,
    Unresolved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponsibilityEntry {
    pub responsibility: String,
    pub status: OwnershipStatus,
    pub owning_subsystems: Vec<String>,
    pub implementing_classes: Vec<String>,
    pub performing_functions: Vec<String>,
    pub state_maintainers: Vec<String>,
    pub external_exposers: Vec<String>,
    pub evidence: EvidenceLevel,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateInventoryEntry {
    pub state_id: String,
    pub name: String,
    pub subsystem: String,
    pub file: String,
    pub line: usize,
    pub owner_type: Option<String>,
    pub kind: String,
    pub is_mutable: bool,
    pub is_unbounded: bool,
    pub has_eviction_or_cleanup: bool,
    pub has_sync_primitive: bool,
    pub detail: String,
    pub runtime_memory_measured: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchFindingCategory {
    ResponsibilityCreep,
    DependencyCreep,
    DuplicateSubsystem,
    ObsoleteCompatibility,
    StateCacheBloat,
    BoundaryViolation,
    DumpingGroundClass,
    FunctionComplexityOutlier,
    UnresolvedArchitecture,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingPriority {
    Critical,
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchFinding {
    pub finding_id: String,
    pub category: ArchFindingCategory,
    pub priority: FindingPriority,
    pub priority_score: f64,
    pub subsystem: String,
    pub file: String,
    pub line: usize,
    pub affected_components: Vec<String>,
    pub responsible_functions: Vec<String>,
    pub dependency_path: Vec<String>,
    pub responsibility_explanation: String,
    pub behavioral_risk: String,
    pub confidence: EvidenceLevel,
    pub evidence: Vec<EvidenceItem>,
    pub recommended_action: String,
    pub validation_requirements: Vec<String>,
    pub remediation_status: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemediationCategory {
    ResponsibilityExtraction,
    DependencyInversion,
    InterfaceReduction,
    DuplicateConsolidation,
    StateOwnershipCorrection,
    CacheLifecycleCorrection,
    CompatibilityLayerRetirement,
    DeadCodeRetirement,
    ModuleBoundaryRestoration,
    CriticalPathDependencyReduction,
    ExcessiveOrchestrationReduction,
    FunctionDecomposition,
    ClassDecomposition,
    UnnecessaryAbstractionRemoval,
    PersistenceBoundaryCorrection,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpactGraph {
    pub target: String,
    pub direct_callers: Vec<String>,
    pub transitive_callers: Vec<String>,
    pub interface_consumers: Vec<String>,
    pub shared_state_touched: Vec<String>,
    pub persistence_paths: Vec<String>,
    pub public_interfaces: Vec<String>,
    pub test_contracts: Vec<String>,
    pub has_uncertainty: bool,
    pub uncertainty_reasons: Vec<String>,
    pub recommended_validation_scope: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemediationProposal {
    pub proposal_id: String,
    pub finding_id: String,
    pub category: RemediationCategory,
    pub title: String,
    pub authorized: bool,
    pub affected_components: Vec<String>,
    pub source_evidence: Vec<EvidenceItem>,
    pub dependency_evidence: Vec<String>,
    pub responsibility_evidence: String,
    pub behavioral_guarantees: Vec<String>,
    pub expected_improvement: String,
    pub improvement_classification: ImprovementClassification,
    pub behavioral_consequences: Vec<String>,
    pub impact: ImpactGraph,
    pub required_validation: Vec<String>,
    pub rollback_strategy: String,
    pub confidence: EvidenceLevel,
    pub unresolved_uncertainties: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuantitativeComplexityEconomics {
    pub structural_size_files: usize,
    pub structural_size_subsystems: usize,
    pub structural_size_classes: usize,
    pub structural_size_functions: usize,
    pub function_cyclomatic_p90: usize,
    pub function_cognitive_p90: usize,
    pub function_outlier_count: usize,
    pub class_mean_cohesion: f64,
    pub class_dumping_ground_count: usize,
    pub dependency_total_edges: usize,
    pub dependency_external_count: usize,
    pub architecture_boundary_violations: usize,
    pub architecture_cycles: usize,
    pub kernel_responsibility_creep_count: usize,
    pub kernel_dependency_surface: usize,
    pub state_total_records: usize,
    pub state_unbounded_caches: usize,
    pub execution_critical_path_files: usize,
    pub maintainability_mean_blast_radius: f64,
    pub qa_test_cases: usize,
    pub qa_subsystem_coverage_ratio: f64,
    pub performance_scan_ms: f64,
    pub confidence_observed_ratio: f64,
    pub confidence_unresolved_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitecturalBaseline {
    pub baseline_id: String,
    pub analysis_version: String,
    pub root_dir: String,
    pub merkle_root: String,
    pub created_epoch_ms: u64,
    pub workspace: WorkspaceBaselineMetrics,
    pub subsystems: Vec<SubsystemProfile>,
    pub classes: Vec<ClassProfile>,
    pub functions: Vec<FunctionProfile>,
    pub responsibilities: Vec<ResponsibilityEntry>,
    pub states: Vec<StateInventoryEntry>,
    pub findings: Vec<ArchFinding>,
    pub proposals: Vec<RemediationProposal>,
    pub economics: QuantitativeComplexityEconomics,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemediationDecision {
    pub proposal_id: String,
    pub status: String,
    pub rationale: String,
    pub merkle_root: String,
    pub decided_epoch_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DimensionDelta {
    pub dimension: String,
    pub before: f64,
    pub after: f64,
    pub delta: f64,
    pub direction: String,
    pub classification: ImprovementClassification,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineDiff {
    pub before_id: String,
    pub after_id: String,
    pub before_merkle: String,
    pub after_merkle: String,
    #[serde(default)]
    pub analysis_version_mismatch: bool,
    pub trend: String,
    pub regression_detected: bool,
    pub regressions: Vec<String>,
    pub improvements: Vec<String>,
    pub dimension_deltas: Vec<DimensionDelta>,
    pub new_findings: Vec<String>,
    pub resolved_findings: Vec<String>,
    pub historical_findings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityExplainAnswer {
    pub query: String,
    pub entity_kind: String,
    pub matched_name: String,
    pub file: String,
    pub why_it_exists: String,
    pub what_it_owns: Vec<String>,
    pub what_depends_on_it: Vec<String>,
    pub what_it_depends_on: Vec<String>,
    pub what_it_costs: Vec<String>,
    pub what_happens_if_changed: ImpactGraph,
    pub evidence_level: EvidenceLevel,
    pub cannot_establish: Vec<String>,
}
