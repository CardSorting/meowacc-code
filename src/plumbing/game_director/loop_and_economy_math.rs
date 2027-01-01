// [LAYER: PLUMBING]
//! Deep Graph-Theoretic Gameplay Loop Validator, Nonlinear Machinations Economy & 10-Tier
//! Progression Wall Simulator, and Exact Binomial/Geometric RNG & Soft/Hard Pity Calculator.
//! Pure stateless math, zero I/O.

use crate::plumbing::game_director::genre_factory::{GameGenreProfile, GameGenreSpec};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

fn get_any<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| val.get(*k))
}

fn non_empty_str<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a str> {
    get_any(val, keys)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Validates a single gameplay loop tier as a directed state graph: checks node count,
/// explicit transition edges (`next` / `transitions`), BFS reachability from entry node,
/// dead-end sink states, cycle closure back to entry, feedback signals, and risk-reward tension.
#[allow(clippy::too_many_arguments)]
pub fn validate_loop_graph_tier(
    loops_obj: &Value,
    tier_keys: &[&str],
    tier_label: &str,
    expected_cadence: Option<(u32, u32)>,
    cadence_keys: &[&str],
    findings: &mut Vec<String>,
    critique: &mut Vec<String>,
    loop_score: &mut i32,
) -> Value {
    let Some(tier) = get_any(loops_obj, tier_keys).filter(|v| v.is_object()) else {
        findings.push(format!("Missing '{tier_label}' loop definition in coreLoops"));
        *loop_score -= 18;
        return json!({ "present": false, "stepCount": 0, "closedCycle": false });
    };

    let steps = get_any(tier, &["steps", "stages", "nodes"])
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let n = steps.len();

    // Build directed graph (explicit `next`/`transitions` if present, otherwise sequential cycle)
    let mut id_to_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut labels: Vec<String> = Vec::with_capacity(n);
    for (i, st) in steps.iter().enumerate() {
        let lbl = non_empty_str(st, &["id", "stage", "name"])
            .unwrap_or("")
            .to_ascii_lowercase();
        let key = if lbl.is_empty() { format!("step_{i}") } else { lbl };
        id_to_idx.insert(key.clone(), i);
        labels.push(key);
    }

    let mut has_explicit_edges = false;
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, st) in steps.iter().enumerate() {
        if let Some(next_arr) = get_any(st, &["next", "transitions", "edges"]).and_then(Value::as_array) {
            has_explicit_edges = true;
            for tgt in next_arr.iter().filter_map(Value::as_str) {
                if let Some(&j) = id_to_idx.get(&tgt.trim().to_ascii_lowercase()) {
                    adj[i].push(j);
                }
            }
        } else if let Some(next_str) = non_empty_str(st, &["next", "to"]) {
            has_explicit_edges = true;
            if let Some(&j) = id_to_idx.get(&next_str.to_ascii_lowercase()) {
                adj[i].push(j);
            }
        }
    }

    let mut unreachable_nodes: Vec<String> = Vec::new();
    let mut dead_end_nodes: Vec<String> = Vec::new();
    let mut graph_closes_cycle = get_any(tier, &["closesLoop", "closes_loop"])
        .and_then(Value::as_bool)
        .unwrap_or(n >= 3);

    if n > 0 && has_explicit_edges {
        // BFS from node 0 for reachability
        let mut visited = vec![false; n];
        let mut q = VecDeque::new();
        visited[0] = true;
        q.push_back(0usize);
        let mut returns_to_start = false;
        while let Some(u) = q.pop_front() {
            if adj[u].is_empty() {
                dead_end_nodes.push(labels[u].clone());
            }
            for &v in &adj[u] {
                if v == 0 {
                    returns_to_start = true;
                }
                if !visited[v] {
                    visited[v] = true;
                    q.push_back(v);
                }
            }
        }
        for (i, &v) in visited.iter().enumerate() {
            if !v {
                unreachable_nodes.push(labels[i].clone());
            }
        }
        graph_closes_cycle = graph_closes_cycle && returns_to_start && dead_end_nodes.is_empty();
    }

    if n < 3 {
        findings.push(format!("{tier_label} loop has only {n} step(s); need >= 3 concrete stages (Action -> Feedback -> Outcome/Pivot)"));
        *loop_score -= 14;
    }
    if !dead_end_nodes.is_empty() {
        findings.push(format!(
            "{tier_label} loop graph contains dead-end sink state(s) with no outgoing transition: {}",
            dead_end_nodes.join(", ")
        ));
        *loop_score -= 14;
    }
    if !unreachable_nodes.is_empty() {
        findings.push(format!(
            "{tier_label} loop graph contains unreachable orphan stage(s): {}",
            unreachable_nodes.join(", ")
        ));
        *loop_score -= 10;
    }
    if !graph_closes_cycle {
        findings.push(format!("{tier_label} loop does not close back to the entry state (dead-end loop risk)"));
        *loop_score -= 12;
    }

    let has_feedback = non_empty_str(tier, &["feedbackSignal", "feedback_signal", "feedback"]).is_some()
        || steps.iter().any(|s| non_empty_str(s, &["feedback", "signal"]).is_some());
    let has_tension = non_empty_str(tier, &["riskRewardTension", "risk_reward_tension", "tension"]).is_some()
        || steps.iter().any(|s| non_empty_str(s, &["risk", "tension"]).is_some());
    if !has_feedback {
        critique.push(format!("[P1 POLISH · {tier_label} Loop] Specify sensory/systemic feedbackSignal so players read outcomes immediately"));
        *loop_score -= 6;
    }
    if !has_tension {
        critique.push(format!("[P1 POLISH · {tier_label} Loop] Specify riskRewardTension so player actions carry stakes"));
        *loop_score -= 6;
    }

    // Cadence calibration vs genre expectations
    let mut cadence_fit = true;
    if let (Some((lo, hi)), Some(cad_val)) = (expected_cadence, get_any(tier, cadence_keys)) {
        let declared_max = cad_val
            .as_array()
            .and_then(|a| a.last())
            .and_then(Value::as_u64)
            .or_else(|| cad_val.as_u64());
        if let Some(dmax) = declared_max {
            if dmax > (hi as u64 * 3) || (lo > 2 && dmax < (lo as u64 / 3).max(1)) {
                cadence_fit = false;
                critique.push(format!(
                    "[P1 POLISH · Loop Cadence] {tier_label} cadence ({dmax}) diverges sharply from genre target [{lo}..{hi}]; tune beat length to preserve flow"
                ));
                *loop_score -= 6;
            }
        }
    }

    let feeds_next_tier = non_empty_str(tier, &["feedsTier", "feeds_tier", "outputsTo", "outputs_to", "feedsMeso", "feedsMacro"]).is_some();

    json!({
        "present": true,
        "stepCount": n,
        "explicitGraphVerified": has_explicit_edges,
        "closedCycle": graph_closes_cycle,
        "unreachableStages": unreachable_nodes,
        "deadEndStages": dead_end_nodes,
        "hasFeedbackSignal": has_feedback,
        "hasRiskRewardTension": has_tension,
        "cadenceFit": cadence_fit,
        "declaresCrossTierCoupling": feeds_next_tier,
    })
}

