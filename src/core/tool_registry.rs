// [LAYER: CORE]
use crate::core::action_budget_guard::ActionBudgetGuard;
use crate::core::agent_keychain::AgentKeychain;
use crate::core::autopilot_orchestrator::AutopilotOrchestrator;
use crate::core::bot_dispatcher::BotJobDispatcher;
use crate::core::computer_use_orchestrator::ComputerUseOrchestrator;
use crate::core::looping_evolution::LoopingEngineerEngine;
use crate::core::media_orchestrator::new_visual_context_ring;
use crate::core::observability_hub::ObservabilityHub;
use crate::core::spatial_engine::SpatialInteractionEngine;
use crate::core::titan_firewall_engine::TitanFirewallEngine;
use crate::core::striped_session_bus::StripedSessionBus;
use crate::core::tool_governor::{
    FileReadTracker, SingleFlightCoalescer, ToolExecutionCache, ToolLoopBreaker, ToolOutputGovernor,
};
use crate::core::tool_specs::builtin_tool_specs;
use crate::domain::computer_use::VirtualDisplayState;
use crate::domain::cua_capability_gate::CuaCapabilityGate;
use crate::domain::cua_session_bridge::CuaSessionBridge;
use crate::domain::cua_snapshot_ledger::CuaSnapshotLedger;
use crate::domain::interfaces::runtime_port::{core_runtime, ICoreRuntime};
use crate::domain::interfaces::{BoxFuture, IActionEventJournal, IBehavioralKnowledgeStore, IBotContextPoolStore, IBrowserBridge, ICuaSessionPersistence, IDesktopBridge, IFfmpegMediaEngine, IJobQueue, IJoyEngine, IProjectContextBridge, IStorageDrManager, IStudioProjectStore, IToolExecutor, ITransactionJournal, IWorkspaceBlackboard, IWorkspaceSnapshotCas};
use crate::domain::memory::MemoryStore;
use crate::domain::skill_tree::SkillTreeCatalog;
use crate::domain::tool_parser::ToolCallArgParser;
use crate::domain::types::media_types::CapturedFrameArtifact;
use crate::domain::types::phase_types::AutoRollPlan;
use crate::domain::types::posture_types::RepoConstitution;
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::runtime::{
    ApprovalGateCallback, CancellationToken, ExecutionAuthorityLevel, ExecutionPosture,
};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::domain::types::tool_types::ToolSpec;
use crate::plumbing::fifo_queue::BoundedFifoQueue;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::text_tokens::canonical_tool_name;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub type SharedWorkspaceCas = Arc<Mutex<Box<dyn IWorkspaceSnapshotCas>>>;

