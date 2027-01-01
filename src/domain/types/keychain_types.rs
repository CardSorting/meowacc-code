// [LAYER: DOMAIN]
//! Pure domain models for the Sovereign Agent Keychain (`<= 3` structs, 0% I/O).
//! Separates **permanent master secret custody** (unchanged across sessions) from
//! **ephemeral session/agent leases** (shape-only handles that expire automatically when a
//! session ends, TTL elapses, `max_uses` reaches 0, or a bot is quarantined/frozen).

pub use crate::plumbing::secret_envelope::RawSecretShape;
use serde::{Deserialize, Serialize};

pub const DEFAULT_SECRET_LEASE_TTL_MS: u64 = 30 * 60 * 1000;
pub const MAX_SECRET_LEASE_TTL_MS: u64 = 4 * 60 * 60 * 1000;
pub const DEFAULT_SECRET_LEASE_MAX_USES: u32 = 32;
pub const MAX_KEYCHAIN_SLOTS: usize = 256;

/// Lifecycle state of an agent's temporary access lease over a permanent keychain secret.
/// Expiring or revoking a lease NEVER modifies or deletes the underlying master secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SecretLeaseState {
    #[default]
    Active,
    Expired,
    Exhausted,
    Revoked,
}

/// Blind structural shape descriptor returned to agents in place of secret plaintext.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretShapeDescriptor {
    pub handle: String,
    pub slot_id: String,
    pub name: String,
    pub source_kind: String,
    pub shape: RawSecretShape,
    pub master_persisted: bool,
    pub active_lease_count: usize,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

/// Ephemeral session- and agent-bound lease granting blind host-side injection rights.
/// Agents never receive plaintext — only the host executor materializes the secret transiently.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSecretLease {
    pub lease_id: String,
    pub handle: String,
    pub slot_id: String,
    pub bot_id: String,
    pub session_id: String,
    pub state: SecretLeaseState,
    pub remaining_uses: u32,
    pub max_uses: u32,
    pub allowed_targets: Vec<String>,
    pub granted_at_ms: u64,
    pub expires_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_reason: Option<String>,
}

/// Live telemetry snapshot returned by `keychain.status` JSON-RPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KeychainStatusSnapshot {
    pub master_secret_count: usize,
    pub active_lease_count: usize,
    pub expired_or_revoked_leases: usize,
    pub pasted_secrets_auto_vaulted: u64,
    #[serde(default)]
    pub pii_auto_vaulted: u64,
    pub env_files_blind_ingested: u64,
    #[serde(default)]
    pub env_merges_completed: u64,
    pub reflection_scrubs_applied: u64,
    #[serde(default)]
    pub high_confidence_pii_scrubs: u64,
    pub host_materializations: u64,
    pub denied_lease_attempts: u64,
    pub backend_mode: String,
}
