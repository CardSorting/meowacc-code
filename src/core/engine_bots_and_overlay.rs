// [LAYER: CORE]
//! Bot-isolation fork constructor (`AgentEngine::fork_for_bot`), nested `HEAV3NS-OVER` desktop
//! bridge, phase/media orchestration, and shared-computer Bot Studio accessors (`G1`, `G2`, `G5`).

use crate::core::autopilot_orchestrator::AutopilotOrchestrator;
use crate::core::bot_dispatcher::BotJobDispatcher;
use crate::core::engine::AgentEngine;
use crate::core::engine_state::generate_session_cache_key;
use crate::core::media_orchestrator::dispatch_media_action;
use crate::core::phase_orchestrator::dispatch_phase_plan_action;
use crate::core::request_queue::RuntimeRequestQueue;
use crate::core::session_store::{SessionCompactor, SessionStore};
use crate::domain::compaction::CompactionPolicy;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::{IBotRosterStore, IBrowserBridge, IDesktopBridge, IFfmpegMediaEngine, IWorkspaceBlackboard};
use crate::domain::prefix_and_manifest::PrefixStabilityTracker;
use crate::domain::profiles::AgentProfile;
use crate::domain::types::bot_types::BotProfile;
use crate::domain::types::messages::{estimate_messages_tokens, Role, SessionMessage};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::liveness_guard::DecisionLivenessGuard;
use crate::plumbing::sequence_guard::ActionSequenceGuard;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

impl AgentEngine {
    /// Creates an isolated per-bot interactive `AgentEngine` lane (`G1`, `G2`, `G176`):
    /// - **Reuses** parent workspace infra `Arc`s (ZERO duplicate WAL opens!).
    /// - **Strictly isolates** `session`, `memory` (tenant-private `MemoryStore`), `vfs`,
    ///   `visual_context_ring`, `auto_roll_plan`, `ToolRegistry` turn-approval gate,
    ///   `prefix_tracker`, `prompt_cache_key`, `active_posture`, and `active_profile`.
    pub fn fork_for_bot(&self, bot: &BotProfile, bot_workspace: PathBuf) -> Self {
        self.fork_bot_lane(bot, bot_workspace, None)
    }

    /// Creates a hermetically sealed, ephemeral per-job `AgentEngine` lane (`G175`, `G176`):
    /// - Never loads or mutates the bot's interactive human chat thread!
    /// - Dedicated `session_id = "bot:<bot_id>:job:<job_id>"`, fresh `MemoryStore`, fresh
    ///   `visual_context_ring`, fresh `PrefixStabilityTracker`, and unique `prompt_cache_key`.
    /// - Dropped on job completion/termination so zero residual state leaks across jobs!
    pub fn fork_for_bot_job(
        &self,
        bot: &BotProfile,
        bot_workspace: PathBuf,
        job_id: &str,
    ) -> Self {
        self.fork_bot_lane(bot, bot_workspace, Some(job_id))
    }