/// Hyper-compressed Tool Registry, Wave Scheduler, Posture Gate, Staleness Tracker, and Sandboxed I/O Orchestrator.
pub struct ToolRegistry {
    specs: HashMap<&'static str, ToolSpec>,
    ordered_names: Vec<&'static str>,
    cached_openai_schemas: HashMap<&'static str, Value>,
    pub parser: ToolCallArgParser,
    pub journal: Arc<Mutex<Box<dyn ITransactionJournal>>>,
    /// Shared across all forked per-bot registries so concurrent bots coalesce identical reads,
    /// avoid thundering-herd cache storms, and immediately see sibling path invalidations (`G153`).
    pub cache: Arc<Mutex<ToolExecutionCache>>,
    pub coalescer: Arc<SingleFlightCoalescer>,
    pub governor: Mutex<ToolOutputGovernor>,
    pub loop_breaker: Mutex<ToolLoopBreaker>,
    pub read_tracker: Mutex<FileReadTracker>,
    pub memory_store: Arc<Mutex<MemoryStore>>,
    pub display_state: Arc<Mutex<VirtualDisplayState>>,
    pub spatial_engine: Arc<SpatialInteractionEngine>,
    pub behavioral_store: Arc<Mutex<Box<dyn IBehavioralKnowledgeStore>>>,
    pub computer_orchestrator: Arc<ComputerUseOrchestrator>,
    pub skill_catalog: Mutex<SkillTreeCatalog>,
    pub unlocked_tools: Mutex<BTreeSet<&'static str>>,
    pub unlocked_lru: Mutex<Vec<&'static str>>,
    /// Non-core tools pinned visible for THIS registry only (outside the 8-slot LRU, never evicted,
    /// survives `end_task`). Bot forks pin `bot_coordinate`; the solo main chat pins nothing so its
    /// core prompt budget is unchanged.
    pub pinned_tools: Mutex<BTreeSet<&'static str>>,
    pub evicted_tools: Mutex<Vec<&'static str>>,
    pub active_posture: Mutex<Option<ExecutionPosture>>,
    pub session_allowlist: Mutex<Vec<String>>,
    pub constitution: Mutex<Option<RepoConstitution>>,
    pub approval_gate: Mutex<Option<ApprovalGateCallback>>,
    pub approval_mutex: tokio::sync::Mutex<()>,
    pub turn_approvals: Mutex<Vec<String>>,
    pub turn_approval_wait_ms: std::sync::atomic::AtomicU64,
    pub forbid_swarm: std::sync::atomic::AtomicBool,
    pub forbid_orchestration_tools: std::sync::atomic::AtomicBool,
    pub max_concurrency: usize,
    pub joy_engine: Mutex<Arc<dyn IJoyEngine>>,
    pub action_budget: Arc<ActionBudgetGuard>,
    pub observability: Arc<ObservabilityHub>,
    pub session_bus: Arc<StripedSessionBus>,
    pub action_journal: Mutex<Option<Arc<dyn IActionEventJournal>>>,
    pub job_queue: Mutex<Option<Arc<dyn IJobQueue>>>,
    pub desktop_bridge: Mutex<Option<Arc<dyn IDesktopBridge>>>,
    pub browser_bridge: Mutex<Option<Arc<dyn IBrowserBridge>>>,
    pub cua_snapshot_ledger: Arc<Mutex<CuaSnapshotLedger>>,
    pub cua_capability_gate: Arc<Mutex<CuaCapabilityGate>>,
    /// Scope-partitioned anti-duplicate / knowledge-reconciliation / finality CUA session bridge.
    pub cua_session_bridge: Arc<Mutex<CuaSessionBridge>>,
    /// Durable JSONB persistence backing `cua_session_bridge` across restarts (`ICuaSessionPersistence`).
    pub cua_session_persistence: Mutex<Option<Arc<dyn ICuaSessionPersistence>>>,
    /// Shared monotonic version counter fencing concurrent JSONB bridge writes against TOCTOU overwrites.
    pub cua_persist_version: Arc<std::sync::atomic::AtomicU64>,
    pub cua_last_persisted_fp: Arc<std::sync::atomic::AtomicU64>,
    cached_bot_coord_schema: Mutex<Option<(String, Value)>>,
    /// Tenant isolation scope key (`direct:<id>`, `project:<id>`, or `workspace:global`).
    pub context_scope_key: Mutex<String>,
    pub pending_steering: Mutex<std::collections::VecDeque<String>>,
    pub active_gui_lock_token: Mutex<Option<(String, u64)>>,
    pub read_only_cua_observer: std::sync::atomic::AtomicBool,
    pub auto_roll_plan: Arc<Mutex<Option<AutoRollPlan>>>,
    pub ffmpeg_media: Mutex<Option<Arc<dyn IFfmpegMediaEngine>>>,
    pub visual_context_ring: Arc<Mutex<BoundedFifoQueue<CapturedFrameArtifact>>>,
    pub bot_owner_id: Mutex<String>,
    pub blackboard: Mutex<Option<Arc<dyn IWorkspaceBlackboard>>>,
    pub bot_dispatcher: Mutex<Option<Arc<BotJobDispatcher>>>,
    pub autopilot: Mutex<Option<Arc<AutopilotOrchestrator>>>,
    pub studio_projects: Mutex<Option<Arc<dyn IStudioProjectStore>>>,
    pub project_bridge: Mutex<Option<Arc<dyn IProjectContextBridge>>>,
    pub context_pool: Mutex<Option<Arc<dyn IBotContextPoolStore>>>,
    pub looping_engineer: Mutex<Option<Arc<LoopingEngineerEngine>>>,
    pub storage_dr: Mutex<Option<Arc<dyn IStorageDrManager>>>,
    pub workspace_cas: Mutex<Option<SharedWorkspaceCas>>,
    pub active_delegation_depth: std::sync::atomic::AtomicU32,
    pub active_write_scope: Mutex<Option<Vec<String>>>,
    pub titan_firewall: Arc<TitanFirewallEngine>,
    pub agent_keychain: Arc<AgentKeychain>,
    pub active_session_id: Mutex<String>,
    pub journal_seq: Arc<std::sync::atomic::AtomicU64>,
}

