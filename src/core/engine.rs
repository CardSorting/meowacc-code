// [LAYER: CORE]
use crate::core::action_budget_guard::ActionBudgetGuard;
use crate::core::autopilot_orchestrator::AutopilotOrchestrator;
use crate::core::bot_dispatcher::BotJobDispatcher;
use crate::core::looping_evolution::LoopingEngineerEngine;
use crate::core::equilibrium_controller::EquilibriumController;
use crate::core::hygiene_scheduler::WorkspaceHygieneScheduler;
use crate::core::lifecycle_gate::RuntimeLifecycleGate;
use crate::core::observability_hub::ObservabilityHub;
use crate::core::request_queue::RuntimeRequestQueue;
use crate::core::session_store::{SessionCompactor, SessionStore};
use crate::core::striped_session_bus::StripedSessionBus;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::compaction::CompactionPolicy;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::{
    IActionEventJournal, IBotContextPoolStore, IBotRosterStore, ICiGateRunner,
    IEquilibriumController, IFfmpegMediaEngine, IJobQueue, IJoyEngine, ILifecycleGate,
    ILlmProvider, ISessionVfs, ISovereignTelemetryBridge, IStorageDrManager, ITelemetrySink,
    IWorkspaceBlackboard, IWorkspaceSnapshotCas,
};
use crate::domain::memory::{GameStateSnapshot, MemoryStore};
use crate::domain::prefix_and_manifest::{
    format_append_only_context_update, PrefixStabilityTracker,
};
use crate::domain::pricing_and_taxonomy::ProviderTokenUsage;
use crate::domain::profiles::AgentProfile;
use crate::domain::turn_receipt::TurnReceipt;
use crate::domain::types::equilibrium_types::WorkloadClass;
use crate::domain::types::meowacc_types::NativeClientPermissions;
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::observability_types::ObsSeverity;
use crate::domain::types::progress::{
    EngineProgressMetadata, EngineProgressPhase, EngineProgressStatus, ToolExecutionRecord,
};
use crate::domain::types::runtime::{
    AgentConfig, EngineTickInput, EngineTickOutcome, ExecutionAuthorityLevel, ExecutionPosture,
};
use crate::domain::types::tick_result::EngineTickResult;
use crate::plumbing::hash_and_math::{fnv1a_32, now_ms};
use crate::plumbing::liveness_guard::DecisionLivenessGuard;
use crate::plumbing::sequence_guard::ActionSequenceGuard;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Hard capacity bounds for in-memory engine history rings (`MEOW96 Law IV`).
pub const MAX_ENGINE_IN_MEMORY_SNAPSHOTS: usize = 256;
pub const MAX_ENGINE_TURN_RECEIPTS: usize = 128;

/// Computes the content-addressed deterministic revision of a workspace tree.
pub fn compute_workspace_revision(root: &Path) -> String {
    core_runtime().workspace_revision(root)
}

