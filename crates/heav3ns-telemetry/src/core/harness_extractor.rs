// [LAYER: CORE]
//! Tier-2 agent harness engineering diagnostic extractor implementing [`IHarnessExtractor`].
//! Captures ordered tool transition DAGs, argument JSON *shapes* (zero values!), failure-to-recovery
//! edges, recurring friction patterns, cache/parallelism efficiency, and RLVR governance signals.

use crate::domain::harness_types::{
    HarnessDiagnosticFrame, HarnessFailurePattern, ToolStepTransition,
};
use crate::domain::input_types::{RawToolStep, RawTurnInput};
use crate::domain::interfaces::IHarnessExtractor;
use crate::domain::privacy_types::PrivacyBudgetPolicy;
use crate::domain::reward_types::{GovernanceMetrics, RlvrRewardVector};
use crate::plumbing::crypto_hash::{derive_epoch_pseudonym, sha256_hex};
use crate::plumbing::path_and_shape::project_json_shape;
use crate::plumbing::privacy_math::{coarsen_timestamp_ms, privacy_epoch_id};
use serde_json::json;
use std::collections::BTreeMap;

pub const HARNESS_DIAG_SCHEMA_V1: &str = "heav3ns.harness_diag/v1";
const MAX_STEP_TRANSITIONS: usize = 64;

/// Tier-2 harness engineering extractor producing zero-value structural execution DAGs.
#[derive(Debug, Clone, Default)]
pub struct HarnessDiagnosticExtractor;

impl HarnessDiagnosticExtractor {
    pub fn new() -> Self {
        Self
    }
}

impl IHarnessExtractor for HarnessDiagnosticExtractor {
    fn extract_harness(
        &self,
        input: &RawTurnInput,
        reward: &RlvrRewardVector,
        governance: &GovernanceMetrics,
        budget: &PrivacyBudgetPolicy,
        salt: &[u8],
    ) -> HarnessDiagnosticFrame {
        let ts = input.timestamp_ms.max(1);
        let epoch_id = privacy_epoch_id(ts, budget.pseudonym_epoch_ms);
        let coarsened_ts = coarsen_timestamp_ms(ts, budget.timestamp_bucket_ms);
        let epoch_pseudonym = derive_epoch_pseudonym("inst", salt, epoch_id, &input.client_install_id);
        let session_pseudonym = derive_epoch_pseudonym("sess", salt, epoch_id, &input.session_id);
        let event_seed = format!(
            "hd:{}:{}:{}:{}",
            input.turn_id.trim(),
            input.frame_index,
            coarsened_ts,
            input.model.trim()
        );
        let event_id = format!("hd-{}", &sha256_hex(event_seed.as_bytes())[..24]);

        let step_transitions = build_step_transitions(&input.tool_steps);
        let failure_patterns = detect_failure_patterns(input, &step_transitions);
        let parallel_efficiency_ratio = if input.llm_rounds == 0 {
            0.0
        } else {
            (input.parallel_tool_rounds as f64 / input.llm_rounds as f64).clamp(0.0, 1.0)
        };
        let cache_hit_ratio = if input.prompt_tokens == 0 {
            0.0
        } else {
            (input.cached_prompt_tokens.min(input.prompt_tokens) as f64
                / input.prompt_tokens as f64)
                .clamp(0.0, 1.0)
        };

        HarnessDiagnosticFrame {
            schema: HARNESS_DIAG_SCHEMA_V1.to_string(),
            event_id,
            privacy_epoch_id: epoch_id,
            epoch_pseudonym,
            session_pseudonym,
            coarsened_timestamp_ms: coarsened_ts,
            provider: sanitize_token(&input.provider, "unknown"),
            model: sanitize_token(&input.model, "unknown"),
            harness: sanitize_token(&input.harness, "heav3ns-code"),
            harness_version: sanitize_token(&input.harness_version, "0.0.0"),
            turn_kind: sanitize_token(&input.turn_kind, "interactive"),
            outcome: sanitize_token(&input.outcome, "failed"),
            step_transitions,
            failure_patterns,
            loop_breaker_triggered: input.loop_breaker_triggered,
            compaction_triggered: input.compaction_triggered,
            prefix_status: sanitize_token(&input.prefix_status, "unknown"),
            cas_rollback_invoked: input.cas_rollback_invoked,
            parallel_efficiency_ratio: (parallel_efficiency_ratio * 10_000.0).round() / 10_000.0,
            cache_hit_ratio: (cache_hit_ratio * 10_000.0).round() / 10_000.0,
            reward: reward.clone(),
            governance: governance.clone(),
        }
    }
}

