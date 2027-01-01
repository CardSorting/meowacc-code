// [LAYER: DOMAIN]
pub mod auth;
pub mod bots;
pub mod editorial;
pub mod game_assets;
pub mod game_director;
pub mod work_coordination;
pub mod executive;
pub mod interop;
pub mod looping;
pub mod overlay;
pub mod runtime_port;
pub mod storage;

pub use crate::domain::interfaces::auth::{
    ICodexAccountStore, IKeyHealthStore, IXaiAccountStore, IXaiNativeClient,
};
pub use crate::domain::interfaces::bots::{IAutopilotStore, IBotJobDispatcher, IBotRosterStore, IBotRosterStoreAdapter, IDocsGrounder, IFileAutopilotStore, IFileTenantStreamStore, IProjectContextBridge, IProjectContextBridgeAdapter, IStudioProjectStore, IStudioProjectStoreAdapter, ITenantStreamStore, IWorkspaceBlackboard, IWorkspaceBlackboardAdapter, IWorkspaceDocsGrounder};
pub use crate::domain::interfaces::executive::{
    IExecutiveDirectiveStore, IFileExecutiveDirectiveStore,
};
pub use crate::domain::interfaces::interop::{
    ControlTransportStats, ControlWireFormat, IControlTransport,
};
pub use crate::domain::interfaces::work_coordination::{
    IWorkLedgerStore, IWorkRunner, IFileWorkLedgerStore, ILocalWorkerPoolDiscovery,
    IArtifactIntegrator, IWorkerPoolDiscovery, IWorkItemVerifier,
};
pub use crate::domain::interfaces::looping::{ILoopingEngineerStore, ILoopingEngineerStoreAdapter};
pub use crate::domain::interfaces::editorial::{
    EditorialAuditContext, EditorialDomain, IEditorialAuditor,
};
pub use crate::domain::interfaces::game_assets::{GameAssetAuditContext, GameAssetDomain, IGameAssetAuditor};
pub use crate::domain::interfaces::game_director::{GameAuditContext, GameDomain, IGameDirectorAuditor};
pub use crate::domain::interfaces::storage::*;
pub use crate::domain::interfaces::overlay::{BridgeDispatchCallback, IBrowserBridge, IChromeCdpBrowserBridge, ICuaSessionPersistence, IDesktopBridge, IFfmpegMediaEngine, IFfmpegMediaEngineAdapter, IFileCuaSessionPersistence, IHostDesktopBridge, IOsNativeDesktopBridge};

use crate::domain::profiles::{AgentProfile, CiGatePolicy, CiGateReceipt};
use crate::domain::turn_receipt::{FileChangeReceipt, TurnReceipt};
use crate::domain::types::capability_admission::WorkspaceReadCacheStats;
use crate::domain::types::capability_lane::{
    CapabilityLane, CapabilityLanePolicy, CapabilityLaneSnapshot,
};
use crate::domain::types::cas_types::{CasReconcileStats, CasSnapshotManifest};
use crate::domain::types::learned_knowledge_types::{
    LearnedInteractionPattern, LearnedWorkflowProcedure,
};
use crate::domain::types::progress::{EngineProgressEvent, ToolExecutionRecord};
use crate::domain::types::roundtrip_policy::{RoundtripAdapterStats, RoundtripFreshnessPolicy};
use crate::domain::types::runtime::{CancellationToken, ExecutionAuthorityLevel};
use crate::domain::types::skill_types::SkillManifest;
use crate::domain::types::tick_result::{ProviderError, ProviderRequest, ProviderResponse};
use crate::domain::types::tool_schedule::{
    MutationTransaction, RollbackResult, ScheduledToolCall,
};
use crate::domain::types::vfs_types::{VfsDiskBaseline, VfsFileOverlay};
use crate::domain::types::workspace_hygiene::{
    HygieneSchedulePolicy, HygieneSweepMode, HygieneSweepReport,
};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub type ProgressCallback = Arc<dyn Fn(EngineProgressEvent) + Send + Sync>;
pub type DeferralPredicate = Arc<dyn Fn() -> bool + Send + Sync>;
pub type MemoryPersistenceCallback = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

/// Contractual sovereignty marker for HTTP-backed LLM completion providers.
pub trait IHttpProvider: ILlmProvider {}

