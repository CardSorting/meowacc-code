// [LAYER: CORE]
//! Comprehensive unit & adversarial verification tests for the contained `game-director`
//! subsystem (`GameDirectorAuditorFactory`, 8-pillar sweeps, psychology dark-pattern guardrails,
//! 30-step Machinations economy simulator, real Web/Godot code auditing, bridge lock & Round-0 pins).

use crate::core::game_director::{dispatch_game_director_tool, dispatch_game_director_tool_with_bridge};
use crate::domain::interfaces::{IJobQueue, IProjectContextBridge};
use crate::domain::types::bot_types::{bot_headless_queue_name, BotHierarchyTier, BotJobPayload, BotProfile};
use crate::domain::types::context_bridge_ledger_types::KnowledgeStatus;
use crate::plumbing::hash_and_math::now_ms;
use meow_joy::plumbing::jsonb::{encode_jsonb_document, is_jsonb_magic};
use serde_json::json;
use std::fs;
use std::sync::Arc;

fn write_gdd_jsonb(path: &std::path::Path, val: &serde_json::Value) {
    let (bytes, _) = encode_jsonb_document(val).expect("encode GLXB jsonb");
    assert!(is_jsonb_magic(&bytes), "must emit valid GLXB JSONB magic header");
    fs::write(path, bytes).unwrap();
}

