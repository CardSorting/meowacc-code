// [LAYER: CORE]
//! Multi-turn long-horizon session stitcher implementing [`ILongHorizonStitcher`].
//! Bounded (`<= 128` active sessions, `<= 64` turns/session, `<= 16` DPO pairs/session),
//! deterministically recomputes compaction indices after FIFO eviction (zero index drift!),
//! tracks CAS state-hash continuity, synthesizes multi-step (up to 4-turn lookback)
//! cross-turn DPO recovery pairs, and propagates backward discounted temporal credit.

use crate::domain::finetune_types::DpoPreferencePair;
use crate::domain::horizon_types::{HorizonTurnLink, LongHorizonEpisode};
use crate::domain::interfaces::ILongHorizonStitcher;
use crate::domain::reward_types::VerificationTier;
use crate::domain::rlm_types::RlmRolloutTree;
use crate::plumbing::crypto_hash::sha256_hex;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

pub const LONG_HORIZON_SCHEMA_V1: &str = "heav3ns.rlm.horizon/v1";
const MAX_ACTIVE_SESSIONS: usize = 128;
const MAX_TURNS_PER_SESSION: usize = 64;
const MAX_DPO_PAIRS_PER_HORIZON: usize = 16;
const RECOVERY_LOOKBACK_TURNS: usize = 4;
const HORIZON_GAMMA: f64 = 0.90;

#[derive(Debug, Default)]
struct StitcherState {
    order: VecDeque<String>,
    sessions: BTreeMap<String, LongHorizonEpisode>,
}

/// Thread-safe bounded multi-turn long-horizon session stitcher for RLM post-training.
#[derive(Debug, Default)]
pub struct LongHorizonSessionStitcher {
    state: Mutex<StitcherState>,
}

impl LongHorizonSessionStitcher {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ILongHorizonStitcher for LongHorizonSessionStitcher {
    fn record_turn_link(
        &self,
        session_pseudonym: &str,
        tree: &RlmRolloutTree,
        turn_kind: &str,
        outcome: &str,
        compaction_occurred: bool,
        cas_rollback: bool,
    ) -> LongHorizonEpisode {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.sessions.contains_key(session_pseudonym) {
            while guard.order.len() >= MAX_ACTIVE_SESSIONS {
                if let Some(oldest) = guard.order.pop_front() {
                    guard.sessions.remove(&oldest);
                }
            }
            guard.order.push_back(session_pseudonym.to_string());
        }

        let ep = guard
            .sessions
            .entry(session_pseudonym.to_string())
            .or_insert_with(|| init_horizon_episode(session_pseudonym, tree));

        if ep.turns.len() >= MAX_TURNS_PER_SESSION {
            ep.turns.remove(0);
        }

        ep.turns.push(HorizonTurnLink {
            turn_index: 0,
            rollout_id: tree.rollout_id.clone(),
            turn_kind: turn_kind.to_string(),
            outcome: outcome.to_string(),
            compaction_occurred,
            cas_rollback,
            state_hash_before: tree.state_hash_before.clone(),
            state_hash_after: tree.state_hash_after.clone(),
            local_reward: tree.terminal_reward.composite_reward,
            propagated_horizon_credit: tree.terminal_reward.composite_reward,
        });

        // Re-index turns and deterministically recompute compaction indices (zero stale-index drift!).
        ep.compaction_turn_indices.clear();
        for (idx, link) in ep.turns.iter_mut().enumerate() {
            link.turn_index = idx;
            if link.compaction_occurred {
                ep.compaction_turn_indices.push(idx);
            }
        }

        ep.turn_count = ep.turns.len();
        ep.terminal_reward = tree.terminal_reward.clone();
        ep.cas_chain_contiguous = check_cas_continuity(&ep.turns);
        propagate_temporal_credit(&mut ep.turns, tree.terminal_reward.composite_reward);
        synthesize_cross_turn_dpo(ep, tree);
        ep.eligible_for_horizon_training = ep.turn_count >= 2
            && tree.eligible_for_rlm_training
            && tree.terminal_reward.verification_tier >= VerificationTier::E2CommandExitZero;

        ep.clone()
    }

