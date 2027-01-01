// [LAYER: INFRASTRUCTURE]
//! Native macOS CoreGraphics window-isolated screenshot capture (`CGWindowListCopyWindowInfo` +
//! `screencapture -l <CGWindowID> -o -x`) and high-throughput multi-stroke canvas drawing
//! (`dispatch_macos_draw_strokes_native`).
//!
//! Guarantees:
//! - Window-isolated screenshots capture ONLY the target application window even when the user
//!   switches to another foreground app (IDE, Terminal, Finder) while coordinating.
//! - Multi-stroke canvas drawing delivers up to 64 densified polylines in one tool call with
//!   `0x48454156` synthetic tags, HS-27 overlay self-click protection, and instant Human Override abort.

use crate::domain::types::cua_media_sweeper_types::CuaMediaSweepPolicy;
use crate::infrastructure::cua_live_presence::{is_external_human_override_active, point_hits_live_overlay};
use crate::infrastructure::cua_media_sweeper::sweep_workspace_media_dir;
use crate::infrastructure::macos_subprocess_guard::run_command_bounded;
use crate::infrastructure::macos_tcc_and_cgevent::ensure_macos_post_event_authorized;
use crate::infrastructure::workspace_state_dir::ensure_private_runtime_dir;
use crate::plumbing::cua_input_primitives::cdp_modifiers_to_macos_flags;
use crate::plumbing::desktop_window_geometry::{
    compute_window_crop_rect_px, plan_polyline_stroke_samples, select_target_window,
    DesktopWindowDescriptor, DEFAULT_STROKE_STEP_PX, MAX_CANVAS_INPUT_POINTS_PER_CALL,
    MAX_CANVAS_STROKES_PER_CALL,
};
use crate::plumbing::vision_and_dom::decode_image_metadata;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::{c_char, c_void, CStr};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFArrayRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFBooleanRef = *const c_void;
type AXUIElementRef = *const c_void;
type CGEventRef = *mut c_void;
type CGEventSourceRef = *const c_void;
type CFIndex = isize;
type AXError = i32;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT64_TYPE: i32 = 4;
const K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY: u32 = 1 << 0;
const K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS: u32 = 1 << 4;
const K_CG_NULL_WINDOW_ID: u32 = 0;

const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_EVENT_SOURCE_STATE_PRIVATE: i32 = -1;
const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
const K_CG_EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
const K_CG_MOUSE_EVENT_NUMBER: u32 = 0;
const K_CG_MOUSE_EVENT_CLICK_STATE: u32 = 1;
const K_CG_MOUSE_EVENT_BUTTON_NUMBER: u32 = 3;
const K_CG_EVENT_SOURCE_USER_DATA: u32 = 42;
const AGENT_SYNTHETIC_EVENT_TAG: i64 = 0x4845_4156;

const EPHEMERAL_WINDOW_RING_SLOTS: usize = 4;
static WINDOW_CAPTURE_RING_SEQ: AtomicUsize = AtomicUsize::new(0);
static STROKE_EVENT_SEQ: AtomicI64 = AtomicI64::new(50_000);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: CFBooleanRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFArrayGetCount(the_array: CFArrayRef) -> CFIndex;
    fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: CFIndex) -> CFTypeRef;
    fn CFDictionaryGetValue(the_dict: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
    fn CFNumberGetValue(number: CFTypeRef, the_type: i32, value_ptr: *mut c_void) -> u8;
    fn CFBooleanGetValue(boolean: CFTypeRef) -> u8;
    fn CFStringCreateWithBytes(
        alloc: CFTypeRef,
        bytes: *const u8,
        num_bytes: CFIndex,
        encoding: u32,
        is_external: u8,
    ) -> CFStringRef;
    fn CFStringGetCString(
        the_string: CFStringRef,
        buffer: *mut c_char,
        buffer_size: CFIndex,
        encoding: u32,
    ) -> u8;
    fn CFStringGetLength(the_string: CFStringRef) -> CFIndex;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(element: AXUIElementRef, attribute: CFStringRef, value: *mut CFTypeRef) -> AXError;
    fn AXUIElementSetAttributeValue(element: AXUIElementRef, attribute: CFStringRef, value: CFTypeRef) -> AXError;
    fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> AXError;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> CFArrayRef;
    fn CGRectMakeWithDictionaryRepresentation(dict: CFDictionaryRef, rect: *mut CGRect) -> u8;
    fn CGEventSourceCreate(state_id: i32) -> CGEventSourceRef;
    fn CGEventCreateMouseEvent(
        source: CGEventSourceRef,
        mouse_type: u32,
        mouse_cursor_position: CGPoint,
        mouse_button: u32,
    ) -> CGEventRef;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    fn CGEventPost(tap: u32, event: CGEventRef);
}

