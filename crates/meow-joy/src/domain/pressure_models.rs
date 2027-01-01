// [LAYER: DOMAIN]
//! Pure Domain models for PRESSURE-COOKER (HEAV3NS Transferable Adversarial Engineering Skill).
//! Encodes the 9 immutable principles, E0-E4 evidence discipline, 9-stage Pressure Engine,
//! 6 adversarial assault categories, 9-perspective Downward Pressure Tribunal, mandatory
//! finding dispositions, Principle 7 complexity justification, Stage 6 independent
//! post-remediation assault, Stage 7 recursive reviewer scrutiny, Stage 8 ceiling determination,
//! 7 termination conditions, and tamper-evident BLAKE3 session ledger.
//! Hard Invariant: 0% I/O.

use crate::domain::trust_models::FindingSeverity;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PRESSURE_SCHEMA_VERSION: &str = "pressure-cooker/heav3ns-v1";
pub const DEFAULT_PRESSURE_INVOCATION: &str = "MAJO: DOWNWARD PRESSURE";
pub const MAX_EVIDENCE_ENTRIES: usize = 512;

/// Section IV — Four operational pressure severity levels (default Level 4 for `MAJO: DOWNWARD PRESSURE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PressureLevel {
    Level1Inspection = 1,
    Level2Adversarial = 2,
    Level3MaximumPressure = 3,
    Level4DownwardAuraCollapse = 4,
}

impl PressureLevel {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Level1Inspection),
            2 => Some(Self::Level2Adversarial),
            3 => Some(Self::Level3MaximumPressure),
            4 => Some(Self::Level4DownwardAuraCollapse),
            _ => None,
        }
    }

    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "1" | "level-1" | "level1" | "inspection" => Some(Self::Level1Inspection),
            "2" | "level-2" | "level2" | "adversarial" => Some(Self::Level2Adversarial),
            "3" | "level-3" | "level3" | "maximum-pressure" | "max" => {
                Some(Self::Level3MaximumPressure)
            }
            "4" | "level-4" | "level4" | "downward-aura-collapse" | "collapse" | "majo" => {
                Some(Self::Level4DownwardAuraCollapse)
            }
            _ => None,
        }
    }

    pub fn numeric(&self) -> u8 {
        *self as u8
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Level1Inspection => "Level 1 — Inspection",
            Self::Level2Adversarial => "Level 2 — Adversarial",
            Self::Level3MaximumPressure => "Level 3 — Maximum Pressure",
            Self::Level4DownwardAuraCollapse => "Level 4 — Downward Aura Collapse",
        }
    }
}

/// Principle 2 — Evidence before confidence (`E0`..`E4`). Silent promotion is strictly forbidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EvidenceLevel {
    E0 = 0,
    E1 = 1,
    E2 = 2,
    E3 = 3,
    E4 = 4,
}

impl EvidenceLevel {
    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "E0" | "0" | "UNKNOWN" => Some(Self::E0),
            "E1" | "1" | "HYPOTHESIS" => Some(Self::E1),
            "E2" | "2" | "REASONED" => Some(Self::E2),
            "E3" | "3" | "DEMONSTRATED" | "OBSERVED" => Some(Self::E3),
            "E4" | "4" | "INDEPENDENTLY_VERIFIED" | "VERIFIED" => Some(Self::E4),
            _ => None,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::E0 => "E0",
            Self::E1 => "E1",
            Self::E2 => "E2",
            Self::E3 => "E3",
            Self::E4 => "E4",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::E0 => "E0 — Unknown (no supporting evidence)",
            Self::E1 => "E1 — Hypothesis (plausible, not established)",
            Self::E2 => "E2 — Reasoned (logically supported analysis)",
            Self::E3 => "E3 — Demonstrated (observed through execution or direct inspection)",
            Self::E4 => "E4 — Independently verified (reproduced/confirmed via independent path)",
        }
    }
}

