// [LAYER: DOMAIN]
//! Persistent Engineering Knowledge Base and GEN-3 Founder-Independence Baseline Audit models
//! (`<= 3` structs, 0% I/O; Section 4 & Final Architectural Commission).

use crate::domain::types::looping_types::{DecisionOwnershipKind, EvidenceLevel};
use serde::{Deserialize, Serialize};

/// Category of an entry stored in the persistent Self-Evolution Engineering Knowledge Base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeEntryKind {
    ArchitecturalDecision,
    VerifiedPattern,
    KnownLimitation,
    RejectedApproach,
    HistoricalRegression,
    RemediationStrategy,
    UnresolvedQuestion,
    MethodologyRevision,
}

/// Append-only record in the persistent Engineering Knowledge Base (Section 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeEntry {
    pub id: String,
    pub kind: KnowledgeEntryKind,
    pub title: String,
    pub summary: String,
    pub evidence_level: EvidenceLevel,
    pub evidence_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workstream_id: Option<String>,
    pub author_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_id: Option<String>,
    #[serde(default)]
    pub retired: bool,
    pub created_at_ms: u64,
}

/// First-assignment audit establishing the empirical GEN-3 Founder-Independence Baseline:
/// maps which engineering decisions are currently founder-supplied, encoded in architecture,
/// delegated to agents, or falling through the cracks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FounderIndependenceAudit {
    pub audit_id: String,
    pub workspace_root: String,
    pub audited_at_ms: u64,
    pub total_rust_files: usize,
    pub total_swift_files: usize,
    pub files_exceeding_800_lines: Vec<String>,
    pub joy_blocking_findings: usize,
    pub joy_warning_findings: usize,
    pub unwrap_density_hotspots: Vec<String>,
    pub decision_matrix: Vec<(String, DecisionOwnershipKind, String)>,
    pub founder_supplied_count: usize,
    pub encoded_in_architecture_count: usize,
    pub delegated_to_agents_count: usize,
    pub falling_through_cracks_count: usize,
    pub founder_independence_score_pct: f64,
    pub summary: String,
}

/// Persistent workspace-wide Engineering Knowledge Base maintained by the Looping Engineer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EngineeringKnowledgeBase {
    pub version: u32,
    pub entries: Vec<KnowledgeEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_founder_audit: Option<FounderIndependenceAudit>,
    pub updated_at_ms: u64,
}