impl ToolRegistry {
    pub fn with_runtime(memory_store: Arc<Mutex<MemoryStore>>, runtime: &dyn ICoreRuntime) -> Self {
        let display_state = Arc::new(Mutex::new(VirtualDisplayState::new()));
        let spatial_engine = Arc::new(SpatialInteractionEngine::new(Arc::clone(&display_state)));
        let mem_sink = {
            let m = Arc::clone(&memory_store);
            Arc::new(move |k: &str, v: &str, cat: &str| {
                if let Ok(mut lock) = m.lock() {
                    lock.save_memory(k, v, cat);
                }
            })
        };
        let behavioral_store = Arc::new(Mutex::new(runtime.create_behavioral_store(Some(mem_sink))));
        let computer_orchestrator = Arc::new(ComputerUseOrchestrator::new(
            Arc::clone(&display_state),
            Arc::clone(&spatial_engine),
            Arc::clone(&behavioral_store),
        ));
        let mut registry = Self {
            specs: HashMap::new(),
            ordered_names: Vec::new(),
            cached_openai_schemas: HashMap::new(),
            parser: ToolCallArgParser::new(),
            journal: Arc::new(Mutex::new(runtime.create_transaction_journal())),
            cache: Arc::new(Mutex::new(ToolExecutionCache::default())),
            coalescer: Arc::new(SingleFlightCoalescer::default()),
            governor: Mutex::new(ToolOutputGovernor::new()),
            loop_breaker: Mutex::new(ToolLoopBreaker::default()),
            read_tracker: Mutex::new(FileReadTracker::default()),
            memory_store,
            display_state,
            spatial_engine,
            behavioral_store,
            computer_orchestrator,
            skill_catalog: Mutex::new(SkillTreeCatalog::new()),
            unlocked_tools: Mutex::new(BTreeSet::new()),
            unlocked_lru: Mutex::new(Vec::new()),
            pinned_tools: Mutex::new(BTreeSet::new()),
            evicted_tools: Mutex::new(Vec::new()),
            active_posture: Mutex::new(None),
            session_allowlist: Mutex::new(Vec::new()),
            constitution: Mutex::new(None),
            approval_gate: Mutex::new(None),
            approval_mutex: tokio::sync::Mutex::new(()),
            turn_approvals: Mutex::new(Vec::new()),
            turn_approval_wait_ms: std::sync::atomic::AtomicU64::new(0),
            forbid_swarm: std::sync::atomic::AtomicBool::new(false),
            forbid_orchestration_tools: std::sync::atomic::AtomicBool::new(false),
            max_concurrency: 8,
            joy_engine: Mutex::new(runtime.shared_joy_engine()),
            action_budget: Arc::new(ActionBudgetGuard::default()),
            observability: Arc::new(ObservabilityHub::default()),
            session_bus: Arc::new(StripedSessionBus::default()),
            action_journal: Mutex::new(None),
            job_queue: Mutex::new(None),
            desktop_bridge: Mutex::new(None),
            browser_bridge: Mutex::new(None),
            cua_snapshot_ledger: Arc::new(Mutex::new(CuaSnapshotLedger::new())),
            cua_capability_gate: Arc::new(Mutex::new(CuaCapabilityGate::default())),
            cua_session_bridge: Arc::new(Mutex::new(CuaSessionBridge::new())),
            cua_session_persistence: Mutex::new(None),
            cua_persist_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            cua_last_persisted_fp: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            cached_bot_coord_schema: Mutex::new(None),
            context_scope_key: Mutex::new("workspace:global".to_string()),
            pending_steering: Mutex::new(std::collections::VecDeque::with_capacity(16)),
            active_gui_lock_token: Mutex::new(None),
            read_only_cua_observer: std::sync::atomic::AtomicBool::new(false),
            auto_roll_plan: Arc::new(Mutex::new(None)),
            ffmpeg_media: Mutex::new(None),
            visual_context_ring: new_visual_context_ring(),
            bot_owner_id: Mutex::new("studio-main".to_string()),
            blackboard: Mutex::new(None),
            bot_dispatcher: Mutex::new(None),
            autopilot: Mutex::new(None),
            studio_projects: Mutex::new(None),
            project_bridge: Mutex::new(None),
            context_pool: Mutex::new(None),
            looping_engineer: Mutex::new(None),
            storage_dr: Mutex::new(None),
            workspace_cas: Mutex::new(None),
            active_delegation_depth: std::sync::atomic::AtomicU32::new(0),
            active_write_scope: Mutex::new(None),
            titan_firewall: Arc::new(TitanFirewallEngine::new()),
            agent_keychain: Arc::new(AgentKeychain::new_ephemeral()),
            active_session_id: Mutex::new("default".to_string()),
            journal_seq: Arc::new(std::sync::atomic::AtomicU64::new(1)),
        };
        for spec in builtin_tool_specs() {
            registry.register(spec);
        }
        registry
    }

    pub fn attach_action_journal(&self, journal: Arc<dyn IActionEventJournal>) {
        let next = journal.highest_seq().saturating_add(1);
        self.journal_seq
            .fetch_max(next, std::sync::atomic::Ordering::SeqCst);
        *lock_unpoison(&self.action_journal) = Some(journal);
    }

    pub fn attach_job_queue(&self, queue: Arc<dyn IJobQueue>) {
        *lock_unpoison(&self.job_queue) = Some(queue);
    }

    pub fn attach_looping_engineer(&self, eng: Arc<LoopingEngineerEngine>) {
        *lock_unpoison(&self.looping_engineer) = Some(eng);
    }

    pub fn attach_ffmpeg_media(&self, media: Arc<dyn IFfmpegMediaEngine>) {
        *lock_unpoison(&self.ffmpeg_media) = Some(media);
    }