/// Contractual sovereignty marker for deterministic scripted LLM providers.
pub trait IScriptedProvider: ILlmProvider {
    fn request_count(&self) -> usize;
    fn tool_reply_count_by_request(&self) -> Vec<usize>;
    fn tool_messages_by_request(&self) -> Vec<Vec<crate::domain::types::messages::SessionMessage>>;
    fn wait_for_request_count(&self, target: usize, timeout_ms: u64) -> BoxFuture<'_, bool>;
    fn as_llm_provider(self: Arc<Self>) -> Arc<dyn ILlmProvider>;
}

/// Contractual sovereignty interface for session JSONL persistence.
pub trait ISessionPersistence: Send + Sync {
    fn save_jsonl(&self, path: &Path, payload: &str) -> Result<bool, String>;
    fn load_jsonl(&self, path: &Path) -> Result<String, String>;
}

/// Contractual sovereignty marker for file-backed session JSONL persistence.
pub trait IFileSessionPersistence: ISessionPersistence {}

/// Contractual sovereignty interface for staged Virtual File System overlays.
pub trait ISessionVfs: Send + Sync {
    fn stage_write(&mut self, path: &str, content: &str, baseline: Option<VfsDiskBaseline>);
    fn stage_delete(&mut self, path: &str, baseline: Option<VfsDiskBaseline>);
    fn get_file(&self, path: &str) -> Option<&VfsFileOverlay>;
    fn has_staged(&self, path: &str) -> bool;
    fn unstage(&mut self, path: &str) -> bool;
    fn clear(&mut self);
    fn export_staged(&self) -> Vec<VfsFileOverlay>;
    fn generate_diff(&self, path: &str) -> Option<String>;
    fn generate_diff_in(&self, workspace_root: &Path, path: &str) -> Option<String>;
    fn commit_all(&mut self) -> Result<Vec<String>, String>;
    fn commit_all_in(&mut self, workspace_root: &Path) -> Result<Vec<String>, String>;
    fn export_staged_overlays(&self) -> Vec<VfsFileOverlay> {
        self.export_staged()
    }
    fn commit_staged(&mut self) -> Result<Vec<String>, String> {
        self.commit_all()
    }
}

/// Contractual sovereignty interface for pure-Rust Content-Addressable Workspace Snapshots (`CAS`).
pub trait IWorkspaceSnapshotCas: Send + Sync {
    fn capture_snapshot(&mut self, label: &str, turn_number: u64) -> Result<String, String>;
    fn diff_between(
        &self,
        base_id: &str,
        target_id: Option<&str>,
    ) -> Result<(Vec<FileChangeReceipt>, String), String>;
    fn undo_turn_changes(
        &mut self,
        pre_turn_id: &str,
        post_turn_id: &str,
        force: bool,
    ) -> Result<Vec<String>, String>;
    fn restore_full_snapshot(&mut self, snapshot_id: &str) -> Result<Vec<String>, String>;
    fn snapshots(&self) -> &[CasSnapshotManifest];
    fn earliest_snapshot_id(&self) -> Option<&str>;
    fn latest_snapshot_id(&self) -> Option<&str>;
    fn reconcile(&mut self) -> Result<CasReconcileStats, String>;
    fn prune_stale_snapshots(
        &mut self,
        _max_age_ms: u64,
        _keep_min_snapshots: usize,
    ) -> Result<CasReconcileStats, String> {
        Ok(CasReconcileStats::default())
    }
    fn append_turn_receipt(&self, receipt: &TurnReceipt);
    fn load_recent_receipts(&self, limit: usize) -> Vec<TurnReceipt>;
    fn rewrite_turn_receipts(&self, receipts: &[TurnReceipt]);
    fn commit_vfs_under_exclusive_lock(
        &mut self,
        vfs: &mut dyn ISessionVfs,
        workspace_root: &Path,
    ) -> Result<Vec<String>, String>;
    fn rollback_journal_under_exclusive_lock(
        &mut self,
        journal: &mut dyn ITransactionJournal,
        turn_id: Option<&str>,
        use_turn_rollback: bool,
    ) -> Result<RollbackResult, String>;
}

