// [LAYER: DOMAIN]
//! Project Equilibrium adaptive load-shedding domain types (ported from `HEAV3NS-OVER` ADR-0022).

use serde::{Deserialize, Serialize};

/// Traffic classification ensuring interactive control/override commands are never starved
/// by background turns, bulk scans, or swarm bursts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkloadClass {
    ClassACritical,
    ClassBNonCritical,
    ClassCBackground,
}

impl WorkloadClass {
    pub fn slug(self) -> &'static str {
        match self {
            Self::ClassACritical => "class_a_critical",
            Self::ClassBNonCritical => "class_b_non_critical",
            Self::ClassCBackground => "class_c_background",
        }
    }
}

/// 3-state adaptive load shedding machine with asymmetric hysteresis and minimum dwell time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LoadShedState {
    Normal,
    Protected,
    Saturated,
}

impl LoadShedState {
    pub fn slug(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Protected => "PROTECTED",
            Self::Saturated => "SATURATED",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadShedTransition {
    pub at_ms: u64,
    pub from: LoadShedState,
    pub to: LoadShedState,
    pub reason: String,
    pub class_a_p99_us: u64,
    pub queued_class_c: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EquilibriumConfig {
    pub protect_p99_us: u64,
    pub saturate_p99_us: u64,
    pub recover_p99_us: u64,
    pub protect_queue_depth: usize,
    pub saturate_queue_depth: usize,
    pub min_dwell_ms: u64,
    pub class_c_concurrency: usize,
    pub class_c_max_queue: usize,
    pub class_c_queue_timeout_ms: u64,
    pub latency_window_size: usize,
}

impl Default for EquilibriumConfig {
    fn default() -> Self {
        Self {
            protect_p99_us: 25_000,
            saturate_p99_us: 60_000,
            recover_p99_us: 15_000,
            protect_queue_depth: 12,
            saturate_queue_depth: 28,
            min_dwell_ms: 400,
            class_c_concurrency: 6,
            class_c_max_queue: 32,
            class_c_queue_timeout_ms: 1_500,
            latency_window_size: 256,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EquilibriumSnapshot {
    pub state: LoadShedState,
    pub class_a_p99_us: u64,
    pub class_a_samples: usize,
    pub active_class_c: usize,
    pub queued_class_c: usize,
    pub shed_count: u64,
    pub queue_cap_shed_count: u64,
    pub timeout_shed_count: u64,
    pub saturated_shed_count: u64,
    pub total_admitted_a: u64,
    pub total_admitted_b: u64,
    pub total_admitted_c: u64,
    pub transitions_count: u64,
    pub recent_transitions: Vec<LoadShedTransition>,
}
