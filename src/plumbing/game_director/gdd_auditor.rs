// [LAYER: PLUMBING]
//! Industry-Standard Game Design Document (GDD Bible) Orchestrator uniting High Concept Razor,
//! Pillars + Anti-Pillars, MDA Coherence, Graph-Theoretic 3-Tier Nested Loops, Sid Meier Choice
//! Architecture, Nonlinear Machinations Economy Simulation, 3Cs Game Feel, Combat Reaction Floor,
//! Spatial Wayfinding, Vertical Slice Cuttable Scope, and Advanced Game Psychology. Zero I/O.

use crate::plumbing::game_director::balance_sensitivity::{analyze_combat_ttk_matrix, run_cohort_economy_stress_test};
use crate::plumbing::game_director::combat_and_spatial_auditor::audit_combat_and_spatial;
use crate::plumbing::game_director::genre_factory::{GameGenreFactory, GameGenreProfile};
use crate::plumbing::game_director::loop_and_economy_math::{audit_cross_tier_coupling, simulate_machinations_economy};
use crate::plumbing::game_director::narrative_and_ergonomics_auditor::audit_narrative_and_navigation_ergonomics;
use crate::plumbing::game_director::psychology_auditor::audit_game_psychology;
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

const CANONICAL_MDA_AESTHETICS: &[&str] = &[
    "sensation",
    "fantasy",
    "narrative",
    "challenge",
    "fellowship",
    "discovery",
    "expression",
    "submission",
];

