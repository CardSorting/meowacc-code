// [LAYER: CORE]
//! Comprehensive unit & adversarial verification tests for the contained `game-asset-creator`
//! subsystem (GLXB `.jsonb` manifests, GDD auto-sync, Tandem Google Flow + Flow Music + xAI Native
//! prompt packing, PNG RGBA alpha / POT / sprite-sheet divisibility, WAV header & stem sync
//! parity, bridge domain locking, Round-0 tool pinning, and Levenshtein fuzzy CLI recovery).

use crate::core::game_assets::{dispatch_game_asset_tool, dispatch_game_asset_tool_with_bridge};
use crate::core::game_director::dispatch_game_director_tool;
use crate::domain::interfaces::IProjectContextBridge;
use crate::domain::types::bot_types::{BotHierarchyTier, BotProfile};
use crate::domain::types::context_bridge_ledger_types::KnowledgeStatus;
use crate::plumbing::hash_and_math::now_ms;
use meow_joy::plumbing::jsonb::{encode_jsonb_document, is_jsonb_magic};
use serde_json::json;
use std::fs;
use std::sync::Arc;

fn write_jsonb(path: &std::path::Path, val: &serde_json::Value) {
    let (bytes, _) = encode_jsonb_document(val).expect("encode GLXB jsonb");
    assert!(is_jsonb_magic(&bytes));
    fs::write(path, bytes).unwrap();
}

fn make_png(w: u32, h: u32, color_type: u8) -> Vec<u8> {
    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&w.to_be_bytes());
    png.extend_from_slice(&h.to_be_bytes());
    png.extend_from_slice(&[8, color_type, 0, 0, 0]);
    png
}

fn make_wav(channels: u16, sample_rate: u32, duration_sec: u32) -> Vec<u8> {
    let bits: u16 = 16;
    let byte_rate = sample_rate * (channels as u32) * ((bits / 8) as u32);
    let data_sz = byte_rate * duration_sec;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_sz).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&(channels * (bits / 8)).to_le_bytes());
    wav.extend_from_slice(&bits.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_sz.to_le_bytes());
    wav.extend(std::iter::repeat_n(0u8, (data_sz as usize).min(128)));
    wav
}

