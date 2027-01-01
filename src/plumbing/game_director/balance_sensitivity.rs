// [LAYER: PLUMBING]
//! Quantitative Game Balance & Sensitivity Math Engine:
//! - `run_cohort_economy_stress_test`: Simulates Casual (0.70x), Median (1.0x), and Hardcore (1.45x)
//!   player cohorts simultaneously across 30 cycles to catch economies that starve casuals OR
//!   hyperinflate for min-maxers.
//! - `analyze_combat_ttk_matrix`: Computes Effective HP (LoL/Dota armor formula 100/(100+armor)),
//!   Player-vs-Enemy TTK, Player Mistake Budget (hits-to-die), and Boss Sponge Risk.
//!
//! Pure stateless math, zero I/O.

use crate::plumbing::game_director::genre_factory::{GameGenreProfile, GameGenreSpec};
use serde_json::{json, Value};

fn get_any<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| val.get(*k))
}

fn non_empty_str<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a str> {
    get_any(val, keys)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn sim_cohort(
    start: f64,
    faucet: f64,
    sink: f64,
    sink_pct: f64,
    cap: Option<f64>,
    first_unlock: f64,
    steps: usize,
) -> Value {
    let mut bal = start;
    let mut total_in = 0.0;
    let mut total_out = 0.0;
    let mut softlock_step: Option<usize> = None;
    let mut first_unlock_step: Option<usize> = None;
    for s in 1..=steps {
        let step_sink = sink + bal * sink_pct;
        total_in += faucet;
        total_out += step_sink;
        bal = bal + faucet - step_sink;
        if let Some(c) = cap {
            if bal > c {
                bal = c;
            }
        }
        if bal < 0.0 {
            if softlock_step.is_none() {
                softlock_step = Some(s);
            }
            bal = 0.0;
        }
        if first_unlock_step.is_none() && first_unlock > 0.0 && bal >= first_unlock {
            first_unlock_step = Some(s);
        }
    }
    let ratio = if total_in > 0.0 { ((total_out / total_in) * 1000.0).round() / 1000.0 } else { 0.0 };
    let status = if softlock_step.is_some() || (first_unlock > 0.0 && first_unlock_step.is_none()) {
        "STARVED"
    } else if faucet > 0.0 && ratio < 0.35 && cap.is_none() {
        "HYPERINFLATED"
    } else {
        "BALANCED"
    };
    json!({
        "endingBalance": (bal * 100.0).round() / 100.0,
        "effectiveSinkRatio": ratio,
        "firstUnlockStep": first_unlock_step,
        "softlockStep": softlock_step,
        "status": status,
    })
}

/// Runs a 3-Cohort (Casual 0.70x / Median 1.0x / Hardcore 1.45x) Machinations sensitivity stress test
/// across every currency in `economy.currencies`.
pub fn run_cohort_economy_stress_test(gdd: &Value, steps: usize) -> Value {
    let n_steps = steps.clamp(10, 120);
    let currencies = get_any(gdd, &["economy", "economySystem", "economy_system"])
        .and_then(|e| get_any(e, &["currencies", "resources"]))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut reports = Vec::new();
    let mut findings = Vec::new();
    let mut critique = Vec::new();

    for cur in &currencies {
        let name = non_empty_str(cur, &["id", "name"]).unwrap_or("currency");
        let start = get_any(cur, &["startingBalance", "starting_balance"]).and_then(Value::as_f64).unwrap_or(0.0);
        let faucet = get_any(cur, &["faucetPerCycle", "faucet_per_cycle", "inflow"]).and_then(Value::as_f64).unwrap_or(0.0);
        let sink = get_any(cur, &["sinkPerCycle", "sink_per_cycle", "outflow"]).and_then(Value::as_f64).unwrap_or(0.0);
        let sink_pct = get_any(cur, &["sinkPctOfBalance", "sink_pct_of_balance", "taxRate"]).and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 0.95);
        let cap = get_any(cur, &["softCap", "soft_cap", "maxBalance"]).and_then(Value::as_f64);
        let first_unlock = get_any(cur, &["firstUnlockCost", "first_unlock_cost"]).and_then(Value::as_f64).unwrap_or(faucet * 3.0);

        let casual = sim_cohort(start, faucet * 0.70, sink, sink_pct, cap, first_unlock, n_steps);
        let median = sim_cohort(start, faucet, sink, sink_pct, cap, first_unlock, n_steps);
        let hardcore = sim_cohort(start, faucet * 1.45, sink * 0.90, sink_pct, cap, first_unlock, n_steps);

        if casual["status"] == "STARVED" {
            critique.push(format!(
                "[P1 POLISH · Casual Cohort] '{name}' starves casual players (0.70x inflow -> softlockStep={:?}); add catch-up faucet or lower baseline drain",
                casual["softlockStep"]
            ));
        }
        if hardcore["status"] == "HYPERINFLATED" {
            critique.push(format!(
                "[P1 POLISH · Hardcore Min-Maxer] '{name}' hyperinflates for 1.45x players (ratio={}); add scalable percentage sink or cosmetic prestige drain",
                hardcore["effectiveSinkRatio"]
            ));
        }
        if median["status"] != "BALANCED" {
            findings.push(format!("Median cohort failed balance stability on '{name}' ({})", median["status"].as_str().unwrap_or("UNBALANCED")));
        }

        reports.push(json!({
            "currency": name,
            "cohorts": {
                "casual_0_70x": casual,
                "median_1_00x": median,
                "hardcore_1_45x": hardcore,
            }
        }));
    }

    json!({
        "action": "stress_test_economy",
        "stepsSimulated": n_steps,
        "currencyCount": reports.len(),
        "passed": findings.is_empty(),
        "currencies": reports,
        "findings": findings,
        "directorCritique": critique,
    })
}

