// [LAYER: CORE]
//! Bounded LRU pool of isolated per-bot `AgentEngine` instances created via `AgentEngine::fork_for_bot`
//! (`G1`: zero cross-bot session/approval contamination, `G2`: zero duplicate WAL opens).

use crate::core::engine::AgentEngine;
use crate::domain::types::bot_types::BotProfile;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::{fnv1a_32, lock_unpoison};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const MAX_BOT_ENGINES: usize = 16;
pub const MAX_INTERACTIVE_LOCKS: usize = 128;
pub const MAX_QUEUED_TURNS_PER_SESSION: usize = 4;

fn bot_profile_fingerprint(bot: &BotProfile, ws: &std::path::Path) -> u64 {
    let payload = format!(
        "{}|{}|{}|{:?}|{}|{:?}|{:?}|{:?}|{}",
        bot.id,
        ws.to_string_lossy(),
        bot.profile_id,
        bot.default_posture,
        bot.allow_gui_control,
        bot.mission_id,
        bot.model_override,
        bot.provider_override,
        bot.system_prompt
    );
    let hi = fnv1a_32(payload.as_bytes()) as u64;
    let lo = fnv1a_32(bot.system_prompt.as_bytes()) as u64 ^ (payload.len() as u64);
    (hi << 32) | lo
}

struct PoolState {
    engines: HashMap<String, (Arc<AgentEngine>, u64)>,
    lru: VecDeque<String>,
    interactive_locks: HashMap<String, Arc<tokio::sync::Mutex<()>>>,
    in_flight_turns: HashMap<String, usize>,
    active_turn_cancels: HashMap<String, (u64, CancellationToken)>,
}

/// ABA-safe RAII guard removing an active interactive turn's cancellation token on drop.
pub struct InteractiveTurnCancelGuard {
    state: Arc<Mutex<PoolState>>,
    bot_id: String,
    generation: u64,
}

impl Drop for InteractiveTurnCancelGuard {
    fn drop(&mut self) {
        let mut st = lock_unpoison(&self.state);
        if st.active_turn_cancels.get(&self.bot_id).is_some_and(|(g, _)| *g == self.generation) {
            st.active_turn_cancels.remove(&self.bot_id);
        }
    }
}

/// RAII admission permit bounding concurrent queued interactive turns per session so rapid
/// double-clicks or RPC floods can NEVER spawn unbounded `tokio::spawn` tasks!
pub struct InteractiveTurnPermit {
    state: Arc<Mutex<PoolState>>,
    bot_id: String,
}

impl Drop for InteractiveTurnPermit {
    fn drop(&mut self) {
        let mut st = lock_unpoison(&self.state);
        if let Some(count) = st.in_flight_turns.get_mut(&self.bot_id) {
            if *count <= 1 {
                st.in_flight_turns.remove(&self.bot_id);
            } else {
                *count -= 1;
            }
        }
    }
}

/// Bounded per-bot runtime pool reusing one parent `AgentEngine`'s shared storage, queue,
/// budget, equilibrium, and desktop bridge handles while isolating:
/// - Each bot's **Interactive User Lane** (`engine_for_bot` + per-bot `interactive_turn_lock`)
/// - Each background Kanban job's **Hermetic Ephemeral Job Lane** (`fork_ephemeral_job_engine`,
///   `G175`, never cached or shared with interactive chats and dropped immediately on exit!)
pub struct BotRuntimePool {
    parent: Arc<AgentEngine>,
    state: Arc<Mutex<PoolState>>,
    max_entries: usize,
    next_cancel_gen: AtomicU64,
}

impl BotRuntimePool {
    pub fn new(parent: Arc<AgentEngine>) -> Self {
        Self::with_capacity(parent, MAX_BOT_ENGINES)
    }

    pub fn with_capacity(parent: Arc<AgentEngine>, max_entries: usize) -> Self {
        Self {
            parent,
            state: Arc::new(Mutex::new(PoolState {
                engines: HashMap::new(),
                lru: VecDeque::new(),
                interactive_locks: HashMap::new(),
                in_flight_turns: HashMap::new(),
                active_turn_cancels: HashMap::new(),
            })),
            max_entries: max_entries.clamp(1, 64),
            next_cancel_gen: AtomicU64::new(1),
        }
    }