    pub fn attach_cua_session_persistence(&self, store: Arc<dyn ICuaSessionPersistence>) {
        let loaded = store.load_scopes();
        if !loaded.is_empty() {
            *lock_unpoison(&self.cua_session_bridge) = CuaSessionBridge::from_scopes(loaded);
        }
        *lock_unpoison(&self.cua_session_persistence) = Some(store);
    }

    /// Attaches/detaches the live HUD desktop bridge. Attaching immediately pins CUA tools
    /// (`computer_use`, `browser_use`, `spatial_interact`) so HUD sessions skip `tool_search`
    /// discovery with 0 round-trips while non-HUD sessions stay strictly at 17 core tools.
    pub fn set_desktop_bridge(&self, bridge: Option<Arc<dyn IDesktopBridge>>) {
        let attached = bridge.is_some();
        *lock_unpoison(&self.desktop_bridge) = bridge;
        let mut pinned = lock_unpoison(&self.pinned_tools);
        if attached {
            for t in ["computer_use", "browser_use", "spatial_interact"] { pinned.insert(t); }
        } else if self.bot_owner_id() != "desktop-automator" {
            for t in ["computer_use", "browser_use", "spatial_interact"] { pinned.remove(t); }
        }
    }

    pub fn desktop_bridge(&self) -> Option<Arc<dyn IDesktopBridge>> {
        lock_unpoison(&self.desktop_bridge).clone()
    }

    pub fn set_browser_bridge(&self, bridge: Option<Arc<dyn IBrowserBridge>>) {
        *lock_unpoison(&self.browser_bridge) = bridge;
    }

    pub fn browser_bridge(&self) -> Option<Arc<dyn IBrowserBridge>> {
        lock_unpoison(&self.browser_bridge).clone()
    }

    pub fn set_active_gui_lock_token(&self, token_and_epoch: Option<(String, u64)>) {
        *lock_unpoison(&self.active_gui_lock_token) = token_and_epoch;
    }

    pub fn active_gui_lock_token(&self) -> Option<(String, u64)> {
        lock_unpoison(&self.active_gui_lock_token).clone()
    }

