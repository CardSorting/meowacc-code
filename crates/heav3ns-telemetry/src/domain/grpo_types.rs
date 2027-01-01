// [LAYER: DOMAIN]
//! GRPO rollout group advantage normalization & sparse-MoE domain balance audit types (0% I/O).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Single scored attempt belonging to an anonymized GRPO task rollout group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrpoRolloutSample {
    pub rollout_id: String,
    pub reward: f64,
    pub normalized_advantage: f64,
}

/// Group-Relative Policy Optimization (GRPO) group summary across rollouts sharing a task seed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrpoRolloutGroup {
    pub task_group_hash: String,
    pub samples: Vec<GrpoRolloutSample>,
    pub mean_reward: f64,
    /// True when all rollouts in the group had identical rewards (filtered out to save compute).
    pub zero_variance_filtered: bool,
}

/// Cohort-level sparse-MoE domain balance audit guarding against expert routing collapse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MoEBalanceReport {
    pub total_rollouts: usize,
    pub domain_counts: BTreeMap<String, usize>,
    pub horizon_counts: BTreeMap<String, usize>,
    pub difficulty_counts: BTreeMap<String, usize>,
    pub max_domain_share: f64,
    pub max_allowed_domain_share: f64,
    pub normalized_domain_entropy: f64,
    pub routing_collapse_risk: bool,
    pub warnings: Vec<String>,
}