/// Section III — The 9 ordered stages of the Pressure Engine (Stages 0–8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PressureStage {
    Stage0Reality = 0,
    Stage1Architecture = 1,
    Stage2AdversarialAssault = 2,
    Stage3VerificationAssault = 3,
    Stage4Tribunal = 4,
    Stage5RemediationMandate = 5,
    Stage6PostRemediationAssault = 6,
    Stage7RecursivePressure = 7,
    Stage8CeilingDetermination = 8,
}

impl PressureStage {
    pub fn numeric(&self) -> u8 {
        *self as u8
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Stage0Reality => "Stage 0 — Establish reality",
            Self::Stage1Architecture => "Stage 1 — Architectural dissection",
            Self::Stage2AdversarialAssault => "Stage 2 — Adversarial assault",
            Self::Stage3VerificationAssault => "Stage 3 — Verification assault",
            Self::Stage4Tribunal => "Stage 4 — Downward pressure tribunal",
            Self::Stage5RemediationMandate => "Stage 5 — Remediation mandate",
            Self::Stage6PostRemediationAssault => "Stage 6 — Post-remediation assault",
            Self::Stage7RecursivePressure => "Stage 7 — Recursive pressure",
            Self::Stage8CeilingDetermination => "Stage 8 — Ceiling determination",
        }
    }
}

/// Stage 2 — The 6 hostile adversarial assault categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdversarialCategory {
    Correctness,
    Reliability,
    Security,
    DistributedExecution,
    AgentIntegrity,
    OperationalIntegrity,
}

impl AdversarialCategory {
    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "correctness" => Some(Self::Correctness),
            "reliability" => Some(Self::Reliability),
            "security" => Some(Self::Security),
            "distributed-execution" | "distributed" => Some(Self::DistributedExecution),
            "agent-integrity" | "agent" => Some(Self::AgentIntegrity),
            "operational-integrity" | "operational" | "ops" => Some(Self::OperationalIntegrity),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Correctness => "correctness",
            Self::Reliability => "reliability",
            Self::Security => "security",
            Self::DistributedExecution => "distributed_execution",
            Self::AgentIntegrity => "agent_integrity",
            Self::OperationalIntegrity => "operational_integrity",
        }
    }
}

/// Stage 4 — The 9 adversarial perspectives of the Downward Pressure Tribunal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TribunalRole {
    PrincipalSystemsArchitect,
    SecurityExecutioner,
    DistributedSystemsSaboteur,
    ReliabilityEngineer,
    PerformanceExecutioner,
    HostileEnterpriseEvaluator,
    EvidenceAuditor,
    HostilePrincipalInvestigator,
    MetaReviewer,
}

impl TribunalRole {
    pub fn all() -> &'static [Self] {
        &[
            Self::PrincipalSystemsArchitect,
            Self::SecurityExecutioner,
            Self::DistributedSystemsSaboteur,
            Self::ReliabilityEngineer,
            Self::PerformanceExecutioner,
            Self::HostileEnterpriseEvaluator,
            Self::EvidenceAuditor,
            Self::HostilePrincipalInvestigator,
            Self::MetaReviewer,
        ]
    }

    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "principal-systems-architect" | "architect" | "systems-architect" => {
                Some(Self::PrincipalSystemsArchitect)
            }
            "security-executioner" | "security" => Some(Self::SecurityExecutioner),
            "distributed-systems-saboteur" | "distributed" | "saboteur" => {
                Some(Self::DistributedSystemsSaboteur)
            }
            "reliability-engineer" | "reliability" | "sre" => Some(Self::ReliabilityEngineer),
            "performance-executioner" | "performance" | "perf" => {
                Some(Self::PerformanceExecutioner)
            }
            "hostile-enterprise-evaluator" | "enterprise" => Some(Self::HostileEnterpriseEvaluator),
            "evidence-auditor" | "evidence" | "auditor" => Some(Self::EvidenceAuditor),
            "hostile-principal-investigator" | "principal-investigator" | "pi" => {
                Some(Self::HostilePrincipalInvestigator)
            }
            "meta-reviewer" | "meta" => Some(Self::MetaReviewer),
            _ => None,
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::PrincipalSystemsArchitect => "Principal Systems Architect",
            Self::SecurityExecutioner => "Security Executioner",
            Self::DistributedSystemsSaboteur => "Distributed Systems Saboteur",
            Self::ReliabilityEngineer => "Reliability Engineer",
            Self::PerformanceExecutioner => "Performance Executioner",
            Self::HostileEnterpriseEvaluator => "Hostile Enterprise Evaluator",
            Self::EvidenceAuditor => "Evidence Auditor",
            Self::HostilePrincipalInvestigator => "Hostile Principal Investigator",
            Self::MetaReviewer => "Meta-Reviewer",
        }
    }

    pub fn slug(&self) -> &'static str {
        match self {
            Self::PrincipalSystemsArchitect => "principal-systems-architect",
            Self::SecurityExecutioner => "security-executioner",
            Self::DistributedSystemsSaboteur => "distributed-systems-saboteur",
            Self::ReliabilityEngineer => "reliability-engineer",
            Self::PerformanceExecutioner => "performance-executioner",
            Self::HostileEnterpriseEvaluator => "hostile-enterprise-evaluator",
            Self::EvidenceAuditor => "evidence-auditor",
            Self::HostilePrincipalInvestigator => "hostile-principal-investigator",
            Self::MetaReviewer => "meta-reviewer",
        }
    }
}