struct CfOwned(CFTypeRef);
impl CfOwned {
    fn new(ptr: CFTypeRef) -> Option<Self> {
        if ptr.is_null() { None } else { Some(Self(ptr)) }
    }
    fn as_ptr(&self) -> CFTypeRef {
        self.0
    }
}
impl Drop for CfOwned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

fn cf_str(s: &str) -> Option<CfOwned> {
    CfOwned::new(unsafe {
        CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as CFIndex, K_CF_STRING_ENCODING_UTF8, 0)
    })
}

fn cf_read_string(cf: CFTypeRef) -> Option<String> {
    if cf.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(cf) != CFStringGetTypeID() {
            return None;
        }
        let len = CFStringGetLength(cf);
        if len <= 0 {
            return Some(String::new());
        }
        let cap = (len as usize).min(1024) * 4 + 1;
        let mut buf = vec![0u8; cap];
        if CFStringGetCString(cf, buf.as_mut_ptr() as *mut c_char, cap as CFIndex, K_CF_STRING_ENCODING_UTF8) != 0 {
            return Some(CStr::from_ptr(buf.as_ptr() as *const c_char).to_string_lossy().into_owned());
        }
    }
    None
}

fn cf_read_i64(cf: CFTypeRef) -> Option<i64> {
    if cf.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(cf) != CFNumberGetTypeID() {
            return None;
        }
        let mut out: i64 = 0;
        if CFNumberGetValue(cf, K_CF_NUMBER_SINT64_TYPE, (&mut out as *mut i64).cast()) != 0 {
            return Some(out);
        }
    }
    None
}

fn cf_read_bool(cf: CFTypeRef) -> Option<bool> {
    if cf.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(cf) == CFBooleanGetTypeID() {
            return Some(CFBooleanGetValue(cf) != 0);
        }
    }
    None
}