#[test]
fn game_director_scaffolds_audits_8_pillars_compiles_html_and_explains_concepts() {
    let dir = std::env::temp_dir().join(format!("heav3ns_game_dir_zenith_{}", now_ms()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("design")).unwrap();

    // 1. Quickstart & concept reference ergonomics
    let (qs, err) = dispatch_game_director_tool(&json!({"action": "quickstart"}), &dir).unwrap();
    assert!(!err);
    assert!(qs["navigationMenu"]["1_discover"].is_array());
    let (concepts, _) = dispatch_game_director_tool(&json!({"action": "explain_concept", "query": "kishotenketsu"}), &dir).unwrap();
    assert!(!concepts["concepts"].as_array().unwrap().is_empty());
    let (genres, _) = dispatch_game_director_tool(&json!({"action": "search_genres", "query": "deckbuilder"}), &dir).unwrap();
    assert_eq!(genres["genres"][0]["genre"], json!("roguelike_deckbuilder"));

    // 2. Scaffold genre-calibrated GDD -> write -> full 8-pillar Director Sweep passes at S+/A+
    let (scaf, _) = dispatch_game_director_tool(
        &json!({"action": "scaffold_gdd", "genre": "roguelike_action", "title": "Aether Blade"}),
        &dir,
    )
    .unwrap();
    assert_eq!(scaf["baselineAuditPassed"], json!(true));
    write_gdd_jsonb(&dir.join("design/game_design_bible.jsonb"), &scaf["gdd"]);

    let (sweep, _) = dispatch_game_director_tool(&json!({"action": "director_sweep"}), &dir).unwrap();
    assert_eq!(sweep["domain"], json!("design_bible"));
    assert_eq!(sweep["passed"], json!(true), "got: {sweep}");
    assert!(sweep["directorSweep"]["overallGameScore"].as_i64().unwrap() >= 90);
    assert_eq!(sweep["directorSweep"]["playtestReadinessGate"], json!("GREYBOX_READY"));
    assert!(sweep["directorSweep"]["pillars"]["coreLoopAndPacing"].as_i64().is_some());
    assert!(sweep["directorSweep"]["pillars"]["ethicalPlayerRespect"].as_i64() == Some(100));
    assert!(sweep["nextActions"].as_array().is_some_and(|a| !a.is_empty()));

    // 3. Compile interactive Notion/Linear-style HTML5 Command Center Dashboard & Mermaid blueprint
    let (bp, _) = dispatch_game_director_tool(&json!({"action": "compile_gdd_blueprint"}), &dir).unwrap();
    assert!(bp["loopMermaid"].as_str().unwrap().contains("flowchart LR"));
    let (html_out, _) = dispatch_game_director_tool(&json!({"action": "compile_gdd_html"}), &dir).unwrap();
    let html = html_out["html"].as_str().unwrap();
    assert!(html.contains("Aether Blade") && html.contains("⌘K") && html.contains("FLOW CHANNEL") && html.contains("Triage Board"));
    assert!(sweep["directorSweep"]["statusBanner"].as_str().unwrap().contains("Aether Blade") || sweep["directorSweep"]["statusBanner"].as_str().unwrap().contains("roguelike_action"));
    assert!(sweep["breadcrumbs"]["currentStage"].is_string());

    // 4. Context-aware dark-pattern check: scaffolded GDD mentions "Avoid pay_to_win, fomo_coercion" inside antiPillars and MUST pass cleanly!
    assert_eq!(sweep["gddAudit"]["psychologyAudit"]["ethics"]["clean"], json!(true));

    // 5. Generate Blind Playtest Plan & Combat/Spatial Audit
    let (pt, _) = dispatch_game_director_tool(&json!({"action": "generate_playtest_plan"}), &dir).unwrap();
    assert!(pt["observerGoldenRules"].as_array().unwrap().len() >= 3);
    assert!(pt["postSessionMicroSurvey"].as_array().unwrap().len() == 5);
    let (cs, _) = dispatch_game_director_tool(&json!({"action": "audit_combat_spatial"}), &dir).unwrap();
    assert_eq!(cs["passed"], json!(true));

    // 6. Exact RNG & Soft/Hard Pity math (unbounded 0.6% -> predatory; 74/90 pity -> transparent fair)
    let (rng_bad, _) = dispatch_game_director_tool(&json!({"action": "simulate_rng_pity", "base_rate": 0.006, "pulls": 50}), &dir).unwrap();
    assert_eq!(rng_bad["fairnessVerdict"], json!("PREDATORY_UNBOUNDED_RNG"));
    assert_eq!(rng_bad["passed"], json!(false));
    let (rng_ok, _) = dispatch_game_director_tool(&json!({"action": "simulate_rng_pity", "base_rate": 0.006, "pulls": 90, "soft_pity_start": 74, "hard_pity": 90}), &dir).unwrap();
    assert_eq!(rng_ok["fairnessVerdict"], json!("TRANSPARENT_FAIR"));
    assert_eq!(rng_ok["passed"], json!(true));
    assert!(rng_ok["withPityStats"]["expectedPulls"].as_f64().unwrap() < 70.0);

    // 7. Levenshtein "Did you mean...?" ergonomic error recovery
    let typo_act = dispatch_game_director_tool(&json!({"action": "director_swep"}), &dir).unwrap_err();
    assert!(typo_act.contains("Did you mean action='director_sweep'"), "got: {typo_act}");
    let typo_dom = dispatch_game_director_tool(&json!({"action": "director_sweep", "domain": "web_gam"}), &dir).unwrap_err();
    assert!(typo_dom.contains("Did you mean 'web_game'"), "got: {typo_dom}");

    // 8. Markdown GDD ingestion
    fs::write(
        dir.join("GDD.md"),
        "# Iron Drift\n## High Concept\nTactical mech deckbuilder on shifting train tracks.\n## Pillars\n- Kinetic train positioning\n- Crisp enemy intent telegraphs\n- Zero wasted turns\n## Anti-Pillars\n- No grindy XP walls\n- No hidden RNG\n",
    )
    .unwrap();
    let (ing, _) = dispatch_game_director_tool(&json!({"action": "ingest_markdown_gdd", "path": "GDD.md", "genre": "roguelike_deckbuilder"}), &dir).unwrap();
    assert_eq!(ing["gdd"]["meta"]["title"], json!("Iron Drift"));
    assert_eq!(ing["audit"]["passed"], json!(true));

    // 5. Path traversal confinement guard
    assert!(dispatch_game_director_tool(&json!({"action": "audit_gdd", "path": "../secret.json"}), &dir).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn game_director_catches_dark_patterns_flow_spikes_economy_hyperinflation_and_compares_sweeps() {
    let dir = std::env::temp_dir().join(format!("heav3ns_game_dir_adv_{}", now_ms()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("design")).unwrap();

    // Predatory & mathematically broken GDD must trigger P0 blockers across psychology, flow, and economy!
    let broken_gdd = json!({
        "meta": { "title": "Predatory Clicker", "genre": "gacha_liveops_rpg" },
        "highConcept": { "razor": "Spend gems to bypass timers." },
        "designPillars": ["Infinite power"],
        "antiPillars": [],
        "mda": { "aesthetics": ["challenge"], "mechanics": ["timer"], "dynamics": ["wait"] },
        "coreLoops": {
            "micro": { "steps": [{ "stage": "Tap" }], "closesLoop": false }
        },
        "economy": {
            "currencies": [
                { "id": "gold", "startingBalance": 0, "faucetPerCycle": 500, "sinkPerCycle": 10, "hasRepeatableSink": false }
            ]
        },
        "psychology": {
            "sdt": { "competence": "buy power" },
            "flowChannel": {
                "phases": [
                    { "name": "Start", "difficulty": 1.0 },
                    { "name": "Paywall Cliff", "difficulty": 9.0 }
                ]
            },
            "reinforcement": {
                "intrinsicRatio": 0.20,
                "darkPatterns": ["fomo_coercion", "pay_to_win"]
            }
        },
        "uxErgonomics": { "persistentHudElements": 11, "maxTutorialMechanicsPerBeat": 7 }
    });
    write_gdd_jsonb(&dir.join("design/game_design_bible.jsonb"), &broken_gdd);

    let (before_sweep, _) = dispatch_game_director_tool(&json!({"action": "director_sweep"}), &dir).unwrap();
    assert_eq!(before_sweep["domain"], json!("economy_liveops"));
    assert_eq!(before_sweep["passed"], json!(false));
    assert_eq!(before_sweep["directorSweep"]["playtestReadinessGate"], json!("CONCEPT_REWORK"));
    let findings = before_sweep["findings"].as_array().unwrap();
    assert!(findings.iter().any(|f| f.as_str().unwrap().contains("hyperinflation")));
    assert!(findings.iter().any(|f| f.as_str().unwrap().contains("Anxiety Spike")));
    assert!(findings.iter().any(|f| f.as_str().unwrap().contains("Ethical Player Respect")));
    assert!(findings.iter().any(|f| f.as_str().unwrap().contains("cognitive overload")));

    // Direct 30-step Machinations simulation catches hyperinflation cleanly
    let (sim, _) = dispatch_game_director_tool(&json!({"action": "simulate_economy", "steps": 30}), &dir).unwrap();
    assert_eq!(sim["passed"], json!(false));
    assert_eq!(sim["currencies"][0]["hyperinflationRisk"], json!(true));

    // Upgrade to clean GDD and verify compare_sweeps reports IMPROVED!
    let (clean, _) = dispatch_game_director_tool(&json!({"action": "scaffold_gdd", "genre": "gacha_liveops_rpg", "title": "Fair Tactics"}), &dir).unwrap();
    write_gdd_jsonb(&dir.join("design/game_design_bible.jsonb"), &clean["gdd"]);
    let (cmp, _) = dispatch_game_director_tool(&json!({"action": "compare_sweeps", "before": before_sweep}), &dir).unwrap();
    assert_eq!(cmp["verdict"], json!("IMPROVED"));
    assert_eq!(cmp["nonRegressionPassed"], json!(true));
    assert!(cmp["overallScore"]["delta"].as_i64().unwrap() > 15);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn game_director_isolates_web_engine_tabletop_reconciles_bridge_and_pins_round0_tools() {
    let base = std::env::temp_dir().join(format!("heav3ns_game_iso_{}", now_ms()));
    let _ = fs::remove_dir_all(&base);

    // 1. WebGame workspace: catches missing delta-time in requestAnimationFrame loop!
    let web_dir = base.join("web_game");
    fs::create_dir_all(web_dir.join("src")).unwrap();
    fs::write(web_dir.join("index.html"), "<!doctype html><html><body><main><canvas id='c'></canvas></main></body></html>").unwrap();
    fs::write(web_dir.join("src/main.ts"), "function loop() { player.x += 5; requestAnimationFrame(loop); }").unwrap();
    let (web_bad, _) = dispatch_game_director_tool(&json!({"action": "director_sweep"}), &web_dir).unwrap();
    assert_eq!(web_bad["domain"], json!("web_game"));
    assert_eq!(web_bad["passed"], json!(false), "frame-rate-dependent loop must block");

    // Fix with fixed-timestep + pause + restart + hitstop + audio
    fs::write(
        web_dir.join("src/main.ts"),
        "const fixed_dt=1/60; let accumulator=0; function loop(dt:number){ accumulator+=dt; if(isPaused) return; hitstop(); playSfx(); restart(); requestAnimationFrame(loop); }",
    )
    .unwrap();
    let (web_ok, _) = dispatch_game_director_tool(&json!({"action": "director_sweep"}), &web_dir).unwrap();
    assert_eq!(web_ok["passed"], json!(true), "got: {web_ok}");

    // 2. EngineNative Godot workspace auto-detection
    let gd_dir = base.join("godot_proj");
    fs::create_dir_all(gd_dir.join("scripts")).unwrap();
    fs::write(gd_dir.join("project.godot"), "[application]\nconfig/name=\"Neon Dash\"\n").unwrap();
    fs::write(gd_dir.join("scripts/player.gd"), "func _physics_process(delta):\n\tif Input.is_action_pressed('pause'): pass\n").unwrap();
    let (gd_res, _) = dispatch_game_director_tool(&json!({"action": "director_sweep"}), &gd_dir).unwrap();
    assert_eq!(gd_res["domain"], json!("engine_native"));
    assert_eq!(gd_res["detectedEngine"], json!("godot"));
    assert_eq!(gd_res["passed"], json!(true), "got: {gd_res}");

    // 3. TabletopAndCard workspace: zero false 60fps blockers
    let tt_dir = base.join("tabletop");
    fs::create_dir_all(tt_dir.join("design")).unwrap();
    let (tt_scaf, _) = dispatch_game_director_tool(&json!({"action": "scaffold_gdd", "genre": "tabletop_card_battler", "title": "Guilds of Brass"}), &tt_dir).unwrap();
    write_gdd_jsonb(&tt_dir.join("design/game_design_bible.jsonb"), &tt_scaf["gdd"]);
    let (tt_res, _) = dispatch_game_director_tool(&json!({"action": "director_sweep"}), &tt_dir).unwrap();
    assert_eq!(tt_res["domain"], json!("tabletop_card"));
    assert_eq!(tt_res["passed"], json!(true), "got: {tt_res}");
    assert!(tt_res.get("engineAudit").is_none(), "tabletop sweep must not run engine code audit");

    // 4. ProjectContextBridge isolation (`direct:*` untouched, `project:*` locks `game:domain`)
    let bridge: Arc<dyn IProjectContextBridge> = Arc::new(
        crate::infrastructure::project_context_bridge::FileProjectContextBridge::open_for_workspace(&tt_dir, None),
    );
    let (priv_out, _) = dispatch_game_director_tool_with_bridge(&json!({"action": "director_sweep"}), &tt_dir, Some(&bridge), Some("direct:chat-1")).unwrap();
    assert!(priv_out.get("bridgeReconciled").is_none());

    let (proj_out, _) = dispatch_game_director_tool_with_bridge(&json!({"action": "director_sweep"}), &tt_dir, Some(&bridge), Some("project:brass-tcg")).unwrap();
    assert_eq!(proj_out["bridgeReconciled"]["domainLocked"], json!("tabletop_card"));
    let snap = bridge.snapshot_for_project("brass-tcg");
    assert!(snap.knowledge_entries.iter().any(|e| e.fact_key == "game:domain" && e.status == KnowledgeStatus::Active && e.value == "tabletop_card"));

    // Even if index.html appears later, locked bridge domain prevents domain drift!
    fs::write(tt_dir.join("index.html"), "<!doctype html><html></html>").unwrap();
    let (locked, _) = dispatch_game_director_tool_with_bridge(&json!({"action": "director_sweep"}), &tt_dir, Some(&bridge), Some("project:brass-tcg")).unwrap();
    assert_eq!(locked["domain"], json!("tabletop_card"));

    // 5. Built-in `game-director` roster entry, Round-0 tool pinning, and review-bot exemption
    let roster = BotProfile::default_roster(1);
    assert!(roster.iter().any(|b| b.id == "game-director"));
    let mem = Arc::new(std::sync::Mutex::new(crate::domain::memory::MemoryStore::new()));
    let reg = crate::core::tool_registry::ToolRegistry::new(mem);
    reg.pin_tools_for_bot("game-director", BotHierarchyTier::Specialist);
    let active: Vec<String> = reg
        .current_active_tool_schemas(false)
        .into_iter()
        .filter_map(|s| s["function"]["name"].as_str().map(String::from))
        .collect();
    assert!(active.iter().any(|n| n == "game_director_audit"));
    assert!(active.iter().any(|n| n == "heav3ns_pass"));

    let queue = crate::infrastructure::broccoli_queue::BroccoliJobQueue::in_memory(
        crate::domain::types::queue_types::QueuePolicy::default(),
    );
    let writer = BotJobPayload {
        bot_id: "code-architect".to_string(),
        title: "Build core loop".to_string(),
        mission_id: Some("M-GAME".to_string()),
        owned_files: vec!["src/game/core_loop.ts".to_string()],
        coalesce_fingerprint: Some("fp-w".to_string()),
        ..Default::default()
    };
    queue
        .add(&bot_headless_queue_name("code-architect"), serde_json::to_value(&writer).unwrap(), crate::domain::types::queue_types::QueueJobOptions::default())
        .unwrap();
    let reviewer = BotJobPayload {
        bot_id: "game-director".to_string(),
        title: "Game Director Sweep".to_string(),
        mission_id: Some("M-GAME".to_string()),
        owned_files: vec!["src/game/core_loop.ts".to_string()],
        coalesce_fingerprint: Some("fp-gd".to_string()),
        ..Default::default()
    };
    let review_dup = crate::core::session_settlement_bridge::find_settled_or_live_duplicate(
        &queue, &bot_headless_queue_name("game-director"), &reviewer, "fp-gd",
    );
    assert!(review_dup.is_none(), "game-director review must not be blocked by writer claim");

    // 6. 5-Wave Swarm Planner zero-overlap verification
    let (swarm, _) = dispatch_game_director_tool(&json!({"action": "plan_game_swarm", "genre": "roguelike_action"}), &tt_dir).unwrap();
    assert_eq!(swarm["zeroOverlapGuaranteed"], json!(true));
    assert_eq!(swarm["waves"].as_array().unwrap().len(), 5);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn game_director_catches_loop_dead_ends_pacing_cliffs_unfair_telegraphs_and_ftue_bloat() {
    let dir = std::env::temp_dir().join(format!("heav3ns_game_pass2_adv_{}", now_ms()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let adv_gdd = json!({
        "meta": { "title": "Cliff Walker", "genre": "soulslike_action_rpg" },
        "highConcept": { "razor": "High-stakes combat with broken math." },
        "designPillars": ["Tight combat", "Exploration", "Tension"],
        "antiPillars": ["Avoid pay_to_win and fomo_coercion"],
        "mda": { "aesthetics": ["challenge"], "mechanics": ["dodge"], "dynamics": ["spacing"] },
        "coreLoops": {
            "micro": {
                "closesLoop": true,
                "feedbackSignal": "hitflash",
                "riskRewardTension": "stamina",
                "steps": [
                    { "id": "scout", "next": "strike" },
                    { "id": "strike", "next": "dead_end" },
                    { "id": "dead_end", "next": [] },
                    { "id": "orphan_room", "next": "scout" }
                ]
            },
            "meso": { "steps": [{"id":"a"},{"id":"b"},{"id":"c"}], "closesLoop": true, "feedbackSignal": "ok", "riskRewardTension": "ok" },
            "macro": { "steps": [{"id":"a"},{"id":"b"},{"id":"c"}], "closesLoop": true, "feedbackSignal": "ok", "riskRewardTension": "ok" }
        },
        "economy": {
            "currencies": [
                { "id": "souls", "startingBalance": 0, "faucetPerCycle": 100, "sinkPerCycle": 80, "costGrowthRate": 4.0, "faucetGrowthRate": 1.0, "hasRepeatableSink": true, "firstUnlockCost": 100 }
            ],
            "converters": [
                { "from": "souls", "to": "missing_gems" }
            ]
        },
        "threeCs": {
            "character": "heavy", "camera": "lock-on", "controls": "gamepad",
            "feelBudgets": { "inputBufferMs": 120, "hitstopMs": 50, "telegraphWindowMs": 120 }
        },
        "combat": {
            "attacks": [{ "name": "Instant Jab", "telegraphMs": 110 }],
            "archetypes": [{ "name": "GodModeTank", "counteredBy": [] }]
        },
        "psychology": {
            "sdt": { "autonomy": "builds", "competence": "parry", "relatedness": "messages" },
            "ftue": { "timeToFirstControlSec": 95, "introModalCount": 5, "respawnRunbackSec": 45 },
            "flowChannel": { "phases": [{ "difficulty": 3.0 }, { "difficulty": 4.0 }, { "difficulty": 2.5 }, { "difficulty": 5.5 }] },
            "kishotenketsu": { "introduce": "a", "develop": "b", "twist": "c", "resolve": "d" },
            "peakEnd": "bonfire",
            "zeigarnikHook": "locked door"
        },
        "uxErgonomics": { "persistentHudElements": 4, "maxTutorialMechanicsPerBeat": 2, "colorblindSafeTelegraphs": true, "remappableInputs": true, "navigationPatterns": ["Esc Pause"] }
    });

    let (res, _) = dispatch_game_director_tool(&json!({"action": "audit_gdd", "gdd": adv_gdd}), &dir).unwrap();
    assert_eq!(res["passed"], json!(false));
    let findings = res["findings"].as_array().unwrap();
    assert!(findings.iter().any(|f| f.as_str().unwrap().contains("dead-end sink")));
    assert!(findings.iter().any(|f| f.as_str().unwrap().contains("unreachable orphan")));
    assert!(findings.iter().any(|f| f.as_str().unwrap().contains("Progression Pacing Cliff")));
    assert!(findings.iter().any(|f| f.as_str().unwrap().contains("missing_gems")));
    assert!(findings.iter().any(|f| f.as_str().unwrap().contains("200ms human visual reaction floor")));
    assert!(findings.iter().any(|f| f.as_str().unwrap().contains("FTUE Time-To-First-Control")));
    // Anti-pillar mentioning "Avoid pay_to_win and fomo_coercion" MUST stay ethically clean!
    assert_eq!(res["psychologyAudit"]["ethics"]["clean"], json!(true));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn game_director_pass3_cohort_stress_ttk_matrix_ergonomics_summary_view_and_bidirectional_md() {
    let dir = std::env::temp_dir().join(format!("heav3ns_game_pass3_pinnacle_{}", now_ms()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("design")).unwrap();

    // 1. Scaffolded S+ GDD -> write -> verify `view='summary'`, `compile_gdd_markdown`, HTML Command Palette & Scrollspy
    let (scaf, _) = dispatch_game_director_tool(
        &json!({"action": "scaffold_gdd", "genre": "roguelike_action", "title": "Solaris Rift"}),
        &dir,
    )
    .unwrap();
    write_gdd_jsonb(&dir.join("design/game_design_bible.jsonb"), &scaf["gdd"]);

    let (summary, _) = dispatch_game_director_tool(&json!({"action": "director_sweep", "view": "summary"}), &dir).unwrap();
    assert_eq!(summary["view"], json!("summary"));
    assert_eq!(summary["passed"], json!(true));
    assert!(summary.get("gddAudit").is_none(), "summary view must omit deep raw audit to save tokens");
    assert!(summary["statusBanner"].as_str().unwrap().contains("roguelike_action"));

    let (md_out, _) = dispatch_game_director_tool(&json!({"action": "compile_gdd_markdown"}), &dir).unwrap();
    let md = md_out["markdown"].as_str().unwrap();
    assert!(md.contains("# Solaris Rift") && md.contains("```mermaid"));
    fs::write(dir.join("GDD_ROUNDTRIP.md"), md).unwrap();
    let (rt, _) = dispatch_game_director_tool(&json!({"action": "ingest_markdown_gdd", "path": "GDD_ROUNDTRIP.md"}), &dir).unwrap();
    assert_eq!(rt["gdd"]["meta"]["title"], json!("Solaris Rift"));
    assert_eq!(rt["audit"]["passed"], json!(true));

    let (html_out, _) = dispatch_game_director_tool(&json!({"action": "compile_gdd_html"}), &dir).unwrap();
    let html = html_out["html"].as_str().unwrap();
    assert!(html.contains("cmdPalette") && html.contains("data-filter-pri") && html.contains("IntersectionObserver") && html.contains("Casual 0.7x"));

    // 2. 3-Cohort Economy Stress Test (Casual 0.70x / Median 1.0x / Hardcore 1.45x)
    let (cohort, _) = dispatch_game_director_tool(&json!({"action": "stress_test_economy", "steps": 30}), &dir).unwrap();
    assert_eq!(cohort["passed"], json!(true));
    assert_eq!(cohort["currencies"][0]["cohorts"]["median_1_00x"]["status"], json!("BALANCED"));

    // 3. Combat EHP / TTK / Mistake Budget Matrix catches unfair 1-shot balance in cozy/roguelike genres
    let oneshot_gdd = json!({
        "meta": { "title": "Glass Cannon", "genre": "arpg_loot" },
        "combat": { "ttkModel": { "playerHp": 100, "playerArmor": 0, "playerDps": 20, "enemyHp": 100, "enemyHitDamage": 95, "enemyDps": 40 } },
        "uxErgonomics": { "maxMenuDepth": 6, "minFontSizePx": 10 }
    });
    let (ttk, _) = dispatch_game_director_tool(&json!({"action": "analyze_combat_ttk", "gdd": oneshot_gdd}), &dir).unwrap();
    assert_eq!(ttk["passed"], json!(false), "1-shot mistake budget < 1.5 must block non-hardcore genre");
    assert!(ttk["playerMistakeBudgetHits"].as_f64().unwrap() < 1.5);

    // 4. Deep Navigation Ergonomics catches 6-level menu labyrinth & unreadable 10px font
    let (nav_bad, _) = dispatch_game_director_tool(&json!({"action": "audit_gdd", "gdd": oneshot_gdd}), &dir).unwrap();
    let f = nav_bad["findings"].as_array().unwrap();
    assert!(f.iter().any(|x| x.as_str().unwrap().contains("Navigation menu hierarchy depth is 6")));
    assert!(f.iter().any(|x| x.as_str().unwrap().contains("minFontSizePx=10px")));

    // 5. Godot `project.godot` [input] section automatically detected by EngineNativeAuditor
    let gd = dir.join("godot_manifest");
    fs::create_dir_all(gd.join("scripts")).unwrap();
    fs::write(gd.join("project.godot"), "[application]\nconfig/name=\"ManifestTest\"\n[input]\njump={}\npause={}\n").unwrap();
    fs::write(gd.join("scripts/main.gd"), "func _physics_process(delta):\n\tpass\n").unwrap();
    let (gd_out, _) = dispatch_game_director_tool(&json!({"action": "director_sweep"}), &gd).unwrap();
    assert_eq!(gd_out["engineAudit"]["signals"]["hasInputMapping"], json!(true));

    let _ = fs::remove_dir_all(&dir);
}