    /// Forks a per-bot isolated `ToolRegistry` sharing workspace-global infra `Arc`s while
    /// strictly isolating per-tenant memory, visual ring, posture, loop breaker, and read tracker.
    pub fn fork_for_bot(&self, bot_id: &str) -> Self {
        let isolated_memory = Arc::new(Mutex::new(MemoryStore::new()));
        let isolated_mem_sink = {
            let m = Arc::clone(&isolated_memory);
            Arc::new(move |k: &str, v: &str, cat: &str| {
                if let Ok(mut lock) = m.lock() {
                    lock.save_memory(k, v, cat);
                }
            })
        };
        let isolated_behavioral = Arc::new(Mutex::new(
            core_runtime().create_behavioral_store(Some(isolated_mem_sink)),
        ));
        let isolated_orchestrator = Arc::new(ComputerUseOrchestrator::new(
            Arc::clone(&self.display_state),
            Arc::clone(&self.spatial_engine),
            Arc::clone(&isolated_behavioral),
        ));
        let is_direct = bot_id.starts_with("direct-");
        let forked_snapshot_ledger = if is_direct {
            Arc::new(Mutex::new(CuaSnapshotLedger::new()))
        } else {
            Arc::clone(&self.cua_snapshot_ledger)
        };
        let forked = Self {
            specs: self.specs.clone(),
            ordered_names: self.ordered_names.clone(),
            cached_openai_schemas: self.cached_openai_schemas.clone(),
            parser: ToolCallArgParser::new(),
            // Share workspace master TransactionJournal so Arbiter (Rewind Chief / Undo Dungeon Master)
            // has full cross-bot visibility to checkpoint, undo, redo, and restore any bot's mutations.
            journal: Arc::clone(&self.journal),
            // G153 + G178: Share coherent workspace-global read cache & single-flight coalescer
            // (whitelisted strictly to pure filesystem/search read tools; zero tenant-scoped tools).
            cache: Arc::clone(&self.cache),
            coalescer: Arc::clone(&self.coalescer),
            governor: Mutex::new(ToolOutputGovernor::new()),
            loop_breaker: Mutex::new(ToolLoopBreaker::default()),
            read_tracker: Mutex::new(FileReadTracker::default()),
            memory_store: isolated_memory,
            display_state: Arc::clone(&self.display_state),
            spatial_engine: Arc::clone(&self.spatial_engine),
            behavioral_store: isolated_behavioral,
            computer_orchestrator: isolated_orchestrator,
            skill_catalog: Mutex::new(SkillTreeCatalog::new()),
            unlocked_tools: Mutex::new(BTreeSet::new()),
            unlocked_lru: Mutex::new(Vec::new()),
            pinned_tools: Mutex::new(if bot_id == "desktop-automator" {
                BTreeSet::from(["bot_coordinate", "computer_use", "browser_use", "spatial_interact", "vision_inspect"])
            } else {
                BTreeSet::from(["bot_coordinate"])
            }),
            evicted_tools: Mutex::new(Vec::new()),
            active_posture: Mutex::new(None),
            session_allowlist: Mutex::new(Vec::new()),
            constitution: Mutex::new(None),
            approval_gate: Mutex::new(None),
            approval_mutex: tokio::sync::Mutex::new(()),
            turn_approvals: Mutex::new(Vec::new()),
            turn_approval_wait_ms: std::sync::atomic::AtomicU64::new(0),
            forbid_swarm: std::sync::atomic::AtomicBool::new(
                self.forbid_swarm.load(std::sync::atomic::Ordering::Relaxed),
            ),
            forbid_orchestration_tools: std::sync::atomic::AtomicBool::new(
                self.forbid_orchestration_tools
                    .load(std::sync::atomic::Ordering::Relaxed),
            ),
            max_concurrency: self.max_concurrency,
            joy_engine: Mutex::new(lock_unpoison(&self.joy_engine).clone()),
            action_budget: Arc::clone(&self.action_budget),
            observability: Arc::clone(&self.observability),
            session_bus: Arc::clone(&self.session_bus),
            action_journal: Mutex::new(lock_unpoison(&self.action_journal).clone()),
            job_queue: Mutex::new(lock_unpoison(&self.job_queue).clone()),
            desktop_bridge: Mutex::new(lock_unpoison(&self.desktop_bridge).clone()),
            browser_bridge: Mutex::new(lock_unpoison(&self.browser_bridge).clone()),
            cua_snapshot_ledger: forked_snapshot_ledger,
            cua_capability_gate: Arc::clone(&self.cua_capability_gate),
            cua_session_bridge: Arc::clone(&self.cua_session_bridge),
            cua_session_persistence: Mutex::new(lock_unpoison(&self.cua_session_persistence).clone()),
            cua_persist_version: Arc::clone(&self.cua_persist_version),
            cua_last_persisted_fp: Arc::clone(&self.cua_last_persisted_fp),
            cached_bot_coord_schema: Mutex::new(None),
            context_scope_key: Mutex::new(format!("bot:{bot_id}")),
            pending_steering: Mutex::new(std::collections::VecDeque::with_capacity(16)),
            active_gui_lock_token: Mutex::new(None),
            read_only_cua_observer: std::sync::atomic::AtomicBool::new(false),
            auto_roll_plan: Arc::new(Mutex::new(None)),
            ffmpeg_media: Mutex::new(lock_unpoison(&self.ffmpeg_media).clone()),
            visual_context_ring: new_visual_context_ring(),
            bot_owner_id: Mutex::new(bot_id.to_string()),
            blackboard: Mutex::new(lock_unpoison(&self.blackboard).clone()),
            bot_dispatcher: Mutex::new(lock_unpoison(&self.bot_dispatcher).clone()),
            autopilot: Mutex::new(lock_unpoison(&self.autopilot).clone()),
            studio_projects: Mutex::new(lock_unpoison(&self.studio_projects).clone()),
            project_bridge: Mutex::new(lock_unpoison(&self.project_bridge).clone()),
            context_pool: Mutex::new(lock_unpoison(&self.context_pool).clone()),
            looping_engineer: Mutex::new(lock_unpoison(&self.looping_engineer).clone()),
            storage_dr: Mutex::new(lock_unpoison(&self.storage_dr).clone()),
            workspace_cas: Mutex::new(lock_unpoison(&self.workspace_cas).clone()),
            active_delegation_depth: std::sync::atomic::AtomicU32::new(0),
            active_write_scope: Mutex::new(None),
            titan_firewall: Arc::clone(&self.titan_firewall),
            agent_keychain: Arc::clone(&self.agent_keychain),
            active_session_id: Mutex::new(format!("bot:{bot_id}")),
            journal_seq: Arc::clone(&self.journal_seq),
        };
        if let Ok(specs) = self.unlocked_tools.lock() {
            *lock_unpoison(&forked.unlocked_tools) = specs.clone();
        }
        forked
    }

    /// Forks a swarm specialist registry sharing the parent's `CuaSessionBridge`, `IDesktopBridge`,
    /// `CuaCapabilityGate`, `IProjectContextBridge`, and `context_scope_key` so parallel swarm
    /// specialists coordinate through one anti-duplicate / finality ledger without leaking private memory.
    pub fn fork_for_swarm_specialist(&self, specialist_id: &str, parent_scope_key: &str) -> Self {
        let forked = self.fork_for_bot(&format!("swarm:{specialist_id}"));
        forked.set_context_scope_key(parent_scope_key);
        forked
    }

    fn register(&mut self, spec: ToolSpec) {
        self.ordered_names.push(spec.name);
        self.cached_openai_schemas
            .insert(spec.name, spec.to_openai_tool());
        self.specs.insert(spec.name, spec);
    }