/// Enumerates all on-screen macOS application windows in front-to-back Z-order via CoreGraphics
/// (`< 1ms`, zero subprocesses).
pub fn enumerate_macos_onscreen_windows() -> Vec<DesktopWindowDescriptor> {
    let opts = K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS;
    let Some(arr) = CfOwned::new(unsafe { CGWindowListCopyWindowInfo(opts, K_CG_NULL_WINDOW_ID) }) else {
        return Vec::new();
    };
    let (Some(k_num), Some(k_owner), Some(k_pid), Some(k_name), Some(k_layer), Some(k_bounds), Some(k_onscreen)) = (
        cf_str("kCGWindowNumber"),
        cf_str("kCGWindowOwnerName"),
        cf_str("kCGWindowOwnerPID"),
        cf_str("kCGWindowName"),
        cf_str("kCGWindowLayer"),
        cf_str("kCGWindowBounds"),
        cf_str("kCGWindowIsOnscreen"),
    ) else {
        return Vec::new();
    };

    let count = unsafe { CFArrayGetCount(arr.as_ptr()).max(0) as usize };
    let mut out = Vec::with_capacity(count.min(128));
    for i in 0..count {
        let dict = unsafe { CFArrayGetValueAtIndex(arr.as_ptr(), i as CFIndex) };
        if dict.is_null() || unsafe { CFGetTypeID(dict) != CFDictionaryGetTypeID() } {
            continue;
        }
        let Some(wid) = cf_read_i64(unsafe { CFDictionaryGetValue(dict, k_num.as_ptr()) })
            .and_then(|v| u32::try_from(v).ok())
        else {
            continue;
        };
        let owner_name = cf_read_string(unsafe { CFDictionaryGetValue(dict, k_owner.as_ptr()) }).unwrap_or_default();
        if owner_name.is_empty() {
            continue;
        }
        let owner_pid = cf_read_i64(unsafe { CFDictionaryGetValue(dict, k_pid.as_ptr()) }).unwrap_or(0) as i32;
        let title = cf_read_string(unsafe { CFDictionaryGetValue(dict, k_name.as_ptr()) }).unwrap_or_default();
        let layer = cf_read_i64(unsafe { CFDictionaryGetValue(dict, k_layer.as_ptr()) }).unwrap_or(0) as i32;
        let is_onscreen = cf_read_bool(unsafe { CFDictionaryGetValue(dict, k_onscreen.as_ptr()) }).unwrap_or(true);
        let bounds_dict = unsafe { CFDictionaryGetValue(dict, k_bounds.as_ptr()) };
        let mut rect = CGRect::default();
        let has_bounds = !bounds_dict.is_null()
            && unsafe { CFGetTypeID(bounds_dict) == CFDictionaryGetTypeID() }
            && unsafe { CGRectMakeWithDictionaryRepresentation(bounds_dict, &mut rect) != 0 };
        if !has_bounds {
            continue;
        }
        out.push(DesktopWindowDescriptor {
            window_id: wid,
            owner_name,
            owner_pid,
            title,
            layer,
            bounds: [rect.origin.x, rect.origin.y, rect.size.width, rect.size.height],
            is_onscreen,
        });
    }
    out
}

/// Resolves the live target window descriptor for `app` / `window_title` / `explicit_window_id`.
pub fn resolve_macos_target_window(
    app: Option<&str>,
    window_title: Option<&str>,
    explicit_window_id: Option<u32>,
) -> Option<DesktopWindowDescriptor> {
    let wins = enumerate_macos_onscreen_windows();
    select_target_window(&wins, app, window_title, explicit_window_id).cloned()
}

/// Returns the PID and owner name of the current frontmost standard (layer-0) on-screen window.
fn frontmost_standard_window() -> Option<(i32, String)> {
    enumerate_macos_onscreen_windows()
        .into_iter()
        .find(DesktopWindowDescriptor::is_standard_visible_window)
        .map(|w| (w.owner_pid, w.owner_name))
}

