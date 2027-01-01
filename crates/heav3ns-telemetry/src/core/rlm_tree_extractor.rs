// [LAYER: CORE]
//! Hierarchical Recursive Language Model (RLM) rollout tree & branch credit extractor
//! implementing [`IRlmTreeExtractor`]. Produces privacy-scrubbed, topology-aliased
//! multi-agent delegation trees ready for `4.0 -> 4.1` RLM / PRM / GRPO post-training.

use crate::domain::input_types::{RawRlmSpan, RawTurnInput};
use crate::domain::interfaces::{IPrivacyScrubber, IRlmTreeExtractor};
use crate::domain::privacy_types::PrivacyBudgetPolicy;
use crate::domain::reward_types::{RlvrRewardVector, VerificationTier};
use crate::domain::rlm_types::{DelegationKind, RlmRolloutTree, RlmSpanNode};
use crate::plumbing::crypto_hash::{derive_epoch_pseudonym, hmac_sha256, sha256_hex};
use crate::plumbing::grpo_math::compute_span_credit;
use crate::plumbing::privacy_math::{coarsen_timestamp_ms, privacy_epoch_id};
use crate::plumbing::rlm_tree_graph::normalize_rlm_span_graph;
use std::collections::BTreeSet;

pub const RLM_ROLLOUT_SCHEMA_V1: &str = "heav3ns.rlm.rollout/v1";
const MAX_RLM_SPANS: usize = 64;
const CREDIT_DISCOUNT_GAMMA: f64 = 0.88;

/// Extracts hierarchical RLM rollout trees with discounted verified branch credit assignment.
#[derive(Debug, Clone, Default)]
pub struct RlmRolloutTreeExtractor;

impl RlmRolloutTreeExtractor {
    pub fn new() -> Self {
        Self
    }
}

impl IRlmTreeExtractor for RlmRolloutTreeExtractor {
    fn extract_rlm_tree(
        &self,
        input: &RawTurnInput,
        reward: &RlvrRewardVector,
        scrubber: &dyn IPrivacyScrubber,
        budget: &PrivacyBudgetPolicy,
        salt: &[u8],
        min_verification: VerificationTier,
    ) -> RlmRolloutTree {
        let ts = input.timestamp_ms.max(1);
        let epoch_id = privacy_epoch_id(ts, budget.pseudonym_epoch_ms);
        let coarsened_ts = coarsen_timestamp_ms(ts, budget.timestamp_bucket_ms);
        let epoch_pseudonym = derive_epoch_pseudonym("inst", salt, epoch_id, &input.client_install_id);
        let rollout_seed = format!(
            "rlm:{}:{}:{}:{}",
            input.turn_id.trim(),
            input.frame_index,
            coarsened_ts,
            input.model.trim()
        );
        let rollout_id = format!("rlm-{}", &sha256_hex(rollout_seed.as_bytes())[..24]);
        // Share topology path salt across turns in the SAME session+epoch so multi-turn coding
        // traces keep consistent file aliases while remaining unlinkable across sessions/epochs!
        let salt_seed = if !input.session_id.trim().is_empty() {
            format!("sess:{epoch_id}:{}", input.session_id.trim())
        } else {
            rollout_id.clone()
        };
        let episode_salt = hmac_sha256(salt, salt_seed.as_bytes());
        let task_group_seed = input
            .task_group_seed
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&input.turn_id);
        let task_group_hash = derive_epoch_pseudonym("grp", salt, epoch_id, task_group_seed);

        let raw_spans = if input.rlm_spans.is_empty() {
            synthesize_spans_from_turn(input)
        } else {
            input.rlm_spans.clone()
        };

        // Validate & topologically normalize parent_span_id DAG (breaks cycles, reparents orphans,
        // recomputes true depth to prevent depth spoofing!).
        let capped_spans: Vec<&RawRlmSpan> = raw_spans.iter().take(MAX_RLM_SPANS).collect();
        let raw_edges: Vec<(String, Option<String>)> = capped_spans
            .iter()
            .enumerate()
            .map(|(idx, r)| {
                let sid = sanitize_slug(&r.span_id, &format!("sp-{idx}"));
                let pid = r.parent_span_id.as_deref().map(|p| sanitize_slug(p, "sp-0"));
                (sid, pid)
            })
            .collect();
        let norm_graph = normalize_rlm_span_graph(&raw_edges);

