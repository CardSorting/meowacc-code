// [LAYER: PLUMBING]
//! Pure stateless action-trace RLE folding & compression ratio primitives for ultra-compact
//! & sub-3bpw local models (`0.5B–3B` NanoEdge, `1.58 bpw` BitNet, `2.0–2.65 bpw` TrellisMX;
//! 0% I/O, zero cross-zone imports).

/// Folds consecutive identical action steps (`step[xN]`) while strictly preserving every
/// failure-to-recovery pivot (`:err` -> `:ok`), every denied/error marker, and boundary steps.
/// Returns `(compressed_steps, duplicate_steps_folded, recovery_pivots_preserved)`.
pub fn fold_action_trace_preserving_pivots(
    steps: &[String],
    max_steps: usize,
) -> (Vec<String>, usize, usize) {
    if steps.is_empty() {
        return (Vec::new(), 0, 0);
    }
    let cap = max_steps.max(2);
    let (rle, mut folded, pivots) = rle_fold_steps(steps);
    if rle.len() <= cap {
        return (rle.into_iter().map(|(s, _)| s).collect(), folded, pivots);
    }
    let selected = select_salient_indices(&rle, cap);
    let (out, extra_folded) = materialize_selected(rle, &selected, cap);
    folded += extra_folded;
    (out, folded, pivots)
}

/// Computes deterministic compression ratio `original / compressed` (rounded to 4 decimals).
pub fn compute_compression_ratio(original_bytes: usize, compressed_bytes: usize) -> f64 {
    if original_bytes == 0 || compressed_bytes == 0 {
        return 1.0;
    }
    let ratio = (original_bytes as f64) / (compressed_bytes as f64);
    ((ratio.max(1.0)) * 10_000.0).round() / 10_000.0
}

fn rle_fold_steps(steps: &[String]) -> (Vec<(String, bool)>, usize, usize) {
    let mut rle = Vec::with_capacity(steps.len());
    let mut folded = 0usize;
    let mut pivots = 0usize;
    let mut i = 0usize;
    while i < steps.len() {
        let cur = &steps[i];
        let is_err = is_error_or_denied_step(cur);
        let is_pivot = i > 0 && is_error_or_denied_step(&steps[i - 1]) && !is_err;
        pivots += usize::from(is_pivot);
        let run = steps[i..].iter().take_while(|s| *s == cur).count().max(1);
        let critical = is_err || is_pivot || i == 0 || (i + run) == steps.len();
        let label = if run > 1 {
            folded += run - 1;
            format!("{cur}[x{run}]")
        } else {
            cur.clone()
        };
        rle.push((label, critical));
        i += run;
    }
    (rle, folded, pivots)
}

fn select_salient_indices(rle: &[(String, bool)], cap: usize) -> Vec<bool> {
    let mut selected = vec![false; rle.len()];
    let mut used = 0usize;
    for (idx, (_, critical)) in rle.iter().enumerate() {
        if *critical && used < cap {
            selected[idx] = true;
            used += 1;
        }
    }
    let mut left = 0usize;
    let mut right = rle.len().saturating_sub(1);
    while used < cap && left <= right {
        if !selected[left] {
            selected[left] = true;
            used += 1;
        }
        if used < cap && !selected[right] {
            selected[right] = true;
            used += 1;
        }
        left += 1;
        if right == 0 {
            break;
        }
        right -= 1;
    }
    selected
}

fn materialize_selected(
    rle: Vec<(String, bool)>,
    selected: &[bool],
    cap: usize,
) -> (Vec<String>, usize) {
    let mut out = Vec::with_capacity(cap);
    let mut folded = 0usize;
    let mut omitted = 0usize;
    for (idx, (step, _)) in rle.into_iter().enumerate() {
        if !selected[idx] {
            omitted += 1;
            continue;
        }
        if omitted > 0 {
            folded += omitted;
            if out.len() < cap {
                out.push(format!("...[{omitted}_steps_folded]..."));
            }
            omitted = 0;
        }
        if out.len() < cap {
            out.push(step);
        } else {
            folded += 1;
        }
    }
    (out, folded + omitted)
}

fn is_error_or_denied_step(step: &str) -> bool {
    step.contains(":err") || step.contains(":denied")
}
