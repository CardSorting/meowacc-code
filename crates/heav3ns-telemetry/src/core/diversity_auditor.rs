// [LAYER: CORE]
//! Anti-feedback-loop-collapse RSI diversity & contamination auditor implementing
//! [`IDiversityAuditor`]. Maintains strictly bounded SimHash ring history (`<= 4096`),
//! detects near-duplicate collapse, enforces synthetic-ratio ceilings, and screens eval fixtures.

use crate::domain::input_types::RawTurnInput;
use crate::domain::interfaces::IDiversityAuditor;
use crate::domain::lineage_types::{ContaminationVerdict, DiversityReport, LineageOrigin};
use crate::plumbing::trajectory_math::hamming_distance_64;
use std::collections::VecDeque;
use std::sync::Mutex;

const MAX_SIMHASH_HISTORY: usize = 4096;
const RECENT_COLLAPSE_WINDOW: usize = 64;
const RECENT_WINDOW_MIN_SAMPLES: usize = 16;
const NEAR_DUP_HAMMING_THRESHOLD: u32 = 4;

const FORBIDDEN_PLACEHOLDER_PROVIDERS: &[&str] = &[
    "synthetic-lab",
    "scripted",
    "test",
    "mock",
    "demo",
    "placeholder",
];

const EVAL_BENCHMARK_MARKERS: &[&str] = &[
    "swe-bench",
    "humaneval",
    "mbpp",
    "mmlu",
    "gpqa",
    "livecodebench",
    "flight-test-",
    "token-mill",
    "prefix-drifter",
];

#[derive(Debug, Default)]
struct AuditorState {
    simhashes: VecDeque<u64>,
    /// Bounded sliding window of `(is_near_dup, is_synthetic, entropy)` catching mid-run RSI
    /// mode collapse even after thousands of healthy warmup episodes!
    recent_window: VecDeque<(bool, bool, f64)>,
    total_episodes: usize,
    near_duplicates: usize,
    synthetic_count: usize,
    entropy_sum: f64,
}

/// Thread-safe bounded diversity & contamination auditor protecting finetuning loops from collapse.
#[derive(Debug, Default)]
pub struct RsiDiversityAuditor {
    state: Mutex<AuditorState>,
}

impl RsiDiversityAuditor {
    pub fn new() -> Self {
        Self::default()
    }
}

impl IDiversityAuditor for RsiDiversityAuditor {
    fn check_contamination(&self, input: &RawTurnInput) -> ContaminationVerdict {
        let mut reasons = Vec::new();
        let prov = input.provider.trim().to_ascii_lowercase();
        let model = input.model.trim().to_ascii_lowercase();
        let turn_low = input.turn_id.trim().to_ascii_lowercase();

        let is_placeholder = prov.is_empty()
            || model.is_empty()
            || FORBIDDEN_PLACEHOLDER_PROVIDERS.contains(&prov.as_str())
            || matches!(model.as_str(), "test" | "mock" | "dummy" | "m");
        if is_placeholder {
            reasons.push("placeholder_or_mock_provider_model".to_string());
        }

        let harness_low = input.harness.trim().to_ascii_lowercase();
        let traj_texts: Vec<String> = input
            .trajectory_text
            .as_ref()
            .map(|t| {
                [
                    t.user_prompt.as_deref(),
                    t.assistant_response.as_deref(),
                    t.rejected_attempt.as_deref(),
                    t.chosen_recovery.as_deref(),
                ]
                .into_iter()
                .flatten()
                .map(|s| s.to_ascii_lowercase())
                .collect()
            })
            .unwrap_or_default();
        let is_eval = EVAL_BENCHMARK_MARKERS.iter().any(|m| {
            model.contains(m)
                || turn_low.contains(m)
                || harness_low.contains(m)
                || traj_texts.iter().any(|t| t.contains(m))
        });
        if is_eval {
            reasons.push("benchmark_eval_contamination_marker".to_string());
        }

        // Physics gate: cloud providers cannot finish TLS + inference in <250ms total or <50ms LLM wait.
        let is_loopback_physics = (!input.is_local_provider
            && (input.duration_ms < 250 || (input.llm_wait_ms > 0 && input.llm_wait_ms < 50)))
            || (input.duration_ms < 500 && !input.tokens_exact && input.llm_wait_ms == 0);
        if is_loopback_physics {
            reasons.push("physics_loopback_mock_artifact".to_string());
        }

        ContaminationVerdict {
            clean: reasons.is_empty(),
            is_benchmark_eval_fixture: is_eval,
            is_placeholder_or_mock: is_placeholder,
            is_loopback_physics_violation: is_loopback_physics,
            reasons,
        }
    }

