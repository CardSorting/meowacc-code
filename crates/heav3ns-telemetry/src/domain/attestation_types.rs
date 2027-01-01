// [LAYER: DOMAIN]
//! Fail-closed privacy firewall findings, cryptographic attestations, and human export approvals (0% I/O).

use crate::domain::privacy_types::PrivacyTier;
use serde::{Deserialize, Serialize};

/// A concrete privacy leak violation caught by the fail-closed `EgressFirewall`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyViolation {
    /// JSON pointer path (e.g., `/steps/0/errorSummary`) where the violation occurred.
    pub field_path: String,
    /// Canonical detector category (`secret:openai_project_key`, `pii:ssn`, `host_path`, `raw_identifier`).
    pub detector: String,
    /// Human-readable diagnostic note (NEVER contains the leaked secret or PII value!).
    pub reason: String,
}

/// Cryptographic proof emitted by `IEgressFirewall` confirming an artifact passed all
/// fail-closed secret, PII, host-path, and policy-tier invariants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyAttestation {
    pub passed: bool,
    pub tier: PrivacyTier,
    pub payload_sha256: String,
    pub fields_inspected: usize,
    pub redactions_applied: usize,
    pub violations: Vec<PrivacyViolation>,
    pub attested_at_ms: u64,
}

/// Explicit human-in-the-loop sign-off required before any Tier-3 finetuning dataset can leave
/// the local vault. Prevents silent autonomous exfiltration and enforces RSI human oversight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanExportApproval {
    pub approval_id: String,
    /// Opaque pseudonymized reviewer handle (never raw email).
    pub reviewer_hash: String,
    /// Exact SHA-256 of the dataset manifest being approved.
    pub approved_manifest_sha256: String,
    pub approved_tier: PrivacyTier,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
    /// HMAC-SHA256 signature binding `(approval_id, reviewer_hash, approved_manifest_sha256, approved_tier, expires_at_ms)`.
    pub signature_hex: String,
}