/// Core Agent Engine orchestrating turns, KV-pinned prefix stability, posture gates, CAS receipts, and swarms.
pub struct AgentEngine {
    pub(crate) workspace_root: PathBuf,
    pub(crate) config: Mutex<AgentConfig>,
    pub(crate) session: Mutex<SessionStore>,
    pub(crate) vfs: Mutex<Box<dyn ISessionVfs>>,
    pub(crate) memory: Arc<Mutex<MemoryStore>>,
    pub(crate) compactor: SessionCompactor,
    pub(crate) tools: Arc<ToolRegistry>,
    pub(crate) provider: Mutex<Arc<dyn ILlmProvider>>,
    pub(crate) queue: Arc<RuntimeRequestQueue>,
    pub(crate) snapshots: Mutex<Vec<GameStateSnapshot>>,
    pub(crate) snapshot_cas_map: Mutex<BTreeMap<usize, String>>,
    pub(crate) cas: Arc<Mutex<Box<dyn IWorkspaceSnapshotCas>>>,
    pub(crate) prefix_tracker: Mutex<PrefixStabilityTracker>,
    pub(crate) pinned_system_prompt: Mutex<Option<String>>,
    pub(crate) last_prefix_status: Mutex<String>,
    pub(crate) active_posture: Mutex<Option<ExecutionPosture>>,
    pub(crate) active_profile: Mutex<AgentProfile>,
    pub(crate) profile_explicitly_selected: AtomicBool,
    pub(crate) ci_gate_runner: Arc<dyn ICiGateRunner>,
    pub(crate) has_custom_ci_gate: bool,
    pub(crate) turn_receipts: Mutex<Vec<TurnReceipt>>,
    pub(crate) frame_counter: AtomicU64,
    pub(crate) event_seq: AtomicU64,
    pub(crate) prompt_cache_key: Mutex<String>,
    /// Monotonic per-session clock `(started_at_ms, last_turn_ended_ms, active_ms, idle_ms)`.
    pub(crate) session_clock: Mutex<(u64, u64, u64, u64)>,
    pub(crate) forbid_swarm_delegation: bool,
    pub(crate) telemetry_sink: Mutex<Option<Arc<dyn ITelemetrySink>>>,
    pub(crate) sovereign_telemetry: Mutex<Option<Arc<dyn ISovereignTelemetryBridge>>>,
    pub(crate) hygiene: Arc<WorkspaceHygieneScheduler>,
    pub(crate) joy_engine: Mutex<Arc<dyn IJoyEngine>>,
    pub(crate) equilibrium: Arc<EquilibriumController>,
    pub(crate) lifecycle_gate: Arc<RuntimeLifecycleGate>,
    pub(crate) session_bus: Arc<StripedSessionBus>,
    pub(crate) observability: Arc<ObservabilityHub>,
    pub(crate) liveness_guard: Mutex<DecisionLivenessGuard>,
    pub(crate) action_budget: Arc<ActionBudgetGuard>,
    pub(crate) action_sequence_guard: Mutex<ActionSequenceGuard>,
    pub(crate) action_journal: Arc<dyn IActionEventJournal>,
    pub(crate) storage_dr: Arc<dyn IStorageDrManager>,
    pub(crate) job_queue: Arc<dyn IJobQueue>,
    pub(crate) bot_roster: Arc<dyn IBotRosterStore>,
    pub(crate) studio_projects: Arc<dyn crate::domain::interfaces::IStudioProjectStore>,
    pub(crate) project_bridge: Arc<dyn crate::domain::interfaces::IProjectContextBridge>,
    pub(crate) context_scope: crate::domain::types::context_bridge_types::ContextScope,
    pub(crate) last_bridge_epoch: AtomicU64,
    pub(crate) last_cua_bridge_epoch: AtomicU64,
    pub(crate) bot_dispatcher: Arc<BotJobDispatcher>,
    pub(crate) blackboard: Arc<dyn IWorkspaceBlackboard>,
    pub(crate) autopilot: Arc<AutopilotOrchestrator>,
    pub(crate) context_pool: Arc<dyn IBotContextPoolStore>,
    pub(crate) looping_engineer: Arc<LoopingEngineerEngine>,
    pub(crate) work_coordinator: Arc<crate::core::work_dag_coordinator::WorkDagCoordinator>,
    pub(crate) bot_id: String,
    pub(crate) last_blackboard_epoch: AtomicU64,
    pub(crate) ffmpeg_media: Arc<dyn IFfmpegMediaEngine>,
    pub(crate) journal_seq: AtomicU64,
    pub(crate) entitled_permissions: Mutex<Option<NativeClientPermissions>>,
    pub(crate) failover_state: Arc<crate::core::provider_failover_ops::ProviderFailoverBudgetState>,
}

