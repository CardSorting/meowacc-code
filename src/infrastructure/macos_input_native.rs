// [LAYER: INFRASTRUCTURE]
//! Native in-process macOS `CoreGraphics` (`CGEvent`) mouse/keyboard dispatcher and
//! `ApplicationServices` (`AXUIElement`) frontmost app activator.
//! Eliminates ~180–650ms per-action `osascript` / `System Events` subprocess overhead while
//! stamping EVERY synthetic mouse & keyboard event with `0x48454156` (`kCGEventSourceUserData`)
//! so `MEOWACC` Overlay's `HumanOverrideMonitor` stays 100% deterministic.

use crate::infrastructure::cua_live_presence::{
    is_external_human_override_active, point_hits_live_overlay,
};
use crate::infrastructure::macos_ax_native::resolve_macos_app_pid;
use crate::infrastructure::macos_tcc_and_cgevent::ensure_macos_post_event_authorized;
use crate::plumbing::cua_input_primitives::{
    cdp_modifiers_to_macos_flags, cdp_modifiers_to_macos_vks, compile_key_chord_strict,
    plan_drag_trajectory, MACOS_CG_FLAG_ALTERNATE, MACOS_CG_FLAG_COMMAND, MACOS_CG_FLAG_CONTROL,
    MACOS_CG_FLAG_SHIFT, MACOS_VK_COMMAND, MACOS_VK_CONTROL, MACOS_VK_OPTION, MACOS_VK_SHIFT,
};
use serde_json::{json, Value};
use std::ffi::c_void;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFBooleanRef = *const c_void;
type AXUIElementRef = *const c_void;
type CGEventRef = *mut c_void;
type CGEventSourceRef = *const c_void;
type CFIndex = isize;
type AXError = i32;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_EVENT_SOURCE_STATE_PRIVATE: i32 = -1;
const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
const K_CG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
const K_CG_EVENT_RIGHT_MOUSE_UP: u32 = 4;
const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
const K_CG_EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
const K_CG_EVENT_FLAGS_CHANGED: u32 = 12;
const K_CG_EVENT_OTHER_MOUSE_DOWN: u32 = 25;
const K_CG_EVENT_OTHER_MOUSE_UP: u32 = 26;
const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
const K_CG_MOUSE_BUTTON_RIGHT: u32 = 1;
const K_CG_MOUSE_BUTTON_CENTER: u32 = 2;
const K_CG_MOUSE_EVENT_NUMBER: u32 = 0;
const K_CG_MOUSE_EVENT_CLICK_STATE: u32 = 1;
const K_CG_MOUSE_EVENT_BUTTON_NUMBER: u32 = 3;
const K_CG_EVENT_SOURCE_USER_DATA: u32 = 42;
static NEXT_MOUSE_EVENT_NUMBER: AtomicI64 = AtomicI64::new(1);
const K_CG_SCROLL_EVENT_UNIT_PIXEL: u32 = 0;
const K_CG_SCROLL_WHEEL_EVENT_IS_CONTINUOUS: u32 = 88;
const K_CG_SCROLL_WHEEL_EVENT_SCROLL_PHASE: u32 = 99;
const K_CG_SCROLL_PHASE_BEGAN: i64 = 1;
const K_CG_SCROLL_PHASE_CHANGED: i64 = 2;
const K_CG_SCROLL_PHASE_ENDED: i64 = 4;
const AGENT_SYNTHETIC_EVENT_TAG: i64 = 0x4845_4156;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: CFBooleanRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(boolean: CFBooleanRef) -> u8;
    fn CFStringCreateWithBytes(
        alloc: CFTypeRef,
        bytes: *const u8,
        num_bytes: CFIndex,
        encoding: u32,
        is_external: u8,
    ) -> CFStringRef;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> AXError;
    fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> AXError;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceCreate(state_id: i32) -> CGEventSourceRef;
    fn CGEventCreate(source: CGEventSourceRef) -> CGEventRef;
    fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    fn CGEventCreateMouseEvent(
        source: CGEventSourceRef,
        mouse_type: u32,
        mouse_cursor_position: CGPoint,
        mouse_button: u32,
    ) -> CGEventRef;
    fn CGEventCreateScrollWheelEvent2(
        source: CGEventSourceRef,
        units: u32,
        wheel_count: u32,
        wheel1: i32,
        wheel2: i32,
        wheel3: i32,
    ) -> CGEventRef;
    fn CGEventCreateKeyboardEvent(
        source: CGEventSourceRef,
        virtual_key: u16,
        key_down: u8,
    ) -> CGEventRef;
    fn CGEventSetType(event: CGEventRef, event_type: u32);
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventKeyboardSetUnicodeString(
        event: CGEventRef,
        string_length: usize,
        unicode_string: *const u16,
    );
    fn CGEventSetLocation(event: CGEventRef, location: CGPoint);
    fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    fn CGEventPost(tap: u32, event: CGEventRef);
}