/// Brings an exact macOS process PID frontmost via in-process `AXUIElement` (`AXFrontmost` + `AXRaise`),
/// falling back to exact-PID `System Events` if AX alone does not raise it, and verifies via
/// `CGWindowListCopyWindowInfo` that `pid` is actually frontmost (fail-closed if occluded/other Space).
pub fn activate_macos_pid_verified(pid: i32, max_wait_ms: u64) -> Result<bool, String> {
    if pid <= 0 {
        return Err(format!("Invalid target PID {pid}"));
    }
    if frontmost_standard_window().is_some_and(|(fp, _)| fp == pid) {
        return Ok(false);
    }
    // Stage 1: Native in-process AX activation by exact PID (0ms subprocess, works for all GUI toolkits)
    if let Some(app_el) = CfOwned::new(unsafe { AXUIElementCreateApplication(pid) }) {
        if let Some(k_front) = cf_str("AXFrontmost") {
            let _ = unsafe { AXUIElementSetAttributeValue(app_el.as_ptr(), k_front.as_ptr(), kCFBooleanTrue) };
        }
        if let (Some(k_win), Some(k_raise)) = (cf_str("AXFocusedWindow"), cf_str("AXRaise")) {
            let mut win_ptr: CFTypeRef = std::ptr::null();
            if unsafe { AXUIElementCopyAttributeValue(app_el.as_ptr(), k_win.as_ptr(), &mut win_ptr) } == 0 {
                if let Some(win_owned) = CfOwned::new(win_ptr) {
                    let _ = unsafe { AXUIElementPerformAction(win_owned.as_ptr(), k_raise.as_ptr()) };
                }
            }
        }
    }
    let deadline = Instant::now() + Duration::from_millis(max_wait_ms.clamp(100, 2_000));
    let mut tried_se = false;
    loop {
        if frontmost_standard_window().is_some_and(|(fp, _)| fp == pid) {
            return Ok(true);
        }
        let now = Instant::now();
        if now >= deadline {
            let actual = frontmost_standard_window().map(|(p, n)| format!("{n} (pid={p})")).unwrap_or_else(|| "none".into());
            return Err(format!(
                "WINDOW_OCCLUDED_OR_OTHER_SPACE: Target PID {pid} did not become frontmost within {max_wait_ms}ms (frontmost is {actual})."
            ));
        }
        // Stage 2: Exact-PID System Events activation if AX alone didn't switch Spaces/focus
        if !tried_se && deadline.saturating_duration_since(now) <= Duration::from_millis(max_wait_ms.saturating_sub(100)) {
            tried_se = true;
            let script = format!(r#"tell application "System Events" to set frontmost of (first process whose unix id is {pid}) to true"#);
            let mut cmd = Command::new("osascript");
            cmd.args(["-e", &script]);
            let _ = run_command_bounded(&mut cmd, None, Duration::from_secs(2), None, false);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Fast `< 1ms` in-process macOS window inventory grouped by app, including exact `windowId` and `ownerPid`.
pub fn list_macos_windows_fast() -> Value {
    let wins = enumerate_macos_onscreen_windows();
    let front_pid = wins.iter().find(|w| w.is_standard_visible_window()).map(|w| w.owner_pid);
    let mut grouped: BTreeMap<String, (i32, bool, Vec<Value>)> = BTreeMap::new();
    for w in wins.into_iter().filter(DesktopWindowDescriptor::is_standard_visible_window) {
        let entry = grouped.entry(w.owner_name.clone()).or_insert_with(|| (w.owner_pid, Some(w.owner_pid) == front_pid, Vec::new()));
        entry.2.push(json!({
            "windowId": w.window_id,
            "title": w.title,
            "bounds": [w.bounds[0].round() as i64, w.bounds[1].round() as i64, w.bounds[2].round() as i64, w.bounds[3].round() as i64]
        }));
    }
    let apps: Vec<Value> = grouped
        .into_iter()
        .map(|(app, (pid, front, ws))| json!({ "app": app, "pid": pid, "frontmost": front, "windowCount": ws.len(), "windows": ws }))
        .collect();
    json!({ "apps": apps, "backend": "macos_cgwindow_native" })
}

/// Captures ONLY the exact target macOS application window:
/// - **Tier 1:** `/usr/sbin/screencapture -l <CGWindowID> -o -x -t jpg` (zero focus change; works
///   even when covered by other windows whenever macOS Screen Recording TCC permits `-l`).
/// - **Tier 2:** When macOS rejects `-l <wid>`, activates the exact target `owner_pid` and VERIFIES
///   via `CGWindowListCopyWindowInfo` that it is frontmost (fail-closed if on another Space/occluded),
///   captures full display, restores the user's previous frontmost PID, and crops to exact Retina `windowBounds`.
pub fn capture_macos_window_isolated(
    media_dir: &Path,
    app: Option<&str>,
    window_title: Option<&str>,
    explicit_window_id: Option<u32>,
) -> Result<Value, String> {
    let initial_wins = enumerate_macos_onscreen_windows();
    let frontmost_before = initial_wins
        .iter()
        .find(|w| w.is_standard_visible_window())
        .map(|w| (w.owner_pid, w.owner_name.clone()));
    let mut win = select_target_window(&initial_wins, app, window_title, explicit_window_id)
        .cloned()
        .ok_or_else(|| {
            format!(
                "WINDOW_NOT_FOUND: No visible on-screen macOS window matched app={app:?} title={window_title:?} windowId={explicit_window_id:?}. Launch or unminimize the target app first (or pass full_screen=true for full display)."
            )
        })?;
    ensure_private_runtime_dir(media_dir)?;
    let seq = WINDOW_CAPTURE_RING_SEQ.fetch_add(1, Ordering::Relaxed);
    let slot = seq % EPHEMERAL_WINDOW_RING_SLOTS;
    let fpath = media_dir.join(format!("window-slot-{slot}.jpg"));
    let _ = std::fs::remove_file(&fpath);

    // Tier 1: Direct zero-focus-steal CGWindowID capture
    let wid_str = win.window_id.to_string();
    let mut cmd = Command::new("/usr/sbin/screencapture");
    cmd.args(["-l", &wid_str, "-o", "-x", "-t", "jpg"]).arg(&fpath);
    let t1_ok = run_command_bounded(&mut cmd, None, Duration::from_secs(6), None, false)
        .is_ok_and(|out| out.status.success() && fpath.exists());

    let mut capture_backend = "macos_screencapture_cgwindow_isolated";
    let mut focus_restored = false;
    if !t1_ok {
        // Tier 2: PID-verified frontmost activation -> capture -> restore user's PID -> exact Retina window crop!
        let switched = frontmost_before.as_ref().is_none_or(|(fp, _)| *fp != win.owner_pid);
        if switched {
            activate_macos_pid_verified(win.owner_pid, 600)?;
            std::thread::sleep(Duration::from_millis(60));
            if let Some(refreshed) = resolve_macos_target_window(Some(&win.owner_name), window_title, Some(win.window_id))
                .or_else(|| resolve_macos_target_window(Some(&win.owner_name), window_title, None))
            {
                win = refreshed;
            }
        }
        let mut full_cmd = Command::new("/usr/sbin/screencapture");
        full_cmd.args(["-x", "-t", "jpg"]).arg(&fpath);
        let full_out = run_command_bounded(&mut full_cmd, None, Duration::from_secs(6), None, false)
            .map_err(|e| format!("screencapture fallback launch failed: {e}"))?;
        if switched {
            if let Some((prev_pid, _)) = frontmost_before {
                if activate_macos_pid_verified(prev_pid, 350).is_ok() {
                    focus_restored = true;
                }
            }
        }
        if !full_out.status.success() || !fpath.exists() {
            let stderr = String::from_utf8_lossy(&full_out.stderr).trim().to_string();
            return Err(format!(
                "screencapture failed for '{}' (check macOS Screen Recording TCC permission): {stderr}",
                win.owner_name
            ));
        }
        // Crop full-display JPEG to exact target window bounds in Retina pixels via built-in macOS `sips`.
        let disp = unsafe { CGDisplayBounds(CGMainDisplayID()) };
        let disp_bounds = [disp.origin.x, disp.origin.y, disp.size.width, disp.size.height];
        if let Ok(raw_bytes) = std::fs::read(&fpath) {
            if let Ok(m) = decode_image_metadata(&raw_bytes) {
                let iw = m.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
                let ih = m.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
                if let Some((cx, cy, cw, ch)) = compute_window_crop_rect_px(win.bounds, disp_bounds, (iw, ih)) {
                    let mut sips = Command::new("/usr/bin/sips");
                    sips.args([
                        "-c", &ch.to_string(), &cw.to_string(),
                        "--cropOffset", &cy.to_string(), &cx.to_string(),
                    ])
                    .arg(&fpath)
                    .arg("--out")
                    .arg(&fpath);
                    let _ = run_command_bounded(&mut sips, None, Duration::from_secs(4), None, false);
                }
            }
        }
        capture_backend = "macos_screencapture_focus_crop_isolated";
    }

    let bytes = std::fs::read(&fpath).map_err(|e| format!("Failed reading window screenshot: {e}"))?;
    if seq % 8 == 0 {
        let _ = sweep_workspace_media_dir(media_dir, &CuaMediaSweepPolicy::default());
    }
    let meta = decode_image_metadata(&bytes).unwrap_or_else(|_| json!({}));
    Ok(json!({
        "path": fpath.display().to_string(),
        "ringSlot": slot,
        "byteLength": bytes.len(),
        "metadata": meta,
        "captureBackend": capture_backend,
        "captureScope": "window_isolated",
        "focusRestored": focus_restored,
        "windowId": win.window_id,
        "ownerApp": win.owner_name,
        "ownerPid": win.owner_pid,
        "windowTitle": win.title,
        "windowBounds": [
            win.bounds[0].round() as i64,
            win.bounds[1].round() as i64,
            win.bounds[2].round() as i64,
            win.bounds[3].round() as i64
        ]
    }))
}

fn post_mouse_event(src: CGEventSourceRef, ev_type: u32, pt: CGPoint, ev_num: i64, click_state: i64, cg_flags: u64) -> Result<(), String> {
    unsafe {
        let ev = CGEventCreateMouseEvent(src, ev_type, pt, K_CG_MOUSE_BUTTON_LEFT);
        if ev.is_null() {
            return Err("CGEventCreateMouseEvent failed (check Accessibility permission)".into());
        }
        CGEventSetIntegerValueField(ev, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
        CGEventSetIntegerValueField(ev, K_CG_MOUSE_EVENT_NUMBER, ev_num);
        CGEventSetIntegerValueField(ev, K_CG_MOUSE_EVENT_BUTTON_NUMBER, K_CG_MOUSE_BUTTON_LEFT as i64);
        if click_state > 0 {
            CGEventSetIntegerValueField(ev, K_CG_MOUSE_EVENT_CLICK_STATE, click_state);
        }
        CGEventSetFlags(ev, cg_flags);
        CGEventPost(K_CG_HID_EVENT_TAP, ev);
        CFRelease(ev as CFTypeRef);
    }
    Ok(())
}

/// Draws up to `MAX_CANVAS_STROKES_PER_CALL` (64) smooth, densified polylines directly onto a
/// live macOS canvas (GIMP, Figma, Photoshop, Procreate) in ONE tool call via native `CGEvent`,
/// tagged `0x48454156` with HS-27 overlay protection and instant Human Override release safety.
pub fn dispatch_macos_draw_strokes_native(
    strokes: &[Vec<(f64, f64)>],
    step_delay_ms: u64,
    max_step_px: f64,
    cdp_modifiers: u32,
    window_origin: Option<(f64, f64)>,
) -> Result<Value, String> {
    if strokes.is_empty() {
        return Err("STROKES_EMPTY: 'strokes' must contain at least 1 polyline".into());
    }
    if strokes.len() > MAX_CANVAS_STROKES_PER_CALL {
        return Err(format!(
            "STROKES_LIMIT_EXCEEDED: max {MAX_CANVAS_STROKES_PER_CALL} polylines per draw_strokes call (got {})",
            strokes.len()
        ));
    }
    let total_input_pts: usize = strokes.iter().map(Vec::len).sum();
    if total_input_pts > MAX_CANVAS_INPUT_POINTS_PER_CALL {
        return Err(format!(
            "STROKES_POINTS_LIMIT_EXCEEDED: max {MAX_CANVAS_INPUT_POINTS_PER_CALL} total input points per call (got {total_input_pts})"
        ));
    }
    let step_px = if max_step_px.is_finite() && max_step_px > 0.0 {
        max_step_px
    } else {
        DEFAULT_STROKE_STEP_PX
    };
    let mut planned: Vec<Vec<(f64, f64)>> = Vec::with_capacity(strokes.len());
    for (idx, poly) in strokes.iter().enumerate() {
        let samples = plan_polyline_stroke_samples(poly, step_px, window_origin)
            .map_err(|e| format!("stroke #{idx}: {e}"))?;
        for &(px, py) in &samples {
            if let Some(b) = point_hits_live_overlay(px, py) {
                return Err(format!(
                    "HS27_SELF_CLICK_BLOCKED: Refused stroke #{idx} point ({px:.0},{py:.0}) intersecting live MEOWACC Overlay HUD [{:.0},{:.0} {:.0}x{:.0}]",
                    b[0], b[1], b[2], b[3]
                ));
            }
        }
        planned.push(samples);
    }

    if !cfg!(test) {
        ensure_macos_post_event_authorized()?;
    }
    if let Some(reason) = is_external_human_override_active() {
        return Err(format!("human_has_control: Human Override is active ({reason})."));
    }

    let started = Instant::now();
    let src = CfOwned::new(unsafe { CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE) })
        .ok_or("CGEventSourceCreate failed")?;
    let cg_flags = cdp_modifiers_to_macos_flags(cdp_modifiers);
    let instant = cfg!(test)
        || std::env::var("HEAV3NS_INSTANT_INPUT")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
    let sample_sleep = Duration::from_millis(if instant { 0 } else { step_delay_ms.clamp(1, 25) });
    let inter_stroke_sleep = Duration::from_millis(if instant { 0 } else { 18 });

    let mut total_samples: usize = 0;
    for samples in &planned {
        if let Some(reason) = is_external_human_override_active() {
            return Err(format!("human_has_control: Human Override is active ({reason})."));
        }
        let ev_num = STROKE_EVENT_SEQ.fetch_add(1, Ordering::Relaxed);
        let first = CGPoint { x: samples[0].0, y: samples[0].1 };
        post_mouse_event(src.as_ptr(), K_CG_EVENT_MOUSE_MOVED, first, ev_num, 0, cg_flags)?;
        if !instant {
            std::thread::sleep(Duration::from_millis(6));
        }
        post_mouse_event(src.as_ptr(), K_CG_EVENT_LEFT_MOUSE_DOWN, first, ev_num, 1, cg_flags)?;
        if !instant {
            std::thread::sleep(Duration::from_millis(8));
        }

        let mut last = first;
        let mut aborted: Option<String> = None;
        for &(px, py) in &samples[1..] {
            if let Some(reason) = is_external_human_override_active() {
                aborted = Some(format!("human_has_control: Human Override is active ({reason})."));
                break;
            }
            last = CGPoint { x: px, y: py };
            post_mouse_event(src.as_ptr(), K_CG_EVENT_LEFT_MOUSE_DRAGGED, last, ev_num, 0, cg_flags)?;
            total_samples += 1;
            if !sample_sleep.is_zero() {
                std::thread::sleep(sample_sleep);
            }
        }
        // Always release LEFT_MOUSE_UP cleanly even on Human Override abort!
        let _ = post_mouse_event(src.as_ptr(), K_CG_EVENT_LEFT_MOUSE_UP, last, ev_num, 1, cg_flags);
        if let Some(err) = aborted {
            return Err(err);
        }
        if !inter_stroke_sleep.is_zero() {
            std::thread::sleep(inter_stroke_sleep);
        }
    }

    Ok(json!({
        "ok": true,
        "action": "draw_strokes",
        "strokeCount": planned.len(),
        "inputPoints": total_input_pts,
        "emittedSamples": total_samples,
        "relativeToWindow": window_origin.is_some(),
        "elapsedMs": started.elapsed().as_millis() as u64,
        "backend": "macos_cgevent_multistroke_native"
    }))
}
