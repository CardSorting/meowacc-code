// [LAYER: DOMAIN]
//! Pure domain models for the Dead-Key Sweeper & Quarantine Ledger.
//! Stores SHA-256 fingerprints and masked previews ONLY — never plaintext API keys.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A single quarantined credential record identified solely by `(slot, fingerprint)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeadKeyEntry {
    pub slot: String,
    pub fingerprint: String,
    pub masked_preview: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    pub first_failed_at_ms: u64,
    pub last_failed_at_ms: u64,
    pub fail_count: u32,
}

/// Detected drift between legacy top-level `api_key` and canonical `provider_keys.<slot>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyConflict {
    pub slot: String,
    pub legacy_fingerprint: String,
    pub legacy_masked: String,
    pub slot_fingerprint: String,
    pub slot_masked: String,
    pub resolution: String,
}

/// Persisted ledger schema for `~/.heav3ns/key_health.json` (contains zero plaintext secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KeyHealthLedgerData {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub dead_keys: Vec<DeadKeyEntry>,
    /// Key-fingerprinted (`"{slot}:{sha256_fp}" -> until_ms`) metered budget-exhaustion cooldowns.
    /// Automatically heals the instant the user replaces the depleted API key with a funded one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub budget_cooldowns: BTreeMap<String, u64>,
    #[serde(default)]
    pub updated_at_ms: u64,
}

fn default_schema_version() -> u32 {
    1
}
