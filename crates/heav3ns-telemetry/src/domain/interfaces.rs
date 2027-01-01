// [LAYER: DOMAIN]
//! Contractual Sovereignty DIP interfaces (`I<Name>`) governing every pluggable module
//! inside the `heav3ns-telemetry` factory architecture (0% I/O).

use crate::domain::attestation_types::{HumanExportApproval, PrivacyAttestation};
use crate::domain::budget_types::{CanaryAuditReport, EpochBudgetStatus, ErasureTombstone};
use crate::domain::curriculum_types::CurriculumTag;
use crate::domain::factory_types::{PipelineBuildConfig, ProcessedTurnTelemetry, TelemetryProfileKind};
use crate::domain::finetune_types::{DpoPreferencePair, FinetuneDatasetManifest, SftEpisode};
use crate::domain::grpo_types::{GrpoRolloutGroup, MoEBalanceReport};
use crate::domain::harness_types::HarnessDiagnosticFrame;
use crate::domain::horizon_types::LongHorizonEpisode;
use crate::domain::input_types::RawTurnInput;
use crate::domain::lineage_types::{ContaminationVerdict, DiversityReport, LineageOrigin};
use crate::domain::local_model_types::{
    LocalFinetuneFitVerdict, LocalModelTargetSpec, TraceCompressionReceipt,
};
use crate::domain::privacy_types::{PrivacyBudgetPolicy, PrivacyTier};
use crate::domain::reward_types::{GovernanceMetrics, RlvrRewardVector, VerificationTier};
use crate::domain::rlm_types::RlmRolloutTree;
use crate::domain::storage_report_types::{StorageHealthSnapshot, StorageSweepReport};
use serde_json::Value;
use std::sync::Arc;

/// Output of a text scrubbing pass tracking redaction count & categories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrubResult {
    pub scrubbed_text: String,
    pub redactions_applied: usize,
    pub categories: Vec<String>,
}

/// Multi-layer privacy scrubber contract (secrets, checksum PII, paths, URL creds, identifier aliases).
pub trait IPrivacyScrubber: Send + Sync {
    fn scrub_text(&self, raw: &str, episode_salt: &[u8]) -> ScrubResult;
}

/// Fail-closed egress firewall verifying every JSON leaf against leaks & issuing `PrivacyAttestation`.
pub trait IEgressFirewall: Send + Sync {
    fn verify_and_attest(
        &self,
        payload: &Value,
        tier: PrivacyTier,
        redactions_applied: usize,
        now_ms: u64,
    ) -> PrivacyAttestation;
}

/// Verifiable reward decomposition & human-oversight governance scorer (RLVR).
pub trait IRewardScorer: Send + Sync {
    fn score_turn(&self, input: &RawTurnInput) -> (RlvrRewardVector, GovernanceMetrics);
}

/// Anti-feedback-loop-collapse diversity & benchmark-contamination auditor.
pub trait IDiversityAuditor: Send + Sync {
    fn check_contamination(&self, input: &RawTurnInput) -> ContaminationVerdict;
    fn record_and_audit(
        &self,
        simhash: u64,
        entropy: f64,
        lineage: LineageOrigin,
        max_synthetic_ratio: f64,
    ) -> DiversityReport;
    fn snapshot_report(&self, max_synthetic_ratio: f64) -> DiversityReport;
}

/// Tier-1 structural telemetry extractor contract.
pub trait IStructuralExtractor: Send + Sync {
    fn extract_structural(
        &self,
        input: &RawTurnInput,
        reward: &RlvrRewardVector,
        governance: &GovernanceMetrics,
        budget: &PrivacyBudgetPolicy,
        salt: &[u8],
    ) -> Value;
}

/// Tier-2 agent harness diagnostic extractor contract.
pub trait IHarnessExtractor: Send + Sync {
    fn extract_harness(
        &self,
        input: &RawTurnInput,
        reward: &RlvrRewardVector,
        governance: &GovernanceMetrics,
        budget: &PrivacyBudgetPolicy,
        salt: &[u8],
    ) -> HarnessDiagnosticFrame;
}

