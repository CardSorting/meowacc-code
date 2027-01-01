// [LAYER: PLUMBING]
//! Pure stateless Computer-Use input fidelity primitives, modifier/Alt key-chord compiler,
//! multi-click & element-to-element drag trajectory planner, and atomic Browser Page Identity
//! revalidation fence. Zero I/O, zero mutable global state, fail-closed on unsupported gestures.

pub use crate::plumbing::cua_page_identity::{
    build_page_identity, build_page_identity_full, evaluate_page_identity_fence,
    normalize_page_identity_url, validate_resolved_element_actionability, BrowserPageIdentity,
    PageIdentityVerdict,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Canonical modifier bitmask matching Chrome DevTools Protocol (`Alt=1, Ctrl=2, Meta=4, Shift=8`).
pub const MOD_ALT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_META: u32 = 4;
pub const MOD_SHIFT: u32 = 8;

/// macOS CoreGraphics `CGEventFlags` bitmask constants.
pub const MACOS_CG_FLAG_SHIFT: u64 = 0x0002_0000;
pub const MACOS_CG_FLAG_CONTROL: u64 = 0x0004_0000;
pub const MACOS_CG_FLAG_ALTERNATE: u64 = 0x0008_0000;
pub const MACOS_CG_FLAG_COMMAND: u64 = 0x0010_0000;

/// macOS Carbon virtual keycodes for physical modifier keys (emitted around modified chords so
/// Chromium, Electron, and AppKit apps never drop `Alt`/`Option` shortcuts).
pub const MACOS_VK_COMMAND: u16 = 0x37;
pub const MACOS_VK_SHIFT: u16 = 0x38;
pub const MACOS_VK_OPTION: u16 = 0x3A;
pub const MACOS_VK_CONTROL: u16 = 0x3B;

/// Target delivery backend capability classification for explicit modified-gesture admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputDeliveryBackend {
    ChromeCdp,
    MacosCgEventForeground,
    MacosCgEventPid,
    MacosAxPress,
    VirtualDisplay,
}

/// Strictly compiled keyboard chord ready for both Chrome CDP (`Input.dispatchKeyEvent`)
/// and macOS native `CGEvent` dispatch with explicit modifier key wrapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledKeyChord {
    pub raw_spec: String,
    pub key: String,
    pub code: String,
    pub windows_vk: u32,
    pub macos_vk: Option<u16>,
    pub cdp_modifiers: u32,
    pub macos_cg_flags: u64,
    pub modifier_virtual_keys: Vec<u16>,
    pub cdp_down_type: String,
    pub text: String,
    pub cdp_commands: Vec<String>,
}

/// Single step in a planned CDP mouse event sequence (click, double-click, triple-click, drag).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedCdpMouseEvent {
    pub event_type: String,
    pub x: f64,
    pub y: f64,
    pub button: String,
    pub buttons: u32,
    pub click_count: u32,
    pub modifiers: u32,
}

/// Single drag waypoint with cumulative progress and pause dwell hint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlannedDragPoint {
    pub x: f64,
    pub y: f64,
    pub is_breakaway: bool,
    pub is_final: bool,
}

/// Converts a canonical CDP modifier bitmask (`Alt=1, Ctrl=2, Meta=4, Shift=8`) to macOS `CGEventFlags`.
pub fn cdp_modifiers_to_macos_flags(cdp_mod: u32) -> u64 {
    let mut flags: u64 = 0;
    if (cdp_mod & MOD_ALT) != 0 {
        flags |= MACOS_CG_FLAG_ALTERNATE;
    }
    if (cdp_mod & MOD_CTRL) != 0 {
        flags |= MACOS_CG_FLAG_CONTROL;
    }
    if (cdp_mod & MOD_META) != 0 {
        flags |= MACOS_CG_FLAG_COMMAND;
    }
    if (cdp_mod & MOD_SHIFT) != 0 {
        flags |= MACOS_CG_FLAG_SHIFT;
    }
    flags
}

