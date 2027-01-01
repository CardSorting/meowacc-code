// [LAYER: DOMAIN]
//! Multi-layer sliding-window action circuit breaker & 4-state `DurableCommitOutcome` idempotency
//! (ported from `HEAV3NS-OVER` ADR-0022).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum DurableCommitOutcome {
    Committed {
        seq: u64,
        tx_id: String,
        deduplicated: bool,
    },
    Rejected {
        tx_id: String,
        reason: String,
    },
    OutcomeUnknown {
        tx_id: String,
        reason: String,
    },
    Failed {
        tx_id: String,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionBudgetPolicy {
    pub per_scope_window_secs: u64,
    pub max_actions_per_scope: usize,
    pub global_window_secs: u64,
    pub max_global_destructive_actions: usize,
    pub max_tracked_scopes: usize,
}

impl Default for ActionBudgetPolicy {
    fn default() -> Self {
        Self {
            per_scope_window_secs: 60,
            max_actions_per_scope: 40,
            global_window_secs: 60,
            max_global_destructive_actions: 120,
            max_tracked_scopes: 4_096,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionBudgetVerdict {
    pub allowed: bool,
    pub scope: String,
    pub reason: String,
    pub scope_count_in_window: usize,
    pub global_count_in_window: usize,
    pub circuit_tripped: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionBudgetSnapshot {
    pub tracked_scopes: usize,
    pub global_in_window: usize,
    pub total_allowed: u64,
    pub total_denied_scope: u64,
    pub total_denied_global: u64,
    pub total_deduplicated_tx: u64,
    pub total_conflicting_tx: u64,
    pub manual_circuit_tripped: bool,
}