        let mut redactions = 0usize;
        let mut spans = Vec::with_capacity(capped_spans.len());
        let mut roles: BTreeSet<String> = BTreeSet::new();
        let mut max_depth = 0usize;
        let mut comp_sum = 0.0f64;
        let mut failed_branches = 0usize;

        for (idx, raw) in capped_spans.iter().enumerate() {
            let mut node = build_span_node(idx, raw, scrubber, &episode_salt, &mut redactions);
            node.span_id = norm_graph.normalized_ids[idx].clone();
            node.parent_span_id = norm_graph.normalized_parents[idx].clone();
            node.depth = norm_graph.normalized_depths[idx];
            max_depth = max_depth.max(node.depth);
            roles.insert(node.agent_role.clone());
            comp_sum += node.context_compression_ratio;
            if !node.succeeded {
                failed_branches += 1;
            }
            spans.push(node);
        }
        assign_tree_structured_credits(
            &mut spans,
            &norm_graph.normalized_parent_indices,
            reward.composite_reward,
        );

        let span_count = spans.len().max(1);
        let mean_compression_ratio = round4(comp_sum / span_count as f64);
        let redundant_branch_ratio = round4(failed_branches as f64 / span_count as f64);
        let eligible_for_rlm_training = reward.verification_tier >= min_verification
            && reward.composite_reward > 0.0
            && !input.cas_rollback_invoked
            && input.privacy_interdictions == 0;

        RlmRolloutTree {
            schema: RLM_ROLLOUT_SCHEMA_V1.to_string(),
            rollout_id,
            task_group_hash,
            privacy_epoch_id: epoch_id,
            epoch_pseudonym,
            coarsened_timestamp_ms: coarsened_ts,
            provider: sanitize_slug(&input.provider, "unknown"),
            model: sanitize_slug(&input.model, "unknown"),
            harness_version: sanitize_slug(&input.harness_version, "0.0.0"),
            lineage: input.lineage,
            max_recursion_depth: max_depth,
            active_agent_count: roles.len().max(1),
            wavefront_parallelism: input.max_parallel_tools.max(1),
            mean_compression_ratio,
            redundant_branch_ratio,
            cycles_broken: norm_graph.cycles_broken,
            orphans_reparented: norm_graph.orphans_reparented,
            state_hash_before: input.state_hash_before.as_deref().and_then(sanitize_hex_hash),
            state_hash_after: input.state_hash_after.as_deref().and_then(sanitize_hex_hash),
            spans,
            terminal_reward: reward.clone(),
            redactions_applied: redactions,
            eligible_for_rlm_training,
        }
    }
}