/// RAII private `CGEventSource` (`kCGEventSourceStatePrivate`) isolating synthetic events from
/// lingering physical HID modifier states (CapsLock/Shift/Karabiner) so `Alt` shortcuts and
/// unmodified clicks are 100% deterministic.
struct PrivateEventSource(CGEventSourceRef);

impl PrivateEventSource {
    fn new() -> Self {
        Self(unsafe { CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE) })
    }
    fn ptr(&self) -> CGEventSourceRef {
        self.0
    }
}

impl Drop for PrivateEventSource {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0 as CFTypeRef) };
        }
    }
}

fn vk_to_macos_cg_flag(vk: u16) -> u64 {
    match vk {
        MACOS_VK_OPTION => MACOS_CG_FLAG_ALTERNATE,
        MACOS_VK_CONTROL => MACOS_CG_FLAG_CONTROL,
        MACOS_VK_SHIFT => MACOS_CG_FLAG_SHIFT,
        MACOS_VK_COMMAND => MACOS_CG_FLAG_COMMAND,
        _ => 0,
    }
}

fn cf_str_once(s: &str) -> CFStringRef {
    unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            s.as_ptr(),
            s.len() as CFIndex,
            K_CF_STRING_ENCODING_UTF8,
            0,
        )
    }
}

/// Checks if `app_name` is already frontmost in ~0.4ms via `AXUIElement` (zero subprocess!).
/// If not frontmost, raises it in-process via `AXFrontmost = true` + `AXRaise` (~4ms + 45ms settle).
/// Returns `Ok(false)` if already frontmost, `Ok(true)` if activated, or `Err` to allow fallback.
pub fn ensure_macos_app_frontmost_native(app_name: &str) -> Result<bool, String> {
    let pid = resolve_macos_app_pid(app_name)
        .ok_or_else(|| format!("Process '{app_name}' not running"))?;
    let app = unsafe { AXUIElementCreateApplication(pid) };
    if app.is_null() {
        return Err("AXUIElementCreateApplication returned null".to_string());
    }
    let attr_front = cf_str_once("AXFrontmost");
    let mut val: CFTypeRef = std::ptr::null();
    let err = unsafe { AXUIElementCopyAttributeValue(app, attr_front, &mut val) };
    let mut already_front = false;
    if err == 0 && !val.is_null() {
        unsafe {
            if CFGetTypeID(val) == CFBooleanGetTypeID() && CFBooleanGetValue(val) != 0 {
                already_front = true;
            }
            CFRelease(val);
        }
    }
    if already_front {
        unsafe {
            CFRelease(attr_front);
            CFRelease(app);
        }
        return Ok(false);
    }

    let set_err = unsafe { AXUIElementSetAttributeValue(app, attr_front, kCFBooleanTrue) };
    if set_err == 0 {
        let attr_win = cf_str_once("AXFocusedWindow");
        let mut win: CFTypeRef = std::ptr::null();
        if unsafe { AXUIElementCopyAttributeValue(app, attr_win, &mut win) } == 0 && !win.is_null() {
            let act_raise = cf_str_once("AXRaise");
            unsafe {
                let _ = AXUIElementPerformAction(win, act_raise);
                CFRelease(act_raise);
                CFRelease(win);
            }
        }
        unsafe {
            CFRelease(attr_win);
            CFRelease(attr_front);
            CFRelease(app);
        }
        std::thread::sleep(Duration::from_millis(45));
        return Ok(true);
    }

    unsafe {
        CFRelease(attr_front);
        CFRelease(app);
    }
    Err(format!("AXFrontmost activation returned AXError={set_err}"))
}

/// Minimum-jerk quintic easing (`10u^3 - 15u^4 + 6u^5`): zero start/end velocity & acceleration.
#[inline]
fn minimum_jerk(u: f64) -> f64 {
    let t = u.clamp(0.0, 1.0);
    t * t * t * (10.0 + t * (-15.0 + 6.0 * t))
}

