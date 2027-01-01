// [LAYER: PLUMBING]
//! Pure stateless DAG validation, wave stratification, critical-path depth calculation,
//! workload qualification, Netflix Gradient2 + AIMD congestion-aware concurrency math,
//! exponential backoff jitter, and SHA-256 content-digest helpers.

use crate::plumbing::streaming_crypto::{encode_hex_32, sha256_bytes};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Deterministic SHA-256 hex digest of raw bytes for output provenance attribution
/// (single exact allocation via stack `[u8; 64]` hex encoding).
pub fn compute_artifact_sha256_hex(bytes: &[u8]) -> String {
    let hex_buf = encode_hex_32(&sha256_bytes(bytes));
    String::from_utf8(hex_buf.to_vec()).expect("valid ascii hex")
}

/// Computes a tamper-evident SHA-256 chain hash over a work coordination audit event
/// (streamed directly into SHA-256 with stack hex encoding).
pub fn compute_work_audit_chain_hash(
    prev_hash: &str,
    seq: u64,
    at_ms: u64,
    item_id: &str,
    action: &str,
    detail: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prev_hash.as_bytes());
    hasher.update(b"|");
    hasher.update(seq.to_le_bytes());
    hasher.update(b"|");
    hasher.update(at_ms.to_le_bytes());
    hasher.update(b"|");
    hasher.update(item_id.as_bytes());
    hasher.update(b"|");
    hasher.update(action.as_bytes());
    hasher.update(b"|");
    hasher.update(detail.as_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    let hex_buf = encode_hex_32(&digest);
    String::from_utf8(hex_buf.to_vec()).expect("valid ascii hex")
}

/// Validates that a directed dependency graph `(item_id -> depends_on_ids)` is acyclic and
/// references only declared items. Returns `Ok(waves)` where each wave is a sorted list of
/// mutually independent item IDs, or `Err(reason)` if a cycle or unknown dependency exists.
pub fn stratify_work_dag(
    deps_by_item: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<Vec<String>>, String> {
    if deps_by_item.is_empty() {
        return Ok(Vec::new());
    }
    let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (item_id, deps) in deps_by_item {
        let mut unique_deps = BTreeSet::new();
        for dep in deps {
            if dep == item_id {
                return Err(format!(
                    "WORK_DAG_SELF_DEPENDENCY: Item '{item_id}' cannot depend on itself."
                ));
            }
            if !deps_by_item.contains_key(dep) {
                return Err(format!(
                    "WORK_DAG_UNKNOWN_DEPENDENCY: Item '{item_id}' depends on unknown item '{dep}'."
                ));
            }
            if unique_deps.insert(dep.clone()) {
                dependents
                    .entry(dep.clone())
                    .or_default()
                    .push(item_id.clone());
            }
        }
        in_degree.insert(item_id.clone(), unique_deps.len());
    }

    let mut ready: Vec<String> = in_degree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(k, _)| k.clone())
        .collect();
    ready.sort();

    let mut waves: Vec<Vec<String>> = Vec::new();
    let mut visited = 0usize;
    while !ready.is_empty() {
        let current_wave = std::mem::take(&mut ready);
        visited += current_wave.len();
        let mut next_ready: Vec<String> = Vec::new();
        for uid in &current_wave {
            if let Some(children) = dependents.get(uid) {
                for child in children {
                    if let Some(deg) = in_degree.get_mut(child) {
                        *deg = deg.saturating_sub(1);
                        if *deg == 0 {
                            next_ready.push(child.clone());
                        }
                    }
                }
            }
        }
        next_ready.sort();
        next_ready.dedup();
        waves.push(current_wave);
        ready = next_ready;
    }

    if visited != deps_by_item.len() {
        let cyclic: Vec<String> = in_degree
            .into_iter()
            .filter_map(|(k, deg)| (deg > 0).then_some(k))
            .collect();
        return Err(format!(
            "WORK_DAG_CYCLE_DETECTED: Cyclic dependencies among items: {}",
            cyclic.join(", ")
        ));
    }
    Ok(waves)
}

