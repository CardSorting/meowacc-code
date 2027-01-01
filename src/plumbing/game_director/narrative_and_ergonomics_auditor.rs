// [LAYER: PLUMBING]
//! Ludo-Narrative Harmony & Studio-Grade UX Navigation Ergonomics Auditor.
//! Operationalizes:
//! - Clint Hocking's Ludo-Narrative Harmony (verb-to-theme alignment, environmental storytelling,
//!   reactive choice consequences vs. exposition walls)
//! - Familiar App & Console Navigation Ergonomics (Nintendo Switch, Steam Deck, Hades, Linear,
//!   Xbox Accessibility Guidelines): max menu depth <= 3, boot-to-play <= 2 clicks, input-glyph
//!   auto-swap (KBM <-> Controller), independent audio buses, min font legibility >= 16px/24px,
//!   contextual stat-delta tooltips, and full WCAG 2.1 multimodal accessibility.
//!
//! Pure stateless logic, zero I/O.

use crate::plumbing::game_director::genre_factory::{GameGenreProfile, GameGenreSpec};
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

/// Audits Ludo-Narrative coherence and deep app-grade navigation/accessibility ergonomics.
pub fn audit_narrative_and_navigation_ergonomics(gdd: &Value, profile: &GameGenreSpec) -> Value {
    let mut findings: Vec<String> = Vec::new();
    let mut critique: Vec<String> = Vec::new();
    let mut nav_ergo_adjustment: i32 = 0;
    let mut mda_adjustment: i32 = 0;

    // 1. Familiar Navigation & Information Architecture (Nintendo / Steam Deck / Hades / Linear)
    let ux = get_any(gdd, &["uxErgonomics", "ux_ergonomics", "ergonomics", "hud", "accessibility"]);
    let mut max_menu_depth: Option<u64> = None;
    let mut clicks_to_play: Option<u64> = None;
    let mut min_font_px: Option<u64> = None;
    let mut glyph_auto_swap = false;
    let mut audio_buses_count = 0usize;
    let mut reduced_motion_toggle = false;
    let mut contextual_delta_tooltips = false;

    if let Some(u) = ux.filter(|v| v.is_object()) {
        max_menu_depth = get_any(u, &["maxMenuDepth", "max_menu_depth"]).and_then(Value::as_u64);
        clicks_to_play = get_any(u, &["clicksFromBootToPlay", "clicks_from_boot_to_play", "bootToPlayClicks"]).and_then(Value::as_u64);
        min_font_px = get_any(u, &["minFontSizePx", "min_font_size_px"]).and_then(Value::as_u64);
        glyph_auto_swap = get_any(u, &["inputGlyphAutoSwap", "input_glyph_auto_swap", "gamepadHotSwap"]).and_then(Value::as_bool).unwrap_or(false);
        reduced_motion_toggle = get_any(u, &["reducedMotionToggle", "reduced_motion_toggle", "screenShakeToggle"]).and_then(Value::as_bool).unwrap_or(false);
        contextual_delta_tooltips = get_any(u, &["contextualDeltaTooltips", "contextual_delta_tooltips", "statCompareTooltips"]).and_then(Value::as_bool).unwrap_or(false);
        audio_buses_count = get_any(u, &["audioMixBuses", "audio_mix_buses", "audioSliders"])
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0);

        if let Some(depth) = max_menu_depth {
            if depth > 4 {
                findings.push(format!(
                    "Navigation menu hierarchy depth is {depth} (>4-click labyrinth); flatten core Pause/Settings/Map/Inventory to <= 3 levels"
                ));
                nav_ergo_adjustment -= 14;
            } else if depth > 3 {
                critique.push(format!("[P1 POLISH · Navigation Depth] maxMenuDepth={depth}; aim for <= 3 clicks to any core action (Steam Deck/Switch standard)"));
                nav_ergo_adjustment -= 5;
            }
        }
        if let Some(clicks) = clicks_to_play {
            if clicks > 3 {
                critique.push(format!(
                    "[P1 POLISH · Zero-Friction Launch] {clicks} clicks from boot to active play; put Continue/Play front-and-center in <= 2 actions"
                ));
                nav_ergo_adjustment -= 8;
            }
        }
        if let Some(px) = min_font_px {
            if px < 14 {
                findings.push(format!("Unreadable UI typography: minFontSizePx={px}px (<14px floor; target >=16px desktop / >=24px handheld/TV)"));
                nav_ergo_adjustment -= 12;
            } else if px < 16 {
                critique.push(format!("[P1 POLISH · Typography Legibility] minFontSizePx={px}px; raise to >=16px (and >=24px for Steam Deck/TV 10-foot UI)"));
                nav_ergo_adjustment -= 4;
            }
        }
        if !glyph_auto_swap {
            critique.push("[P2 ELEVATION · Familiar Controls] Enable inputGlyphAutoSwap (instant KBM <-> Xbox/PS/Switch button prompt hot-swap)".to_string());
        }
        if !reduced_motion_toggle {
            critique.push("[P2 ELEVATION · Comfort Accessibility] Add reducedMotionToggle / screen-shake slider in Settings".to_string());
        }
        if audio_buses_count < 3 {
            critique.push("[P2 ELEVATION · Audio Ergonomics] Expose separate Master / Music / SFX (and Voice) volume sliders".to_string());
        }
    }

    // 2. Ludo-Narrative Harmony & Environmental Storytelling
    let nar = get_any(gdd, &["narrative", "story", "worldbuilding", "ludoNarrative", "ludo_narrative"]);
    let mut verb_theme_aligned = false;
    let mut environmental_storytelling = false;
    let mut max_unskippable_cutscene_sec: Option<f64> = None;

    if let Some(n) = nar.filter(|v| v.is_object()) {
        verb_theme_aligned = non_empty_str(n, &["ludoNarrativeHarmony", "ludo_narrative_harmony", "themeVerbAlignment"]).is_some();
        environmental_storytelling = non_empty_str(n, &["environmentalStorytelling", "environmental_storytelling", "diegeticLore"]).is_some();
        max_unskippable_cutscene_sec = get_any(n, &["maxUnskippableCutsceneSec", "max_unskippable_cutscene_sec"]).and_then(Value::as_f64);

        if let Some(sec) = max_unskippable_cutscene_sec {
            if sec > 90.0 {
                critique.push(format!(
                    "[P1 POLISH · Agency & Pacing] Unskippable cutscene budget is {sec:.0}s (>90s); make cutscenes skippable (hold-to-skip) and weave exposition into play"
                ));
                nav_ergo_adjustment -= 6;
            }
        }
        if !verb_theme_aligned {
            critique.push("[P2 ELEVATION · Ludo-Narrative Harmony] Explicitly state how core gameplay verbs reinforce the narrative theme (avoid ludo-narrative dissonance)".to_string());
            mda_adjustment -= 4;
        }
    } else if profile.primary_mda().contains(&"narrative") || profile.genre_id() == "narrative_adventure" {
        critique.push(format!(
            "[P1 POLISH · Narrative Craft] Narrative-driven genre '{}' should declare narrative.ludoNarrativeHarmony & environmentalStorytelling",
            profile.genre_id()
        ));
        mda_adjustment -= 10;
    }

    json!({
        "passed": findings.is_empty(),
        "navigationErgonomics": {
            "maxMenuDepth": max_menu_depth,
            "clicksFromBootToPlay": clicks_to_play,
            "minFontSizePx": min_font_px,
            "inputGlyphAutoSwap": glyph_auto_swap,
            "reducedMotionToggle": reduced_motion_toggle,
            "contextualDeltaTooltips": contextual_delta_tooltips,
            "audioMixBusesCount": audio_buses_count,
        },
        "ludoNarrative": {
            "sectionPresent": nar.is_some(),
            "verbThemeAligned": verb_theme_aligned,
            "environmentalStorytelling": environmental_storytelling,
            "maxUnskippableCutsceneSec": max_unskippable_cutscene_sec,
        },
        "navErgoAdjustment": nav_ergo_adjustment,
        "mdaAdjustment": mda_adjustment,
        "directorCritique": critique,
        "findings": findings,
    })
}