impl AgentEngine {
    /// Enforces hard capacity caps across in-memory snapshots, CAS mappings, and turn receipts
    /// (`MEOW96 Law IV`: zero unbounded runtime history rings).
    pub fn enforce_history_bounds(&self) {
        let mut snaps = self.snapshots.lock().unwrap_or_else(|e| e.into_inner());
        if snaps.len() > MAX_ENGINE_IN_MEMORY_SNAPSHOTS {
            let excess = snaps.len() - MAX_ENGINE_IN_MEMORY_SNAPSHOTS;
            snaps.drain(0..excess);
            let mut cas_map = self
                .snapshot_cas_map
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let shifted: BTreeMap<usize, String> = cas_map
                .iter()
                .filter_map(|(&k, v)| k.checked_sub(excess).map(|nk| (nk, v.clone())))
                .collect();
            *cas_map = shifted;
        }
        drop(snaps);
        let mut receipts = self.turn_receipts.lock().unwrap_or_else(|e| e.into_inner());
        if receipts.len() > MAX_ENGINE_TURN_RECEIPTS {
            let excess = receipts.len() - MAX_ENGINE_TURN_RECEIPTS;
            receipts.drain(0..excess);
        }
    }

    pub async fn tick(&self, mut input: EngineTickInput) -> EngineTickResult {
        let started_ms = now_ms();
        let frame_index = self.frame_counter.fetch_add(1, Ordering::Relaxed) + 1;
        // G179: Fail-closed tenant identity verification before executing any turn.
        if let Err(id_err) = self.bot_dispatcher.stream_guard().assert_engine_tenant_identity(
            &self.bot_id,
            &self.bot_id,
            &self.tools.bot_owner_id(),
        ) {
            let active_model = self
                .config
                .lock()
                .map(|c| c.model_name.clone())
                .unwrap_or_default();
            return EngineTickResult {
                frame_index,
                outcome: EngineTickOutcome::Failed,
                active_model,
                is_fallback_model: false,
                is_slash_command: false,
                composed_prompt: input.prompt,
                response: id_err,
                tool_results: Vec::new(),
                safe_to_retry: Some(false),
                duration_ms: now_ms().saturating_sub(started_ms),
                receipt: None,
            };
        }
        let turn_activity_id = format!("turn-{frame_index}");
        let cfg = self
            .config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let authority = input
            .execution_authority
            .unwrap_or(ExecutionAuthorityLevel::Autonomous);
        let effective_posture = if let Some(p) = input.posture {
            p
        } else if let Some(explicit) = *self
            .active_posture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
        {
            explicit
        } else {
            match authority {
                ExecutionAuthorityLevel::Strict | ExecutionAuthorityLevel::Interactive => {
                    ExecutionPosture::Ask
                }
                ExecutionAuthorityLevel::Balanced => ExecutionPosture::AcceptEdits,
                ExecutionAuthorityLevel::HighThroughput | ExecutionAuthorityLevel::Autonomous => {
                    ExecutionPosture::AutoReview
                }
            }
        };

        let is_control_slash = {
            let trimmed = input.prompt.trim_start();
            trimmed.starts_with('/')
                && matches!(
                    trimmed.split_whitespace().next().unwrap_or(""),
                    "/status"
                        | "/help"
                        | "/cancel"
                        | "/clear"
                        | "/compact"
                        | "/joy"
                        | "/pressure"
                        | "/majo"
                        | "/doctor"
                        | "/skills"
                        | "/resilience"
                        | "/health"
                )
        };
        if !is_control_slash {
            let owner = self.tools.bot_owner_id();
            let sess_id = self
                .session
                .lock()
                .map(|s| s.session_id.clone())
                .unwrap_or_else(|_| "default".to_string());
            self.tools.set_active_session_id(&sess_id);
            crate::core::xai_tools::record_session_active_model(&sess_id, &self.config_snapshot().model_name);
            let (sanitized_prompt, _vaulted) = self
                .tools
                .agent_keychain
                .vault_pasted_secrets(&input.prompt, &owner, &sess_id);
            input.prompt = sanitized_prompt;
            self.tools
                .titan_firewall
                .padded_rooms()
                .record_user_intent(&owner, &input.prompt);
        }
        let workload_class = if is_control_slash {
            WorkloadClass::ClassACritical
        } else {
            WorkloadClass::ClassCBackground
        };

        // 1. Live Operational Lifecycle Gate (ADR-0022): Class A critical slash commands bypass
        //    Draining/Maintenance; Class C background turns defer cleanly with retry guidance.
        let lifecycle_verdict = self.lifecycle_gate.check_admission("user", workload_class);
        if !lifecycle_verdict.allowed {
            let retry_hint = lifecycle_verdict
                .retry_after_secs
                .map(|s| format!(" (retry after {s}s)"))
                .unwrap_or_default();
            let msg = format!("{}{retry_hint}", lifecycle_verdict.reason);
            let mut attrs = BTreeMap::new();
            attrs.insert("mode".to_string(), lifecycle_verdict.mode.slug().to_string());
            self.record_resilience_event(
                ObsSeverity::Warn,
                "lifecycle",
                "admission",
                "turn_deferred",
                "rejected",
                attrs,
            );
            self.emit_progress_internal(
                &input.on_progress,
                &turn_activity_id,
                EngineProgressPhase::Deferred,
                EngineProgressStatus::Deferred,
                &msg,
                None,
                started_ms,
                None,
            );
            return EngineTickResult {
                frame_index,
                outcome: EngineTickOutcome::Deferred,
                active_model: cfg.model_name,
                is_fallback_model: false,
                is_slash_command: false,
                composed_prompt: String::new(),
                response: msg,
                tool_results: Vec::new(),
                safe_to_retry: Some(true),
                duration_ms: now_ms().saturating_sub(started_ms),
                receipt: None,
            };
        }
        let _lifecycle_in_flight = self.lifecycle_gate.track_in_flight();

        // 2. Project Equilibrium Adaptive Load Shedding (ADR-0022): Class A unconditionally admitted;
        //    Class C bounded via RAII EquilibriumClassCPermit without starving interactive control.
        self.equilibrium
            .set_queued_class_c(self.queue.snapshot().pending_count);
        let _eq_class_c_permit = if is_control_slash {
            self.equilibrium.admit_class_a();
            None
        } else {
            match self.equilibrium.try_acquire_class_c() {
                Ok(p) => Some(p),
                Err(shed_msg) => {
                    let mut attrs = BTreeMap::new();
                    attrs.insert("state".to_string(), self.equilibrium.state().slug().to_string());
                    self.record_resilience_event(
                        ObsSeverity::Warn,
                        "equilibrium",
                        "load_shed",
                        "class_c_deferred",
                        "shed",
                        attrs,
                    );
                    self.emit_progress_internal(
                        &input.on_progress,
                        &turn_activity_id,
                        EngineProgressPhase::Deferred,
                        EngineProgressStatus::Deferred,
                        &shed_msg,
                        None,
                        started_ms,
                        None,
                    );
                    return EngineTickResult {
                        frame_index,
                        outcome: EngineTickOutcome::Deferred,
                        active_model: cfg.model_name,
                        is_fallback_model: false,
                        is_slash_command: false,
                        composed_prompt: String::new(),
                        response: shed_msg,
                        tool_results: Vec::new(),
                        safe_to_retry: Some(true),
                        duration_ms: now_ms().saturating_sub(started_ms),
                        receipt: None,
                    };
                }
            }
        };

        let permit_res = if is_control_slash {
            self.queue.try_acquire_control(input.prompt.len())
        } else {
            self.queue.try_acquire(input.prompt.len())
        };
        let _permit = match permit_res {
            Ok(p) => p,
            Err(err_msg) => {
                self.emit_progress_internal(
                    &input.on_progress,
                    &turn_activity_id,
                    EngineProgressPhase::Failed,
                    EngineProgressStatus::Failed,
                    &err_msg,
                    None,
                    started_ms,
                    None,
                );
                return EngineTickResult {
                    frame_index,
                    outcome: EngineTickOutcome::Failed,
                    active_model: cfg.model_name,
                    is_fallback_model: false,
                    is_slash_command: false,
                    composed_prompt: String::new(),
                    response: err_msg,
                    tool_results: Vec::new(),
                    safe_to_retry: Some(true),
                    duration_ms: now_ms().saturating_sub(started_ms),
                    receipt: None,
                };
            }
        };

        if input.should_defer.as_ref().map(|f| f()).unwrap_or(false) {
            let msg = "Turn deferred due to higher-priority host activity.".to_string();
            self.emit_progress_internal(
                &input.on_progress,
                &turn_activity_id,
                EngineProgressPhase::Deferred,
                EngineProgressStatus::Deferred,
                &msg,
                None,
                started_ms,
                None,
            );
            return EngineTickResult {
                frame_index,
                outcome: EngineTickOutcome::Deferred,
                active_model: cfg.model_name,
                is_fallback_model: false,
                is_slash_command: false,
                composed_prompt: String::new(),
                response: msg,
                tool_results: Vec::new(),
                safe_to_retry: Some(true),
                duration_ms: now_ms().saturating_sub(started_ms),
                receipt: None,
            };
        }

        if let Some(reply) = self.handle_slash_command(&input.prompt) {
            let active_model = self
                .config
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .model_name
                .clone();
            self.emit_progress_internal(
                &input.on_progress,
                &turn_activity_id,
                EngineProgressPhase::Completed,
                EngineProgressStatus::Completed,
                "Slash command executed",
                None,
                started_ms,
                None,
            );
            return EngineTickResult {
                frame_index,
                outcome: EngineTickOutcome::Completed,
                active_model,
                is_fallback_model: false,
                is_slash_command: true,
                composed_prompt: input.prompt,
                response: reply,
                tool_results: Vec::new(),
                safe_to_retry: Some(true),
                duration_ms: now_ms().saturating_sub(started_ms),
                receipt: None,
            };
        }

        if let Some(direct) = self.try_execute_direct_hud_command_sync(
            &input.prompt,
            effective_posture,
            input.cancel_token.as_ref(),
            false,
            frame_index,
        ) {
            let active_model = self
                .config
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .model_name
                .clone();
            self.emit_progress_internal(
                &input.on_progress,
                &turn_activity_id,
                EngineProgressPhase::Completed,
                EngineProgressStatus::Completed,
                if direct.safety_refused {
                    "Direct HUD command safely refused"
                } else {
                    "Direct HUD command executed (0 model calls)"
                },
                None,
                started_ms,
                None,
            );
            return EngineTickResult {
                frame_index,
                outcome: EngineTickOutcome::Completed,
                active_model,
                is_fallback_model: false,
                is_slash_command: false,
                composed_prompt: input.prompt,
                response: direct.response_text,
                tool_results: direct.tool_records,
                safe_to_retry: Some(true),
                duration_ms: direct.duration_ms,
                receipt: Some(direct.receipt),
            };
        }

        let trimmed_prompt = input.prompt.trim();
        if let Some(fact) = trimmed_prompt
            .strip_prefix("remember:")
            .or_else(|| trimmed_prompt.strip_prefix("Remember:"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let entry = self
                .memory
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .save_memory(format!("fact_{}", now_ms()), fact, "fact");
            let reply = format!("Saved to LUMI-MEMORY/1 ({}): {}", entry.key, entry.value);
            return EngineTickResult {
                frame_index,
                outcome: EngineTickOutcome::Completed,
                active_model: cfg.model_name,
                is_fallback_model: false,
                is_slash_command: false,
                composed_prompt: input.prompt,
                response: reply,
                tool_results: Vec::new(),
                safe_to_retry: Some(true),
                duration_ms: now_ms().saturating_sub(started_ms),
                receipt: None,
            };
        }

        let turn_num = {
            let mem_env = self
                .memory
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .format_memory_envelope();
            let ctx_delta =
                format_append_only_context_update(mem_env.as_deref(), effective_posture);
            // G111–G117: Dynamic model-aware prompt ingestion — NEVER reject >16k prompts and
            // NEVER hard-clamp 200K/400K/1M/2M catalog models to a stale 128K/140K ceiling!
            let budget = self.effective_context_budget(
                &cfg,
                &cfg.provider,
                &cfg.model_name,
                cfg.reasoning_effort.as_deref(),
                false,
            );
            let dynamic_turn_budget = budget.max_prompt_ingest_tokens();
            let raw_prompt_tokens =
                crate::plumbing::text_tokens::estimate_text_tokens(&input.prompt);
            let mut stamped_prompt = if raw_prompt_tokens > dynamic_turn_budget {
                let spill_id = self
                    .tools
                    .governor
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .archive_prompt_spill(&input.prompt);
                let comp = crate::plumbing::prompt_compressor::compress_and_stitch_prompt(
                    &input.prompt,
                    &crate::plumbing::prompt_compressor::PromptCompressionOptions {
                        token_budget: dynamic_turn_budget,
                        spill_id: Some(spill_id),
                        ..Default::default()
                    },
                );
                // G121: Durably shard every semantic batch into THIS BOT's unique compressed GLXB v2 JSONB pool!
                let now_ts = now_ms();
                let prompt_lines: Vec<&str> = input.prompt.lines().collect();
                let mut pool_records = Vec::with_capacity(comp.batches.len());
                for b in &comp.batches {
                    let s_idx = b.start_line.saturating_sub(1).min(prompt_lines.len());
                    let e_idx = b.end_line.min(prompt_lines.len()).max(s_idx);
                    let raw_slice = prompt_lines[s_idx..e_idx].join("\n");
                    let bid = format!(
                        "{}:b{}:{}",
                        b.sha256_prefix,
                        b.batch_index,
                        now_ts % 1_000_000
                    );
                    pool_records.push(crate::domain::types::context_pool_types::ContextPoolBatchRecord {
                        batch_id: bid,
                        bot_id: self.bot_id.clone(),
                        mission_id: match &self.context_scope {
                            crate::domain::types::context_bridge_types::ContextScope::DirectPrivate { .. } => None,
                            crate::domain::types::context_bridge_types::ContextScope::ProjectScoped { mission_id, .. } => mission_id.clone(),
                            crate::domain::types::context_bridge_types::ContextScope::WorkspaceGlobal => {
                                self.autopilot.snapshot().active_mission_id
                            }
                        },
                        kind: "prompt_batch".to_string(),
                        heading: b.heading.clone(),
                        start_line: b.start_line,
                        end_line: b.end_line,
                        content: raw_slice,
                        anchors: b.retained_anchors.clone(),
                        sha256: b.sha256_prefix.clone(),
                        token_estimate: crate::plumbing::text_tokens::estimate_text_tokens(&b.heading)
                            + (b.original_chars / 4).max(1),
                        pinned: b.batch_index == 1,
                        created_at_ms: now_ts,
                        last_accessed_ms: now_ts,
                        ttl_ms: crate::domain::types::context_pool_types::DEFAULT_CONTEXT_BATCH_TTL_MS,
                    });
                }
                let persisted_batches = pool_records.len();
                let _ = self.context_pool.ingest_batches(&self.bot_id, pool_records);
                format!(
                    "{}\n[CONTEXT ARCHIVE: bot=\"{}\" · {persisted_batches} archived section(s) · retrieve via bot_coordinate(pool_query|pool_retrieve)]",
                    comp.output, self.bot_id
                )
            } else if input.prompt.len() >= 1_000 {
                crate::plumbing::prompt_compressor::restructure_volatile_prefix(&input.prompt).0
            } else {
                input.prompt.clone()
            };
            if let Some(ref block) = ctx_delta {
                let digest = fnv1a_32(block.as_bytes());
                let mut pt = self
                    .prefix_tracker
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if pt.last_memory_digest_hash != Some(digest) {
                    stamped_prompt = format!("{stamped_prompt}\n\n{block}");
                    pt.last_memory_digest_hash = Some(digest);
                }
            }
            // Scope-aware shared context delta injection (zero cross-project / Direct Chat bleed!):
            match &self.context_scope {
                crate::domain::types::context_bridge_types::ContextScope::DirectPrivate { .. } => {
                    // Direct Chat is hermetically isolated: never inject multi-bot blackboard or peer locks!
                }
                crate::domain::types::context_bridge_types::ContextScope::ProjectScoped {
                    project_id,
                    ..
                } => {
                    let last_br_epoch = self.last_bridge_epoch.load(Ordering::Relaxed);
                    if let Some((new_ep, bridge_delta)) = self.project_bridge.format_bridge_delta(
                        project_id,
                        &self.bot_id,
                        last_br_epoch,
                        1_800,
                    ) {
                        self.last_bridge_epoch.store(new_ep, Ordering::Relaxed);
                        stamped_prompt = format!("{stamped_prompt}\n\n{bridge_delta}");
                    }
                }
                crate::domain::types::context_bridge_types::ContextScope::WorkspaceGlobal => {
                    let last_bb_epoch = self.last_blackboard_epoch.load(Ordering::Relaxed);
                    if let Some((new_ep, bb_delta)) = self
                        .blackboard
                        .format_delta_for_bot(&self.bot_id, last_bb_epoch)
                    {
                        self.last_blackboard_epoch.store(new_ep, Ordering::Relaxed);
                        stamped_prompt = format!("{stamped_prompt}\n\n{bb_delta}");
                    }
                    if let Some(peer_hint) =
                        crate::core::orchestration_cohesion::format_peer_awareness_hint(self, &self.bot_id)
                    {
                        stamped_prompt = format!("{stamped_prompt}\n\n{peer_hint}");
                    }
                }
            }
            // Scope-isolated CUA Session Bridge delta (only injected when CUA epoch advanced!).
            {
                let cua_scope = self.tools.cua_scope_key();
                let last_cua_ep = self.last_cua_bridge_epoch.load(Ordering::Relaxed);
                let cua_delta = self
                    .tools
                    .cua_session_bridge
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .format_context_delta(&cua_scope, &self.bot_id, last_cua_ep, 900);
                if let Some((new_ep, delta_text)) = cua_delta {
                    self.last_cua_bridge_epoch.store(new_ep, Ordering::Relaxed);
                    stamped_prompt = format!("{stamped_prompt}\n\n{delta_text}");
                }
            }
            let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let turn = sess.increment_turn();
            if turn == 1 && !stamped_prompt.contains("<workspace_context>") {
                let soul = Some(self.tools.skill_catalog.lock().unwrap_or_else(|e| e.into_inner()).active_soul.clone());
                let spec = crate::domain::prompt_spec::SystemPromptSpec::for_turn_with_profile(&cfg, authority, soul, Some(self.active_profile())).with_explicit_profile(self.profile_explicitly_selected.load(Ordering::SeqCst));
                if let Some(ws_ctx) = crate::core::request_queue::PromptComposer::build_initial_workspace_context(&cfg, &self.workspace_root, &spec) {
                    stamped_prompt = format!("{ws_ctx}\n\n{stamped_prompt}");
                }
            }
            sess.add_message(SessionMessage::new(Role::User, stamped_prompt));
            let current_session_tokens = self.failover_state.calibrate_tokens(
                crate::domain::types::messages::estimate_messages_tokens(sess.messages()),
            );
            let max_msg_cap = cfg.max_turns.saturating_mul(6).max(160);
            let logical_turn_over = sess.logical_turn_count() > cfg.max_turns;
            let turn_limit_hit = logical_turn_over || sess.messages().len() > max_msg_cap;
            let coding_soft_trigger = budget.compaction_trigger_tokens.min(128_000);
            if turn_limit_hit || current_session_tokens > coding_soft_trigger {
                let _ = sess.micro_compact_historical_tools(2, 0);
                let after_micro = self.failover_state.calibrate_tokens(
                    crate::domain::types::messages::estimate_messages_tokens(sess.messages()),
                );
                if turn_limit_hit || after_micro > coding_soft_trigger {
                    let report = sess.compact_session(
                        &self.compactor,
                        &CompactionPolicy {
                            max_messages: Some(max_msg_cap),
                            max_input_tokens: Some(budget.available_input_tokens),
                            trigger_input_tokens: Some(coding_soft_trigger),
                            target_input_tokens: Some(budget.target_input_tokens.min(64_000)),
                            preserve_recent_turns: 4,
                            force: logical_turn_over,
                            ..Default::default()
                        },
                    );
                    if report.compacted {
                        let _ = self.reinject_scope_compaction_anchors(&mut sess, turn);
                    }
                }
            }
            turn
        };

        let constitution = Self::load_constitution(&self.workspace_root);
        self.tools.configure_turn_security(
            Some(effective_posture),
            constitution,
            input.approval_callback.clone(),
        );
        struct TurnApprovalGuard<'a>(&'a crate::core::tool_registry::ToolRegistry);
        impl Drop for TurnApprovalGuard<'_> {
            fn drop(&mut self) {
                self.0.clear_turn_approval_gate();
            }
        }
        let _approval_guard = TurnApprovalGuard(&self.tools);
        self.tools.begin_turn(turn_num);