    fn fork_bot_lane(
        &self,
        bot: &BotProfile,
        bot_workspace: PathBuf,
        ephemeral_job_id: Option<&str>,
    ) -> Self {
        let rt = core_runtime();
        let mut cfg = lock_unpoison(&self.config).clone();
        if !bot.system_prompt.trim().is_empty() {
            cfg.system_prompt = bot.system_prompt.clone();
        }
        if let Some(ref model) = bot.model_override {
            if !model.trim().is_empty() {
                cfg.model_name = model.clone();
            }
        }
        let parent_provider = cfg.provider.clone();
        let mut override_route = None;
        if let Some(ref prov) = bot.provider_override {
            let trimmed = prov.trim();
            if !trimmed.is_empty() {
                let canon_parent =
                    crate::domain::types::provider_registry::canonicalize_provider_id(
                        &parent_provider,
                    );
                let route = crate::domain::types::provider_registry::resolve_provider_route(
                    trimmed,
                    None,
                    None,
                    None,
                    None,
                    Some(&parent_provider),
                    None,
                    &cfg.provider_keys,
                    &cfg.provider_endpoints,
                    |env_key| std::env::var(env_key).ok(),
                );
                cfg.provider = route.provider_id.clone();
                if route.provider_id != canon_parent {
                    cfg.api_endpoint = route.api_endpoint.clone();
                    cfg.api_key = route.api_key.clone();
                    cfg.wire_dialect = None;
                    if bot
                        .model_override
                        .as_deref()
                        .is_none_or(|m| m.trim().is_empty())
                    {
                        cfg.model_name = route.model_name.clone();
                    }
                    override_route = Some(route);
                }
            }
        }
        cfg.profile_id = Some(bot.profile_id.clone());

        let session_id = match ephemeral_job_id {
            Some(jid) => format!("bot:{}:job:{jid}", bot.id),
            None => format!("bot:{}", bot.id),
        };
        let mut session = SessionStore::new(session_id, &bot_workspace, None);
        session.add_message(SessionMessage::new(Role::System, cfg.system_prompt.clone()));
        // G175: Only the interactive chat lane restores human chat history; ephemeral Kanban jobs
        // start strictly clean so background work and human chats NEVER cross-contaminate!
        // Bound hydrated history to a crisp token/message envelope so a long persisted thread
        // (e.g., 100+ historical automation turns) NEVER saturates Round 0 TTFT or confuses models.
        const MAX_HYDRATED_BOT_THREAD_MESSAGES: usize = 16;
        const MAX_HYDRATED_BOT_THREAD_TOKENS: usize = 8_000;
        const TARGET_HYDRATED_BOT_THREAD_TOKENS: usize = 5_500;
        if ephemeral_job_id.is_none() {
            let sys_tokens = estimate_messages_tokens(session.messages());
            for mut msg in self.bot_roster.load_thread(&bot.id) {
                if msg.role != Role::System {
                    if msg.role == Role::Assistant {
                        msg.content = heav3ns_shield::wrap_with_epistemic_fence(
                            &format!("historical_bot_thread:{}", bot.id),
                            heav3ns_shield::EpistemicProvenanceTier::ReportedInPriorWork,
                            &["workspace_disk_truth".to_string()],
                            &msg.content,
                        );
                    }
                    session.add_message(msg);
                }
            }
            let history_tokens = estimate_messages_tokens(session.messages()).saturating_sub(sys_tokens);
            if session.messages().len() > MAX_HYDRATED_BOT_THREAD_MESSAGES + 1
                || history_tokens > MAX_HYDRATED_BOT_THREAD_TOKENS
            {
                let compactor = SessionCompactor::default();
                let _ = session.compact_session(
                    &compactor,
                    &CompactionPolicy {
                        max_messages: Some(MAX_HYDRATED_BOT_THREAD_MESSAGES),
                        max_input_tokens: Some(sys_tokens + MAX_HYDRATED_BOT_THREAD_TOKENS),
                        trigger_input_tokens: Some(sys_tokens + MAX_HYDRATED_BOT_THREAD_TOKENS),
                        target_input_tokens: Some(sys_tokens + TARGET_HYDRATED_BOT_THREAD_TOKENS),
                        preserve_recent_turns: 2,
                        summary_max_tokens: 1_200,
                        force: true,
                        ..Default::default()
                    },
                );
                let after_tokens = estimate_messages_tokens(session.messages()).saturating_sub(sys_tokens);
                if after_tokens > MAX_HYDRATED_BOT_THREAD_TOKENS {
                    let trimmed = SessionCompactor::truncate_to_token_budget(
                        session.messages(),
                        sys_tokens + MAX_HYDRATED_BOT_THREAD_TOKENS,
                    );
                    session.clear();
                    for m in trimmed {
                        session.add_message(m);
                    }
                }
            }
        }

        let is_direct_conversational =
            bot.profile_id == "direct-conversational" || bot.id.starts_with("direct-");
        let is_deliberation_locked_project = bot.id.starts_with("project-")
            && bot.default_posture == crate::domain::types::runtime::ExecutionPosture::Plan;
        let context_scope = if is_direct_conversational {
            crate::domain::types::context_bridge_types::ContextScope::DirectPrivate {
                session_key: bot.id.clone(),
            }
        } else if let Some(pid) = bot
            .id
            .strip_prefix("project-")
            .and_then(|s| s.strip_suffix("-lead"))
        {
            crate::domain::types::context_bridge_types::ContextScope::ProjectScoped {
                project_id: pid.to_string(),
                mission_id: bot.mission_id.clone(),
            }
        } else if let Some(ref mid) = bot.mission_id {
            if let Some(proj) = self.studio_projects.find_project_by_mission_id(mid) {
                crate::domain::types::context_bridge_types::ContextScope::ProjectScoped {
                    project_id: proj.id,
                    mission_id: Some(mid.clone()),
                }
            } else {
                crate::domain::types::context_bridge_types::ContextScope::WorkspaceGlobal
            }
        } else {
            crate::domain::types::context_bridge_types::ContextScope::WorkspaceGlobal
        };
        let forked_tools = Arc::new(self.tools.fork_for_bot(&bot.id));
        let cua_scope_key = match &context_scope {
            crate::domain::types::context_bridge_types::ContextScope::DirectPrivate {
                session_key,
            } => format!("direct:{session_key}"),
            crate::domain::types::context_bridge_types::ContextScope::ProjectScoped {
                project_id,
                ..
            } => format!("project:{project_id}"),
            crate::domain::types::context_bridge_types::ContextScope::WorkspaceGlobal => {
                "workspace:global".to_string()
            }
        };
        forked_tools.set_context_scope_key(cua_scope_key);
        let is_read_only_role = bot.default_posture == crate::domain::types::runtime::ExecutionPosture::Plan
            || matches!(
                bot.profile_id.as_str(),
                "observer" | "guided" | "watch" | "guarded-observer" | "research" | "readonly" | "read-only" | "plan" | "research-readonly"
            );
        if is_read_only_role {
            forked_tools
                .read_only_cua_observer
                .store(true, std::sync::atomic::Ordering::Release);
        }
        let is_project_scoped = matches!(
            context_scope,
            crate::domain::types::context_bridge_types::ContextScope::ProjectScoped { .. }
        );
        if is_direct_conversational {
            forked_tools.pin_direct_chat_native_tools();
            // Hermetically detach multi-bot global blackboard so Direct Chat file writes NEVER bleed into Projects!
            forked_tools.detach_blackboard();
        } else if is_deliberation_locked_project {
            forked_tools.set_forbid_orchestration_tools(true);
            forked_tools.detach_blackboard();
        } else if is_project_scoped {
            // CTG-002: ProjectScoped specialists coordinate strictly via isolated per-project
            // `ProjectContextBridge`, never reading/writing workspace-global `blackboard.jsonb`!
            forked_tools.detach_blackboard();
            forked_tools.pin_tools_for_bot(&bot.id, bot.tier);
        } else {
            forked_tools.pin_tools_for_bot(&bot.id, bot.tier);
        }
        let isolated_memory = Arc::clone(&forked_tools.memory_store);
        let resolved_profile =
            AgentProfile::resolve(&bot.profile_id).unwrap_or_else(AgentProfile::default_profile);
        let cache_key = match ephemeral_job_id {
            Some(jid) => format!(
                "bot-{}-job-{}-{}",
                bot.id,
                jid,
                generate_session_cache_key(&bot_workspace)
            ),
            None => format!(
                "bot-{}-{}",
                bot.id,
                generate_session_cache_key(&bot_workspace)
            ),
        };
        let cas = if bot_workspace == self.workspace_root {
            Arc::clone(&self.cas)
        } else {
            let dedicated = Arc::new(Mutex::new(rt.create_workspace_cas(&bot_workspace)));
            forked_tools.attach_workspace_cas(Arc::clone(&dedicated));
            dedicated
        };
        let provider = if let Some(route) =
            override_route.filter(|_| !parent_provider.eq_ignore_ascii_case("scripted"))
        {
            let is_custom_endpoint = cfg.provider_endpoints.contains_key(&route.provider_id);
            rt.create_http_provider(
                route.provider_id,
                cfg.api_endpoint.clone(),
                cfg.api_key.clone(),
                cfg.provider_timeout_ms,
                Some(route.wire_dialect),
                is_custom_endpoint,
            )
        } else {
            lock_unpoison(&self.provider).clone()
        };
        let joy = lock_unpoison(&self.joy_engine).clone();
        let tele = lock_unpoison(&self.telemetry_sink).clone();
        let sov_tele = lock_unpoison(&self.sovereign_telemetry).clone();
        let next_seq = self.journal_seq.load(Ordering::Relaxed);

        Self {
            workspace_root: bot_workspace,
            config: Mutex::new(cfg),
            session: Mutex::new(session),
            vfs: Mutex::new(rt.create_session_vfs()),
            memory: isolated_memory,
            compactor: SessionCompactor::default(),
            tools: forked_tools,
            provider: Mutex::new(provider),
            queue: Arc::new(RuntimeRequestQueue::default()),
            snapshots: Mutex::new(Vec::new()),
            snapshot_cas_map: Mutex::new(BTreeMap::new()),
            cas,
            prefix_tracker: Mutex::new(PrefixStabilityTracker::default()),
            pinned_system_prompt: Mutex::new(None),
            last_prefix_status: Mutex::new("uninitialized".to_string()),
            active_posture: Mutex::new(Some(bot.default_posture)),
            active_profile: Mutex::new(resolved_profile),
            profile_explicitly_selected: AtomicBool::new(true),
            ci_gate_runner: Arc::clone(&self.ci_gate_runner),
            has_custom_ci_gate: self.has_custom_ci_gate,
            turn_receipts: Mutex::new(Vec::new()),
            frame_counter: AtomicU64::new(0),
            event_seq: AtomicU64::new(0),
            prompt_cache_key: Mutex::new(cache_key),
            session_clock: Mutex::new((now_ms(), 0, 0, 0)),
            forbid_swarm_delegation: self.forbid_swarm_delegation
                || is_direct_conversational
                || is_deliberation_locked_project,
            telemetry_sink: Mutex::new(tele),
            sovereign_telemetry: Mutex::new(sov_tele),
            hygiene: Arc::clone(&self.hygiene),
            joy_engine: Mutex::new(joy),
            equilibrium: Arc::clone(&self.equilibrium),
            lifecycle_gate: Arc::clone(&self.lifecycle_gate),
            session_bus: Arc::clone(&self.session_bus),
            observability: Arc::clone(&self.observability),
            liveness_guard: Mutex::new(DecisionLivenessGuard::default()),
            action_budget: Arc::clone(&self.action_budget),
            action_sequence_guard: Mutex::new(ActionSequenceGuard::default()),
            action_journal: Arc::clone(&self.action_journal),
            storage_dr: Arc::clone(&self.storage_dr),
            job_queue: Arc::clone(&self.job_queue),
            bot_roster: Arc::clone(&self.bot_roster),
            studio_projects: Arc::clone(&self.studio_projects),
            project_bridge: Arc::clone(&self.project_bridge),
            context_scope,
            last_bridge_epoch: AtomicU64::new(0),
            last_cua_bridge_epoch: AtomicU64::new(0),
            bot_dispatcher: Arc::clone(&self.bot_dispatcher),
            blackboard: Arc::clone(&self.blackboard),
            autopilot: Arc::clone(&self.autopilot),
            context_pool: Arc::clone(&self.context_pool),
            looping_engineer: Arc::clone(&self.looping_engineer),
            work_coordinator: Arc::clone(&self.work_coordinator),
            bot_id: bot.id.clone(),
            last_blackboard_epoch: AtomicU64::new(0),
            ffmpeg_media: Arc::clone(&self.ffmpeg_media),
            journal_seq: AtomicU64::new(next_seq),
            entitled_permissions: Mutex::new(None),
            failover_state: Arc::clone(&self.failover_state),
        }
    }