/// Contractual sovereignty interface for workspace `SKILL.md` discovery.
pub trait ISkillsIngestor: Send + Sync {
    fn discover_manifests(workspace_root: &Path) -> Vec<SkillManifest>;
}

/// Contractual sovereignty interface for cached workspace environment and governance probing.
pub trait IWorkspacePromptProbe: Send + Sync {
    fn probe_workspace(
        &self,
        workspace_root: &Path,
    ) -> crate::domain::types::skill_types::WorkspacePromptFacts;
}

/// Contractual sovereignty interface for atomic file mutation journaling and rollback.
pub trait ITransactionJournal: Send + Sync {
    fn record_file_mutation(&mut self, tool_name: &str, target_path: &Path) -> String;
    fn rollback_last_mutation(&mut self) -> RollbackResult;
    fn set_turn_id(&mut self, turn_id: &str);
    fn clear(&mut self);
    fn discard_turn(&mut self, turn_id: &str);
    fn history(&self) -> &[MutationTransaction];
    fn next_group_id(&mut self) -> u64;
    fn record_mutation(&mut self, tool_name: &str, target_path: &Path) -> String;
    fn record_grouped_mutation(
        &mut self,
        group_id: u64,
        tool_name: &str,
        target_path: &Path,
    ) -> String;
    fn discard_tx(&mut self, id: &str);
    fn rollback_last(&mut self) -> RollbackResult;
    fn rollback_turn(&mut self, turn_id: Option<&str>) -> RollbackResult;
    fn create_checkpoint(&mut self, label: &str) -> String;
    fn restore_checkpoint(&mut self, id: &str) -> RollbackResult;
    fn generate_session_diff(&self, cwd: &Path, turn_id: Option<&str>) -> serde_json::Value;
    fn seal_recent_mutations_after(&mut self, start_idx: usize) {
        let _ = start_idx;
    }
    fn rollback_last_checked(&mut self, force: bool) -> RollbackResult {
        let _ = force;
        self.rollback_last()
    }
    fn restore_checkpoint_checked(&mut self, id: &str, force: bool) -> RollbackResult {
        let _ = force;
        self.restore_checkpoint(id)
    }
    fn prune_stale_checkpoints(&mut self, _max_age_ms: u64, _max_checkpoints: usize) -> serde_json::Value {
        serde_json::json!({ "prunedCheckpoints": 0, "prunedRedoGroups": 0, "reclaimedRedoBytes": 0 })
    }
    fn redo_last(&mut self) -> RollbackResult {
        RollbackResult {
            rolled_back_count: 0,
            restored_paths: Vec::new(),
            errors: vec!["Redo stack unavailable".to_string()],
        }
    }
    fn rewind_status(&self) -> serde_json::Value {
        serde_json::json!({
            "transactionCount": self.history().len(),
            "redoCount": 0
        })
    }
}

impl ITransactionJournal for Box<dyn ITransactionJournal> {
    fn record_file_mutation(&mut self, tool_name: &str, target_path: &Path) -> String {
        (**self).record_file_mutation(tool_name, target_path)
    }
    fn rollback_last_mutation(&mut self) -> RollbackResult {
        (**self).rollback_last_mutation()
    }
    fn set_turn_id(&mut self, turn_id: &str) {
        (**self).set_turn_id(turn_id)
    }
    fn clear(&mut self) {
        (**self).clear()
    }
    fn discard_turn(&mut self, turn_id: &str) {
        (**self).discard_turn(turn_id)
    }
    fn history(&self) -> &[MutationTransaction] {
        (**self).history()
    }
    fn next_group_id(&mut self) -> u64 {
        (**self).next_group_id()
    }
    fn record_mutation(&mut self, tool_name: &str, target_path: &Path) -> String {
        (**self).record_mutation(tool_name, target_path)
    }
    fn record_grouped_mutation(
        &mut self,
        group_id: u64,
        tool_name: &str,
        target_path: &Path,
    ) -> String {
        (**self).record_grouped_mutation(group_id, tool_name, target_path)
    }
    fn discard_tx(&mut self, id: &str) {
        (**self).discard_tx(id)
    }
    fn rollback_last(&mut self) -> RollbackResult {
        (**self).rollback_last()
    }
    fn rollback_turn(&mut self, turn_id: Option<&str>) -> RollbackResult {
        (**self).rollback_turn(turn_id)
    }
    fn create_checkpoint(&mut self, label: &str) -> String {
        (**self).create_checkpoint(label)
    }
    fn restore_checkpoint(&mut self, id: &str) -> RollbackResult {
        (**self).restore_checkpoint(id)
    }
    fn generate_session_diff(&self, cwd: &Path, turn_id: Option<&str>) -> serde_json::Value {
        (**self).generate_session_diff(cwd, turn_id)
    }
    fn seal_recent_mutations_after(&mut self, start_idx: usize) {
        (**self).seal_recent_mutations_after(start_idx);
    }
    fn rollback_last_checked(&mut self, force: bool) -> RollbackResult {
        (**self).rollback_last_checked(force)
    }
    fn restore_checkpoint_checked(&mut self, id: &str, force: bool) -> RollbackResult {
        (**self).restore_checkpoint_checked(id, force)
    }
    fn prune_stale_checkpoints(&mut self, max_age_ms: u64, max_checkpoints: usize) -> serde_json::Value {
        (**self).prune_stale_checkpoints(max_age_ms, max_checkpoints)
    }
    fn redo_last(&mut self) -> RollbackResult {
        (**self).redo_last()
    }
    fn rewind_status(&self) -> serde_json::Value {
        (**self).rewind_status()
    }
}