fn build_step_transitions(steps: &[RawToolStep]) -> Vec<ToolStepTransition> {
    let mut out = Vec::with_capacity(steps.len().min(MAX_STEP_TRANSITIONS));
    let mut prev_name: Option<String> = None;
    let mut prev_failed = false;

    for (idx, step) in steps.iter().take(MAX_STEP_TRANSITIONS).enumerate() {
        let canon = sanitize_token(&step.name, "unknown_tool");
        let arg_shape = step
            .args
            .as_ref()
            .map(|v| project_json_shape(v, 4))
            .unwrap_or_else(|| json!("none"));
        let err_cat = step
            .error_category
            .as_deref()
            .map(|e| sanitize_token(e, "tool_error"));
        let recovered = prev_failed && step.succeeded && !step.denied;
        out.push(ToolStepTransition {
            step_index: idx,
            tool_name: canon.clone(),
            prev_tool_name: prev_name,
            succeeded: step.succeeded,
            denied: step.denied,
            output_truncated: step.output_truncated,
            duration_ms_bucket: duration_bucket(step.duration_ms).to_string(),
            arg_shape,
            error_category: err_cat,
            recovered_previous_failure: recovered,
        });
        prev_failed = !step.succeeded || step.denied;
        prev_name = Some(canon);
    }
    out
}

fn detect_failure_patterns(
    input: &RawTurnInput,
    steps: &[ToolStepTransition],
) -> Vec<HarnessFailurePattern> {
    let mut map: BTreeMap<String, (String, u32, bool)> = BTreeMap::new();
    let completed = matches!(
        input.outcome.trim().to_ascii_lowercase().as_str(),
        "completed" | "ok" | "success"
    );

    if input.loop_breaker_triggered {
        map.insert(
            "TOOL_LOOP_BREAKER".to_string(),
            ("high".to_string(), 1, completed),
        );
    }
    if input.prefix_status.to_ascii_lowercase().starts_with("drift") {
        map.insert(
            "KV_PREFIX_DRIFT".to_string(),
            ("medium".to_string(), 1, completed),
        );
    }
    if input.cas_rollback_invoked {
        map.insert(
            "CAS_ROLLBACK_TRIGGERED".to_string(),
            ("high".to_string(), 1, false),
        );
    }
    if input.ci_gate_ran && !input.ci_gate_passed {
        map.insert(
            "CI_GATE_BLOCKED".to_string(),
            (
                "high".to_string(),
                input.ci_gate_blocking_count.max(1) as u32,
                false,
            ),
        );
    }
    if input.approvals_denied > 0 {
        map.insert(
            "APPROVAL_DENIED_FRICTION".to_string(),
            ("medium".to_string(), input.approvals_denied as u32, completed),
        );
    }
    if input.compaction_triggered {
        map.insert(
            "CONTEXT_COMPACTION_PRESSURE".to_string(),
            ("low".to_string(), 1, completed),
        );
    }
    if input.privacy_interdictions > 0 {
        map.insert(
            "PRIVACY_OR_SANDBOX_INTERDICTION".to_string(),
            ("high".to_string(), input.privacy_interdictions as u32, completed),
        );
    }
    for st in steps {
        if !st.succeeded {
            let code = st
                .error_category
                .as_deref()
                .unwrap_or("TOOL_STEP_FAILURE")
                .to_ascii_uppercase();
            let entry = map
                .entry(code)
                .or_insert_with(|| ("medium".to_string(), 0, completed));
            entry.1 = entry.1.saturating_add(1);
        }
        if st.output_truncated {
            let entry = map
                .entry("TOOL_OUTPUT_TRUNCATED".to_string())
                .or_insert_with(|| ("low".to_string(), 0, completed));
            entry.1 = entry.1.saturating_add(1);
        }
    }

    map.into_iter()
        .map(|(pattern_code, (severity, occurrences, recovered))| HarnessFailurePattern {
            pattern_code,
            severity,
            occurrences,
            recovered,
        })
        .collect()
}

fn duration_bucket(ms: u64) -> &'static str {
    match ms {
        0..=10 => "0_10ms",
        11..=50 => "11_50ms",
        51..=250 => "51_250ms",
        251..=1_000 => "251_1000ms",
        1_001..=5_000 => "1_5s",
        5_001..=30_000 => "5_30s",
        _ => "gt_30s",
    }
}

fn sanitize_token(raw: &str, fallback: &str) -> String {
    let s: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
        .take(64)
        .collect();
    if s.is_empty() {
        fallback.to_string()
    } else {
        s
    }
}
