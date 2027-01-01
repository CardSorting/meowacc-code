// [LAYER: PLUMBING]
//! Zero-allocation static 24-Style Game Art & Audio Direction Factory (`GameArtStyleFactory`) +
//! Tandem Provider Router orchestrating Native Image/Voice (`xai_native` / `image-generator`),
//! Google Flow (`https://flow.google.com`), and Flow Music (`https://www.flowmusic.app/`).
//! Pure stateless logic, zero I/O.

use serde_json::{json, Value};

pub const GOOGLE_FLOW_URL: &str = "https://flow.google.com";
pub const FLOW_MUSIC_URL: &str = "https://www.flowmusic.app/";

/// Contract implemented by every canonical game art & audio style profile.
pub trait GameArtStyleProfile: Send + Sync {
    fn style_id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn category(&self) -> &'static str;
    fn palette_hex(&self) -> &'static [&'static str];
    fn camera_projection(&self) -> &'static str;
    fn requires_alpha(&self) -> bool;
    fn require_pot_dimensions(&self) -> bool;
    fn default_bpm(&self) -> u32;
    fn default_musical_key(&self) -> &'static str;
    fn primary_provider(&self) -> &'static str;
    fn tandem_secondary(&self) -> &'static str;
    fn prompt_style_lock(&self) -> &'static str;
    fn negative_prompt_bans(&self) -> &'static str;
    fn exemplars(&self) -> &'static str;

    fn descriptor_json(&self) -> Value {
        json!({
            "style": self.style_id(),
            "displayName": self.display_name(),
            "category": self.category(),
            "paletteHex": self.palette_hex(),
            "cameraProjection": self.camera_projection(),
            "requiresAlpha": self.requires_alpha(),
            "requirePowerOfTwo": self.require_pot_dimensions(),
            "audioAnchor": { "bpm": self.default_bpm(), "key": self.default_musical_key(), "lufsTarget": -16.0 },
            "tandemProviders": {
                "primary": self.primary_provider(),
                "secondary": self.tandem_secondary(),
                "googleFlowUrl": GOOGLE_FLOW_URL,
                "flowMusicUrl": FLOW_MUSIC_URL,
            },
            "promptStyleLock": self.prompt_style_lock(),
            "negativePromptBans": self.negative_prompt_bans(),
            "exemplars": self.exemplars(),
        })
    }

    fn compact_json(&self) -> Value {
        json!({
            "style": self.style_id(),
            "displayName": self.display_name(),
            "category": self.category(),
            "primaryProvider": self.primary_provider(),
            "exemplars": self.exemplars(),
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GameArtStyleSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub cat: &'static str,
    pub palette: &'static [&'static str],
    pub camera: &'static str,
    pub alpha: bool,
    pub pot: bool,
    pub bpm: u32,
    pub key: &'static str,
    pub primary: &'static str,
    pub secondary: &'static str,
    pub aliases: &'static [&'static str],
    pub lock: &'static str,
    pub bans: &'static str,
    pub exemplars: &'static str,
}

impl GameArtStyleProfile for GameArtStyleSpec {
    fn style_id(&self) -> &'static str { self.id }
    fn display_name(&self) -> &'static str { self.name }
    fn category(&self) -> &'static str { self.cat }
    fn palette_hex(&self) -> &'static [&'static str] { self.palette }
    fn camera_projection(&self) -> &'static str { self.camera }
    fn requires_alpha(&self) -> bool { self.alpha }
    fn require_pot_dimensions(&self) -> bool { self.pot }
    fn default_bpm(&self) -> u32 { self.bpm }
    fn default_musical_key(&self) -> &'static str { self.key }
    fn primary_provider(&self) -> &'static str { self.primary }
    fn tandem_secondary(&self) -> &'static str { self.secondary }
    fn prompt_style_lock(&self) -> &'static str { self.lock }
    fn negative_prompt_bans(&self) -> &'static str { self.bans }
    fn exemplars(&self) -> &'static str { self.exemplars }
}

macro_rules! art_style {
    ($id:expr, $name:expr, $cat:expr, $pal:expr, $cam:expr, ($al:expr, $pot:expr), ($bpm:expr, $key:expr), ($p1:expr, $p2:expr), $alias:expr, $lock:expr, $bans:expr, $ex:expr) => {
        GameArtStyleSpec {
            id: $id, name: $name, cat: $cat, palette: $pal, camera: $cam,
            alpha: $al, pot: $pot, bpm: $bpm, key: $key, primary: $p1, secondary: $p2,
            aliases: $alias, lock: $lock, bans: $bans, exemplars: $ex,
        }
    };
}