    pub fn create_desktop_bridge() -> Arc<dyn IDesktopBridge> {
        core_runtime().create_desktop_bridge()
    }

    /// IC-001 / `CTG-006`: Deterministic session input-manifest isolation verifier ensuring
    /// retired or cross-scope source artifacts never leak into downstream specialist sessions.
    pub fn verify_session_isolation_manifest(
        &self,
        delivered_artifacts: &[String],
        forbidden_sources: &[String],
        required_ground_truth: &[String],
    ) -> heav3ns_shield::IsolationManifestVerdict {
        heav3ns_shield::verify_session_isolation_manifest(
            delivered_artifacts,
            forbidden_sources,
            required_ground_truth,
        )
    }

    /// Origin-verified `remember:` shortcut (`EPI-005`): permits human-direct memory writes
    /// while refusing autonomous project/job prompt hijacking and stripping Trojan Unicode.
    pub(crate) fn try_handle_direct_remember(
        &self,
        raw_prompt: &str,
        frame_index: u64,
        started_ms: u64,
        active_model: &str,
    ) -> Option<crate::domain::types::tick_result::EngineTickResult> {
        let allow_direct_remember = !self.bot_id.contains(":job:")
            && !matches!(
                self.context_scope,
                crate::domain::types::context_bridge_types::ContextScope::ProjectScoped { .. }
            );
        if !allow_direct_remember {
            return None;
        }
        let fact = raw_prompt
            .trim()
            .strip_prefix("remember:")
            .or_else(|| raw_prompt.trim().strip_prefix("Remember:"))
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        let clean_fact = heav3ns_shield::strip_trojan_unicode(fact);
        let entry = self
            .memory
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .save_memory(format!("fact_{}", now_ms()), &clean_fact, "observed_user_fact");
        let reply = format!("Saved to LUMI-MEMORY/1 ({}): {}", entry.key, entry.value);
        Some(crate::domain::types::tick_result::EngineTickResult {
            frame_index,
            outcome: crate::domain::types::runtime::EngineTickOutcome::Completed,
            active_model: active_model.to_string(),
            is_fallback_model: false,
            is_slash_command: false,
            composed_prompt: raw_prompt.to_string(),
            response: reply,
            tool_results: Vec::new(),
            safe_to_retry: Some(true),
            duration_ms: now_ms().saturating_sub(started_ms),
            receipt: None,
        })
    }

