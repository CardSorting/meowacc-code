// [LAYER: CORE]
use crate::core::autopilot_orchestrator::AutopilotOrchestrator;
use crate::core::bot_dispatcher::BotJobDispatcher;
use crate::core::equilibrium_controller::EquilibriumController;
use crate::core::hygiene_scheduler::WorkspaceHygieneScheduler;
use crate::core::lifecycle_gate::{RuntimeLifecycleGate, StrictFlushResult};
use crate::core::looping_evolution::LoopingEngineerEngine;
use crate::core::request_queue::RuntimeRequestQueue;
use crate::core::session_store::{SessionCompactor, SessionStore};
use crate::plumbing::liveness_guard::DecisionLivenessGuard;
use crate::plumbing::sequence_guard::ActionSequenceGuard;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::{
    ICiGateRunner, IJoyEngine, ILlmProvider, ISessionVfs, ISovereignTelemetryBridge,
    ITelemetrySink, ProgressCallback,
};
use crate::domain::memory::{GameStateSnapshot, MemoryStore};
use crate::domain::prefix_and_manifest::PrefixStabilityTracker;
use crate::domain::profiles::{AgentProfile, CiGateReceipt, DEFAULT_AGENT_PROFILE_ID};
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::progress::{
    EngineProgressEvent, EngineProgressMetadata, EngineProgressPhase, EngineProgressStatus,
};
use crate::domain::types::runtime::{AgentConfig, ExecutionPosture};
use crate::domain::types::workspace_hygiene::{
    HygieneSchedulePolicy, HygieneSweepMode, HygieneSweepReport,
};
use crate::plumbing::hash_and_math::{fnv1a_32, now_ms};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::core::engine::AgentEngine;

static SESSION_KEY_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) fn generate_session_cache_key(workspace_root: &Path) -> String {
    let seq = SESSION_KEY_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = now_ms();
    let ws_hash = fnv1a_32(workspace_root.to_string_lossy().as_bytes()) as u64;
    let pid = std::process::id() as u64;
    let hi: u64 = (ts.wrapping_mul(0x9e37_79b9_7f4a_7c15)) ^ (ws_hash << 32) ^ pid;
    let lo: u64 = (seq.wrapping_mul(0xbf58_476d_1ce4_e5b9)) ^ ts.rotate_left(17) ^ ws_hash;
    // RFC-4122 UUIDv4 shape for Responses API `prompt_cache_key` & Codex `session_id` shard affinity.
    let p1 = (hi >> 32) as u32;
    let p2 = ((hi >> 16) & 0xffff) as u16;
    let p3 = ((hi & 0x0fff) as u16) | 0x4000;
    let p4 = (((lo >> 48) & 0x3fff) as u16) | 0x8000;
    let p5 = lo & 0x0000_ffff_ffff_ffff;
    format!("{p1:08x}-{p2:04x}-{p3:04x}-{p4:04x}-{p5:012x}")
}