pub static GAME_ART_STYLE_SPECS: &[GameArtStyleSpec] = &[
    art_style!("hi_bit_pixel_16", "Hi-Bit 16/32-Bit Crisp Pixel Art", "pixel_sprite_2d", &["#14182E", "#3B2D5F", "#E6482E", "#F4B41B", "#F4F4F4"], "orthographic_side_or_topdown", (true, true), (132, "D minor"), ("xai_native", "google_flow"), &["pixel", "pixel art", "16bit", "32bit", "hi-bit", "dead cells"], "Crisp pixel clusters, 1px dark selective outline, zero anti-aliasing blur, strict 16-color indexed feel, strong silhouette readability.", "no sub-pixel blur, no painterly gradients, no baked UI text, no watermarks, no 3D perspective distortion", "Sea of Stars, Hyper Light Drifter, Dead Cells"),
    art_style!("celeste_crisp_pixel", "Minimalist Precision Platformer Pixel", "pixel_sprite_2d", &["#0F172A", "#38BDF8", "#F43F5E", "#FDE047", "#F8FAFC"], "orthographic_2d_side", (true, true), (144, "E minor"), ("xai_native", "google_flow"), &["celeste", "8bit", "pico8", "platformer pixel"], "Compact 16x16/32x32 readable sprites, bold primary silhouette colors against cool atmospheric backdrops, razor-sharp hazard contrast.", "no cluttered micro-noise, no muddy low-contrast backgrounds, no baked text", "Celeste, Shovel Knight, TowerFall"),
    art_style!("hand_painted_isometric_hades", "Hand-Painted Isometric Mythic Ink", "illustration_key_art", &["#120E1A", "#8B1E3F", "#F59E0B", "#34D399", "#FFF1E6"], "isometric_2_1_dimetric", (true, false), (136, "F# minor"), ("google_flow", "xai_native"), &["hades", "supergiant", "isometric", "hand painted", "mythic"], "Bold black comic-ink contours, dramatic jewel-tone rim lighting, expressive painterly brush strokes, vibrant focal glow.", "no flat generic AI plastic sheen, no baked text, no watermark, no muddy gray midtones", "Hades, Hades II, Bastion, Transistor"),
    art_style!("ink_wash_metroidvania", "Hand-Drawn Ink & Atmospheric Wash", "pixel_sprite_2d", &["#0B0F19", "#1E293B", "#94A3B8", "#E2E8F0", "#F59E0B"], "orthographic_2d_side", (true, false), (108, "C minor"), ("google_flow", "xai_native"), &["hollow knight", "ink", "hand drawn", "metroidvania", "gothic 2d"], "Crisp hand-inked contours, layered atmospheric fog depth, stark white/gold character silhouettes against deep indigo caves.", "no photoreal textures, no neon clutter, no baked UI text", "Hollow Knight, Silksong, Nine Sols"),
    art_style!("hd_2d_diorama", "HD-2D Pixel Diorama with Tilt-Shift Lighting", "illustration_key_art", &["#1A1412", "#6B4423", "#D97706", "#38BDF8", "#FEF3C7"], "angled_diorama_3_4", (false, true), (112, "G major"), ("google_flow", "xai_native"), &["hd-2d", "hd2d", "octopath", "diorama"], "Crisp pixel sprites integrated into volumetric warm lantern light, shallow tilt-shift diorama depth, tactile wood/stone textures.", "no inconsistent lighting direction, no baked HUD, no watermarks", "Octopath Traveler II, Triangle Strategy"),
    art_style!("cel_shaded_anime_stylized", "Stylized Cel-Shaded Anime Action", "illustration_key_art", &["#111827", "#6366F1", "#EC4899", "#22D3EE", "#FFFFFF"], "dynamic_3_4_or_hero", (true, false), (140, "A minor"), ("google_flow", "xai_native"), &["anime", "cel shaded", "guilty gear", "hi-fi rush", "persona"], "Razor-sharp two-tone cel shadows, graphic speedlines, vibrant saturated focal accents, dynamic foreshortened pose silhouettes.", "no blurry airbrush gradients, no extra limbs, no gibberish baked text", "Guilty Gear Strive, Hi-Fi Rush, Persona 5"),
    art_style!("dark_fantasy_painterly_souls", "Dark Fantasy Oil-Painterly Monumental", "illustration_key_art", &["#0A0A0C", "#292524", "#78350F", "#D97706", "#E7E5E4"], "cinematic_low_angle", (false, true), (92, "D minor"), ("google_flow", "xai_native"), &["souls", "elden ring", "dark fantasy", "oil painting", "gothic"], "Chiaroscuro gold-on-obsidian lighting, weathered stone and wrought iron textures, monumental silhouette scale, painterly impasto brushwork.", "no cartoon proportions, no neon colors, no watermark, no text", "Elden Ring, Dark Souls III, Blasphemous"),
    art_style!("neon_cyberpunk_synthwave", "Neon Cyberpunk & Noir Holographics", "illustration_key_art", &["#070913", "#1E1B4B", "#06B6D4", "#F43F5E", "#FDE047"], "isometric_or_cinematic", (true, true), (126, "C# minor"), ("google_flow", "xai_native"), &["cyberpunk", "neon", "synthwave", "sci-fi", "scifi"], "Rain-slick reflections, crisp cyan/magenta rim lights on dark slate silhouettes, diegetic holographic light blooms, high readability.", "no unreadable visual noise, no gibberish neon text signs, no watermark", "Katana ZERO, Ghostrunner, Cyberpunk 2077"),
    art_style!("cozy_watercolor_storybook", "Cozy Watercolor & Warm Storybook Gouache", "illustration_key_art", &["#FDF6EC", "#E9C46A", "#2A9D8F", "#E76F51", "#264653"], "topdown_3_4_cozy", (true, false), (96, "F major"), ("google_flow", "xai_native"), &["cozy", "watercolor", "storybook", "gouache", "stardew", "ghibli"], "Soft sunlit gouache brushwork, warm cream paper grain, friendly rounded silhouettes, inviting organic foliage and cottage details.", "no harsh black shadows, no horror grunge, no baked text", "Spiritfarer, Gris, Stardew Valley, Ori"),
    art_style!("low_poly_retro_psx", "Stylized Low-Poly Retro PS1/N64", "pbr_3d_materials", &["#111827", "#4F46E5", "#10B981", "#F59E0B", "#E5E7EB"], "perspective_3d", (false, true), (122, "A minor"), ("xai_native", "google_flow"), &["low poly", "psx", "ps1", "retro 3d", "n64"], "Clean faceted geometry, crunchy nearest-neighbor 128x128/256x256 textures, bold vertex-color lighting, unmistakable shape language.", "no high-res photoreal bump maps, no blurry upscale artifacts, no text", "Signalis, Ultrakill, Tunic, Dredge"),
    art_style!("vector_flat_minimal_tactics", "Crisp Geometric Vector & Clean Tactics", "ui_hud_icons", &["#0F172A", "#1E293B", "#38BDF8", "#F97316", "#F8FAFC"], "isometric_or_flat_ui", (true, true), (116, "E minor"), ("xai_native", "image_generator"), &["vector", "minimal", "tactics", "flat", "clean", "mini metro"], "Razor-clean vector geometry, high-contrast colorblind-safe iconography, bold shape differentiation, zero decorative clutter.", "no noisy grunge textures, no fuzzy edges, no baked text labels", "Into the Breach, Mini Metro, Monument Valley"),
    art_style!("comic_halftone_pop", "Bold Comic-Book Halftone & Ink Pop", "illustration_key_art", &["#111111", "#EF4444", "#3B82F6", "#FACC15", "#FFFFFF"], "dynamic_comic_angle", (true, false), (138, "G minor"), ("google_flow", "xai_native"), &["comic", "halftone", "pop art", "spiderverse", "borderlands"], "Heavy ink crosshatching, Ben-Day halftone shadow dots, explosive primary color pop, graphic silhouette clarity.", "no baked speech bubbles or text captions, no watermark", "Hi-Fi Rush, Marvel Snap, Borderlands"),
    art_style!("photoreal_pbr_cinematic", "AAA Photoreal PBR Material & Cinematic Art", "pbr_3d_materials", &["#141414", "#3F3F46", "#71717A", "#D4D4D8", "#B45309"], "cinematic_perspective", (false, true), (100, "C minor"), ("google_flow", "xai_native"), &["pbr", "photoreal", "unreal", "aaa", "3d material", "tileable"], "Physically plausible roughness/metallic separation, seamless tileable surface geometry, neutral albedo without baked directional shadows.", "no baked harsh shadows in albedo, no visible tiling seams, no text", "Alan Wake 2, Returnal, Resident Evil"),
    art_style!("claymation_tactile_diorama", "Tactile Stop-Motion Clay & Felt Diorama", "illustration_key_art", &["#1F1916", "#D97757", "#6B9080", "#F6BD60", "#F7EDE2"], "macro_diorama", (true, false), (104, "C major"), ("google_flow", "xai_native"), &["clay", "claymation", "stop motion", "felt", "tactile"], "Subtle fingerprint clay texture, warm studio miniature key lighting, soft bounce shadows, charming handcrafted miniature scale.", "no sterile CGI plastic, no baked text, no watermark", "Kirby and the Rainbow Curse, Harold Halibut"),
    art_style!("paper_cutout_origami", "Layered Paper-Cutout & Diorama Shadowbox", "illustration_key_art", &["#1B1B2F", "#E43F5A", "#162447", "#F7D08A", "#FAF3E0"], "flat_layered_2_5d", (true, false), (110, "D major"), ("google_flow", "xai_native"), &["paper", "origami", "paper mario", "cutout"], "Crisp cardstock deckled edges, subtle drop shadows separating parallax paper planes, tactile matte fiber grain.", "no glossy metallic shaders, no baked text", "Paper Mario, Tearaway, Wildermyth"),
    art_style!("crt_arcade_shmup", "High-Contrast CRT Arcade Bullet-Hell", "pixel_sprite_2d", &["#05050A", "#FF0055", "#00F5D4", "#FEE440", "#FFFFFF"], "topdown_vertical_2d", (true, true), (156, "F minor"), ("xai_native", "google_flow"), &["arcade", "shmup", "bullet hell", "crt", "retro shooter"], "Dark muted playfield background so luminous white-cored projectiles and player hitboxes pop instantaneously.", "no bright busy backgrounds competing with bullets, no baked text", "Ikaruga, Geometry Wars, ZeroRanger"),
    art_style!("tabletop_card_foil_frame", "Collector Card Frame & Deckbuilder Iconography", "ui_hud_icons", &["#14111D", "#7C3AED", "#F59E0B", "#10B981", "#F8FAFC"], "front_flat_card_art", (true, false), (118, "B minor"), ("google_flow", "xai_native"), &["card", "deckbuilder", "balatro", "slay the spire", "tcg", "frame"], "Text-free central focal illustration with generous border margin for crisp vector typography overlay, instant rarity color+shape silhouette.", "no baked gibberish card text or numbers, no watermarks", "Slay the Spire, Balatro, Magic: The Gathering"),
    art_style!("horror_gritty_analog", "Analog Survival Horror & Low-Key Flashlight", "illustration_key_art", &["#050608", "#1C1F24", "#4A5568", "#9B2C2C", "#CBD5E0"], "claustrophobic_cinematic", (false, true), (82, "F# minor"), ("google_flow", "xai_native"), &["horror", "analog", "silent hill", "resident evil", "signalis"], "Oppressive darkness with razor-focused flashlight pools, subtle film grain, distressed industrial rust, unmistakable red/amber danger cues.", "no bright cheerful lighting, no cartoon eyes, no baked text", "Signalis, Resident Evil 2, Silent Hill 2"),
    art_style!("sci_fi_holographic_hud", "Crisp Diegetic HUD, Badges & Controller Glyphs", "ui_hud_icons", &["#090D16", "#1E293B", "#38BDF8", "#34D399", "#F59E0B"], "flat_orthographic_ui", (true, true), (120, "A minor"), ("xai_native", "image_generator"), &["hud", "ui", "icons", "glyphs", "9-slice", "inventory"], "High-contrast 64x64/128x128/256x256 icon silhouettes on clean transparent background, 9-slice-friendly modular corners, colorblind-distinct shapes.", "no tiny illegible 1px text inside icons, no opaque white box backgrounds", "Dead Space, Destiny 2, Hades UI, Steam Deck"),
    art_style!("orchestral_adaptive_stems", "Adaptive Orchestral & Hybrid Cinematic Stems", "audio_music", &["#1E1B4B", "#D97706"], "audio_stereo_48khz", (false, false), (116, "D minor"), ("flow_music", "xai_native"), &["orchestral", "bgm", "soundtrack", "adaptive music", "symphonic", "boss music"], "Seamless bar-aligned vertical remix stems (Explore / Combat / Boss / Safe-Room), shared BPM & key, -16 LUFS mastered headroom, zero lyrics.", "no vocals or spoken words, no sudden tempo drift, no fade-out tail breaking loop seam", "Hades (Darren Korb), Hollow Knight (Christopher Larkin), Zelda"),
    art_style!("chiptune_fm_retro_audio", "Chiptune / FM Synth Retro Game Audio", "audio_music", &["#0F172A", "#22D3EE"], "audio_stereo_44khz", (false, false), (140, "E minor"), ("flow_music", "xai_native"), &["chiptune", "8bit music", "retro audio", "synth", "fm"], "Punchy square/triangle/FM leads, crisp arpeggiated bassline, exact 8/16-bar seamless loop boundary, high rhythmic clarity.", "no vocals, no muddy sub-bass clipping, no non-looping outro", "Celeste (Lena Raine), Shovel Knight, Undertale"),
    art_style!("lo_fi_cozy_acoustic_audio", "Cozy Acoustic, Piano & Lo-Fi Ambient Loops", "audio_music", &["#FDF6EC", "#2A9D8F"], "audio_stereo_48khz", (false, false), (88, "F major"), ("flow_music", "xai_native"), &["cozy music", "lofi", "lo-fi", "acoustic", "piano", "ambient"], "Warm felt piano, acoustic guitar, soft marimba/strings, gentle dynamic breathing room for extended non-fatiguing play sessions.", "no harsh high-frequency ear fatigue, no vocals, no jarring volume spikes", "Stardew Valley, Animal Crossing, A Short Hike"),
    art_style!("industrial_dark_synth_audio", "Industrial Dark Synth & Driving Action Beats", "audio_music", &["#070913", "#F43F5E"], "audio_stereo_48khz", (false, false), (128, "C# minor"), ("flow_music", "xai_native"), &["dark synth", "industrial", "cyberpunk music", "doom", "electronic"], "Tight sidechained analog bass, crisp percussion transients, layered combat intensity stem ready for real-time crossfading.", "no lyrics, no clipped distortion above -1 dBTP, no abrupt silence gap", "DOOM Eternal, Katana ZERO, Hotline Miami"),
    art_style!("foley_tactile_sfx_suite", "Tactile Foley, Combat Hit-Confirm & UI Micro-SFX", "audio_music", &["#111827", "#34D399"], "audio_mono_48khz", (false, false), (120, "C major"), ("flow_music", "xai_native"), &["sfx", "foley", "sound effects", "ui sound", "voice"], "Ultra-tight <300ms transients for UI hover/click/confirm and combat impact/parry/pickup, clean silence trim, mono-compatible for 3D spatialization.", "no long reverb tails muddying rapid clicks, no background hiss, no clipping", "Nintendo Switch UI, Street Fighter 6, Balatro"),
];