/// Evaluates cross-tier coupling across Micro -> Meso -> Macro loops so tiers reinforce each other.
pub fn audit_cross_tier_coupling(
    loops_obj: &Value,
    profile: &GameGenreSpec,
    findings: &mut Vec<String>,
    critique: &mut Vec<String>,
    loop_score: &mut i32,
) -> Value {
    let micro = validate_loop_graph_tier(
        loops_obj,
        &["micro", "microLoop", "micro_loop"],
        "Micro (30s)",
        Some(profile.micro_loop_sec()),
        &["cadenceSeconds", "cadence_seconds"],
        findings,
        critique,
        loop_score,
    );
    let meso = validate_loop_graph_tier(
        loops_obj,
        &["meso", "mesoLoop", "meso_loop"],
        "Meso (Session)",
        Some(profile.meso_loop_min()),
        &["cadenceMinutes", "cadence_minutes"],
        findings,
        critique,
        loop_score,
    );
    let macro_rep = validate_loop_graph_tier(
        loops_obj,
        &["macro", "macroLoop", "macro_loop"],
        "Macro (Meta/Retention)",
        Some(profile.macro_loop_hr()),
        &["cadenceHours", "cadence_hours"],
        findings,
        critique,
        loop_score,
    );

    let explicit_bridge = get_any(loops_obj, &["tierCoupling", "tier_coupling", "bridges"]).is_some()
        || micro["declaresCrossTierCoupling"].as_bool().unwrap_or(false)
        || meso["declaresCrossTierCoupling"].as_bool().unwrap_or(false);
    if !explicit_bridge {
        critique.push("[P2 ELEVATION · Nested Loop Coupling] Declare coreLoops.tierCoupling (how Micro resources feed Meso pivots and Meso milestones unlock Macro mastery)".to_string());
    }

    json!({
        "micro": micro,
        "meso": meso,
        "macro": macro_rep,
        "crossTierCouplingDeclared": explicit_bridge,
    })
}