impl AgentEngine {
    pub fn with_shared_substrate(
        workspace_root: PathBuf,
        config: AgentConfig,
        provider: Arc<dyn ILlmProvider>,
        memory: Arc<Mutex<MemoryStore>>,
        tools: Arc<ToolRegistry>,
    ) -> Self {
        let rt = core_runtime();
        let _ = tools.agent_keychain.attach_workspace(&workspace_root);
        let mut session = SessionStore::new("default", &workspace_root, None);
        session.add_message(SessionMessage::new(
            Role::System,
            config.system_prompt.clone(),
        ));
        let cas_box = rt.create_workspace_cas(&workspace_root);
        let initial_receipts = cas_box.load_recent_receipts(32);
        let cas = Arc::new(Mutex::new(cas_box));
        let custom_profiles = rt.load_workspace_profiles(&workspace_root);
        let initial_profile = config
            .profile_id
            .as_deref()
            .and_then(|id| AgentProfile::resolve_with_custom(id, &custom_profiles))
            .unwrap_or_else(AgentProfile::default_profile);
        let explicit_profile = config
            .profile_id
            .as_deref()
            .map(|id| id.trim().to_ascii_lowercase())
            .is_some_and(|id| !id.is_empty() && id != DEFAULT_AGENT_PROFILE_ID);
        let initial_posture = initial_profile.default_posture;
        let session_cache_key = generate_session_cache_key(&workspace_root);
        let action_budget = Arc::clone(&tools.action_budget);
        let session_bus = Arc::clone(&tools.session_bus);
        let observability = Arc::clone(&tools.observability);
        let action_journal = rt.create_action_event_journal(&workspace_root);
        tools.attach_action_journal(Arc::clone(&action_journal));
        let storage_dr = rt.create_storage_dr_manager(&workspace_root);
        let job_queue = rt.open_job_queue(&workspace_root, Some(Arc::clone(&storage_dr)));
        tools.attach_job_queue(Arc::clone(&job_queue));
        let bot_roster = rt.open_bot_roster_store(&workspace_root, Some(Arc::clone(&storage_dr)));
        let studio_projects =
            rt.open_studio_project_store(&workspace_root, Some(Arc::clone(&storage_dr)));
        let project_bridge =
            rt.open_project_context_bridge(&workspace_root, Some(Arc::clone(&storage_dr)));
        let tenant_stream_store =
            rt.open_tenant_stream_store(&workspace_root, Some(Arc::clone(&storage_dr)));
        let bot_dispatcher = Arc::new(BotJobDispatcher::with_stream_store(
            Arc::clone(&job_queue),
            Arc::clone(&bot_roster),
            Arc::clone(&action_journal),
            Some(tenant_stream_store),
        ));
        let equilibrium = Arc::new(EquilibriumController::default());
        let work_coordinator = Arc::new(crate::core::work_dag_coordinator::WorkDagCoordinator::new(
            rt.open_work_ledger_store(&workspace_root, Some(Arc::clone(&storage_dr))),
        ));
        bot_dispatcher.attach_equilibrium_and_work_coordinator(Arc::clone(&equilibrium), Arc::clone(&work_coordinator));
        let blackboard = rt.open_workspace_blackboard(&workspace_root, Some(Arc::clone(&storage_dr)));
        let autopilot_store = rt.open_autopilot_store(&workspace_root, Some(Arc::clone(&storage_dr)));
        let exec_directive_store =
            rt.open_executive_directive_store(&workspace_root, Some(Arc::clone(&storage_dr)));
        let executive_governance = Arc::new(
            crate::core::executive_governance::ExecutiveGovernanceEngine::new(
                exec_directive_store,
                Arc::clone(&bot_roster),
            ),
        );
        let context_pool = rt.open_context_pool_store(&workspace_root, Some(Arc::clone(&storage_dr)));
        let looping_store = rt.open_looping_engineer_store(&workspace_root, Some(Arc::clone(&storage_dr)));
        let shared_joy = rt.shared_joy_engine();
        let looping_engineer = Arc::new(LoopingEngineerEngine::new(
            workspace_root.clone(),
            looping_store,
            Arc::clone(&tools.titan_firewall),
            Arc::clone(&cas),
            Arc::clone(&shared_joy),
        ));
        let docs_grounder = rt.create_docs_grounder(&workspace_root);
        let autopilot = Arc::new(AutopilotOrchestrator::new(
            autopilot_store,
            docs_grounder,
            Arc::clone(&bot_roster),
            Arc::clone(&bot_dispatcher),
            Arc::clone(&blackboard),
        ));
        autopilot.attach_executive_governance(executive_governance);
        tools.attach_blackboard(Arc::clone(&blackboard));
        tools.attach_bot_dispatcher(Arc::clone(&bot_dispatcher));
        tools.attach_autopilot(Arc::clone(&autopilot));
        tools.attach_studio_projects(Arc::clone(&studio_projects));
        tools.attach_project_bridge(Arc::clone(&project_bridge));
        tools.attach_context_pool(Arc::clone(&context_pool));
        tools.attach_looping_engineer(Arc::clone(&looping_engineer));
        tools.attach_storage_dr(Arc::clone(&storage_dr));
        tools.attach_workspace_cas(Arc::clone(&cas));
        let ffmpeg_media = rt.create_ffmpeg_media_engine(&workspace_root);
        tools.attach_ffmpeg_media(Arc::clone(&ffmpeg_media));
        let cua_persistence =
            rt.open_cua_session_persistence(&workspace_root, Some(Arc::clone(&storage_dr)));
        tools.attach_cua_session_persistence(Arc::clone(&cua_persistence));
        let next_journal_seq = action_journal.highest_seq().saturating_add(1);
        let journal_for_flush = Arc::clone(&action_journal);
        let queue_for_flush = Arc::clone(&job_queue);
        let tools_for_flush = Arc::clone(&tools);
        let lifecycle_gate = Arc::new(RuntimeLifecycleGate::new(Arc::new(move || {
            let wal_flushed = match journal_for_flush.flush_sync() {
                Ok(n) => n as usize,
                Err(err) => return StrictFlushResult::failure(format!("action_journal_flush_failed: {err}")),
            };
            if let Err(err) = queue_for_flush.flush() {
                return StrictFlushResult::failure(format!("job_queue_flush_failed: {err}"));
            }
            if let Err(err) = tools_for_flush.flush_cua_state_for_drain() {
                return StrictFlushResult::failure(format!("cua_bridge_flush_failed: {err}"));
            }
            if !meow_joy::flush_persistence_queue() {
                return StrictFlushResult::failure("meow_joy_wal_flush_failed");
            }
            StrictFlushResult::success(wal_flushed)
        })));
        Self {
            workspace_root,
            config: Mutex::new(config),
            session: Mutex::new(session),
            vfs: Mutex::new(rt.create_session_vfs()),
            memory,
            compactor: SessionCompactor::default(),
            tools,
            provider: Mutex::new(provider),
            queue: Arc::new(RuntimeRequestQueue::default()),
            snapshots: Mutex::new(Vec::new()),
            snapshot_cas_map: Mutex::new(BTreeMap::new()),
            cas,
            prefix_tracker: Mutex::new(PrefixStabilityTracker::default()),
            pinned_system_prompt: Mutex::new(None),
            last_prefix_status: Mutex::new("uninitialized".to_string()),
            active_posture: Mutex::new(initial_posture),
            active_profile: Mutex::new(initial_profile),
            profile_explicitly_selected: AtomicBool::new(explicit_profile),
            ci_gate_runner: rt.create_ci_gate_runner(),
            has_custom_ci_gate: false,
            turn_receipts: Mutex::new(initial_receipts),
            frame_counter: AtomicU64::new(0),
            event_seq: AtomicU64::new(0),
            prompt_cache_key: Mutex::new(session_cache_key),
            session_clock: Mutex::new((now_ms(), 0, 0, 0)),
            forbid_swarm_delegation: false,
            telemetry_sink: Mutex::new(None),
            sovereign_telemetry: Mutex::new(None),
            hygiene: Arc::new(WorkspaceHygieneScheduler::new(rt.create_hygiene_sweeper())),
            joy_engine: Mutex::new(shared_joy),
            equilibrium,
            lifecycle_gate,
            session_bus,
            observability,
            liveness_guard: Mutex::new(DecisionLivenessGuard::default()),
            action_budget,
            action_sequence_guard: Mutex::new(ActionSequenceGuard::default()),
            action_journal,
            storage_dr,
            job_queue,
            bot_roster,
            studio_projects,
            project_bridge,
            context_scope: crate::domain::types::context_bridge_types::ContextScope::WorkspaceGlobal,
            last_bridge_epoch: AtomicU64::new(0),
            last_cua_bridge_epoch: AtomicU64::new(0),
            bot_dispatcher,
            blackboard,
            autopilot,
            context_pool,
            looping_engineer,
            work_coordinator,
            bot_id: "studio-main".to_string(),
            last_blackboard_epoch: AtomicU64::new(0),
            ffmpeg_media,
            journal_seq: AtomicU64::new(next_journal_seq),
            entitled_permissions: Mutex::new(None),
            failover_state: Arc::new(crate::core::provider_failover_ops::ProviderFailoverBudgetState::default()),
        }
    }
    /// Returns this engine's active `IJoyEngine` transport (in-process native or external `meow-joy serve`).
    pub fn joy_engine(&self) -> Arc<dyn IJoyEngine> {
        self.joy_engine
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Returns the active secret custody backend (`keychain`, `file`, or `env`) via DIP.
    pub fn secret_vault_backend(&self) -> &'static str {
        core_runtime().secret_vault().backend_name()
    }