    pub fn set_desktop_bridge(&self, bridge: Option<Arc<dyn IDesktopBridge>>) {
        self.tools.set_desktop_bridge(bridge);
    }

    pub fn desktop_bridge(&self) -> Option<Arc<dyn IDesktopBridge>> {
        self.tools.desktop_bridge()
    }

    pub fn set_browser_bridge(&self, bridge: Option<Arc<dyn IBrowserBridge>>) {
        self.tools.set_browser_bridge(bridge);
    }

    pub fn browser_bridge(&self) -> Option<Arc<dyn IBrowserBridge>> {
        self.tools.browser_bridge()
    }

    pub fn bot_roster(&self) -> &Arc<dyn IBotRosterStore> {
        &self.bot_roster
    }

    pub fn studio_projects(&self) -> &Arc<dyn crate::domain::interfaces::IStudioProjectStore> {
        &self.studio_projects
    }

    pub fn project_bridge(&self) -> &Arc<dyn crate::domain::interfaces::IProjectContextBridge> {
        &self.project_bridge
    }

    pub fn context_scope(&self) -> &crate::domain::types::context_bridge_types::ContextScope {
        &self.context_scope
    }

    pub fn bot_dispatcher(&self) -> &Arc<BotJobDispatcher> {
        &self.bot_dispatcher
    }