/// Returns the ordered physical macOS modifier virtual keycodes corresponding to a CDP modifier bitmask.
pub fn cdp_modifiers_to_macos_vks(cdp_mod: u32) -> Vec<u16> {
    let mut out = Vec::with_capacity(4);
    if (cdp_mod & MOD_CTRL) != 0 {
        out.push(MACOS_VK_CONTROL);
    }
    if (cdp_mod & MOD_ALT) != 0 {
        out.push(MACOS_VK_OPTION);
    }
    if (cdp_mod & MOD_SHIFT) != 0 {
        out.push(MACOS_VK_SHIFT);
    }
    if (cdp_mod & MOD_META) != 0 {
        out.push(MACOS_VK_COMMAND);
    }
    out
}

/// Parses a single modifier token strictly with **0 heap allocations**; unknown modifiers return `Err`.
pub fn parse_single_modifier_token(token: &str) -> Result<u32, String> {
    let t = token.trim();
    if t.eq_ignore_ascii_case("alt")
        || t.eq_ignore_ascii_case("option")
        || t.eq_ignore_ascii_case("opt")
    {
        Ok(MOD_ALT)
    } else if t.eq_ignore_ascii_case("ctrl") || t.eq_ignore_ascii_case("control") {
        Ok(MOD_CTRL)
    } else if t.eq_ignore_ascii_case("meta")
        || t.eq_ignore_ascii_case("cmd")
        || t.eq_ignore_ascii_case("command")
        || t.eq_ignore_ascii_case("super")
    {
        Ok(MOD_META)
    } else if t.eq_ignore_ascii_case("shift") {
        Ok(MOD_SHIFT)
    } else {
        Err(format!(
            "MODIFIER_UNSUPPORTED: Unknown or unsupported modifier '{t}'. Allowed modifiers: alt/option, ctrl/control, cmd/meta, shift."
        ))
    }
}

/// Parses mouse/action modifiers from JSON `args` (`modifiers: ["alt","shift"]`, `modifiers: "Alt+Shift"`,
/// or boolean flags `alt`/`option`/`ctrl`/`meta`/`cmd`/`shift`). Fails closed on any unknown modifier.
pub fn parse_action_modifiers(args: &Value) -> Result<u32, String> {
    let mut mask: u32 = 0;
    if let Some(m) = args.get("modifiers") {
        if let Some(arr) = m.as_array() {
            for item in arr {
                let tok = item.as_str().ok_or_else(|| {
                    "MODIFIER_UNSUPPORTED: Modifier array entries must be strings.".to_string()
                })?;
                if !tok.trim().is_empty() {
                    mask |= parse_single_modifier_token(tok)?;
                }
            }
        } else if let Some(s) = m.as_str() {
            for part in s.split(['+', ',', ' ']) {
                let t = part.trim();
                if !t.is_empty() {
                    mask |= parse_single_modifier_token(t)?;
                }
            }
        } else if let Some(n) = m.as_u64() {
            if n > 15 {
                return Err(format!(
                    "MODIFIER_UNSUPPORTED: Numeric modifier bitmask {n} out of valid range 0..=15."
                ));
            }
            mask |= n as u32;
        } else if !m.is_null() {
            return Err("MODIFIER_UNSUPPORTED: Invalid 'modifiers' parameter type.".to_string());
        }
    }
    if args.get("alt").or_else(|| args.get("option")).and_then(Value::as_bool) == Some(true) {
        mask |= MOD_ALT;
    }
    if args.get("ctrl").or_else(|| args.get("control")).and_then(Value::as_bool) == Some(true) {
        mask |= MOD_CTRL;
    }
    if args.get("meta").or_else(|| args.get("cmd")).or_else(|| args.get("command")).and_then(Value::as_bool) == Some(true) {
        mask |= MOD_META;
    }
    if args.get("shift").and_then(Value::as_bool) == Some(true) {
        mask |= MOD_SHIFT;
    }
    Ok(mask)
}