/// Resolves the optimal Tandem Provider Route (`google_flow` + `flow_music` + `xai_native` + `image-generator`)
/// for a specific asset kind (`sprite` | `tileset` | `key_art` | `cutscene` | `icon` | `pbr_texture` | `bgm_stem` | `sfx` | `voice`).
pub fn resolve_tandem_provider_route(asset_kind: &str, preference: Option<&str>) -> Value {
    let kind = asset_kind.trim().to_ascii_lowercase();
    let pref = preference.unwrap_or("tandem").trim().to_ascii_lowercase();

    match kind.as_str() {
        "bgm" | "bgm_stem" | "music" | "soundtrack" | "ambient" | "stinger" | "sfx" => json!({
            "assetKind": kind,
            "mode": "flow_music_primary",
            "primary": {
                "provider": "flow_music",
                "url": FLOW_MUSIC_URL,
                "botId": "game-asset-creator",
                "requiresGui": true,
                "workflow": [
                    format!("browser_use(action='navigate', url='{FLOW_MUSIC_URL}')"),
                    "Enter locked BPM/Key/Loop prompt in Flow Music studio & generate track/stem",
                    "browser_use(action='collect_download', filename='latest', file_path='<target_path>')"
                ]
            },
            "tandemFallback": {
                "provider": "xai_native",
                "tool": "xai_native(action='text_to_speech')",
                "note": "Use xai_native TTS for voice cues/narrator barks; use Flow Music for all instrumental BGM stems & loops."
            }
        }),
        "voice" | "dialogue" | "narrator" | "bark" => json!({
            "assetKind": kind,
            "mode": "native_voice_primary",
            "primary": {
                "provider": "xai_native",
                "tool": "xai_native(action='text_to_speech', voice='eve|ara|rex|sal|leo', format='wav|mp3')",
                "requiresGui": false,
                "workflow": ["Invoke xai_native(action='text_to_speech') directly for crisp studio voice lines"]
            },
            "tandemFallback": {
                "provider": "flow_music",
                "url": FLOW_MUSIC_URL,
                "note": "Layer with Flow Music ambient bed in audio mixer."
            }
        }),
        "cutscene" | "trailer" | "animated_loop" | "video" => json!({
            "assetKind": kind,
            "mode": "google_flow_and_xai_video_tandem",
            "primary": {
                "provider": if pref == "native" { "xai_native" } else { "google_flow" },
                "url": GOOGLE_FLOW_URL,
                "tool": if pref == "native" { "xai_native(action='image_to_video', duration=6, resolution='720p')" } else { "browser_use(action='navigate', url='https://flow.google.com')" },
                "requiresGui": pref != "native",
                "workflow": [
                    format!("Generate keyframe in xai_native/Google Flow ({GOOGLE_FLOW_URL})"),
                    "Animate seamless loop or cutscene clip via Google Flow Video or xai_native(action='image_to_video')",
                    "Collect download into assets/video/ via browser_use(action='collect_download')"
                ]
            },
            "tandemFallback": {
                "provider": "xai_native",
                "tool": "xai_native(action='image_to_video')",
                "note": "Headless 6s/10s MP4 generation from workspace keyframe."
            }
        }),
        _ => json!({
            "assetKind": kind,
            "mode": if pref == "flow" { "google_flow_primary" } else if pref == "native" { "xai_native_primary" } else { "tandem_flow_plus_native" },
            "primary": {
                "provider": if pref == "native" { "xai_native" } else { "google_flow" },
                "url": GOOGLE_FLOW_URL,
                "tool": if pref == "native" { "xai_native(action='generate_image')" } else { "browser_use(action='navigate', url='https://flow.google.com')" },
                "requiresGui": pref != "native",
                "workflow": [
                    format!("Option A (Google Flow Visual Studio): browser_use(action='navigate', url='{GOOGLE_FLOW_URL}') -> generate style-locked asset -> browser_use(action='collect_download', filename='latest', file_path='<target_path>')"),
                    "Option B (Native Headless): xai_native(action='generate_image') or multi-ref xai_native(action='edit_image', images=['assets/style_anchor.png']) / image-generator skill"
                ]
            },
            "tandemFallback": {
                "provider": "xai_native_and_image_generator",
                "tool": "xai_native(action='edit_image') | image-generator | deterministic SVG fallback",
                "note": "Use multi-reference edit_image anchored on hero/palette sheet for guaranteed cross-sprite consistency."
            }
        }),
    }
}

