// [LAYER: CORE]
//! Local quantized/compact MoE & dense curriculum stratifier & GRPO group-relative
//! advantage estimator implementing [`ICurriculumStratifier`] (`<= DeepSeek-V4.1-Flash-1214-TrellisMX-2.65bpw-FLARE` or smaller).
//! Strictly bounded in memory (`<= 512` GRPO task groups, `<= 32` rollouts per group) and guards against expert collapse.

use crate::domain::curriculum_types::{
    CurriculumTag, DifficultyBucket, HorizonClass, TaskDomain,
};
use crate::domain::grpo_types::{GrpoRolloutGroup, GrpoRolloutSample, MoEBalanceReport};
use crate::domain::input_types::RawTurnInput;
use crate::domain::interfaces::ICurriculumStratifier;
use crate::domain::rlm_types::DelegationKind;
use crate::plumbing::grpo_math::{compute_grpo_advantages, moe_stratum_balance_over};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

const MAX_GRPO_GROUPS: usize = 512;
const MAX_SAMPLES_PER_GROUP: usize = 32;
const TOTAL_MOE_DOMAIN_EXPERTS: usize = 8;

#[derive(Debug, Default)]
struct StratifierState {
    total_rollouts: usize,
    domain_counts: BTreeMap<String, usize>,
    horizon_counts: BTreeMap<String, usize>,
    difficulty_counts: BTreeMap<String, usize>,
    group_order: VecDeque<String>,
    groups: BTreeMap<String, Vec<(String, f64)>>,
}

/// Thread-safe MoE curriculum stratifier & GRPO group advantage aggregator.
#[derive(Debug, Default)]
pub struct MoECurriculumStratifier {
    state: Mutex<StratifierState>,
}

impl MoECurriculumStratifier {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ICurriculumStratifier for MoECurriculumStratifier {
    fn classify_turn(&self, input: &RawTurnInput) -> CurriculumTag {
        let domain = classify_domain(input);
        let horizon = classify_horizon(input);
        let difficulty = classify_difficulty(input);
        CurriculumTag {
            domain,
            horizon,
            difficulty,
        }
    }

    fn record_rollout(
        &self,
        tag: &CurriculumTag,
        task_group_hash: &str,
        rollout_id: &str,
        reward: f64,
        max_domain_share: f64,
    ) -> MoEBalanceReport {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.total_rollouts += 1;
        *guard
            .domain_counts
            .entry(tag.domain.as_slug().to_string())
            .or_insert(0) += 1;
        *guard
            .horizon_counts
            .entry(format!("{:?}", tag.horizon).to_ascii_lowercase())
            .or_insert(0) += 1;
        *guard
            .difficulty_counts
            .entry(format!("{:?}", tag.difficulty).to_ascii_lowercase())
            .or_insert(0) += 1;

        if !guard.groups.contains_key(task_group_hash) {
            while guard.group_order.len() >= MAX_GRPO_GROUPS {
                if let Some(oldest) = guard.group_order.pop_front() {
                    guard.groups.remove(&oldest);
                }
            }
            guard.group_order.push_back(task_group_hash.to_string());
        }
        let samples = guard.groups.entry(task_group_hash.to_string()).or_default();
        if samples.len() >= MAX_SAMPLES_PER_GROUP {
            samples.remove(0);
        }
        samples.push((rollout_id.to_string(), reward));

        build_balance_report(&guard, max_domain_share)
    }

    fn compute_grpo_groups(&self) -> Vec<GrpoRolloutGroup> {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::with_capacity(guard.groups.len());
        for (group_hash, entries) in &guard.groups {
            let rewards: Vec<f64> = entries.iter().map(|(_, r)| *r).collect();
            let (advs, zero_var) = compute_grpo_advantages(&rewards);
            let mean = if rewards.is_empty() {
                0.0
            } else {
                (rewards.iter().sum::<f64>() / rewards.len() as f64 * 10_000.0).round() / 10_000.0
            };
            let samples = entries
                .iter()
                .zip(advs.into_iter())
                .map(|((id, r), a)| GrpoRolloutSample {
                    rollout_id: id.clone(),
                    reward: *r,
                    normalized_advantage: a,
                })
                .collect();
            out.push(GrpoRolloutGroup {
                task_group_hash: group_hash.clone(),
                samples,
                mean_reward: mean,
                zero_variance_filtered: zero_var,
            });
        }
        out
    }