/// Validates whether a backend can faithfully deliver a mouse gesture without silently downgrading
/// modifiers, button types, or drag semantics. Returns `Err("MODIFIED_GESTURE_UNSUPPORTED: ...")`
/// whenever faithful delivery is impossible.
pub fn validate_mouse_gesture_capability(
    action: &str,
    button: &str,
    modifiers: u32,
    backend: InputDeliveryBackend,
) -> Result<(), String> {
    let act = action.trim().to_ascii_lowercase();
    let btn = button.trim().to_ascii_lowercase();
    if !matches!(btn.as_str(), "" | "left" | "right" | "middle" | "wheel") {
        return Err(format!(
            "MODIFIED_GESTURE_UNSUPPORTED: Unknown mouse button '{btn}' for '{act}'."
        ));
    }
    if backend == InputDeliveryBackend::MacosAxPress {
        if modifiers != 0 {
            return Err(format!(
                "MODIFIED_GESTURE_UNSUPPORTED: Background AXPress cannot carry modifier mask {modifiers} for '{act}'; escalate to CGEvent or Chrome CDP."
            ));
        }
        if matches!(act.as_str(), "double_click" | "triple_click" | "right_click" | "middle_click" | "drag")
            || (!btn.is_empty() && btn != "left")
        {
            return Err(format!(
                "MODIFIED_GESTURE_UNSUPPORTED: Background AXPress only supports unmodified left click, not '{act}' (button='{btn}')."
            ));
        }
    }
    Ok(())
}

/// Maps a normalized key name to macOS virtual keycode (full alphanumeric, navigation, F1-F12, and punctuation).
pub fn map_macos_virtual_keycode_complete(key_lower: &str) -> Option<u16> {
    match key_lower {
        "a" => Some(0), "s" => Some(1), "d" => Some(2), "f" => Some(3), "h" => Some(4),
        "g" => Some(5), "z" => Some(6), "x" => Some(7), "c" => Some(8), "v" => Some(9),
        "b" => Some(11), "q" => Some(12), "w" => Some(13), "e" => Some(14), "r" => Some(15),
        "y" => Some(16), "t" => Some(17), "1" => Some(18), "2" => Some(19), "3" => Some(20),
        "4" => Some(21), "6" => Some(22), "5" => Some(23), "=" | "equal" | "plus" => Some(24),
        "9" => Some(25), "7" => Some(26), "-" | "minus" => Some(27), "8" => Some(28),
        "0" => Some(29), "]" | "bracketright" => Some(30), "o" => Some(31), "u" => Some(32),
        "[" | "bracketleft" => Some(33), "i" => Some(34), "p" => Some(35),
        "enter" | "return" => Some(36), "l" => Some(37), "j" => Some(38),
        "'" | "quote" => Some(39), "k" => Some(40), ";" | "semicolon" => Some(41),
        "\\" | "backslash" => Some(42), "," | "comma" => Some(43), "/" | "slash" => Some(44),
        "n" => Some(45), "m" => Some(46), "." | "period" => Some(47), "tab" => Some(48),
        "space" | " " => Some(49), "`" | "backquote" => Some(50),
        "backspace" | "bksp" | "delete" => Some(51), "escape" | "esc" => Some(53),
        "f1" => Some(122), "f2" => Some(120), "f3" => Some(99), "f4" => Some(118),
        "f5" => Some(96), "f6" => Some(97), "f7" => Some(98), "f8" => Some(100),
        "f9" => Some(101), "f10" => Some(109), "f11" => Some(103), "f12" => Some(111),
        "home" => Some(115), "pageup" | "page_up" => Some(116),
        "forwarddelete" | "del" => Some(117), "end" => Some(119),
        "pagedown" | "page_down" => Some(121),
        "left" | "arrowleft" => Some(123), "right" | "arrowright" => Some(124),
        "down" | "arrowdown" => Some(125), "up" | "arrowup" => Some(126),
        _ => None,
    }
}

fn resolve_cdp_editing_commands(key_lower: &str, modifiers: u32) -> Vec<String> {
    let is_meta_only = modifiers == MOD_META;
    let is_meta_shift = modifiers == (MOD_META | MOD_SHIFT);
    let is_alt_only = modifiers == MOD_ALT;
    if is_meta_only {
        match key_lower {
            "a" => return vec!["selectAll".to_string()],
            "c" => return vec!["copy".to_string()],
            "v" => return vec!["paste".to_string()],
            "x" => return vec!["cut".to_string()],
            "z" => return vec!["undo".to_string()],
            _ => {}
        }
    }
    if is_meta_shift && key_lower == "z" {
        return vec!["redo".to_string()];
    }
    if is_alt_only {
        match key_lower {
            "backspace" | "bksp" => return vec!["deleteWordBackward".to_string()],
            "delete" | "del" | "forwarddelete" => return vec!["deleteWordForward".to_string()],
            "left" | "arrowleft" => return vec!["moveWordBackward".to_string()],
            "right" | "arrowright" => return vec!["moveWordForward".to_string()],
            _ => {}
        }
    }
    Vec::new()
}

