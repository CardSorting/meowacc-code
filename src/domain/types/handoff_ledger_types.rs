// [LAYER: DOMAIN]
//! Pure domain models for the PM Project Ledger, strict assignment scope confinement,
//! and Diátaxis wiki/KB/ADR onboarding bindings (`G45`–`G49`, `<= 3` structs, 0% I/O).

use crate::domain::types::executive_ledger_types::ExecutiveLineageRef;
use serde::{Deserialize, Serialize};

pub const DEFAULT_HANDOFF_CONTEXT_BUDGET_TOKENS: usize = 24_000;
pub const MIN_HANDOFF_CONTEXT_BUDGET_TOKENS: usize = 4_000;
pub const MAX_HANDOFF_CONTEXT_BUDGET_TOKENS: usize = 128_000;
pub const MAX_HANDOFF_LEDGER_ENTRIES: usize = 128;

/// Lifecycle state of a PM-issued scoped assignment in the Project Ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HandoffLedgerStatus {
    #[default]
    Active,
    Completed,
    Failed,
    ScopeViolated,
    Cancelled,
}

/// Tight scope-control and context-budget contract enforced on every specialist assignment (`G46`, `G47`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffScopeSpec {
    #[serde(default)]
    pub owned_files: Vec<String>,
    #[serde(default)]
    pub allowed_zones: Vec<String>,
    #[serde(default)]
    pub non_goals: Vec<String>,
    #[serde(default)]
    pub acceptance_criteria: Vec<String>,
    #[serde(default = "default_handoff_context_tokens")]
    pub max_context_tokens: usize,
    #[serde(default = "default_strict_write_scope")]
    pub enforce_strict_write_scope: bool,
}

fn default_handoff_context_tokens() -> usize {
    DEFAULT_HANDOFF_CONTEXT_BUDGET_TOKENS
}

fn default_strict_write_scope() -> bool {
    true
}

impl Default for HandoffScopeSpec {
    fn default() -> Self {
        Self {
            owned_files: Vec::new(),
            allowed_zones: Vec::new(),
            non_goals: Vec::new(),
            acceptance_criteria: Vec::new(),
            max_context_tokens: DEFAULT_HANDOFF_CONTEXT_BUDGET_TOKENS,
            enforce_strict_write_scope: true,
        }
    }
}

/// Immutable-audit assignment entry in the PM Project Ledger (`G46`, `G48`, `G49`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffLedgerEntry {
    pub id: String,
    pub mission_id: String,
    pub job_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone_id: Option<String>,
    pub from_bot_id: String,
    pub target_bot_id: String,
    pub title: String,
    pub scope: HandoffScopeSpec,
    pub docs_brief_digest: String,
    #[serde(default)]
    pub wiki_chapters: Vec<String>,
    #[serde(default)]
    pub adrs: Vec<String>,
    #[serde(default)]
    pub playbooks: Vec<String>,
    pub status: HandoffLedgerStatus,
    #[serde(default)]
    pub scope_violations: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executive_lineage: Option<ExecutiveLineageRef>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

/// Bounded read-only projection of the PM Project Ledger (`G48`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HandoffLedgerSnapshot {
    pub epoch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission_id: Option<String>,
    pub active_count: usize,
    pub violation_count: usize,
    #[serde(default)]
    pub entries: Vec<HandoffLedgerEntry>,
}