#[test]
fn game_asset_creator_syncs_gdd_jsonb_compiles_tandem_flow_and_flowmusic_and_audits_binaries() {
    let dir = std::env::temp_dir().join(format!("heav3ns_game_assets_zenith_{}", now_ms()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("design")).unwrap();
    fs::create_dir_all(dir.join("assets/sprites")).unwrap();
    fs::create_dir_all(dir.join("assets/audio")).unwrap();

    // 1. Seed a GLXB Game Design Bible -> scaffold_manifest auto-derives GDD combat archetypes!
    let (gdd_scaf, _) = dispatch_game_director_tool(&json!({"action": "scaffold_gdd", "genre": "roguelike_action", "title": "Eclipse Blades"}), &dir).unwrap();
    write_jsonb(&dir.join("design/game_design_bible.jsonb"), &gdd_scaf["gdd"]);

    let (scaf, _) = dispatch_game_asset_tool(&json!({"action": "scaffold_manifest", "style": "hand_painted_isometric_hades"}), &dir).unwrap();
    assert_eq!(scaf["syncedFromGdd"], json!(true));
    assert_eq!(scaf["recommendedPath"], json!("assets/game_asset_manifest.jsonb"));
    assert_eq!(scaf["baselineAuditPassed"], json!(true));
    assert!(scaf["manifest"]["assets"].as_array().unwrap().iter().any(|s| s["id"] == "enemy_vanguard_sprite"));
    write_jsonb(&dir.join("assets/game_asset_manifest.jsonb"), &scaf["manifest"]);

    // 2. Compile Tandem Prompt Pack targeting Google Flow (flow.google.com), Flow Music (flowmusic.app) & xai_native
    let (pack, _) = dispatch_game_asset_tool(&json!({"action": "compile_prompt_pack"}), &dir).unwrap();
    assert_eq!(pack["googleFlowUrl"], json!("https://flow.google.com"));
    assert_eq!(pack["flowMusicUrl"], json!("https://www.flowmusic.app/"));
    assert!(pack["counts"]["visualGoogleFlowAndXai"].as_u64().unwrap() >= 4);
    assert!(pack["counts"]["audioFlowMusic"].as_u64().unwrap() >= 3);
    assert!(pack["counts"]["nativeVoiceTts"].as_u64().unwrap() >= 1);

    // 3. Write real RGBA POT sprite + synced stereo WAV adaptive stems -> Director Sweep passes!
    fs::write(dir.join("assets/sprites/hero_sheet.png"), make_png(512, 256, 6)).unwrap();
    fs::write(dir.join("assets/audio/bgm_explore_stem.wav"), make_wav(2, 48_000, 16)).unwrap();
    fs::write(dir.join("assets/audio/bgm_combat_stem.wav"), make_wav(2, 48_000, 16)).unwrap();

    let (sweep, _) = dispatch_game_asset_tool(&json!({"action": "director_sweep"}), &dir).unwrap();
    assert_eq!(sweep["domain"], json!("pixel_sprite_2d"));
    assert_eq!(sweep["passed"], json!(true), "got: {sweep}");
    assert_eq!(sweep["directorSweep"]["telemetry"]["adaptiveStemParity"]["verticalRemixSynced"], json!(true));
    assert!(sweep["directorSweep"]["statusBanner"].as_str().unwrap().contains("pixel_sprite_2d"));

    // 4. Direct binary sprite-sheet divisibility & missing-alpha detection
    fs::write(dir.join("assets/sprites/opaque_bad.png"), make_png(500, 250, 2)).unwrap();
    let (bad_img, _) = dispatch_game_asset_tool(
        &json!({"action": "audit_image_asset", "path": "assets/sprites/opaque_bad.png", "require_alpha": true, "require_pot": true, "grid_cols": 8, "grid_rows": 4}),
        &dir,
    )
    .unwrap();
    assert_eq!(bad_img["passed"], json!(false));
    assert_eq!(bad_img["hasAlphaChannel"], json!(false));
    assert_eq!(bad_img["gridDivisible"], json!(false));

    // 5. HTML5 Contact Sheet + 4-Wave Swarm Planner + Quickstart + Levenshtein typo recovery
    let (html_out, _) = dispatch_game_asset_tool(&json!({"action": "compile_asset_catalog_html"}), &dir).unwrap();
    let html = html_out["html"].as_str().unwrap();
    assert!(html.contains("Eclipse Blades") && html.contains("https://flow.google.com") && html.contains("https://www.flowmusic.app/"));
    let (swarm, _) = dispatch_game_asset_tool(&json!({"action": "plan_asset_swarm"}), &dir).unwrap();
    assert_eq!(swarm["zeroOverlapGuaranteed"], json!(true));
    assert_eq!(swarm["waves"].as_array().unwrap().len(), 4);
    let typo = dispatch_game_asset_tool(&json!({"action": "compile_prompt_pak"}), &dir).unwrap_err();
    assert!(typo.contains("Did you mean action='compile_prompt_pack'"), "got: {typo}");
    assert!(dispatch_game_asset_tool(&json!({"action": "audit_image_asset", "path": "../secret.png"}), &dir).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn game_asset_creator_catches_stem_drift_locks_bridge_domain_and_pins_round0_tools() {
    let dir = std::env::temp_dir().join(format!("heav3ns_game_assets_iso_{}", now_ms()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("assets/audio")).unwrap();

    // Out-of-sync WAV adaptive stems (16s vs 22s -> 6s drift!)
    fs::write(dir.join("assets/audio/bgm_explore_stem.wav"), make_wav(2, 48_000, 16)).unwrap();
    fs::write(dir.join("assets/audio/bgm_combat_stem.wav"), make_wav(2, 48_000, 22)).unwrap();

    let bridge: Arc<dyn IProjectContextBridge> = Arc::new(
        crate::infrastructure::project_context_bridge::FileProjectContextBridge::open_for_workspace(&dir, None),
    );
    let (priv_out, _) = dispatch_game_asset_tool_with_bridge(&json!({"action": "director_sweep"}), &dir, Some(&bridge), Some("direct:chat-9")).unwrap();
    assert!(priv_out.get("bridgeReconciled").is_none());

    let (proj_out, _) = dispatch_game_asset_tool_with_bridge(&json!({"action": "director_sweep"}), &dir, Some(&bridge), Some("project:audio-ost")).unwrap();
    assert_eq!(proj_out["domain"], json!("audio_music"));
    assert_eq!(proj_out["directorSweep"]["telemetry"]["adaptiveStemParity"]["verticalRemixSynced"], json!(false));
    assert_eq!(proj_out["bridgeReconciled"]["domainLocked"], json!("audio_music"));
    let snap = bridge.snapshot_for_project("audio-ost");
    assert!(snap.knowledge_entries.iter().any(|e| e.fact_key == "asset:domain" && e.status == KnowledgeStatus::Active && e.value == "audio_music"));

    // Built-in `game-asset-creator` roster profile & Round-0 tool pinning (includes xai_native + browser_use + game_asset_audit)
    let roster = BotProfile::default_roster(1);
    assert!(roster.iter().any(|b| b.id == "game-asset-creator"));
    let mem = Arc::new(std::sync::Mutex::new(crate::domain::memory::MemoryStore::new()));
    let reg = crate::core::tool_registry::ToolRegistry::new(mem);
    reg.pin_tools_for_bot("game-asset-creator", BotHierarchyTier::Specialist);
    let active: Vec<String> = reg
        .current_active_tool_schemas(false)
        .into_iter()
        .filter_map(|s| s["function"]["name"].as_str().map(String::from))
        .collect();
    assert!(active.iter().any(|n| n == "game_asset_audit"));
    assert!(active.iter().any(|n| n == "xai_native"));
    assert!(active.iter().any(|n| n == "browser_use"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn game_asset_pass2_storefront_atlas_wcag_palette_wav_pcm_and_only_missing_coverage() {
    let dir = std::env::temp_dir().join(format!("heav3ns_game_assets_pass2_{}", now_ms()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("design")).unwrap();
    fs::create_dir_all(dir.join("assets/key_art")).unwrap();
    fs::create_dir_all(dir.join("assets/sprites")).unwrap();
    fs::create_dir_all(dir.join("assets/audio")).unwrap();

    // 1. GDD with currencies + landmarks -> scaffold_manifest auto-derives currency icons & biome landmark art
    let (gdd, _) = dispatch_game_director_tool(&json!({"action": "scaffold_gdd", "genre": "roguelike_action", "title": "Prism Forge"}), &dir).unwrap();
    write_jsonb(&dir.join("design/game_design_bible.jsonb"), &gdd["gdd"]);
    let (scaf, _) = dispatch_game_asset_tool(&json!({"action": "scaffold_manifest"}), &dir).unwrap();
    let slots = scaf["manifest"]["assets"].as_array().unwrap();
    assert!(slots.iter().any(|s| s["id"] == "icon_currency_credits"));
    assert!(slots.iter().any(|s| s["id"] == "biome_landmark_backdrop"));
    write_jsonb(&dir.join("assets/game_asset_manifest.jsonb"), &scaf["manifest"]);

    // 2. Storefront Capsule verification (Steam Main Capsule 1232x706 opaque passes; RGBA fails)
    fs::write(dir.join("assets/key_art/steam_capsule_1232x706.png"), make_png(1232, 706, 2)).unwrap();
    let (cap_ok, _) = dispatch_game_asset_tool(&json!({"action": "verify_storefront_asset", "path": "assets/key_art/steam_capsule_1232x706.png", "preset": "steam_main_capsule"}), &dir).unwrap();
    assert_eq!(cap_ok["passed"], json!(true));
    assert_eq!(cap_ok["scaleMatch"], json!("1x_exact"));

    fs::write(dir.join("assets/key_art/bad_alpha_capsule.png"), make_png(1232, 706, 6)).unwrap();
    let (cap_bad, _) = dispatch_game_asset_tool(&json!({"action": "verify_storefront_asset", "path": "assets/key_art/bad_alpha_capsule.png", "preset": "steam_main_capsule"}), &dir).unwrap();
    assert_eq!(cap_bad["passed"], json!(false), "Steam capsule forbids alpha");

    // 3. Manifest-to-Disk coverage + `only_missing=true` skips already-produced steam_capsule_1232x706.png!
    let (sw, _) = dispatch_game_asset_tool(&json!({"action": "director_sweep"}), &dir).unwrap();
    assert_eq!(sw["diskCoverage"]["producedOnDisk"], json!(1));
    assert!(sw["breadcrumbs"]["currentStage"].is_string());
    let (missing_pack, _) = dispatch_game_asset_tool(&json!({"action": "compile_prompt_pack", "only_missing": true}), &dir).unwrap();
    assert_eq!(missing_pack["counts"]["skippedAlreadyOnDisk"], json!(1));

    // 4. Shelf-Packing POT Texture Atlas Planner
    let (atlas, _) = dispatch_game_asset_tool(&json!({"action": "plan_sprite_atlas", "max_atlas_dim": 2048, "padding_px": 2}), &dir).unwrap();
    assert!(atlas["spriteCount"].as_u64().unwrap() >= 4);
    assert_eq!(atlas["atlasPages"], json!(1));
    assert!(atlas["packingEfficiencyPercent"].as_f64().unwrap() > 0.0);

    // 5. Clipped 16-bit PCM WAV detection
    let mut clipped_wav = Vec::new();
    let sample_rate = 48_000u32;
    let samples: Vec<i16> = vec![32_767; 20];
    let data_sz = (samples.len() * 2) as u32;
    clipped_wav.extend_from_slice(b"RIFF");
    clipped_wav.extend_from_slice(&(36 + data_sz).to_le_bytes());
    clipped_wav.extend_from_slice(b"WAVEfmt ");
    clipped_wav.extend_from_slice(&16u32.to_le_bytes());
    clipped_wav.extend_from_slice(&1u16.to_le_bytes());
    clipped_wav.extend_from_slice(&1u16.to_le_bytes());
    clipped_wav.extend_from_slice(&sample_rate.to_le_bytes());
    clipped_wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    clipped_wav.extend_from_slice(&2u16.to_le_bytes());
    clipped_wav.extend_from_slice(&16u16.to_le_bytes());
    clipped_wav.extend_from_slice(b"data");
    clipped_wav.extend_from_slice(&data_sz.to_le_bytes());
    for s in samples { clipped_wav.extend_from_slice(&s.to_le_bytes()); }
    fs::write(dir.join("assets/audio/clipped_sfx.wav"), &clipped_wav).unwrap();
    let (aud, _) = dispatch_game_asset_tool(&json!({"action": "audit_audio_asset", "path": "assets/audio/clipped_sfx.wav", "audio_role": "sfx"}), &dir).unwrap();
    assert!(aud["pcmSignal"]["clippedSamples"].as_u64().unwrap() >= 10);

    // 6. Animation <200ms enemy attack telegraph blocker + low-contrast palette critique
    let bad_anim = json!({
        "meta": { "title": "Muddy Rush" },
        "artBible": { "paletteHex": ["#444444", "#555555", "#666666"], "lightingDirection": "top", "cameraProjection": "2d", "styleAnchorPath": "a.png", "negativePromptBans": ["a", "b"] },
        "animations": [{ "name": "boss_instant_slash", "role": "boss_attack", "fps": 60, "startupFrames": 3, "activeFrames": 2, "recoveryFrames": 4 }],
        "assets": [{ "id": "s1", "kind": "sprite", "provider": "xai_native", "prompt": "hero", "license": "orig" }]
    });
    let (ma, _) = dispatch_game_asset_tool(&json!({"action": "audit_manifest", "manifest": bad_anim}), &dir).unwrap();
    assert_eq!(ma["passed"], json!(false));
    assert_eq!(ma["paletteAccessibility"]["valueHierarchyClean"], json!(false));
    assert!(ma["findings"].as_array().unwrap().iter().any(|x| x.as_str().unwrap().contains("200ms human visual telegraph floor")));

    // 7. Markdown Art Bible export & Pass-2 HTML5 Contact Sheet Command Center
    let (md, _) = dispatch_game_asset_tool(&json!({"action": "compile_art_bible_markdown"}), &dir).unwrap();
    assert!(md["markdown"].as_str().unwrap().contains("Prism Forge") && md["markdown"].as_str().unwrap().contains("https://flow.google.com"));
    let (html_out, _) = dispatch_game_asset_tool(&json!({"action": "compile_asset_catalog_html"}), &dir).unwrap();
    let html = html_out["html"].as_str().unwrap();
    assert!(html.contains("cmdPalette") && html.contains("Copy Prompt") && html.contains("data-prov-filter") && html.contains("IntersectionObserver"));

    let _ = fs::remove_dir_all(&dir);
}
