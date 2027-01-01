// [LAYER: PLUMBING]
//! Pure stateless source-code, framework, persistence, audio, and visual asset auditor for real
//! game workspaces (Godot, Unity, Unreal, Bevy/Rust, Web Canvas/Phaser/Pixi/Three/Babylon/Kaplay,
//! Love2D, Pygame). Strips single-line comments to minimize heuristic false positives. Zero I/O.

use crate::plumbing::editorial_audit_leaf::audit_image_bytes;
use serde_json::{json, Value};

/// Lightweight descriptor for a workspace game source file passed in from Core.
#[derive(Debug, Clone)]
pub struct GameSourceSample {
    pub rel_path: String,
    pub content: String,
}

/// Lightweight descriptor for a workspace image/sprite/key-art asset passed in from Core.
#[derive(Debug, Clone)]
pub struct GameImageSample {
    pub rel_path: String,
    pub bytes: Vec<u8>,
}

/// Strips `//` and `#` comment-only lines so commented-out stubs don't trigger false positives.
fn strip_comment_lines(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with("--") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Detects specific JS/TS/Native game frameworks from source & manifest hints.
fn detect_frameworks(engine_kind: &str, combined_lower: &str) -> Vec<&'static str> {
    let mut fws: Vec<&'static str> = Vec::new();
    for (needle, label) in [
        ("phaser", "Phaser"),
        ("pixi", "PixiJS"),
        ("three", "Three.js"),
        ("babylon", "Babylon.js"),
        ("kaplay", "KAPLAY"),
        ("kaboom", "Kaboom.js"),
        ("excalibur", "Excalibur.js"),
        ("bevy", "Bevy"),
        ("macroquad", "Macroquad"),
        ("_physics_process", "Godot GDScript"),
        ("monobehaviour", "Unity C#"),
        ("love.update", "LÖVE2D"),
        ("pygame", "Pygame"),
    ] {
        if combined_lower.contains(needle) {
            fws.push(label);
        }
    }
    if fws.is_empty() && engine_kind != "gdd_only" {
        fws.push(match engine_kind {
            "godot" => "Godot",
            "unity" => "Unity",
            "unreal" => "Unreal Engine",
            "bevy_rust" => "Rust Engine",
            "love2d" => "LÖVE2D",
            "pygame_python" => "Pygame",
            _ => "HTML5 Canvas/WebGL",
        });
    }
    fws
}