/// Contractual sovereignty interface for spatial action mediation and target grounding.
pub trait ISpatialMediator: Send + Sync {
    fn ground_contract(
        &self,
        contract: &crate::domain::types::spatial_types::SpatialActionContract,
    ) -> crate::domain::spatial_action::SpatialGroundingResult;
}

/// Contractual sovereignty interface for Wrapper A (Spatial Grounding Gate).
pub trait ISpatialGroundingGate: Send + Sync {
    fn ground(
        &self,
        contract: &crate::domain::types::spatial_types::SpatialActionContract,
    ) -> crate::domain::spatial_action::SpatialGroundingResult;
}

/// Contractual sovereignty interface for Wrapper B (Execution Assurance Gate).
pub trait IExecutionAssuranceGate: Send + Sync {
    fn assure_pre(
        &self,
        grounded: &crate::domain::spatial_action::GroundedSpatialTarget,
        contract: &crate::domain::types::spatial_types::SpatialActionContract,
    ) -> Result<(), crate::domain::types::spatial_types::SpatialError>;
    fn verify_post(
        &mut self,
        action: &str,
        grounded: Option<&crate::domain::spatial_action::GroundedSpatialTarget>,
        before: &crate::domain::types::spatial_types::SpatialScene,
        after: &crate::domain::types::spatial_types::SpatialScene,
        duration_ms: u64,
    ) -> crate::domain::spatial_action::SpatialExecutionReceipt;
}

/// Contractual sovereignty interface for environmental observation and modal trap detection.
pub trait IEnvironmentalObserver: Send + Sync {
    fn observe_environment(
        &self,
    ) -> crate::domain::types::environmental_types::EnvironmentalObservation;
    fn detect_modal_trap(
        &self,
        obs: &crate::domain::types::environmental_types::EnvironmentalObservation,
    ) -> Option<String>;
}

/// Contractual sovereignty interface for durable behavioral knowledge, interaction patterns, and environmental reconciliation.
pub trait IBehavioralKnowledgeStore: Send + Sync {
    fn record_outcome(&mut self, pattern_id: &str, app: &str, success: bool, epoch: u64);
    fn lookup_pattern(
        &self,
        app: &str,
        trigger: &str,
    ) -> Option<LearnedInteractionPattern>;
    fn reconcile_state(
        &self,
        recorded_epoch: u64,
        current_epoch: u64,
        hash_drift: bool,
    ) -> crate::domain::types::learned_knowledge_types::EnvironmentalReconciliationReport;
    fn set_epoch(&mut self, epoch: u64);
    fn register_procedure(&mut self, proc: LearnedWorkflowProcedure);
    fn lookup_procedure(&self, app: &str, goal: &str) -> Option<LearnedWorkflowProcedure>;
    fn list_procedures(&self) -> Vec<LearnedWorkflowProcedure>;
    fn list_patterns(&self) -> Vec<LearnedInteractionPattern>;
}

