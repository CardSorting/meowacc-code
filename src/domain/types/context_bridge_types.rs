// [LAYER: DOMAIN]
//! Pure domain contracts for the Sovereign Session-Context Bridge (`0%` I/O, `<= 3` structs).
//!
//! Strictly separates three distinct runtime concepts:
//! 1. **Session**: A human-agent conversation thread (`direct-*` or `project-*-lead`).
//! 2. **Context Scope (`ContextScope`)**: Tenant isolation boundary governing what shared context
//!    an `AgentEngine` is permitted to read or write (`DirectPrivate` vs. `ProjectScoped` vs.
//!    `WorkspaceGlobal`).
//! 3. **Project Context Bridge (`ProjectContextBridgeSnapshot`)**: Durable per-project memory and
//!    anti-duplicate work ledger bridging Team Builder deliberation -> specialist execution ->
//!    sibling specialists -> next sprint without leaking across projects or into Direct Chat.

use crate::domain::types::context_bridge_ledger_types::{BridgeKnowledgeEntry, BridgeSettlementReceipt, WorkFinality};
use crate::plumbing::titan_firewall::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_BRIDGE_WORK_RECORDS: usize = 128;
pub const MAX_BRIDGE_DECISIONS: usize = 24;

/// Tenant isolation boundary for an `AgentEngine` instance.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ContextScope {
    /// Strictly private single-agent Direct Chat session: zero global blackboard reads/writes,
    /// zero sibling peer-lock hints, zero unrelated Autopilot mission goal anchors.
    DirectPrivate { session_key: String },
    /// Project-contained scope shared exclusively across Team Builder and specialists belonging
    /// to this single `project_id`: reads/writes ONLY this project's `ProjectContextBridge`.
    ProjectScoped {
        project_id: String,
        mission_id: Option<String>,
    },
    /// Default workspace-wide multi-bot orchestration scope (legacy studio bots outside Projects).
    #[default]
    WorkspaceGlobal,
}

impl ContextScope {
    pub fn is_direct_private(&self) -> bool {
        matches!(self, Self::DirectPrivate { .. })
    }

    pub fn project_id(&self) -> Option<&str> {
        match self {
            Self::ProjectScoped { project_id, .. } => Some(project_id.as_str()),
            _ => None,
        }
    }

    pub fn scoped_mission_id(&self) -> Option<&str> {
        match self {
            Self::ProjectScoped { mission_id, .. } => mission_id.as_deref(),
            _ => None,
        }
    }
}

/// Lifecycle state of one tracked work item inside a project's anti-duplicate work ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeWorkStatus {
    InProgress,
    Completed,
    Superseded,
}

/// Deterministic admission verdict returned before a specialist executes work inside a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "disposition", content = "record", rename_all = "snake_case")]
pub enum WorkClaimDisposition {
    /// Fresh claim granted to the caller; caller now owns this work signature.
    Claimed(BridgeWorkRecord),
    /// A sibling specialist is ALREADY actively executing equivalent work or target artifacts.
    AlreadyInProgress(BridgeWorkRecord),
    /// Equivalent work or target artifacts were ALREADY completed earlier in this project.
    AlreadyCompleted(BridgeWorkRecord),
}

/// One deduplicated work item tracked in a project's shared context bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeWorkRecord {
    pub id: String,
    pub project_id: String,
    pub work_signature: String,
    pub title: String,
    pub owner_bot_id: String,
    pub status: BridgeWorkStatus,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub artifacts: Vec<String>,
    #[serde(default)]
    pub artifact_hashes: BTreeMap<String, String>,
    #[serde(default)]
    pub fencing_epoch: u64,
    #[serde(default)]
    pub finality: WorkFinality,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_receipt_id: Option<String>,
    pub epoch: u64,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

/// Durable per-project context bridge connecting deliberation decisions, active specialist claims,
/// reconciled knowledge facts, hash-chained settlement receipts, and sprint finality seals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProjectContextBridgeSnapshot {
    pub project_id: String,
    pub epoch: u64,
    #[serde(default)]
    pub brief: String,
    #[serde(default)]
    pub deliberation_decisions: Vec<String>,
    #[serde(default)]
    pub work_records: Vec<BridgeWorkRecord>,
    #[serde(default)]
    pub knowledge_entries: Vec<BridgeKnowledgeEntry>,
    #[serde(default)]
    pub settlement_receipts: Vec<BridgeSettlementReceipt>,
    #[serde(default)]
    pub settlement_chain_head: String,
    #[serde(default)]
    pub next_receipt_seq: u64,
    #[serde(default)]
    pub next_fencing_epoch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finality_seal_hash: Option<String>,
    #[serde(default)]
    pub last_reconciled_at_ms: u64,
    #[serde(default)]
    pub dedup_hits_saved: u64,
    pub updated_at_ms: u64,
}

/// Canonicalizes a relative artifact path (`./src/app.rs` -> `src/app.rs`, lowercased).
pub fn normalize_artifact_key(raw: &str) -> String {
    let mut s = raw.trim().replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    s.trim_start_matches('/').to_ascii_lowercase()
}

/// Normalizes a work title to lowercased ASCII alphanumeric words for fuzzy dedup matching.
pub fn normalize_work_title(title: &str) -> String {
    title
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Computes a deterministic SHA-256 work signature from a normalized work title and sorted
/// canonical target artifacts so equivalent tasks from different specialists deduplicate reliably.
pub fn normalize_work_signature(title: &str, artifacts: &[String]) -> String {
    let norm_title = normalize_work_title(title);
    let norm_artifacts: BTreeSet<String> = artifacts
        .iter()
        .map(|a| normalize_artifact_key(a))
        .filter(|a| !a.is_empty())
        .collect();
    let canonical = if norm_artifacts.is_empty() {
        format!("title:{norm_title}")
    } else {
        let joined: Vec<&str> = norm_artifacts.iter().map(String::as_str).collect();
        format!("title:{norm_title}|files:{}", joined.join(","))
    };
    sha256_hex(canonical.as_bytes())[..20].to_string()
}

/// Returns `true` if two artifact lists share at least one canonical non-empty file path.
pub fn artifacts_overlap(a: &[String], b: &[String]) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let set_a: BTreeSet<String> = a
        .iter()
        .map(|p| normalize_artifact_key(p))
        .filter(|p| !p.is_empty())
        .collect();
    b.iter()
        .map(|p| normalize_artifact_key(p))
        .any(|p| !p.is_empty() && set_a.contains(&p))
}