    fn record_and_audit(
        &self,
        simhash: u64,
        entropy: f64,
        lineage: LineageOrigin,
        max_synthetic_ratio: f64,
    ) -> DiversityReport {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let is_near_dup = guard
            .simhashes
            .iter()
            .any(|&prev| hamming_distance_64(prev, simhash) <= NEAR_DUP_HAMMING_THRESHOLD);

        let is_synth = lineage.is_synthetic_or_autonomous();
        let clamped_ent = entropy.clamp(0.0, 1.0);
        guard.total_episodes += 1;
        if is_near_dup {
            guard.near_duplicates += 1;
        }
        if is_synth {
            guard.synthetic_count += 1;
        }
        guard.entropy_sum += clamped_ent;

        if guard.recent_window.len() >= RECENT_COLLAPSE_WINDOW {
            guard.recent_window.pop_front();
        }
        guard.recent_window.push_back((is_near_dup, is_synth, clamped_ent));

        if guard.simhashes.len() >= MAX_SIMHASH_HISTORY {
            guard.simhashes.pop_front();
        }
        guard.simhashes.push_back(simhash);

        build_report(&guard, max_synthetic_ratio)
    }

    fn snapshot_report(&self, max_synthetic_ratio: f64) -> DiversityReport {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        build_report(&guard, max_synthetic_ratio)
    }
}

fn build_report(s: &AuditorState, max_synthetic_ratio: f64) -> DiversityReport {
    let ceiling = max_synthetic_ratio.clamp(0.0, 1.0);
    if s.total_episodes == 0 {
        return DiversityReport {
            max_synthetic_ceiling: ceiling,
            ..Default::default()
        };
    }
    let total = s.total_episodes as f64;
    let duplicate_rate = (s.near_duplicates as f64 / total).clamp(0.0, 1.0);
    let mean_entropy = (s.entropy_sum / total).clamp(0.0, 1.0);
    let synthetic_ratio = (s.synthetic_count as f64 / total).clamp(0.0, 1.0);
    let mut warnings = Vec::new();

    if synthetic_ratio > ceiling {
        warnings.push(format!(
            "synthetic_ratio_exceeded:{synthetic_ratio:.3}>{ceiling:.3}"
        ));
    }
    if s.total_episodes >= 10 && duplicate_rate > 0.45 {
        warnings.push(format!("near_duplicate_collapse_risk:{duplicate_rate:.3}"));
    }
    if s.total_episodes >= 10 && mean_entropy < 0.20 {
        warnings.push(format!("low_trajectory_entropy:{mean_entropy:.3}"));
    }
    append_recent_window_warnings(&s.recent_window, ceiling, &mut warnings);

    DiversityReport {
        total_episodes: s.total_episodes,
        unique_trajectories: s.total_episodes.saturating_sub(s.near_duplicates),
        near_duplicate_count: s.near_duplicates,
        duplicate_rate: round4(duplicate_rate),
        mean_sequence_entropy: round4(mean_entropy),
        synthetic_ratio: round4(synthetic_ratio),
        max_synthetic_ceiling: ceiling,
        collapse_risk_detected: !warnings.is_empty(),
        warnings,
    }
}

fn append_recent_window_warnings(
    window: &VecDeque<(bool, bool, f64)>,
    ceiling: f64,
    warnings: &mut Vec<String>,
) {
    if window.len() < RECENT_WINDOW_MIN_SAMPLES {
        return;
    }
    let n = window.len() as f64;
    let recent_dup = window.iter().filter(|(d, _, _)| *d).count() as f64 / n;
    let recent_synth = window.iter().filter(|(_, syn, _)| *syn).count() as f64 / n;
    let recent_ent = window.iter().map(|(_, _, e)| *e).sum::<f64>() / n;
    if recent_synth > ceiling {
        warnings.push(format!("recent_window_synthetic_surge:{recent_synth:.3}>{ceiling:.3}"));
    }
    if recent_dup > 0.45 {
        warnings.push(format!("recent_window_duplicate_collapse:{recent_dup:.3}"));
    }
    if recent_ent < 0.20 {
        warnings.push(format!("recent_window_entropy_collapse:{recent_ent:.3}"));
    }
}

fn round4(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10_000.0).round() / 10_000.0
}