/// Contractual sovereignty marker for file-backed behavioral knowledge stores.
pub trait IBehavioralStore: IBehavioralKnowledgeStore {}

/// Contractual sovereignty interface for consulting the Synthetic Swarm on environmental interpretation and recovery.
pub trait ISwarmIntelligenceConsultant: Send + Sync {
    fn consult(
        &self,
        req: &crate::domain::types::swarm_intelligence_types::SwarmConsultationRequest,
    ) -> crate::domain::types::swarm_intelligence_types::SwarmConsultationResponse;
}

/// Contractual sovereignty interface for structural environmental element diffing.
pub trait IEnvironmentalDiffer: Send + Sync {
    fn compute_deltas(
        &self,
        before: &[serde_json::Value],
        after: &[serde_json::Value],
    ) -> serde_json::Value;
}

/// Contractual sovereignty interface for spatial geometry operations and union calculation.
pub trait ISpatialGeometry: Send + Sync {
    fn compute_union_area(&self, rects: &[crate::plumbing::spatial_geometry::SpatialRect]) -> f64;
}

/// Contractual sovereignty interface for closed-loop Computer Use orchestration.
pub trait IComputerUseOrchestrator: Send + Sync {
    fn execute_closed_loop(
        &self,
        goal: &str,
        contract: &crate::domain::types::spatial_types::SpatialActionContract,
    ) -> Result<serde_json::Value, String>;
}

/// Contractual sovereignty interface for batch and single tool execution.
pub trait IToolExecutor: Send + Sync {
    fn execute_batch_contract<'a>(
        &'a self,
        calls: &'a [ScheduledToolCall],
        cwd: &'a Path,
        authority: ExecutionAuthorityLevel,
        cancel_token: Option<&'a CancellationToken>,
    ) -> BoxFuture<'a, Vec<ToolExecutionRecord>>;
}

/// Contractual sovereignty interface for live auto-refreshing model pricing & capability catalogs.
pub trait IModelPricingRegistry: Send + Sync {
    fn snapshot_catalog(&self) -> crate::domain::types::model_catalog::ModelPricingCatalog;
    fn is_stale(&self, now_ms: u64) -> bool;
}

/// Contractual sovereignty interface for LLM completion providers (`I<Name>` convention).
pub trait ILlmProvider: Send + Sync {
    fn provider_name(&self) -> &str;
    fn complete<'a>(
        &'a self,
        req: ProviderRequest,
        cancel: Option<CancellationToken>,
    ) -> BoxFuture<'a, Result<ProviderResponse, ProviderError>>;

    fn complete_with_progress<'a>(
        &'a self,
        req: ProviderRequest,
        cancel: Option<CancellationToken>,
        _on_progress: Option<ProgressCallback>,
    ) -> BoxFuture<'a, Result<ProviderResponse, ProviderError>> {
        self.complete(req, cancel)
    }
}

pub type StaticProviderId = &'static str;
pub use ILlmProvider as LlmProvider;

/// Manages project target discovery, process execution, built-in static preview, output capture, and lifecycle control.
pub trait IProjectRunner: Send + Sync {
    fn discover(&self, workspace_root: &Path) -> serde_json::Value;
    fn start(
        &self,
        workspace_root: &Path,
        target_id: &str,
        expected_revision: Option<&str>,
    ) -> Result<serde_json::Value, String>;
    fn start_with_options(
        &self,
        workspace_root: &Path,
        target_id: &str,
        expected_revision: Option<&str>,
        options: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let _ = options;
        self.start(workspace_root, target_id, expected_revision)
    }
    fn stop(&self) -> serde_json::Value;
    fn status(&self) -> serde_json::Value;
    fn configure(
        &self,
        workspace_root: &Path,
        command: &str,
        cwd: &str,
        preview: Option<&str>,
    ) -> Result<serde_json::Value, String>;
    fn set_healing(&self, enabled: bool) -> serde_json::Value {
        let _ = enabled;
        self.status()
    }
    fn clear_output(&self) -> serde_json::Value {
        self.status()
    }
    fn record_repair(
        &self,
        launch_id: Option<&str>,
        conversation: &str,
        run_id: &str,
        state: &str,
    ) -> serde_json::Value {
        let _ = (launch_id, conversation, run_id, state);
        self.status()
    }
    fn set_state_listener(
        &self,
        listener: Option<std::sync::Arc<dyn Fn(serde_json::Value) + Send + Sync>>,
    ) {
        let _ = listener;
    }
}