/// Strictly compiles a key chord string (e.g. `"Alt+ArrowLeft"`, `"Alt+a"`, `"Cmd+Shift+G"`, `"F5"`,
/// `"Cmd+["`, `"Alt+Backspace"`) into exact CDP + macOS CGEvent parameters.
/// Refuses unknown modifiers or empty keys fail-closed instead of silently dropping `Alt` or modifiers!
pub fn compile_key_chord_strict(spec: &str) -> Result<CompiledKeyChord, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("KEY_CHORD_EMPTY: Key specification must be non-empty.".to_string());
    }
    let parts: Vec<&str> = if trimmed == "+" {
        vec!["+"]
    } else if let Some(prefix) = trimmed.strip_suffix("++") {
        let mut p: Vec<&str> = prefix.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
        p.push("+");
        p
    } else {
        trimmed.split('+').map(str::trim).filter(|s| !s.is_empty()).collect()
    };
    if parts.is_empty() {
        return Err("KEY_CHORD_EMPTY: Key specification must contain a key.".to_string());
    }
    let mut cdp_modifiers: u32 = 0;
    for &m in parts.iter().take(parts.len().saturating_sub(1)) {
        cdp_modifiers |= parse_single_modifier_token(m)?;
    }
    let main_raw = *parts.last().unwrap_or(&"");
    let main_lower = main_raw.to_ascii_lowercase();
    let (key, code, windows_vk, base_text): (String, String, u32, String) = match main_lower.as_str() {
        "enter" | "return" => ("Enter".into(), "Enter".into(), 13, "\r".into()),
        "tab" => ("Tab".into(), "Tab".into(), 9, "\t".into()),
        "escape" | "esc" => ("Escape".into(), "Escape".into(), 27, String::new()),
        "backspace" | "bksp" => ("Backspace".into(), "Backspace".into(), 8, String::new()),
        "delete" | "del" | "forwarddelete" => ("Delete".into(), "Delete".into(), 46, String::new()),
        "space" | " " => (" ".into(), "Space".into(), 32, " ".into()),
        "arrowup" | "up" => ("ArrowUp".into(), "ArrowUp".into(), 38, String::new()),
        "arrowdown" | "down" => ("ArrowDown".into(), "ArrowDown".into(), 40, String::new()),
        "arrowleft" | "left" => ("ArrowLeft".into(), "ArrowLeft".into(), 37, String::new()),
        "arrowright" | "right" => ("ArrowRight".into(), "ArrowRight".into(), 39, String::new()),
        "home" => ("Home".into(), "Home".into(), 36, String::new()),
        "end" => ("End".into(), "End".into(), 35, String::new()),
        "pageup" | "page_up" => ("PageUp".into(), "PageUp".into(), 33, String::new()),
        "pagedown" | "page_down" => ("PageDown".into(), "PageDown".into(), 34, String::new()),
        "f1" => ("F1".into(), "F1".into(), 112, String::new()),
        "f2" => ("F2".into(), "F2".into(), 113, String::new()),
        "f3" => ("F3".into(), "F3".into(), 114, String::new()),
        "f4" => ("F4".into(), "F4".into(), 115, String::new()),
        "f5" => ("F5".into(), "F5".into(), 116, String::new()),
        "f6" => ("F6".into(), "F6".into(), 117, String::new()),
        "f7" => ("F7".into(), "F7".into(), 118, String::new()),
        "f8" => ("F8".into(), "F8".into(), 119, String::new()),
        "f9" => ("F9".into(), "F9".into(), 120, String::new()),
        "f10" => ("F10".into(), "F10".into(), 121, String::new()),
        "f11" => ("F11".into(), "F11".into(), 122, String::new()),
        "f12" => ("F12".into(), "F12".into(), 123, String::new()),
        "-" | "minus" => ("-".into(), "Minus".into(), 189, "-".into()),
        "=" | "equal" => ("=".into(), "Equal".into(), 187, "=".into()),
        "+" | "plus" => {
            cdp_modifiers |= MOD_SHIFT;
            ("+".into(), "Equal".into(), 187, "+".into())
        }
        "[" | "bracketleft" => ("[".into(), "BracketLeft".into(), 219, "[".into()),
        "]" | "bracketright" => ("]".into(), "BracketRight".into(), 221, "]".into()),
        "\\" | "backslash" => ("\\".into(), "Backslash".into(), 220, "\\".into()),
        ";" | "semicolon" => (";".into(), "Semicolon".into(), 186, ";".into()),
        "'" | "quote" => ("'".into(), "Quote".into(), 222, "'".into()),
        "," | "comma" => (",".into(), "Comma".into(), 188, ",".into()),
        "." | "period" => (".".into(), "Period".into(), 190, ".".into()),
        "/" | "slash" => ("/".into(), "Slash".into(), 191, "/".into()),
        "`" | "backquote" => ("`".into(), "Backquote".into(), 192, "`".into()),
        _ if main_raw.chars().count() == 1 => {
            let ch = main_raw.chars().next().unwrap_or('a');
            let upper = ch.to_ascii_uppercase();
            if upper.is_ascii_alphabetic() {
                let effective_key = if (cdp_modifiers & MOD_SHIFT) != 0 {
                    upper.to_string()
                } else {
                    ch.to_ascii_lowercase().to_string()
                };
                (effective_key.clone(), format!("Key{upper}"), upper as u32, effective_key)
            } else if upper.is_ascii_digit() {
                (ch.to_string(), format!("Digit{upper}"), upper as u32, ch.to_string())
            } else {
                return Err(format!("KEY_UNSUPPORTED: Unsupported key '{main_raw}' in chord '{spec}'."));
            }
        }
        _ => {
            return Err(format!("KEY_UNSUPPORTED: Unsupported key '{main_raw}' in chord '{spec}'."));
        }
    };

    // Critical Alt/Ctrl/Meta fidelity: when ANY command/control/alt modifier is active (bits 1|2|4 = 7),
    // suppress text insertion and emit `rawKeyDown` so Chromium never drops Alt shortcuts or types dead chars!
    let has_shortcut_mod = (cdp_modifiers & (MOD_ALT | MOD_CTRL | MOD_META)) != 0;
    let text = if has_shortcut_mod { String::new() } else { base_text };
    let cdp_down_type = if has_shortcut_mod || text.is_empty() {
        "rawKeyDown".to_string()
    } else {
        "keyDown".to_string()
    };
    let macos_vk = map_macos_virtual_keycode_complete(&main_lower);
    let macos_cg_flags = cdp_modifiers_to_macos_flags(cdp_modifiers);
    let modifier_virtual_keys = cdp_modifiers_to_macos_vks(cdp_modifiers);
    let cdp_commands = resolve_cdp_editing_commands(&main_lower, cdp_modifiers);

    Ok(CompiledKeyChord {
        raw_spec: trimmed.to_string(),
        key,
        code,
        windows_vk,
        macos_vk,
        cdp_modifiers,
        macos_cg_flags,
        modifier_virtual_keys,
        cdp_down_type,
        text,
        cdp_commands,
    })
}

