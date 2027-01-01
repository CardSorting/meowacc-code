// [LAYER: DOMAIN]
//! Pure Domain models for TRUST & INTEGRITY — Zenith Assurance Architecture.
//! Encodes epistemic rigor (8 classifications), Verification Levels 0–5, adaptive discipline
//! selection, multi-dimensional threat modeling, systemic root-cause grouping, Evidence-Based
//! Decision Records (EBDR), Completeness Arguments (§37), and persistent engagement ledgers.
//! Hard Invariant: 0% I/O.

use crate::plumbing::security_scanner::{
    DiscoveredAssetKind, FileSurfaceSignals, RawSecuritySignal,
};
use crate::plumbing::trust_manifests::InlineSuppression;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrustMode {
    FullAudit,
    RedTeam,
    Harden,
    DeepReview,
    Verify,
    WorkspaceHygiene,
    SupplyChain,
    Resilience,
    TrustReport,
    ContinuousAssurance,
}

impl TrustMode {
    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "full-audit" | "full" | "audit" => Some(Self::FullAudit),
            "red-team" | "redteam" => Some(Self::RedTeam),
            "harden" | "remediate" => Some(Self::Harden),
            "deep-review" | "deep" => Some(Self::DeepReview),
            "verify" | "verification" => Some(Self::Verify),
            "workspace-hygiene" | "hygiene" => Some(Self::WorkspaceHygiene),
            "supply-chain" | "supply-chain-audit" | "supplychain" => Some(Self::SupplyChain),
            "resilience" | "resilience-review" => Some(Self::Resilience),
            "trust-report" | "report" => Some(Self::TrustReport),
            "continuous-assurance" | "continuous" => Some(Self::ContinuousAssurance),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FullAudit => "full-audit",
            Self::RedTeam => "red-team",
            Self::Harden => "harden",
            Self::DeepReview => "deep-review",
            Self::Verify => "verify",
            Self::WorkspaceHygiene => "workspace-hygiene",
            Self::SupplyChain => "supply-chain",
            Self::Resilience => "resilience",
            Self::TrustReport => "trust-report",
            Self::ContinuousAssurance => "continuous-assurance",
        }
    }
}

/// Part II §4 — The 8-level epistemic classification. Silent promotion is strictly forbidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceClassification {
    Observed,
    Verified,
    Demonstrated,
    Inferred,
    Hypothesis,
    Assumption,
    Unknown,
    Contradicted,
}

/// Part VII §21 — Required Verification Levels (0 through 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationLevel {
    Level0Unverified = 0,
    Level1ImplementationInspected = 1,
    Level2AutomatedValidation = 2,
    Level3BehavioralReproduction = 3,
    Level4IndependentVerification = 4,
    Level5OperationalAssurance = 5,
}

impl VerificationLevel {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Level0Unverified),
            1 => Some(Self::Level1ImplementationInspected),
            2 => Some(Self::Level2AutomatedValidation),
            3 => Some(Self::Level3BehavioralReproduction),
            4 => Some(Self::Level4IndependentVerification),
            5 => Some(Self::Level5OperationalAssurance),
            _ => None,
        }
    }

    pub fn numeric(&self) -> u8 {
        *self as u8
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Level0Unverified => "Level 0 — Unverified",
            Self::Level1ImplementationInspected => "Level 1 — Implementation inspected",
            Self::Level2AutomatedValidation => "Level 2 — Automated validation",
            Self::Level3BehavioralReproduction => "Level 3 — Behavioral reproduction",
            Self::Level4IndependentVerification => "Level 4 — Independent verification",
            Self::Level5OperationalAssurance => "Level 5 — Operational assurance",
        }
    }
}

/// Part IV §13 — Technical & operational impact severity (kept distinct from confidence & priority).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

impl FindingSeverity {
    pub fn from_str_name(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "critical" => Self::Critical,
            "high" => Self::High,
            "medium" => Self::Medium,
            "low" => Self::Low,
            _ => Self::Info,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::Info => "info",
        }
    }
}

/// Part IV §13 — Strength and independence of supporting evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceConfidence {
    High,
    Medium,
    Low,
}

impl EvidenceConfidence {
    pub fn from_str_name(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "high" => Self::High,
            "medium" => Self::Medium,
            _ => Self::Low,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }
}

/// Part IV §13 — Action priority derived from severity, confidence, and exposure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum RemediationPriority {
    P0,
    P1,
    P2,
    P3,
}