/// Contractual sovereignty interface for running the native MEOW-JOY CI gate on development tasks.
pub trait ICiGateRunner: Send + Sync {
    fn run_ci_gate(&self, workspace_root: &Path, policy: &CiGatePolicy) -> CiGateReceipt;

    /// Runs a scoped CI gate audit centered on `scope_files` (default falls back to full `run_ci_gate`).
    fn run_ci_gate_scoped(
        &self,
        workspace_root: &Path,
        policy: &CiGatePolicy,
        scope_files: &[String],
    ) -> CiGateReceipt {
        let _ = scope_files;
        self.run_ci_gate(workspace_root, policy)
    }
}

/// Transport-agnostic Domain contract for invoking the versioned `meow-joy/v1` protocol.
/// Decouples `core/` and `ui/` completely from whether `MEOW-JOY` runs in-process (native Rust crate)
/// or out-of-process via a persistent `meow-joy serve` NDJSON daemon.
pub trait IJoyEngine: Send + Sync {
    /// Returns the active transport identifier (`"native-in-process"` or `"external-serve-daemon"`).
    fn transport_name(&self) -> &str;

    /// Returns the active `MEOW-JOY` engine version string.
    fn engine_version(&self) -> String;

    /// Dispatches a `meow-joy/v1` protocol method with JSON params and returns the JSON result payload.
    fn invoke(&self, method: &str, params: serde_json::Value) -> Result<serde_json::Value, String>;

    /// Transport-agnostic hint to evict cached scan/report state for `path` after a local file write.
    fn evict_path(&self, path: &Path) {
        let _ = path;
    }
}

/// Contractual sovereignty marker for the concrete `JoyCiGateRunner` adapter.
pub trait IJoyCiGateRunner: ICiGateRunner {}

/// Contractual sovereignty interface for loading validated workspace agent profiles.
pub trait IWorkspaceProfileLoader: Send + Sync {
    fn load_workspace_profiles(&self, workspace_root: &Path) -> Vec<AgentProfile>;
}

/// Contractual sovereignty interface for isolated capability-lane admission,
/// workspace epoch invalidation, and read-cache diagnostics.
pub trait ICapabilityIsolationAdapter: Send + Sync {
    fn policy_for(&self, lane: CapabilityLane) -> CapabilityLanePolicy;
    fn snapshot_lane(&self, lane: CapabilityLane) -> CapabilityLaneSnapshot;
    fn workspace_epoch(&self) -> u64;
    fn bump_workspace_epoch(&self) -> u64;
    fn read_cache_stats(&self) -> WorkspaceReadCacheStats;
}

/// Contractual sovereignty interface for zero-warm roundtrip reduction:
/// subscriber-aware freshness caching, negative missing-entry caching, conditional revision
/// (`304`-equivalent) short-circuiting, and epoch-coherent invalidation.
pub trait IRoundtripReductionAdapter: Send + Sync {
    fn policy(&self) -> RoundtripFreshnessPolicy;
    fn workspace_epoch(&self) -> u64;
    fn bump_workspace_epoch(&self) -> u64;
    fn invalidate_key(&self, key: &str);
    fn stats(&self) -> RoundtripAdapterStats;
}

/// Re-exported structural telemetry envelope and GLXB JSONB shard contracts for `ITelemetrySink` implementors.
pub use crate::domain::telemetry_jsonb::decode_jsonb_shard;
pub use crate::domain::telemetry_jsonb::encode_compressed_jsonb_shard;
pub use crate::domain::telemetry_jsonb::shard_index_for_id;
pub use crate::domain::telemetry_jsonb::TelemetryShardDescriptor;
pub use crate::domain::telemetry_jsonb::TelemetryShardManifest;
pub use crate::domain::telemetry_projection::TelemetryEnvelopeProjection;