/// Audits a complete `GameDesignBible` JSON against industry GDD, MDA, graph-validated 3-Tier
/// Loops, Sid Meier Decisions, Nonlinear Machinations Economy, 3Cs Feel, Combat/Spatial Grammar,
/// Vertical Slice, and Advanced Game Psychology invariants.
pub fn audit_gdd_bible(
    gdd: &Value,
    explicit_genre: Option<&str>,
    strict_ethics: bool,
) -> Value {
    let profile = GameGenreFactory::resolve(explicit_genre, gdd);
    let mut findings: Vec<String> = Vec::new();
    let mut critique: Vec<String> = Vec::new();

    let mut p_loops: i32 = 100;
    let mut p_mda: i32 = 100;
    let mut p_econ: i32 = 100;
    let mut p_feel: i32 = 100;
    let mut p_prod: i32 = 100;

    // 1. High Concept Razor, Pillars & Anti-Pillars
    let title = gdd
        .pointer("/meta/title")
        .or_else(|| gdd.pointer("/metadata/title"))
        .or_else(|| gdd.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if title.is_empty() || title.eq_ignore_ascii_case("Untitled Game") {
        findings.push("GDD missing concrete project 'title' in meta.title".to_string());
        p_prod -= 12;
    }

    let hc = get_any(gdd, &["highConcept", "high_concept", "vision"]);
    let has_razor = hc
        .and_then(|v| non_empty_str(v, &["razor", "hook", "xStatement", "x_statement", "logline"]))
        .is_some();
    if !has_razor {
        findings.push("Missing 1-sentence High Concept Razor/Hook in highConcept.razor".to_string());
        p_mda -= 14;
    }

    let pillars = get_any(gdd, &["designPillars", "design_pillars", "pillars"])
        .or_else(|| hc.and_then(|v| get_any(v, &["pillars", "designPillars"])))
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    let anti_pillars = get_any(gdd, &["antiPillars", "anti_pillars", "nonGoals", "non_goals"])
        .or_else(|| hc.and_then(|v| get_any(v, &["antiPillars", "anti_pillars", "nonGoals"])))
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);

    if pillars < 3 {
        findings.push(format!("Design Pillars count is {pillars} (require 3–5 concrete pillars to anchor decisions)"));
        p_mda -= 16;
    } else if pillars > 6 {
        critique.push(format!("[P1 POLISH · Scope Discipline] {pillars} Design Pillars dilute focus; sharpen to 3–5 pillars"));
        p_mda -= 10;
    }
    if anti_pillars < 2 {
        critique.push(format!("[P1 POLISH · Anti-Pillars] Only {anti_pillars} Anti-Pillar(s) declared; define >= 2 explicit Non-Goals to prevent scope creep"));
        p_mda -= 8;
        p_prod -= 6;
    }

    // 2. MDA Framework Coherence (Mechanics -> Dynamics -> Aesthetics)
    let mut mda_aesthetics: Vec<String> = Vec::new();
    let mut mda_mech_count = 0usize;
    let mut mda_dyn_count = 0usize;
    if let Some(mda) = get_any(gdd, &["mda", "mdaFramework", "mda_framework"]).filter(|v| v.is_object()) {
        mda_mech_count = get_any(mda, &["mechanics"]).and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
        mda_dyn_count = get_any(mda, &["dynamics"]).and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
        if let Some(aes) = get_any(mda, &["aesthetics"]).and_then(Value::as_array) {
            for a in aes.iter().filter_map(Value::as_str) {
                let norm = a.trim().to_ascii_lowercase();
                if CANONICAL_MDA_AESTHETICS.contains(&norm.as_str()) {
                    mda_aesthetics.push(norm);
                }
            }
        }
        if mda_aesthetics.is_empty() {
            findings.push("MDA framework missing canonical target aesthetics (sensation|fantasy|narrative|challenge|fellowship|discovery|expression|submission)".to_string());
            p_mda -= 18;
        } else if mda_aesthetics.len() > 4 {
            critique.push(format!("[P1 POLISH · MDA Focus] {} aesthetics selected; focus on 2–3 primary aesthetics for cohesive tone", mda_aesthetics.len()));
            p_mda -= 8;
        }
        if mda_mech_count == 0 || mda_dyn_count == 0 {
            findings.push(format!("Incomplete MDA chain (mechanics={mda_mech_count}, dynamics={mda_dyn_count}); trace Mechanics -> Dynamics -> Aesthetics"));
            p_mda -= 16;
        }
        let genre_overlap = mda_aesthetics.iter().any(|a| profile.primary_mda().contains(&a.as_str()));
        if !mda_aesthetics.is_empty() && !genre_overlap {
            critique.push(format!(
                "[P2 ELEVATION · MDA Genre Fit] Aesthetics {:?} diverge from typical '{}' drivers {:?}; confirm intentional genre subversion",
                mda_aesthetics, profile.genre_id(), profile.primary_mda()
            ));
        }
    } else {
        findings.push("Missing 'mda' framework section (mechanics -> dynamics -> aesthetics)".to_string());
        p_mda -= 24;
    }

    // 3. Graph-Validated 3-Tier Nested Gameplay Loops + Cross-Tier Coupling + Sid Meier Decisions
    let loops_report = if let Some(ln) = get_any(gdd, &["coreLoops", "core_loops", "gameplayLoops", "gameplay_loops"]).filter(|v| v.is_object()) {
        audit_cross_tier_coupling(ln, profile, &mut findings, &mut critique, &mut p_loops)
    } else {
        findings.push("Missing 'coreLoops' section defining nested micro, meso, and macro gameplay loops".to_string());
        p_loops -= 45;
        json!({"micro": {"present": false}, "meso": {"present": false}, "macro": {"present": false}, "crossTierCouplingDeclared": false})
    };

    let mut dominant_strategy_risks = 0usize;
    let mut decision_count = 0usize;
    if let Some(decs) = get_any(gdd, &["interestingDecisions", "interesting_decisions", "choiceArchitecture", "choice_architecture"]).and_then(Value::as_array) {
        decision_count = decs.len();
        for d in decs {
            let has_tradeoff = non_empty_str(d, &["tradeoff", "opportunityCost", "opportunity_cost"]).is_some();
            let dominant = get_any(d, &["hasDominantStrategy", "has_dominant_strategy"]).and_then(Value::as_bool).unwrap_or(false);
            if !has_tradeoff || dominant {
                dominant_strategy_risks += 1;
            }
        }
        if dominant_strategy_risks > 0 {
            critique.push(format!(
                "[P1 POLISH · Choice Architecture] {dominant_strategy_risks}/{decision_count} decision(s) lack a tradeoff or allow a dominant strategy (Sid Meier rule)"
            ));
            p_loops -= (dominant_strategy_risks as i32 * 8).min(20);
        }
    } else {
        critique.push("[P2 ELEVATION · Choice Architecture] Document key interestingDecisions (tradeoff + counterplay) to prevent dominant-strategy collapse".to_string());
        p_loops -= 6;
    }

    // 4. Nonlinear Machinations Economy & 10-Tier Progression Wall Simulation
    let econ_sim = simulate_machinations_economy(gdd, 30);
    let cur_n = econ_sim["currencyCount"].as_u64().unwrap_or(0);
    if profile.requires_economy_sinks() && cur_n == 0 {
        findings.push(format!("Genre '{}' requires an 'economy.currencies' Machinations faucet/sink specification", profile.genre_id()));
        p_econ -= 28;
    } else {
        if let Some(arr) = econ_sim["findings"].as_array() {
            for f in arr.iter().filter_map(Value::as_str) {
                findings.push(f.to_string());
                p_econ -= 22;
            }
        }
        if let Some(arr) = econ_sim["directorCritique"].as_array() {
            for c in arr.iter().filter_map(Value::as_str) {
                critique.push(c.to_string());
                p_econ -= 8;
            }
        }
    }

    // 5. 3Cs (Character, Camera, Controls) & Game Feel ("Juice") + Combat Reaction Floor & Spatial Wayfinding
    let three_cs = get_any(gdd, &["threeCs", "three_cs", "gameFeel", "game_feel"]);
    let mut has_input_buffer = false;
    let mut has_coyote = false;
    let mut has_hitstop = false;
    if let Some(cs) = three_cs.filter(|v| v.is_object()) {
        let has_char = get_any(cs, &["character"]).is_some();
        let has_cam = get_any(cs, &["camera"]).is_some();
        let has_ctrl = get_any(cs, &["controls", "input"]).is_some();
        if !(has_char && has_cam && has_ctrl) {
            critique.push("[P1 POLISH · 3Cs] Complete all three pillars in threeCs: character, camera, and controls".to_string());
            p_feel -= 14;
        }
        let feel = get_any(cs, &["feelBudgets", "feel_budgets", "juice"]).unwrap_or(cs);
        has_input_buffer = get_any(feel, &["inputBufferMs", "input_buffer_ms"]).and_then(Value::as_f64).is_some_and(|v| v > 0.0);
        has_coyote = get_any(feel, &["coyoteTimeMs", "coyote_time_ms"]).and_then(Value::as_f64).is_some_and(|v| v > 0.0);
        has_hitstop = get_any(feel, &["hitstopMs", "hitstop_ms", "hitstopFrames", "hitstop_frames"]).and_then(Value::as_f64).is_some_and(|v| v > 0.0);
        if profile.requires_realtime_feel() && !has_input_buffer {
            critique.push("[P1 POLISH · Game Feel] Realtime genre missing inputBufferMs (target 100-150ms to prevent dropped actions)".to_string());
            p_feel -= 10;
        }
        if profile.genre_id() == "precision_platformer" && !has_coyote {
            findings.push("Precision Platformer requires explicit coyoteTimeMs (target 80-120ms) in threeCs.feelBudgets".to_string());
            p_feel -= 18;
        }
        if profile.requires_realtime_feel() && !has_hitstop {
            critique.push("[P2 ELEVATION · Juice] Define hitstopMs / audio-visual feedback bursts for tactile impact".to_string());
            p_feel -= 5;
        }
    } else if profile.requires_realtime_feel() {
        findings.push(format!("Realtime genre '{}' missing 'threeCs' (Character/Camera/Controls & Game Feel budgets)", profile.genre_id()));
        p_feel -= 26;
    } else {
        critique.push("[P1 POLISH · 3Cs & Feel] Add threeCs section specifying camera framing, input ergonomics, and tactile feedback juice".to_string());
        p_feel -= 12;
    }

    let combat_spatial = audit_combat_and_spatial(gdd, profile);
    p_feel += combat_spatial["feelScoreAdjustment"].as_i64().unwrap_or(0) as i32;
    if let Some(arr) = combat_spatial["findings"].as_array() {
        for f in arr.iter().filter_map(Value::as_str) {
            findings.push(f.to_string());
        }
    }
    if let Some(arr) = combat_spatial["directorCritique"].as_array() {
        for c in arr.iter().filter_map(Value::as_str) {
            critique.push(c.to_string());
        }
    }

    // 6. Vertical Slice & Cuttable Scope Matrix
    let prod = get_any(gdd, &["production", "milestones", "verticalSlice", "vertical_slice"]);
    if prod.is_none() {
        critique.push("[P1 POLISH · Vertical Slice] Add production.verticalSlice exit criteria & milestone gates".to_string());
        p_prod -= 14;
    }
    if prod.and_then(|p| get_any(p, &["cutFirst", "cut_first", "scopeTiers", "scope_tiers"])).is_none() {
        critique.push("[P2 ELEVATION · Scope Safety] Define production.cutFirst list to protect core loop quality under schedule pressure".to_string());
        p_prod -= 6;
    }

    // 7. Advanced Game Psychology, Ludo-Narrative & Navigation Ergonomics + Cohort/TTK Math
    let psych_rep = audit_game_psychology(gdd, profile, strict_ethics);
    if let Some(arr) = psych_rep["findings"].as_array() {
        for f in arr.iter().filter_map(Value::as_str) {
            findings.push(f.to_string());
        }
    }
    if let Some(arr) = psych_rep["directorCritique"].as_array() {
        for c in arr.iter().filter_map(Value::as_str) {
            critique.push(c.to_string());
        }
    }

    let nar_ergo = audit_narrative_and_navigation_ergonomics(gdd, profile);
    p_mda += nar_ergo["mdaAdjustment"].as_i64().unwrap_or(0) as i32;
    let ux_base = psych_rep["uxErgonomicsScore"].as_i64().unwrap_or(0) as i32
        + nar_ergo["navErgoAdjustment"].as_i64().unwrap_or(0) as i32;
    if let Some(arr) = nar_ergo["findings"].as_array() {
        for f in arr.iter().filter_map(Value::as_str) {
            findings.push(f.to_string());
        }
    }
    if let Some(arr) = nar_ergo["directorCritique"].as_array() {
        for c in arr.iter().filter_map(Value::as_str) {
            critique.push(c.to_string());
        }
    }

    let cohort_stress = run_cohort_economy_stress_test(gdd, 30);
    if let Some(arr) = cohort_stress["directorCritique"].as_array() {
        for c in arr.iter().filter_map(Value::as_str) {
            critique.push(c.to_string());
        }
    }
    let ttk_matrix = analyze_combat_ttk_matrix(gdd, profile);
    if let Some(arr) = ttk_matrix["findings"].as_array() {
        for f in arr.iter().filter_map(Value::as_str) {
            findings.push(f.to_string());
            p_feel -= 12;
        }
    }
    if let Some(arr) = ttk_matrix["directorCritique"].as_array() {
        for c in arr.iter().filter_map(Value::as_str) {
            critique.push(c.to_string());
        }
    }

    json!({
        "passed": findings.is_empty(),
        "schema": "GameDesignBible",
        "title": title,
        "genre": profile.genre_id(),
        "genreProfile": profile.descriptor_json(),
        "pillarsCount": pillars,
        "antiPillarsCount": anti_pillars,
        "hasHighConceptRazor": has_razor,
        "mda": {
            "aesthetics": mda_aesthetics,
            "mechanicsCount": mda_mech_count,
            "dynamicsCount": mda_dyn_count,
        },
        "loops": {
            "micro": loops_report["micro"],
            "meso": loops_report["meso"],
            "macro": loops_report["macro"],
            "crossTierCouplingDeclared": loops_report["crossTierCouplingDeclared"],
            "interestingDecisionsCount": decision_count,
            "dominantStrategyRisks": dominant_strategy_risks,
        },
        "economySimulation": econ_sim,
        "cohortStressTest": cohort_stress,
        "combatTtkMatrix": ttk_matrix,
        "threeCs": {
            "present": three_cs.is_some(),
            "hasInputBuffer": has_input_buffer,
            "hasCoyoteTime": has_coyote,
            "hasHitstop": has_hitstop,
        },
        "combatAndSpatialAudit": combat_spatial,
        "narrativeAndErgonomicsAudit": nar_ergo,
        "psychologyAudit": psych_rep,
        "scores": {
            "coreLoopAndPacing": p_loops.clamp(0, 100),
            "mdaAndPlayerFantasy": p_mda.clamp(0, 100),
            "economyAndProgression": p_econ.clamp(0, 100),
            "gameFeelAndThreeCs": p_feel.clamp(0, 100),
            "productionAndVerticalSlice": p_prod.clamp(0, 100),
            "gamePsychologyAndFlow": psych_rep["psychologyScore"].as_i64().unwrap_or(0),
            "uxErgonomicsAndNavigation": ux_base.clamp(0, 100),
            "ethicalPlayerRespect": psych_rep["ethicsScore"].as_i64().unwrap_or(0),
        },
        "directorCritique": critique,
        "findings": findings,
    })
}