    pub fn blackboard(&self) -> &Arc<dyn IWorkspaceBlackboard> {
        &self.blackboard
    }

    pub fn autopilot(&self) -> &Arc<AutopilotOrchestrator> {
        &self.autopilot
    }

    pub fn context_pool(&self) -> &Arc<dyn crate::domain::interfaces::IBotContextPoolStore> {
        &self.context_pool
    }

    pub fn looping_engineer(&self) -> &Arc<crate::core::looping_evolution::LoopingEngineerEngine> {
        &self.looping_engineer
    }

    pub fn bot_id(&self) -> &str {
        &self.bot_id
    }

    /// Resets ephemeral per-job conversation messages while preserving the bot's system prompt
    /// and resetting bridge delta cursors so the fresh job immediately receives current settled
    /// CUA/Project context deltas instead of duplicating prior job work (`G169`).
    pub fn reset_ephemeral_job_session(&self) {
        let sys_prompt = lock_unpoison(&self.config).system_prompt.clone();
        let mut sess = lock_unpoison(&self.session);
        sess.clear();
        sess.add_message(SessionMessage::new(Role::System, sys_prompt));
        self.last_cua_bridge_epoch.store(0, Ordering::Relaxed);
        self.last_bridge_epoch.store(0, Ordering::Relaxed);
        self.last_blackboard_epoch.store(0, Ordering::Relaxed);
    }

    pub fn ffmpeg_media(&self) -> &Arc<dyn IFfmpegMediaEngine> {
        &self.ffmpeg_media
    }

    pub fn sync_native_desktop_observation(&self, obs: &Value) {
        if let Ok(mut disp) = self.tools.display_state.lock() {
            disp.sync_from_native_observation(obs);
        }
    }

    pub fn execute_phase_action(&self, args: &Map<String, Value>) -> Result<Value, String> {
        dispatch_phase_plan_action(&self.tools.auto_roll_plan, args).map(|(v, _)| v)
    }

