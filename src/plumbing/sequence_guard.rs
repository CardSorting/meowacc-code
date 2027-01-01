// [LAYER: PLUMBING]
//! Wrapping-safe sliding-window sequence replay, finite-coordinate, and burst-anomaly guard
//! (ported from `HEAV3NS-OVER` ADR-0022).

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const SEQUENCE_WINDOW_SIZE: usize = 1_024;
pub const LARGE_GAP_THRESHOLD: u32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SequenceOrder {
    Forward { large_gap: bool },
    Duplicate,
    OutOfOrderInWindow,
    StaleReplay,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionFrameEnvelope {
    pub seq: u32,
    pub timestamp_ms: u64,
    pub action_kind: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub mutating: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "camelCase")]
pub enum ActionGuardVerdict {
    Accepted {
        order: SequenceOrder,
        large_gap_reset: bool,
    },
    IdempotentDrop {
        seq: u32,
    },
    Rejected {
        code: String,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SequenceGuardConfig {
    pub max_viewport_x: f64,
    pub max_viewport_y: f64,
    pub burst_window_ms: u64,
    pub max_actions_per_window: usize,
    pub min_mutating_cooldown_ms: u64,
    pub allow_out_of_order_mutating: bool,
}

impl Default for SequenceGuardConfig {
    fn default() -> Self {
        Self {
            max_viewport_x: 16_384.0,
            max_viewport_y: 16_384.0,
            burst_window_ms: 1_000,
            max_actions_per_window: 60,
            min_mutating_cooldown_ms: 12,
            allow_out_of_order_mutating: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SequenceGuardStats {
    pub highest_seq: Option<u32>,
    pub window_entries: usize,
    pub accepted: u64,
    pub idempotent_drops: u64,
    pub stale_replays_blocked: u64,
    pub out_of_order_blocked: u64,
    pub invalid_coords_blocked: u64,
    pub burst_or_cooldown_blocked: u64,
    pub large_gap_resets: u64,
}

#[derive(Debug, Clone)]
struct GuardState {
    highest_seq: Option<u32>,
    seen_window: VecDeque<u32>,
    recent_action_ms: VecDeque<u64>,
    last_mutating_ms: Option<u64>,
    last_cursor_pos: Option<(f64, f64)>,
}

impl Default for GuardState {
    fn default() -> Self {
        Self {
            highest_seq: None,
            seen_window: VecDeque::with_capacity(SEQUENCE_WINDOW_SIZE + 1),
            recent_action_ms: VecDeque::with_capacity(128),
            last_mutating_ms: None,
            last_cursor_pos: None,
        }
    }
}

/// Classifies `seq` relative to `highest_seq` using wrapping-safe half-space `u32` arithmetic.
pub fn classify_wrapping_sequence(
    highest_seq: Option<u32>,
    seen_window: &VecDeque<u32>,
    seq: u32,
) -> SequenceOrder {
    let Some(high) = highest_seq else {
        return SequenceOrder::Forward { large_gap: false };
    };
    if seq == high || seen_window.contains(&seq) {
        return SequenceOrder::Duplicate;
    }
    let forward_delta = seq.wrapping_sub(high);
    if forward_delta > 0 && forward_delta < 0x8000_0000 {
        return SequenceOrder::Forward {
            large_gap: forward_delta > LARGE_GAP_THRESHOLD,
        };
    }
    let backward_delta = high.wrapping_sub(seq);
    if (backward_delta as usize) <= SEQUENCE_WINDOW_SIZE {
        SequenceOrder::OutOfOrderInWindow
    } else {
        SequenceOrder::StaleReplay
    }
}

/// Transactional action sequence, coordinate, and burst anomaly guard.
pub struct ActionSequenceGuard {
    config: SequenceGuardConfig,
    state: GuardState,
    accepted: u64,
    idempotent_drops: u64,
    stale_replays_blocked: u64,
    out_of_order_blocked: u64,
    invalid_coords_blocked: u64,
    burst_or_cooldown_blocked: u64,
    large_gap_resets: u64,
}

impl Default for ActionSequenceGuard {
    fn default() -> Self {
        Self::new(SequenceGuardConfig::default())
    }
}

impl ActionSequenceGuard {
    pub fn new(config: SequenceGuardConfig) -> Self {
        Self {
            config,
            state: GuardState::default(),
            accepted: 0,
            idempotent_drops: 0,
            stale_replays_blocked: 0,
            out_of_order_blocked: 0,
            invalid_coords_blocked: 0,
            burst_or_cooldown_blocked: 0,
            large_gap_resets: 0,
        }
    }

    /// Validates an incoming action frame using transactional clone-then-commit.
    /// Any `Rejected` verdict leaves `self.state` completely untouched.
    pub fn validate(&mut self, frame: &ActionFrameEnvelope) -> ActionGuardVerdict {
        if let Some(x) = frame.x {
            if !x.is_finite() || x < -self.config.max_viewport_x || x > self.config.max_viewport_x {
                self.invalid_coords_blocked += 1;
                return ActionGuardVerdict::Rejected {
                    code: "INVALID_COORD_X".to_string(),
                    reason: format!("Non-finite or out-of-bounds X coordinate: {x}"),
                };
            }
        }
        if let Some(y) = frame.y {
            if !y.is_finite() || y < -self.config.max_viewport_y || y > self.config.max_viewport_y {
                self.invalid_coords_blocked += 1;
                return ActionGuardVerdict::Rejected {
                    code: "INVALID_COORD_Y".to_string(),
                    reason: format!("Non-finite or out-of-bounds Y coordinate: {y}"),
                };
            }
        }

        let order = classify_wrapping_sequence(
            self.state.highest_seq,
            &self.state.seen_window,
            frame.seq,
        );
        match order {
            SequenceOrder::Duplicate => {
                self.idempotent_drops += 1;
                return ActionGuardVerdict::IdempotentDrop { seq: frame.seq };
            }
            SequenceOrder::StaleReplay => {
                self.stale_replays_blocked += 1;
                return ActionGuardVerdict::Rejected {
                    code: "STALE_REPLAY".to_string(),
                    reason: format!(
                        "Sequence {} is outside the {}-frame sliding window (high={:?})",
                        frame.seq, SEQUENCE_WINDOW_SIZE, self.state.highest_seq
                    ),
                };
            }
            SequenceOrder::OutOfOrderInWindow
                if frame.mutating && !self.config.allow_out_of_order_mutating =>
            {
                self.out_of_order_blocked += 1;
                return ActionGuardVerdict::Rejected {
                    code: "OUT_OF_ORDER_MUTATION".to_string(),
                    reason: format!(
                        "Refusing out-of-order mutating action '{}' (seq={}, high={:?})",
                        frame.action_kind, frame.seq, self.state.highest_seq
                    ),
                };
            }
            _ => {}
        }

        // Zero-clone transactional pre-checks: if any rule rejects, `self.state` is untouched.
        let cutoff = frame.timestamp_ms.saturating_sub(self.config.burst_window_ms);
        let active_in_window = self
            .state
            .recent_action_ms
            .iter()
            .filter(|&&ts| ts >= cutoff)
            .count();
        if active_in_window >= self.config.max_actions_per_window {
            self.burst_or_cooldown_blocked += 1;
            return ActionGuardVerdict::Rejected {
                code: "ACTION_BURST_CAP".to_string(),
                reason: format!(
                    "Exceeded {} actions within {}ms burst window",
                    self.config.max_actions_per_window, self.config.burst_window_ms
                ),
            };
        }
        if frame.mutating {
            if let Some(prev_ms) = self.state.last_mutating_ms {
                let elapsed = frame.timestamp_ms.saturating_sub(prev_ms);
                if frame.timestamp_ms >= prev_ms && elapsed < self.config.min_mutating_cooldown_ms {
                    self.burst_or_cooldown_blocked += 1;
                    return ActionGuardVerdict::Rejected {
                        code: "MUTATION_COOLDOWN".to_string(),
                        reason: format!(
                            "Mutating action '{}' arrived {}ms after prior mutation (min={}ms)",
                            frame.action_kind, elapsed, self.config.min_mutating_cooldown_ms
                        ),
                    };
                }
            }
        }

        // All validation invariants succeeded — commit state in-place with 0 VecDeque clones.
        while let Some(&front) = self.state.recent_action_ms.front() {
            if front < cutoff {
                self.state.recent_action_ms.pop_front();
            } else {
                break;
            }
        }
        if frame.mutating {
            self.state.last_mutating_ms = Some(frame.timestamp_ms);
        }

        let large_gap_reset = matches!(order, SequenceOrder::Forward { large_gap: true });
        if large_gap_reset {
            self.state.last_cursor_pos = None;
            self.large_gap_resets += 1;
        }
        if let (Some(x), Some(y)) = (frame.x, frame.y) {
            self.state.last_cursor_pos = Some((x, y));
        }

        if matches!(order, SequenceOrder::Forward { .. }) {
            self.state.highest_seq = Some(frame.seq);
        }
        self.state.seen_window.push_back(frame.seq);
        while self.state.seen_window.len() > SEQUENCE_WINDOW_SIZE {
            self.state.seen_window.pop_front();
        }
        self.state.recent_action_ms.push_back(frame.timestamp_ms);

        self.accepted += 1;
        ActionGuardVerdict::Accepted {
            order,
            large_gap_reset,
        }
    }

    pub fn last_cursor_pos(&self) -> Option<(f64, f64)> {
        self.state.last_cursor_pos
    }

    pub fn stats(&self) -> SequenceGuardStats {
        SequenceGuardStats {
            highest_seq: self.state.highest_seq,
            window_entries: self.state.seen_window.len(),
            accepted: self.accepted,
            idempotent_drops: self.idempotent_drops,
            stale_replays_blocked: self.stale_replays_blocked,
            out_of_order_blocked: self.out_of_order_blocked,
            invalid_coords_blocked: self.invalid_coords_blocked,
            burst_or_cooldown_blocked: self.burst_or_cooldown_blocked,
            large_gap_resets: self.large_gap_resets,
        }
    }

    pub fn reset(&mut self) {
        self.state = GuardState::default();
        self.accepted = 0;
        self.idempotent_drops = 0;
        self.stale_replays_blocked = 0;
        self.out_of_order_blocked = 0;
        self.invalid_coords_blocked = 0;
        self.burst_or_cooldown_blocked = 0;
        self.large_gap_resets = 0;
    }
}
