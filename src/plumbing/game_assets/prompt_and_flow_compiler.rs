// [LAYER: PLUMBING]
//! Tandem Prompt Pack & Browser Runbook Compiler + GDD-Synced Asset Manifest Scaffolder.
//! Compiles locked Art Bible + Audio Bible prompt packs targeting:
//! - Google Flow (`https://flow.google.com`) via `browser_use` + `collect_download`
//! - Flow Music (`https://www.flowmusic.app/`) via `browser_use` + `collect_download`
//! - Native `xai_native` (`generate_image`, `edit_image`, `image_to_video`, `text_to_speech`)
//!
//! Pure stateless logic, zero I/O.

use crate::plumbing::game_assets::style_and_provider_factory::{resolve_tandem_provider_route, GameArtStyleFactory, GameArtStyleProfile, FLOW_MUSIC_URL, GOOGLE_FLOW_URL};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Generates an S+-ready GLXB `.jsonb` `GameAssetManifest`, automatically syncing title and
/// combat archetypes/biomes from `design/game_design_bible.jsonb` whenever present!
pub fn scaffold_asset_manifest(
    explicit_style: Option<&str>,
    title: Option<&str>,
    gdd_opt: Option<&Value>,
) -> Value {
    let style = GameArtStyleFactory::resolve(explicit_style, &json!({}));
    let resolved_title = title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| gdd_opt.and_then(|g| g.pointer("/meta/title").and_then(Value::as_str)))
        .unwrap_or("Project Zenith Game Assets");

    let mut slots = vec![
        json!({
            "id": "style_anchor",
            "kind": "concept",
            "targetPath": "assets/style_anchor.png",
            "targetDimensions": [1024, 1024],
            "provider": "google_flow",
            "prompt": format!("Master visual style anchor sheet for '{resolved_title}': hero silhouette, lighting & color swatches in {}", style.display_name()),
            "license": "original_studio_generated"
        }),
        json!({
            "id": "steam_main_capsule",
            "kind": "key_art",
            "targetPath": "assets/key_art/steam_capsule_1232x706.png",
            "targetDimensions": [1232, 706],
            "provider": "google_flow",
            "prompt": format!("Text-free dramatic storefront key art for '{resolved_title}' with unmistakable silhouette focal contrast at thumbnail scale"),
            "license": "original_studio_generated"
        }),
        json!({
            "id": "hero_sprite_sheet",
            "kind": "sprite",
            "targetPath": "assets/sprites/hero_sheet.png",
            "targetDimensions": [512, 256],
            "grid": [8, 4],
            "requireAlpha": true,
            "provider": "xai_native",
            "prompt": format!("Orthographic hero sprite turnaround (idle, run, attack, dash) anchored to style_anchor.png on transparent background"),
            "license": "original_studio_generated"
        }),
        json!({
            "id": "hud_icons_sheet",
            "kind": "icon",
            "targetPath": "assets/ui/hud_icons.png",
            "targetDimensions": [256, 256],
            "grid": [4, 4],
            "requireAlpha": true,
            "provider": "xai_native",
            "prompt": "High-contrast colorblind-safe HUD skill, health, shield, and controller prompt icons on transparent background",
            "license": "original_studio_generated"
        }),
        json!({
            "id": "bgm_explore_stem",
            "kind": "bgm_stem",
            "targetPath": "assets/audio/bgm_explore_stem.wav",
            "provider": "flow_music",
            "prompt": format!("Seamless 16-bar instrumental exploration stem at {} BPM in {} — warm atmospheric bed, zero vocals, exact bar loop", style.default_bpm(), style.default_musical_key()),
            "license": "original_studio_generated"
        }),
        json!({
            "id": "bgm_combat_stem",
            "kind": "bgm_stem",
            "targetPath": "assets/audio/bgm_combat_stem.wav",
            "provider": "flow_music",
            "prompt": format!("Seamless 16-bar instrumental combat vertical-remix layer at {} BPM in {} — driving percussion & lead matching explore stem, zero vocals", style.default_bpm(), style.default_musical_key()),
            "license": "original_studio_generated"
        }),
        json!({
            "id": "sfx_hit_confirm",
            "kind": "sfx",
            "targetPath": "assets/audio/sfx_hit_confirm.wav",
            "provider": "flow_music",
            "prompt": "Crisp <250ms tactile combat hit-confirm & parry chime transient, mono 48kHz, zero background hiss",
            "license": "original_studio_generated"
        }),
        json!({
            "id": "voice_announcer_victory",
            "kind": "voice",
            "targetPath": "assets/audio/voice_victory.wav",
            "provider": "xai_native",
            "voice": "ara",
            "prompt": "Victory achieved. Choose your next path.",
            "license": "original_studio_generated"
        }),
    ];

    // Auto-derive enemy/archetype sprites, currency icons, landmark plates & phase stems from GDD!
    if let Some(gdd) = gdd_opt {
        if let Some(archs) = gdd.pointer("/combat/archetypes").and_then(Value::as_array) {
            for a in archs {
                if let Some(name) = a.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    let slug = name.to_ascii_lowercase().replace(' ', "_");
                    slots.push(json!({
                        "id": format!("enemy_{slug}_sprite"),
                        "kind": "sprite",
                        "targetPath": format!("assets/sprites/enemy_{slug}.png"),
                        "targetDimensions": [256, 256],
                        "grid": [4, 4],
                        "requireAlpha": true,
                        "provider": "xai_native",
                        "prompt": format!("Distinct enemy archetype '{name}' sprite sheet with readable telegraph silhouette anchored to style_anchor.png"),
                        "license": "original_studio_generated"
                    }));
                }
            }
        }
        if let Some(curs) = gdd.pointer("/economy/currencies").and_then(Value::as_array) {
            for c in curs {
                if let Some(name) = c.get("id").or_else(|| c.get("name")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    let slug = name.to_ascii_lowercase().replace(' ', "_");
                    slots.push(json!({
                        "id": format!("icon_currency_{slug}"),
                        "kind": "icon",
                        "targetPath": format!("assets/ui/icon_{slug}.png"),
                        "targetDimensions": [128, 128],
                        "requireAlpha": true,
                        "provider": "xai_native",
                        "prompt": format!("Crisp readable HUD currency icon for '{name}' with unmistakable colorblind-safe silhouette on transparent background"),
                        "license": "original_studio_generated"
                    }));
                }
            }
        }
        if gdd.pointer("/levelDesign/landmarks").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
            slots.push(json!({
                "id": "biome_landmark_backdrop",
                "kind": "key_art",
                "targetPath": "assets/key_art/biome_landmark_backdrop.png",
                "targetDimensions": [1920, 1080],
                "provider": "google_flow",
                "prompt": format!("Atmospheric parallax backdrop featuring central architectural landmark ('Weenie') with warm-vs-cool lighting leads for '{resolved_title}'"),
                "license": "original_studio_generated"
            }));
        }
    }

    json!({
        "meta": {
            "schemaVersion": "game_asset_manifest/v2",
            "storageFormat": "jsonb (GLXB)",
            "title": resolved_title,
            "style": style.style_id(),
            "exemplars": style.exemplars(),
            "syncedFromGdd": gdd_opt.is_some(),
        },
        "artBible": {
            "style": style.style_id(),
            "paletteHex": style.palette_hex(),
            "cameraProjection": style.camera_projection(),
            "lightingDirection": "Top-left 45-degree warm key light with cool ambient rim separation",
            "styleAnchorPath": "assets/style_anchor.png",
            "colorblindSilhouetteRules": "Distinct silhouette geometry + high value contrast for all hazards, pickups, and player states",
            "negativePromptBans": style.negative_prompt_bans().split(", ").collect::<Vec<_>>(),
        },
        "audioBible": {
            "masterBpm": style.default_bpm(),
            "musicalKey": style.default_musical_key(),
            "lufsTarget": -16.0,
            "sampleRateHz": 48000,
            "adaptiveStemSyncRule": "All vertical-remix stems share exact bar length, BPM & key (drift <= 0.5s)",
        },
        "tandemPipeline": {
            "visualBrowserStudio": GOOGLE_FLOW_URL,
            "audioBrowserStudio": FLOW_MUSIC_URL,
            "nativeImageAndVoiceTool": "xai_native",
            "downloadBridge": "browser_use(action='collect_download', filename='latest', file_path='<targetPath>')",
        },
        "animations": [
            { "name": "hero_idle", "role": "player", "fps": 10, "startupFrames": 0, "activeFrames": 6, "recoveryFrames": 0 },
            { "name": "enemy_light_telegraph", "role": "enemy_attack", "fps": 12, "startupFrames": 4, "activeFrames": 2, "recoveryFrames": 3 }
        ],
        "assets": slots,
    })
}