/// Principle 4 — Mandatory disposition for every substantiated actionable finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingDispositionAction {
    Open,
    Remediate,
    Accept,
    Defer,
    Reject,
}

impl FindingDispositionAction {
    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "open" => Some(Self::Open),
            "remediate" | "fix" => Some(Self::Remediate),
            "accept" | "accept-risk" => Some(Self::Accept),
            "defer" => Some(Self::Defer),
            "reject" | "reject-counterevidence" => Some(Self::Reject),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Remediate => "remediate",
            Self::Accept => "accept",
            Self::Defer => "defer",
            Self::Reject => "reject",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemediationCompletionStatus {
    Open,
    InProgress,
    RemediatedUnverified,
    VerifiedClosed,
    AcceptedResidual,
    Deferred,
    Rejected,
}

impl RemediationCompletionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::InProgress => "in_progress",
            Self::RemediatedUnverified => "remediated_unverified",
            Self::VerifiedClosed => "verified_closed",
            Self::AcceptedResidual => "accepted_residual",
            Self::Deferred => "deferred",
            Self::Rejected => "rejected",
        }
    }
}

/// Section VI — Explicit stopping reason explaining why the examination concluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminationReason {
    NotTerminated,
    CriticalRemediatedAndVerified,
    DiminishingReturns,
    EvidenceExhausted,
    AuthorizationOrAccessLimit,
}

impl TerminationReason {
    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "remediated" | "critical-remediated" | "critical-remediated-and-verified" => {
                Some(Self::CriticalRemediatedAndVerified)
            }
            "diminishing-returns" | "diminishing" => Some(Self::DiminishingReturns),
            "evidence-exhausted" | "exhausted" => Some(Self::EvidenceExhausted),
            "authorization-or-access-limit" | "access-limit" | "authorization" => {
                Some(Self::AuthorizationOrAccessLimit)
            }
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotTerminated => "not_terminated",
            Self::CriticalRemediatedAndVerified => "critical_remediated_and_verified",
            Self::DiminishingReturns => "diminishing_returns",
            Self::EvidenceExhausted => "evidence_exhausted",
            Self::AuthorizationOrAccessLimit => "authorization_or_access_limit",
        }
    }
}

/// Stage 0 — Evidence & Capability Ledger.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityLedger {
    pub source_access: bool,
    pub accessible_files_count: usize,
    pub accessible_components: Vec<String>,
    pub runtime_capabilities: Vec<String>,
    pub test_infrastructure: Vec<String>,
    pub benchmark_data: Vec<String>,
    pub external_dependencies: Vec<String>,
    pub actions_performed: Vec<String>,
    pub actions_not_performed: Vec<String>,
    pub unknowns_and_limitations: Vec<String>,
    pub permission_boundary_note: String,
}

