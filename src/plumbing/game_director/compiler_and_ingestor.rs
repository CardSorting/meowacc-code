// [LAYER: PLUMBING]
//! Bidirectional Game Design Bible Scaffolder, Markdown Ingestor & Mermaid Blueprint Compiler.
//! - `scaffold_gdd_template(genre, title)` — instant genre-calibrated S+-ready starter GDD JSON
//! - `ingest_markdown_to_gdd(md, genre)` — zero-friction Markdown GDD -> structured JSON ingestor
//! - `compile_gdd_blueprint(gdd, genre)` — Mermaid loop + Machinations economy + ergonomics guide.
//!
//! Pure stateless logic, zero I/O.

use crate::plumbing::game_director::gdd_auditor::audit_gdd_bible;
use crate::plumbing::game_director::genre_factory::{GameGenreFactory, GameGenreProfile};
use serde_json::{json, Value};

/// Generates a complete, genre-calibrated, S+-ready starter `GameDesignBible` JSON template
/// with explicit directed loop graph transitions, cross-tier coupling, FTUE budget, combat
/// telegraph floors, spatial wayfinding landmarks, and ethical guardrails.
pub fn scaffold_gdd_template(explicit_genre: Option<&str>, title: Option<&str>) -> Value {
    let profile = GameGenreFactory::resolve(explicit_genre, &json!({}));
    let clean_title = title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Project Zenith Vertical Slice");
    let (mi_lo, mi_hi) = profile.micro_loop_sec();
    let (me_lo, me_hi) = profile.meso_loop_min();
    let (ma_lo, ma_hi) = profile.macro_loop_hr();

    json!({
        "meta": {
            "schemaVersion": "game_design_bible/v2",
            "title": clean_title,
            "genre": profile.genre_id(),
            "targetPlatform": "Desktop / Web / Controller-Ready",
            "targetFps": profile.target_fps(),
            "exemplars": profile.exemplars(),
        },
        "highConcept": {
            "razor": format!("A crisp {} built around {} with unmistakable player agency and zero fluff.", profile.display_name(), profile.primary_mda().join(" + ")),
            "targetAudience": format!("Players who love {}", profile.exemplars()),
        },
        "designPillars": [
            "Immediate 30-second kinetic mastery with legible cause-and-effect",
            "Meaningful risk-reward tradeoffs on every upgrade and route choice",
            "Respect for player time: zero dead-ends, instant retry, and honest progression"
        ],
        "antiPillars": [
            "Avoid pay_to_win power walls, fomo_coercion timers, or artificial energy gates",
            "No text-wall tutorials interrupting first-minute hands-on play"
        ],
        "mda": {
            "aesthetics": profile.primary_mda(),
            "mechanics": ["Core primary action verb", "Resource/cooldown risk-reward constraint", "Synergistic build/route modifier"],
            "dynamics": ["High-tempo tactical positioning & reading telegraphs", "Push-your-luck escalation vs. safe bank/extract decisions"]
        },
        "coreLoops": {
            "tierCoupling": "Micro wins generate energy/synergy shards that power Meso route pivots; Meso victories unlock Macro build archetypes & narrative arcs.",
            "micro": {
                "cadenceSeconds": [mi_lo, mi_hi],
                "closesLoop": true,
                "feedsTier": "meso",
                "feedbackSignal": "Crisp visual hitflash, directional audio transient, and clear state delta",
                "riskRewardTension": "Aggressive timing yields higher tempo/resources while exposing recovery window",
                "steps": [
                    { "id": "read", "stage": "Read", "action": "Assess threat/opportunity telegraph", "next": "commit" },
                    { "id": "commit", "stage": "Commit", "action": "Execute core verb with buffered precision", "next": "payoff" },
                    { "id": "payoff", "stage": "Payoff", "action": "Collect immediate kinetic feedback & loop into next beat", "next": "read" }
                ]
            },
            "meso": {
                "cadenceMinutes": [me_lo, me_hi],
                "closesLoop": true,
                "feedsTier": "macro",
                "feedbackSignal": "Encounter/room clear fanfare + meaningful upgrade/route fork",
                "riskRewardTension": "Choose higher-risk elite route for accelerated synergy vs. safe recovery",
                "steps": [
                    { "id": "enter", "stage": "Enter", "action": "Survey room/encounter stakes", "next": "escalate" },
                    { "id": "escalate", "stage": "Escalate", "action": "Chain micro-loops through rising intensity", "next": "pivot" },
                    { "id": "pivot", "stage": "Pivot", "action": "Draft upgrade, bank progress, and select next branch", "next": "enter" }
                ]
            },
            "macro": {
                "cadenceHours": [ma_lo, ma_hi],
                "closesLoop": true,
                "feedbackSignal": "Persistent hub/world evolution, new builds, and mastery ranks",
                "riskRewardTension": "Opt-in higher mastery tiers reward deeper systemic expression",
                "steps": [
                    { "id": "reflect", "stage": "Reflect", "action": "Review run/session telemetry & unlock new option", "next": "experiment" },
                    { "id": "experiment", "stage": "Experiment", "action": "Assemble fresh loadout/strategy", "next": "master" },
                    { "id": "master", "stage": "Master", "action": "Conquer escalated milestone & open next arc", "next": "reflect" }
                ]
            }
        },
        "interestingDecisions": [
            {
                "name": "Aggressive Tempo vs. Safe Recovery",
                "tradeoff": "Taking high-risk route accelerates build synergy but reduces healing margin",
                "hasDominantStrategy": false
            },
            {
                "name": "Immediate Power vs. Scaling Investment",
                "tradeoff": "Flat early power secures current act while scaling investment dominates late act",
                "hasDominantStrategy": false
            }
        ],
        "economy": {
            "currencies": if profile.requires_economy_sinks() {
                json!([
                    {
                        "id": "credits",
                        "startingBalance": 100,
                        "faucetPerCycle": 60,
                        "sinkPerCycle": 48,
                        "sinkPctOfBalance": 0.04,
                        "costGrowthRate": 1.18,
                        "faucetGrowthRate": 1.10,
                        "hasRepeatableSink": true,
                        "firstUnlockCost": 120,
                        "softCap": 5000
                    }
                ])
            } else {
                json!([])
            },
            "converters": []
        },
        "threeCs": {
            "character": "Snappy responsive silhouette with zero input-lag inertia traps",
            "camera": "Smooth damped lookahead framing with clear focal readability",
            "controls": "Action-mapped keyboard + mouse + gamepad parity with instant Esc pause",
            "feelBudgets": {
                "inputBufferMs": 120,
                "coyoteTimeMs": 100,
                "hitstopMs": 45,
                "telegraphWindowMs": 320
            }
        },
        "combat": {
            "ttkModel": {
                "playerHp": 100,
                "playerArmor": 20,
                "playerDps": 28,
                "enemyHp": 110,
                "enemyArmor": 10,
                "enemyHitDamage": 22,
                "enemyDps": 14,
                "bossHp": 1800
            },
            "attacks": [
                { "name": "Light Sweep", "telegraphMs": 320 },
                { "name": "Heavy Cleave", "telegraphMs": 550 }
            ],
            "archetypes": [
                { "name": "Vanguard", "counteredBy": ["Mobility", "Armor Piercing"] },
                { "name": "Skirmisher", "counteredBy": ["Area Control", "Counter Parry"] }
            ]
        },
        "narrative": {
            "ludoNarrativeHarmony": "Every retry canonically advances world knowledge and NPC bonds (Hades/Outer Wilds ethos)",
            "environmentalStorytelling": "Diegetic architectural scars, relics, and lighting tell zone history without exposition dumps",
            "maxUnskippableCutsceneSec": 15
        },
        "levelDesign": {
            "landmarks": ["Tall central spire visible from every entry room (Disney/BotW Weenie)"],
            "lightingLeads": "Warm amber lanterns guide main progression; cool indigo marks optional risk vaults",
            "shortcuts": ["One-way elevation gates unlock loopbacks to hub/save points after each wing"]
        },
        "psychology": {
            "sdt": {
                "autonomy": "Player chooses routes, build synergies, and optional mastery challenges",
                "competence": "Readable telegraphs, deterministic rules, and clear improvement feedback",
                "relatedness": "Memorable world/NPC reactions and shareable seed/build codes"
            },
            "ftue": {
                "timeToFirstControlSec": 12,
                "timeToFirstPayoffSec": 45,
                "introModalCount": 0,
                "respawnRunbackSec": 1.5
            },
            "motivationProfile": {
                "primaryClusters": ["mastery", "immersion", "creativity"]
            },
            "flowChannel": {
                "phases": [
                    { "name": "Intro Safe Room", "difficulty": 2.0, "expectedSkill": 2.0, "safeOnboarding": true },
                    { "name": "Escalation", "difficulty": 4.2, "expectedSkill": 3.8, "safeOnboarding": false },
                    { "name": "Breather Campfire", "difficulty": 2.5, "expectedSkill": 4.5, "isBreather": true },
                    { "name": "Mechanic Twist", "difficulty": 5.5, "expectedSkill": 5.5, "safeOnboarding": false },
                    { "name": "Climax Mastery", "difficulty": 7.8, "expectedSkill": 7.4, "safeOnboarding": false }
                ]
            },
            "kishotenketsu": {
                "introduce": "Zero-death safe space demonstrating primary verb with visual signifier",
                "develop": "Combine primary verb with moving hazard at forgiving spacing",
                "twist": "Invert timing or pair two learned mechanics in a surprise encounter",
                "resolve": "Celebratory mastery sequence rewarding expressive execution"
            },
            "peakEnd": "End every meso-session on a rewarding climax beat followed by a clean save/hub boundary",
            "zeigarnikHook": "Surface 1–2 player-chosen curiosity pins (rumor log / next unlock silhouette) with zero guilt",
            "reinforcement": {
                "schedule": "Variable-ratio synergy discoveries anchored by fixed-ratio milestone guarantees",
                "intrinsicRatio": 0.80,
                "badLuckProtection": "Hard pity / weighted anti-duplicate deck ensures fair progression",
                "darkPatterns": []
            }
        },
        "uxErgonomics": {
            "persistentHudElements": 4,
            "maxTutorialMechanicsPerBeat": 2,
            "maxMenuDepth": 2,
            "clicksFromBootToPlay": 1,
            "minFontSizePx": 18,
            "inputGlyphAutoSwap": true,
            "reducedMotionToggle": true,
            "contextualDeltaTooltips": true,
            "audioMixBuses": ["Master", "Music", "SFX", "Voice"],
            "colorblindSafeTelegraphs": true,
            "remappableInputs": true,
            "navigationPatterns": [
                "Esc/Start instant Pause & Settings overlay",
                "M instant Map / Rumor Log toggle",
                "Tab/I Inventory & Synergy Tooltip Inspector",
                "R/Hold instant Quick-Restart with zero unskippable splash",
                "Gamepad & Keyboard simultaneous focus parity"
            ]
        },
        "production": {
            "verticalSlice": "10-minute playable vertical slice proving core 30s loop, 3Cs feel, 1 Kishōtenketsu arc, and blind playtest telemetry",
            "scopeTiers": {
                "mustHave": ["Core 30s loop", "3Cs & hitstop feel", "1 full Kishōtenketsu biome", "Pause/Settings/Accessibility"],
                "shouldHave": ["2nd biome twist", "Audio stems & dynamic mix", "Leaderboard/seed sharing"],
                "cutFirst": ["Extra cosmetic skins", "Photo mode", "Additional side minigames"]
            }
        }
    })
}