/// Computes Effective HP (LoL/Dota asymptotic armor formula `hp * (1 + armor/100)`),
/// Player TTK vs. Enemy TTK, Player Mistake Budget (hits-to-die), and Boss Sponge ceilings.
pub fn analyze_combat_ttk_matrix(gdd: &Value, profile: &GameGenreSpec) -> Value {
    let combat = get_any(gdd, &["combat", "combatSystem", "combat_system"]).cloned().unwrap_or_else(|| json!({}));
    let metrics = get_any(&combat, &["ttkModel", "ttk_model", "balanceNumbers", "balance_numbers"]).unwrap_or(&combat);

    let p_hp = get_any(metrics, &["playerHp", "player_hp"]).and_then(Value::as_f64).unwrap_or(100.0).max(1.0);
    let p_armor = get_any(metrics, &["playerArmor", "player_armor"]).and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
    let p_dps = get_any(metrics, &["playerDps", "player_dps"]).and_then(Value::as_f64).unwrap_or(25.0).max(0.1);
    let e_hp = get_any(metrics, &["enemyHp", "enemy_hp"]).and_then(Value::as_f64).unwrap_or(100.0).max(1.0);
    let e_armor = get_any(metrics, &["enemyArmor", "enemy_armor"]).and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
    let e_hit = get_any(metrics, &["enemyHitDamage", "enemy_hit_damage"]).and_then(Value::as_f64).unwrap_or(22.0).max(0.1);
    let e_dps = get_any(metrics, &["enemyDps", "enemy_dps"]).and_then(Value::as_f64).unwrap_or(12.0).max(0.1);
    let boss_hp = get_any(metrics, &["bossHp", "boss_hp"]).and_then(Value::as_f64);

    let p_ehp = p_hp * (1.0 + p_armor / 100.0);
    let e_ehp = e_hp * (1.0 + e_armor / 100.0);
    let player_kills_enemy_sec = ((e_ehp / p_dps) * 100.0).round() / 100.0;
    let enemy_kills_player_sec = ((p_ehp / e_dps) * 100.0).round() / 100.0;
    let effective_hit = e_hit * (100.0 / (100.0 + p_armor));
    let mistake_budget_hits = ((p_hp / effective_hit.max(0.1)) * 10.0).round() / 10.0;
    let boss_ttk_sec = boss_hp.map(|bh| (((bh * (1.0 + e_armor / 100.0)) / p_dps) * 100.0).round() / 100.0);

    let mut findings = Vec::new();
    let mut critique = Vec::new();
    let is_hardcore = matches!(profile.genre_id(), "precision_platformer" | "soulslike_action_rpg" | "fighting_game" | "fps_arena_movement");

    if mistake_budget_hits < 1.5 && !is_hardcore {
        findings.push(format!(
            "Unfair one-shot combat balance: player mistake budget is {mistake_budget_hits:.1} hit(s) (non-hardcore genres need >= 3 hits to learn telegraphs)"
        ));
    } else if mistake_budget_hits > 14.0 {
        critique.push(format!(
            "[P1 POLISH · Combat Tension] Player mistake budget is {mistake_budget_hits:.1} hits — risk/reward tension may feel toothless"
        ));
    }
    if player_kills_enemy_sec > 35.0 {
        critique.push(format!(
            "[P1 POLISH · Bullet Sponge] Standard enemy TTK is {player_kills_enemy_sec:.1}s (>35s); tune enemy EHP or player burst damage"
        ));
    }
    if let Some(bttk) = boss_ttk_sec {
        if bttk > 300.0 {
            critique.push(format!(
                "[P1 POLISH · Boss Pacing] Boss TTK is {bttk:.0}s (>5 min); split into distinct Kishōtenketsu phases with breather windows"
            ));
        }
    }

    json!({
        "action": "analyze_combat_ttk",
        "genre": profile.genre_id(),
        "passed": findings.is_empty(),
        "playerEffectiveHp": (p_ehp * 10.0).round() / 10.0,
        "enemyEffectiveHp": (e_ehp * 10.0).round() / 10.0,
        "playerKillsEnemySec": player_kills_enemy_sec,
        "enemyKillsPlayerSec": enemy_kills_player_sec,
        "playerMistakeBudgetHits": mistake_budget_hits,
        "bossTtkSec": boss_ttk_sec,
        "findings": findings,
        "directorCritique": critique,
    })
}
