// [LAYER: PLUMBING]
//! 8-Pillar Zenith Game Director Sweep Synthesizer, Playtest Readiness Gate, Delta-Aware
//! `topRemediationImpact` Ranker, and Before-vs-After `compare_director_sweeps` Comparator.
//! Pure stateless logic, zero I/O.

use serde_json::{json, Value};

fn score_i32(v: Option<&Value>, ptr: &str, default: i32) -> i32 {
    v.and_then(|x| x.pointer(ptr))
        .and_then(Value::as_i64)
        .map(|n| n as i32)
        .unwrap_or(default)
}

fn grade_from_score(passed: bool, score: i32) -> &'static str {
    if passed && score >= 95 {
        "S+ HALL_OF_FAME"
    } else if passed && score >= 88 {
        "A+ SHIP_READY"
    } else if passed && score >= 80 {
        "A STRONG_VERTICAL_SLICE"
    } else if passed && score >= 70 {
        "B NEEDS_LOOP_TUNING"
    } else {
        "C REWORK_REQUIRED"
    }
}

fn readiness_gate(passed: bool, score: i32, has_code: bool, ethics_clean: bool) -> &'static str {
    if !ethics_clean || score < 55 {
        "CONCEPT_REWORK"
    } else if !has_code {
        if passed && score >= 82 {
            "GREYBOX_READY"
        } else {
            "PREPRODUCTION_DRAFT"
        }
    } else if passed && score >= 90 {
        "GOLD_SHIP_READY"
    } else if passed && score >= 82 {
        "PLAYTEST_READY"
    } else if score >= 70 {
        "VERTICAL_SLICE_READY"
    } else {
        "GREYBOX_TUNING"
    }
}