/// Stage 1 — Architectural Dissection.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectureAssessment {
    pub total_files: usize,
    pub total_edges: usize,
    pub stability_score: f64,
    pub rot_index: f64,
    pub zone_distribution: BTreeMap<String, usize>,
    pub components: Vec<String>,
    pub coupling_and_bottlenecks: Vec<String>,
    pub abstraction_audit_notes: Vec<String>,
    pub strongest_defensible_summary: String,
}

/// Stage 2 — Concrete Adversarial Scenario.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdversarialScenario {
    pub scenario_id: String,
    pub category: AdversarialCategory,
    pub title: String,
    pub affected_component: String,
    pub triggering_condition: String,
    pub expected_behavior: String,
    pub potential_impact: String,
    pub detection_mechanism: String,
    pub recovery_behavior: String,
    pub evidence_level: EvidenceLevel,
    pub evidence_detail: String,
}

/// Stage 3 — Verification Assault.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationIntegrityAssessment {
    pub test_files_discovered: usize,
    pub benchmark_artifacts_discovered: usize,
    pub docs_check_passed: Option<bool>,
    pub coverage_observations: Vec<String>,
    pub false_confidence_risks: Vec<String>,
    pub missing_failure_paths: Vec<String>,
    pub benchmark_reproducibility_notes: Vec<String>,
    pub independence_gaps: Vec<String>,
    pub verdict: String,
}

/// Stage 4 — Downward Pressure Tribunal entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TribunalChallenge {
    pub challenge_id: String,
    pub role: TribunalRole,
    pub affected_component: String,
    pub strongest_target_version: String,
    pub challenge: String,
    pub counterargument: String,
    pub evidence_level: EvidenceLevel,
    pub evidence_basis: String,
}

/// Principle 7 — Complexity Must Earn Its Existence.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComplexityJustification {
    pub failure_prevented: String,
    pub why_existing_insufficient: String,
    pub operational_cost: String,
    pub new_failure_modes: String,
    pub verification_method: String,
}

/// Stage 5 — Finding & Remediation Mandate record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureFinding {
    pub finding_id: String,
    pub severity: FindingSeverity,
    pub evidence_level: EvidenceLevel,
    pub affected_component: String,
    pub failure_mechanism: String,
    pub root_cause: String,
    pub recommended_remediation: String,
    pub strongest_counterargument: String,
    pub potential_side_effects: String,
    pub verification_procedure: String,
    pub disposition: FindingDispositionAction,
    pub completion_status: RemediationCompletionStatus,
    pub likelihood: String,
    pub blast_radius: String,
    pub reversibility: String,
    pub remediation_cost: String,
    pub priority_score: u32,
    #[serde(default)]
    pub disposition_justification: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub defer_condition: Option<String>,
    #[serde(default)]
    pub rejection_counterevidence: Option<String>,
    #[serde(default)]
    pub implementer: Option<String>,
    #[serde(default)]
    pub complexity_justification: Option<ComplexityJustification>,
    pub source_signal: String,
}

/// Stage 6 — Independent Post-Remediation Assault check (`verifier != implementer`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostRemediationCheck {
    pub check_id: String,
    pub finding_id: String,
    pub verifier: String,
    pub implementer: String,
    pub checked_at_ms: u64,
    pub defect_addressed: bool,
    pub existing_behavior_intact: bool,
    pub no_new_regressions: bool,
    pub no_worse_failure_mode: bool,
    pub tests_exercise_fix: bool,
    pub reproducible: bool,
    pub evidence_level: EvidenceLevel,
    pub evidence_summary: String,
    pub workspace_merkle_root: String,
    pub workspace_delta_note: String,
    pub passed: bool,
}

/// Stage 7 — Recursive Pressure audit of an agent, reviewer, auditor, tool, or Pressure-Cooker itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecursiveAuditEntry {
    pub audit_id: String,
    pub target_role: String,
    pub target_agent: String,
    pub meta_reviewer: String,
    pub audited_at_ms: u64,
    pub challenge: String,
    pub shared_assumptions: Vec<String>,
    pub tool_failures: Vec<String>,
    pub overstated_evidence: Vec<String>,
    pub complexity_added: Vec<String>,
    pub verification_limitations: Vec<String>,
    pub evidence_level: EvidenceLevel,
}