    fn finalized_horizons(&self) -> Vec<LongHorizonEpisode> {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.sessions.values().cloned().collect()
    }
}

fn init_horizon_episode(session_pseudonym: &str, tree: &RlmRolloutTree) -> LongHorizonEpisode {
    let seed = format!(
        "hor:{}:{}:{}",
        tree.privacy_epoch_id, session_pseudonym, tree.task_group_hash
    );
    LongHorizonEpisode {
        schema: LONG_HORIZON_SCHEMA_V1.to_string(),
        horizon_id: format!("hor-{}", &sha256_hex(seed.as_bytes())[..22]),
        privacy_epoch_id: tree.privacy_epoch_id,
        epoch_pseudonym: tree.epoch_pseudonym.clone(),
        session_pseudonym: session_pseudonym.to_string(),
        task_group_hash: tree.task_group_hash.clone(),
        coarsened_timestamp_ms: tree.coarsened_timestamp_ms,
        lineage: tree.lineage,
        turn_count: 0,
        compaction_turn_indices: Vec::new(),
        cas_chain_contiguous: true,
        turns: Vec::new(),
        synthesized_dpo_pairs: Vec::new(),
        terminal_reward: tree.terminal_reward.clone(),
        eligible_for_horizon_training: false,
    }
}

fn check_cas_continuity(turns: &[HorizonTurnLink]) -> bool {
    for pair in turns.windows(2) {
        if let (Some(prev_after), Some(next_before)) = (
            pair[0].state_hash_after.as_deref(),
            pair[1].state_hash_before.as_deref(),
        ) {
            if prev_after != next_before {
                return false;
            }
        }
    }
    true
}

fn propagate_temporal_credit(turns: &mut [HorizonTurnLink], terminal_reward: f64) {
    let n = turns.len();
    for (idx, link) in turns.iter_mut().enumerate() {
        let steps_from_end = n.saturating_sub(1 + idx).min(32) as i32;
        let discount = HORIZON_GAMMA.powi(steps_from_end);
        let credit = if link.cas_rollback || link.local_reward < -0.2 {
            link.local_reward.min(-0.25)
        } else {
            (0.65 * terminal_reward * discount + 0.35 * link.local_reward).clamp(-1.0, 1.0)
        };
        link.propagated_horizon_credit = (credit * 10_000.0).round() / 10_000.0;
    }
}

fn synthesize_cross_turn_dpo(ep: &mut LongHorizonEpisode, latest: &RlmRolloutTree) {
    if !latest.eligible_for_rlm_training || ep.turns.len() < 2 {
        return;
    }
    let last_idx = ep.turns.len() - 1;
    let lookback_start = last_idx.saturating_sub(RECOVERY_LOOKBACK_TURNS);
    let Some(failed_turn) = ep.turns[lookback_start..last_idx]
        .iter()
        .rev()
        .find(|t| t.cas_rollback || t.outcome == "failed" || t.outcome == "rolled_back")
    else {
        return;
    };

    let pair_id = format!(
        "hdpo-{}",
        &sha256_hex(
            format!("{}:{}:{}", ep.horizon_id, failed_turn.rollout_id, latest.rollout_id)
                .as_bytes()
        )[..20]
    );
    if ep.synthesized_dpo_pairs.iter().any(|p| p.pair_id == pair_id) {
        return;
    }
    let chosen_summary = latest
        .spans
        .first()
        .map(|s| s.sanitized_distilled_return.clone())
        .unwrap_or_else(|| "verified_terminal_recovery".to_string());
    if ep.synthesized_dpo_pairs.len() >= MAX_DPO_PAIRS_PER_HORIZON {
        ep.synthesized_dpo_pairs.remove(0);
    }
    ep.synthesized_dpo_pairs.push(DpoPreferencePair {
        pair_id,
        episode_id: ep.horizon_id.clone(),
        privacy_epoch_id: ep.privacy_epoch_id,
        epoch_pseudonym: ep.epoch_pseudonym.clone(),
        contrast_source: if failed_turn.cas_rollback {
            "cross_turn_cas_rollback_recovery".to_string()
        } else {
            "cross_turn_failure_recovery".to_string()
        },
        prompt_context: format!(
            "horizon_turn_{}_to_{}",
            failed_turn.turn_index, last_idx
        ),
        chosen_trace: chosen_summary,
        rejected_trace: format!(
            "turn_outcome:{} rollout:{}",
            failed_turn.outcome, failed_turn.rollout_id
        ),
        chosen_verification: latest.terminal_reward.verification_tier,
        reward_margin: ((latest.terminal_reward.composite_reward - failed_turn.local_reward)
            .clamp(0.2, 2.0)
            * 10_000.0)
            .round()
            / 10_000.0,
        lineage: ep.lineage,
    });
}