    /// Enqueues a live mid-run user steering instruction (bounded to 16 entries) so the very next
    /// LLM round in `compose_round_prompt_and_prefix` receives it without breaking KV-cache prefix.
    pub fn push_live_steering(&self, instruction: &str) -> usize {
        let trimmed = instruction.trim();
        if trimmed.is_empty() {
            return lock_unpoison(&self.tools.pending_steering).len();
        }
        let mut q = lock_unpoison(&self.tools.pending_steering);
        if q.len() >= 16 {
            q.pop_front();
        }
        q.push_back(trimmed.to_string());
        q.len()
    }

    /// Drains all queued live steering instructions for injection at the tail of the current round.
    pub fn drain_live_steering(&self) -> Vec<String> {
        let mut q = lock_unpoison(&self.tools.pending_steering);
        q.drain(..).collect()
    }

    /// Returns the unified, tenant-isolated CUA Context Packet across all wired CUA subsystems,
    /// including live Curated Ephemeral Trace Pathway Factory manifest & reclamation telemetry.
    pub fn cua_context_packet(&self) -> Value {
        let mut packet = self.tools.build_unified_cua_context_packet();
        if let Some(obj) = packet.as_object_mut() {
            let sess = lock_unpoison(&self.session);
            obj.insert(
                "ephemeralTracePathway".to_string(),
                crate::core::ephemeral_pathways::EphemeralPathwayOrchestrator::telemetry_packet(&sess),
            );
        }
        packet
    }

    /// Reconciles CUA claims, knowledge revisions, and cryptographic settlement chain integrity.
    pub fn reconcile_cua_session(
        &self,
        force_abort_in_progress: bool,
    ) -> crate::domain::cua_session_bridge::CuaReconciliationReport {
        self.tools.reconcile_cua_session(force_abort_in_progress)
    }

    /// Seals verified CUA work to `Finalized` with a SHA-256 finality seal hash.
    pub fn finalize_cua_session(
        &self,
        summary: &str,
    ) -> crate::domain::cua_session_bridge::CuaReconciliationReport {
        self.tools.finalize_cua_session(summary)
    }

    /// Invalidates in-flight CUA claims and marks active desktop facts `UserOverridden` on human takeover.
    pub fn notify_cua_human_override(&self, reason: &str) -> usize {
        self.tools.notify_cua_human_override(reason)
    }

    pub fn reconcile_cua_scope_by_key(
        &self,
        scope_key: &str,
        force_abort_in_progress: bool,
    ) -> crate::domain::cua_session_bridge::CuaReconciliationReport {
        self.tools
            .reconcile_cua_scope(scope_key, force_abort_in_progress)
    }

    pub fn finalize_cua_scope_by_key(
        &self,
        scope_key: &str,
        summary: &str,
    ) -> crate::domain::cua_session_bridge::CuaReconciliationReport {
        self.tools.finalize_cua_scope(scope_key, summary)
    }

    pub fn sweep_orphaned_cua_scopes(
        &self,
        retained_project_ids: &std::collections::BTreeSet<String>,
        retained_thread_keys: &std::collections::BTreeSet<String>,
    ) -> usize {
        self.tools
            .sweep_orphaned_cua_scopes(retained_project_ids, retained_thread_keys)
    }