/// Dossier Section 9 — Aggregated Reviewer & Audit Integrity Assessment.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewerIntegrityAssessment {
    pub recursive_audits: Vec<RecursiveAuditEntry>,
    pub self_certification_violations_blocked: usize,
    pub process_self_examination_notes: Vec<String>,
    pub verdict: String,
}

/// Stage 8 — Explicit 8-point Quality Ceiling Determination.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityCeilingAnalysis {
    pub demonstrably_strong: Vec<String>,
    pub remains_weak: Vec<String>,
    pub unknowns: Vec<String>,
    pub prevents_further_improvement: Vec<String>,
    pub fundamental_limitations: Vec<String>,
    pub implementation_choice_limitations: Vec<String>,
    pub highest_leverage_improvements: Vec<String>,
    pub evidence_to_raise_assessment: Vec<String>,
    pub explicitly_authored: bool,
}

/// Dossier Section 5 — Evidence Ledger Entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceLedgerEntry {
    pub entry_id: String,
    pub evidence_level: EvidenceLevel,
    pub source: String,
    pub claim: String,
}

/// Dossier Section 7 — Contradictions & Unresolved Questions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContradictionEntry {
    pub id: String,
    pub topic: String,
    pub description: String,
    pub evidence_level: EvidenceLevel,
    pub resolved: bool,
}

/// Section VI — Single termination condition evaluation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminationConditionCheck {
    pub id: String,
    pub condition: String,
    pub status: String, // "PASS" | "WARN" | "BLOCK"
    pub detail: String,
}

/// Cryptographic BLAKE3 integrity verification of a `PressureSession`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureLedgerIntegrity {
    pub verified: bool,
    pub expected_hash: String,
    pub actual_hash: String,
    pub detail: String,
}

/// Full Section VI Termination Gate + Executive Verdict report.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminationGateReport {
    pub session_id: String,
    pub executive_verdict: String, // "SURVIVED_UNDER_PRESSURE" | "REMEDIATED_QUALIFIED" | "CRITICAL_UNRESOLVED" | "INCOMPLETE_EXAMINATION"
    pub can_terminate: bool,
    pub ledger_integrity: PressureLedgerIntegrity,
    pub checks: Vec<TerminationConditionCheck>,
    pub blocking_reasons: Vec<String>,
    pub open_critical_count: usize,
    pub unverified_remediation_count: usize,
    pub tribunal_roles_covered: usize,
    pub recursive_audit_count: usize,
}

/// Persisted tamper-evident PRESSURE-COOKER examination session (stored externally under `~/.local/state/meow-joy/pressure/`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureSession {
    pub schema_version: String,
    pub engine_version: String,
    pub session_id: String,
    pub invocation: String,
    pub target_dir: String,
    pub pressure_level: PressureLevel,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub baseline_merkle_root: String,
    pub latest_merkle_root: String,
    pub current_stage: PressureStage,
    pub stages_completed: Vec<u8>,
    pub capability_ledger: CapabilityLedger,
    pub architecture_assessment: ArchitectureAssessment,
    pub scenarios: Vec<AdversarialScenario>,
    #[serde(rename = "evidenceLedger")]
    pub evidence_entries: Vec<EvidenceLedgerEntry>,
    pub findings: Vec<PressureFinding>,
    pub contradictions: Vec<ContradictionEntry>,
    pub verification_assessment: VerificationIntegrityAssessment,
    pub tribunal_challenges: Vec<TribunalChallenge>,
    pub reviewer_integrity: ReviewerIntegrityAssessment,
    pub post_remediation_checks: Vec<PostRemediationCheck>,
    pub ceiling_analysis: QualityCeilingAnalysis,
    pub terminated: bool,
    pub termination_reason: TerminationReason,
    pub termination_explanation: String,
    pub ledger_hash: String,
    pub mutation_count: u64,
}