    fn resolve_bot_workspace(&self, bot: &BotProfile) -> PathBuf {
        bot.workspace_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.parent.workspace_root().to_path_buf())
    }

    fn browser_bridge_for_workspace(
        &self,
        ws: &std::path::Path,
    ) -> Option<Arc<dyn crate::domain::interfaces::IBrowserBridge>> {
        self.parent.browser_bridge().map(|b| {
            if ws == self.parent.workspace_root() {
                b
            } else {
                b.for_workspace(ws).unwrap_or(b)
            }
        })
    }

    /// Returns or forks the bot's **Interactive User Lane** `AgentEngine` (`G1`, `G175`).
    /// Reuses the warm engine whenever `(workspace, posture, profile_id, mission_id, model, system_prompt)`
    /// fingerprint matches — preserving KV-cache prefix stability, `SessionCompactor` checkpoints,
    /// `FileReadTracker`, `MemoryStore`, and `last_bridge_epoch` across consecutive turns!
    pub fn engine_for_bot(&self, bot: &BotProfile) -> Arc<AgentEngine> {
        let ws = self.resolve_bot_workspace(bot);
        let fp = bot_profile_fingerprint(bot, &ws);
        let mut st = lock_unpoison(&self.state);
        if let Some((existing, cached_fp)) = st.engines.get(&bot.id).cloned() {
            if cached_fp == fp {
                st.lru.retain(|k| k != &bot.id);
                st.lru.push_back(bot.id.clone());
                existing.set_desktop_bridge(self.parent.desktop_bridge());
                existing.set_browser_bridge(self.browser_bridge_for_workspace(&ws));
                return existing;
            }
            st.lru.retain(|k| k != &bot.id);
            st.engines.remove(&bot.id);
        }
        if st.engines.len() >= self.max_entries {
            if let Some(evicted) = st.lru.pop_front() {
                st.engines.remove(&evicted);
            }
        }
        let forked = Arc::new(self.parent.fork_for_bot(bot, ws.clone()));
        forked.set_browser_bridge(self.browser_bridge_for_workspace(&ws));
        st.engines.insert(bot.id.clone(), (Arc::clone(&forked), fp));
        st.lru.push_back(bot.id.clone());
        forked
    }

    /// Forks a **hermetically sealed, uncached ephemeral `AgentEngine`** strictly for one
    /// background Kanban job (`job_id`), guaranteeing ZERO interactive-vs-job stream collision
    /// and ZERO cross-job context bleeding (`G175`).
    pub fn fork_ephemeral_job_engine(&self, bot: &BotProfile, job_id: &str) -> Arc<AgentEngine> {
        let ws = self.resolve_bot_workspace(bot);
        let forked = Arc::new(self.parent.fork_for_bot_job(bot, ws.clone(), job_id));
        forked.set_desktop_bridge(self.parent.desktop_bridge());
        forked.set_browser_bridge(self.browser_bridge_for_workspace(&ws));
        forked
    }

    fn sweep_idle_locks_locked(st: &mut PoolState) -> usize {
        let before = st.interactive_locks.len();
        st.interactive_locks.retain(|id, lock| {
            // NEVER evict a mutex that is currently held or referenced by any queued task,
            // preventing lock split-brain across concurrent requests!
            let in_use = Arc::strong_count(lock) > 1
                || st.in_flight_turns.get(id).copied().unwrap_or(0) > 0
                || lock.try_lock().is_err();
            in_use
        });
        before.saturating_sub(st.interactive_locks.len())
    }

    /// Sweeps idle per-session interactive turn locks whose `Arc::strong_count == 1` and are unlocked.
    pub fn sweep_idle_locks(&self) -> usize {
        let mut st = lock_unpoison(&self.state);
        Self::sweep_idle_locks_locked(&mut st)
    }

    /// Registers the active interactive turn's `CancellationToken` for `bot_id` so subsequent
    /// `preempt` requests or timeouts can immediately abort a stalled turn instead of deadlocking.
    pub fn register_active_interactive_cancel(
        &self,
        bot_id: &str,
        token: CancellationToken,
    ) -> InteractiveTurnCancelGuard {
        let generation = self.next_cancel_gen.fetch_add(1, Ordering::Relaxed);
        let mut st = lock_unpoison(&self.state);
        if let Some((_, prev)) = st.active_turn_cancels.insert(bot_id.to_string(), (generation, token)) {
            prev.cancel();
        }
        InteractiveTurnCancelGuard {
            state: Arc::clone(&self.state),
            bot_id: bot_id.to_string(),
            generation,
        }
    }

    /// Cancels any currently active interactive turn on `bot_id`, returning `true` if one was preempted.
    pub fn preempt_active_interactive_turn(&self, bot_id: &str) -> bool {
        let st = lock_unpoison(&self.state);
        if let Some((_, tok)) = st.active_turn_cancels.get(bot_id) {
            tok.cancel();
            return true;
        }
        false
    }

    /// Returns the per-bot async mutex serializing interactive turns so two concurrent user
    /// messages to the same session NEVER interleave mid-turn (`G177`). Bounded via idle sweep.
    pub fn interactive_turn_lock(&self, bot_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut st = lock_unpoison(&self.state);
        if !st.interactive_locks.contains_key(bot_id)
            && st.interactive_locks.len() >= MAX_INTERACTIVE_LOCKS
        {
            Self::sweep_idle_locks_locked(&mut st);
        }
        st.interactive_locks
            .entry(bot_id.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    /// Admits an interactive turn for `bot_id` under `MAX_QUEUED_TURNS_PER_SESSION`, returning
    /// `(turn_lock, permit)`. Rejects unbounded flood bursts cleanly without spawning zombie tasks.
    pub fn try_admit_interactive_turn(
        &self,
        bot_id: &str,
    ) -> Result<(Arc<tokio::sync::Mutex<()>>, InteractiveTurnPermit), String> {
        let mut st = lock_unpoison(&self.state);
        let active = st.in_flight_turns.get(bot_id).copied().unwrap_or(0);
        if active >= MAX_QUEUED_TURNS_PER_SESSION {
            return Err(format!(
                "TURN_QUEUE_SATURATED: Too many pending messages for '{bot_id}' (max {MAX_QUEUED_TURNS_PER_SESSION}); wait for the active reply to finish."
            ));
        }
        if !st.interactive_locks.contains_key(bot_id)
            && st.interactive_locks.len() >= MAX_INTERACTIVE_LOCKS
        {
            Self::sweep_idle_locks_locked(&mut st);
        }
        st.in_flight_turns.insert(bot_id.to_string(), active + 1);
        let lock = st
            .interactive_locks
            .entry(bot_id.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone();
        Ok((
            lock,
            InteractiveTurnPermit {
                state: Arc::clone(&self.state),
                bot_id: bot_id.to_string(),
            },
        ))
    }

    /// Invalidates a cached interactive bot engine (e.g. before re-forking a fresh turn or after
    /// profile/workspace edit). NEVER removes an active/referenced `interactive_locks` entry,
    /// eliminating the split-brain mutex race where a second turn could allocate a new Mutex!
    pub fn invalidate(&self, bot_id: &str) -> bool {
        let mut st = lock_unpoison(&self.state);
        st.lru.retain(|k| k != bot_id);
        let should_remove_lock = st
            .interactive_locks
            .get(bot_id)
            .map(|l| {
                Arc::strong_count(l) == 1
                    && st.in_flight_turns.get(bot_id).copied().unwrap_or(0) == 0
                    && l.try_lock().is_ok()
            })
            .unwrap_or(false);
        if should_remove_lock {
            st.interactive_locks.remove(bot_id);
        }
        st.engines.remove(bot_id).is_some()
    }

    /// Invalidates all cached interactive bot engines (e.g. after parent budget failover promotes
    /// a subscription auth plan) without touching any active `interactive_locks` entries.
    pub fn invalidate_all(&self) -> usize {
        let mut st = lock_unpoison(&self.state);
        let n = st.engines.len();
        st.engines.clear();
        st.lru.clear();
        n
    }

    pub fn cached_count(&self) -> usize {
        lock_unpoison(&self.state).engines.len()
    }

    pub fn tracked_lock_count(&self) -> usize {
        lock_unpoison(&self.state).interactive_locks.len()
    }
}