    /// Returns the process-wide Dead-Key Quarantine Ledger via DIP.
    pub fn key_health_store() -> Arc<dyn crate::domain::interfaces::IKeyHealthStore> {
        core_runtime().create_key_health_store()
    }

    /// Checks whether the workspace's on-disk contents remain unchanged since the last index build.
    pub fn is_workspace_contents_fresh(&self) -> bool {
        core_runtime().is_workspace_contents_fresh_on_disk(&self.workspace_root)
    }

    /// Primes or refreshes the kernel-stat-verified workspace content index.
    pub fn warm_workspace_index(&self) {
        core_runtime().warm_workspace_index(&self.workspace_root);
    }

    /// Overrides the `IJoyEngine` transport for both `AgentEngine` and its `ToolRegistry`.
    pub fn with_joy_engine(self, joy: Arc<dyn IJoyEngine>) -> Self {
        self.tools.set_joy_engine(Arc::clone(&joy));
        *self.joy_engine.lock().unwrap_or_else(|e| e.into_inner()) = joy;
        self
    }

    pub fn set_telemetry_sink(&self, sink: Arc<dyn ITelemetrySink>) {
        *self
            .telemetry_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(sink);
    }

    /// Attaches a standalone `heav3ns-telemetry` 4-tier privacy/harness/RLM bridge to this engine.
    pub fn set_sovereign_telemetry_bridge(&self, bridge: Arc<dyn ISovereignTelemetryBridge>) {
        *self
            .sovereign_telemetry
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(bridge);
    }