impl RemediationPriority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::P0 => "P0",
            Self::P1 => "P1",
            Self::P2 => "P2",
            Self::P3 => "P3",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FindingDisposition {
    Open,
    InInvestigation,
    Remediated,
    Verified,
    AcceptedRisk,
    FalsePositive,
    Contradicted,
}

impl FindingDisposition {
    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "open" => Some(Self::Open),
            "in-investigation" | "investigating" => Some(Self::InInvestigation),
            "remediated" | "fixed" => Some(Self::Remediated),
            "verified" | "closed" => Some(Self::Verified),
            "accepted-risk" | "accept-risk" | "accepted" => Some(Self::AcceptedRisk),
            "false-positive" | "fp" => Some(Self::FalsePositive),
            "contradicted" => Some(Self::Contradicted),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::InInvestigation => "in-investigation",
            Self::Remediated => "remediated",
            Self::Verified => "verified",
            Self::AcceptedRisk => "accepted-risk",
            Self::FalsePositive => "false-positive",
            Self::Contradicted => "contradicted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReportAudience {
    Engineering,
    Executive,
    Public,
}

impl ReportAudience {
    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "engineering" | "eng" | "record" => Some(Self::Engineering),
            "executive" | "exec" => Some(Self::Executive),
            "public" | "stakeholder" | "external" => Some(Self::Public),
            _ => None,
        }
    }
}

/// Configurable CI failure threshold (industry standard: trivy/semgrep `--fail-on`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FailOnSeverity {
    Critical,
    High,
    Medium,
    Low,
    None,
}

impl FailOnSeverity {
    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "critical" => Some(Self::Critical),
            "high" => Some(Self::High),
            "medium" => Some(Self::Medium),
            "low" => Some(Self::Low),
            "none" | "off" => Some(Self::None),
            _ => None,
        }
    }

    pub fn triggers_on(&self, sev: FindingSeverity) -> bool {
        match self {
            Self::Critical => matches!(sev, FindingSeverity::Critical),
            Self::High => matches!(sev, FindingSeverity::Critical | FindingSeverity::High),
            Self::Medium => matches!(
                sev,
                FindingSeverity::Critical | FindingSeverity::High | FindingSeverity::Medium
            ),
            Self::Low => matches!(
                sev,
                FindingSeverity::Critical
                    | FindingSeverity::High
                    | FindingSeverity::Medium
                    | FindingSeverity::Low
            ),
            Self::None => false,
        }
    }
}

/// Typed request for recording independent verification (§20-§22).
#[derive(Debug, Clone)]
pub struct TrustVerifyRequest {
    pub finding_id: String,
    pub level: VerificationLevel,
    pub verifier: String,
    pub implementer: Option<String>,
    pub reproduced_before_fix: bool,
    pub evidence_summary: String,
    pub regression_test_ref: Option<String>,
    pub disposition: FindingDisposition,
}

/// Typed request for recording an Evidence-Based Decision Record (EBDR §7).
#[derive(Debug, Clone)]
pub struct TrustDecisionRequest {
    pub decision_id: String,
    pub finding_id: String,
    pub chosen_action: String,
    pub owner: String,
    pub rationale: String,
    pub rejected_alternatives: Vec<String>,
    pub validation_requirements: String,
    pub review_conditions: String,
}