/// Nonlinear Machinations discrete-time currency simulator with percentage sink elasticity,
/// faucet/cost exponential growth, cross-currency converter integrity, and 10-tier Progression
/// Pacing Wall cliff detection.
pub fn simulate_machinations_economy(gdd: &Value, steps: usize) -> Value {
    let n_steps = steps.clamp(5, 120);
    let econ = get_any(gdd, &["economy", "economySystem", "economy_system"]).cloned().unwrap_or_else(|| json!({}));
    let currencies = get_any(&econ, &["currencies", "resources"])
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let converters = get_any(&econ, &["converters", "recipes", "exchanges"])
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut known_currencies: BTreeSet<String> = BTreeSet::new();
    let mut currency_reports: Vec<Value> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut blocking: Vec<String> = Vec::new();

    for cur in &currencies {
        let name = non_empty_str(cur, &["id", "name"]).unwrap_or("currency");
        known_currencies.insert(name.to_ascii_lowercase());

        let start = get_any(cur, &["startingBalance", "starting_balance"]).and_then(Value::as_f64).unwrap_or(0.0);
        let faucet = get_any(cur, &["faucetPerCycle", "faucet_per_cycle", "inflow"]).and_then(Value::as_f64).unwrap_or(0.0);
        let sink = get_any(cur, &["sinkPerCycle", "sink_per_cycle", "outflow"]).and_then(Value::as_f64).unwrap_or(0.0);
        let sink_pct = get_any(cur, &["sinkPctOfBalance", "sink_pct_of_balance", "taxRate", "tax_rate"])
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .clamp(0.0, 0.95);
        let cost_growth = get_any(cur, &["costGrowthRate", "cost_growth_rate"]).and_then(Value::as_f64).unwrap_or(1.18).clamp(1.0, 4.0);
        let faucet_growth = get_any(cur, &["faucetGrowthRate", "faucet_growth_rate"]).and_then(Value::as_f64).unwrap_or(1.08).clamp(1.0, 3.0);
        let cap = get_any(cur, &["softCap", "soft_cap", "maxBalance", "max_balance"]).and_then(Value::as_f64);
        let first_unlock_cost = get_any(cur, &["firstUnlockCost", "first_unlock_cost"]).and_then(Value::as_f64).unwrap_or(faucet * 3.0);
        let repeatable_sink = get_any(cur, &["hasRepeatableSink", "has_repeatable_sink"])
            .and_then(Value::as_bool)
            .unwrap_or(sink > 0.0 || sink_pct > 0.0);

        let mut balance = start;
        let mut first_unlock_step: Option<usize> = None;
        let mut softlock_step: Option<usize> = None;
        let mut trajectory: Vec<f64> = Vec::with_capacity(n_steps);
        let mut total_in = 0.0;
        let mut total_out = 0.0;

        for step in 1..=n_steps {
            let pct_drain = balance * sink_pct;
            let step_sink = sink + pct_drain;
            total_in += faucet;
            total_out += step_sink;
            balance = balance + faucet - step_sink;
            if let Some(c) = cap {
                if balance > c {
                    balance = c;
                }
            }
            if balance < 0.0 {
                if softlock_step.is_none() {
                    softlock_step = Some(step);
                }
                balance = 0.0;
            }
            if first_unlock_step.is_none() && first_unlock_cost > 0.0 && balance >= first_unlock_cost {
                first_unlock_step = Some(step);
            }
            trajectory.push((balance * 100.0).round() / 100.0);
        }

        let effective_ratio = if total_in > 0.0 {
            ((total_out / total_in) * 1000.0).round() / 1000.0
        } else {
            0.0
        };
        let end_bal = trajectory.last().copied().unwrap_or(start);

        // 10-Tier Progression Pacing Wall analysis (detects > 3.5x churn cliff between adjacent tiers)
        let mut tier_cycles: Vec<f64> = Vec::new();
        let mut pacing_cliff_tier: Option<usize> = None;
        if first_unlock_cost > 0.0 && faucet > 0.0 {
            let mut prev_c = 0.0;
            for tier in 1..=10usize {
                let t_cost = first_unlock_cost * cost_growth.powi((tier - 1) as i32);
                let t_faucet = faucet * faucet_growth.powi((tier - 1) as i32);
                let cyc = ((t_cost / t_faucet) * 100.0).round() / 100.0;
                if tier > 1 && prev_c > 0.0 && (cyc / prev_c) > 3.5 && pacing_cliff_tier.is_none() {
                    pacing_cliff_tier = Some(tier);
                }
                prev_c = cyc;
                tier_cycles.push(cyc);
            }
        }

        let hyperinflation = faucet > 0.0 && (!repeatable_sink || effective_ratio < 0.35) && cap.is_none();
        let starvation = faucet > 0.0 && effective_ratio > 1.25;
        if hyperinflation {
            blocking.push(format!(
                "Economy hyperinflation on '{name}': faucet={faucet}/cycle, effectiveSinkRatio={effective_ratio:.2} (repeatableSink={repeatable_sink}) with no soft cap"
            ));
        }
        if let Some(ct) = pacing_cliff_tier {
            blocking.push(format!(
                "Progression Pacing Cliff on '{name}' at Tier {ct}: costGrowthRate={cost_growth:.2} outpaces faucetGrowthRate={faucet_growth:.2} by >3.5x"
            ));
        }
        if starvation || softlock_step.is_some() {
            warnings.push(format!(
                "[P1 POLISH · Economy] '{name}' shows deflationary starvation (ratio={effective_ratio:.2}, softlockStep={softlock_step:?}); add baseline recovery faucet"
            ));
        }
        if first_unlock_cost > 0.0 && first_unlock_step.is_none() {
            warnings.push(format!(
                "[P1 POLISH · Progression] '{name}' never reaches firstUnlockCost={first_unlock_cost} within {n_steps} cycles"
            ));
        }

        currency_reports.push(json!({
            "currency": name,
            "startingBalance": start,
            "faucetPerCycle": faucet,
            "sinkPerCycle": sink,
            "sinkPctOfBalance": sink_pct,
            "sinkToFaucetRatio": effective_ratio,
            "hasRepeatableSink": repeatable_sink,
            "softCap": cap,
            "endingBalance": end_bal,
            "firstUnlockStep": first_unlock_step,
            "softlockStep": softlock_step,
            "pacingCliffTier": pacing_cliff_tier,
            "tenTierCyclesCurve": tier_cycles,
            "hyperinflationRisk": hyperinflation,
            "starvationRisk": starvation,
            "sampleTrajectory": trajectory.iter().step_by((n_steps / 10).max(1)).copied().collect::<Vec<_>>(),
        }));
    }

    // Validate cross-currency Machinations converters
    let mut dangling_converters: Vec<String> = Vec::new();
    for conv in &converters {
        let from = non_empty_str(conv, &["from", "input"]).unwrap_or("");
        let to = non_empty_str(conv, &["to", "output"]).unwrap_or("");
        if !from.is_empty() && !known_currencies.contains(&from.to_ascii_lowercase()) {
            dangling_converters.push(format!("converter input '{from}' not declared in economy.currencies"));
        }
        if !to.is_empty() && !known_currencies.contains(&to.to_ascii_lowercase()) {
            dangling_converters.push(format!("converter output '{to}' not declared in economy.currencies"));
        }
    }
    for d in &dangling_converters {
        blocking.push(format!("Machinations graph error: {d}"));
    }

    json!({
        "action": "simulate_economy",
        "stepsSimulated": n_steps,
        "currencyCount": currency_reports.len(),
        "converterCount": converters.len(),
        "danglingConverters": dangling_converters,
        "passed": blocking.is_empty(),
        "currencies": currency_reports,
        "findings": blocking,
        "directorCritique": warnings,
    })
}

