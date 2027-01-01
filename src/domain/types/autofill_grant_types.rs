// [LAYER: DOMAIN]
//! Pure domain models for Origin-Bound Delegated Blind Form-Fill Grants (`<= 3` structs, 0% I/O).
//! Modeled on Apple Passwords AutoFill, 1Password Browser Extension, and WebAuthn RP-ID binding:
//! allows an agent to populate verified government/benefits forms (e.g. `https://www.ssa.gov/ssi`)
//! using opaque `kch://` handles without ever exposing plaintext SSNs, bank numbers, DOB, or
//! medical records to LLM context — and always pauses before final legal submission.

use crate::domain::types::keychain_types::SecretLeaseState;
use serde::{Deserialize, Serialize};

pub const DEFAULT_AUTOFILL_GRANT_TTL_MS: u64 = 30 * 60 * 1000;
pub const DEFAULT_AUTOFILL_MAX_FILLS: u32 = 24;

/// Scoped, origin-bound, ephemeral permission allowing an agent to stage blind keychain values
/// onto a single verified HTTPS origin (never wildcard `*`, never plaintext to LLM).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelegatedFillGrant {
    pub grant_id: String,
    pub bot_id: String,
    pub session_id: String,
    pub allowed_origin_url: String,
    pub canonical_host: String,
    pub is_verified_gov_origin: bool,
    pub allowed_handles: Vec<String>,
    pub state: SecretLeaseState,
    pub remaining_fills: u32,
    pub max_fills: u32,
    /// Locked invariant: final legal submission ALWAYS pauses for human visual review.
    pub require_human_submit_review: bool,
    pub purpose_summary: String,
    pub granted_at_ms: u64,
    pub expires_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_reason: Option<String>,
}

/// Strictly blind confirmation returned to the agent after host-side form fill completes.
/// Contains ZERO plaintext field values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlindFillReceipt {
    pub grant_id: String,
    pub handle: String,
    pub format_kind: String,
    pub canonical_host: String,
    pub field_purpose: String,
    pub byte_length: usize,
    pub remaining_fills: u32,
    pub submit_requires_human_review: bool,
    pub zero_plaintext_exposed: bool,
    pub note: String,
}
