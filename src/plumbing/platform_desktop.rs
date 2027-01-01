// [LAYER: PLUMBING]
//! Pure, stateless cross-platform desktop automation primitives for Windows (`SendInput`,
//! `gdigrab`/`ddagrab`), Linux X11 (`xdotool`/`wmctrl`/`xclip`/`xrandr`/`x11grab`),
//! Linux Wayland (`ydotool`/`wtype`/`wl-clipboard`/`grim`), and macOS (`AVFoundation`).
//!
//! Zero I/O — 100% deterministic and unit-testable on every OS/architecture.

use crate::plumbing::text_tokens::encode_base64;

/// Canonical host desktop OS family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopOs {
    MacOs,
    Windows,
    Linux,
    Other,
}

impl DesktopOs {
    pub fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "linux")]
        {
            Self::Linux
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Self::Other
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MacOs => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Other => "other",
        }
    }
}

/// Detected Linux display server protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxDisplayServer {
    Wayland,
    X11,
    Headless,
}

impl LinuxDisplayServer {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Wayland => "linux-wayland",
            Self::X11 => "linux-x11",
            Self::Headless => "linux-headless",
        }
    }
}

/// Deterministically classifies Linux display server from environment variables.
pub fn detect_linux_display_server(
    wayland_display: Option<&str>,
    x11_display: Option<&str>,
    xdg_session_type: Option<&str>,
) -> LinuxDisplayServer {
    let sess = xdg_session_type.unwrap_or("").trim().to_ascii_lowercase();
    let has_wayland = wayland_display.is_some_and(|v| !v.trim().is_empty());
    let has_x11 = x11_display.is_some_and(|v| !v.trim().is_empty());

    if sess == "wayland" || (has_wayland && sess != "x11") {
        LinuxDisplayServer::Wayland
    } else if has_x11 || sess == "x11" {
        LinuxDisplayServer::X11
    } else {
        LinuxDisplayServer::Headless
    }
}

/// Parses primary monitor `(width, height, offset_x, offset_y)` from `xrandr --current` output.
pub fn parse_xrandr_primary_geometry(stdout: &str) -> Option<(u32, u32, i32, i32)> {
    let mut fallback: Option<(u32, u32, i32, i32)> = None;
    for line in stdout.lines() {
        if !line.contains(" connected") {
            continue;
        }
        let is_primary = line.contains(" primary ");
        for token in line.split_whitespace() {
            if let Some(geom) = parse_x11_geometry_token(token) {
                if is_primary {
                    return Some(geom);
                }
                if fallback.is_none() {
                    fallback = Some(geom);
                }
                break;
            }
        }
    }
    fallback
}

fn parse_x11_geometry_token(token: &str) -> Option<(u32, u32, i32, i32)> {
    // Matches `1920x1080+0+0` or `2560x1440+1920+0`
    let (dims, rest) = token.split_once('+')?;
    let (w_s, h_s) = dims.split_once('x')?;
    let (x_s, y_s) = rest.split_once('+')?;
    let w = w_s.parse::<u32>().ok()?;
    let h = h_s.parse::<u32>().ok()?;
    let x = x_s.parse::<i32>().ok()?;
    let y = y_s.parse::<i32>().ok()?;
    if w >= 320 && h >= 200 {
        Some((w, h, x, y))
    } else {
        None
    }
}

/// Parsed Linux X11 window descriptor from `wmctrl -lGp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedOsWindow {
    pub id: String,
    pub pid: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub title: String,
}

/// Parses `wmctrl -lGp` stdout lines into structured window descriptors (excluding `HEAV3NS-OVER`).
pub fn parse_wmctrl_windows(stdout: &str) -> Vec<ParsedOsWindow> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        // Format: <win_id> <desktop> <pid> <x> <y> <w> <h> <host> <title...>
        if parts.len() < 9 {
            continue;
        }
        let title = parts[8..].join(" ");
        if title.to_ascii_lowercase().contains("heav3ns-over") {
            continue;
        }
        let pid = parts[2].parse::<u32>().unwrap_or(0);
        let x = parts[3].parse::<i32>().unwrap_or(0);
        let y = parts[4].parse::<i32>().unwrap_or(0);
        let width = parts[5].parse::<u32>().unwrap_or(0);
        let height = parts[6].parse::<u32>().unwrap_or(0);
        out.push(ParsedOsWindow {
            id: parts[0].to_string(),
            pid,
            x,
            y,
            width,
            height,
            title,
        });
    }
    out
}

/// Parses `xdotool getmouselocation` output (`x:412 y:298 screen:0 window:12345`).
pub fn parse_xdotool_cursor(stdout: &str) -> Option<(i32, i32)> {
    let mut x = None;
    let mut y = None;
    for tok in stdout.split_whitespace() {
        if let Some(v) = tok.strip_prefix("x:") {
            x = v.parse::<i32>().ok();
        } else if let Some(v) = tok.strip_prefix("y:") {
            y = v.parse::<i32>().ok();
        }
    }
    Some((x?, y?))
}

