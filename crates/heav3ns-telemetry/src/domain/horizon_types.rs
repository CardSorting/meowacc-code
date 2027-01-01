// [LAYER: DOMAIN]
//! Multi-turn long-horizon episode stitching contracts (0% I/O, <= 3 structs).
//! Links sequential turns across context compactions, CAS state transitions, and delayed
//! terminal verification so RLM trainers perform true long-horizon temporal credit assignment.

use crate::domain::finetune_types::DpoPreferencePair;
use crate::domain::lineage_types::LineageOrigin;
use crate::domain::reward_types::RlvrRewardVector;
use serde::{Deserialize, Serialize};

/// Deterministic leak-proof train/eval split assigned strictly at the `task_group_hash` level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DatasetSplitKind {
    #[default]
    Train,
    HoldoutEval,
}

/// Single turn link inside a stitched multi-turn long-horizon session rollout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HorizonTurnLink {
    pub turn_index: usize,
    pub rollout_id: String,
    pub turn_kind: String,
    pub outcome: String,
    pub compaction_occurred: bool,
    pub cas_rollback: bool,
    pub state_hash_before: Option<String>,
    pub state_hash_after: Option<String>,
    pub local_reward: f64,
    /// Discounted temporal credit propagated backward from the session's verified terminal turn.
    pub propagated_horizon_credit: f64,
}

/// Coherent multi-turn long-horizon coding/knowledge episode stitched by `session_pseudonym`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LongHorizonEpisode {
    pub schema: String,
    pub horizon_id: String,
    pub privacy_epoch_id: u64,
    pub epoch_pseudonym: String,
    pub session_pseudonym: String,
    pub task_group_hash: String,
    pub coarsened_timestamp_ms: u64,
    pub lineage: LineageOrigin,
    pub turn_count: usize,
    pub compaction_turn_indices: Vec<usize>,
    pub cas_chain_contiguous: bool,
    pub turns: Vec<HorizonTurnLink>,
    pub synthesized_dpo_pairs: Vec<DpoPreferencePair>,
    pub terminal_reward: RlvrRewardVector,
    pub eligible_for_horizon_training: bool,
}