    pub fn get_spec(&self, name: &str) -> Option<&ToolSpec> {
        self.specs.get(canonical_tool_name(name))
    }

    pub fn set_active_session_id(&self, session_id: &str) {
        *lock_unpoison(&self.active_session_id) = session_id.to_string();
    }

    pub fn active_session_id(&self) -> String {
        lock_unpoison(&self.active_session_id).clone()
    }

    pub fn list_specs(&self) -> Vec<&ToolSpec> {
        self.ordered_names
            .iter()
            .filter_map(|name| self.specs.get(name))
            .collect()
    }

    pub fn openai_tool_schemas(&self) -> Vec<Value> {
        self.list_specs()
            .iter()
            .map(|s| {
                self.cached_openai_schemas
                    .get(s.name)
                    .cloned()
                    .unwrap_or_else(|| s.to_openai_tool())
            })
            .collect()
    }

    pub fn select_relevant_tool_schemas(&self, prompt: &str) -> Vec<Value> {
        self.select_tool_schemas_for(prompt, false)
    }

    /// Selects relevant OpenAI tool schemas with bounded 8-slot LRU deferred unlocking and structural `engage_swarm` exclusion for specialists.
    pub fn select_tool_schemas_for(&self, prompt: &str, forbid_swarm: bool) -> Vec<Value> {
        self.select_or_peek_tool_schemas(prompt, forbid_swarm, true)
    }

