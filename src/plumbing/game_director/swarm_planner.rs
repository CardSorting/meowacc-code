// [LAYER: PLUMBING]
//! Deterministic Zero-Overlap 5-Wave Parallel Game Production Planner (`plan_game_swarm_waves`).
//! Partitions multi-bot game production into disjoint `ownedFiles` & `coalesceFingerprint` waves
//! so core gameplay, economy, HUD ergonomics, art/audio, Game Director review, recursive tuning,
//! and Arbiter sign-off run at maximum throughput with zero duplicate work. Zero I/O.

use crate::plumbing::game_director::genre_factory::{GameGenreFactory, GameGenreProfile};
use serde_json::{json, Value};

/// Plans non-overlapping parallel specialist waves for a game production workspace.
pub fn plan_game_swarm_waves(gdd: &Value, explicit_genre: Option<&str>, domain_slug: &str) -> Value {
    let profile = GameGenreFactory::resolve(explicit_genre, gdd);
    let gid = profile.genre_id();
    let mut wave1 = vec![
        json!({
            "taskId": "core-loop-3cs",
            "botId": "code-architect",
            "title": format!("Implement fixed-timestep 30s core loop & 3Cs feel ({gid})"),
            "ownedFiles": ["src/game/core_loop.ts", "src/game/input_feel.ts"],
            "coalesceFingerprint": format!("game:{gid}:core-loop"),
            "dependsOn": [],
        }),
        json!({
            "taskId": "hud-ergonomics",
            "botId": "code-architect",
            "title": format!("Build glanceable HUD, Pause/Quick-Restart & colorblind-safe telegraphs ({gid})"),
            "ownedFiles": ["src/ui/hud.ts", "src/ui/navigation_menus.ts"],
            "coalesceFingerprint": format!("game:{gid}:hud-ergo"),
            "dependsOn": [],
        }),
    ];
    let mut wave1_ids = vec!["core-loop-3cs".to_string(), "hud-ergonomics".to_string()];

    if profile.requires_economy_sinks() {
        wave1.push(json!({
            "taskId": "economy-progression",
            "botId": "code-architect",
            "title": format!("Implement Machinations faucet/sink economy & progression curves ({gid})"),
            "ownedFiles": ["src/game/economy.ts", "src/game/progression.ts"],
            "coalesceFingerprint": format!("game:{gid}:economy"),
            "dependsOn": [],
        }));
        wave1_ids.push("economy-progression".to_string());
    }

    if domain_slug != "design_bible" && domain_slug != "economy_liveops" {
        wave1.push(json!({
            "taskId": "art-and-audio-assets",
            "botId": "desktop-automator",
            "requiresGui": true,
            "title": format!("Source/generate key art, sprites & audio cues ({gid})"),
            "ownedFiles": ["assets/sprites/hero.png", "assets/key_art.png"],
            "coalesceFingerprint": format!("game:{gid}:assets"),
            "dependsOn": [],
        }));
        wave1_ids.push("art-and-audio-assets".to_string());
    }

    json!({
        "action": "plan_game_swarm",
        "domain": domain_slug,
        "genre": gid,
        "parallelWidth": wave1.len(),
        "zeroOverlapGuaranteed": true,
        "waves": [
            { "wave": 1, "mode": "parallel_vertical_slice_systems", "tasks": wave1 },
            {
                "wave": 2,
                "mode": "serial_vertical_slice_integration",
                "tasks": [{
                    "taskId": "integrate-vertical-slice",
                    "botId": "code-architect",
                    "title": format!("Integrate playable Vertical Slice, Kishōtenketsu beat & tests ({gid})"),
                    "ownedFiles": ["src/game/vertical_slice.ts", "design/game_design_bible.jsonb"],
                    "coalesceFingerprint": format!("game:{gid}:vertical-slice"),
                    "dependsOn": wave1_ids,
                }]
            },
            {
                "wave": 3,
                "mode": "game_director_review",
                "tasks": [{
                    "taskId": "game-director-sweep",
                    "botId": "game-director",
                    "title": format!("8-pillar Game Director Sweep & psychology/ergonomics audit ({domain_slug} / {gid})"),
                    "ownedFiles": [],
                    "coalesceFingerprint": format!("game:{gid}:director-sweep"),
                    "dependsOn": ["integrate-vertical-slice"],
                }]
            },
            {
                "wave": 4,
                "mode": "recursive_loop_tuning",
                "tasks": [{
                    "taskId": "looping-tune-and-balance",
                    "botId": "looping-engineer",
                    "title": format!("Resolve topRemediationImpact Director Notes & verify compare_sweeps ({gid})"),
                    "ownedFiles": ["src/game/balance_tuning.ts"],
                    "coalesceFingerprint": format!("game:{gid}:loop-tuning"),
                    "dependsOn": ["game-director-sweep"],
                }]
            },
            {
                "wave": 5,
                "mode": "arbiter_finality",
                "tasks": [{
                    "taskId": "arbiter-game-signoff",
                    "botId": "arbiter",
                    "title": "Independent game_director_audit, ethics, tests & finality sign-off",
                    "ownedFiles": [],
                    "coalesceFingerprint": format!("game:{gid}:arbiter"),
                    "dependsOn": ["looping-tune-and-balance"],
                }]
            },
        ],
    })
}