/// Plans a smooth, natural minimum-jerk curved pointer path from `(sx, sy)` to `(tx, ty)` at
/// ~120Hz ProMotion cadence with Fitts's-Law distance-adaptive steps and subtle organic arc.
pub fn plan_smooth_pointer_path(sx: f64, sy: f64, tx: f64, ty: f64) -> Vec<(f64, f64)> {
    let dx = tx - sx;
    let dy = ty - sy;
    let dist = dx.hypot(dy);
    if !dist.is_finite() || dist < 6.0 {
        return vec![(tx, ty)];
    }
    // Fitts's-Law duration: ~55ms for short moves up to ~185ms for cross-screen sweeps (6..22 frames @ 8.3ms)
    let duration_ms = (52.0 + 34.0 * (dist / 24.0).max(1.0).log2()).clamp(55.0, 185.0);
    let steps = ((duration_ms / 8.33).round() as usize).clamp(6, 22);
    let arc_amp = (dist * 0.05).min(22.0);
    let arc_sign = if (dx + dy) >= 0.0 { 1.0 } else { -1.0 };
    let perp_x = (-dy / dist) * arc_sign;
    let perp_y = (dx / dist) * arc_sign;

    let mut pts = Vec::with_capacity(steps);
    for i in 1..=steps {
        let u = i as f64 / steps as f64;
        if i == steps {
            pts.push((tx, ty));
        } else {
            let e = minimum_jerk(u);
            let arc = (std::f64::consts::PI * u).sin() * arc_amp;
            pts.push((sx + dx * e + perp_x * arc, sy + dy * e + perp_y * arc));
        }
    }
    pts
}

/// Single smooth continuous trackpad scroll frame with exact pixel delta and macOS `ScrollPhase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmoothScrollPulse {
    pub dx: i32,
    pub dy: i32,
    pub phase: i64,
}

/// Distributes `(total_dx, total_dy)` pixels across 12..24 continuous 120Hz trackpad frames using
/// minimum-jerk quintic easing and exact residual error diffusion (`sum == total`, 0px drift).
pub fn plan_smooth_scroll_pulses(total_dx: i32, total_dy: i32) -> Vec<SmoothScrollPulse> {
    let mag = (total_dx.abs().max(total_dy.abs())) as f64;
    if mag < 1.0 {
        return Vec::new();
    }
    let steps = ((10.0 + (mag / 55.0).sqrt() * 4.5).round() as usize).clamp(12, 24);
    let mut pulses = Vec::with_capacity(steps);
    let mut emitted_x: i32 = 0;
    let mut emitted_y: i32 = 0;
    for i in 1..=steps {
        let u = i as f64 / steps as f64;
        let cum = minimum_jerk(u);
        let target_x = if i == steps { total_dx } else { (total_dx as f64 * cum).round() as i32 };
        let target_y = if i == steps { total_dy } else { (total_dy as f64 * cum).round() as i32 };
        let step_dx = target_x - emitted_x;
        let step_dy = target_y - emitted_y;
        emitted_x = target_x;
        emitted_y = target_y;
        let phase = if i == 1 {
            K_CG_SCROLL_PHASE_BEGAN
        } else if i == steps {
            K_CG_SCROLL_PHASE_ENDED
        } else {
            K_CG_SCROLL_PHASE_CHANGED
        };
        pulses.push(SmoothScrollPulse { dx: step_dx, dy: step_dy, phase });
    }
    pulses
}

fn current_macos_cursor_location() -> Option<CGPoint> {
    unsafe {
        let ev = CGEventCreate(std::ptr::null());
        if ev.is_null() {
            return None;
        }
        let loc = CGEventGetLocation(ev);
        CFRelease(ev as CFTypeRef);
        if loc.x.is_finite() && loc.y.is_finite() { Some(loc) } else { None }
    }
}

