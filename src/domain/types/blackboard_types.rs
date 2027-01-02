// [LAYER: DOMAIN]
//! Shared Multi-Bot Project Blackboard domain models (`<= 3` structs, 0% I/O) providing:
//! - Pinned architectural contracts that survive per-bot session compaction (`G17`)
//! - Cross-bot workspace mutation feed for append-only delta context injection (`G15`)
//! - Documentation-drift tracking across concurrent coding bots (`G16`)

use serde::{Deserialize, Serialize};

pub const MAX_BLACKBOARD_CONTRACTS: usize = 64;
pub const MAX_BLACKBOARD_MUTATIONS: usize = 256;
pub const MAX_BLACKBOARD_ENTRY_CHARS: usize = 480;
pub const DEFAULT_BLACKBOARD_CONTRACT_TTL_MS: u64 = 6 * 60 * 60 * 1_000;
pub const DOCS_SYNC_LOCK_RESOURCE: &str = "docs:sync";

/// Pinned architectural decision, interface contract, or coordination invariant shared by all bots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlackboardContract {
    pub id: String,
    pub epoch: u64,
    pub bot_id: String,
    pub category: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub files: Vec<String>,
    pub updated_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
    #[serde(default)]
    pub quarantined: bool,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_note: Option<String>,
}

/// Compact record of a verified workspace file mutation performed by a bot (`G15`, `G16`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlackboardMutationRecord {
    pub epoch: u64,
    pub bot_id: String,
    pub rel_path: String,
    pub tool_name: String,
    pub summary: String,
    pub is_doc: bool,
    pub at_ms: u64,
}

/// Authoritative snapshot of the shared project blackboard & documentation-drift ledger (`G15`–`G18`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BlackboardSnapshot {
    pub epoch: u64,
    pub contracts: Vec<BlackboardContract>,
    pub recent_mutations: Vec<BlackboardMutationRecord>,
    pub code_mutations_since_doc_sync: u64,
    pub dirty_code_paths: Vec<String>,
    pub last_doc_sync_epoch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_doc_sync_bot: Option<String>,
}