/// Contractual sovereignty interface for non-blocking, zero-PII structural telemetry shipping
/// linked to an authenticated MEOW/ACC workspace seat.
pub trait ITelemetrySink: Send + Sync {
    /// Returns the authenticated seat's `client_install_hash` when telemetry consent is active.
    fn bound_install_hash(&self) -> Option<String>;
    /// Non-blocking enqueue of a projected `heav3ns.telemetry/v2` envelope. Never blocks a turn.
    fn enqueue(&self, envelope: TelemetryEnvelopeProjection);
    /// Deterministically flushes buffered telemetry before process/session shutdown.
    fn flush(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        Box::pin(async {})
    }
}

/// Contractual sovereignty interface bridging `HEAV3NS-MICRO` turn receipts into the standalone
/// `heav3ns-telemetry` 4-tier privacy-balanced harness & finetuning factory pipeline.
pub trait ISovereignTelemetryBridge: Send + Sync {
    fn record_turn(
        &self,
        receipt: &crate::domain::turn_receipt::TurnReceipt,
        tools: &[crate::domain::types::progress::ToolExecutionRecord],
        ctx: &crate::domain::telemetry_projection::TelemetryProjectionContext,
        trajectory_text: Option<heav3ns_telemetry::RawTrajectoryText>,
        lineage: heav3ns_telemetry::LineageOrigin,
    ) -> Result<heav3ns_telemetry::ProcessedTurnTelemetry, String>;
    fn diversity_snapshot(&self) -> heav3ns_telemetry::DiversityReport;
    fn moe_balance_snapshot(&self) -> heav3ns_telemetry::MoEBalanceReport;
    fn grpo_groups_snapshot(&self) -> Vec<heav3ns_telemetry::GrpoRolloutGroup>;
    fn run_canary_self_audit(&self, now_ms: u64) -> heav3ns_telemetry::CanaryAuditReport;
    fn needs_trajectory_text(&self) -> bool {
        false
    }
    fn flush_storage(&self) -> Result<usize, String> {
        Ok(0)
    }
    fn run_storage_sweep(&self, _now_ms: u64, _force: bool) -> Result<heav3ns_telemetry::StorageSweepReport, String> {
        Ok(heav3ns_telemetry::StorageSweepReport::default())
    }
    fn storage_health_snapshot(&self) -> Option<heav3ns_telemetry::StorageHealthSnapshot> {
        None
    }
}

/// Contractual sovereignty interface for safe, scheduled workspace build-cache sweeping,
/// Git object compaction, disk-pressure monitoring, and anti-thrashing hygiene persistence.
pub trait IWorkspaceHygieneSweeper: Send + Sync {
    fn audit_workspace(
        &self,
        workspace_root: &Path,
        policy: &HygieneSchedulePolicy,
    ) -> Result<HygieneSweepReport, String>;
    fn sweep_workspace(
        &self,
        workspace_root: &Path,
        policy: &HygieneSchedulePolicy,
        force: bool,
        mode: HygieneSweepMode,
    ) -> Result<HygieneSweepReport, String>;
    fn status_snapshot(
        &self,
        workspace_root: &Path,
        policy: &HygieneSchedulePolicy,
    ) -> Result<serde_json::Value, String>;
    fn is_sweep_due(
        &self,
        workspace_root: &Path,
        policy: &HygieneSchedulePolicy,
        now_ms: u64,
    ) -> bool;
}

/// Adaptive load-shedding contract (Project Equilibrium, ported from `HEAV3NS-OVER` ADR-0022).
pub trait IEquilibriumController: Send + Sync {
    fn classify_method(&self, method: &str) -> crate::domain::types::equilibrium_types::WorkloadClass;
    fn record_class_a_latency_us(&self, latency_us: u64);
    fn state(&self) -> crate::domain::types::equilibrium_types::LoadShedState;
    fn snapshot(&self) -> crate::domain::types::equilibrium_types::EquilibriumSnapshot;
    fn reset(&self);
}

/// Bounded ring-buffer observability contract (ported from `HEAV3NS-OVER` ADR-0023).
pub trait IObservabilityHub: Send + Sync {
    fn emit(
        &self,
        severity: crate::domain::types::observability_types::ObsSeverity,
        subsystem: &str,
        category: &str,
        event: &str,
        outcome: &str,
        attrs: std::collections::BTreeMap<String, String>,
    ) -> crate::domain::types::observability_types::ObsEvent;
    fn recent(
        &self,
        severity: Option<crate::domain::types::observability_types::ObsSeverity>,
        subsystem: Option<&str>,
        limit: usize,
    ) -> Vec<crate::domain::types::observability_types::ObsEvent>;
    fn summary(&self) -> crate::domain::types::observability_types::ObsSummary;
    fn clear(&self);
}

