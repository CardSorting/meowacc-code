// [LAYER: UI]
//! `heav3ns-telemetry` — Sovereign, privacy-balanced telemetry, agent harness diagnostics,
//! and local quantized / compact RLM (`<= DeepSeek-V4.1-Flash-1214-TrellisMX-2.65bpw-FLARE`
//! or smaller) / QAD / QLoRA / GRPO / PRM / RSI-governed model finetuning dataset factory.

pub mod core;
pub mod domain;
pub mod infrastructure;
pub mod plumbing;
pub mod ui;

pub use crate::core::budget_accountant::PrivacyBudgetAccountant;
pub use crate::core::curriculum_stratifier::MoECurriculumStratifier;
pub use crate::core::diversity_auditor::RsiDiversityAuditor;
pub use crate::core::egress_firewall::FailClosedEgressFirewall;
pub use crate::core::factory::{global_telemetry_factory, TelemetryFactory};
pub use crate::core::finetune_extractor::RedactedFinetuneExtractor;
pub use crate::core::harness_extractor::HarnessDiagnosticExtractor;
pub use crate::core::local_model_evaluator::LocalModelFitEvaluator;
pub use crate::core::long_horizon_stitcher::LongHorizonSessionStitcher;
pub use crate::core::pipeline::SovereignTelemetryPipeline;
pub use crate::core::reward_scorer::RlvrRewardScorer;
pub use crate::core::rlm_tree_extractor::RlmRolloutTreeExtractor;
pub use crate::core::scrubber_engine::MultiLayerPrivacyScrubber;
pub use crate::core::structural_extractor::StrictStructuralExtractor;
pub use crate::core::trace_compressor::CompactTraceDistiller;
pub use crate::domain::attestation_types::{
    HumanExportApproval, PrivacyAttestation, PrivacyViolation,
};
pub use crate::domain::audit_prm_types::{
    AuditChainEntry, AuditChainVerification, PrmStepRecord,
};
pub use crate::domain::budget_types::{CanaryAuditReport, EpochBudgetStatus, ErasureTombstone};
pub use crate::domain::curriculum_types::{
    CurriculumTag, DifficultyBucket, HorizonClass, TaskDomain,
};
pub use crate::domain::export_types::{GrpoExportSummary, GrpoTrainingRecord};
pub use crate::domain::factory_types::{
    PipelineBuildConfig, ProcessedTurnTelemetry, TelemetryProfileKind,
};
pub use crate::domain::finetune_types::{
    DpoPreferencePair, FinetuneDatasetManifest, SftEpisode,
};
pub use crate::domain::grpo_types::{GrpoRolloutGroup, GrpoRolloutSample, MoEBalanceReport};
pub use crate::domain::harness_types::{
    HarnessDiagnosticFrame, HarnessFailurePattern, ToolStepTransition,
};
pub use crate::domain::horizon_types::{DatasetSplitKind, HorizonTurnLink, LongHorizonEpisode};
pub use crate::domain::input_types::{RawRlmSpan, RawToolStep, RawTrajectoryText, RawTurnInput};
pub use crate::domain::interfaces::{
    IBatchedTelemetryStore, ICurriculumStratifier, IDiversityAuditor, IEgressFirewall,
    IFinetuneExtractor, IHarnessExtractor, IHumanExportGate, ILocalModelFitEvaluator,
    ILongHorizonStitcher, IPrivacyBudgetAccountant, IPrivacyScrubber, IRewardScorer,
    IRlmTreeExtractor, IStructuralExtractor, ITelemetryFactory, ITelemetryPipeline,
    ITelemetryStorageSweeper, ITelemetryVaultStore, ITraceCompressor, ScrubResult,
};
pub use crate::domain::lineage_types::{ContaminationVerdict, DiversityReport, LineageOrigin};
pub use crate::domain::local_model_types::{
    AdapterMethod, LocalFinetuneFitVerdict, LocalModelClass, LocalModelTargetSpec,
    QuantizationScheme, TraceCompressionReceipt,
};
pub use crate::domain::privacy_types::{ConsentGrant, PrivacyBudgetPolicy, PrivacyTier};
pub use crate::domain::reward_types::{GovernanceMetrics, RlvrRewardVector, VerificationTier};
pub use crate::domain::rlm_types::{DelegationKind, RlmRolloutTree, RlmSpanNode};
pub use crate::domain::storage_policy_types::{
    StorageBatchPolicy, StorageRetentionPolicy, StorageSyncMode,
};
pub use crate::domain::storage_report_types::{StorageHealthSnapshot, StorageSweepReport};
pub use crate::infrastructure::durable_budget_store::DurablePrivacyBudgetAccountant;
pub use crate::infrastructure::export_gate::HumanInTheLoopExportGate;
pub use crate::infrastructure::grpo_export::{
    assign_group_split, build_grpo_candidate_manifest, verify_and_export_grpo_splits,
};
pub use crate::infrastructure::horizon_export::{
    build_horizon_candidate_manifest, verify_and_export_horizon_splits,
};
pub use crate::infrastructure::local_vault_store::LocalTelemetryVaultStore;
pub use crate::infrastructure::prm_export::{
    build_prm_candidate_manifest, verify_and_export_prm_splits,
};
pub use crate::infrastructure::storage_async_runtime::AsyncTelemetryStorageRuntime;
pub use crate::infrastructure::storage_batch_writer::BatchedTelemetryVaultWriter;
pub use crate::infrastructure::storage_sweeper::TelemetryStorageSweeper;
pub use crate::plumbing::buffer_pool::{BufferPoolStats, ByteBufferPool, PooledByteBuffer};
pub use crate::plumbing::io_loop_guard::{IoCycleBudget, IoCycleGuard};
pub use crate::plumbing::local_model_math::{
    classify_local_packing_strategy, compute_qad_priority_weight, estimate_local_train_vram_gib,
    estimate_quantized_weights_gib,
};
pub use crate::plumbing::storage_backpressure::{
    AdmissionDecision, BackpressureConfig, BackpressureSnapshot, StorageBackpressureGate,
};
pub use crate::plumbing::storage_latency::{
    BoundedIdDedupRing, LatencyPercentilesUs, LatencyWindow,
};
pub use crate::plumbing::storage_pressure::{
    evaluate_storage_pressure, should_admit_under_pressure, StoragePressureInputs,
    StoragePressureLevel,
};
pub use crate::plumbing::text_compaction::compact_middle_out_tag_safe;
pub use crate::plumbing::trace_compression::{
    compute_compression_ratio, fold_action_trace_preserving_pivots,
};
pub use crate::ui::telemetry_report::format_telemetry_health_summary;