/// Compiles a deterministic, style-locked Tandem Execution Prompt Pack with exact invocations
/// for Google Flow (`https://flow.google.com`), Flow Music (`https://www.flowmusic.app/`),
/// and native `xai_native` (`generate_image` / `edit_image` / `image_to_video` / `text_to_speech`).
pub fn compile_tandem_prompt_pack(
    manifest: &Value,
    explicit_style: Option<&str>,
    provider_preference: Option<&str>,
    skip_existing: Option<&BTreeSet<String>>,
) -> Value {
    let style = GameArtStyleFactory::resolve(explicit_style, manifest);
    let palette = manifest
        .pointer("/artBible/paletteHex")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| style.palette_hex().join(", "));
    let camera = manifest
        .pointer("/artBible/cameraProjection")
        .and_then(Value::as_str)
        .unwrap_or(style.camera_projection());
    let lighting = manifest
        .pointer("/artBible/lightingDirection")
        .and_then(Value::as_str)
        .unwrap_or("Top-left key light with crisp rim separation");
    let anchor = manifest
        .pointer("/artBible/styleAnchorPath")
        .and_then(Value::as_str)
        .unwrap_or("assets/style_anchor.png");
    let bpm = manifest.pointer("/audioBible/masterBpm").and_then(Value::as_u64).unwrap_or(style.default_bpm() as u64);
    let key = manifest.pointer("/audioBible/musicalKey").and_then(Value::as_str).unwrap_or(style.default_musical_key());

    let mut visual_flow_jobs = Vec::new();
    let mut audio_flowmusic_jobs = Vec::new();
    let mut native_xai_jobs = Vec::new();
    let mut skipped_already_on_disk = 0usize;

    if let Some(assets) = manifest.get("assets").and_then(Value::as_array) {
        for slot in assets {
            let id = slot.get("id").and_then(Value::as_str).unwrap_or("asset");
            let kind = slot.get("kind").and_then(Value::as_str).unwrap_or("sprite");
            let target = slot.get("targetPath").and_then(Value::as_str).unwrap_or("assets/out.png");
            if skip_existing.is_some_and(|set| set.contains(target)) {
                skipped_already_on_disk += 1;
                continue;
            }
            let base_prompt = slot.get("prompt").and_then(Value::as_str).unwrap_or("");
            let route = resolve_tandem_provider_route(kind, provider_preference);

            if matches!(kind, "bgm" | "bgm_stem" | "music" | "sfx" | "ambient" | "stinger") {
                let locked_audio = format!(
                    "{base_prompt}. LOCKED AUDIO BIBLE: {bpm} BPM, key {key}, -16 LUFS mastered headroom, seamless loopable bar boundary, zero vocals."
                );
                audio_flowmusic_jobs.push(json!({
                    "id": id,
                    "kind": kind,
                    "targetPath": target,
                    "studioUrl": FLOW_MUSIC_URL,
                    "lockedPrompt": locked_audio,
                    "browserBridgeSteps": [
                        format!("browser_use(action='navigate', url='{FLOW_MUSIC_URL}')"),
                        "Paste lockedPrompt into Flow Music studio and generate track",
                        format!("browser_use(action='collect_download', filename='latest', file_path='{target}')")
                    ]
                }));
            } else if matches!(kind, "voice" | "dialogue" | "narrator") {
                let voice = slot.get("voice").and_then(Value::as_str).unwrap_or("ara");
                native_xai_jobs.push(json!({
                    "id": id,
                    "kind": kind,
                    "targetPath": target,
                    "toolCall": {
                        "tool": "xai_native",
                        "args": { "action": "text_to_speech", "text": base_prompt, "voice": voice, "format": "wav" }
                    }
                }));
            } else {
                let locked_visual = format!(
                    "{base_prompt}. STYLE LOCK: {} ({}). Camera: {camera}. Lighting: {lighting}. Palette: [{palette}]. NEGATIVE BANS: {}.",
                    style.display_name(),
                    style.prompt_style_lock(),
                    style.negative_prompt_bans(),
                );
                visual_flow_jobs.push(json!({
                    "id": id,
                    "kind": kind,
                    "targetPath": target,
                    "studioUrl": GOOGLE_FLOW_URL,
                    "styleAnchor": anchor,
                    "lockedPrompt": locked_visual,
                    "tandemRoute": route,
                    "browserBridgeSteps": [
                        format!("browser_use(action='navigate', url='{GOOGLE_FLOW_URL}')"),
                        "Upload styleAnchor as Ingredients/Reference when generating non-anchor sprites & capsules",
                        format!("browser_use(action='collect_download', filename='latest', file_path='{target}')")
                    ],
                    "nativeHeadlessCall": if id == "style_anchor" {
                        json!({ "tool": "xai_native", "args": { "action": "generate_image", "prompt": locked_visual, "n": 1 } })
                    } else {
                        json!({ "tool": "xai_native", "args": { "action": "edit_image", "images": [anchor], "prompt": locked_visual, "aspect_ratio": "auto" } })
                    }
                }));
            }
        }
    }

    json!({
        "action": "compile_prompt_pack",
        "style": style.style_id(),
        "googleFlowUrl": GOOGLE_FLOW_URL,
        "flowMusicUrl": FLOW_MUSIC_URL,
        "counts": {
            "visualGoogleFlowAndXai": visual_flow_jobs.len(),
            "audioFlowMusic": audio_flowmusic_jobs.len(),
            "nativeVoiceTts": native_xai_jobs.len(),
            "skippedAlreadyOnDisk": skipped_already_on_disk,
        },
        "visualJobs": visual_flow_jobs,
        "audioFlowMusicJobs": audio_flowmusic_jobs,
        "nativeVoiceJobs": native_xai_jobs,
    })
}

