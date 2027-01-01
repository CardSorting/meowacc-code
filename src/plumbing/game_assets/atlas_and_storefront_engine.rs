// [LAYER: PLUMBING]
//! Storefront Capsule Geometry Validator (Steam, itch.io, App Store, Google Play, Console),
//! Deterministic Shelf-Packing Power-of-Two Texture Atlas Planner (TexturePacker/Phaser/Godot
//! UV coordinates & draw-call reduction math), and Animation Frame-Timing Telegraph Auditor.
//! Pure stateless math, zero I/O.

use crate::plumbing::game_assets::media_binary_auditor::audit_game_image_asset;
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy)]
pub struct StorefrontPreset {
    pub id: &'static str,
    pub platform: &'static str,
    pub width: u32,
    pub height: u32,
    pub require_alpha: bool,
    pub forbid_alpha: bool,
    pub notes: &'static str,
}

pub static STOREFRONT_PRESETS: &[StorefrontPreset] = &[
    StorefrontPreset { id: "steam_header", platform: "Steam", width: 920, height: 430, require_alpha: false, forbid_alpha: true, notes: "Steam Store Header Capsule (2x retina; legacy 460x215). Opaque PNG/JPG, bold logo + focal silhouette." },
    StorefrontPreset { id: "steam_main_capsule", platform: "Steam", width: 1232, height: 706, require_alpha: false, forbid_alpha: true, notes: "Steam Main Capsule (2x retina; legacy 616x353). Must read cleanly at tiny store card scale." },
    StorefrontPreset { id: "steam_small_capsule", platform: "Steam", width: 462, height: 174, require_alpha: false, forbid_alpha: true, notes: "Steam Small Capsule (2x; legacy 231x87). High-contrast title + single hero icon." },
    StorefrontPreset { id: "steam_vertical_capsule", platform: "Steam", width: 748, height: 896, require_alpha: false, forbid_alpha: true, notes: "Steam Vertical Capsule / Library Cover (600x900 or 748x896)." },
    StorefrontPreset { id: "steam_library_hero", platform: "Steam", width: 3840, height: 1240, require_alpha: false, forbid_alpha: true, notes: "Steam Library Hero Banner (text-free wide focal art; center safe zone)." },
    StorefrontPreset { id: "steam_library_logo", platform: "Steam", width: 1280, height: 720, require_alpha: true, forbid_alpha: false, notes: "Steam Library Logo overlay: MUST have RGBA transparent background." },
    StorefrontPreset { id: "itch_cover", platform: "itch.io", width: 630, height: 500, require_alpha: false, forbid_alpha: false, notes: "itch.io standard cover (630x500 or 1260x1000 2x)." },
    StorefrontPreset { id: "itch_banner", platform: "itch.io", width: 1920, height: 480, require_alpha: false, forbid_alpha: false, notes: "itch.io project page header banner." },
    StorefrontPreset { id: "app_store_icon", platform: "Apple App Store", width: 1024, height: 1024, require_alpha: false, forbid_alpha: true, notes: "1024x1024 square opaque icon (iOS/macOS applies rounded squircle mask)." },
    StorefrontPreset { id: "play_store_icon", platform: "Google Play", width: 512, height: 512, require_alpha: false, forbid_alpha: false, notes: "512x512 high-res Google Play icon." },
    StorefrontPreset { id: "play_store_feature", platform: "Google Play", width: 1024, height: 500, require_alpha: false, forbid_alpha: true, notes: "Google Play Feature Graphic (1024x500 opaque; avoid bottom-edge text)." },
    StorefrontPreset { id: "switch_eshop_hero", platform: "Nintendo eShop", width: 1920, height: 1080, require_alpha: false, forbid_alpha: true, notes: "16:9 1080p console storefront hero key art." },
    StorefrontPreset { id: "discord_rich_icon", platform: "Discord / Social", width: 1024, height: 1024, require_alpha: false, forbid_alpha: false, notes: "1024x1024 high-contrast square community emblem." },
    StorefrontPreset { id: "og_social_card", platform: "Web / OpenGraph", width: 1200, height: 630, require_alpha: false, forbid_alpha: true, notes: "Web & social share preview card (1200x630)." },
];

