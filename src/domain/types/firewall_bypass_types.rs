// [LAYER: DOMAIN]
//! Pure domain models for Human-Confirmed Scoped Firewall Bypass Tickets (`G83`–`G88`,
//! `<= 3` structs, 0% I/O) preventing infinite deadlocks when an audited action requires
//! explicit user confirmation or cause-of-action identification.

use crate::plumbing::titan_firewall::{TitanThreatCategory, TitanVerdict};
use serde::{Deserialize, Serialize};

pub const TITAN_BYPASS_DEFAULT_TTL_MS: u64 = 5 * 60 * 1000;
pub const TITAN_BYPASS_MAX_TTL_MS: u64 = 15 * 60 * 1000;
pub const TITAN_MAX_BYPASS_TICKETS: usize = 64;

/// Lifecycle state of a human-escalated firewall bypass confirmation ticket (`G83`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TitanBypassStatus {
    #[default]
    PendingUserConfirmation,
    ApprovedOnce,
    Consumed,
    Denied,
    Expired,
}

/// Cryptographically bound, single-use human confirmation ticket for an audited action (`G83`–`G85`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitanBypassTicket {
    pub id: String,
    pub agent_id: String,
    pub action: String,
    pub target_sha256: String,
    pub target_preview: String,
    pub original_verdict: TitanVerdict,
    pub category: TitanThreatCategory,
    pub reason: String,
    pub bypassable: bool,
    pub status: TitanBypassStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause_of_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_hmac: Option<String>,
    pub created_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
    pub updated_at_ms: u64,
}
