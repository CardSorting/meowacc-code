// [LAYER: PLUMBING]
//! Zero-Overlap 4-Wave Parallel Game Asset Production Planner (`plan_asset_swarm_waves`).
//! Runs Google Flow (`https://flow.google.com`), Flow Music (`https://www.flowmusic.app/`),
//! and native `xai_native` visual/voice generation in parallel with disjoint `ownedFiles`. Zero I/O.

use crate::plumbing::game_assets::style_and_provider_factory::{GameArtStyleFactory, GameArtStyleProfile, FLOW_MUSIC_URL, GOOGLE_FLOW_URL};
use serde_json::{json, Value};

pub fn plan_asset_swarm_waves(manifest: &Value, explicit_style: Option<&str>, domain_slug: &str) -> Value {
    let style = GameArtStyleFactory::resolve(explicit_style, manifest);
    let sid = style.style_id();
    let wave1 = vec![
        json!({
            "taskId": "google-flow-key-art",
            "botId": "game-asset-creator",
            "requiresGui": true,
            "title": format!("Generate style_anchor & storefront key art on Google Flow ({GOOGLE_FLOW_URL})"),
            "ownedFiles": ["assets/style_anchor.png", "assets/key_art/steam_capsule_1232x706.png"],
            "coalesceFingerprint": format!("asset:{sid}:google-flow-visuals"),
            "dependsOn": [],
        }),
        json!({
            "taskId": "flowmusic-adaptive-stems",
            "botId": "desktop-automator",
            "requiresGui": true,
            "title": format!("Generate bar-aligned adaptive BGM stems & SFX on Flow Music ({FLOW_MUSIC_URL})"),
            "ownedFiles": ["assets/audio/bgm_explore_stem.wav", "assets/audio/bgm_combat_stem.wav", "assets/audio/sfx_hit_confirm.wav"],
            "coalesceFingerprint": format!("asset:{sid}:flowmusic-audio"),
            "dependsOn": [],
        }),
        json!({
            "taskId": "native-xai-sprites-and-voice",
            "botId": "game-asset-creator",
            "requiresGui": false,
            "title": format!("Generate multi-ref RGBA sprites, HUD icons & voice lines via xai_native ({sid})"),
            "ownedFiles": ["assets/sprites/hero_sheet.png", "assets/ui/hud_icons.png", "assets/audio/voice_victory.wav"],
            "coalesceFingerprint": format!("asset:{sid}:xai-native-sprites"),
            "dependsOn": ["google-flow-key-art"],
        }),
    ];

    json!({
        "action": "plan_asset_swarm",
        "domain": domain_slug,
        "style": sid,
        "parallelWidth": wave1.len(),
        "zeroOverlapGuaranteed": true,
        "tandemStudios": { "googleFlow": GOOGLE_FLOW_URL, "flowMusic": FLOW_MUSIC_URL, "native": "xai_native" },
        "waves": [
            { "wave": 1, "mode": "tandem_parallel_generation", "tasks": wave1 },
            {
                "wave": 2,
                "mode": "atlas_packing_and_manifest_sync",
                "tasks": [{
                    "taskId": "pack-atlases-and-wire",
                    "botId": "code-architect",
                    "title": "Pack POT sprite atlases, wire adaptive audio crossfade & seal assets/game_asset_manifest.jsonb",
                    "ownedFiles": ["assets/game_asset_manifest.jsonb", "src/game/asset_loader.ts"],
                    "coalesceFingerprint": format!("asset:{sid}:pack"),
                    "dependsOn": ["google-flow-key-art", "flowmusic-adaptive-stems", "native-xai-sprites-and-voice"],
                }]
            },
            {
                "wave": 3,
                "mode": "asset_and_game_director_sweep",
                "tasks": [
                    {
                        "taskId": "asset-director-sweep",
                        "botId": "game-asset-creator",
                        "title": format!("8-pillar Game Asset Sweep (alpha, POT, entropy, VRAM, stem parity) ({domain_slug}/{sid})"),
                        "ownedFiles": [],
                        "coalesceFingerprint": format!("asset:{sid}:sweep"),
                        "dependsOn": ["pack-atlases-and-wire"],
                    },
                    {
                        "taskId": "game-director-cohesion-check",
                        "botId": "game-director",
                        "title": "Verify asset readability, telegraphs & GDD visual cohesion",
                        "ownedFiles": [],
                        "coalesceFingerprint": format!("asset:{sid}:gd-check"),
                        "dependsOn": ["pack-atlases-and-wire"],
                    }
                ]
            },
            {
                "wave": 4,
                "mode": "arbiter_finality",
                "tasks": [{
                    "taskId": "arbiter-asset-signoff",
                    "botId": "arbiter",
                    "title": "Independent game_asset_audit & game_director_audit finality sign-off",
                    "ownedFiles": [],
                    "coalesceFingerprint": format!("asset:{sid}:arbiter"),
                    "dependsOn": ["asset-director-sweep", "game-director-cohesion-check"],
                }]
            }
        ],
    })
}