    /// Forks a Legion swarm specialist `AgentEngine` inheriting this engine's exact `ContextScope`
    /// and shared workspace storage handles (ZERO duplicate WAL opens, ZERO cross-scope bleed!).
    pub(crate) fn fork_for_swarm_specialist(
        &self,
        specialist_id: &str,
        cfg: crate::domain::types::runtime::AgentConfig,
        child_tools: Arc<crate::core::tool_registry::ToolRegistry>,
    ) -> Self {
        let rt = core_runtime();
        let mut session = SessionStore::new(
            format!("swarm:{specialist_id}"),
            &self.workspace_root,
            None,
        );
        session.add_message(SessionMessage::new(Role::System, cfg.system_prompt.clone()));
        let isolated_memory = Arc::clone(&child_tools.memory_store);
        let provider = lock_unpoison(&self.provider).clone();
        let joy = lock_unpoison(&self.joy_engine).clone();
        let tele = lock_unpoison(&self.telemetry_sink).clone();
        let sov_tele = lock_unpoison(&self.sovereign_telemetry).clone();
        let active_profile = self.active_profile();
        let active_posture = *lock_unpoison(&self.active_posture);
        let cache_key = format!(
            "swarm-{specialist_id}-{}",
            generate_session_cache_key(&self.workspace_root)
        );
        Self {
            workspace_root: self.workspace_root.clone(),
            config: Mutex::new(cfg),
            session: Mutex::new(session),
            vfs: Mutex::new(rt.create_session_vfs()),
            memory: isolated_memory,
            compactor: SessionCompactor::default(),
            tools: child_tools,
            provider: Mutex::new(provider),
            queue: Arc::new(RuntimeRequestQueue::default()),
            snapshots: Mutex::new(Vec::new()),
            snapshot_cas_map: Mutex::new(BTreeMap::new()),
            cas: Arc::clone(&self.cas),
            prefix_tracker: Mutex::new(PrefixStabilityTracker::default()),
            pinned_system_prompt: Mutex::new(None),
            last_prefix_status: Mutex::new("uninitialized".to_string()),
            active_posture: Mutex::new(active_posture),
            active_profile: Mutex::new(active_profile),
            profile_explicitly_selected: AtomicBool::new(
                self.profile_explicitly_selected.load(Ordering::SeqCst),
            ),
            ci_gate_runner: Arc::clone(&self.ci_gate_runner),
            has_custom_ci_gate: self.has_custom_ci_gate,
            turn_receipts: Mutex::new(Vec::new()),
            frame_counter: AtomicU64::new(0),
            event_seq: AtomicU64::new(0),
            prompt_cache_key: Mutex::new(cache_key),
            session_clock: Mutex::new((now_ms(), 0, 0, 0)),
            forbid_swarm_delegation: true,
            telemetry_sink: Mutex::new(tele),
            sovereign_telemetry: Mutex::new(sov_tele),
            hygiene: Arc::clone(&self.hygiene),
            joy_engine: Mutex::new(joy),
            equilibrium: Arc::clone(&self.equilibrium),
            lifecycle_gate: Arc::clone(&self.lifecycle_gate),
            session_bus: Arc::clone(&self.session_bus),
            observability: Arc::clone(&self.observability),
            liveness_guard: Mutex::new(DecisionLivenessGuard::default()),
            action_budget: Arc::clone(&self.action_budget),
            action_sequence_guard: Mutex::new(ActionSequenceGuard::default()),
            action_journal: Arc::clone(&self.action_journal),
            storage_dr: Arc::clone(&self.storage_dr),
            job_queue: Arc::clone(&self.job_queue),
            bot_roster: Arc::clone(&self.bot_roster),
            studio_projects: Arc::clone(&self.studio_projects),
            project_bridge: Arc::clone(&self.project_bridge),
            context_scope: self.context_scope.clone(),
            last_bridge_epoch: AtomicU64::new(0),
            last_cua_bridge_epoch: AtomicU64::new(0),
            bot_dispatcher: Arc::clone(&self.bot_dispatcher),
            blackboard: Arc::clone(&self.blackboard),
            autopilot: Arc::clone(&self.autopilot),
            context_pool: Arc::clone(&self.context_pool),
            looping_engineer: Arc::clone(&self.looping_engineer),
            work_coordinator: Arc::clone(&self.work_coordinator),
            bot_id: format!("swarm:{specialist_id}"),
            last_blackboard_epoch: AtomicU64::new(0),
            ffmpeg_media: Arc::clone(&self.ffmpeg_media),
            journal_seq: AtomicU64::new(self.journal_seq.load(Ordering::Relaxed)),
            entitled_permissions: Mutex::new(None),
            failover_state: Arc::clone(&self.failover_state),
        }
    }

    pub fn execute_media_action(&self, args: &Map<String, Value>) -> Result<Value, String> {
        dispatch_media_action(
            self.ffmpeg_media.as_ref(),
            &self.tools.visual_context_ring,
            args,
        )
        .map(|(v, _)| v)
    }