fn instant_input_enabled() -> bool {
    cfg!(test)
        || std::env::var("HEAV3NS_INSTANT_INPUT")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

fn post_tagged_mouse_move(src: CGEventSourceRef, pt: CGPoint, cg_flags: u64) -> Result<(), String> {
    unsafe {
        let mv = CGEventCreateMouseEvent(src, K_CG_EVENT_MOUSE_MOVED, pt, K_CG_MOUSE_BUTTON_LEFT);
        if mv.is_null() {
            return Err("CGEventCreateMouseEvent failed (check Accessibility permission)".to_string());
        }
        CGEventSetIntegerValueField(mv, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
        CGEventSetFlags(mv, cg_flags);
        CGEventPost(K_CG_HID_EVENT_TAP, mv);
        CFRelease(mv as CFTypeRef);
    }
    Ok(())
}

fn post_tagged_scroll_pulse(src: CGEventSourceRef, pt: CGPoint, dx: i32, dy: i32, phase: i64, cg_flags: u64) {
    unsafe {
        let ev = CGEventCreateScrollWheelEvent2(
            src,
            K_CG_SCROLL_EVENT_UNIT_PIXEL,
            2,
            dy,
            dx,
            0,
        );
        if !ev.is_null() {
            CGEventSetIntegerValueField(ev, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
            CGEventSetIntegerValueField(ev, K_CG_SCROLL_WHEEL_EVENT_IS_CONTINUOUS, 1);
            CGEventSetIntegerValueField(ev, K_CG_SCROLL_WHEEL_EVENT_SCROLL_PHASE, phase);
            CGEventSetFlags(ev, cg_flags);
            CGEventSetLocation(ev, pt);
            CGEventPost(K_CG_HID_EVENT_TAP, ev);
            CFRelease(ev as CFTypeRef);
        }
    }
}

/// Emits spec-compliant macOS `kCGEventFlagsChanged` (type `12`) cumulative modifier transitions
/// on a private `CGEventSource` so AppKit, Chromium, and Electron never drop `Alt`/Option chords.
fn post_modifier_keys_transition(src: CGEventSourceRef, vks: &[u16], full_flags: u64, key_down: bool) {
    if vks.is_empty() {
        return;
    }
    let mut running = if key_down { 0u64 } else { full_flags };
    let ordered: Vec<u16> = if key_down {
        vks.to_vec()
    } else {
        vks.iter().rev().copied().collect()
    };
    unsafe {
        for vk in ordered {
            let bit = vk_to_macos_cg_flag(vk);
            if key_down { running |= bit; } else { running &= !bit; }
            let ev = CGEventCreateKeyboardEvent(src, vk, u8::from(key_down));
            if !ev.is_null() {
                CGEventSetType(ev, K_CG_EVENT_FLAGS_CHANGED);
                CGEventSetIntegerValueField(ev, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
                CGEventSetFlags(ev, running);
                CGEventPost(K_CG_HID_EVENT_TAP, ev);
                CFRelease(ev as CFTypeRef);
            }
        }
    }
    if !instant_input_enabled() {
        std::thread::sleep(Duration::from_millis(6));
    }
}

/// Modifier-preserving native `CGEvent` mouse click/double-click/triple-click/right-click/
/// middle-click/hover/scroll dispatcher using a private `CGEventSource`, monotonic `kCGMouseEventNumber`,
/// and cumulative `kCGEventFlagsChanged` transitions so double-clicks and `Alt+Click` never drop.
pub fn dispatch_macos_mouse_native_with_modifiers(
    action: &str,
    x: f64,
    y: f64,
    click_count: u32,
    delta_x: i64,
    delta_y: i64,
    cdp_modifiers: u32,
) -> Result<Value, String> {
    if !cfg!(test) {
        ensure_macos_post_event_authorized()?;
    }
    let started = Instant::now();
    let act = action.to_ascii_lowercase();
    let pt = CGPoint { x, y };
    let instant = instant_input_enabled();
    let cg_flags = cdp_modifiers_to_macos_flags(cdp_modifiers);
    let mod_vks = cdp_modifiers_to_macos_vks(cdp_modifiers);
    let source = PrivateEventSource::new();

    if instant {
        post_tagged_mouse_move(source.ptr(), pt, cg_flags)?;
    } else {
        let start = current_macos_cursor_location().unwrap_or(pt);
        let path = plan_smooth_pointer_path(start.x, start.y, x, y);
        let step_count = path.len();
        for (idx, (px, py)) in path.into_iter().enumerate() {
            if let Some(reason) = is_external_human_override_active() {
                return Err(format!("human_has_control: Human Override is active ({reason})."));
            }
            post_tagged_mouse_move(source.ptr(), CGPoint { x: px, y: py }, cg_flags)?;
            if idx + 1 < step_count {
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    }

    post_modifier_keys_transition(source.ptr(), &mod_vks, cg_flags, true);
    let exec_result: Result<(), String> = if act == "scroll" {
        let total_dy = (-delta_y).clamp(-1600, 1600) as i32;
        let total_dx = delta_x.clamp(-1600, 1600) as i32;
        if instant {
            post_tagged_scroll_pulse(source.ptr(), pt, total_dx, total_dy, K_CG_SCROLL_PHASE_CHANGED, cg_flags);
            Ok(())
        } else {
            std::thread::sleep(Duration::from_millis(8));
            let pulses = plan_smooth_scroll_pulses(total_dx, total_dy);
            let total_frames = pulses.len();
            let mut out = Ok(());
            for (idx, p) in pulses.into_iter().enumerate() {
                if let Some(reason) = is_external_human_override_active() {
                    post_tagged_scroll_pulse(source.ptr(), pt, 0, 0, K_CG_SCROLL_PHASE_ENDED, cg_flags);
                    out = Err(format!("human_has_control: Human Override is active ({reason})."));
                    break;
                }
                post_tagged_scroll_pulse(source.ptr(), pt, p.dx, p.dy, p.phase, cg_flags);
                if idx + 1 < total_frames {
                    std::thread::sleep(Duration::from_millis(8));
                }
            }
            out
        }
    } else if act != "hover" && act != "move" {
        if !instant {
            std::thread::sleep(Duration::from_millis(10));
        }
        let (down_type, up_type, btn) = match act.as_str() {
            "right_click" => (K_CG_EVENT_RIGHT_MOUSE_DOWN, K_CG_EVENT_RIGHT_MOUSE_UP, K_CG_MOUSE_BUTTON_RIGHT),
            "middle_click" => (K_CG_EVENT_OTHER_MOUSE_DOWN, K_CG_EVENT_OTHER_MOUSE_UP, K_CG_MOUSE_BUTTON_CENTER),
            _ => (K_CG_EVENT_LEFT_MOUSE_DOWN, K_CG_EVENT_LEFT_MOUSE_UP, K_CG_MOUSE_BUTTON_LEFT),
        };
        let clicks = click_count.clamp(1, 3);
        unsafe {
            for c in 1..=clicks {
                let ev_num = NEXT_MOUSE_EVENT_NUMBER.fetch_add(1, Ordering::Relaxed);
                let d = CGEventCreateMouseEvent(source.ptr(), down_type, pt, btn);
                if !d.is_null() {
                    CGEventSetIntegerValueField(d, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
                    CGEventSetIntegerValueField(d, K_CG_MOUSE_EVENT_NUMBER, ev_num);
                    CGEventSetIntegerValueField(d, K_CG_MOUSE_EVENT_BUTTON_NUMBER, btn as i64);
                    CGEventSetIntegerValueField(d, K_CG_MOUSE_EVENT_CLICK_STATE, c as i64);
                    CGEventSetFlags(d, cg_flags);
                    CGEventPost(K_CG_HID_EVENT_TAP, d);
                    CFRelease(d as CFTypeRef);
                }
                if !instant {
                    std::thread::sleep(Duration::from_millis(16));
                }
                let u = CGEventCreateMouseEvent(source.ptr(), up_type, pt, btn);
                if !u.is_null() {
                    CGEventSetIntegerValueField(u, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
                    CGEventSetIntegerValueField(u, K_CG_MOUSE_EVENT_NUMBER, ev_num);
                    CGEventSetIntegerValueField(u, K_CG_MOUSE_EVENT_BUTTON_NUMBER, btn as i64);
                    CGEventSetIntegerValueField(u, K_CG_MOUSE_EVENT_CLICK_STATE, c as i64);
                    CGEventSetFlags(u, cg_flags);
                    CGEventPost(K_CG_HID_EVENT_TAP, u);
                    CFRelease(u as CFTypeRef);
                }
                if !instant && c < clicks {
                    std::thread::sleep(Duration::from_millis(36));
                }
            }
        }
        Ok(())
    } else {
        Ok(())
    };
    post_modifier_keys_transition(source.ptr(), &mod_vks, cg_flags, false);
    exec_result?;

    Ok(json!({
        "ok": true,
        "action": act,
        "x": x,
        "y": y,
        "clickCount": click_count.clamp(1, 3),
        "modifiers": cdp_modifiers,
        "deltaX": delta_x,
        "deltaY": delta_y,
        "elapsedMs": started.elapsed().as_millis() as u64,
        "backend": "macos_cgevent_smooth_native"
    }))
}

/// Native `CoreGraphics` smooth element-to-element / coordinate drag with breakaway initiation,
/// modifier key wrapping (`Alt+Drag`, `Shift+Drag`, `Cmd+Drag`), and HS-27/Human Override guards.
pub fn dispatch_macos_drag_native(
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
    steps: Option<usize>,
    cdp_modifiers: u32,
) -> Result<Value, String> {
    if !cfg!(test) {
        ensure_macos_post_event_authorized()?;
    }
    let started = Instant::now();
    if let Some(reason) = is_external_human_override_active() {
        return Err(format!("human_has_control: Human Override is active ({reason})."));
    }
    for (lbl, px, py) in [("drag_start", from_x, from_y), ("drag_end", to_x, to_y)] {
        if let Some(b) = point_hits_live_overlay(px, py) {
            return Err(format!(
                "HS27_SELF_CLICK_BLOCKED: Refused {lbl} at ({px:.0},{py:.0}) intersecting live MEOWACC Overlay HUD [{:.0},{:.0} {:.0}x{:.0}]",
                b[0], b[1], b[2], b[3]
            ));
        }
    }
    let trajectory = plan_drag_trajectory(from_x, from_y, to_x, to_y, steps)?;
    let instant = instant_input_enabled();
    let cg_flags = cdp_modifiers_to_macos_flags(cdp_modifiers);
    let mod_vks = cdp_modifiers_to_macos_vks(cdp_modifiers);
    let start_pt = CGPoint { x: from_x, y: from_y };
    let end_pt = CGPoint { x: to_x, y: to_y };
    let source = PrivateEventSource::new();
    let ev_num = NEXT_MOUSE_EVENT_NUMBER.fetch_add(1, Ordering::Relaxed);

    post_tagged_mouse_move(source.ptr(), start_pt, cg_flags)?;
    if !instant {
        std::thread::sleep(Duration::from_millis(12));
    }
    post_modifier_keys_transition(source.ptr(), &mod_vks, cg_flags, true);

    unsafe {
        let down = CGEventCreateMouseEvent(source.ptr(), K_CG_EVENT_LEFT_MOUSE_DOWN, start_pt, K_CG_MOUSE_BUTTON_LEFT);
        if down.is_null() {
            post_modifier_keys_transition(source.ptr(), &mod_vks, cg_flags, false);
            return Err("CGEventCreateMouseEvent failed for drag start".to_string());
        }
        CGEventSetIntegerValueField(down, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
        CGEventSetIntegerValueField(down, K_CG_MOUSE_EVENT_NUMBER, ev_num);
        CGEventSetIntegerValueField(down, K_CG_MOUSE_EVENT_BUTTON_NUMBER, K_CG_MOUSE_BUTTON_LEFT as i64);
        CGEventSetIntegerValueField(down, K_CG_MOUSE_EVENT_CLICK_STATE, 1);
        CGEventSetFlags(down, cg_flags);
        CGEventPost(K_CG_HID_EVENT_TAP, down);
        CFRelease(down as CFTypeRef);
    }
    if !instant {
        std::thread::sleep(Duration::from_millis(20));
    }

    let wp_count = trajectory.len();
    let mut abort_err: Option<String> = None;
    let mut last_pt = start_pt;
    for pt in &trajectory {
        if let Some(reason) = is_external_human_override_active() {
            abort_err = Some(format!("human_has_control: Human Override is active ({reason})."));
            break;
        }
        last_pt = CGPoint { x: pt.x, y: pt.y };
        unsafe {
            let drag = CGEventCreateMouseEvent(source.ptr(), K_CG_EVENT_LEFT_MOUSE_DRAGGED, last_pt, K_CG_MOUSE_BUTTON_LEFT);
            if !drag.is_null() {
                CGEventSetIntegerValueField(drag, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
                CGEventSetIntegerValueField(drag, K_CG_MOUSE_EVENT_NUMBER, ev_num);
                CGEventSetIntegerValueField(drag, K_CG_MOUSE_EVENT_BUTTON_NUMBER, K_CG_MOUSE_BUTTON_LEFT as i64);
                CGEventSetFlags(drag, cg_flags);
                CGEventPost(K_CG_HID_EVENT_TAP, drag);
                CFRelease(drag as CFTypeRef);
            }
        }
        if !instant {
            std::thread::sleep(Duration::from_millis(if pt.is_breakaway || pt.is_final { 22 } else { 10 }));
        }
    }

    let release_pt = if abort_err.is_some() { last_pt } else { end_pt };
    unsafe {
        let up = CGEventCreateMouseEvent(source.ptr(), K_CG_EVENT_LEFT_MOUSE_UP, release_pt, K_CG_MOUSE_BUTTON_LEFT);
        if !up.is_null() {
            CGEventSetIntegerValueField(up, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
            CGEventSetIntegerValueField(up, K_CG_MOUSE_EVENT_NUMBER, ev_num);
            CGEventSetIntegerValueField(up, K_CG_MOUSE_EVENT_BUTTON_NUMBER, K_CG_MOUSE_BUTTON_LEFT as i64);
            CGEventSetIntegerValueField(up, K_CG_MOUSE_EVENT_CLICK_STATE, 1);
            CGEventSetFlags(up, cg_flags);
            CGEventPost(K_CG_HID_EVENT_TAP, up);
            CFRelease(up as CFTypeRef);
        }
    }
    post_modifier_keys_transition(source.ptr(), &mod_vks, cg_flags, false);
    if let Some(err) = abort_err {
        return Err(err);
    }
    Ok(json!({
        "ok": true,
        "action": "drag",
        "from": [from_x, from_y],
        "to": [to_x, to_y],
        "waypoints": wp_count,
        "modifiers": cdp_modifiers,
        "elapsedMs": started.elapsed().as_millis() as u64,
        "backend": "macos_cgevent_drag_native"
    }))
}

fn post_native_keycode(vk: u16, flags: u64, mod_vks: &[u16]) -> Result<(), String> {
    let source = PrivateEventSource::new();
    post_modifier_keys_transition(source.ptr(), mod_vks, flags, true);
    let res = unsafe {
        let down = CGEventCreateKeyboardEvent(source.ptr(), vk, 1);
        let up = CGEventCreateKeyboardEvent(source.ptr(), vk, 0);
        if down.is_null() || up.is_null() {
            if !down.is_null() { CFRelease(down as CFTypeRef); }
            if !up.is_null() { CFRelease(up as CFTypeRef); }
            Err("CGEventCreateKeyboardEvent failed".to_string())
        } else {
            CGEventSetIntegerValueField(down, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
            CGEventSetIntegerValueField(up, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
            CGEventSetFlags(down, flags);
            CGEventSetFlags(up, flags);
            CGEventPost(K_CG_HID_EVENT_TAP, down);
            std::thread::sleep(Duration::from_millis(if instant_input_enabled() { 1 } else { 8 }));
            CGEventPost(K_CG_HID_EVENT_TAP, up);
            CFRelease(down as CFTypeRef);
            CFRelease(up as CFTypeRef);
            Ok(())
        }
    };
    post_modifier_keys_transition(source.ptr(), mod_vks, flags, false);
    res
}

/// Posts a single-line Unicode string directly into the focused app via `CGEventKeyboardSetUnicodeString`
/// in 16-code-unit bursts (~3–18ms total, zero clipboard mutation, tagged `0x48454156`).
pub fn dispatch_macos_unicode_text_native(text: &str) -> Result<Value, String> {
    if !cfg!(test) {
        ensure_macos_post_event_authorized()?;
    }
    let started = Instant::now();
    let source = PrivateEventSource::new();
    let utf16: Vec<u16> = text.encode_utf16().collect();
    for chunk in utf16.chunks(16) {
        unsafe {
            let down = CGEventCreateKeyboardEvent(source.ptr(), 0, 1);
            let up = CGEventCreateKeyboardEvent(source.ptr(), 0, 0);
            if down.is_null() || up.is_null() {
                if !down.is_null() { CFRelease(down as CFTypeRef); }
                if !up.is_null() { CFRelease(up as CFTypeRef); }
                return Err("CGEventCreateKeyboardEvent failed for Unicode text".to_string());
            }
            CGEventSetFlags(down, 0);
            CGEventSetFlags(up, 0);
            CGEventSetIntegerValueField(down, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
            CGEventSetIntegerValueField(up, K_CG_EVENT_SOURCE_USER_DATA, AGENT_SYNTHETIC_EVENT_TAG);
            CGEventKeyboardSetUnicodeString(down, chunk.len(), chunk.as_ptr());
            CGEventKeyboardSetUnicodeString(up, chunk.len(), chunk.as_ptr());
            CGEventPost(K_CG_HID_EVENT_TAP, down);
            CGEventPost(K_CG_HID_EVENT_TAP, up);
            CFRelease(down as CFTypeRef);
            CFRelease(up as CFTypeRef);
        }
        if utf16.len() > 16 {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    Ok(json!({
        "ok": true,
        "action": "type",
        "typedChars": text.chars().count(),
        "elapsedMs": started.elapsed().as_millis() as u64,
        "backend": "macos_cgevent_unicode_native"
    }))
}

/// Dispatches a keyboard shortcut (e.g. `Alt+Left`, `Cmd+a`, `Cmd+Shift+g`, `F5`, `Return`)
/// natively via `CGEventCreateKeyboardEvent` + explicit modifier key-down/up wrapping + `0x48454156` tag.
/// Refuses unknown modifiers or unmapped keys fail-closed instead of silently dropping `Alt`.
pub fn dispatch_macos_key_combo_native(spec: &str) -> Result<Value, String> {
    if !cfg!(test) {
        ensure_macos_post_event_authorized()?;
    }
    let started = Instant::now();
    let compiled = compile_key_chord_strict(spec)?;
    let vk = compiled
        .macos_vk
        .ok_or_else(|| format!("KEY_UNSUPPORTED: Unmapped key '{}' for native CGEvent", compiled.key))?;
    post_native_keycode(vk, compiled.macos_cg_flags, &compiled.modifier_virtual_keys)?;
    Ok(json!({
        "ok": true,
        "action": "press",
        "key": compiled.raw_spec,
        "keyCode": vk,
        "modifiers": compiled.cdp_modifiers,
        "elapsedMs": started.elapsed().as_millis() as u64,
        "backend": "macos_cgevent_key_native"
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_pointer_path_uses_minimum_jerk_arc_and_exact_landing() {
        let micro = plan_smooth_pointer_path(100.0, 100.0, 103.0, 102.0);
        assert_eq!(micro, vec![(103.0, 102.0)]);

        let path = plan_smooth_pointer_path(100.0, 200.0, 900.0, 600.0);
        assert!(path.len() >= 10 && path.len() <= 22);
        assert_eq!(*path.last().unwrap(), (900.0, 600.0));
        // Minimum-jerk bell velocity: middle step must exceed both start and end step sizes
        let step0 = (path[0].0 - 100.0).hypot(path[0].1 - 200.0);
        let mid = path.len() / 2;
        let step_mid = (path[mid].0 - path[mid - 1].0).hypot(path[mid].1 - path[mid - 1].1);
        let last = path.len() - 1;
        let step_end = (path[last].0 - path[last - 1].0).hypot(path[last].1 - path[last - 1].1);
        assert!(step_mid > step0 * 2.0, "expected gentle ease-in: mid={step_mid} start={step0}");
        assert!(step_mid > step_end * 2.0, "expected gentle ease-out: mid={step_mid} end={step_end}");
    }

    #[test]
    fn smooth_scroll_pulses_conserve_exact_pixels_and_trackpad_phases() {
        assert!(plan_smooth_scroll_pulses(0, 0).is_empty());
        for (tx, ty) in [(0, -500), (0, 640), (120, -900), (-45, 35)] {
            let pulses = plan_smooth_scroll_pulses(tx, ty);
            assert!(pulses.len() >= 12 && pulses.len() <= 24);
            assert_eq!(pulses.first().unwrap().phase, K_CG_SCROLL_PHASE_BEGAN);
            assert_eq!(pulses.last().unwrap().phase, K_CG_SCROLL_PHASE_ENDED);
            for p in &pulses[1..pulses.len() - 1] {
                assert_eq!(p.phase, K_CG_SCROLL_PHASE_CHANGED);
            }
            let sum_x: i32 = pulses.iter().map(|p| p.dx).sum();
            let sum_y: i32 = pulses.iter().map(|p| p.dy).sum();
            assert_eq!(sum_x, tx, "exact horizontal pixel conservation");
            assert_eq!(sum_y, ty, "exact vertical pixel conservation");
            if ty.abs() >= 300 {
                let mid = pulses[pulses.len() / 2].dy.abs();
                assert!(mid > pulses.first().unwrap().dy.abs());
                assert!(mid > pulses.last().unwrap().dy.abs());
            }
        }
    }
}
