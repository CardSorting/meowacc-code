// [LAYER: PLUMBING]
//! Formal Autonomous Decision Liveness Guard, Composite Non-Progressing State-Cycle Detector,
//! Position-Aware Unreachable Target Memory & Fail-Closed Agent FSM (ported from `HEAV3NS-OVER` ADR-0023).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAX_CYCLE_HISTORY: usize = 64;
pub const MAX_UNREACHABLE_TARGETS: usize = 256;
pub const POSITION_QUANT_PX: i32 = 32;
pub const UNREACHABLE_MOVE_INVALIDATE_PX: f64 = 40.0;

/// Formal reachable FSM states for an autonomous agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentBehaviorState {
    Idle,
    Observing,
    Grounding,
    Acting,
    Verifying,
    Recovering,
    HumanPaused,
    Terminated,
}

impl AgentBehaviorState {
    pub fn slug(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Observing => "observing",
            Self::Grounding => "grounding",
            Self::Acting => "acting",
            Self::Verifying => "verifying",
            Self::Recovering => "recovering",
            Self::HumanPaused => "human_paused",
            Self::Terminated => "terminated",
        }
    }

    /// Strict fail-closed transition matrix prohibiting direct `HumanPaused`/`Recovering`/`Idle` -> `Acting` jumps.
    pub fn can_transition_to(self, next: Self) -> bool {
        if self == next {
            return true;
        }
        if matches!(next, Self::HumanPaused | Self::Terminated) {
            return self != Self::Terminated;
        }
        match self {
            Self::Idle => matches!(next, Self::Observing),
            Self::Observing => matches!(next, Self::Grounding | Self::Idle | Self::Recovering),
            Self::Grounding => matches!(next, Self::Acting | Self::Observing | Self::Recovering),
            Self::Acting => matches!(next, Self::Verifying | Self::Recovering),
            Self::Verifying => matches!(next, Self::Observing | Self::Idle | Self::Recovering),
            Self::Recovering => matches!(next, Self::Observing | Self::Idle),
            Self::HumanPaused => matches!(next, Self::Observing | Self::Idle),
            Self::Terminated => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LivenessStepInput {
    pub app: String,
    pub window: String,
    pub action: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub screen_hash: u64,
    pub tick: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "camelCase")]
pub enum LivenessVerdict {
    Progressing {
        state: AgentBehaviorState,
        non_progressing_streak: u32,
    },
    CycleDetected {
        repeat_count: u32,
        remediation_hint: String,
    },
    IllegalTransition {
        from: AgentBehaviorState,
        to: AgentBehaviorState,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LivenessStats {
    pub state: String,
    pub steps_recorded: u64,
    pub cycles_detected: u64,
    pub illegal_transitions_blocked: u64,
    pub unreachable_marks_active: usize,
    pub unreachable_auto_invalidated: u64,
    pub non_progressing_streak: u32,
}

/// Cache-line-dense 32-byte `Copy` composite cycle key (`128-bit` case-insensitive trimmed digest
/// + `screen_hash` + quantized `(qx, qy)`). Eliminates 3 heap `String` allocations per step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
struct CompositeCycleKey {
    text_hash_lo: u64,
    text_hash_hi: u64,
    screen_hash: u64,
    qx: i32,
    qy: i32,
}

// Tier-4 compile-time layout proof: exact 32-byte Copy key (2 keys per 64B cache line).
const _: () = {
    assert!(std::mem::size_of::<CompositeCycleKey>() == 32);
};

#[inline]
fn hash_trimmed_lower_128(a: &str, b: &str, c: &str) -> (u64, u64) {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x9e37_79b9_7f4a_7c15;
    for part in [a.trim(), b.trim(), c.trim()] {
        for &byte in part.as_bytes() {
            let lb = byte.to_ascii_lowercase() as u64;
            h1 ^= lb;
            h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
            h2 = h2.wrapping_add(lb).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            h2 ^= h2 >> 27;
        }
        h1 ^= 0xff;
        h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
        h2 ^= 0x94d0_49bb_1331_11eb;
    }
    (h1, h2)
}

#[derive(Debug, Clone)]
struct UnreachableEntry {
    expires_at_tick: u64,
    x: f64,
    y: f64,
    screen_hash: u64,
}

/// Autonomous decision liveness & state-cycle guard backed by a zero-allocation fixed stack ring.
pub struct DecisionLivenessGuard {
    state: AgentBehaviorState,
    cycle_threshold: u32,
    history: [CompositeCycleKey; MAX_CYCLE_HISTORY],
    history_len: usize,
    history_cursor: usize,
    unreachable: HashMap<String, UnreachableEntry>,
    steps_recorded: u64,
    cycles_detected: u64,
    illegal_transitions_blocked: u64,
    unreachable_auto_invalidated: u64,
    non_progressing_streak: u32,
    last_screen_hash: Option<u64>,
}

impl Default for DecisionLivenessGuard {
    fn default() -> Self {
        Self::new(3)
    }
}

impl DecisionLivenessGuard {
    pub fn new(cycle_threshold: u32) -> Self {
        Self {
            state: AgentBehaviorState::Idle,
            cycle_threshold: cycle_threshold.max(2),
            history: [CompositeCycleKey::default(); MAX_CYCLE_HISTORY],
            history_len: 0,
            history_cursor: 0,
            unreachable: HashMap::new(),
            steps_recorded: 0,
            cycles_detected: 0,
            illegal_transitions_blocked: 0,
            unreachable_auto_invalidated: 0,
            non_progressing_streak: 0,
            last_screen_hash: None,
        }
    }

    pub fn state(&self) -> AgentBehaviorState {
        self.state
    }

    /// Attempts a fail-closed FSM state transition. Rejects prohibited shortcuts.
    pub fn transition_to(
        &mut self,
        next: AgentBehaviorState,
    ) -> Result<AgentBehaviorState, LivenessVerdict> {
        if !self.state.can_transition_to(next) {
            self.illegal_transitions_blocked += 1;
            return Err(LivenessVerdict::IllegalTransition {
                from: self.state,
                to: next,
            });
        }
        self.state = next;
        Ok(self.state)
    }

    /// Records a decision step and detects non-progressing composite state cycles.
    pub fn record_step(&mut self, step: &LivenessStepInput) -> LivenessVerdict {
        self.steps_recorded += 1;
        let qx = step
            .x
            .filter(|v| v.is_finite())
            .map(|v| (v as i32) / POSITION_QUANT_PX)
            .unwrap_or(-1);
        let qy = step
            .y
            .filter(|v| v.is_finite())
            .map(|v| (v as i32) / POSITION_QUANT_PX)
            .unwrap_or(-1);
        let (text_hash_lo, text_hash_hi) =
            hash_trimmed_lower_128(&step.app, &step.window, &step.action);
        let key = CompositeCycleKey {
            text_hash_lo,
            text_hash_hi,
            screen_hash: step.screen_hash,
            qx,
            qy,
        };

        let progressed = self
            .last_screen_hash
            .is_some_and(|prev| prev != step.screen_hash);
        if progressed {
            self.non_progressing_streak = 0;
        }
        self.last_screen_hash = Some(step.screen_hash);

        let mut prior_matches = 0u32;
        for entry in &self.history[..self.history_len] {
            if *entry == key {
                prior_matches += 1;
            }
        }
        self.history[self.history_cursor] = key;
        self.history_cursor = (self.history_cursor + 1) % MAX_CYCLE_HISTORY;
        if self.history_len < MAX_CYCLE_HISTORY {
            self.history_len += 1;
        }

        let repeat_count = prior_matches + 1;
        if repeat_count >= self.cycle_threshold {
            self.non_progressing_streak += 1;
            self.cycles_detected += 1;
            return LivenessVerdict::CycleDetected {
                repeat_count,
                remediation_hint: format!(
                    "Non-progressing cycle detected: '{}' repeated {}x on '{}' with unchanged screen hash {}; re-observe or switch strategy.",
                    step.action, repeat_count, step.app, step.screen_hash
                ),
            };
        }

        LivenessVerdict::Progressing {
            state: self.state,
            non_progressing_streak: self.non_progressing_streak,
        }
    }

    /// Marks `target_id` unreachable at `(x, y, screen_hash)` until `current_tick + ttl_ticks`.
    pub fn mark_unreachable_at(
        &mut self,
        target_id: &str,
        current_tick: u64,
        ttl_ticks: u64,
        x: f64,
        y: f64,
        screen_hash: u64,
    ) {
        if self.unreachable.len() >= MAX_UNREACHABLE_TARGETS
            && !self.unreachable.contains_key(target_id)
        {
            self.unreachable.retain(|_, v| v.expires_at_tick > current_tick);
            if self.unreachable.len() >= MAX_UNREACHABLE_TARGETS {
                if let Some(oldest_k) = self.unreachable.keys().next().cloned() {
                    self.unreachable.remove(&oldest_k);
                }
            }
        }
        self.unreachable.insert(
            target_id.to_string(),
            UnreachableEntry {
                expires_at_tick: current_tick.saturating_add(ttl_ticks.max(1)),
                x,
                y,
                screen_hash,
            },
        );
    }

    /// Checks whether `target_id` is still unreachable, automatically invalidating if TTL expired,
    /// the element moved `>= 40 px`, or `cur_screen_hash` changed.
    pub fn is_unreachable_at(
        &mut self,
        target_id: &str,
        current_tick: u64,
        cur_x: f64,
        cur_y: f64,
        cur_screen_hash: u64,
    ) -> bool {
        let Some(entry) = self.unreachable.get(target_id) else {
            return false;
        };
        let expired = current_tick >= entry.expires_at_tick;
        let moved = (cur_x - entry.x).abs() >= UNREACHABLE_MOVE_INVALIDATE_PX
            || (cur_y - entry.y).abs() >= UNREACHABLE_MOVE_INVALIDATE_PX;
        let screen_changed = cur_screen_hash != entry.screen_hash;
        if expired || moved || screen_changed {
            self.unreachable.remove(target_id);
            if moved || screen_changed {
                self.unreachable_auto_invalidated += 1;
            }
            return false;
        }
        true
    }

    pub fn stats(&self) -> LivenessStats {
        LivenessStats {
            state: self.state.slug().to_string(),
            steps_recorded: self.steps_recorded,
            cycles_detected: self.cycles_detected,
            illegal_transitions_blocked: self.illegal_transitions_blocked,
            unreachable_marks_active: self.unreachable.len(),
            unreachable_auto_invalidated: self.unreachable_auto_invalidated,
            non_progressing_streak: self.non_progressing_streak,
        }
    }

    pub fn reset(&mut self) {
        self.state = AgentBehaviorState::Idle;
        self.history_len = 0;
        self.history_cursor = 0;
        self.unreachable.clear();
        self.steps_recorded = 0;
        self.cycles_detected = 0;
        self.illegal_transitions_blocked = 0;
        self.unreachable_auto_invalidated = 0;
        self.non_progressing_streak = 0;
        self.last_screen_hash = None;
    }
}
