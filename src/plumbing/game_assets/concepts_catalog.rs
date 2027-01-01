// [LAYER: PLUMBING]
//! Interactive Game Art, Audio & Tandem Production Concepts Catalog (12 studio frameworks).
//! Powers `game_asset_audit(action='explain_concept')` with actionable workflows for Google Flow,
//! Flow Music, native `xai_native` / `image-generator`, sprite sheets, VRAM & adaptive stems.

use serde_json::{json, Value};

#[derive(Debug, Clone, Copy)]
pub struct GameAssetConcept {
    pub id: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub core_model: &'static str,
    pub audit_metrics: &'static str,
    pub anti_patterns: &'static str,
    pub checklist: &'static [&'static str],
}

impl GameAssetConcept {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "category": self.category,
            "coreModel": self.core_model,
            "auditMetrics": self.audit_metrics,
            "antiPatterns": self.anti_patterns,
            "checklist": self.checklist,
        })
    }

    pub fn compact_json(&self) -> Value {
        json!({ "id": self.id, "title": self.title, "category": self.category })
    }
}

pub static GAME_ASSET_CONCEPTS: &[GameAssetConcept] = &[
    GameAssetConcept {
        id: "art_bible_locks",
        title: "Art Bible Identity Locks (Palette, Lighting, Camera & Negative Bans)",
        category: "art_direction",
        core_model: "Cohesive games lock 5–8 master hex swatches, a single canonical lighting direction, a strict camera projection (orthographic 2D / 2:1 isometric / 3/4), and explicit negative-prompt bans before generating a single sprite or key-art plate.",
        audit_metrics: "artBible.paletteHex >= 3 valid hexes, lightingDirection, cameraProjection, negativePromptBans >= 2.",
        anti_patterns: "AI 'asset soup' where every enemy uses a different art style, lighting angle, or stroke weight.",
        checklist: &["Lock master 5-swatch palette hexes", "Pin one hero style-anchor image for multi-ref generation", "Ban baked text, watermarks, and mismatched perspective"],
    },
    GameAssetConcept {
        id: "silhouette_value_hierarchy",
        title: "Value Hierarchy & 3-Read Silhouette Contrast (Valve/Supergiant Standard)",
        category: "art_direction",
        core_model: "Gameplay-critical elements (player, enemies, hazards, pickups) occupy the highest value/saturation contrast tier; walkable floors stay mid-low value; parallax backgrounds stay low contrast so threats read in <100ms.",
        audit_metrics: "Alpha transparency verification on sprites/icons, colorblind-safe silhouette tags, figure-ground value separation.",
        anti_patterns: "Noisy hyper-detailed floors camouflaging projectiles; opaque rectangular white boxes behind sprites.",
        checklist: &["Squint-test sprites at 50% scale", "Ensure PNG RGBA/alpha channel on all sprites & UI icons", "Pair color coding with unique silhouette geometry"],
    },
    GameAssetConcept {
        id: "pixel_grid_and_pot",
        title: "Power-of-Two (POT) Textures & Sprite-Sheet Cell Divisibility",
        category: "sprites_2d",
        core_model: "GPU texture atlases and sprite sheets perform best at Power-of-Two dimensions (64..2048px) with exact integer frame divisibility (`width % cols == 0 && height % rows == 0`) and consistent texel density (no mixed-resolution 'mixels').",
        audit_metrics: "isPowerOfTwo, exact sprite-sheet divisibility, zero mixel distortion, nearest-neighbor crispness.",
        anti_patterns: "Arbitrary 1371x893 sprite sheets causing half-pixel bleed seams during animation.",
        checklist: &["Use POT canvas sizes (256/512/1024/2048)", "Verify exact frameWidth x cols == sheetWidth", "Keep uniform pixel scale across all 2D entities"],
    },
    GameAssetConcept {
        id: "sprite_atlas_and_vram",
        title: "Uncompressed GPU VRAM Budgeting & Mipmap Economics",
        category: "performance",
        core_model: "A compressed 200KB PNG at 4096x4096 still consumes ~64MB uncompressed RGBA8 GPU VRAM (~85MB with mipmaps!). Size every asset to its actual on-screen pixel footprint.",
        audit_metrics: "Estimated RGBA8+mipmap VRAM MB per asset and total workspace VRAM against domain budget ceiling.",
        anti_patterns: "Using 4K textures for 64px HUD icons or shipping 800MB of uncompressed sprites in a web canvas game.",
        checklist: &["Size UI icons to 64–256px, not 2048px", "Audit total VRAM MB via game_asset_audit(action='director_sweep')", "Use WebP/PNG-8/atlas packing for web delivery"],
    },
    GameAssetConcept {
        id: "tandem_flow_google_pipeline",
        title: "Tandem Google Flow (flow.google.com) + Native xAI / Image-Gen Visual Pipeline",
        category: "tandem_pipeline",
        core_model: "Combine Google Flow (https://flow.google.com) via browser_use for cinematic key art, Steam capsules, concept turnarounds, and animated cutscene loops WITH headless xai_native (generate_image / edit_image multi-ref / image_to_video) and image-generator skills for rapid batch iteration.",
        audit_metrics: "Every manifest slot carries a deterministic promptPack entry + browser_use collect_download target path.",
        anti_patterns: "Leaving downloaded images stranded in ~/Downloads or generating without Art Bible style locks.",
        checklist: &["Compile locked prompts with compile_prompt_pack", "Collect downloads directly into assets/ with collect_download", "Audit every saved asset for Shannon entropy & dimensions"],
    },
    GameAssetConcept {
        id: "tandem_flowmusic_pipeline",
        title: "Tandem Flow Music (flowmusic.app) Adaptive BGM & xAI Voice Pipeline",
        category: "tandem_pipeline",
        core_model: "Generate bar-aligned adaptive BGM stems (Explore, Combat, Boss, Safe-Room), seamless loop soundtracks, and stingers via Flow Music (https://www.flowmusic.app/) through browser_use + collect_download, paired with xai_native(action='text_to_speech') for character voice barks.",
        audit_metrics: "WAV/OGG/MP3/FLAC binary integrity, locked BPM/key, and <=0.5s duration parity across vertical-remix stems.",
        anti_patterns: "Mismatched BPM/key across combat & explore stems; non-looping fade-out endings that snap awkwardly.",
        checklist: &["Lock master BPM & musical key in audioBible", "Generate instrumental seamless loops on flowmusic.app", "Verify stem duration parity via game_asset_audit(action='director_sweep')"],
    },
    GameAssetConcept {
        id: "adaptive_music_stems",
        title: "Vertical Remix & Horizontal Resequencing Adaptive Game Audio",
        category: "audio",
        core_model: "Layer synchronized stems (ambient pad -> rhythm percussion -> intense lead) that crossfade smoothly on gameplay state changes without jarring cuts — the signature feel of Hades, Celeste, and Breath of the Wild.",
        audit_metrics: "Stem group duration parity (<= 0.5s delta), shared BPM/key, -16 LUFS integrated loudness target.",
        anti_patterns: "Hard-cutting abruptly between unrelated songs when entering or leaving combat.",
        checklist: &["Export Explore & Combat stems at identical bar count and BPM", "Keep headroom at -16 LUFS (-1 dBTP peak)", "Add short musical stingers for boss kills & level clears"],
    },
    GameAssetConcept {
        id: "sfx_transients_and_lufs",
        title: "Tactile SFX Transients, Pitch Randomization & Mono Spatialization",
        category: "audio",
        core_model: "Great game feel relies on ultra-tight (<300ms) impact/UI transients, slight pitch randomization (±5%) to prevent ear fatigue, and mono 48kHz SFX channels for clean 3D/2D stereo panning.",
        audit_metrics: "WAV sample rate (44.1/48kHz), mono SFX vs stereo BGM hygiene, zero empty/corrupt audio headers.",
        anti_patterns: "Long 2-second muddy reverb tails on rapid menu clicks or distorted 0dB clipped sound effects.",
        checklist: &["Trim leading silence to <5ms on combat/UI SFX", "Prefer mono WAV/OGG for positional SFX, stereo for BGM", "Expose independent Master/Music/SFX/Voice mix buses"],
    },
    GameAssetConcept {
        id: "steam_storefront_capsules",
        title: "Storefront Key Art & Capsule Geometry (Steam, itch.io, Mobile)",
        category: "key_art",
        core_model: "Storefront click-through rate hinges on unmistakable focal contrast at tiny thumbnail scales: Steam Header (460x215 / 920x430), Main Capsule (616x353 / 1232x706), itch.io Cover (630x500), App Icon (1024x1024).",
        audit_metrics: "Exact pixel dimensions/aspect ratio verified against storefront presets + Shannon entropy richness check.",
        anti_patterns: "Squishing a 16:9 screenshot into a 460x215 capsule or shipping flat low-entropy placeholder covers.",
        checklist: &["Keep logo + hero focal silhouette clear at 231x87 tiny scale", "Generate text-free key art first, then composite crisp vector title", "Verify exact pixel dimensions with audit_image_asset"],
    },
    GameAssetConcept {
        id: "nine_slice_ui_and_glyphs",
        title: "9-Slice Modular UI Frames & Hot-Swap Controller Prompt Glyphs",
        category: "ui_hud",
        core_model: "Build scalable panels with 9-slice corners and maintain matched icon sets for Keyboard/Mouse, Xbox, PlayStation, and Switch prompts so UI stays razor-sharp at 720p Steam Deck through 4K desktop.",
        audit_metrics: "Alpha transparency, POT icon sizing, colorblind-safe shapes, and heav3ns_pass HUD contrast.",
        anti_patterns: "Stretching rounded panels unevenly or hardcoding 'Press E' when a gamepad is connected.",
        checklist: &["Author clean transparent 9-slice panel corners", "Include KBM + Gamepad glyph icon set in manifest", "Pair HUD icons with clear contrast against busy game scenes"],
    },
    GameAssetConcept {
        id: "pbr_material_packing",
        title: "3D PBR Channel Packing (ORM: Occlusion / Roughness / Metallic)",
        category: "pbr_3d",
        core_model: "Pack scalar PBR maps into RGB channels (R=AO, G=Roughness, B=Metallic) alongside Albedo and Normal maps to cut texture samplers and VRAM by 60%.",
        audit_metrics: "POT dimensions (512..2048), complete Albedo+Normal+ORM map linkage, VRAM budget ceiling.",
        anti_patterns: "Baking directional sun shadows into Albedo maps or shipping 3 separate 4K grayscale textures.",
        checklist: &["Keep Albedo lighting-neutral", "Pack AO/Roughness/Metallic into one ORM texture", "Cap prop textures at 512–1024px and hero assets at 2048px"],
    },
    GameAssetConcept {
        id: "multi_ref_style_consistency",
        title: "Style-Anchor Multi-Reference Consistency Workflow",
        category: "tandem_pipeline",
        core_model: "Generate ONE ratified Style Anchor sheet first (in Google Flow or xai_native), lock it in assets/style_anchor.png, and pass it as a reference into xai_native(action='edit_image', images=['assets/style_anchor.png']) or Google Flow Ingredients-to-Image for every subsequent sprite, portrait, and tile.",
        audit_metrics: "manifest.artBible.styleAnchorPath presence and verified non-placeholder image bytes.",
        anti_patterns: "Generating 20 assets from independent cold text prompts without a visual anchor.",
        checklist: &["Ratify assets/style_anchor.png before batch generation", "Pass style anchor into every multi-ref edit_image / Flow Ingredients run", "Run visual QA via xai_native(action='analyze_image') + game_asset_audit"],
    },
];

pub fn list_concepts_compact() -> Vec<Value> {
    GAME_ASSET_CONCEPTS.iter().map(|c| c.compact_json()).collect()
}

pub fn search_concepts(query: &str, limit: usize) -> Vec<Value> {
    let q = query.trim().to_ascii_lowercase();
    let cap = limit.clamp(1, 12);
    GAME_ASSET_CONCEPTS
        .iter()
        .filter(|c| {
            q.is_empty()
                || c.id.contains(&q)
                || c.title.to_ascii_lowercase().contains(&q)
                || c.category.contains(&q)
                || c.core_model.to_ascii_lowercase().contains(&q)
        })
        .take(cap)
        .map(|c| c.to_json())
        .collect()
}
