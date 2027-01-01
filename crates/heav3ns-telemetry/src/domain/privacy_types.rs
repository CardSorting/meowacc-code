// [LAYER: DOMAIN]
//! Privacy spectrum tiers, explicit consent grants, and mathematical privacy budget policies (0% I/O).

use crate::plumbing::privacy_math::{DEFAULT_K_ANONYMITY_FLOOR, DEFAULT_TIMESTAMP_BUCKET_MS};
use serde::{Deserialize, Serialize};

/// 4-tier privacy spectrum balancing strict zero-leakage privacy against harness engineering
/// observability and local model-finetuning utility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyTier {
    /// Tier 0: Complete silence. Zero capture, zero disk writes, zero network calls.
    Off,
    /// Tier 1: Strict structural-only telemetry with epoch-rotated unlinkable pseudonyms,
    /// 15-min timestamp coarsening, quantized scalars, RLVR & RSI scalars, and fail-closed verification.
    #[default]
    StrictStructural,
    /// Tier 2: Agent harness diagnostics adding ordered tool transition DAGs, argument JSON
    /// *shapes* (zero values!), failure->recovery chains, and prefix/compaction causality.
    HarnessDiagnostic,
    /// Tier 3: Local-vault-only redacted SFT trajectories, verified DPO preference pairs,
    /// and RLVR rewards. NEVER auto-exported remotely without an explicit verified HumanExportApproval.
    FinetuneRedactedLocal,
}

impl PrivacyTier {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::StrictStructural => "strict_structural",
            Self::HarnessDiagnostic => "harness_diagnostic",
            Self::FinetuneRedactedLocal => "finetune_redacted_local",
        }
    }

    pub fn allows_remote_auto_egress(self) -> bool {
        matches!(self, Self::StrictStructural | Self::HarnessDiagnostic)
    }

    pub fn requires_human_export_gate(self) -> bool {
        matches!(self, Self::FinetuneRedactedLocal)
    }
}

/// Explicit user/org consent grant scoped by maximum allowed privacy tier and policy version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsentGrant {
    pub granted: bool,
    pub max_allowed_tier: PrivacyTier,
    pub remote_egress_allowed: bool,
    pub local_finetune_vault_allowed: bool,
    pub policy_version: String,
    pub accepted_at_ms: u64,
    pub expires_at_ms: Option<u64>,
}

impl Default for ConsentGrant {
    fn default() -> Self {
        Self {
            granted: false,
            max_allowed_tier: PrivacyTier::Off,
            remote_egress_allowed: false,
            local_finetune_vault_allowed: false,
            policy_version: "2026.12".to_string(),
            accepted_at_ms: 0,
            expires_at_ms: None,
        }
    }
}

impl ConsentGrant {
    /// Returns `true` if this consent grant permits capturing at `requested` tier at `now_ms`.
    pub fn permits_tier(&self, requested: PrivacyTier, now_ms: u64) -> bool {
        if requested == PrivacyTier::Off {
            return true;
        }
        if !self.granted {
            return false;
        }
        if let Some(exp) = self.expires_at_ms {
            if now_ms >= exp {
                return false;
            }
        }
        if requested == PrivacyTier::FinetuneRedactedLocal && !self.local_finetune_vault_allowed {
            return false;
        }
        requested <= self.max_allowed_tier
    }
}

/// Quantitative privacy budget & mathematical anonymization controls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyBudgetPolicy {
    /// Rotation period for unlinkable HMAC-SHA256 pseudonyms (default: 24 hours).
    pub pseudonym_epoch_ms: u64,
    /// Coarsening granularity for emitted timestamps (default: 15 minutes).
    pub timestamp_bucket_ms: u64,
    /// Minimum cohort size (`k`) before aggregate/dataset export is permitted (default: 5).
    pub k_anonymity_floor: usize,
    /// Optional differential privacy epsilon per scalar release (`None` disables DP noise).
    pub dp_epsilon: Option<f64>,
    /// Hard cumulative per-epoch Differential Privacy epsilon ceiling (prevents composition leakage).
    #[serde(default = "default_max_epoch_epsilon")]
    pub max_epoch_epsilon: f64,
    /// Maximum allowed synthetic-origin ratio in a curated finetuning export (anti-collapse, default: 0.30).
    pub max_synthetic_ratio: f64,
    /// Maximum allowed single-domain share for sparse-MoE expert routing balance (default: 0.45).
    #[serde(default = "default_max_moe_domain_share")]
    pub max_moe_domain_share: f64,
    /// Fail-closed mode: if ANY post-scrub verification violation is detected, block & quarantine.
    pub fail_closed_on_violation: bool,
    /// Air-gap mode: forbids all remote egress regardless of consent.
    pub local_only_airgap: bool,
}

fn default_max_epoch_epsilon() -> f64 {
    64.0
}

fn default_max_moe_domain_share() -> f64 {
    0.45
}

impl Default for PrivacyBudgetPolicy {
    fn default() -> Self {
        Self {
            pseudonym_epoch_ms: 24 * 60 * 60 * 1000,
            timestamp_bucket_ms: DEFAULT_TIMESTAMP_BUCKET_MS,
            k_anonymity_floor: DEFAULT_K_ANONYMITY_FLOOR,
            dp_epsilon: Some(2.0),
            max_epoch_epsilon: default_max_epoch_epsilon(),
            max_synthetic_ratio: 0.30,
            max_moe_domain_share: default_max_moe_domain_share(),
            fail_closed_on_violation: true,
            local_only_airgap: false,
        }
    }
}
