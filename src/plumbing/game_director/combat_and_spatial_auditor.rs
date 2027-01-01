// [LAYER: PLUMBING]
//! Combat Reaction-Floor, Counterplay Matrix, Spatial Wayfinding ("Weenie" Landmarks), and
//! Valve/Supergiant/Riot-Grade Blind Playtest Rubric Generator. Pure stateless logic, zero I/O.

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

/// Human visual simple reaction floor (~180-200ms); choice reaction floor (~280-320ms).
pub const HUMAN_TELEGRAPH_HARD_FLOOR_MS: f64 = 200.0;
pub const HUMAN_CHOICE_TELEGRAPH_IDEAL_MS: f64 = 280.0;

/// Audits combat/encounter telegraphs against human physiological reaction floors, counterplay
/// triangle integrity, and Disney/Nintendo/Valve spatial wayfinding landmarks.
pub fn audit_combat_and_spatial(gdd: &Value, profile: &GameGenreSpec) -> Value {
    let mut findings: Vec<String> = Vec::new();
    let mut critique: Vec<String> = Vec::new();
    let mut feel_delta: i32 = 0;
    let mut spatial_score: i32 = 100;

    // 1. Human Reaction-Time Telegraph Floor check (threeCs.feelBudgets + combat.attacks)
    let mut min_telegraph_ms: Option<f64> = gdd
        .pointer("/threeCs/feelBudgets/telegraphWindowMs")
        .or_else(|| gdd.pointer("/three_cs/feel_budgets/telegraph_window_ms"))
        .and_then(Value::as_f64);

    let mut unfair_telegraphs: Vec<String> = Vec::new();
    let mut uncountered_archetypes: Vec<String> = Vec::new();

    if let Some(combat) = get_any(gdd, &["combat", "combatSystem", "combat_system", "encounters"]).filter(|v| v.is_object()) {
        if let Some(attacks) = get_any(combat, &["attacks", "telegraphs", "hazards"]).and_then(Value::as_array) {
            for atk in attacks {
                let name = non_empty_str(atk, &["name", "id"]).unwrap_or("attack");
                if let Some(ms) = get_any(atk, &["telegraphMs", "telegraph_ms", "startupMs", "startup_ms"]).and_then(Value::as_f64) {
                    min_telegraph_ms = Some(min_telegraph_ms.map(|m| m.min(ms)).unwrap_or(ms));
                    if ms < HUMAN_TELEGRAPH_HARD_FLOOR_MS {
                        unfair_telegraphs.push(format!("{name} ({ms:.0}ms < 200ms human visual floor)"));
                    } else if ms < HUMAN_CHOICE_TELEGRAPH_IDEAL_MS {
                        critique.push(format!(
                            "[P1 POLISH · Combat Telegraph] '{name}' telegraph is {ms:.0}ms (<280ms choice-reaction comfort); pair with loud audio/silhouette cue"
                        ));
                        feel_delta -= 4;
                    }
                }
            }
        }
        if let Some(archs) = get_any(combat, &["archetypes", "counterMatrix", "counter_matrix", "factions"]).and_then(Value::as_array) {
            for a in archs {
                let name = non_empty_str(a, &["name", "id"]).unwrap_or("archetype");
                let counters = get_any(a, &["counteredBy", "countered_by", "weaknesses"])
                    .and_then(Value::as_array)
                    .map(|v| v.len())
                    .unwrap_or(0);
                if counters == 0 {
                    uncountered_archetypes.push(name.to_string());
                }
            }
        }
    }

    if let Some(ms) = min_telegraph_ms {
        if ms < HUMAN_TELEGRAPH_HARD_FLOOR_MS && unfair_telegraphs.is_empty() {
            unfair_telegraphs.push(format!("global telegraphWindowMs ({ms:.0}ms < 200ms human reaction floor)"));
        }
    }
    if !unfair_telegraphs.is_empty() {
        findings.push(format!(
            "Unfair combat telegraph below 200ms human visual reaction floor: {}",
            unfair_telegraphs.join("; ")
        ));
        feel_delta -= 18;
    }
    if !uncountered_archetypes.is_empty() {
        critique.push(format!(
            "[P1 POLISH · Counterplay Balance] Archetype(s) without declared counterplay/weakness: {}; risks dominant meta collapse",
            uncountered_archetypes.join(", ")
        ));
        feel_delta -= 8;
    }

    // 2. Spatial Wayfinding & "Weenie" Landmarks (Disney / Nintendo BotW Triangle Rule / Valve Sightlines)
    let spatial = get_any(gdd, &["levelDesign", "level_design", "spatialGrammar", "spatial_grammar", "wayfinding"]);
    let mut has_landmarks = false;
    let mut has_lighting_leads = false;
    let mut has_shortcuts = false;
    if let Some(sp) = spatial.filter(|v| v.is_object()) {
        has_landmarks = get_any(sp, &["landmarks", "weenies", "focalPoints", "focal_points"]).is_some();
        has_lighting_leads = get_any(sp, &["lightingLeads", "lighting_leads", "sightlines", "contrastPathing", "contrast_pathing"]).is_some();
        has_shortcuts = get_any(sp, &["shortcuts", "loopbacks", "fastTravel", "fast_travel"]).is_some();
        if !has_landmarks {
            critique.push("[P2 ELEVATION · Spatial Wayfinding] Define iconic vertical Landmarks ('Weenies') so players orient without staring at a minimap".to_string());
            spatial_score -= 10;
        }
        if !has_lighting_leads {
            critique.push("[P2 ELEVATION · Sightlines] Specify warm/cool lighting & figure-ground contrast leads (Valve/Nintendo standard)".to_string());
            spatial_score -= 8;
        }
    } else if matches!(
        profile.genre_id(),
        "metroidvania" | "soulslike_action_rpg" | "survival_horror" | "immersive_sim" | "survival_crafting"
    ) {
        critique.push(format!(
            "[P1 POLISH · Spatial Grammar] Exploration genre '{}' should define levelDesign (landmarks, sightlines, shortcut loopbacks)",
            profile.genre_id()
        ));
        spatial_score -= 16;
    }

    json!({
        "passed": findings.is_empty(),
        "minTelegraphMs": min_telegraph_ms,
        "humanReactionFloorMs": HUMAN_TELEGRAPH_HARD_FLOOR_MS,
        "unfairTelegraphs": unfair_telegraphs,
        "uncounteredArchetypes": uncountered_archetypes,
        "spatialWayfinding": {
            "sectionPresent": spatial.is_some(),
            "hasLandmarks": has_landmarks,
            "hasLightingLeads": has_lighting_leads,
            "hasShortcuts": has_shortcuts,
            "spatialScore": spatial_score.clamp(0, 100),
        },
        "feelScoreAdjustment": feel_delta,
        "directorCritique": critique,
        "findings": findings,
    })
}