pub fn resolve_storefront_preset(raw: &str) -> Option<&'static StorefrontPreset> {
    let needle = raw.trim().to_ascii_lowercase();
    STOREFRONT_PRESETS
        .iter()
        .find(|p| p.id == needle || p.id.replace('_', "") == needle.replace('_', ""))
}

pub fn list_storefront_presets_json() -> Vec<Value> {
    STOREFRONT_PRESETS
        .iter()
        .map(|p| {
            json!({
                "preset": p.id,
                "platform": p.platform,
                "dimensions": [p.width, p.height],
                "requireAlpha": p.require_alpha,
                "forbidAlpha": p.forbid_alpha,
                "notes": p.notes,
            })
        })
        .collect()
}

/// Verifies an image binary against an exact storefront capsule/icon preset (allowing exact 1x or 0.5x/2x aspect match).
pub fn verify_storefront_asset(bytes: &[u8], preset_slug: &str) -> Result<Value, String> {
    let preset = resolve_storefront_preset(preset_slug).ok_or_else(|| {
        format!("Unknown storefront preset '{preset_slug}'; expected steam_header | steam_main_capsule | steam_library_logo | itch_cover | app_store_icon | play_store_icon | play_store_feature | switch_eshop_hero | og_social_card")
    })?;
    let base = audit_game_image_asset(bytes, preset.require_alpha, false, None);
    let w = base["width"].as_u64().unwrap_or(0) as u32;
    let h = base["height"].as_u64().unwrap_or(0) as u32;
    let has_alpha = base["hasAlphaChannel"].as_bool().unwrap_or(false);

    let mut findings: Vec<String> = base["findings"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let exact_match = w == preset.width && h == preset.height;
    let half_match = w * 2 == preset.width && h * 2 == preset.height;
    let double_match = w == preset.width * 2 && h == preset.height * 2;
    if !(exact_match || half_match || double_match) {
        findings.push(format!(
            "Storefront '{}' expects {}x{} (or exact 0.5x/2x scale), got {}x{}",
            preset.id, preset.width, preset.height, w, h
        ));
    }
    if preset.forbid_alpha && has_alpha {
        findings.push(format!("Storefront '{}' forbids alpha transparency (export opaque RGB PNG/JPG)", preset.id));
    }

    Ok(json!({
        "action": "verify_storefront_asset",
        "preset": preset.id,
        "platform": preset.platform,
        "expectedDimensions": [preset.width, preset.height],
        "actualDimensions": [w, h],
        "scaleMatch": if exact_match { "1x_exact" } else if double_match { "2x_retina" } else if half_match { "0.5x_legacy" } else { "mismatch" },
        "passed": findings.is_empty(),
        "notes": preset.notes,
        "imageAudit": base,
        "findings": findings,
    }))
}

/// Deterministic Shelf-Packing Power-of-Two Texture Atlas Planner producing engine-ready
/// UV rectangles, packing efficiency %, draw-call savings, and VRAM footprint.
pub fn plan_sprite_atlas(sprites: &[(String, u32, u32)], max_dim: u32, padding_px: u32) -> Value {
    let max_d = max_dim.clamp(256, 4096).next_power_of_two();
    let pad = padding_px.clamp(0, 16);
    let mut sorted: Vec<(String, u32, u32)> = sprites
        .iter()
        .filter(|(_, w, h)| *w > 0 && *h > 0)
        .cloned()
        .collect();
    // Sort tallest-first for high Shelf-Pack efficiency
    sorted.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.1.cmp(&a.1)));

    let total_area: u64 = sorted.iter().map(|(_, w, h)| (*w as u64 + pad as u64) * (*h as u64 + pad as u64)).sum();
    let mut atlas_dim = 256u32;
    while atlas_dim < max_d && ((atlas_dim as u64) * (atlas_dim as u64)) < total_area {
        atlas_dim *= 2;
    }

    let mut placements = Vec::new();
    let mut page = 0usize;
    let mut cur_x = pad;
    let mut cur_y = pad;
    let mut shelf_h = 0u32;
    let mut used_area: u64 = 0;

    for (name, w, h) in &sorted {
        if (*w + pad * 2 > atlas_dim || *h + pad * 2 > atlas_dim)
            && atlas_dim < max_d {
                atlas_dim = (*w.max(h) + pad * 2).next_power_of_two().min(max_d);
            }
        if cur_x + *w + pad > atlas_dim {
            cur_x = pad;
            cur_y += shelf_h + pad;
            shelf_h = 0;
        }
        if cur_y + *h + pad > atlas_dim {
            page += 1;
            cur_x = pad;
            cur_y = pad;
            shelf_h = 0;
        }
        placements.push(json!({
            "name": name,
            "page": page,
            "frame": { "x": cur_x, "y": cur_y, "w": w, "h": h },
            "uv": [
                ((cur_x as f64 / atlas_dim as f64) * 10000.0).round() / 10000.0,
                ((cur_y as f64 / atlas_dim as f64) * 10000.0).round() / 10000.0,
                ((*w as f64 / atlas_dim as f64) * 10000.0).round() / 10000.0,
                ((*h as f64 / atlas_dim as f64) * 10000.0).round() / 10000.0,
            ]
        }));
        cur_x += *w + pad;
        shelf_h = shelf_h.max(*h);
        used_area += (*w as u64) * (*h as u64);
    }

    let pages = if placements.is_empty() { 0 } else { page + 1 };
    let total_atlas_px = (pages as u64) * (atlas_dim as u64) * (atlas_dim as u64);
    let efficiency_pct = if total_atlas_px > 0 {
        ((used_area as f64 / total_atlas_px as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let vram_mb = (((total_atlas_px as f64) * 4.0 * 1.333) / (1024.0 * 1024.0) * 1000.0).round() / 1000.0;

    json!({
        "action": "plan_sprite_atlas",
        "spriteCount": placements.len(),
        "atlasDimensions": [atlas_dim, atlas_dim],
        "paddingExtrudePx": pad,
        "atlasPages": pages,
        "packingEfficiencyPercent": efficiency_pct,
        "drawCallReduction": format!("{} -> {} draw call(s)", placements.len(), pages),
        "estimatedAtlasVramMb": vram_mb,
        "frames": placements,
    })
}

/// Audits animation clip frame-budgets (`startupFrames`, `activeFrames`, `recoveryFrames`, `fps`)
/// against human visual reaction floors (`>= 200ms` for enemy attack telegraphs).
pub fn audit_animation_frame_timing(animations: &[Value]) -> Value {
    let mut findings = Vec::new();
    let mut critique = Vec::new();
    let mut clips = Vec::new();

    for anim in animations {
        let name = anim.get("name").and_then(Value::as_str).unwrap_or("clip");
        let role = anim.get("role").and_then(Value::as_str).unwrap_or("generic").to_ascii_lowercase();
        let fps = anim.get("fps").and_then(Value::as_f64).unwrap_or(12.0).max(1.0);
        let startup = anim.get("startupFrames").or_else(|| anim.get("startup_frames")).and_then(Value::as_u64).unwrap_or(0);
        let active = anim.get("activeFrames").or_else(|| anim.get("active_frames")).and_then(Value::as_u64).unwrap_or(0);
        let recovery = anim.get("recoveryFrames").or_else(|| anim.get("recovery_frames")).and_then(Value::as_u64).unwrap_or(0);
        let startup_ms = ((startup as f64 / fps) * 1000.0).round();
        let total_frames = startup + active + recovery;

        if (role.contains("enemy") || role.contains("boss") || role.contains("hazard")) && startup > 0 && startup_ms < 200.0 {
            findings.push(format!(
                "Animation '{name}' startup is {startup_ms:.0}ms ({startup}f @ {fps}fps) — below 200ms human visual telegraph floor!"
            ));
        }
        if total_frames > 0 && fps < 6.0 {
            critique.push(format!("[P2 ELEVATION · Animation Polish] '{name}' runs at {fps}fps; target >= 8–12fps for responsive kinetic feel"));
        }
        clips.push(json!({
            "name": name,
            "role": role,
            "fps": fps,
            "frames": { "startup": startup, "active": active, "recovery": recovery, "total": total_frames },
            "startupMs": startup_ms,
        }));
    }

    json!({
        "clipsAudited": clips.len(),
        "passed": findings.is_empty(),
        "clips": clips,
        "findings": findings,
        "directorCritique": critique,
    })
}
