// [LAYER: PLUMBING]
//! Advanced Game Psychology, FTUE Time-To-Fun, Quantic Foundry Motivation Alignment,
//! Csikszentmihalyi Flow Band Analysis, Kishōtenketsu Onboarding, Context-Aware Ethical
//! Anti-Dark-Pattern Guardrails, and Cognitive UX Ergonomics Auditor. Pure stateless logic, zero I/O.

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

const DARK_PATTERN_TOKENS: &[(&str, &str)] = &[
    ("pay_to_win", "Pay-to-win power advantage undermines Competence & player trust"),
    ("pay-to-win", "Pay-to-win power advantage undermines Competence & player trust"),
    ("hidden_odds", "Undisclosed loot/gacha drop rates violate ethical transparency"),
    ("predatory_lootbox", "Predatory lootbox mechanic without hard pity / disclosure"),
    ("fomo_coercion", "Coercive FOMO expiry countdowns create toxic stress over intrinsic play"),
    ("energy_extortion", "Artificial energy-gate monetization interrupts natural flow states"),
    ("forced_loss_aversion", "Punitive streak-loss / decay mechanics coerce logins via guilt"),
    ("grind_paywall", "Artificially inflated grind wall designed to sell skip boosters"),
    ("dark_pattern", "Explicitly flagged dark pattern present in game design"),
    ("unskippable_ad_wall", "Unskippable mid-loop ad wall breaks immersion and agency"),
];

/// Recursively strips explicit anti-pillar / non-goal / guardrail declaration subtrees so
/// writing `"antiPillars": ["Avoid pay_to_win and fomo_coercion"]` NEVER false-positives!
fn strip_guardrail_subtrees(val: &Value) -> Value {
    match val {
        Value::Object(map) => {
            let mut clean = serde_json::Map::new();
            for (k, v) in map {
                let low = k.to_ascii_lowercase();
                if matches!(
                    low.as_str(),
                    "antipillars" | "anti_pillars" | "nongoals" | "non_goals" | "ethicalguardrails" | "ethical_guardrails"
                ) {
                    continue;
                }
                clean.insert(k.clone(), strip_guardrail_subtrees(v));
            }
            Value::Object(clean)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(strip_guardrail_subtrees).collect()),
        other => other.clone(),
    }
}