/// Synthesizes the 8-Pillar Game Director Sweep unifying GDD Bible, Game Psychology, Engine
/// Code/Asset audit, and optional `heav3ns_pass` web/HUD design craft health.
pub fn synthesize_game_director_sweep(
    domain_slug: &str,
    genre_slug: &str,
    gdd_audit: Option<&Value>,
    engine_audit: Option<&Value>,
    design_health: Option<&Value>,
    blocking_findings: &[String],
) -> Value {
    let mut notes: Vec<String> = Vec::new();
    let mut impact_items: Vec<(i32, Value)> = Vec::new();

    let mut p_loops = score_i32(gdd_audit, "/scores/coreLoopAndPacing", 72);
    let mut p_psych = score_i32(gdd_audit, "/scores/gamePsychologyAndFlow", 72);
    let mut p_mda = score_i32(gdd_audit, "/scores/mdaAndPlayerFantasy", 72);
    let p_econ = score_i32(gdd_audit, "/scores/economyAndProgression", 80);
    let mut p_feel = score_i32(gdd_audit, "/scores/gameFeelAndThreeCs", 75);
    let mut p_ux = score_i32(gdd_audit, "/scores/uxErgonomicsAndNavigation", 75);
    let p_ethics = score_i32(gdd_audit, "/scores/ethicalPlayerRespect", 100);
    let mut p_prod = score_i32(gdd_audit, "/scores/productionAndVerticalSlice", 75);

    if let Some(gdd) = gdd_audit {
        if let Some(arr) = gdd["directorCritique"].as_array() {
            for c in arr.iter().filter_map(Value::as_str) {
                notes.push(c.to_string());
            }
        }
    } else if domain_slug == "design_bible" || domain_slug == "economy_liveops" || domain_slug == "tabletop_card" {
        p_loops = 45;
        p_mda = 45;
        p_psych = 45;
        notes.push("[P0 BLOCKER · GDD Bible] Missing design/game_design_bible.jsonb; run game_director_audit(action='scaffold_gdd') or ingest_markdown_gdd".to_string());
    } else {
        // Code-first workspace without GDD yet: warn cleanly without crashing
        p_mda = p_mda.min(72);
        p_psych = p_psych.min(74);
        notes.push("[P1 POLISH · Living GDD] No design/game_design_bible.jsonb found alongside game code; run scaffold_gdd to lock Pillars, Loops & Flow curve".to_string());
        impact_items.push((14, json!({
            "priority": "P1",
            "estimatedScoreGain": 14,
            "pillar": "mdaAndPlayerFantasy",
            "ownerBot": "game-director",
            "action": "Run game_director_audit(action='scaffold_gdd') to anchor Pillars, Anti-Pillars, MDA, and Flow Channel alongside playable code",
        })));
    }

    let has_code = engine_audit
        .and_then(|e| e["sourcesScanned"].as_u64())
        .is_some_and(|n| n > 0);
    if let Some(eng) = engine_audit {
        let ef = score_i32(Some(eng), "/scores/gameFeelCodeScore", 100);
        let ep = score_i32(Some(eng), "/scores/productionCodeScore", 100);
        let eu = score_i32(Some(eng), "/scores/uxCodeScore", 100);
        p_feel = ((p_feel + ef) / 2).clamp(0, 100);
        p_prod = ((p_prod + ep) / 2).clamp(0, 100);
        p_ux = ((p_ux + eu) / 2).clamp(0, 100);
        if let Some(arr) = eng["directorCritique"].as_array() {
            for c in arr.iter().filter_map(Value::as_str) {
                notes.push(c.to_string());
            }
        }
    }

    let mut design_craft_clean = true;
    if let Some(dh) = design_health {
        let files_scanned = dh.get("filesScanned").and_then(Value::as_u64).unwrap_or(0);
        if files_scanned > 0 {
            let d_score = dh.get("score").and_then(Value::as_i64).unwrap_or(100) as i32;
            let d_errors = dh.get("errorCount").and_then(Value::as_u64).unwrap_or(0);
            if d_errors > 0 {
                design_craft_clean = false;
                p_ux = p_ux.min(72);
                notes.push(format!(
                    "[P0 BLOCKER · HUD/Web Craft] heav3ns_pass detected {d_errors} blocking WCAG/UI error(s) (score {d_score}/100); run heav3ns_pass(action='check')"
                ));
            } else if d_score < 85 {
                p_ux = p_ux.min(d_score + 6);
                notes.push(format!(
                    "[P1 POLISH · HUD/Web Craft] heav3ns_pass design health is {d_score}/100; polish HUD contrast and typography"
                ));
            }
        }
    }

    for f in blocking_findings {
        p_prod -= 10;
        notes.insert(0, format!("[P0 BLOCKER · Game Director] {f}"));
        let owner = if f.contains("loop") || f.contains("physics") || f.contains("asset") {
            "code-architect"
        } else {
            "game-director"
        };
        impact_items.push((18, json!({
            "priority": "P0",
            "estimatedScoreGain": 18,
            "pillar": "productionAndVerticalSlice",
            "ownerBot": owner,
            "action": f,
        })));
    }

    let p_loops = p_loops.clamp(0, 100);
    let p_psych = p_psych.clamp(0, 100);
    let p_mda = p_mda.clamp(0, 100);
    let p_econ = p_econ.clamp(0, 100);
    let p_feel = p_feel.clamp(0, 100);
    let p_ux = p_ux.clamp(0, 100);
    let p_ethics = p_ethics.clamp(0, 100);
    let p_prod = p_prod.clamp(0, 100);

    // Populate highest-ROI remediation targets from weakest pillars (Lighthouse / Linear ergonomics)
    let pillar_specs = [
        ("coreLoopAndPacing", p_loops, "game-director", "Tighten 3-tier Micro/Meso/Macro loop closure & interesting decision tradeoffs"),
        ("gamePsychologyAndFlow", p_psych, "game-director", "Balance SDT drivers, smooth Flow Channel difficulty spikes, and complete 4-stage Kishōtenketsu onboarding"),
        ("mdaAndPlayerFantasy", p_mda, "game-director", "Sharpen High Concept Razor, 3–5 Pillars + >=2 Anti-Pillars, and MDA Mechanics->Dynamics->Aesthetics map"),
        ("economyAndProgression", p_econ, "looping-engineer", "Add repeatable currency sinks/soft-caps and verify 30-step Machinations stability via simulate_economy"),
        ("gameFeelAndThreeCs", p_feel, "code-architect", "Add fixed-timestep physics, input buffer (100-150ms), coyote time (80-120ms), hitstop & SFX juice"),
        ("uxErgonomicsAndNavigation", p_ux, "code-architect", "Enforce <=5 persistent HUD trackers, Esc Pause / Quick-Restart, action-mapped controls & colorblind-safe telegraphs"),
        ("ethicalPlayerRespect", p_ethics, "game-director", "Eliminate dark patterns, keep intrinsicRatio >= 0.50, and publish transparent RNG/pity rules"),
        ("productionAndVerticalSlice", p_prod, "project-manager", "Lock Vertical Slice exit criteria, Cut-First scope buffer, and resolve build/asset blockers"),
    ];
    for (name, val, owner, hint) in pillar_specs {
        if val < 90 {
            let gain = ((100 - val) / 3).max(3);
            impact_items.push((gain, json!({
                "priority": if val < 70 { "P0" } else if val < 85 { "P1" } else { "P2" },
                "estimatedScoreGain": gain,
                "pillar": name,
                "currentScore": val,
                "ownerBot": owner,
                "action": hint,
            })));
        }
    }
    impact_items.sort_by(|a, b| b.0.cmp(&a.0));
    let top_remediation: Vec<Value> = impact_items.into_iter().take(5).map(|(_, v)| v).collect();

    let mut overall = ((p_loops as f64 * 0.17)
        + (p_psych as f64 * 0.15)
        + (p_mda as f64 * 0.12)
        + (p_econ as f64 * 0.11)
        + (p_feel as f64 * 0.13)
        + (p_ux as f64 * 0.12)
        + (p_ethics as f64 * 0.10)
        + (p_prod as f64 * 0.10))
        .round() as i32;

    let ethics_clean = gdd_audit
        .and_then(|g| g.pointer("/psychologyAudit/ethics/clean"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if !blocking_findings.is_empty() {
        overall = overall.min(68);
    } else if !design_craft_clean {
        overall = overall.min(76);
    }
    let overall = overall.clamp(0, 100);
    let passed = blocking_findings.is_empty() && design_craft_clean;

    let grade = grade_from_score(passed, overall);
    let gate = readiness_gate(passed, overall, has_code, ethics_clean);
    let status_banner = format!(
        "[{grade} · {overall}/100 · {gate}] {domain_slug}/{genre_slug} — {} blocker(s) · Ethics {}",
        blocking_findings.len(),
        if ethics_clean { "CLEAN" } else { "BLOCKED" }
    );

    json!({
        "statusBanner": status_banner,
        "domain": domain_slug,
        "genre": genre_slug,
        "directorGrade": grade,
        "playtestReadinessGate": gate,
        "overallGameScore": overall,
        "pillars": {
            "coreLoopAndPacing": p_loops,
            "gamePsychologyAndFlow": p_psych,
            "mdaAndPlayerFantasy": p_mda,
            "economyAndProgression": p_econ,
            "gameFeelAndThreeCs": p_feel,
            "uxErgonomicsAndNavigation": p_ux,
            "ethicalPlayerRespect": p_ethics,
            "productionAndVerticalSlice": p_prod,
        },
        "topRemediationImpact": top_remediation,
        "designHealth": design_health.cloned().unwrap_or(Value::Null),
        "directorNotes": notes,
    })
}

/// Compares a baseline `before` Director Sweep against a post-iteration `after` sweep,
/// surfacing exact pillar deltas, overall score delta, gate progression, and non-regression verdict.
pub fn compare_director_sweeps(before: &Value, after: &Value) -> Value {
    let b_sweep = before.get("directorSweep").unwrap_or(before);
    let a_sweep = after.get("directorSweep").unwrap_or(after);

    let b_score = b_sweep["overallGameScore"].as_i64().unwrap_or(0);
    let a_score = a_sweep["overallGameScore"].as_i64().unwrap_or(0);
    let delta = a_score - b_score;

    let b_blockers = before.get("findings").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
    let a_blockers = after.get("findings").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);

    let mut pillar_deltas = serde_json::Map::new();
    for key in [
        "coreLoopAndPacing",
        "gamePsychologyAndFlow",
        "mdaAndPlayerFantasy",
        "economyAndProgression",
        "gameFeelAndThreeCs",
        "uxErgonomicsAndNavigation",
        "ethicalPlayerRespect",
        "productionAndVerticalSlice",
    ] {
        let bv = b_sweep.pointer(&format!("/pillars/{key}")).and_then(Value::as_i64).unwrap_or(0);
        let av = a_sweep.pointer(&format!("/pillars/{key}")).and_then(Value::as_i64).unwrap_or(0);
        pillar_deltas.insert(key.to_string(), json!({ "before": bv, "after": av, "delta": av - bv }));
    }

    let verdict = if a_blockers > b_blockers || delta < 0 {
        "REGRESSED"
    } else if delta > 0 || a_blockers < b_blockers {
        "IMPROVED"
    } else {
        "UNCHANGED"
    };

    json!({
        "action": "compare_sweeps",
        "verdict": verdict,
        "nonRegressionPassed": verdict != "REGRESSED",
        "overallScore": { "before": b_score, "after": a_score, "delta": delta },
        "blockingFindings": { "before": b_blockers, "after": a_blockers, "delta": (a_blockers as i64) - (b_blockers as i64) },
        "gradeTransition": {
            "before": b_sweep["directorGrade"].as_str().unwrap_or("UNKNOWN"),
            "after": a_sweep["directorGrade"].as_str().unwrap_or("UNKNOWN"),
        },
        "readinessTransition": {
            "before": b_sweep["playtestReadinessGate"].as_str().unwrap_or("UNKNOWN"),
            "after": a_sweep["playtestReadinessGate"].as_str().unwrap_or("UNKNOWN"),
        },
        "pillarDeltas": pillar_deltas,
    })
}