/// Tier-3 local-vault redacted finetuning extractor contract (SFT + DPO).
pub trait IFinetuneExtractor: Send + Sync {
    fn extract_finetune(
        &self,
        input: &RawTurnInput,
        reward: &RlvrRewardVector,
        scrubber: &dyn IPrivacyScrubber,
        budget: &PrivacyBudgetPolicy,
        salt: &[u8],
        min_verification: VerificationTier,
    ) -> (SftEpisode, Option<DpoPreferencePair>);
}

/// Hierarchical Recursive Language Model (RLM) rollout tree & branch credit extractor contract.
pub trait IRlmTreeExtractor: Send + Sync {
    fn extract_rlm_tree(
        &self,
        input: &RawTurnInput,
        reward: &RlvrRewardVector,
        scrubber: &dyn IPrivacyScrubber,
        budget: &PrivacyBudgetPolicy,
        salt: &[u8],
        min_verification: VerificationTier,
    ) -> RlmRolloutTree;
}

/// Sparse-MoE & local-model curriculum stratifier & GRPO group-relative advantage estimator contract.
pub trait ICurriculumStratifier: Send + Sync {
    fn classify_turn(&self, input: &RawTurnInput) -> CurriculumTag;
    fn record_rollout(
        &self,
        tag: &CurriculumTag,
        task_group_hash: &str,
        rollout_id: &str,
        reward: f64,
        max_domain_share: f64,
    ) -> MoEBalanceReport;
    fn compute_grpo_groups(&self) -> Vec<GrpoRolloutGroup>;
    fn moe_balance_snapshot(&self, max_domain_share: f64) -> MoEBalanceReport;
}

/// Cumulative per-epoch Differential Privacy epsilon accountant (prevents composition leakage).
pub trait IPrivacyBudgetAccountant: Send + Sync {
    fn try_consume(&self, epoch_id: u64, cost_epsilon: f64, max_epoch_epsilon: f64) -> EpochBudgetStatus;
    fn status(&self, epoch_id: u64, max_epoch_epsilon: f64) -> EpochBudgetStatus;
}

/// Multi-turn long-horizon session stitcher contract (tracks compactions, CAS continuity,
/// cross-turn DPO recovery synthesis, and backward temporal credit propagation).
pub trait ILongHorizonStitcher: Send + Sync {
    fn record_turn_link(
        &self,
        session_pseudonym: &str,
        tree: &RlmRolloutTree,
        turn_kind: &str,
        outcome: &str,
        compaction_occurred: bool,
        cas_rollback: bool,
    ) -> LongHorizonEpisode;
    fn finalized_horizons(&self) -> Vec<LongHorizonEpisode>;
}

/// End-to-end telemetry pipeline contract orchestrated by `TelemetryFactory`.
pub trait ITelemetryPipeline: Send + Sync {
    fn profile(&self) -> TelemetryProfileKind;
    fn process_turn(&self, input: &RawTurnInput, now_ms: u64) -> ProcessedTurnTelemetry;
    fn diversity_snapshot(&self) -> DiversityReport;
    fn moe_balance_snapshot(&self) -> MoEBalanceReport;
    fn grpo_groups_snapshot(&self) -> Vec<GrpoRolloutGroup>;
    fn long_horizons_snapshot(&self) -> Vec<LongHorizonEpisode>;
    fn run_canary_self_audit(&self, now_ms: u64) -> CanaryAuditReport;
}

