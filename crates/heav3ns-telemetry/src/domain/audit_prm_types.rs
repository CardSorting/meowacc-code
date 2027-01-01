// [LAYER: DOMAIN]
//! Tamper-evident SHA-256 hash-chained audit ledger & Process Reward Model (PRM) step record
//! contracts (0% I/O, <= 3 structs).

use crate::domain::horizon_types::DatasetSplitKind;
use crate::domain::rlm_types::DelegationKind;
use serde::{Deserialize, Serialize};

/// Single SHA-256 hash-chained audit entry proving vault append, quarantine, erasure, or export integrity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditChainEntry {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub event_kind: String,
    pub payload_sha256: String,
    pub prev_hash: String,
    pub entry_hash: String,
}

/// Verification report emitted by auditing the vault's SHA-256 hash chain end-to-end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditChainVerification {
    pub intact: bool,
    pub entries_verified: usize,
    pub first_broken_seq: Option<u64>,
    pub head_hash: String,
}

/// Process Reward Model (PRM) step-level training record derived from a verified RLM span.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrmStepRecord {
    pub schema: String,
    pub rollout_id: String,
    pub task_group_hash: String,
    pub span_id: String,
    pub depth: usize,
    pub delegation_kind: DelegationKind,
    pub agent_role: String,
    pub context_compression_ratio: f64,
    pub sanitized_goal: String,
    pub sanitized_distilled_return: String,
    pub step_process_reward: f64,
    pub terminal_verified: bool,
    pub split: DatasetSplitKind,
}