/// Generates a structured, genre-calibrated Blind Playtest Observation Protocol modeled after
/// Valve's Playtest Cabal, Supergiant's Early Access telemetry, and Celia Hodent's UX Lab.
pub fn generate_playtest_plan(gdd: &Value, profile: &GameGenreSpec) -> Value {
    let title = gdd
        .pointer("/meta/title")
        .or_else(|| gdd.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("Vertical Slice");
    let (me_lo, me_hi) = profile.meso_loop_min();

    json!({
        "action": "generate_playtest_plan",
        "title": title,
        "genre": profile.genre_id(),
        "industryExemplars": profile.exemplars(),
        "observerGoldenRules": [
            "SILENT OBSERVER LAW: Never explain controls, lore, or 'what they were supposed to do' while the player is stuck — log the exact timestamp and UI ambiguity instead.",
            "THINK-ALOUD PROTOCOL: Ask players to narrate expectations ('I think clicking this will...'), capturing mental-model mismatches.",
            "BLIND FIRST-60-SECONDS TEST: Measure exact seconds to first control input and first unprompted smile/payoff."
        ],
        "telemetryKpis": [
            { "kpi": "ftue_time_to_first_control_sec", "target": "<= 30s", "redFlag": "> 60s or player mashes skip" },
            { "kpi": "ftue_time_to_first_payoff_sec", "target": "<= 120s", "redFlag": "> 240s with zero kinetic feedback" },
            { "kpi": "meso_session_duration_min", "target": format!("{me_lo}..{me_hi} min"), "redFlag": "rage-quit < 3 min or fatigue drag" },
            { "kpi": "unintended_death_or_stuck_clusters", "target": "<= 15% players stuck > 45s on same room", "redFlag": ">= 35% stuck -> navigation/telegraph P0" },
            { "kpi": "pause_settings_discoverability", "target": "100% find Pause/Audio/Restart in < 5s", "redFlag": "player asks how to pause or restart" }
        ],
        "postSessionMicroSurvey": [
            { "dimension": "SDT Autonomy", "question": "Did you feel your choices meaningfully shaped your strategy or route? (1-5)" },
            { "dimension": "SDT Competence", "question": "When you failed or took damage, was it immediately clear WHY and how to improve? (1-5)" },
            { "dimension": "Csikszentmihalyi Flow", "question": "Where did you feel most bored vs. most unfairly overwhelmed?" },
            { "dimension": "UX Navigation Ergonomics", "question": "Which icon, HUD meter, or menu action took the longest to understand?" },
            { "dimension": "Peak-End & Zeigarnik", "question": "What single moment do you remember best, and what made you want (or not want) one more run?" }
        ],
        "promotionExitCriteria": {
            "toVerticalSlice": "5/5 blind testers grasp core 30s loop without verbal hints; 0 game-breaking softlocks.",
            "toPlaytestReady": "Median Autonomy & Competence >= 4.0/5; 0 P0 blockers in game_director_audit; Economy 30-step sim clean.",
            "toGoldShip": "100% accessibility checklist verified (colorblind telegraphs, remapping, audio sliders, Esc Pause, instant Restart) + Arbiter finality sign-off."
        }
    })
}
