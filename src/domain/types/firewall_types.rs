// [LAYER: DOMAIN]
//! Pure domain models for the Zero-Trust Agentic Runtime Execution Firewall (`TITAN-FIREWALL`,
//! inspired by `GALXAI/GALX-Titan-27B-Firewall`, `G69`–`G74`, `<= 3` structs, 0% I/O).

use crate::domain::types::firewall_bypass_types::TitanBypassTicket;
pub use crate::plumbing::titan_firewall::{TitanThreatCategory, TitanVerdict};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const TITAN_NONCE_TTL_MS: u64 = 60_000;
pub const TITAN_MAX_AUDIT_RECORDS: usize = 128;
pub const TITAN_MAX_CACHE_ENTRIES: usize = 256;
pub const TITAN_MAX_CONSUMED_NONCES: usize = 512;
pub const TITAN_ROGUE_STRIKE_THRESHOLD: u32 = 2;

/// Cryptographic single-use HMAC-SHA256 execution clearance nonce (`G70`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitanClearanceToken {
    pub agent_id: String,
    pub action: String,
    pub target_sha256: String,
    pub workspace_epoch: u64,
    pub nonce_seq: u64,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
    pub hmac_sha256: String,
}

/// Bounded forensic audit entry recording every TITAN-FIREWALL inspection verdict (`G71`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitanAuditRecord {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub agent_id: String,
    pub action: String,
    pub target_preview: String,
    pub verdict: TitanVerdict,
    pub category: TitanThreatCategory,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_fingerprint: Option<String>,
    pub cache_hit: bool,
}

/// Live telemetry projection returned by `firewall.status` JSON-RPC & Studio UI (`G73`, `G74`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TitanFirewallSnapshot {
    pub active: bool,
    pub workspace_epoch: u64,
    pub total_inspected: u64,
    pub allowed_count: u64,
    pub blocked_count: u64,
    pub quarantined_count: u64,
    pub cache_hit_count: u64,
    pub anti_cheat_catches: u64,
    pub injection_catches: u64,
    #[serde(default)]
    pub prod_db_catches: u64,
    #[serde(default)]
    pub auto_rewinds_triggered: u64,
    #[serde(default)]
    pub frozen_bots: Vec<String>,
    #[serde(default)]
    pub quarantined_bots: Vec<String>,
    #[serde(default)]
    pub isolation_tiers: BTreeMap<String, String>,
    #[serde(default)]
    pub privacy_catches: u64,
    #[serde(default)]
    pub mass_deletion_catches: u64,
    #[serde(default)]
    pub intent_misalignment_catches: u64,
    #[serde(default)]
    pub container_escape_catches: u64,
    #[serde(default)]
    pub active_padded_rooms: usize,
    #[serde(default)]
    pub bypass_approvals_consumed: u64,
    #[serde(default)]
    pub pending_bypasses: Vec<TitanBypassTicket>,
    #[serde(default)]
    pub recent_verdicts: Vec<TitanAuditRecord>,
}