/// Audits real game source files and media assets for fixed-timestep physics hygiene,
/// hot-loop GC/allocation churn, input ergonomics (action-maps, pause/restart/gamepad/mute),
/// persistence/save safety, kinetic game-feel juice hooks, and placeholder art detection.
pub fn audit_engine_artifacts(
    engine_kind: &str,
    sources: &[GameSourceSample],
    images: &[GameImageSample],
    audio_file_count: usize,
    require_realtime_feel: bool,
) -> Value {
    let mut findings: Vec<String> = Vec::new();
    let mut critique: Vec<String> = Vec::new();
    let mut feel_score: i32 = 100;
    let mut prod_score: i32 = 100;
    let mut ux_score: i32 = 100;

    let mut has_update_loop = false;
    let mut has_delta_time = false;
    let mut has_fixed_timestep = false;
    let mut has_input_mapping = false;
    let mut has_gamepad_support = false;
    let mut has_pause_or_escape = false;
    let mut has_restart_affordance = false;
    let mut has_audio_or_mute = audio_file_count > 0;
    let mut has_save_persistence = false;
    let mut has_juice_hooks = false;
    let mut has_accessibility_hook = false;
    let mut hot_loop_alloc_hits: Vec<String> = Vec::new();
    let mut combined_sig = String::new();

    for src in sources {
        let low = strip_comment_lines(&src.content).to_ascii_lowercase();
        if combined_sig.len() < 16_384 {
            combined_sig.push_str(&low[..low.len().min(4096)]);
        }
        let is_loop_file = low.contains("requestanimationframe")
            || low.contains("_physics_process")
            || low.contains("_process(")
            || low.contains("fixedupdate")
            || low.contains("void update(")
            || low.contains("fn update")
            || low.contains("love.update")
            || low.contains("tick(")
            || low.contains("gameloop")
            || low.contains("game_loop");
        if is_loop_file {
            has_update_loop = true;
            if low.contains("delta") || low.contains("dt") || low.contains("time.deltatime") || low.contains("timestep") {
                has_delta_time = true;
            }
            if low.contains("_physics_process")
                || low.contains("fixedupdate")
                || low.contains("fixed_dt")
                || low.contains("fixed_step")
                || low.contains("accumulator")
                || low.contains("fixed_time")
            {
                has_fixed_timestep = true;
            }
            if (low.contains("new audio(") || low.contains("new image(") || low.contains("document.createelement"))
                && !low.contains("pool")
            {
                hot_loop_alloc_hits.push(src.rel_path.clone());
            }
        }
        if low.contains("input.is_action")
            || low.contains("inputaction")
            || low.contains("keybindings")
            || low.contains("keymap")
            || low.contains("actionmap")
            || low.contains("input_map")
            || low.contains("[input]")
        {
            has_input_mapping = true;
        }
        if low.contains("gamepad") || low.contains("getgamepads") || low.contains("joypad") || low.contains("controller") {
            has_gamepad_support = true;
        }
        if low.contains("escape") || low.contains("pause") || low.contains("ispaused") || low.contains("is_paused") {
            has_pause_or_escape = true;
        }
        if low.contains("restart") || low.contains("retry") || low.contains("resetgame") || low.contains("reset_run") {
            has_restart_affordance = true;
        }
        if low.contains("audiocontext") || low.contains("audio") || low.contains("sfx") || low.contains("sound") || low.contains("mute") {
            has_audio_or_mute = true;
        }
        if low.contains("localstorage")
            || low.contains("savegame")
            || low.contains("save_game")
            || low.contains("save_state")
            || low.contains("playerprefs")
            || low.contains("configfile")
            || low.contains("autosave")
        {
            has_save_persistence = true;
        }
        if low.contains("hitstop")
            || low.contains("shake")
            || low.contains("coyote")
            || low.contains("inputbuffer")
            || low.contains("input_buffer")
            || low.contains("particle")
            || low.contains("tween")
            || low.contains("easing")
        {
            has_juice_hooks = true;
        }
        if low.contains("colorblind")
            || low.contains("reducedmotion")
            || low.contains("reduced_motion")
            || low.contains("subtitle")
            || low.contains("assistmode")
            || low.contains("remap")
            || low.contains("aria-label")
        {
            has_accessibility_hook = true;
        }
    }

    let frameworks = detect_frameworks(engine_kind, &combined_sig);

    if sources.is_empty() {
        findings.push(format!("No game source scripts discovered for engine '{engine_kind}'"));
        prod_score -= 35;
    } else {
        if has_update_loop && !has_delta_time && !has_fixed_timestep {
            findings.push("Game update loop lacks delta-time / fixed-timestep scaling (frame-rate-dependent physics bug)".to_string());
            feel_score -= 22;
            prod_score -= 18;
        } else if require_realtime_feel && has_update_loop && !has_fixed_timestep {
            critique.push("[P1 POLISH · Physics Determinism] Realtime game uses variable delta-time without a fixed-timestep accumulator; add fixed-step physics for crisp jump/collision consistency".to_string());
            feel_score -= 8;
        }
        if !hot_loop_alloc_hits.is_empty() {
            critique.push(format!(
                "[P1 POLISH · Frame Budget] Potential per-frame resource/DOM allocation inside loop file(s): {}; use object pooling / preloading",
                hot_loop_alloc_hits.join(", ")
            ));
            prod_score -= 10;
        }
        if !has_pause_or_escape {
            critique.push("[P1 POLISH · Navigation Ergonomics] No Pause / Escape handler detected in game scripts; players expect instant Esc/Start pause".to_string());
            ux_score -= 12;
        }
        if !has_restart_affordance {
            critique.push("[P2 ELEVATION · Flow Ergonomics] Add instant 1-key Quick-Restart / Retry flow (Celeste/Hades standard)".to_string());
            ux_score -= 6;
        }
        if !has_input_mapping {
            critique.push("[P2 ELEVATION · Controls] Use an action-mapped InputMap / keybinding layer instead of raw hardcoded keys to unlock remapping & gamepad parity".to_string());
            ux_score -= 8;
        }
        if !has_audio_or_mute {
            critique.push("[P1 POLISH · Sensory Feedback] No SFX/audio or mute hook detected; audio feedback doubles perceived game feel".to_string());
            feel_score -= 12;
        }
        if !has_save_persistence {
            critique.push("[P2 ELEVATION · Persistence] Add crash-safe settings/progress persistence (localStorage/SaveGame/ConfigFile)".to_string());
            prod_score -= 5;
        }
        if require_realtime_feel && !has_juice_hooks {
            critique.push("[P1 POLISH · Game Feel] No hitstop, coyote time, input buffer, screen-shake, or particle/tween juice hooks detected in codebase".to_string());
            feel_score -= 14;
        }
        if !has_accessibility_hook {
            critique.push("[P2 ELEVATION · Accessibility] Add reduced-motion / screen-shake toggle, colorblind-safe shapes, or remappable bindings".to_string());
            ux_score -= 6;
        }
    }

    let mut image_audits = Vec::new();
    let mut flat_placeholder_count = 0usize;
    let mut corrupt_image_count = 0usize;
    for img in images {
        let rep = audit_image_bytes(&img.bytes);
        let failed = rep["passed"].as_bool() != Some(true);
        let flat = rep["likelyFlatPlaceholder"].as_bool() == Some(true);
        if failed {
            corrupt_image_count += 1;
            findings.push(format!("{}: corrupt or unreadable game image asset", img.rel_path));
            prod_score -= 12;
        }
        if flat {
            flat_placeholder_count += 1;
        }
        if failed || flat || image_audits.len() < 8 {
            image_audits.push(json!({ "file": img.rel_path, "audit": rep }));
        }
    }
    if flat_placeholder_count > 0 {
        critique.push(format!(
            "[P1 POLISH · Visual Polish] {flat_placeholder_count}/{} game art asset(s) look like flat low-entropy placeholders; replace with bespoke sprites/key art before Vertical Slice",
            images.len()
        ));
        prod_score -= (flat_placeholder_count as i32 * 6).min(18);
    }

    json!({
        "engine": engine_kind,
        "detectedFrameworks": frameworks,
        "passed": findings.is_empty(),
        "sourcesScanned": sources.len(),
        "imagesScanned": images.len(),
        "audioFilesDetected": audio_file_count,
        "signals": {
            "hasUpdateLoop": has_update_loop,
            "hasDeltaTime": has_delta_time,
            "hasFixedTimestep": has_fixed_timestep,
            "hasInputMapping": has_input_mapping,
            "hasGamepadSupport": has_gamepad_support,
            "hasPauseOrEscape": has_pause_or_escape,
            "hasRestartAffordance": has_restart_affordance,
            "hasAudioOrMute": has_audio_or_mute,
            "hasSavePersistence": has_save_persistence,
            "hasJuiceHooks": has_juice_hooks,
            "hasAccessibilityHook": has_accessibility_hook,
            "hotLoopAllocFiles": hot_loop_alloc_hits,
            "flatPlaceholderImages": flat_placeholder_count,
            "corruptImages": corrupt_image_count,
        },
        "scores": {
            "gameFeelCodeScore": feel_score.clamp(0, 100),
            "productionCodeScore": prod_score.clamp(0, 100),
            "uxCodeScore": ux_score.clamp(0, 100),
        },
        "imageSamples": image_audits,
        "directorCritique": critique,
        "findings": findings,
    })
}