/// Raw filesystem snapshot returned by `ITrustScanner` (Infrastructure -> Core/Domain).
#[derive(Debug, Clone)]
pub struct TrustWorkspaceSnapshot {
    pub root_dir: String,
    pub merkle_root: String,
    pub scanned_at_ms: u64,
    pub files_inspected: usize,
    pub files_skipped_excluded: usize,
    pub files_skipped_binary: usize,
    pub files_skipped_oversized: usize,
    pub files_skipped_symlinks: usize,
    pub files_inaccessible: usize,
    pub codeowners_source: Option<String>,
    pub asset_entries: Vec<AssetInventoryEntry>,
    pub surface_signals: Vec<(String, FileSurfaceSignals)>,
    pub raw_signals: Vec<RawSecuritySignal>,
    pub inline_suppressions: Vec<InlineSuppression>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetInventoryEntry {
    pub path: String,
    pub kind: DiscoveredAssetKind,
    pub ecosystem: Option<String>,
    pub bytes: u64,
    pub blake3_hash: String,
    pub owner: String,
    pub verification_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemDiscovery {
    pub ecosystems: Vec<String>,
    pub manifests: Vec<String>,
    pub lockfiles: Vec<String>,
    pub ci_workflows: Vec<String>,
    pub container_and_iac: Vec<String>,
    pub agent_configs: Vec<String>,
    pub recovery_artifacts: Vec<String>,
    pub total_assets_inventoried: usize,
    pub test_files_count: usize,
    pub source_files_count: usize,
    pub detected_surfaces: Vec<String>,
    pub rust_forbid_unsafe_present: bool,
}

/// Part III §10 — Explicit Discovery Completeness & Coverage Statement.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageStatement {
    pub assessment_boundary: String,
    pub files_inspected: usize,
    pub files_skipped_excluded: usize,
    pub files_skipped_binary: usize,
    pub files_skipped_oversized: usize,
    #[serde(default)]
    pub files_skipped_symlinks: usize,
    pub files_inaccessible: usize,
    #[serde(default)]
    pub codeowners_source: Option<String>,
    pub inspected_scopes: Vec<String>,
    pub not_inspected: Vec<String>,
    pub inaccessible_boundaries: Vec<String>,
    pub inferred_elements: Vec<String>,
    pub unknowns: Vec<String>,
    pub coverage_caveat: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisciplineSelection {
    pub discipline: String,
    pub selected: bool,
    pub rationale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreatDimensionSummary {
    pub dimension: String,
    pub applicability: String,
    pub relevant_surfaces: Vec<String>,
    pub observed_finding_count: usize,
    pub key_scenarios: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailureModeEntry {
    pub component: String,
    pub failure_mode: String,
    pub trigger: String,
    pub immediate_consequence: String,
    pub detection_opportunity: String,
    pub containment_or_recovery: String,
    pub evidence_classification: EvidenceClassification,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustFinding {
    pub id: String,
    pub rule_id: String,
    pub category: String,
    pub root_cause_class: String,
    pub title: String,
    pub message: String,
    pub component: String,
    pub line: usize,
    pub classification: EvidenceClassification,
    pub severity: FindingSeverity,
    pub confidence: EvidenceConfidence,
    pub remediation_priority: RemediationPriority,
    pub verification_level: VerificationLevel,
    pub disposition: FindingDisposition,
    pub evidence_source: String,
    pub evidence_hash: String,
    pub redacted_snippet: String,
    pub detection_limitation: String,
    pub reproduction_procedure: String,
    pub remediation_hint: String,
    #[serde(default)]
    pub regression_test_ref: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemicRootCauseGroup {
    pub root_cause_class: String,
    pub finding_count: usize,
    pub affected_components: Vec<String>,
    pub highest_severity: FindingSeverity,
    pub systemic_remediation_strategy: String,
    pub finding_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssuranceArgument {
    pub claim: String,
    pub supporting_evidence: Vec<String>,
    pub reasoning: String,
    pub assumptions: Vec<String>,
    pub scope: String,
    pub counterarguments: Vec<String>,
    pub known_limitations: Vec<String>,
    pub verification_level: VerificationLevel,
}

/// Part II §7 — Evidence-Based Decision Record (EBDR).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceDecisionRecord {
    pub decision_id: String,
    pub finding_id: String,
    pub merkle_root: String,
    pub recorded_at_ms: u64,
    pub chosen_action: String,
    pub owner: String,
    pub rationale: String,
    pub rejected_alternatives: Vec<String>,
    pub validation_requirements: String,
    pub review_conditions: String,
}

/// Part VII §20–§22 — Independent Verification Record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationRecord {
    pub finding_id: String,
    pub merkle_root: String,
    pub recorded_at_ms: u64,
    pub verifier: String,
    pub implementer: Option<String>,
    pub independent_separation_satisfied: bool,
    pub verification_level: VerificationLevel,
    pub reproduced_before_fix: bool,
    pub evidence_summary: String,
    pub regression_test_ref: Option<String>,
    pub disposition: FindingDisposition,
    pub assurance_argument: AssuranceArgument,
}

/// Part XII §36 — Security & Engineering Scorecard Indicator with explicit limitations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScorecardIndicator {
    pub name: String,
    pub value: String,
    pub meaning: String,
    pub calculation: String,
    pub data_source: String,
    pub scope: String,
    pub known_limitations: String,
}

/// Part XII §37 — Structured 14-question Completeness Argument.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletenessArgument {
    pub qualified: bool,
    pub qualification_reason: String,
    pub authorized_boundary: String,
    pub discovered_assets_summary: String,
    pub unaccounted_or_inaccessible_assets: Vec<String>,
    pub threat_scenarios_evaluated: Vec<String>,
    pub disciplines_used: Vec<String>,
    pub disciplines_excluded: Vec<String>,
    pub reproduced_finding_ids: Vec<String>,
    pub remediated_finding_ids: Vec<String>,
    pub independently_verified_finding_ids: Vec<String>,
    pub unavailable_or_unrun_checks: Vec<String>,
    pub remaining_assumptions: Vec<String>,
    pub residual_risk_ids: Vec<String>,
    pub risk_owners: Vec<String>,
    pub reassessment_triggers: Vec<String>,
}

/// Append-only tamper-evident audit event chained into `TrustLedger`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerAuditEvent {
    pub sequence: u64,
    pub timestamp_ms: u64,
    pub event_type: String,
    pub merkle_root: String,
    pub summary: String,
    pub prev_chain_hash: String,
    pub chain_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerIntegrityReport {
    pub verified: bool,
    pub revision: u64,
    pub expected_chain_hash: String,
    pub stored_chain_hash: String,
    pub audit_events_count: usize,
    pub detail: String,
}

/// Part XIV §42 — Detected boundary/dependency drift triggering targeted reassessment.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReassessmentTrigger {
    pub asset_path: String,
    pub trigger_kind: String,
    pub detail: String,
}

/// Comparison between current workspace scan and persisted external `TrustLedger`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustDiffReport {
    pub root_dir: String,
    pub baseline_merkle_root: String,
    pub current_merkle_root: String,
    pub ledger_integrity: LedgerIntegrityReport,
    pub new_findings: Vec<TrustFinding>,
    pub resolved_finding_ids: Vec<String>,
    pub regressed_findings: Vec<TrustFinding>,
    pub persistent_open_count: usize,
    pub reassessment_triggers: Vec<ReassessmentTrigger>,
    pub has_regressions_or_new: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZenithReviewCheck {
    pub id: String,
    pub criterion: String,
    pub status: String, // "PASS" | "WARN" | "BLOCK"
    pub detail: String,
}

/// Part XIV §43 — Automated final adversarial self-challenge before engagement closure.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZenithReviewReport {
    pub root_dir: String,
    pub merkle_root: String,
    pub verdict: String, // "READY_QUALIFIED" | "ACTION_REQUIRED" | "BLOCKED"
    pub achieved_assurance_ceiling: VerificationLevel,
    pub ledger_integrity: Option<LedgerIntegrityReport>,
    pub checks: Vec<ZenithReviewCheck>,
    pub blocking_reasons: Vec<String>,
    pub reassessment_triggers: Vec<ReassessmentTrigger>,
}

/// Persistent external engagement ledger (`~/.local/state/meow-joy/trust/repo-<hash>/ledger.json`).
/// Enforces No Duplicate Work, tamper-evident history preservation, and Separation of Duties.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustLedger {
    pub schema_version: String,
    pub root_dir: String,
    pub last_merkle_root: String,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub ledger_chain_hash: String,
    #[serde(default)]
    pub tracked_critical_assets: BTreeMap<String, String>,
    pub engagement_ids: Vec<String>,
    pub findings: Vec<TrustFinding>,
    pub decisions: Vec<EvidenceDecisionRecord>,
    pub verifications: Vec<VerificationRecord>,
    #[serde(default)]
    pub audit_log: Vec<LedgerAuditEvent>,
}