/// Maps canonical GPT-6.3 Astra / cross-platform key tokens to X11 keysyms for `xdotool key`.
pub fn normalize_chord_for_x11(chord: &str) -> String {
    chord
        .split('+')
        .map(|raw| match raw.trim().to_ascii_lowercase().as_str() {
            "cmd" | "command" | "meta" | "super" | "win" => "Super_L".to_string(),
            "ctrl" | "control" => "Control_L".to_string(),
            "alt" | "option" => "Alt_L".to_string(),
            "shift" => "Shift_L".to_string(),
            "enter" | "return" => "Return".to_string(),
            "esc" | "escape" => "Escape".to_string(),
            "tab" => "Tab".to_string(),
            "space" => "space".to_string(),
            "backspace" => "BackSpace".to_string(),
            "delete" | "del" => "Delete".to_string(),
            "up" => "Up".to_string(),
            "down" => "Down".to_string(),
            "left" => "Left".to_string(),
            "right" => "Right".to_string(),
            "home" => "Home".to_string(),
            "end" => "End".to_string(),
            "pageup" | "pgup" => "Page_Up".to_string(),
            "pagedown" | "pgdn" => "Page_Down".to_string(),
            other if other.starts_with('f') && other[1..].parse::<u8>().is_ok() => {
                other.to_ascii_uppercase()
            }
            other => other.to_string(),
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("+")
}

/// Maps canonical key tokens to Win32 Virtual-Key (`VK_*`) codes for Windows `SendInput` / `keybd_event`.
pub fn win32_virtual_key_code(token: &str) -> Option<u16> {
    let t = token.trim().to_ascii_lowercase();
    match t.as_str() {
        "ctrl" | "control" => Some(0x11),      // VK_CONTROL
        "shift" => Some(0x10),                 // VK_SHIFT
        "alt" | "option" => Some(0x12),        // VK_MENU
        "cmd" | "command" | "meta" | "super" | "win" => Some(0x5B), // VK_LWIN
        "enter" | "return" => Some(0x0D),      // VK_RETURN
        "tab" => Some(0x09),                   // VK_TAB
        "space" => Some(0x20),                 // VK_SPACE
        "backspace" => Some(0x08),             // VK_BACK
        "delete" | "del" => Some(0x2E),        // VK_DELETE
        "esc" | "escape" => Some(0x1B),        // VK_ESCAPE
        "left" => Some(0x25),                  // VK_LEFT
        "up" => Some(0x26),                    // VK_UP
        "right" => Some(0x27),                 // VK_RIGHT
        "down" => Some(0x28),                  // VK_DOWN
        "home" => Some(0x24),                  // VK_HOME
        "end" => Some(0x23),                   // VK_END
        "pageup" | "pgup" => Some(0x21),       // VK_PRIOR
        "pagedown" | "pgdn" => Some(0x22),     // VK_NEXT
        "f1" => Some(0x70),
        "f2" => Some(0x71),
        "f3" => Some(0x72),
        "f4" => Some(0x73),
        "f5" => Some(0x74),
        "f6" => Some(0x75),
        "f7" => Some(0x76),
        "f8" => Some(0x77),
        "f9" => Some(0x78),
        "f10" => Some(0x79),
        "f11" => Some(0x7A),
        "f12" => Some(0x7B),
        _ if t.len() == 1 => {
            let ch = t.chars().next()?;
            if ch.is_ascii_alphanumeric() {
                Some((ch.to_ascii_uppercase()) as u16)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Maps canonical key tokens to Linux `evdev` keycodes (`input-event-codes.h`) for Wayland `ydotool key`.
pub fn linux_evdev_keycode(token: &str) -> Option<u16> {
    let t = token.trim().to_ascii_lowercase();
    match t.as_str() {
        "esc" | "escape" => Some(1),
        "1" => Some(2), "2" => Some(3), "3" => Some(4), "4" => Some(5), "5" => Some(6),
        "6" => Some(7), "7" => Some(8), "8" => Some(9), "9" => Some(10), "0" => Some(11),
        "backspace" => Some(14),
        "tab" => Some(15),
        "q" => Some(16), "w" => Some(17), "e" => Some(18), "r" => Some(19), "t" => Some(20),
        "y" => Some(21), "u" => Some(22), "i" => Some(23), "o" => Some(24), "p" => Some(25),
        "enter" | "return" => Some(28),
        "ctrl" | "control" => Some(29),
        "a" => Some(30), "s" => Some(31), "d" => Some(32), "f" => Some(33), "g" => Some(34),
        "h" => Some(35), "j" => Some(36), "k" => Some(37), "l" => Some(38),
        "shift" => Some(42),
        "z" => Some(44), "x" => Some(45), "c" => Some(46), "v" => Some(47), "b" => Some(48),
        "n" => Some(49), "m" => Some(50),
        "alt" | "option" => Some(56),
        "space" => Some(57),
        "f1" => Some(59), "f2" => Some(60), "f3" => Some(61), "f4" => Some(62),
        "f5" => Some(63), "f6" => Some(64), "f7" => Some(65), "f8" => Some(66),
        "f9" => Some(67), "f10" => Some(68), "f11" => Some(87), "f12" => Some(88),
        "home" => Some(102), "up" => Some(103), "pageup" | "pgup" => Some(104),
        "left" => Some(105), "right" => Some(106), "end" => Some(107),
        "down" => Some(108), "pagedown" | "pgdn" => Some(109),
        "delete" | "del" => Some(111),
        "cmd" | "command" | "meta" | "super" | "win" => Some(125),
        _ => None,
    }
}

/// Builds a Base64-safe, injection-proof PowerShell Win32 `user32.dll` command snippet
/// for Windows mouse/keyboard/window automation (all user text passed as UTF-8 Base64).
pub fn build_windows_powershell_script(action: &str, x: i32, y: i32, text: Option<&str>, vks: &[u16]) -> String {
    let header = r#"
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class H3Win {
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, uint dx, uint dy, int dwData, UIntPtr dwExtraInfo);
    [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, System.Text.StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
}
"@ -ErrorAction SilentlyContinue
"#;
    match action {
        "click" => format!("{header}[H3Win]::SetCursorPos({x},{y}); [H3Win]::mouse_event(0x02,0,0,0,[UIntPtr]::Zero); [H3Win]::mouse_event(0x04,0,0,0,[UIntPtr]::Zero)"),
        "double_click" => format!("{header}[H3Win]::SetCursorPos({x},{y}); 1..2 | ForEach-Object {{ [H3Win]::mouse_event(0x02,0,0,0,[UIntPtr]::Zero); [H3Win]::mouse_event(0x04,0,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 40 }}"),
        "right_click" => format!("{header}[H3Win]::SetCursorPos({x},{y}); [H3Win]::mouse_event(0x08,0,0,0,[UIntPtr]::Zero); [H3Win]::mouse_event(0x10,0,0,0,[UIntPtr]::Zero)"),
        "move" | "hover" => format!("{header}[H3Win]::SetCursorPos({x},{y})"),
        "scroll" => {
            let wheel_delta = y.clamp(-1200, 1200);
            format!("{header}[H3Win]::mouse_event(0x0800,0,0,{wheel_delta},[UIntPtr]::Zero)")
        }
        "type" => {
            let b64 = encode_base64(text.unwrap_or("").as_bytes());
            format!(
                "Add-Type -AssemblyName System.Windows.Forms; $t=[System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{b64}')); [System.Windows.Forms.Clipboard]::SetText($t); [System.Windows.Forms.SendKeys]::SendWait('^v')"
            )
        }
        "keypress" => {
            let mut body = String::from(header);
            for &vk in vks {
                body.push_str(&format!("[H3Win]::keybd_event({vk},0,0,[UIntPtr]::Zero); "));
            }
            for &vk in vks.iter().rev() {
                body.push_str(&format!("[H3Win]::keybd_event({vk},0,2,[UIntPtr]::Zero); "));
            }
            body
        }
        _ => format!(
            "{header}$h=[H3Win]::GetForegroundWindow(); $sb=New-Object System.Text.StringBuilder 512; [void][H3Win]::GetWindowText($h,$sb,512); $p=0; [void][H3Win]::GetWindowThreadProcessId($h,[ref]$p); $proc=(Get-Process -Id $p -ErrorAction SilentlyContinue).ProcessName; ConvertTo-Json @{{ app=if($proc){{$proc}}else{{'Desktop'}}; windowTitle=$sb.ToString(); pid=$p }} -Compress"
        ),
    }
}

/// Builds a `ydotool key` argument list (`<keycode>:1 ... <keycode>:0`) for Wayland chords.
pub fn build_wayland_ydotool_chord_args(chord: &str) -> Result<Vec<String>, String> {
    let mut codes = Vec::new();
    for tok in chord.split('+') {
        if tok.trim().is_empty() {
            continue;
        }
        let code = linux_evdev_keycode(tok)
            .ok_or_else(|| format!("WAYLAND_UNSUPPORTED_KEY: '{tok}'"))?;
        codes.push(code);
    }
    if codes.is_empty() {
        return Err("WAYLAND_EMPTY_CHORD: no key tokens provided".to_string());
    }
    let mut args = vec!["key".to_string()];
    for &c in &codes {
        args.push(format!("{c}:1"));
    }
    for &c in codes.iter().rev() {
        args.push(format!("{c}:0"));
    }
    Ok(args)
}