impl CompiledKeyChord {
    /// Produces the CDP `Input.dispatchKeyEvent` JSON payloads `(keyDown/rawKeyDown, keyUp)`.
    pub fn to_cdp_events(&self) -> (Value, Value) {
        let mut down = json!({
            "type": self.cdp_down_type,
            "key": self.key,
            "code": self.code,
            "windowsVirtualKeyCode": self.windows_vk,
            "nativeVirtualKeyCode": self.macos_vk.unwrap_or(self.windows_vk as u16),
            "modifiers": self.cdp_modifiers,
            "text": self.text,
            "unmodifiedText": self.text
        });
        if !self.cdp_commands.is_empty() {
            down["commands"] = json!(self.cdp_commands);
        }
        let up = json!({
            "type": "keyUp",
            "key": self.key,
            "code": self.code,
            "windowsVirtualKeyCode": self.windows_vk,
            "nativeVirtualKeyCode": self.macos_vk.unwrap_or(self.windows_vk as u16),
            "modifiers": self.cdp_modifiers,
            "text": ""
        });
        (down, up)
    }
}

/// Plans a complete, spec-compliant CDP mouse event sequence for `click`, `double_click`,
/// `triple_click`, `right_click`, `middle_click`, or `hover`, preserving modifiers & `buttons`.
/// Fixes the classic double-click defect by ALWAYS emitting click 1 (`clickCount=1`) before click 2 (`clickCount=2`).
pub fn plan_cdp_mouse_click_sequence(
    action: &str,
    x: f64,
    y: f64,
    explicit_button: Option<&str>,
    modifiers: u32,
) -> Result<Vec<PlannedCdpMouseEvent>, String> {
    if !x.is_finite() || !y.is_finite() {
        return Err("MOUSE_COORDS_INVALID: Mouse coordinates must be finite.".to_string());
    }
    let act = action.trim().to_ascii_lowercase();
    let button = match explicit_button.map(|b| b.trim().to_ascii_lowercase()).as_deref() {
        Some("right") => "right",
        Some("middle") | Some("wheel") => "middle",
        Some("left") | Some("") | None => match act.as_str() {
            "right_click" => "right",
            "middle_click" => "middle",
            _ => "left",
        },
        Some(other) => {
            return Err(format!("MODIFIED_GESTURE_UNSUPPORTED: Unknown mouse button '{other}'."));
        }
    };
    let buttons_mask: u32 = match button {
        "right" => 2,
        "middle" => 4,
        _ => 1,
    };
    let mut seq = Vec::with_capacity(7);
    seq.push(PlannedCdpMouseEvent {
        event_type: "mouseMoved".to_string(),
        x,
        y,
        button: "none".to_string(),
        buttons: 0,
        click_count: 0,
        modifiers,
    });
    if matches!(act.as_str(), "hover" | "move") {
        return Ok(seq);
    }
    let clicks: u32 = match act.as_str() {
        "double_click" => 2,
        "triple_click" => 3,
        _ => 1,
    };
    for c in 1..=clicks {
        seq.push(PlannedCdpMouseEvent {
            event_type: "mousePressed".to_string(),
            x,
            y,
            button: button.to_string(),
            buttons: buttons_mask,
            click_count: c,
            modifiers,
        });
        seq.push(PlannedCdpMouseEvent {
            event_type: "mouseReleased".to_string(),
            x,
            y,
            button: button.to_string(),
            buttons: 0,
            click_count: c,
            modifiers,
        });
    }
    Ok(seq)
}

