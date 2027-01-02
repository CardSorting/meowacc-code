// [LAYER: CORE]
use crate::core::session_store::{SessionCompactor, SessionStore};
use crate::domain::compaction::ContextBudgetInfo;
use crate::domain::memory::MemoryStore;
use crate::domain::prefix_and_manifest::format_append_only_context_update;
use crate::domain::prompt_spec::SystemPromptSpec;
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel, ExecutionPosture};
use crate::domain::types::skill_types::{merge_builtin_skills, SkillManifest};
use crate::domain::interfaces::runtime_port::try_core_runtime;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::text_tokens::estimate_text_tokens;
use meow_joy::plumbing::intrusive_lru::IntrusiveLru;
use meow_joy::plumbing::jsonb::shard_index_for_id;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

const SKILLS_CACHE_SHARDS: usize = 16;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueState {
    pub active: bool,
    pub pending_count: usize,
    pub pending_bytes: usize,
    pub max_pending: usize,
    pub max_prompt_bytes: usize,
    pub max_total_bytes: usize,
    pub control_pending_count: usize,
    pub peak_pending: usize,
    pub peak_bytes: usize,
    pub acquired_total: u64,
    pub control_acquired_total: u64,
    pub rejected_total: u64,
}

/// Bounded FIFO Request Queue with a causally-protected Reserved Control Lane and backpressure telemetry.
pub struct RuntimeRequestQueue {
    state: Mutex<QueueState>,
}

pub struct QueuePermit {
    queue: Arc<RuntimeRequestQueue>,
    bytes: usize,
    is_control: bool,
}

impl Drop for QueuePermit {
    fn drop(&mut self) {
        let mut st = match self.queue.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if self.is_control {
            st.control_pending_count = st.control_pending_count.saturating_sub(1);
        } else {
            st.pending_count = st.pending_count.saturating_sub(1);
            st.pending_bytes = st.pending_bytes.saturating_sub(self.bytes);
        }
        if st.pending_count == 0 && st.control_pending_count == 0 {
            st.active = false;
        }
    }
}

impl Default for RuntimeRequestQueue {
    fn default() -> Self {
        Self::new(32, 1_048_576, 8_388_608)
    }
}

impl RuntimeRequestQueue {
    pub const fn new(max_pending: usize, max_prompt_bytes: usize, max_total_bytes: usize) -> Self {
        Self {
            state: Mutex::new(QueueState {
                active: false,
                pending_count: 0,
                pending_bytes: 0,
                max_pending,
                max_prompt_bytes,
                max_total_bytes,
                control_pending_count: 0,
                peak_pending: 0,
                peak_bytes: 0,
                acquired_total: 0,
                control_acquired_total: 0,
                rejected_total: 0,
            }),
        }
    }

    pub fn try_acquire(self: &Arc<Self>, prompt_bytes: usize) -> Result<QueuePermit, String> {
        let mut st = match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if prompt_bytes > st.max_prompt_bytes {
            st.rejected_total = st.rejected_total.saturating_add(1);
            return Err(format!(
                "RUNTIME_REQUEST_TOO_LARGE: prompt is {} bytes (max {} bytes)",
                prompt_bytes, st.max_prompt_bytes
            ));
        }
        if st.pending_count >= st.max_pending
            || st.pending_bytes.saturating_add(prompt_bytes) > st.max_total_bytes
        {
            st.rejected_total = st.rejected_total.saturating_add(1);
            return Err(format!(
                "RUNTIME_QUEUE_FULL: {} pending requests ({} bytes queued)",
                st.pending_count, st.pending_bytes
            ));
        }
        st.active = true;
        st.pending_count += 1;
        st.pending_bytes = st.pending_bytes.saturating_add(prompt_bytes);
        st.acquired_total = st.acquired_total.saturating_add(1);
        if st.pending_count > st.peak_pending {
            st.peak_pending = st.pending_count;
        }
        if st.pending_bytes > st.peak_bytes {
            st.peak_bytes = st.pending_bytes;
        }
        Ok(QueuePermit {
            queue: Arc::clone(self),
            bytes: prompt_bytes,
            is_control: false,
        })
    }