/// Computes longest downstream chain depth (`critical_depth`) for each item in a stratified DAG
/// so schedulers dispatch critical-path items first (LPT/CP makespan minimization).
pub fn compute_critical_depths(
    waves: &[Vec<String>],
    deps_by_item: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, u32> {
    let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (item_id, deps) in deps_by_item {
        for dep in deps {
            dependents
                .entry(dep.as_str())
                .or_default()
                .push(item_id.as_str());
        }
    }
    let mut depth: BTreeMap<String, u32> = BTreeMap::new();
    for wave in waves.iter().rev() {
        for uid in wave {
            let max_child = dependents
                .get(uid.as_str())
                .map(|children| {
                    children
                        .iter()
                        .filter_map(|c| depth.get(*c).copied())
                        .max()
                        .map(|d| d.saturating_add(1))
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            depth.insert(uid.clone(), max_child);
        }
    }
    depth
}

/// Computes deterministic exponential retry backoff with bounded jitter to avoid thundering herds.
pub fn compute_retry_backoff_ms(
    retry_count: u32,
    base_delay_ms: u64,
    max_delay_ms: u64,
    throttled: bool,
    jitter_seed: u64,
) -> u64 {
    let base = if throttled {
        base_delay_ms.saturating_mul(2).max(50)
    } else {
        base_delay_ms.max(10)
    };
    let shift = retry_count.saturating_sub(1).min(10);
    let exp = base.saturating_mul(1u64 << shift).min(max_delay_ms.max(base));
    let max_jitter = (exp / 4).max(1);
    let jitter = jitter_seed % max_jitter;
    exp.saturating_add(jitter).min(max_delay_ms.max(base))
}

/// Pure input telemetry for a Netflix Gradient2 + AIMD concurrency adjustment step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AimdSignals {
    pub current_limit: usize,
    pub min_limit: usize,
    pub max_limit: usize,
    pub observed_throttle_events: u32,
    pub observed_failure_rate_pct: u8,
    pub queue_wait_p95_ms: u64,
    pub baseline_run_latency_ms: u64,
    pub current_run_p95_ms: u64,
    pub integration_backlog: usize,
    pub verification_backlog: usize,
    pub equilibrium_saturated: bool,
    pub equilibrium_protected: bool,
    pub clean_completions_since_adjust: u32,
    pub ms_since_last_increase: u64,
    pub min_increase_dwell_ms: u64,
}

/// Deterministic Gradient2 + AIMD decision returned by `compute_aimd_concurrency_step`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AimdDecision {
    pub next_limit: usize,
    pub reason: &'static str,
}

/// Computes the next bounded concurrency limit using evidence-driven Gradient2 + AIMD:
/// 1. Hard protective decreases take immediate effect (never delayed by dwell):
///    - Equilibrium `Saturated` -> floor (`min_limit`)
///    - Service throttling (429) or elevated failure rate (>= 25%) -> multiplicative halving
///    - Downstream integration/verification backlog >= `2 * current_limit` -> step down (-1)
///    - Netflix Gradient2 latency inflation (`current_p95 > 1.8x baseline` with baseline >= 10ms)
///      -> proactive congestion step down (-1) BEFORE 429 storms hit!
///    - Equilibrium `Protected` -> step down (-1)
/// 2. Additive increase (+1) requires clean wave completions, 0% failures, bounded backlogs,
///    healthy latency gradient, queue wait pressure, AND cooldown dwell satisfaction.
pub fn compute_aimd_concurrency_step(sig: AimdSignals) -> AimdDecision {
    let min_l = sig.min_limit.max(1);
    let max_l = sig.max_limit.max(min_l);
    let cur = sig.current_limit.clamp(min_l, max_l);

    if sig.equilibrium_saturated {
        return AimdDecision {
            next_limit: min_l,
            reason: "equilibrium_saturated_floor",
        };
    }
    if sig.observed_throttle_events > 0 {
        return AimdDecision {
            next_limit: (cur / 2).max(min_l),
            reason: "service_throttling_backoff",
        };
    }
    if sig.observed_failure_rate_pct >= 25 {
        return AimdDecision {
            next_limit: (cur / 2).max(min_l),
            reason: "elevated_failure_rate_backoff",
        };
    }
    let backlog_cap = cur.saturating_mul(2).max(2);
    if sig.integration_backlog >= backlog_cap || sig.verification_backlog >= backlog_cap {
        return AimdDecision {
            next_limit: cur.saturating_sub(1).max(min_l),
            reason: "downstream_pipeline_backpressure",
        };
    }
    if sig.equilibrium_protected {
        return AimdDecision {
            next_limit: cur.saturating_sub(1).max(min_l),
            reason: "equilibrium_protected_step_down",
        };
    }
    // Netflix Gradient2 proactive congestion detection: baseline / current_p95 < 0.55 (~1.82x inflation).
    if sig.baseline_run_latency_ms >= 10
        && sig.current_run_p95_ms >= sig.baseline_run_latency_ms.saturating_mul(18) / 10
        && cur > min_l
    {
        return AimdDecision {
            next_limit: cur.saturating_sub(1).max(min_l),
            reason: "gradient2_latency_inflation_backoff",
        };
    }
    if sig.clean_completions_since_adjust >= cur.max(2) as u32
        && sig.observed_failure_rate_pct == 0
        && sig.queue_wait_p95_ms >= 5
        && sig.ms_since_last_increase >= sig.min_increase_dwell_ms
        && cur < max_l
    {
        return AimdDecision {
            next_limit: cur.saturating_add(1).min(max_l),
            reason: "clean_wave_additive_increase",
        };
    }
    AimdDecision {
        next_limit: cur,
        reason: "steady_state",
    }
}

/// Computes `(max_wave_width, sequential_edges, contention_score_pct)` over a stratified DAG and
/// per-item resource target keys (`shared_resources`) so callers can qualify parallelism before dispatch.
pub fn compute_workload_parallelism_metrics(
    waves: &[Vec<String>],
    deps_by_item: &BTreeMap<String, Vec<String>>,
    resources_by_item: &BTreeMap<String, Vec<String>>,
) -> (usize, usize, u8) {
    let max_wave_width = waves.iter().map(Vec::len).max().unwrap_or(0);
    let sequential_edges: usize = deps_by_item.values().map(Vec::len).sum();
    let mut resource_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut total_claims = 0usize;
    for res_list in resources_by_item.values() {
        for r in res_list {
            let trimmed = r.trim();
            if !trimmed.is_empty() {
                *resource_counts.entry(trimmed).or_insert(0) += 1;
                total_claims += 1;
            }
        }
    }
    let contended_claims: usize = resource_counts
        .values()
        .filter(|&&c| c > 1)
        .map(|&c| c - 1)
        .sum();
    let contention_score_pct = if total_claims == 0 {
        0
    } else {
        ((contended_claims.saturating_mul(100)) / total_claims).min(100) as u8
    };
    (max_wave_width, sequential_edges, contention_score_pct)
}

/// Computes a bounded percentile (`pct` in `0.0..=1.0`) over a sample buffer without mutating order.
pub fn rolling_percentile_ms(samples: &VecDeque<u64>, pct: f64) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    let mut sorted: Vec<u64> = samples.iter().copied().collect();
    sorted.sort_unstable();
    let clamped = pct.clamp(0.0, 1.0);
    let idx = (((sorted.len() - 1) as f64) * clamped).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

/// Convenience wrapper for rolling p95 latency.
pub fn rolling_p95_ms(samples: &VecDeque<u64>) -> u64 {
    rolling_percentile_ms(samples, 0.95)
}