    pub const ORCHESTRATION_TOOLS: &'static [&'static str] =
        &["bot_coordinate", "queue_control", "engage_swarm"];

    pub fn is_orchestration_tool(name: &str) -> bool {
        matches!(name, "bot_coordinate" | "queue_control" | "engage_swarm")
    }

    pub fn is_tool_forbidden(&self, name: &str, forbid_swarm: bool) -> bool {
        if (forbid_swarm || self.forbid_swarm.load(std::sync::atomic::Ordering::Acquire))
            && name == "engage_swarm"
        {
            return true;
        }
        self.forbid_orchestration_tools
            .load(std::sync::atomic::Ordering::Acquire)
            && Self::is_orchestration_tool(name)
    }

    /// Hard-bans all multi-agent orchestration, task-formation, and swarming tools
    /// (`bot_coordinate`, `queue_control`, `engage_swarm`) from schemas, `tool_search`,
    /// LRU unlocking, and execution dispatch.
    pub fn set_forbid_orchestration_tools(&self, forbid: bool) {
        self.forbid_orchestration_tools
            .store(forbid, std::sync::atomic::Ordering::Release);
        if forbid {
            self.forbid_swarm
                .store(true, std::sync::atomic::Ordering::Release);
            let mut pinned = lock_unpoison(&self.pinned_tools);
            for &name in Self::ORCHESTRATION_TOOLS {
                pinned.remove(name);
            }
            let mut unlocked = lock_unpoison(&self.unlocked_tools);
            for &name in Self::ORCHESTRATION_TOOLS {
                unlocked.remove(name);
            }
        }
    }

    fn cached_schema_for_bot(&self, spec: &ToolSpec, bot_owner: &str) -> Value {
        if spec.name == "bot_coordinate" {
            let mut slot = lock_unpoison(&self.cached_bot_coord_schema);
            if let Some((ref cached_owner, ref val)) = *slot {
                if cached_owner == bot_owner { return val.clone(); }
            }
            let raw = self.cached_openai_schemas.get(spec.name).cloned().unwrap_or_else(|| spec.to_openai_tool());
            let projected = crate::plumbing::wire_projection::project_bot_coordinate_schema_for_bot(bot_owner, &raw);
            *slot = Some((bot_owner.to_string(), projected.clone()));
            return projected;
        }
        self.cached_openai_schemas.get(spec.name).cloned().unwrap_or_else(|| spec.to_openai_tool())
    }

    /// Read-only view of currently active schemas (all core tools first, then unlocked deferred tools)
    /// without mutating LRU state — prevents mid-turn keyword re-unlocks from evicting `tool_search` tools.
    pub fn current_active_tool_schemas(&self, forbid_swarm: bool) -> Vec<Value> {
        let unlocked = lock_unpoison(&self.unlocked_tools);
        let pinned = lock_unpoison(&self.pinned_tools);
        let mut out = Vec::new();
        for spec in self.list_specs() {
            if spec.is_core && !self.is_tool_forbidden(spec.name, forbid_swarm) {
                out.push(self.cached_openai_schemas.get(spec.name).cloned().unwrap_or_else(|| spec.to_openai_tool()));
            }
        }
        let bot_owner = self.bot_owner_id();
        for spec in self.list_specs() {
            if !spec.is_core && (unlocked.contains(spec.name) || pinned.contains(spec.name)) && !self.is_tool_forbidden(spec.name, forbid_swarm) {
                out.push(self.cached_schema_for_bot(spec, &bot_owner));
            }
        }
        out
    }

    /// Read-only preview of tool schemas for `/context` & HUD inspection without mutating LRU state.
    pub fn peek_tool_schemas_for(&self, prompt: &str, forbid_swarm: bool) -> Vec<Value> {
        self.select_or_peek_tool_schemas(prompt, forbid_swarm, false)
    }

    fn select_or_peek_tool_schemas(
        &self,
        prompt: &str,
        forbid_swarm: bool,
        mutate_lru: bool,
    ) -> Vec<Value> {
        let lower = prompt.trim().to_lowercase();
        if lower.is_empty() {
            return self
                .list_specs()
                .into_iter()
                .filter(|spec| !self.is_tool_forbidden(spec.name, forbid_swarm))
                .map(|s| {
                    self.cached_openai_schemas
                        .get(s.name)
                        .cloned()
                        .unwrap_or_else(|| s.to_openai_tool())
                })
                .collect();
        }
        let has_word = |needle: &str| -> bool {
            let bytes = lower.as_bytes();
            let nb = needle.as_bytes();
            let mut pos = 0;
            while let Some(rel) = lower[pos..].find(needle) {
                let start = pos + rel;
                let end = start + nb.len();
                let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
                let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
                if left_ok && right_ok {
                    return true;
                }
                pos = start + 1;
            }
            false
        };
        let mut to_unlock = Vec::new();
        for spec in self.list_specs() {
            if spec.is_core || self.is_tool_forbidden(spec.name, forbid_swarm) {
                continue;
            }
            let matched = lower.contains(spec.name)
                || (matches!(spec.name, "list_skills" | "use_skill" | "skill_forge")
                    && (has_word("skill")
                        || has_word("skills")
                        || has_word("soul")
                        || has_word("skill_forge")))
                || (spec.name == "computer_use"
                    && (lower.contains("computer_use")
                        || has_word("gui")
                        || has_word("screenshot")
                        || has_word("clipboard")
                        || lower.contains("desktop window")
                        || lower.contains("on screen")
                        || lower.contains("click the button")
                        || lower.contains("click button")))
                || (spec.name == "browser_use"
                    && (has_word("browser")
                        || has_word("webpage")
                        || lower.contains("navigate to")
                        || lower.contains("chrome tab")
                        || lower.contains("open tab")
                        || lower.contains("next tab")
                        || lower.contains("previous tab")
                        || (lower.contains("switch to ") && has_word("tab"))))
                || (spec.name == "vision_inspect"
                    && (has_word("vision")
                        || lower.contains("inspect image")
                        || lower.contains("analyze image")
                        || lower.contains("image dimensions")
                        || lower.contains("generate_svg")
                        || lower.contains("generate_bmp")))
                || (spec.name == "engage_swarm"
                    && (has_word("swarm")
                        || has_word("legion")
                        || has_word("specialist")
                        || lower.contains("multi-agent")))
                || (spec.name == "spatial_interact"
                    && (has_word("spatial")
                        || has_word("bounding")
                        || lower.contains("occlu")
                        || lower.contains("spatial_interact")))
                || (spec.name == "get_workspace_diff"
                    && (lower.contains("workspace diff") || lower.contains("get_workspace_diff")))
                || (spec.name == "batch_replace_regex"
                    && (lower.contains("batch replace")
                        || lower.contains("replace across")
                        || lower.contains("batch_replace_regex")))
                || (spec.name == "move_file"
                    && (has_word("move_file") || lower.contains("rename file") || lower.contains("move file")))
                || (spec.name == "directory_tree" && lower.contains("directory tree"))
                || (spec.name == "file_info" && (has_word("sha256") || has_word("file_info")))
                || (spec.name == "edit_file_anchored"
                    && (lower.contains("anchored edit") || lower.contains("expectedanchor") || has_word("fnv")))
                || (spec.name == "workspace_hygiene"
                    && (has_word("hygiene")
                        || lower.contains("build cache")
                        || lower.contains("disk full")
                        || lower.contains("git gc")
                        || lower.contains("repo size")
                        || lower.contains("tsbuildinfo")))
                || (spec.name == "spider_check"
                    && (has_word("spider")
                        || lower.contains("code check")
                        || has_word("joyzoning")
                        || lower.contains("spi-")
                        || lower.contains("[layer:")))
                || (spec.name == "meow_joy"
                    && (lower.contains("meow-joy")
                        || lower.contains("meow_joy")
                        || has_word("joyzoning")
                        || lower.contains("docs-check")
                        || lower.contains("docs_check")
                        || lower.contains("visual-docs")
                        || lower.contains("visual_docs")
                        || lower.contains("repo rot")
                        || lower.contains("arch baseline")
                        || lower.contains("trust-integrity")
                        || lower.contains("zenith-long-horizon")
                        || lower.contains("sec-")
                        || lower.contains("spi-")
                        || lower.contains("pressure-cooker")
                        || lower.contains("pressure_cooker")
                        || lower.contains("downward pressure")
                        || lower.contains("dogfood-qa")
                        || lower.contains("dogfood_qa")))
                || (spec.name == "xai_native"
                    && crate::core::xai_tools::matches_xai_native_keywords(&lower))
                || (spec.name == "bot_coordinate"
                    && (has_word("arbiter")
                        || has_word("handoff")
                        || has_word("kanban")
                        || has_word("blackboard")
                        || lower.contains("triangul")));
            if matched {
                to_unlock.push(spec.name);
            }
        }
        if mutate_lru {
            for name in &to_unlock {
                self.touch_unlocked_lru(name);
            }
        }
        let unlocked = lock_unpoison(&self.unlocked_tools);
        let pinned = lock_unpoison(&self.pinned_tools);
        let mut out = Vec::new();
        for spec in self.list_specs() {
            if spec.is_core && !self.is_tool_forbidden(spec.name, forbid_swarm) {
                out.push(
                    self.cached_openai_schemas
                        .get(spec.name)
                        .cloned()
                        .unwrap_or_else(|| spec.to_openai_tool()),
                );
            }
        }
        let bot_owner = self.bot_owner_id();
        for spec in self.list_specs() {
            if !spec.is_core
                && !self.is_tool_forbidden(spec.name, forbid_swarm)
                && (unlocked.contains(spec.name)
                    || pinned.contains(spec.name)
                    || (!mutate_lru && to_unlock.contains(&spec.name)))
            {
                out.push(self.cached_schema_for_bot(spec, &bot_owner));
            }
        }
        out
    }

    pub fn set_joy_engine(&self, joy: Arc<dyn IJoyEngine>) {
        *lock_unpoison(&self.joy_engine) = joy;
    }

    pub fn joy_engine(&self) -> Arc<dyn IJoyEngine> {
        lock_unpoison(&self.joy_engine).clone()
    }

    pub fn unlock_tool_by_name(&self, name: &str) {
        if self.is_tool_forbidden(name, false) {
            return;
        }
        if let Some(spec) = self.get_spec(name) {
            if !spec.is_core {
                self.touch_unlocked_lru(spec.name);
            }
        }
    }

    pub fn clear_turn_approval_gate(&self) {
        *lock_unpoison(&self.approval_gate) = None;
    }

    pub fn configure_turn_security(
        &self,
        posture: Option<ExecutionPosture>,
        constitution: Option<RepoConstitution>,
        approval_gate: Option<ApprovalGateCallback>,
    ) {
        *lock_unpoison(&self.active_posture) = posture;
        *lock_unpoison(&self.constitution) = constitution;
        *lock_unpoison(&self.approval_gate) = approval_gate;
        lock_unpoison(&self.turn_approvals).clear();
        self.turn_approval_wait_ms
            .store(0, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn turn_approval_wait_ms(&self) -> u64 {
        self.turn_approval_wait_ms
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn effective_posture_for(&self, authority: ExecutionAuthorityLevel) -> ExecutionPosture {
        if let Some(p) = *lock_unpoison(&self.active_posture) {
            return p;
        }
        match authority {
            ExecutionAuthorityLevel::Strict | ExecutionAuthorityLevel::Interactive => {
                ExecutionPosture::Ask
            }
            ExecutionAuthorityLevel::Balanced => ExecutionPosture::AcceptEdits,
            ExecutionAuthorityLevel::HighThroughput | ExecutionAuthorityLevel::Autonomous => {
                ExecutionPosture::AutoReview
            }
        }
    }

    pub fn begin_turn(&self, turn_count: u64) {
        if let Ok(mut j) = self.journal.lock() { j.set_turn_id(&format!("turn_{turn_count}")); }
        if let Ok(mut lb) = self.loop_breaker.lock() { lb.reset(); }
    }

    pub fn end_task(&self) {
        if let Ok(mut c) = self.cache.lock() { c.clear(); }
        if let Ok(mut g) = self.governor.lock() { g.clear(); }
        if let Ok(mut u) = self.unlocked_tools.lock() { u.clear(); }
        if let Ok(mut lru) = self.unlocked_lru.lock() { lru.clear(); }
        if let Ok(mut ev) = self.evicted_tools.lock() { ev.clear(); }
        if let Ok(mut rt) = self.read_tracker.lock() { rt.reset_stamps(); }
    }
}

impl IToolExecutor for ToolRegistry {
    fn execute_batch_contract<'a>(
        &'a self,
        calls: &'a [ScheduledToolCall],
        cwd: &'a Path,
        authority: ExecutionAuthorityLevel,
        cancel_token: Option<&'a CancellationToken>,
    ) -> BoxFuture<'a, Vec<ToolExecutionRecord>> {
        Box::pin(async move {
            self.execute_batch(calls, cwd, authority, cancel_token)
                .await
        })
    }
}
