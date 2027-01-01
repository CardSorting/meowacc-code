// [LAYER: DOMAIN]
//! Factory profile kinds, pipeline build configuration, and processed telemetry bundle types (0% I/O).

use crate::domain::attestation_types::PrivacyAttestation;
use crate::domain::budget_types::EpochBudgetStatus;
use crate::domain::curriculum_types::CurriculumTag;
use crate::domain::finetune_types::{DpoPreferencePair, SftEpisode};
use crate::domain::harness_types::HarnessDiagnosticFrame;
use crate::domain::horizon_types::LongHorizonEpisode;
use crate::domain::lineage_types::ContaminationVerdict;
use crate::domain::local_model_types::{
    LocalFinetuneFitVerdict, LocalModelTargetSpec, TraceCompressionReceipt,
};
use crate::domain::privacy_types::{ConsentGrant, PrivacyBudgetPolicy, PrivacyTier};
use crate::domain::reward_types::RlvrRewardVector;
use crate::domain::rlm_types::RlmRolloutTree;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Named factory presets balancing privacy, harness engineering insight, and model finetuning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetryProfileKind {
    /// Tier 0: Air-gapped silent profile (zero capture, zero disk, zero egress).
    AirGapSilent,
    /// Tier 1: Strict zero-PII structural telemetry with epoch rotation & DP noise.
    StrictStructural,
    /// Tier 2: Agent harness engineering profile (ordered tool DAGs + arg shapes + RLVR).
    HarnessEngineering,
    /// Tier 3: Local-vault-only redacted SFT/DPO/RLVR finetuning profile (zero auto-egress).
    LocalFinetuneVault,
    /// Combined local-first profile: Tier-1 structural + Tier-2 harness + Tier-3 local finetune vault.
    FullGovernedLocal,
    /// Frontier RLM (`4.0 -> 4.1`) trace profile: topology-aliased recursive rollout trees,
    /// multi-agent delegation credit, GRPO grouping, MoE curriculum stratification, & human export gate.
    RlmFrontierTrace,
}

impl TelemetryProfileKind {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::AirGapSilent => "air_gap_silent",
            Self::StrictStructural => "strict_structural",
            Self::HarnessEngineering => "harness_engineering",
            Self::LocalFinetuneVault => "local_finetune_vault",
            Self::FullGovernedLocal => "full_governed_local",
            Self::RlmFrontierTrace => "rlm_frontier_trace",
        }
    }

    pub fn effective_tier(self) -> PrivacyTier {
        match self {
            Self::AirGapSilent => PrivacyTier::Off,
            Self::StrictStructural => PrivacyTier::StrictStructural,
            Self::HarnessEngineering => PrivacyTier::HarnessDiagnostic,
            Self::LocalFinetuneVault | Self::FullGovernedLocal | Self::RlmFrontierTrace => {
                PrivacyTier::FinetuneRedactedLocal
            }
        }
    }
}

/// Complete configuration passed into `ITelemetryFactory::build_pipeline`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineBuildConfig {
    pub profile: TelemetryProfileKind,
    pub consent: ConsentGrant,
    pub budget: PrivacyBudgetPolicy,
    /// Keying material for HMAC-SHA256 epoch-rotated pseudonyms & keyed DP noise.
    pub pseudonym_salt: Vec<u8>,
    /// Minimum RLVR verification tier required before an SFT episode is marked `eligible_for_training`.
    pub min_finetune_verification_tier: crate::domain::reward_types::VerificationTier,
    /// Hardware-feasible local quantized/compact model fine-tuning target & QAD ceiling.
    #[serde(default)]
    pub local_target: LocalModelTargetSpec,
}

impl PipelineBuildConfig {
    pub fn with_local_target(mut self, target: LocalModelTargetSpec) -> Self {
        self.local_target = target;
        self
    }

    pub fn for_profile(profile: TelemetryProfileKind, salt: Vec<u8>) -> Self {
        let tier = profile.effective_tier();
        let mut budget = PrivacyBudgetPolicy::default();
        let mut consent = ConsentGrant {
            granted: profile != TelemetryProfileKind::AirGapSilent,
            max_allowed_tier: tier,
            remote_egress_allowed: matches!(
                profile,
                TelemetryProfileKind::StrictStructural | TelemetryProfileKind::HarnessEngineering
            ),
            local_finetune_vault_allowed: matches!(
                profile,
                TelemetryProfileKind::LocalFinetuneVault
                    | TelemetryProfileKind::FullGovernedLocal
                    | TelemetryProfileKind::RlmFrontierTrace
            ),
            policy_version: "2026.12".to_string(),
            accepted_at_ms: 1,
            expires_at_ms: None,
        };
        if profile == TelemetryProfileKind::AirGapSilent {
            budget.local_only_airgap = true;
            consent.granted = false;
        }
        if matches!(
            profile,
            TelemetryProfileKind::LocalFinetuneVault
                | TelemetryProfileKind::FullGovernedLocal
                | TelemetryProfileKind::RlmFrontierTrace
        ) {
            budget.local_only_airgap = true;
        }
        Self {
            profile,
            consent,
            budget,
            pseudonym_salt: if crate::plumbing::entropy_salt::is_strong_pseudonym_salt(&salt) {
                salt
            } else {
                crate::plumbing::entropy_salt::generate_ephemeral_salt_32()
            },
            min_finetune_verification_tier:
                crate::domain::reward_types::VerificationTier::E2CommandExitZero,
            local_target: LocalModelTargetSpec::default(),
        }
    }
}

/// Output emitted by `ITelemetryPipeline::process_turn`, carrying cryptographic privacy proofs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessedTurnTelemetry {
    pub profile: TelemetryProfileKind,
    pub effective_tier: PrivacyTier,
    pub dropped_by_policy: bool,
    pub quarantined: bool,
    pub quarantine_reason: Option<String>,
    pub contamination: ContaminationVerdict,
    pub reward: RlvrRewardVector,
    pub curriculum: CurriculumTag,
    #[serde(default)]
    pub local_fit: LocalFinetuneFitVerdict,
    #[serde(default)]
    pub compression: TraceCompressionReceipt,
    pub budget_status: EpochBudgetStatus,
    pub structural_frame: Option<Value>,
    pub harness_frame: Option<HarnessDiagnosticFrame>,
    pub sft_episode: Option<SftEpisode>,
    pub dpo_pair: Option<DpoPreferencePair>,
    pub rlm_tree: Option<RlmRolloutTree>,
    pub long_horizon: Option<LongHorizonEpisode>,
    pub attestations: Vec<PrivacyAttestation>,
}