    /// Reserved Control Lane admission bypassing data `max_pending`/`max_total_bytes` saturation caps
    /// so control operations (cancel, status, pressure gate, shutdown) NEVER deadlock under backpressure.
    pub fn try_acquire_control(
        self: &Arc<Self>,
        prompt_bytes: usize,
    ) -> Result<QueuePermit, String> {
        let mut st = match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if prompt_bytes > st.max_prompt_bytes {
            st.rejected_total = st.rejected_total.saturating_add(1);
            return Err(format!(
                "RUNTIME_CONTROL_TOO_LARGE: prompt is {} bytes (max {} bytes)",
                prompt_bytes, st.max_prompt_bytes
            ));
        }
        st.active = true;
        st.control_pending_count += 1;
        st.control_acquired_total = st.control_acquired_total.saturating_add(1);
        Ok(QueuePermit {
            queue: Arc::clone(self),
            bytes: prompt_bytes,
            is_control: true,
        })
    }

    pub extern "Rust" fn snapshot(&self) -> QueueState {
        match self.state.lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }
}

/// 16-shard FNV-1a O(1) LRU mtime-aware cache for `SkillsIngestor::discover` eliminating single-lock
/// contention and cliff `clear()` evictions during multi-round parallel tool loops.
pub fn discover_skills_cached(workspace_root: &Path) -> Vec<SkillManifest> {
    type SkillCacheShard = Mutex<IntrusiveLru<(u64, u128, Vec<SkillManifest>)>>;
    static SHARDS: OnceLock<Vec<SkillCacheShard>> = OnceLock::new();
    let shards = SHARDS.get_or_init(|| {
        (0..SKILLS_CACHE_SHARDS)
            .map(|_| Mutex::new(IntrusiveLru::new(8, 256 * 1024)))
            .collect()
    });
    let dir_mtime =
        [".agents/skills", ".claude/skills", "skills"]
            .iter()
            .fold(0u128, |acc, rel| {
                let mt = std::fs::metadata(workspace_root.join(rel))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                acc.rotate_left(13) ^ mt
            });
    let key = workspace_root.to_string_lossy().into_owned();
    let shard_idx = shard_index_for_id(&key, SKILLS_CACHE_SHARDS);
    let now = now_ms();
    {
        let mut guard = shards[shard_idx].lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_at, cached_mtime, list)) = guard.get(&key) {
            if *cached_mtime == dir_mtime && now.saturating_sub(*cached_at) < 3_000 {
                return list.clone();
            }
        }
    }
    let discovered = try_core_runtime()
        .map(|rt| rt.discover_skills(workspace_root))
        .unwrap_or_default();
    let fresh = merge_builtin_skills(discovered);
    let approx = (fresh.len() * 512).max(256);
    {
        let mut guard = shards[shard_idx].lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(key, (now, dir_mtime, fresh.clone()), approx);
    }
    fresh
}

/// Composes sovereign system prompt, discovered `SKILL.md` manifests, append-only `<context_update>` envelope,
/// and token-budgeted history while keeping `Role::System` frozen at index 0 and preserving strict `user`-first alternation.
pub struct PromptComposer;

impl PromptComposer {
    pub fn compose(
        config: &AgentConfig,
        workspace_root: &Path,
        session: &SessionStore,
        memory: &MemoryStore,
        tool_defs_tokens: usize,
    ) -> (Vec<SessionMessage>, String) {
        let spec = SystemPromptSpec::for_turn(config, ExecutionAuthorityLevel::Autonomous, None);
        Self::compose_with_spec(
            config,
            workspace_root,
            session,
            memory,
            tool_defs_tokens,
            &spec,
        )
    }

    pub fn compose_with_spec(
        config: &AgentConfig,
        workspace_root: &Path,
        session: &SessionStore,
        memory: &MemoryStore,
        tool_defs_tokens: usize,
        spec: &SystemPromptSpec,
    ) -> (Vec<SessionMessage>, String) {
        Self::compose_with_posture(
            config,
            workspace_root,
            session,
            memory,
            tool_defs_tokens,
            spec,
            ExecutionPosture::AcceptEdits,
            None,
        )
    }