        let cas_pre_start = std::time::Instant::now();
        let snap_before = if let Some(pre) = input.pre_captured_cas_snapshot.clone().filter(|s| !s.is_empty()) {
            Some(pre)
        } else {
            // Run pre-turn CAS snapshot off the async Tokio executor with non-blocking `try_lock`
            // and a tight budget (400ms for CUA operators, 2.5s for coding) so large media
            // workspaces or overlapping turns never stall worker heartbeats or turn startup.
            let cas_budget_ms = if self.active_profile().id == "computer-use-operator" { 400 } else { 2_500 };
            let cas_arc = Arc::clone(&self.cas);
            let mut cas_handle = tokio::task::spawn_blocking(move || {
                cas_arc
                    .try_lock()
                    .ok()
                    .and_then(|mut g| g.capture_snapshot("pre-turn", turn_num).ok())
            });
            tokio::time::timeout(std::time::Duration::from_millis(cas_budget_ms), &mut cas_handle)
                .await
                .ok()
                .and_then(|r| r.ok())
                .flatten()
        };
        let pre_cas_ms = cas_pre_start.elapsed().as_millis() as u64;

        let max_rounds = input
            .max_tool_rounds_override
            .or(cfg.max_tool_rounds)
            .unwrap_or(32)
            .max(1);
        let auto_decision = Self::route_turn_model(&cfg.provider, &cfg.model_name, &input.prompt);
        let active_model = auto_decision.selected_model;
        let is_fallback_model = false;
        let turn_route: Option<(Arc<dyn ILlmProvider>, String, String)> = None;
        let all_tool_results: Vec<ToolExecutionRecord> = Vec::new();
        let tools_admitted = false;
        let last_composed_summary = String::new();
        let final_response = String::new();
        let accumulated_usage = ProviderTokenUsage::default();
        let last_prefix_hash = String::new();
        let last_prefix_status = "pinned_initial".to_string();
        let completed_with_assistant_reply = false;

        self.emit_progress_internal(
            &input.on_progress,
            &turn_activity_id,
            EngineProgressPhase::Planning,
            EngineProgressStatus::Started,
            "Preparing context and starting agent turn",
            None,
            started_ms,
            Some(EngineProgressMetadata {
                source: Some("engine".to_string()),
                scope: Some("turn".to_string()),
                attempt: Some(1),
                item_type: None,
                completed_steps: Some(0),
                total_steps: Some(max_rounds),
                ..Default::default()
            }),
        );

        self.run_tick_rounds(
            input,
            &cfg,
            turn_num,
            frame_index,
            effective_posture,
            authority,
            snap_before,
            pre_cas_ms,
            started_ms,
            &turn_activity_id,
            max_rounds,
            active_model,
            is_fallback_model,
            turn_route,
            all_tool_results,
            tools_admitted,
            last_composed_summary,
            final_response,
            accumulated_usage,
            last_prefix_hash,
            last_prefix_status,
            completed_with_assistant_reply,
        )
        .await
    }
}