/// Audits game psychology, FTUE Time-To-Fun, Quantic Foundry motivation alignment, SDT/PENS,
/// Flow Channel band math, Kishōtenketsu onboarding, context-aware ethics, and UX ergonomics.
pub fn audit_game_psychology(
    gdd: &Value,
    profile: &GameGenreSpec,
    strict_ethics: bool,
) -> Value {
    let mut findings: Vec<String> = Vec::new();
    let mut critique: Vec<String> = Vec::new();
    let mut psych_score: i32 = 100;
    let mut ethics_score: i32 = 100;
    let mut ux_score: i32 = 100;

    let psych = get_any(gdd, &["psychology", "playerPsychology", "player_psychology"]);

    // 1. Self-Determination Theory (SDT / PENS): Autonomy, Competence, Relatedness
    let mut sdt_autonomy = false;
    let mut sdt_competence = false;
    let mut sdt_relatedness = false;
    if let Some(p) = psych.filter(|v| v.is_object()) {
        if let Some(sdt) = get_any(p, &["sdt", "pens", "selfDetermination", "self_determination"]).filter(|v| v.is_object()) {
            sdt_autonomy = non_empty_str(sdt, &["autonomy"]).is_some();
            sdt_competence = non_empty_str(sdt, &["competence"]).is_some();
            sdt_relatedness = non_empty_str(sdt, &["relatedness"]).is_some();
        }
    }
    let sdt_count = [sdt_autonomy, sdt_competence, sdt_relatedness].into_iter().filter(|&b| b).count();
    if psych.is_none() {
        findings.push("Missing 'psychology' section in GDD (SDT/PENS, Flow Channel, Reinforcement & Ethics required)".to_string());
        psych_score -= 30;
    } else if sdt_count == 0 {
        findings.push("Psychology section missing SDT/PENS contract (autonomy, competence, relatedness)".to_string());
        psych_score -= 22;
    } else if sdt_count < 3 {
        let missing: Vec<&str> = [
            (!sdt_autonomy).then_some("autonomy"),
            (!sdt_competence).then_some("competence"),
            (!sdt_relatedness).then_some("relatedness"),
        ]
        .into_iter()
        .flatten()
        .collect();
        if missing.contains(&profile.primary_sdt()) {
            findings.push(format!(
                "Primary SDT driver '{}' for genre '{}' is unspecified in psychology.sdt",
                profile.primary_sdt(),
                profile.genre_id()
            ));
            psych_score -= 14;
        } else {
            critique.push(format!("[P1 POLISH · SDT/PENS] Document remaining SDT driver(s): {}", missing.join(", ")));
            psych_score -= 6;
        }
    }

    // 2. Csikszentmihalyi Flow Channel, Skill-Challenge Gap & Sawtooth Oscillation Analysis
    let mut anxiety_spikes = 0usize;
    let mut boredom_plateaus = 0usize;
    let mut phase_count = 0usize;
    let mut has_breather_valley = false;
    let mut in_flow_beats = 0usize;
    let mut anxiety_band_beats = 0usize;
    let mut boredom_band_beats = 0usize;
    let mut difficulty_points: Vec<f64> = Vec::new();
    let flow_node = psych.and_then(|p| get_any(p, &["flowChannel", "flow_channel", "difficultyCurve", "difficulty_curve"]));
    if let Some(arr) = flow_node
        .and_then(|f| f.as_array().or_else(|| get_any(f, &["phases", "beats", "curve"]).and_then(Value::as_array)))
    {
        phase_count = arr.len();
        let mut flat_streak = 0usize;
        let mut prev_diff: Option<f64> = None;
        for (idx, item) in arr.iter().enumerate() {
            let diff = item
                .as_f64()
                .or_else(|| get_any(item, &["difficulty", "challenge", "intensity"]).and_then(Value::as_f64))
                .unwrap_or(5.0);
            let expected_skill = get_any(item, &["expectedSkill", "expected_skill", "skill"])
                .and_then(Value::as_f64)
                .unwrap_or_else(|| 2.0 + (idx as f64 / phase_count.max(1) as f64) * 6.0);
            let safe_intro = get_any(item, &["safeOnboarding", "safe_onboarding", "isBreather", "is_breather"])
                .and_then(Value::as_bool)
                .unwrap_or(false);
            difficulty_points.push(diff);

            let gap = diff - expected_skill;
            if gap > 2.2 && !safe_intro {
                anxiety_band_beats += 1;
            } else if gap < -2.2 && !safe_intro {
                boredom_band_beats += 1;
            } else {
                in_flow_beats += 1;
            }

            if let Some(prev) = prev_diff {
                let delta = diff - prev;
                if delta > 3.5 && !safe_intro {
                    anxiety_spikes += 1;
                }
                if delta < -0.5 {
                    has_breather_valley = true;
                }
                if delta.abs() <= 0.25 {
                    flat_streak += 1;
                    if flat_streak >= 3 {
                        boredom_plateaus += 1;
                    }
                } else {
                    flat_streak = 0;
                }
            }
            prev_diff = Some(diff);
        }
        if anxiety_spikes > 0 {
            findings.push(format!(
                "Flow Channel Anxiety Spike: {anxiety_spikes} phase transition(s) jump > +3.5 difficulty without safe onboarding"
            ));
            psych_score -= (anxiety_spikes as i32 * 12).min(24);
        }
        if boredom_plateaus > 0 {
            critique.push(format!(
                "[P1 POLISH · Flow Channel] {boredom_plateaus} Boredom Plateau(s) detected (>=3 flat difficulty beats); introduce a Kishōtenketsu twist"
            ));
            psych_score -= (boredom_plateaus as i32 * 8).min(16);
        }
        if phase_count >= 4 && !has_breather_valley {
            critique.push("[P2 ELEVATION · Pacing] Difficulty rises monotonically with no breather valley; add tension-release safe-room/campfire pacing".to_string());
            psych_score -= 5;
        }
    } else {
        critique.push("[P1 POLISH · Flow Channel] Add psychology.flowChannel.phases (1-10 difficulty wave) to audit Anxiety Spikes vs. Boredom Plateaus".to_string());
        psych_score -= 10;
    }

    // 3. First-Time User Experience (FTUE) Time-To-Fun & Respawn Fairness Budget
    let mut ftue_control_sec: Option<f64> = None;
    let mut ftue_payoff_sec: Option<f64> = None;
    let mut ftue_modals: Option<u64> = None;
    let mut respawn_penalty_sec: Option<f64> = None;
    if let Some(ftue) = psych
        .and_then(|p| get_any(p, &["ftue", "firstMinute", "first_minute", "onboarding"]))
        .filter(|v| v.is_object())
    {
        ftue_control_sec = get_any(ftue, &["timeToFirstControlSec", "time_to_first_control_sec"]).and_then(Value::as_f64);
        ftue_payoff_sec = get_any(ftue, &["timeToFirstPayoffSec", "time_to_first_payoff_sec"]).and_then(Value::as_f64);
        ftue_modals = get_any(ftue, &["introModalCount", "intro_modal_count"]).and_then(Value::as_u64);
        respawn_penalty_sec = get_any(ftue, &["respawnRunbackSec", "respawn_runback_sec"]).and_then(Value::as_f64);

        if let Some(sec) = ftue_control_sec {
            if sec > 60.0 {
                findings.push(format!("FTUE Time-To-First-Control is {sec:.0}s (>60s ceiling); hand control to the player within <=30s"));
                ux_score -= 14;
            } else if sec > 30.0 {
                critique.push(format!("[P1 POLISH · FTUE] timeToFirstControlSec={sec:.0}s (gold standard <=30s)"));
                ux_score -= 6;
            }
        }
        if let Some(sec) = ftue_payoff_sec {
            if sec > 180.0 {
                critique.push(format!("[P1 POLISH · FTUE] timeToFirstPayoffSec={sec:.0}s (>120s); deliver first kinetic joy payoff faster"));
                psych_score -= 8;
            }
        }
        if let Some(m) = ftue_modals {
            if m > 3 {
                critique.push(format!("[P1 POLISH · FTUE Ergonomics] {m} intro modal popups before play; replace with diegetic Kishōtenketsu onboarding"));
                ux_score -= 10;
            }
        }
        if let Some(rs) = respawn_penalty_sec {
            if profile.requires_realtime_feel() && rs > 20.0 {
                critique.push(format!("[P1 POLISH · Loss-Aversion Friction] respawnRunbackSec={rs:.0}s breaks flow in realtime genre; target instant/short retry (Celeste/Hades standard)"));
                psych_score -= 8;
            }
        }
    }

    // 4. Quantic Foundry / Bartle Player Motivation Alignment (detects Audience Schizophrenia)
    let mut motivation_clusters: Vec<String> = Vec::new();
    let mut motivation_conflict = false;
    if let Some(mp) = psych.and_then(|p| get_any(p, &["motivationProfile", "motivation_profile", "playerArchetypes", "player_archetypes"])) {
        if let Some(arr) = mp.as_array().or_else(|| get_any(mp, &["primaryClusters", "primary_clusters", "clusters"]).and_then(Value::as_array)) {
            for c in arr.iter().filter_map(Value::as_str) {
                motivation_clusters.push(c.trim().to_ascii_lowercase());
            }
        }
        if profile.genre_id() == "cozy_life_sim" && motivation_clusters.iter().any(|c| c == "pvp_destruction" || c == "hardcore_competition") {
            motivation_conflict = true;
            critique.push("[P1 POLISH · Audience Alignment] Cozy genre conflicts with hardcore PvP competition cluster; isolate competitive modes as opt-in".to_string());
            psych_score -= 10;
        }
    }

    // 5. Nintendo Kishōtenketsu 4-Step Onboarding Cadence
    let mut kisho_steps_present = 0usize;
    if let Some(kisho) = psych
        .and_then(|p| get_any(p, &["kishotenketsu", "onboardingCadence", "onboarding_cadence"]))
        .filter(|v| v.is_object())
    {
        for keys in [
            &["introduce", "ki", "safeIntroduction"][..],
            &["develop", "sho", "escalation"][..],
            &["twist", "ten", "subversion"][..],
            &["resolve", "ketsu", "masteryPayoff"][..],
        ] {
            if non_empty_str(kisho, keys).is_some() {
                kisho_steps_present += 1;
            }
        }
    }
    if kisho_steps_present < 4 {
        critique.push(format!(
            "[P1 POLISH · Kishōtenketsu] Onboarding defines {kisho_steps_present}/4 stages (introduce/develop/twist/resolve); teach mechanics wordlessly in safe space before escalating"
        ));
        psych_score -= ((4 - kisho_steps_present) as i32 * 3).min(10);
    }

    // 6. Zeigarnik Open-Loop & Peak-End Session Closure
    let has_peak_end = psych.and_then(|p| get_any(p, &["peakEnd", "peak_end", "sessionClosure", "session_closure"])).is_some();
    let has_zeigarnik = psych.and_then(|p| get_any(p, &["zeigarnikHook", "zeigarnik_hook", "returnHook", "return_hook"])).is_some();
    if !has_peak_end {
        critique.push("[P2 ELEVATION · Peak-End Rule] Define session climax + clean stopping point (campfire/save boundary) in psychology.peakEnd".to_string());
        psych_score -= 4;
    }
    if !has_zeigarnik {
        critique.push("[P2 ELEVATION · Zeigarnik Pull] Define a non-coercive curiosity hook (rumor log, unlock preview) in psychology.zeigarnikHook".to_string());
        psych_score -= 4;
    }

    // 7. Context-Aware Anti-Dark-Pattern Guardrails (excludes antiPillars/nonGoals/ethicalGuardrails!)
    let mut dark_patterns_detected: Vec<String> = Vec::new();
    let mut intrinsic_ratio: Option<f64> = None;
    let mut has_pity_or_fairness = false;
    let stripped_lower = strip_guardrail_subtrees(gdd).to_string().to_ascii_lowercase();
    for (token, reason) in DARK_PATTERN_TOKENS {
        if stripped_lower.contains(token) {
            let negated = stripped_lower.contains(&format!("no {token}"))
                || stripped_lower.contains(&format!("no_{token}"))
                || stripped_lower.contains(&format!("ban {token}"))
                || stripped_lower.contains(&format!("avoid {token}"))
                || stripped_lower.contains(&format!("zero {token}"))
                || stripped_lower.contains(&format!("never {token}"));
            if !negated {
                dark_patterns_detected.push(format!("{token}: {reason}"));
            }
        }
    }
    if let Some(p) = psych.filter(|v| v.is_object()) {
        if let Some(reinf) = get_any(p, &["reinforcement", "rewards", "ethics"]).filter(|v| v.is_object()) {
            intrinsic_ratio = get_any(reinf, &["intrinsicRatio", "intrinsic_ratio"]).and_then(Value::as_f64);
            has_pity_or_fairness = get_any(reinf, &["badLuckProtection", "bad_luck_protection", "pitySystem", "pity_system", "ethicalGuardrails", "ethical_guardrails"])
                .is_some();
            if let Some(dps) = get_any(reinf, &["darkPatterns", "dark_patterns"]).and_then(Value::as_array) {
                for dp in dps.iter().filter_map(Value::as_str) {
                    if !dp.trim().is_empty() && !dp.eq_ignore_ascii_case("none") {
                        dark_patterns_detected.push(format!("declared dark_pattern: {}", dp.trim()));
                    }
                }
            }
        }
    }
    dark_patterns_detected.sort();
    dark_patterns_detected.dedup();
    if !dark_patterns_detected.is_empty() {
        let summary = dark_patterns_detected.join("; ");
        if strict_ethics {
            findings.push(format!("Ethical Player Respect violation (dark pattern): {summary}"));
        } else {
            critique.push(format!("[P0 BLOCKER · Ethical Psychology] Dark pattern detected: {summary}"));
        }
        ethics_score -= (dark_patterns_detected.len() as i32 * 25).min(60);
    }
    if let Some(ir) = intrinsic_ratio {
        if ir < 0.50 {
            critique.push(format!("[P1 POLISH · Overjustification Risk] intrinsicRatio={ir:.2} (<0.50): extrinsic chores risk crowding out intrinsic joy"));
            ethics_score -= 14;
            psych_score -= 8;
        }
    }
    if profile.genre_id() == "gacha_liveops_rpg" && !has_pity_or_fairness {
        findings.push("Live-Ops/Gacha genre requires published drop rates & hard pity / bad-luck protection in psychology.reinforcement".to_string());
        ethics_score -= 22;
    }

    // 8. Cognitive Load, Miller's/Hick's Law & Familiar Navigation Ergonomics
    let mut hud_elements: Option<u64> = None;
    let mut tutorial_burst: Option<u64> = None;
    let mut colorblind_safe = false;
    let mut input_remapping = false;
    let mut navigation_patterns_count = 0usize;
    if let Some(ux) = get_any(gdd, &["uxErgonomics", "ux_ergonomics", "ergonomics", "hud", "accessibility"]).filter(|v| v.is_object()) {
        hud_elements = get_any(ux, &["persistentHudElements", "persistent_hud_elements", "hudCount", "hud_count"]).and_then(Value::as_u64);
        tutorial_burst = get_any(ux, &["maxTutorialMechanicsPerBeat", "max_tutorial_mechanics_per_beat"]).and_then(Value::as_u64);
        colorblind_safe = get_any(ux, &["colorblindSafeTelegraphs", "colorblind_safe_telegraphs", "multimodalSignifiers", "multimodal_signifiers"]).and_then(Value::as_bool).unwrap_or(false);
        input_remapping = get_any(ux, &["remappableInputs", "remappable_inputs", "inputRemapping", "input_remapping"]).and_then(Value::as_bool).unwrap_or(false);
        navigation_patterns_count = get_any(ux, &["navigationPatterns", "navigation_patterns", "shortcuts"]).and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);

        if let Some(h) = hud_elements {
            if h > 6 {
                critique.push(format!("[P1 POLISH · Miller's Law HUD] {h} persistent HUD trackers exceed cognitive ceiling (<=5); use diegetic cues or contextual reveal"));
                ux_score -= 14;
            }
        }
        if let Some(tb) = tutorial_burst {
            if tb > 4 {
                findings.push(format!("Onboarding cognitive overload: {tb} mechanics introduced per beat (max 4 per Miller's Law)"));
                ux_score -= 16;
            }
        }
        if !colorblind_safe {
            critique.push("[P1 POLISH · Accessibility] Enable colorblindSafeTelegraphs (shape + motion + audio redundancy, never color alone)".to_string());
            ux_score -= 10;
        }
        if !input_remapping {
            critique.push("[P2 ELEVATION · Ergonomics] Support remappableInputs + keyboard/gamepad parity for accessible play".to_string());
            ux_score -= 6;
        }
        if navigation_patterns_count == 0 {
            critique.push("[P1 POLISH · Navigation Ergonomics] Declare familiar navigationPatterns (Esc Pause, Tab/I Inventory, M Map, Quick-Restart, Contextual Tooltips)".to_string());
            ux_score -= 10;
        }
    } else {
        critique.push("[P1 POLISH · UX Ergonomics] Add uxErgonomics section (persistentHudElements, colorblindSafeTelegraphs, remappableInputs, navigationPatterns)".to_string());
        ux_score -= 18;
    }

    let flow_pct = if phase_count > 0 { ((in_flow_beats as f64 / phase_count as f64) * 100.0).round() as u32 } else { 0 };

    json!({
        "passed": findings.is_empty(),
        "psychologyScore": psych_score.clamp(0, 100),
        "ethicsScore": ethics_score.clamp(0, 100),
        "uxErgonomicsScore": ux_score.clamp(0, 100),
        "sdt": {
            "autonomy": sdt_autonomy,
            "competence": sdt_competence,
            "relatedness": sdt_relatedness,
            "primaryGenreDriver": profile.primary_sdt(),
        },
        "ftue": {
            "timeToFirstControlSec": ftue_control_sec,
            "timeToFirstPayoffSec": ftue_payoff_sec,
            "introModalCount": ftue_modals,
            "respawnRunbackSec": respawn_penalty_sec,
        },
        "motivationAlignment": {
            "clusters": motivation_clusters,
            "audienceConflictDetected": motivation_conflict,
        },
        "flowChannel": {
            "phasesAnalyzed": phase_count,
            "difficultyCurve": difficulty_points,
            "flowBandPercent": flow_pct,
            "anxietyBandBeats": anxiety_band_beats,
            "boredomBandBeats": boredom_band_beats,
            "anxietySpikes": anxiety_spikes,
            "boredomPlateaus": boredom_plateaus,
            "hasBreatherValley": has_breather_valley,
        },
        "kishotenketsuStages": kisho_steps_present,
        "peakEndDefined": has_peak_end,
        "zeigarnikDefined": has_zeigarnik,
        "ethics": {
            "clean": dark_patterns_detected.is_empty(),
            "darkPatternsDetected": dark_patterns_detected,
            "intrinsicRatio": intrinsic_ratio,
            "hasBadLuckProtection": has_pity_or_fairness,
        },
        "uxErgonomics": {
            "persistentHudElements": hud_elements,
            "maxTutorialMechanicsPerBeat": tutorial_burst,
            "colorblindSafeTelegraphs": colorblind_safe,
            "remappableInputs": input_remapping,
            "navigationPatternsCount": navigation_patterns_count,
        },
        "directorCritique": critique,
        "findings": findings,
    })
}