/// Complete output of `meow-joy trust scan`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustScanReport {
    pub schema_version: String,
    pub engine: String,
    pub engine_version: String,
    pub engagement_id: String,
    pub mode: TrustMode,
    pub root_dir: String,
    pub merkle_root: String,
    pub scanned_at_ms: u64,
    pub assurance_status: String,
    pub achieved_assurance_ceiling: VerificationLevel,
    pub stop_conditions_triggered: Vec<String>,
    pub discovery: SystemDiscovery,
    pub coverage: CoverageStatement,
    pub disciplines: Vec<DisciplineSelection>,
    pub threat_model: Vec<ThreatDimensionSummary>,
    pub failure_modes: Vec<FailureModeEntry>,
    pub findings: Vec<TrustFinding>,
    #[serde(default)]
    pub suppressions: Vec<InlineSuppression>,
    pub root_cause_groups: Vec<SystemicRootCauseGroup>,
    pub scorecard: Vec<ScorecardIndicator>,
    pub completeness: CompletenessArgument,
    #[serde(default)]
    pub ledger_integrity: Option<LedgerIntegrityReport>,
    pub ledger_saved: bool,
    pub duration_ms: f64,
}

/// Result of deploying bundled MEOW-JOY skills / engagement scaffolds into any target repository.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDeployReport {
    pub target_dir: String,
    pub deployed_skills: Vec<String>,
    pub written_files: Vec<String>,
    pub skipped_existing_files: Vec<String>,
    pub scaffold_created: bool,
}