/// Zero-allocation Factory resolving explicit, inferred, or queried `GameArtStyleSpec` profiles.
pub struct GameArtStyleFactory;

impl GameArtStyleFactory {
    pub fn from_slug(raw: &str) -> Option<&'static GameArtStyleSpec> {
        let needle = raw.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return None;
        }
        GAME_ART_STYLE_SPECS
            .iter()
            .find(|s| s.id == needle || s.aliases.iter().any(|a| *a == needle))
    }

    pub fn resolve(explicit: Option<&str>, manifest: &Value) -> &'static GameArtStyleSpec {
        if let Some(slug) = explicit.filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("auto")) {
            if let Some(prof) = Self::from_slug(slug) {
                return prof;
            }
        }
        for ptr in ["/meta/style", "/artBible/style", "/style", "/metadata/style"] {
            if let Some(s) = manifest.pointer(ptr).and_then(Value::as_str) {
                if let Some(prof) = Self::from_slug(s) {
                    return prof;
                }
            }
        }
        &GAME_ART_STYLE_SPECS[2] // hand_painted_isometric_hades default
    }

    pub fn list_styles_compact() -> Vec<Value> {
        GAME_ART_STYLE_SPECS.iter().map(|s| s.compact_json()).collect()
    }

    pub fn search(query: &str, limit: usize) -> Vec<Value> {
        let q = query.trim().to_ascii_lowercase();
        let cap = limit.clamp(1, 24);
        GAME_ART_STYLE_SPECS
            .iter()
            .filter(|s| {
                q.is_empty()
                    || s.id.contains(&q)
                    || s.name.to_ascii_lowercase().contains(&q)
                    || s.cat.contains(&q)
                    || s.exemplars.to_ascii_lowercase().contains(&q)
                    || s.primary.contains(&q)
                    || s.aliases.iter().any(|a| a.contains(&q))
            })
            .take(cap)
            .map(|s| s.descriptor_json())
            .collect()
    }
}
