// [LAYER: PLUMBING]
//! GLXB `.jsonb` Game Asset Manifest Auditor (`assets/game_asset_manifest.jsonb`).
//! Validates Art Bible identity locks (palette hexes, camera, lighting, negative bans, style
//! anchor), Audio Bible locks (BPM, key, LUFS), tandem provider routes (Google Flow, Flow Music,
//! xAI Native), storefront capsule presets, and GDD cross-reference sync against
//! `design/game_design_bible.jsonb`. Pure stateless logic, zero I/O.

use crate::plumbing::game_assets::atlas_and_storefront_engine::audit_animation_frame_timing;
use crate::plumbing::game_assets::palette_and_waveform_analyzer::audit_palette_accessibility;
use crate::plumbing::game_assets::style_and_provider_factory::{GameArtStyleFactory, GameArtStyleProfile};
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

fn is_valid_hex_color(raw: &str) -> bool {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        (hex.len() == 6 || hex.len() == 3 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
    } else {
        false
    }
}

/// Audits a `GameAssetManifest` decoded from GLXB `.jsonb` (optionally cross-checking against
/// a decoded `GameDesignBible` for missing GDD entity coverage).
pub fn audit_asset_manifest(
    manifest: &Value,
    explicit_style: Option<&str>,
    gdd_opt: Option<&Value>,
) -> Value {
    let style = GameArtStyleFactory::resolve(explicit_style, manifest);
    let mut findings: Vec<String> = Vec::new();
    let mut critique: Vec<String> = Vec::new();

    let mut p_art: i32 = 100;
    let mut p_sil: i32 = 100;
    let mut p_aud: i32 = 100;
    let mut p_tandem: i32 = 100;
    let mut p_sync: i32 = 100;

    let title = manifest
        .pointer("/meta/title")
        .or_else(|| manifest.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if title.is_empty() {
        findings.push("Asset manifest missing project 'meta.title'".to_string());
        p_sync -= 12;
    }

    // 1. Art Bible Identity Lock + WCAG/Deuteranopia Palette Accessibility Audit
    let mut valid_hex_count = 0usize;
    let mut palette_swatches: Vec<String> = Vec::new();
    let mut has_style_anchor = false;
    let mut negative_bans_count = 0usize;
    if let Some(ab) = get_any(manifest, &["artBible", "art_bible"]).filter(|v| v.is_object()) {
        if let Some(pal) = get_any(ab, &["paletteHex", "palette_hex", "palette"]).and_then(Value::as_array) {
            for s in pal.iter().filter_map(Value::as_str) {
                if is_valid_hex_color(s) {
                    valid_hex_count += 1;
                    palette_swatches.push(s.trim().to_string());
                }
            }
        }
        if valid_hex_count < 3 {
            findings.push(format!("artBible.paletteHex has only {valid_hex_count} valid hex swatch(es) (require >= 3 locked hex colors)"));
            p_art -= 18;
        }
        if non_empty_str(ab, &["lightingDirection", "lighting_direction"]).is_none() {
            critique.push("[P1 POLISH · Art Bible] Declare artBible.lightingDirection so sprites & backgrounds share consistent shadows".to_string());
            p_art -= 10;
        }
        if non_empty_str(ab, &["cameraProjection", "camera_projection"]).is_none() {
            critique.push("[P1 POLISH · Art Bible] Declare artBible.cameraProjection (e.g. orthographic_2d, isometric_2_1)".to_string());
            p_art -= 8;
        }
        has_style_anchor = non_empty_str(ab, &["styleAnchorPath", "style_anchor_path"]).is_some();
        if !has_style_anchor {
            critique.push("[P1 POLISH · Multi-Ref Lock] Set artBible.styleAnchorPath (e.g. assets/style_anchor.png) for multi-ref style consistency".to_string());
            p_art -= 8;
        }
        negative_bans_count = get_any(ab, &["negativePromptBans", "negative_prompt_bans"])
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0);
        if negative_bans_count < 2 {
            critique.push("[P1 POLISH · Art Guardrails] Add >= 2 artBible.negativePromptBans (e.g. 'no baked UI text', 'no watermarks')".to_string());
            p_art -= 8;
        }
        let cb_checked = get_any(ab, &["colorblindSilhouetteRules", "colorblind_silhouette_rules"]).is_some();
        if !cb_checked {
            critique.push("[P2 ELEVATION · Silhouette Readability] Document artBible.colorblindSilhouetteRules for instant threat readability".to_string());
            p_sil -= 8;
        }
    } else {
        findings.push("Missing 'artBible' identity lock section in GameAssetManifest".to_string());
        p_art -= 35;
    }

    // 2. Audio Bible Lock (BPM, Key, LUFS)
    if let Some(aud) = get_any(manifest, &["audioBible", "audio_bible"]).filter(|v| v.is_object()) {
        let bpm = get_any(aud, &["masterBpm", "master_bpm", "bpm"]).and_then(Value::as_u64).unwrap_or(0);
        let key_ok = non_empty_str(aud, &["musicalKey", "musical_key", "key"]).is_some();
        let lufs = get_any(aud, &["lufsTarget", "lufs_target"]).and_then(Value::as_f64);
        if bpm == 0 || !key_ok {
            critique.push("[P1 POLISH · Audio Bible] Lock masterBpm and musicalKey in audioBible so Flow Music adaptive stems stay harmonized".to_string());
            p_aud -= 14;
        }
        if let Some(l) = lufs {
            if !(-22.0..=-10.0).contains(&l) {
                critique.push(format!("[P1 POLISH · Loudness] lufsTarget={l:.1} LUFS is outside game mix comfort range (-18 to -14 LUFS)"));
                p_aud -= 8;
            }
        }
    } else {
        critique.push("[P1 POLISH · Audio Bible] Add audioBible (masterBpm, musicalKey, lufsTarget) for adaptive Flow Music stem consistency".to_string());
        p_aud -= 16;
    }

    // 3. Asset Inventory Slots & Tandem Provider Coverage
    let assets = get_any(manifest, &["assets", "slots", "items"])
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut visual_slots = 0usize;
    let mut audio_slots = 0usize;
    let mut ui_slots = 0usize;
    let mut unrouted_slots = 0usize;
    let mut missing_prompts = 0usize;
    let mut unlicensed_slots = 0usize;

    for slot in &assets {
        let kind = non_empty_str(slot, &["kind", "type"]).unwrap_or("sprite").to_ascii_lowercase();
        if matches!(kind.as_str(), "bgm" | "bgm_stem" | "music" | "sfx" | "voice" | "ambient" | "stinger") {
            audio_slots += 1;
        } else if matches!(kind.as_str(), "icon" | "hud" | "ui" | "glyph" | "nine_slice") {
            ui_slots += 1;
        } else {
            visual_slots += 1;
        }
        if non_empty_str(slot, &["provider", "providerRoute", "provider_route"]).is_none() {
            unrouted_slots += 1;
        }
        if non_empty_str(slot, &["prompt", "brief", "description"]).is_none() {
            missing_prompts += 1;
        }
        if non_empty_str(slot, &["license", "provenance"]).is_none() {
            unlicensed_slots += 1;
        }
    }
    if assets.is_empty() {
        findings.push("Asset manifest 'assets' array is empty; run scaffold_manifest to populate core asset slots".to_string());
        p_tandem -= 30;
    } else {
        if unrouted_slots > 0 {
            critique.push(format!("[P1 POLISH · Tandem Routing] {unrouted_slots} asset slot(s) lack explicit provider route (google_flow | flow_music | xai_native)"));
            p_tandem -= (unrouted_slots as i32 * 5).min(20);
        }
        if missing_prompts > 0 {
            findings.push(format!("{missing_prompts} asset slot(s) missing generation prompt/brief"));
            p_tandem -= (missing_prompts as i32 * 6).min(24);
        }
        if unlicensed_slots > 0 {
            critique.push(format!("[P2 ELEVATION · Provenance] {unlicensed_slots} asset slot(s) missing license/provenance tag"));
            p_sync -= (unlicensed_slots as i32 * 3).min(12);
        }
    }

    // 4. Cross-Reference Sync with Living Game Design Bible (`design/game_design_bible.jsonb`)
    let mut gdd_synced = false;
    let mut missing_gdd_coverage: Vec<String> = Vec::new();
    if let Some(gdd) = gdd_opt {
        gdd_synced = true;
        if let Some(archs) = gdd.pointer("/combat/archetypes").and_then(Value::as_array) {
            let manifest_lower = manifest.to_string().to_ascii_lowercase();
            for a in archs {
                if let Some(name) = a.get("name").and_then(Value::as_str) {
                    if !name.trim().is_empty() && !manifest_lower.contains(&name.to_ascii_lowercase()) {
                        missing_gdd_coverage.push(format!("GDD combat archetype '{name}' has no matching asset slot"));
                    }
                }
            }
        }
        if !missing_gdd_coverage.is_empty() {
            critique.push(format!("[P1 POLISH · GDD Sync] {}", missing_gdd_coverage.join("; ")));
            p_sync -= (missing_gdd_coverage.len() as i32 * 8).min(24);
        }
    }

    let palette_audit = audit_palette_accessibility(&palette_swatches);
    if palette_audit["valueHierarchyClean"].as_bool() == Some(false) && valid_hex_count >= 3 {
        p_sil -= 10;
    }
    if palette_audit["colorblindSafe"].as_bool() == Some(false) {
        p_sil -= 8;
    }
    if let Some(arr) = palette_audit["directorCritique"].as_array() {
        for c in arr.iter().filter_map(Value::as_str) {
            critique.push(c.to_string());
        }
    }

    let anim_audit = manifest
        .get("animations")
        .and_then(Value::as_array)
        .map(|a| audit_animation_frame_timing(a));
    if let Some(ref aa) = anim_audit {
        if let Some(arr) = aa["findings"].as_array() {
            for f in arr.iter().filter_map(Value::as_str) {
                findings.push(f.to_string());
                p_sil -= 12;
            }
        }
        if let Some(arr) = aa["directorCritique"].as_array() {
            for c in arr.iter().filter_map(Value::as_str) {
                critique.push(c.to_string());
            }
        }
    }

    json!({
        "passed": findings.is_empty(),
        "schema": "GameAssetManifest",
        "title": title,
        "style": style.style_id(),
        "styleProfile": style.descriptor_json(),
        "paletteAccessibility": palette_audit,
        "animationTimingAudit": anim_audit,
        "stats": {
            "totalSlots": assets.len(),
            "visualSlots": visual_slots,
            "uiSlots": ui_slots,
            "audioSlots": audio_slots,
            "validPaletteHexCount": valid_hex_count,
            "hasStyleAnchor": has_style_anchor,
            "negativeBansCount": negative_bans_count,
            "gddCrossReferenced": gdd_synced,
            "missingGddCoverageCount": missing_gdd_coverage.len(),
        },
        "scores": {
            "artBibleAndStyleCohesion": p_art.clamp(0, 100),
            "silhouetteAndReadability": p_sil.clamp(0, 100),
            "audioAndAdaptiveMusic": p_aud.clamp(0, 100),
            "tandemPipelineReadiness": p_tandem.clamp(0, 100),
            "gddSyncAndLicensing": p_sync.clamp(0, 100),
        },
        "directorCritique": critique,
        "findings": findings,
    })
}
