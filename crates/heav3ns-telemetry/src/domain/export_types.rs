// [LAYER: DOMAIN]
//! Frontier GRPO / RL-trainer-ready export record & split summary types (0% I/O, <= 3 structs).

use crate::domain::curriculum_types::CurriculumTag;
use crate::domain::horizon_types::DatasetSplitKind;
use crate::domain::rlm_types::RlmRolloutTree;
use serde::{Deserialize, Serialize};

/// Single GRPO-ready training record pairing a verified RLM rollout tree with its exact
/// group-relative normalized advantage, MoE curriculum tag, and leak-proof split assignment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrpoTrainingRecord {
    pub schema: String,
    pub rollout: RlmRolloutTree,
    pub curriculum: CurriculumTag,
    pub grpo_advantage: f64,
    pub split: DatasetSplitKind,
}

/// Aggregate summary produced alongside a verified GRPO export bundle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrpoExportSummary {
    pub total_records: usize,
    pub train_records: usize,
    pub holdout_eval_records: usize,
    pub zero_variance_groups_dropped: usize,
    pub unique_task_groups: usize,
    pub mean_recursion_depth: f64,
    pub content_sha256: String,
}