/// Exact discrete survival math for RNG drop rates, soft pity ramps, and hard pity ceilings.
/// Proves whether an RNG reward system respects players or allows punishing worst-case droughts.
pub fn compute_rng_pity_math(
    base_rate: f64,
    pulls: usize,
    soft_pity_start: Option<usize>,
    hard_pity: Option<usize>,
) -> Value {
    let p = base_rate.clamp(0.0001, 1.0);
    let n = pulls.clamp(1, 2000);
    let prob_at_least_one_no_pity = 1.0 - (1.0 - p).powi(n as i32);
    let expected_no_pity = 1.0 / p;
    let p99_drought_no_pity = if p >= 0.9999 {
        1usize
    } else {
        ((0.01_f64).ln() / (1.0 - p).ln()).ceil().max(1.0) as usize
    };

    // Exact expected pulls with soft + hard pity via discrete survival summation E[X] = sum_{k=0}^{H-1} S(k)
    let (expected_with_pity, consolidated_rate, verdict, recommendation) = if let Some(hp) = hard_pity.filter(|&h| h >= 1) {
        let sp = soft_pity_start.unwrap_or(hp).min(hp);
        let mut survival = 1.0_f64;
        let mut exp_pulls = 0.0_f64;
        for attempt in 1..=hp {
            exp_pulls += survival;
            let cur_p = if attempt == hp {
                1.0
            } else if attempt >= sp && hp > sp {
                let ramp = (attempt - sp + 1) as f64 / ((hp - sp + 1) as f64);
                (p + (1.0 - p) * ramp).min(1.0)
            } else {
                p
            };
            survival *= 1.0 - cur_p;
        }
        let cons = 1.0 / exp_pulls.max(1.0);
        let v = if hp <= (expected_no_pity * 2.2).ceil() as usize {
            "TRANSPARENT_FAIR"
        } else {
            "HIGH_CEILING_TIGHTEN_PITY"
        };
        let rec = format!("Hard pity at {hp} caps worst-case drought from {p99_drought_no_pity} pulls down to {hp} (consolidated rate {:.2}%).", cons * 100.0);
        (Some((exp_pulls * 100.0).round() / 100.0), Some((cons * 10000.0).round() / 10000.0), v, rec)
    } else {
        let v = if p < 0.05 {
            "PREDATORY_UNBOUNDED_RNG"
        } else {
            "DROUGHT_RISK_ADD_PITY"
        };
        let rec = format!("No hard pity configured: 1% of players will endure >= {p99_drought_no_pity} failed pulls! Add soft/hard pity around {:.0} pulls.", expected_no_pity * 1.5);
        (None, None, v, rec)
    };

    json!({
        "action": "simulate_rng_pity",
        "baseRate": p,
        "pullsEvaluated": n,
        "softPityStart": soft_pity_start,
        "hardPity": hard_pity,
        "noPityStats": {
            "probAtLeastOneInPulls": (prob_at_least_one_no_pity * 10000.0).round() / 10000.0,
            "expectedPulls": (expected_no_pity * 100.0).round() / 100.0,
            "p99WorstCaseDroughtPulls": p99_drought_no_pity,
        },
        "withPityStats": {
            "expectedPulls": expected_with_pity,
            "consolidatedRate": consolidated_rate,
        },
        "fairnessVerdict": verdict,
        "passed": verdict == "TRANSPARENT_FAIR",
        "recommendation": recommendation,
    })
}