    pub fn probe_os_desktop_capabilities(&self) -> Value {
        let probe = self.ffmpeg_media.probe_capabilities();
        let browser_probe = self.browser_bridge().map(|b| b.probe_status());
        json!({
            "os": std::env::consts::OS,
            "ffmpegAvailable": probe.available,
            "ffmpegPath": probe.ffmpeg_path,
            "ffprobePath": probe.ffprobe_path,
            "backend": probe.capture_backend,
            "desktopBridgeConnected": self.desktop_bridge().is_some_and(|b| b.is_connected()),
            "browserBridgeConnected": self.browser_bridge().is_some_and(|b| b.is_connected()),
            "browserBridge": browser_probe,
            "supportsSharedComputerArbitration": true
        })
    }

    pub fn attach_local_os_desktop_bridge(&self) -> Value {
        let bridge = core_runtime().create_local_os_desktop_bridge(
            &self.workspace_root,
            Some(Arc::clone(&self.ffmpeg_media)),
        );
        self.set_desktop_bridge(Some(bridge));
        self.probe_os_desktop_capabilities()
    }

    pub fn attach_browser_bridge(&self) -> Value {
        if let Some(bridge) = core_runtime().create_browser_bridge(&self.workspace_root) {
            self.set_browser_bridge(Some(bridge));
        }
        self.probe_os_desktop_capabilities()
    }

    /// Attaches both the local OS desktop bridge (macOS screencapture/AX/CGEvent) and live
    /// Chrome CDP browser bridge for headless MCP and CLI computer-use orchestration.
    pub fn attach_live_cua_bridges(&self) -> Value {
        if self.desktop_bridge().is_none() {
            let bridge = core_runtime().create_local_os_desktop_bridge(
                &self.workspace_root,
                Some(Arc::clone(&self.ffmpeg_media)),
            );
            self.set_desktop_bridge(Some(bridge));
        }
        if self.browser_bridge().is_none() {
            if let Some(browser) = core_runtime().create_browser_bridge(&self.workspace_root) {
                self.set_browser_bridge(Some(browser));
            }
        }
        self.probe_os_desktop_capabilities()
    }

    pub fn work_coordinator(
        &self,
    ) -> Arc<crate::core::work_dag_coordinator::WorkDagCoordinator> {
        Arc::clone(&self.work_coordinator)
    }

    pub fn discover_worker_pools(
        &self,
    ) -> Vec<crate::domain::types::worker_pool_types::WorkerPoolDescriptor> {
        let cap = self.bot_dispatcher.headless_concurrency().snapshot().max_limit;
        core_runtime()
            .create_worker_pool_discovery(&self.workspace_root, cap)
            .discover_worker_pools()
    }

    pub fn build_default_work_pipeline_dispatcher(
        self: &Arc<Self>,
    ) -> crate::core::work_pipeline_dispatcher::WorkPipelineDispatcher {
        let mut workers = core_runtime().create_default_work_runners(&self.workspace_root);
        let llm_cap = self.bot_dispatcher.headless_concurrency().snapshot().max_limit;
        workers.push(Arc::new(
            crate::core::agent_bot_runner::AgentBotRunner::new(
                Arc::clone(self),
                llm_cap,
            ),
        ));
        crate::core::work_pipeline_dispatcher::WorkPipelineDispatcher::new(
            Arc::clone(&self.work_coordinator),
            workers,
            Arc::new(crate::core::work_pipeline_dispatcher::ProvenanceArtifactIntegrator),
            Arc::new(crate::core::work_pipeline_dispatcher::DeterministicWorkVerifier::default()),
            Some(Arc::clone(&self.equilibrium)),
        )
    }

    /// Unified storage status summary bridging legacy `HEAV3NS-OVER` `storage.status` RPC onto
    /// `HEAV3NS-MICRO copy`'s single `SovereignDrManager` + `BroccoliJobQueue` + `ActionEventJournal`.
    pub fn storage_capacity_summary(&self) -> Value {
        let posture = self.storage_dr.containment_posture();
        let queue_ov = self.job_queue.overview();
        let journal_rec = self.action_journal.recovery_report();
        let snapshots = self.storage_dr.list_snapshots().unwrap_or_default();
        json!({
            "engine": "heav3ns-micro-sovereign",
            "safeMode": posture.safe_mode_active,
            "compressionDisabled": posture.compression_disabled,
            "shardingDisabled": posture.sharding_disabled,
            "snapshotCount": snapshots.len(),
            "journalEvents": journal_rec.replayed_events,
            "queueCount": queue_ov.queues.len(),
            "activeLocks": self.job_queue.list_locks().len(),
            "healthy": !posture.safe_mode_active
        })
    }
}