/// Durable local storage, RLM tree persistence, right-to-erasure, and quarantine contract.
pub trait ITelemetryVaultStore: Send + Sync {
    fn append_processed(&self, bundle: &ProcessedTurnTelemetry) -> Result<(), String>;
    fn list_sft_episodes(&self) -> Result<Vec<SftEpisode>, String>;
    fn list_dpo_pairs(&self) -> Result<Vec<DpoPreferencePair>, String>;
    fn list_rlm_trees(&self) -> Result<Vec<RlmRolloutTree>, String>;
    fn list_long_horizons(&self) -> Result<Vec<LongHorizonEpisode>, String>;
    fn quarantine_count(&self) -> Result<usize, String>;
    fn erase_epoch(&self, epoch_id: u64, now_ms: u64) -> Result<ErasureTombstone, String>;
    fn erase_pseudonym(&self, epoch_pseudonym: &str, now_ms: u64) -> Result<ErasureTombstone, String>;
}

/// Human-in-the-loop dataset export gate contract (implemented in `infrastructure/`).
pub trait IHumanExportGate: Send + Sync {
    fn build_candidate_manifest(
        &self,
        episodes: &[SftEpisode],
        pairs: &[DpoPreferencePair],
        budget: &PrivacyBudgetPolicy,
        now_ms: u64,
    ) -> Result<FinetuneDatasetManifest, String>;
    fn verify_approval(
        &self,
        manifest: &FinetuneDatasetManifest,
        approval: &HumanExportApproval,
        signing_key: &[u8],
        budget: &PrivacyBudgetPolicy,
        now_ms: u64,
    ) -> Result<(), String>;
}

/// High-throughput group-commit batched, buffer-pooled, backpressure-guarded vault writer contract.
pub trait IBatchedTelemetryStore: Send + Sync {
    /// Enqueues a processed bundle into the double-buffered write batcher; auto-flushes when
    /// batch count, byte size, or flush-interval thresholds are reached. Returns `Ok(true)` if
    /// admitted, `Ok(false)` if cleanly shed by backpressure/circuit-breaker, or `Err` on I/O error.
    fn enqueue_processed(&self, bundle: ProcessedTurnTelemetry, now_ms: u64) -> Result<bool, String>;
    /// Atomically swaps and flushes all buffered records to disk in ONE coalesced O(1) batch.
    fn flush(&self, now_ms: u64) -> Result<usize, String>;
    /// Returns live batching, write-amplification, pool-hit, and backpressure health metrics.
    fn health_snapshot(&self, now_ms: u64) -> StorageHealthSnapshot;
}

/// Dedicated anti-thrashing, bounded-I/O stale-telemetry & vault-quota sweeper contract.
pub trait ITelemetryStorageSweeper: Send + Sync {
    /// Executes a bounded-I/O sweep: reaps orphan `.tmp.*` crash files, evicts TTL-expired and
    /// stale-epoch telemetry, enforces per-stream FIFO & total vault disk quotas, prunes excess
    /// cold segments, and records a tamper-evident `storage_sweep` entry in `audit_chain.jsonl`.
    fn sweep(&self, now_ms: u64, force: bool) -> Result<StorageSweepReport, String>;
}

/// Local quantized & compact model fit / QAD priority evaluator contract.
pub trait ILocalModelFitEvaluator: Send + Sync {
    fn evaluate_fit(
        &self,
        input: &RawTurnInput,
        reward: &RlvrRewardVector,
        target: &LocalModelTargetSpec,
    ) -> LocalFinetuneFitVerdict;
}

/// Active signal-preserving trace compressor contract targeting compact/low-bit local models.
pub trait ITraceCompressor: Send + Sync {
    fn compress_for_target(
        &self,
        episode: &mut SftEpisode,
        dpo_pair: &mut Option<DpoPreferencePair>,
        fit: &LocalFinetuneFitVerdict,
        target: &LocalModelTargetSpec,
    ) -> TraceCompressionReceipt;
}

/// Top-level factory contract assembling isolated, policy-verified telemetry pipelines.
pub trait ITelemetryFactory: Send + Sync {
    fn supported_profiles(&self) -> Vec<TelemetryProfileKind>;
    fn build_pipeline(&self, config: PipelineBuildConfig) -> Arc<dyn ITelemetryPipeline>;
}