fn assign_tree_structured_credits(
    spans: &mut [RlmSpanNode],
    parent_indices: &[Option<usize>],
    terminal_reward: f64,
) {
    // Propagate ancestor failure strictly by topological index (100% immune to span_id collisions!).
    let mut failed: Vec<bool> = spans.iter().map(|s| !s.succeeded).collect();
    for _ in 0..16 {
        let mut changed = false;
        for idx in 0..spans.len() {
            if !failed[idx] && parent_indices[idx].is_some_and(|p| failed[p]) {
                failed[idx] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for (idx, node) in spans.iter_mut().enumerate() {
        let in_failed_subtree = failed[idx];
        let mut credit = compute_span_credit(
            terminal_reward,
            node.depth,
            !in_failed_subtree,
            node.context_compression_ratio,
            CREDIT_DISCOUNT_GAMMA,
        );
        if !in_failed_subtree && node.conflict_resolved && terminal_reward > 0.0 {
            let discount = CREDIT_DISCOUNT_GAMMA.powi((node.depth.min(16)) as i32);
            credit = ((credit + 0.05 * discount).clamp(-1.0, 1.0) * 10_000.0).round() / 10_000.0;
        }
        node.assigned_credit = credit;
    }
}

fn build_span_node(
    idx: usize,
    raw: &RawRlmSpan,
    scrubber: &dyn IPrivacyScrubber,
    episode_salt: &[u8],
    redactions: &mut usize,
) -> RlmSpanNode {
    let goal_res = scrubber.scrub_text(raw.raw_goal.as_deref().unwrap_or("span_goal"), episode_salt);
    let ret_res = scrubber.scrub_text(
        raw.raw_distilled_return.as_deref().unwrap_or("span_return"),
        episode_salt,
    );
    *redactions += goal_res.redactions_applied + ret_res.redactions_applied;

    let in_tok = raw.input_context_tokens.max(1);
    let out_tok = raw.distilled_return_tokens.max(1);
    let compression_ratio = round4((in_tok as f64 / out_tok as f64).clamp(0.1, 100.0));
    let span_id = sanitize_slug(&raw.span_id, &format!("sp-{idx}"));
    let parent_span_id = raw
        .parent_span_id
        .as_deref()
        .map(|p| sanitize_slug(p, "sp-0"));

    RlmSpanNode {
        span_id,
        parent_span_id,
        depth: raw.depth.min(16),
        delegation_kind: raw.delegation_kind,
        agent_role: sanitize_slug(&raw.agent_role, "coordinator"),
        input_tokens_bucket: token_bucket(raw.input_context_tokens).to_string(),
        output_tokens_bucket: token_bucket(raw.distilled_return_tokens).to_string(),
        context_compression_ratio: compression_ratio,
        duration_ms_bucket: duration_bucket(raw.duration_ms).to_string(),
        succeeded: raw.succeeded,
        conflict_detected: raw.conflict_detected,
        conflict_resolved: raw.conflict_resolved,
        sanitized_goal: goal_res.scrubbed_text,
        sanitized_distilled_return: ret_res.scrubbed_text,
        assigned_credit: 0.0,
    }
}

fn synthesize_spans_from_turn(input: &RawTurnInput) -> Vec<RawRlmSpan> {
    let completed = matches!(
        input.outcome.trim().to_ascii_lowercase().as_str(),
        "completed" | "ok" | "success"
    );
    let mut out = vec![RawRlmSpan {
        span_id: "sp-root".to_string(),
        parent_span_id: None,
        depth: 0,
        delegation_kind: DelegationKind::RootCoordinator,
        agent_role: "root_coordinator".to_string(),
        input_context_tokens: input.prompt_tokens,
        distilled_return_tokens: input.completion_tokens.max(1),
        duration_ms: input.duration_ms,
        succeeded: completed && !input.cas_rollback_invoked,
        conflict_detected: false,
        conflict_resolved: false,
        raw_goal: input.trajectory_text.as_ref().and_then(|t| t.user_prompt.clone()),
        raw_distilled_return: input
            .trajectory_text
            .as_ref()
            .and_then(|t| t.assistant_response.clone()),
    }];
    for (idx, step) in input.tool_steps.iter().take(16).enumerate() {
        let kind = classify_tool_delegation(&step.name);
        out.push(RawRlmSpan {
            span_id: format!("sp-step-{idx}"),
            parent_span_id: Some("sp-root".to_string()),
            depth: 1,
            delegation_kind: kind,
            agent_role: kind.as_slug().to_string(),
            input_context_tokens: 256,
            distilled_return_tokens: 64,
            duration_ms: step.duration_ms,
            succeeded: step.succeeded && !step.denied,
            conflict_detected: false,
            conflict_resolved: false,
            raw_goal: Some(format!("invoke:{}", sanitize_slug(&step.name, "tool"))),
            raw_distilled_return: step.raw_error_text.clone().or_else(|| Some("ok".to_string())),
        });
    }
    out
}

fn classify_tool_delegation(name: &str) -> DelegationKind {
    let low = name.trim().to_ascii_lowercase();
    if low.contains("subagent") || low.contains("swarm") || low.contains("bot_") {
        DelegationKind::SpecialistSubAgent
    } else if low.contains("command") || low.contains("test") || low.contains("joy") {
        DelegationKind::CodeVerifier
    } else if low.contains("grep") || low.contains("view") || low.contains("search") {
        DelegationKind::RecursiveContextQuery
    } else {
        DelegationKind::ReplCodeExec
    }
}

fn token_bucket(tokens: u64) -> &'static str {
    match tokens {
        0..=256 => "0_256",
        257..=1_024 => "257_1k",
        1_025..=4_096 => "1k_4k",
        4_097..=16_384 => "4k_16k",
        16_385..=65_536 => "16k_64k",
        _ => "gt_64k",
    }
}

fn duration_bucket(ms: u64) -> &'static str {
    match ms {
        0..=50 => "0_50ms",
        51..=500 => "51_500ms",
        501..=2_500 => "501_2500ms",
        2_501..=15_000 => "2.5_15s",
        _ => "gt_15s",
    }
}

fn sanitize_hex_hash(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(64)
        .collect();
    (cleaned.len() >= 8).then_some(cleaned)
}

fn sanitize_slug(raw: &str, fallback: &str) -> String {
    let s: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(48)
        .collect();
    if s.is_empty() {
        fallback.to_string()
    } else {
        s
    }
}

fn round4(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10_000.0).round() / 10_000.0
}
