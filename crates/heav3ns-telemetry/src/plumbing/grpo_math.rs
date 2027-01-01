// [LAYER: PLUMBING]
//! Pure stateless mathematical primitives for GRPO group-relative advantages,
//! recursive RLM tree credit propagation, and sparse-MoE domain balance auditing (0% I/O).

/// Computes GRPO group-relative normalized advantages `A_i = (r_i - mean) / (std + eps)`.
/// Returns `(advantages, is_zero_variance)` — zero-variance groups (`all_pass` or `all_fail`)
/// should be filtered out of GRPO batches to avoid wasted compute and gradient noise.
pub fn compute_grpo_advantages(rewards: &[f64]) -> (Vec<f64>, bool) {
    if rewards.len() < 2 {
        return (vec![0.0; rewards.len()], true);
    }
    let n = rewards.len() as f64;
    let mean = rewards.iter().copied().sum::<f64>() / n;
    let var = rewards
        .iter()
        .map(|&r| {
            let d = r - mean;
            d * d
        })
        .sum::<f64>()
        / n;
    let std = var.sqrt();
    if !std.is_finite() || std < 1e-4 {
        return (vec![0.0; rewards.len()], true);
    }
    let adv: Vec<f64> = rewards
        .iter()
        .map(|&r| (((r - mean) / (std + 1e-6)).clamp(-4.0, 4.0) * 10_000.0).round() / 10_000.0)
        .collect();
    (adv, false)
}

/// Propagates terminal verified reward backward to a recursive RLM span at `depth` with
/// discount factor `gamma` (`0.5..=0.99`), modulated by whether the child span succeeded
/// and achieved net context compression (`compression_ratio`). Compression bonus is strictly
/// gated on positive `terminal_reward > 0.0` so failed rollouts cannot earn positive credit!
pub fn compute_span_credit(
    terminal_reward: f64,
    depth: usize,
    span_succeeded: bool,
    compression_ratio: f64,
    gamma: f64,
) -> f64 {
    let g = gamma.clamp(0.5, 0.99);
    let discount = g.powi((depth.min(16)) as i32);
    let base = if span_succeeded {
        terminal_reward * discount
    } else {
        // Failed or dead-end child sub-calls receive negative credit even if parent recovered.
        -(0.35 * discount)
    };
    // Reward productive context compression ONLY when both span succeeded AND rollout succeeded.
    let comp_bonus = if span_succeeded && terminal_reward > 0.0 && compression_ratio > 1.5 {
        (0.08 * (compression_ratio.ln().min(2.0))) * discount
    } else {
        0.0
    };
    (((base + comp_bonus).clamp(-1.0, 1.0)) * 10_000.0).round() / 10_000.0
}

/// Computes maximum single-stratum share (`[0.0, 1.0]`) and normalized entropy across `counts`
/// normalized over the full `total_strata` expert universe (catching dead/unrouted MoE experts!).
pub fn moe_stratum_balance_over(counts: &[usize], total_strata: usize) -> (f64, f64) {
    let total: usize = counts.iter().sum();
    if total == 0 {
        return (0.0, 0.0);
    }
    let max_c = counts.iter().copied().max().unwrap_or(0);
    let max_share = (max_c as f64 / total as f64).clamp(0.0, 1.0);
    let denom_strata = total_strata.max(counts.len()).max(2);
    let mut h = 0.0f64;
    for &c in counts {
        if c > 0 {
            let p = c as f64 / total as f64;
            h -= p * p.log2();
        }
    }
    let norm_h = (h / (denom_strata as f64).log2()).clamp(0.0, 1.0);
    (round4(max_share), round4(norm_h))
}

/// Computes maximum single-stratum share (`[0.0, 1.0]`) and normalized entropy across domain counts
/// for local quantized/compact MoE & multi-domain curriculum balance monitoring.
pub fn moe_stratum_balance(counts: &[usize]) -> (f64, f64) {
    moe_stratum_balance_over(counts, counts.len())
}

fn round4(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10_000.0).round() / 10_000.0
}