/// Parses a human-written Markdown `GDD.md` into a normalized `GameDesignBible` JSON skeleton
/// while preserving pillars, anti-pillars, loops, and metadata headings cleanly.
pub fn ingest_markdown_to_gdd(md: &str, explicit_genre: Option<&str>) -> Value {
    let mut title = "Imported Game Design Bible".to_string();
    let mut razor = String::new();
    let mut pillars: Vec<String> = Vec::new();
    let mut anti_pillars: Vec<String> = Vec::new();
    let mut micro_steps: Vec<Value> = Vec::new();
    let mut section = String::new();

    for raw_line in md.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(h1) = line.strip_prefix("# ") {
            if title == "Imported Game Design Bible" {
                title = h1.trim().to_string();
            }
            continue;
        }
        if let Some(h2) = line.strip_prefix("## ").or_else(|| line.strip_prefix("### ")) {
            section = h2.trim().to_ascii_lowercase();
            continue;
        }
        let bullet = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .map(str::trim);
        if section.contains("anti-pillar") || section.contains("non-goal") {
            if let Some(b) = bullet {
                anti_pillars.push(b.to_string());
            }
        } else if section.contains("pillar") {
            if let Some(b) = bullet {
                pillars.push(b.to_string());
            }
        } else if section.contains("micro") || section.contains("core loop") {
            if let Some(b) = bullet {
                micro_steps.push(json!({ "stage": format!("Step {}", micro_steps.len() + 1), "action": b }));
            }
        } else if (section.contains("razor") || section.contains("high concept") || section.contains("hook"))
            && razor.is_empty()
        {
            razor = bullet.unwrap_or(line).to_string();
        }
    }

    let mut base = scaffold_gdd_template(explicit_genre, Some(&title));
    if !razor.is_empty() {
        base["highConcept"]["razor"] = json!(razor);
    }
    if !pillars.is_empty() {
        base["designPillars"] = json!(pillars);
    }
    if !anti_pillars.is_empty() {
        base["antiPillars"] = json!(anti_pillars);
    }
    if micro_steps.len() >= 3 {
        base["coreLoops"]["micro"]["steps"] = json!(micro_steps);
    }
    base
}