    /// Returns the attached `ISovereignTelemetryBridge`, if configured.
    pub fn sovereign_telemetry_bridge(&self) -> Option<Arc<dyn ISovereignTelemetryBridge>> {
        self.sovereign_telemetry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Deterministically flushes any buffered zero-PII telemetry frames before CLI/worker exit.
    pub async fn flush_telemetry(&self) {
        let sink = self
            .telemetry_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(s) = sink {
            s.flush().await;
        }
    }

    pub fn without_swarm_delegation(mut self) -> Self {
        self.forbid_swarm_delegation = true;
        self.tools
            .forbid_swarm
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self
    }

    pub fn forbids_swarm_delegation(&self) -> bool {
        self.forbid_swarm_delegation
    }

    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    pub fn session_cache_key(&self) -> String {
        self.prompt_cache_key
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn rotate_session_cache_key(&self) -> String {
        let next = generate_session_cache_key(&self.workspace_root);
        *self
            .prompt_cache_key
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = next.clone();
        *self.session_clock.lock().unwrap_or_else(|e| e.into_inner()) = (now_ms(), 0, 0, 0);
        next
    }

    pub fn set_session_cache_key(&self, key: String) {
        if !key.trim().is_empty() {
            let changed = {
                let mut guard = self
                    .prompt_cache_key
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let diff = *guard != key;
                *guard = key;
                diff
            };
            if changed {
                *self.session_clock.lock().unwrap_or_else(|e| e.into_inner()) = (now_ms(), 0, 0, 0);
            }
        }
    }

    pub fn switch_conversation_cache_key(&self, existing_key: Option<&str>) -> String {
        let next = match existing_key.map(str::trim).filter(|s| !s.is_empty()) {
            Some(k) => {
                self.set_session_cache_key(k.to_string());
                k.to_string()
            }
            None => self.rotate_session_cache_key(),
        };
        self.last_bridge_epoch.store(0, Ordering::Relaxed);
        self.last_cua_bridge_epoch.store(0, Ordering::Relaxed);
        *self
            .pinned_system_prompt
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        self.prefix_tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .declare_repin("conversation_switch");
        self.tools.end_task();
        next
    }

    pub fn cas_id_for_snapshot(&self, snapshot_id: &str) -> Option<String> {
        let idx = self
            .snapshots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .rposition(|s| s.snapshot_id == snapshot_id)?;
        self.snapshot_cas_map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&idx)
            .cloned()
    }

    pub fn tools(&self) -> &Arc<ToolRegistry> {
        &self.tools
    }
    pub fn session(&self) -> &Mutex<SessionStore> {
        &self.session
    }
    pub fn vfs(&self) -> &Mutex<Box<dyn ISessionVfs>> {
        &self.vfs
    }
    pub fn memory(&self) -> &Arc<Mutex<MemoryStore>> {
        &self.memory
    }
    pub fn queue(&self) -> &Arc<RuntimeRequestQueue> {
        &self.queue
    }
    pub fn compactor(&self) -> &SessionCompactor {
        &self.compactor
    }

    pub(crate) fn provider_arc(&self) -> Arc<dyn ILlmProvider> {
        Arc::clone(&self.provider.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn swap_provider_and_config(
        &self,
        new_cfg: AgentConfig,
        new_provider: Arc<dyn ILlmProvider>,
    ) {
        *self.config.lock().unwrap_or_else(|e| e.into_inner()) = new_cfg;
        *self.provider.lock().unwrap_or_else(|e| e.into_inner()) = new_provider;
        *self
            .pinned_system_prompt
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        self.prefix_tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .declare_repin("provider_or_model_switch");
    }

    pub fn config_snapshot(&self) -> AgentConfig {
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_posture(&self, posture: ExecutionPosture) {
        *self
            .active_posture
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(posture);
    }

    pub fn current_posture(&self) -> ExecutionPosture {
        self.active_posture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unwrap_or(ExecutionPosture::AcceptEdits)
    }

    pub fn step_posture(&self) -> ExecutionPosture {
        let next = self.current_posture().step_next();
        self.set_posture(next);
        next
    }

    pub fn with_ci_gate_runner(mut self, runner: Arc<dyn ICiGateRunner>) -> Self {
        self.ci_gate_runner = runner;
        self.has_custom_ci_gate = true;
        self
    }

    pub fn active_profile(&self) -> AgentProfile {
        self.active_profile
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn list_profiles(&self) -> Vec<AgentProfile> {
        let mut profiles = AgentProfile::builtin_profiles();
        for custom in core_runtime().load_workspace_profiles(&self.workspace_root) {
            if let Some(existing) = profiles.iter_mut().find(|p| p.id == custom.id) {
                *existing = custom;
            } else {
                profiles.push(custom);
            }
        }
        profiles
    }

    pub fn set_profile(&self, profile_id: &str) -> Result<AgentProfile, String> {
        let custom = core_runtime().load_workspace_profiles(&self.workspace_root);
        let resolved = AgentProfile::resolve_with_custom(profile_id, &custom)
            .ok_or_else(|| format!("Unknown agent profile '{profile_id}'"))?;
        *self
            .active_profile
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = resolved.clone();
        self.profile_explicitly_selected
            .store(true, Ordering::SeqCst);
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .profile_id = Some(resolved.id.clone());
        if let Some(p) = resolved.default_posture {
            self.set_posture(p);
        }
        *self
            .pinned_system_prompt
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        self.prefix_tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .declare_repin("profile_switch");
        Ok(resolved)
    }

    pub fn run_ci_gate_now(&self) -> CiGateReceipt {
        let profile = self.active_profile();
        self.ci_gate_runner
            .run_ci_gate(&self.workspace_root, &profile.ci_gate)
    }

    pub fn run_ci_gate_with_options(
        &self,
        theme_override: Option<&str>,
        phase_override: Option<&str>,
        scope_files: &[String],
    ) -> CiGateReceipt {
        let mut policy = self.active_profile().ci_gate;
        if let Some(t) = theme_override.map(str::trim).filter(|s| !s.is_empty()) {
            policy.theme = t.to_string();
        }
        if let Some(p) = phase_override.map(str::trim).filter(|s| !s.is_empty()) {
            policy.phase = p.to_string();
        }
        if scope_files.is_empty() {
            self.ci_gate_runner
                .run_ci_gate(&self.workspace_root, &policy)
        } else {
            self.ci_gate_runner
                .run_ci_gate_scoped(&self.workspace_root, &policy, scope_files)
        }
    }

    pub(crate) fn set_active_model_name(&self, name: &str) {
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .model_name = name.to_string();
        *self
            .pinned_system_prompt
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        self.prefix_tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .declare_repin("model_switch");
    }

    pub fn set_reasoning_effort(&self, effort: Option<String>) {
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reasoning_effort = effort.filter(|s| !s.trim().is_empty());
    }

    pub fn set_fallback_providers(&self, fallbacks: Vec<String>) {
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fallback_providers = fallbacks;
    }

    pub fn snapshots_list(&self) -> Vec<GameStateSnapshot> {
        self.snapshots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn snapshot_count(&self) -> usize {
        self.snapshots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    pub(crate) fn snapshot_cas_map_clone(&self) -> BTreeMap<usize, String> {
        self.snapshot_cas_map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn create_snapshot(&self) -> GameStateSnapshot {
        self.create_snapshot_with_cas(None)
    }

    /// Creates a holistic snapshot, optionally reusing an already-captured CAS snapshot ID (eliminating duplicate full-tree scans).
    /// Bounds in-memory snapshots to `MAX_IN_MEMORY_SNAPSHOTS` (256), shifting `snapshot_cas_map` indices atomically.
    pub fn create_snapshot_with_cas(&self, existing_cas_id: Option<String>) -> GameStateSnapshot {
        const MAX_IN_MEMORY_SNAPSHOTS: usize = 256;
        let (snap, idx) = {
            let session = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let vfs = self.vfs.lock().unwrap_or_else(|e| e.into_inner());
            let memory = self.memory.lock().unwrap_or_else(|e| e.into_inner());
            let snap = session.create_snapshot(&**vfs, &memory);
            let mut snaps = self.snapshots.lock().unwrap_or_else(|e| e.into_inner());
            if snaps.len() >= MAX_IN_MEMORY_SNAPSHOTS {
                let excess = snaps.len() - MAX_IN_MEMORY_SNAPSHOTS + 1;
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
            let idx = snaps.len();
            snaps.push(snap.clone());
            (snap, idx)
        };
        let cas_id_opt = match existing_cas_id {
            Some(id) if !id.is_empty() => Some(id),
            _ => self
                .cas
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .capture_snapshot(&snap.snapshot_id, snap.frame_index)
                .ok(),
        };
        if let Some(cas_id) = cas_id_opt {
            self.snapshot_cas_map
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(idx, cas_id);
        }
        snap
    }

    pub fn rewind_to_snapshot(&self, index: usize) -> Result<GameStateSnapshot, String> {
        let snap = {
            let snaps = self.snapshots.lock().unwrap_or_else(|e| e.into_inner());
            snaps
                .get(index)
                .cloned()
                .ok_or_else(|| format!("Snapshot #{index} not found (total: {})", snaps.len()))?
        };
        let cas_id_opt = self
            .snapshot_cas_map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&index)
            .cloned();
        if let Some(cas_id) = cas_id_opt {
            self.cas
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .restore_full_snapshot(&cas_id)?;
        }
        self.tools
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.tools
            .read_tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reset_stamps();
        self.tools
            .journal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        let future_cas: std::collections::HashSet<String> = self
            .snapshot_cas_map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(&k, _)| k > index)
            .map(|(_, v)| v.clone())
            .collect();
        self.snapshots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .truncate(index + 1);
        self.snapshot_cas_map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|&k, _| k <= index);
        let remaining_receipts = {
            let mut list = self.turn_receipts.lock().unwrap_or_else(|e| e.into_inner());
            list.retain(|r| {
                r.frame_index <= snap.frame_index
                    && r.snapshot_after
                        .as_ref()
                        .is_none_or(|a| !future_cas.contains(a))
            });
            list.clone()
        };
        self
            .cas
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .rewrite_turn_receipts(&remaining_receipts);
        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let mut vfs = self.vfs.lock().unwrap_or_else(|e| e.into_inner());
        let mut memory = self.memory.lock().unwrap_or_else(|e| e.into_inner());
        session.rewind_to_snapshot(&snap, &mut **vfs, &mut memory);
        let _ = self.tools.notify_cua_rewind_drift("snapshot_rewind");
        self.last_bridge_epoch.store(0, Ordering::Relaxed);
        self.last_cua_bridge_epoch.store(0, Ordering::Relaxed);
        *self
            .pinned_system_prompt
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        self.prefix_tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .declare_repin("snapshot_rewind");
        Ok(snap)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn emit_progress_internal(
        &self,
        cb: &Option<ProgressCallback>,
        activity_id: &str,
        phase: EngineProgressPhase,
        status: EngineProgressStatus,
        message: impl Into<String>,
        detail: Option<String>,
        started_ms: u64,
        metadata: Option<EngineProgressMetadata>,
    ) {
        if let Some(callback) = cb {
            let seq = self.event_seq.fetch_add(1, Ordering::Relaxed) + 1;
            let now = now_ms();
            callback(EngineProgressEvent {
                activity_id: activity_id.to_string(),
                phase,
                status,
                message: message.into(),
                detail,
                timestamp: now,
                elapsed_ms: Some(now.saturating_sub(started_ms)),
                sequence: seq,
                metadata,
            });
        }
    }

    pub fn hygiene_policy(&self) -> HygieneSchedulePolicy {
        self.hygiene.policy()
    }

    pub fn set_hygiene_policy(&self, policy: HygieneSchedulePolicy) -> HygieneSchedulePolicy {
        self.hygiene.set_policy(policy)
    }

    pub fn hygiene_status(&self) -> Result<serde_json::Value, String> {
        self.hygiene.status(&self.workspace_root)
    }

    pub fn audit_workspace_hygiene(&self) -> Result<HygieneSweepReport, String> {
        self.hygiene.audit(&self.workspace_root)
    }

    pub fn run_workspace_hygiene_sweep(
        &self,
        force: bool,
        mode: HygieneSweepMode,
    ) -> Result<HygieneSweepReport, String> {
        let mut rep = self.hygiene.sweep(&self.workspace_root, force, mode)?;
        rep.cas_reconciled = self
            .cas
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reconcile()
            .is_ok();
        Ok(rep)
    }

    pub fn maybe_run_scheduled_hygiene_sweep(&self) -> Option<Result<HygieneSweepReport, String>> {
        let idle = !self.queue.snapshot().active;
        let res = self
            .hygiene
            .maybe_run_scheduled(&self.workspace_root, idle)?;
        Some(res.map(|mut rep| {
            rep.cas_reconciled = self
                .cas
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reconcile()
                .is_ok();
            rep
        }))
    }
}