/// Pure evidence snapshot supplied by `IPressureProbe` (decouples domain/core from filesystem I/O).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureWorkspaceEvidence {
    pub root_dir: String,
    pub probed_at_ms: u64,
    pub merkle_root: String,
    pub total_files: usize,
    pub total_edges: usize,
    pub stability_score: f64,
    pub rot_index: f64,
    pub arch_passed: bool,
    pub arch_violation_count: usize,
    pub arch_advisory_count: usize,
    pub arch_violations_sample: Vec<(String, String, usize, String)>, // (code, file, line, msg)
    pub zone_distribution: BTreeMap<String, usize>,
    pub components: Vec<String>,
    pub security_findings_sample: Vec<(String, String, String, String, String, String)>, // (rule_id, severity, file, title, msg, remediation)
    pub security_critical_count: usize,
    pub security_high_count: usize,
    pub trust_files_inspected: usize,
    pub trust_files_skipped: usize,
    pub docs_passed: Option<bool>,
    pub docs_issue_count: usize,
    pub test_files: Vec<String>,
    pub benchmark_files: Vec<String>,
    pub external_manifests: Vec<String>,
    pub ci_workflows: Vec<String>,
    pub agent_configs: Vec<String>,
    pub probe_warnings: Vec<String>,
}

// --- Request Payloads for Engine Mutations ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureScenarioRequest {
    pub category: AdversarialCategory,
    pub title: String,
    pub affected_component: String,
    pub triggering_condition: String,
    pub expected_behavior: String,
    pub potential_impact: String,
    pub detection_mechanism: String,
    pub recovery_behavior: String,
    pub evidence_level: EvidenceLevel,
    pub evidence_detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureTribunalRequest {
    pub role: TribunalRole,
    pub affected_component: String,
    pub strongest_target_version: String,
    pub challenge: String,
    pub counterargument: String,
    pub evidence_level: EvidenceLevel,
    pub evidence_basis: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureFindingRequest {
    pub severity: FindingSeverity,
    pub evidence_level: EvidenceLevel,
    pub affected_component: String,
    pub failure_mechanism: String,
    pub root_cause: String,
    pub recommended_remediation: String,
    pub strongest_counterargument: String,
    pub potential_side_effects: String,
    pub verification_procedure: String,
    pub likelihood: String,
    pub blast_radius: String,
    pub reversibility: String,
    pub remediation_cost: String,
    pub complexity_justification: Option<ComplexityJustification>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureDispositionRequest {
    pub finding_id: String,
    pub action: FindingDispositionAction,
    pub justification: Option<String>,
    pub owner: Option<String>,
    pub condition: Option<String>,
    pub counterevidence: Option<String>,
    pub implementer: Option<String>,
    pub complexity_justification: Option<ComplexityJustification>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureVerifyRequest {
    pub finding_id: String,
    pub verifier: String,
    pub implementer: Option<String>,
    pub defect_addressed: bool,
    pub existing_behavior_intact: bool,
    pub no_new_regressions: bool,
    pub no_worse_failure_mode: bool,
    pub tests_exercise_fix: bool,
    pub reproducible: bool,
    pub evidence_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureRecursiveRequest {
    pub target_role: String,
    pub target_agent: String,
    pub meta_reviewer: String,
    pub challenge: String,
    pub shared_assumptions: Vec<String>,
    pub tool_failures: Vec<String>,
    pub overstated_evidence: Vec<String>,
    pub complexity_added: Vec<String>,
    pub verification_limitations: Vec<String>,
    pub evidence_level: EvidenceLevel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureCeilingRequest {
    pub demonstrably_strong: Vec<String>,
    pub remains_weak: Vec<String>,
    pub unknowns: Vec<String>,
    pub prevents_further_improvement: Vec<String>,
    pub fundamental_limitations: Vec<String>,
    pub implementation_choice_limitations: Vec<String>,
    pub highest_leverage_improvements: Vec<String>,
    pub evidence_to_raise_assessment: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureTerminateRequest {
    pub reason: TerminationReason,
    pub explanation: String,
    pub disclose_unresolved: bool,
}