/// Compiles a structured production blueprint with Mermaid loop & Machinations economy diagrams.
pub fn compile_gdd_blueprint(gdd: &Value, explicit_genre: Option<&str>) -> Value {
    let profile = GameGenreFactory::resolve(explicit_genre, gdd);
    let audit = audit_gdd_bible(gdd, explicit_genre, true);
    let title = audit["title"].as_str().unwrap_or("Game Design Bible");

    let mut loop_mermaid = String::from("flowchart LR\n");
    if let Some(steps) = gdd.pointer("/coreLoops/micro/steps").and_then(Value::as_array) {
        let len = steps.len();
        for (i, st) in steps.iter().enumerate() {
            let lbl = st.get("stage").or_else(|| st.get("action")).and_then(Value::as_str).unwrap_or("Step");
            let next = (i + 1) % len.max(1);
            loop_mermaid.push_str(&format!("  M{i}[\"{}\"] --> M{next}\n", lbl.replace('"', "'")));
        }
    } else {
        loop_mermaid.push_str("  M0[\"Read\"] --> M1[\"Commit\"] --> M2[\"Payoff\"] --> M0\n");
    }

    let mut econ_mermaid = String::from("flowchart LR\n");
    if let Some(curs) = audit.pointer("/economySimulation/currencies").and_then(Value::as_array) {
        for (i, c) in curs.iter().enumerate() {
            let name = c["currency"].as_str().unwrap_or("currency");
            let f = c["faucetPerCycle"].as_f64().unwrap_or(0.0);
            let s = c["sinkPerCycle"].as_f64().unwrap_or(0.0);
            econ_mermaid.push_str(&format!(
                "  F{i}[\"Faucet +{f}\"] --> P{i}((\"{name}\")) --> S{i}[\"Sink -{s}\"]\n"
            ));
        }
    }

    json!({
        "action": "compile_gdd_blueprint",
        "title": title,
        "genre": profile.genre_id(),
        "exemplars": profile.exemplars(),
        "loopMermaid": loop_mermaid,
        "economyMermaid": econ_mermaid,
        "auditSummary": {
            "passed": audit["passed"],
            "scores": audit["scores"],
        },
        "ergonomicsGuide": profile.ergonomics_guide(),
    })
}