    fn moe_balance_snapshot(&self, max_domain_share: f64) -> MoEBalanceReport {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        build_balance_report(&guard, max_domain_share)
    }
}

fn classify_domain(input: &RawTurnInput) -> TaskDomain {
    // Only classify as MultiAgentCoordination when genuine multi-agent delegation occurs
    // (SpecialistSubAgent / PeerDebate / pod_swarm / swarm tools) — NOT ordinary depth-1
    // single-agent REPL/verifier tool spans, which would starve the other 7 MoE experts!
    let has_multi_agent = input.rlm_spans.iter().any(|s| {
        matches!(
            s.delegation_kind,
            DelegationKind::SpecialistSubAgent | DelegationKind::ConflictResolver
        ) || s.depth >= 2
    }) || input.turn_kind.eq_ignore_ascii_case("pod_swarm")
        || input.tool_steps.iter().any(|s| {
            let n = s.name.to_ascii_lowercase();
            n.contains("subagent") || n.contains("swarm") || n.contains("bot_")
        });
    if has_multi_agent {
        return TaskDomain::MultiAgentCoordination;
    }
    if input.privacy_interdictions > 0 {
        return TaskDomain::SecurityHardening;
    }
    if input.tool_steps.windows(2).any(|w| !w[0].succeeded && w[1].succeeded) {
        return TaskDomain::ToolRecovery;
    }
    if input.turn_kind.eq_ignore_ascii_case("repair") || input.retries > 0 {
        return TaskDomain::DebuggingRepair;
    }
    if input.ci_gate_ran && input.files_changed_count == 0 {
        return TaskDomain::VerificationTesting;
    }
    if input.files_changed_count >= 4 {
        return TaskDomain::ArchitectureRefactor;
    }
    if input.files_changed_count == 0 && input.commands_run == 0 {
        return TaskDomain::KnowledgeSynthesis;
    }
    TaskDomain::SystemsCoding
}

fn classify_horizon(input: &RawTurnInput) -> HorizonClass {
    let depth_score = input.llm_rounds.max(input.tool_steps.len()).max(input.rlm_spans.len());
    match depth_score {
        0..=3 => HorizonClass::Short1To3,
        4..=12 => HorizonClass::Medium4To12,
        13..=40 => HorizonClass::Long13To40,
        _ => HorizonClass::UltraLong40Plus,
    }
}

fn classify_difficulty(input: &RawTurnInput) -> DifficultyBucket {
    let max_depth = input.rlm_spans.iter().map(|s| s.depth).max().unwrap_or(0);
    let score = input.retries
        + usize::from(input.loop_breaker_triggered) * 2
        + usize::from(input.compaction_triggered) * 2
        + max_depth * 2
        + usize::from(input.files_changed_count >= 5);
    match score {
        0 => DifficultyBucket::Trivial,
        1..=2 => DifficultyBucket::Moderate,
        3..=5 => DifficultyBucket::Hard,
        _ => DifficultyBucket::Frontier,
    }
}

fn build_balance_report(s: &StratifierState, max_allowed_share: f64) -> MoEBalanceReport {
    let cap = max_allowed_share.clamp(0.15, 1.0);
    let counts: Vec<usize> = s.domain_counts.values().copied().collect();
    let (max_share, norm_entropy) = moe_stratum_balance_over(&counts, TOTAL_MOE_DOMAIN_EXPERTS);
    let mut warnings = Vec::new();
    if s.total_rollouts >= 10 && max_share > cap {
        warnings.push(format!("moe_domain_share_exceeded:{max_share:.3}>{cap:.3}"));
    }
    if s.total_rollouts >= 10 && norm_entropy < 0.35 {
        warnings.push(format!("moe_low_domain_entropy:{norm_entropy:.3}"));
    }
    MoEBalanceReport {
        total_rollouts: s.total_rollouts,
        domain_counts: s.domain_counts.clone(),
        horizon_counts: s.horizon_counts.clone(),
        difficulty_counts: s.difficulty_counts.clone(),
        max_domain_share: max_share,
        max_allowed_domain_share: cap,
        normalized_domain_entropy: norm_entropy,
        routing_collapse_risk: !warnings.is_empty(),
        warnings,
    }
}
