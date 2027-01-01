// [LAYER: DOMAIN]
pub mod arena;
pub mod compaction;
pub mod computer_use;
pub mod computer_use_browser;
pub mod computer_use_ops;
pub mod cua_capability_gate;
pub mod cua_reconciliation_ops;
pub mod cua_session_bridge;
pub mod cua_session_lease;
pub mod cua_snapshot_ledger;
pub mod ephemeral_trace_nursery;
pub mod interfaces;
pub mod memory;
pub mod prefix_and_manifest;
pub mod pricing_and_taxonomy;
pub mod profiles;
pub mod prompt_spec;
pub mod provider_failover;
pub mod providers;
pub mod skill_nodes;
pub mod skill_tree;
pub mod spatial_action;
pub mod spatial_mediator;
pub mod swarm;
pub mod telemetry_jsonb;
pub mod telemetry_projection;
pub mod telemetry_projection_ext;
pub mod tool_parser;
pub mod turn_receipt;
pub mod types;

pub use crate::domain::arena::{ArenaAllocator, SlabBufferSnapshot, DEFAULT_ARENA_CAPACITY_BYTES};
pub use crate::domain::compaction::{
    CompactionPolicy, CompactionReport, ContextBudgetInfo, CONTEXT_CHECKPOINT_PREFIX,
};
pub use crate::domain::computer_use::{UiElement, VirtualDisplayState, VirtualWindow};
pub use crate::domain::interfaces::{
    BoxFuture, DeferralPredicate, ICapabilityIsolationAdapter, IExecutionAssuranceGate,
    ILlmProvider, IModelPricingRegistry, IRoundtripReductionAdapter, ISessionPersistence,
    ISpatialGroundingGate, ISpatialMediator, IToolExecutor, IWorkspacePromptProbe,
    IWorkspaceSnapshotCas, LlmProvider, ProgressCallback,
};
pub use crate::domain::memory::{
    GameStateSnapshot, MemoryEntry, MemoryStore, MEMORY_ENVELOPE_PREFIX,
};
pub use crate::domain::prefix_and_manifest::{
    format_append_only_context_update, PrefixFingerprint, PrefixPinStatus, PrefixStabilityTracker,
    RequestManifest,
};
pub use crate::domain::pricing_and_taxonomy::{
    compute_retry_delay_ms, resolve_compatible_fallback_model,
    resolve_compatible_fallback_model_with_catalog, select_auto_routed_model,
    select_auto_routed_model_with_catalog, AutoRouteDecision, BillingMetering, ErrorCategory,
    ErrorEnvelope, ProviderTokenUsage, CREDENTIAL_REJECTED_UNSENT_CODE,
};
pub use crate::domain::profiles::{
    AgentProfile, CiGatePolicy, CiGateReceipt, DEFAULT_AGENT_PROFILE_ID, DEFAULT_JOY_CLI_PATH,
    DEFAULT_JOY_METHODOLOGY_PATH,
};
pub use crate::domain::prompt_spec::{
    format_bounded_handoff_item, ModelPromptFamily, PromptProfile, SwarmSpecialistContext,
    SystemPromptSpec, WorkspacePromptFacts,
};
pub use crate::domain::providers::global_provider_factory;
pub use crate::domain::providers::is_placeholder_provider_or_model;
pub use crate::domain::providers::FactoryModelDescriptor;
pub use crate::domain::providers::FactoryProviderDescriptor;
pub use crate::domain::providers::IProviderFactory;
pub use crate::domain::providers::IProviderModule;
pub use crate::domain::providers::ProviderFactory;
pub use crate::domain::providers::ProviderTier;
pub use crate::domain::providers::ResolvedFactoryModel;
pub use crate::domain::skill_tree::{SkillNode, SkillTreeCatalog, SoulProfile};
pub use crate::domain::spatial_action::{
    GroundedSpatialTarget, SpatialExecutionReceipt, SpatialGroundingResult,
};
pub use crate::domain::spatial_mediator::{
    SpatialActionMediator, SpatialActionPlan, SpatialInteractionAudit,
};
pub use crate::domain::swarm::{
    classify_task_for_legion, SwarmAssignment, SwarmFormationResult, SwarmItemReport,
};
pub use crate::domain::telemetry_jsonb::decode_jsonb_shard;
pub use crate::domain::telemetry_jsonb::encode_compressed_jsonb_shard;
pub use crate::domain::telemetry_jsonb::encode_jsonb_shard;
pub use crate::domain::telemetry_jsonb::shard_index_for_id;
pub use crate::domain::telemetry_jsonb::TelemetryShardDescriptor;
pub use crate::domain::telemetry_jsonb::TelemetryShardManifest;
pub use crate::domain::telemetry_projection::{
    ITelemetryProjector, TelemetryEnvelopeProjection, TelemetryProjectionContext,
    TELEMETRY_PROJECTION_SCHEMA,
};
pub use crate::domain::tool_parser::ToolCallArgParser;
pub use crate::domain::turn_receipt::{CommandRunReceipt, FileChangeReceipt, TurnReceipt};
pub use crate::domain::types::{
    canonicalize_provider_id, estimate_messages_tokens, evaluate_tool_posture,
    extract_text_tool_calls, finalize_provider_response, infer_wire_dialect_from_endpoint,
    is_retryable_http_status, lookup_provider_descriptor, resolve_provider_route, AgentConfig,
    ApprovalGateCallback, AuthorizationVerdict, CancellationToken, EngineProgressEvent,
    EngineProgressMetadata, EngineProgressPhase, EngineProgressStatus, EngineTickInput,
    EngineTickOutcome, EngineTickResult, ExecutionAuthorityLevel, ExecutionPosture, GovernedOutput,
    IModelCatalog, IModelTierRecommender, IProviderRouteResolver, ModelCatalogEntry,
    ModelPricingCatalog, MutationTransaction, ParamSchema, ParamType, PostureEvaluation,
    ProviderBillingClass, ProviderChain, ProviderDescriptor, ProviderError, ProviderRequest,
    ProviderResponse, ReasoningEffortLevel, RepoConstitution, RepoConstitutionRule,
    ResolvedProviderRoute, Role, RollbackResult, RoundtripAdapterStats, RoundtripCacheDisposition,
    RoundtripFreshnessPolicy, ScheduledToolCall, SchemaValidationResult, SessionCrashReport,
    SessionDiagnostics, SessionLifecycleStatus, SessionMessage, SkillManifest, TelemetryErrorCode,
    ToolCall, ToolCallFunction, ToolExecutionRecord, ToolSpec, UserApprovalChoice, VfsDiskBaseline,
    VfsFileOverlay, WireDialect, CrashStage, ErrorCodeSource, ErrorSeverity, PROVIDER_DESCRIPTORS,
    derive_turn_diagnostics,
};