/// Exports a clean, GitHub/Notion-ready Markdown Art & Audio Bible (`ART_AUDIO_BIBLE.md`).
pub fn compile_art_bible_markdown(manifest: &Value, explicit_style: Option<&str>) -> String {
    let style = GameArtStyleFactory::resolve(explicit_style, manifest);
    let title = manifest.pointer("/meta/title").and_then(Value::as_str).unwrap_or("Game Asset Bible");
    let bpm = manifest.pointer("/audioBible/masterBpm").and_then(Value::as_u64).unwrap_or(style.default_bpm() as u64);
    let key = manifest.pointer("/audioBible/musicalKey").and_then(Value::as_str).unwrap_or(style.default_musical_key());
    let mut md = format!(
        "# {title} — Art & Audio Bible\n\n> **Style:** `{}` ({}) · **Audio Anchor:** `{bpm} BPM / {key} / -16 LUFS`\n> **Tandem Studios:** Google Flow (`{GOOGLE_FLOW_URL}`) · Flow Music (`{FLOW_MUSIC_URL}`) · Native `xai_native`\n\n## Locked Palette\n",
        style.style_id(),
        style.display_name(),
    );
    if let Some(pal) = manifest.pointer("/artBible/paletteHex").and_then(Value::as_array) {
        for h in pal.iter().filter_map(Value::as_str) {
            md.push_str(&format!("- `{h}`\n"));
        }
    }
    md.push_str("\n## Asset Production Roster\n| ID | Kind | Provider | Target Path |\n|---|---|---|---|\n");
    if let Some(assets) = manifest.get("assets").and_then(Value::as_array) {
        for s in assets {
            md.push_str(&format!(
                "| `{}` | `{}` | `{}` | `{}` |\n",
                s["id"].as_str().unwrap_or("asset"),
                s["kind"].as_str().unwrap_or("sprite"),
                s["provider"].as_str().unwrap_or("tandem"),
                s["targetPath"].as_str().unwrap_or("assets/"),
            ));
        }
    }
    md
}