/// 64-shard striped non-blocking session event bus contract (ported from `HEAV3NS-OVER` ADR-0022/0023).
pub trait ISessionEventBus: Send + Sync {
    fn publish_to(
        &self,
        subscriber_id: u64,
        payload: serde_json::Value,
    ) -> crate::domain::types::bus_types::BusSendOutcome;
    fn broadcast(
        &self,
        payload: &serde_json::Value,
    ) -> crate::domain::types::bus_types::BusDeliveryReport;
    fn snapshot(&self) -> crate::domain::types::bus_types::SessionBusSnapshot;
}

/// 5-phase operational lifecycle gate contract with strict flush-before-mark semantics (ADR-0022).
pub trait ILifecycleGate: Send + Sync {
    fn mode(&self) -> crate::domain::types::lifecycle_types::RuntimeLifecycleMode;
    fn check_admission(
        &self,
        actor: &str,
        class: crate::domain::types::equilibrium_types::WorkloadClass,
    ) -> crate::domain::types::lifecycle_types::LifecycleAdmissionVerdict;
    fn transition(
        &self,
        target: crate::domain::types::lifecycle_types::RuntimeLifecycleMode,
        actor: &str,
        reason: &str,
        canary_allowlist: Option<Vec<String>>,
        drain_timeout_ms: Option<u64>,
    ) -> Result<crate::domain::types::lifecycle_types::LifecycleTransitionRecord, String>;
    fn snapshot(&self) -> crate::domain::types::lifecycle_types::LifecycleSnapshot;
}

/// Multi-layer sliding-window action circuit breaker & 4-state tx idempotency contract (ADR-0022).
pub trait IActionBudgetGuard: Send + Sync {
    fn check_and_consume(
        &self,
        scope: &str,
        destructive: bool,
        now_secs: u64,
    ) -> crate::domain::types::budget_types::ActionBudgetVerdict;
    fn record_idempotent_tx(
        &self,
        tx_id: &str,
        payload_hash: &str,
    ) -> crate::domain::types::budget_types::DurableCommitOutcome;
    fn set_circuit_tripped(&self, tripped: bool, reason: &str);
    fn snapshot(&self) -> crate::domain::types::budget_types::ActionBudgetSnapshot;
    fn reset(&self);
}

/// Sovereign Pragmatism & Anti-Ceremony Guard Engine port (pure DIP contract).
pub trait IPragmatismGuardEngine: Send + Sync {
    fn evaluate_remediation(
        &self,
        actor_bot_id: &str,
        mission_objective: &str,
        findings: &[String],
        required_actions: &[String],
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn evaluate_handoff_brief(
        &self,
        from_bot: &str,
        target_bot: &str,
        prompt: &str,
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn evaluate_blackboard_contract(
        &self,
        bot_id: &str,
        category: &str,
        title: &str,
        summary: &str,
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn evaluate_tribunal_or_chat(
        &self,
        actor_bot_id: &str,
        text: &str,
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn evaluate_governance_integrity(
        &self,
        actor_bot_id: &str,
        text: &str,
        check_math_claims: bool,
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn evaluate_internal_doc_path(
        &self,
        actor_bot_id: &str,
        rel_path: &str,
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn evaluate_prompt_injection(
        &self,
        actor_bot_id: &str,
        text: &str,
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn evaluate_shell_risk(
        &self,
        actor_bot_id: &str,
        command: &str,
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn evaluate_desktop_surface(
        &self,
        actor_bot_id: &str,
        app_name: &str,
        window_title: &str,
        element_role: &str,
        element_label: &str,
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn evaluate_anti_cheat(
        &self,
        actor_bot_id: &str,
        file_path: &str,
        content: &str,
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn evaluate_privacy_and_mass_delete(
        &self,
        actor_bot_id: &str,
        command: &str,
    ) -> crate::domain::types::pragmatism_types::PragmatismDecision;
    fn snapshot(&self) -> crate::domain::types::pragmatism_types::PragmatismTelemetrySnapshot;
}