    /// Builds the frozen workspace-context envelope (`<workspace_context>...</workspace_context>`)
    /// stamped ONCE onto Turn 1's `Role::User` message so `Role::System` + `tools` stay 100%
    /// workspace-independent and hit global VRAM KV-cache on Call 1 across workspaces & retries.
    pub fn build_initial_workspace_context(
        config: &AgentConfig,
        workspace_root: &Path,
        spec: &SystemPromptSpec,
    ) -> Option<String> {
        if config
            .system_prompt
            .contains("a specialist in The Legion working for a parent coordinator")
        {
            return None;
        }
        let skills = discover_skills_cached(workspace_root);
        let facts = try_core_runtime()
            .map(|rt| rt.probe_workspace_cached(workspace_root))
            .unwrap_or_default();
        spec.render_kv_split(config, workspace_root, &facts, &skills).1
    }

    #[allow(clippy::too_many_arguments)]
    pub fn compose_with_posture(
        config: &AgentConfig,
        workspace_root: &Path,
        session: &SessionStore,
        memory: &MemoryStore,
        tool_defs_tokens: usize,
        spec: &SystemPromptSpec,
        posture: ExecutionPosture,
        pinned_system_override: Option<&str>,
    ) -> (Vec<SessionMessage>, String) {
        let (sys_content, deferred_ws_ctx) = if let Some(pinned) = pinned_system_override {
            (pinned.to_string(), None)
        } else if config
            .system_prompt
            .contains("a specialist in The Legion working for a parent coordinator")
        {
            (config.system_prompt.clone(), None)
        } else {
            let skills = discover_skills_cached(workspace_root);
            let facts = try_core_runtime()
                .map(|rt| rt.probe_workspace_cached(workspace_root))
                .unwrap_or_default();
            spec.render_kv_split(config, workspace_root, &facts, &skills)
        };

        let mem_env = memory.format_memory_envelope();
        let ctx_block = format_append_only_context_update(mem_env.as_deref(), posture);
        let ctx_tokens = ctx_block.as_deref().map(estimate_text_tokens).unwrap_or(0);

        let system_tokens = estimate_text_tokens(&sys_content);
        let live_catalog = try_core_runtime().map(|rt| rt.pricing_snapshot_catalog());
        let budget = ContextBudgetInfo::calculate_for_model(
            &config.provider,
            &config.model_name,
            config.context_window_tokens,
            config.max_output_tokens,
            config.reasoning_effort.as_deref(),
            live_catalog.as_ref(),
            false,
        );
        let available_history_tokens = budget
            .available_input_tokens
            .saturating_sub(system_tokens + tool_defs_tokens + ctx_tokens)
            .max(512);

        let mut raw_messages = vec![SessionMessage::new(Role::System, sys_content)];
        for msg in session.messages() {
            if msg.role != Role::System {
                raw_messages.push(msg.clone());
            }
        }

        let mut composed = SessionCompactor::truncate_to_token_budget_owned(
            raw_messages,
            available_history_tokens + system_tokens,
        );

        // Fallback for direct `PromptComposer::compose` callers that did not pre-stamp Turn 1:
        // attach `<workspace_context>` onto the first User message (after System + tools).
        if let Some(ws_ctx) = deferred_ws_ctx {
            let has_ws_ctx = composed
                .iter()
                .any(|m| m.role == Role::User && m.content.contains("<workspace_context>"));
            if !has_ws_ctx {
                if let Some(first_user) = composed.iter_mut().find(|m| m.role == Role::User) {
                    first_user.content = format!("{ws_ctx}\n\n{}", first_user.content);
                }
            }
        }

        // Append-only volatile context delta (`LUMI-MEMORY/1` + `ExecutionPosture`) on the final User turn
        // ONLY when no User message already carries a stamped `<context_update` envelope (preserving cross-turn KV-cache!).
        let already_stamped = composed
            .iter()
            .any(|m| m.role == Role::User && m.content.contains("<context_update "));
        if !already_stamped {
            if let Some(ctx_block) = ctx_block {
                if let Some(last_user) = composed.iter_mut().rev().find(|m| m.role == Role::User) {
                    last_user.content = format!("{}\n\n{}", last_user.content, ctx_block);
                }
            }
        }

        let summary_prompt = format!(
            "[system={}t, msgs={}, posture={}, budget={}t]",
            system_tokens,
            composed.len(),
            posture.slug(),
            available_history_tokens
        );
        (composed, summary_prompt)
    }
}
