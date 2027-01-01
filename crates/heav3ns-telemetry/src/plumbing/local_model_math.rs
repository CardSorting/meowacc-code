// [LAYER: PLUMBING]
//! Pure stateless mathematical primitives for local quantized / compact model fine-tuning
//! (`<= DeepSeek-V4.1-Flash-1214-TrellisMX-2.65bpw-FLARE` or smaller local dense/MoE models):
//! VRAM footprint estimation, Quantization-Aware Distillation (QAD) priority weighting,
//! and sequence-packing classification (0% I/O, zero cross-zone imports).

const BYTES_PER_GIB: f64 = 1_073_741_824.0;

/// Estimates quantized base-weight memory footprint in GiB for `params_b` billion parameters
/// at `effective_bpw` bits-per-weight with scale/metadata `overhead_factor` (e.g., `1.06`).
pub fn estimate_quantized_weights_gib(
    params_b: f64,
    effective_bpw: f64,
    overhead_factor: f64,
) -> f64 {
    if !params_b.is_finite()
        || !effective_bpw.is_finite()
        || !overhead_factor.is_finite()
        || params_b <= 0.0
        || effective_bpw <= 0.0
    {
        return 0.0;
    }
    let raw_bytes = params_b * 1_000_000_000.0 * (effective_bpw / 8.0) * overhead_factor.max(1.0);
    round3(raw_bytes / BYTES_PER_GIB)
}

/// Estimates local training peak VRAM (GiB) for adapter-based (`QLoRA`/`LoRA`/`QAD`/`DoRA`)
/// or small-dense (`<= 14B`) fine-tuning with gradient checkpointing.
///
/// When `stream_inactive_experts` is true (e.g., FLARE-style VRAM-pooled sparse MoE), only
/// the resident active-slice fraction plus quantization scales stay pinned in hot VRAM;
/// otherwise the full quantized base weights are counted as resident.
pub fn estimate_local_train_vram_gib(
    total_params_b: f64,
    active_params_b: f64,
    effective_bpw: f64,
    lora_rank: u16,
    seq_tokens: usize,
    is_full_weights: bool,
    stream_inactive_experts: bool,
) -> f64 {
    let total = total_params_b.max(0.0);
    let active = active_params_b.clamp(0.0, total.max(0.1));
    let resident_base_b = if stream_inactive_experts && total > active {
        // Active experts + shared attention/backbone + hot expert cache (~3.5x active slice,
        // capped at total parameters) kept resident inside pooled local VRAM.
        (active * 3.5).min(total)
    } else {
        total
    };
    let base_weights_gib = estimate_quantized_weights_gib(resident_base_b, effective_bpw, 1.06);

    // Trainable parameter + optimizer state (8-bit paged AdamW: ~12 bytes/param for adapters,
    // ~16 bytes/param for full bf16 weights).
    let optimizer_gib = if is_full_weights {
        (total * 1_000_000_000.0 * 16.0) / BYTES_PER_GIB
    } else {
        let rank_ratio = (f64::from(lora_rank.max(4)) / 64.0).clamp(0.0625, 2.0);
        // Typical QLoRA/QAD adapter attaches ~1.2% of active parameters at r=64.
        let trainable_b = active * 0.012 * rank_ratio;
        (trainable_b * 1_000_000_000.0 * 12.0) / BYTES_PER_GIB
    };

    // Gradient-checkpointed activations + KV working set scaled by sequence length & active size.
    let seq_k = (seq_tokens as f64) / 1024.0;
    let act_kv_gib = 0.032 * seq_k * (active.sqrt().max(1.0));

    round3((base_weights_gib + optimizer_gib + act_kv_gib).max(0.0))
}

/// Computes a deterministic Quantization-Aware Distillation (QAD) & local-finetune priority
/// weight in `[0.0, 2.0]`.
///
/// Sub-3bpw quantized models (`<= 3.0 bpw`, e.g. `TrellisMX-2.65bpw`) and compact local models
/// (`3B–32B`) gain the most accuracy-per-token from concise, verified (`>= E2`), schema-clean
/// tool trajectories and recovery contrasts while degrading on bloated/unverified rollouts.
#[allow(clippy::too_many_arguments)]
pub fn compute_qad_priority_weight(
    verification_rank: u8,
    composite_reward: f64,
    tool_steps: usize,
    max_tool_steps: usize,
    seq_tokens: usize,
    max_train_tokens: usize,
    has_recovery_contrast: bool,
    effective_bpw: f64,
) -> f64 {
    if verification_rank < 2 || !composite_reward.is_finite() || composite_reward <= 0.0 {
        return 0.0;
    }
    let max_tok = max_train_tokens.max(512) as f64;
    let tok_ratio = (seq_tokens as f64) / max_tok;
    if tok_ratio > 1.25 {
        return 0.0;
    }

    // Base score grounded in RLVR verification & reward.
    let mut weight = 0.65 + (composite_reward.clamp(0.0, 1.0) * 0.55);

    // Conciseness bonus: compact traces pack cleanly without context dilution in local models.
    if tok_ratio <= 0.50 {
        weight += 0.25;
    } else if tok_ratio <= 0.85 {
        weight += 0.12;
    } else if tok_ratio > 1.0 {
        weight -= 0.35;
    }

    // Tool-call schema discipline & zero-floor KLD anchor bonus (amplified for sub-3bpw & sub-2bpw QAD).
    let low_bit_boost = if effective_bpw <= 2.0 {
        1.30
    } else if effective_bpw <= 3.0 {
        1.20
    } else {
        1.0
    };
    if tool_steps > 0 && tool_steps <= max_tool_steps.max(1) {
        weight += 0.18 * low_bit_boost;
    } else if tool_steps > max_tool_steps.max(1) {
        weight -= 0.25;
    }

    // Failure-to-recovery contrast (DPO/GRPO) strongly stabilizes quantized agent recovery.
    if has_recovery_contrast {
        weight += 0.22 * low_bit_boost;
    }

    // Higher verification tiers (E3/E4) earn extra anchor weight.
    if verification_rank >= 3 {
        weight += 0.12;
    }

    round4(weight.clamp(0.0, 2.0))
}

/// Classifies local sequence packing strategy for a candidate training trajectory.
pub fn classify_local_packing_strategy(
    seq_tokens: usize,
    max_train_tokens: usize,
    tool_steps: usize,
    max_tool_steps: usize,
    recursion_depth: usize,
    max_recursion_depth: usize,
) -> &'static str {
    let tok_cap = max_train_tokens.max(512);
    let step_cap = max_tool_steps.max(1);
    let depth_cap = max_recursion_depth.max(1);

    if seq_tokens <= tok_cap && tool_steps <= step_cap && recursion_depth <= depth_cap {
        return "direct";
    }
    if seq_tokens <= (tok_cap * 5) / 4
        && tool_steps <= step_cap + 4
        && recursion_depth <= depth_cap + 1
    {
        return "truncate_context";
    }
    if seq_tokens <= tok_cap * 2 && recursion_depth <= depth_cap + 3 {
        return "distill_summary";
    }
    "reject_oversized"
}

fn round3(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 1_000.0).round() / 1_000.0
}

fn round4(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10_000.0).round() / 10_000.0
}