/// Exports a clean, GitHub/Notion-ready Markdown `GDD.md` with embedded Mermaid flow diagrams,
/// 8-pillar scorecard table, and ergonomic standards (completing bidirectional MD <-> JSON <-> HTML).
pub fn compile_gdd_markdown(gdd: &Value, explicit_genre: Option<&str>) -> String {
    let bp = compile_gdd_blueprint(gdd, explicit_genre);
    let title = bp["title"].as_str().unwrap_or("Game Design Bible");
    let genre = bp["genre"].as_str().unwrap_or("roguelike_action");
    let razor = gdd.pointer("/highConcept/razor").and_then(Value::as_str).unwrap_or("");
    let mut md = format!("# {title}\n\n> **Genre:** `{genre}` · **Exemplars:** {}\n\n## High Concept Razor\n{razor}\n\n## Design Pillars\n", bp["exemplars"].as_str().unwrap_or(""));
    if let Some(arr) = gdd.get("designPillars").and_then(Value::as_array) {
        for p in arr.iter().filter_map(Value::as_str) {
            md.push_str(&format!("- {p}\n"));
        }
    }
    md.push_str("\n## Anti-Pillars (Explicit Non-Goals)\n");
    if let Some(arr) = gdd.get("antiPillars").and_then(Value::as_array) {
        for p in arr.iter().filter_map(Value::as_str) {
            md.push_str(&format!("- {p}\n"));
        }
    }
    md.push_str(&format!(
        "\n## Core Micro-Loop Flow\n```mermaid\n{}```\n\n## Machinations Economy Flow\n```mermaid\n{}```\n\n## 8-Pillar Audit Summary\n| Pillar | Score |\n|---|---|\n",
        bp["loopMermaid"].as_str().unwrap_or(""),
        bp["economyMermaid"].as_str().unwrap_or(""),
    ));
    if let Some(scores) = bp.pointer("/auditSummary/scores").and_then(Value::as_object) {
        for (k, v) in scores {
            md.push_str(&format!("| `{k}` | {}/100 |\n", v.as_i64().unwrap_or(0)));
        }
    }
    md.push_str(&format!("\n## Navigation & Ergonomics Standard\n{}\n", bp["ergonomicsGuide"].as_str().unwrap_or("")));
    md
}