/// Plans a smooth, breakaway-initiating minimum-jerk drag trajectory from `(fx, fy)` to `(tx, ty)`.
/// Includes an initial breakaway move (`>= 6px` along the drag vector when distance permits) so
/// HTML5 DnD, React DnD, and macOS AppKit reliably initiate drag sessions before interpolating to target.
pub fn plan_drag_trajectory(
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
    requested_steps: Option<usize>,
) -> Result<Vec<PlannedDragPoint>, String> {
    if !from_x.is_finite() || !from_y.is_finite() || !to_x.is_finite() || !to_y.is_finite() {
        return Err("DRAG_COORDS_INVALID: Drag endpoints must be finite.".to_string());
    }
    let dx = to_x - from_x;
    let dy = to_y - from_y;
    let dist = dx.hypot(dy);
    if dist < 1.0 {
        return Err("DRAG_DISTANCE_ZERO: Drag start and end coordinates are identical (< 1px).".to_string());
    }
    let steps = requested_steps
        .unwrap_or_else(|| ((dist / 36.0).round() as usize).clamp(8, 24))
        .clamp(4, 32);
    let mut pts = Vec::with_capacity(steps + 1);
    if dist > 8.0 {
        let bx = from_x + (dx / dist) * 6.0;
        let by = from_y + (dy / dist) * 6.0;
        pts.push(PlannedDragPoint { x: bx, y: by, is_breakaway: true, is_final: false });
    }
    for i in 1..=steps {
        let u = i as f64 / steps as f64;
        let ease = u * u * u * (10.0 + u * (-15.0 + 6.0 * u));
        let (x, y) = if i == steps {
            (to_x, to_y)
        } else {
            (from_x + dx * ease, from_y + dy * ease)
        };
        pts.push(PlannedDragPoint {
            x,
            y,
            is_breakaway: false,
            is_final: i == steps,
        });
    }
    Ok(pts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_shortcuts_preserve_alt_modifier_and_suppress_dead_text() {
        for spec in ["Alt+a", "Option+Left", "Alt+Backspace", "Alt+F4", "Alt+["] {
            let compiled = compile_key_chord_strict(spec).expect(spec);
            assert_ne!(compiled.cdp_modifiers & MOD_ALT, 0, "Alt lost for {spec}");
            assert_ne!(compiled.macos_cg_flags & MACOS_CG_FLAG_ALTERNATE, 0);
            assert!(compiled.modifier_virtual_keys.contains(&MACOS_VK_OPTION));
            assert_eq!(compiled.cdp_down_type, "rawKeyDown");
            assert!(compiled.text.is_empty(), "Alt chord must not inject stray text: {spec}");
        }
        assert!(compile_key_chord_strict("Hyper+a").is_err());
        assert!(parse_action_modifiers(&json!({ "modifiers": ["alt", "bogus"] })).is_err());
    }

    #[test]
    fn double_click_emits_full_click1_then_click2_sequence_with_modifiers() {
        let seq = plan_cdp_mouse_click_sequence("double_click", 240.0, 120.0, None, MOD_ALT | MOD_SHIFT).unwrap();
        assert_eq!(seq.len(), 5);
        assert_eq!(seq[0].event_type, "mouseMoved");
        assert_eq!((seq[1].event_type.as_str(), seq[1].click_count, seq[1].buttons), ("mousePressed", 1, 1));
        assert_eq!((seq[2].event_type.as_str(), seq[2].click_count, seq[2].buttons), ("mouseReleased", 1, 0));
        assert_eq!((seq[3].event_type.as_str(), seq[3].click_count, seq[3].buttons), ("mousePressed", 2, 1));
        assert_eq!((seq[4].event_type.as_str(), seq[4].click_count, seq[4].buttons), ("mouseReleased", 2, 0));
        assert!(seq.iter().all(|e| e.modifiers == (MOD_ALT | MOD_SHIFT)));
    }

    #[test]
    fn page_identity_fence_blocks_tab_change_navigation_and_live_refresh() {
        let exp = build_page_identity("tab-1", "https://app.example.com/budget", "Budget", "1001", "complete", false);
        let ok = build_page_identity("tab-1", "https://app.example.com/budget#q4", "Budget", "1001", "complete", false);
        assert!(evaluate_page_identity_fence(&exp, &ok, false).is_allowed());

        let switched = build_page_identity("tab-2", "https://app.example.com/settings", "Settings", "1002", "complete", false);
        assert_eq!(evaluate_page_identity_fence(&exp, &switched, false).error_code(), Some("PAGE_TAB_CHANGED"));

        let nav = build_page_identity("tab-1", "https://app.example.com/settings", "Settings", "1001", "complete", false);
        assert_eq!(evaluate_page_identity_fence(&exp, &nav, false).error_code(), Some("PAGE_IDENTITY_CHANGED"));

        let reloaded = build_page_identity("tab-1", "https://app.example.com/budget", "Budget", "2099", "complete", false);
        assert_eq!(evaluate_page_identity_fence(&exp, &reloaded, false).error_code(), Some("PAGE_DOCUMENT_RELOADED"));

        let refreshing = build_page_identity("tab-1", "https://app.example.com/budget", "Budget", "1001", "loading", true);
        assert_eq!(evaluate_page_identity_fence(&exp, &refreshing, false).error_code(), Some("PAGE_LIVE_REFRESH_IN_PROGRESS"));
    }
}
