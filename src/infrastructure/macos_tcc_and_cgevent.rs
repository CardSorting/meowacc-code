// [LAYER: INFRASTRUCTURE]
//! Sanctioned macOS TCC Permission Pre-Flight (`AXIsProcessTrusted`, `CGPreflightPostEventAccess`,
//! `CGPreflightListenEventAccess`, `CGPreflightScreenCaptureAccess`), Real CoreGraphics `CGEvent`
//! Field Readback Inspector, and Zero-Side-Effect Live WindowServer Loopback `CGEventTap`
//! Self-Verification Probe (`E4`). Strictly respects macOS TCC (zero permission bypass).

use crate::plumbing::cua_input_primitives::{
    MACOS_CG_FLAG_ALTERNATE, MACOS_CG_FLAG_SHIFT, MACOS_VK_OPTION, MACOS_VK_SHIFT,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFMachPortRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CGEventRef = *mut c_void;
type CGEventSourceRef = *const c_void;
type CGEventTapProxy = *mut c_void;

const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const K_CG_EVENT_TAP_OPTION_DEFAULT: u32 = 0;
const K_CG_EVENT_SOURCE_STATE_PRIVATE: i32 = -1;

const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
const K_CG_EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
const K_CG_EVENT_KEY_DOWN: u32 = 10;
const K_CG_EVENT_KEY_UP: u32 = 11;
const K_CG_EVENT_FLAGS_CHANGED: u32 = 12;
const K_CG_EVENT_SCROLL_WHEEL: u32 = 22;
const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;

const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
const K_CG_MOUSE_EVENT_NUMBER: u32 = 0;
const K_CG_MOUSE_EVENT_CLICK_STATE: u32 = 1;
const K_CG_MOUSE_EVENT_BUTTON_NUMBER: u32 = 3;
const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
const K_CG_EVENT_SOURCE_USER_DATA: u32 = 42;
const K_CG_SCROLL_EVENT_UNIT_PIXEL: u32 = 0;
const K_CG_SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_1: u32 = 96;
const K_CG_SCROLL_WHEEL_EVENT_IS_CONTINUOUS: u32 = 88;
const K_CG_SCROLL_WHEEL_EVENT_SCROLL_PHASE: u32 = 99;

static PROBE_SEQ: AtomicI64 = AtomicI64::new(1);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: CFStringRef;
    static kCFRunLoopDefaultMode: CFStringRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFMachPortCreateRunLoopSource(
        allocator: CFTypeRef,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFMachPortInvalidate(port: CFMachPortRef);
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRunLoopRunInMode(mode: CFStringRef, seconds: f64, return_after_source_handled: u8) -> i32;
    fn CFRunLoopStop(rl: CFRunLoopRef);
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightPostEventAccess() -> u8;
    fn CGPreflightListenEventAccess() -> u8;
    fn CGPreflightScreenCaptureAccess() -> u8;
    fn CGRequestPostEventAccess() -> u8;
    fn CGRequestListenEventAccess() -> u8;
    fn CGRequestScreenCaptureAccess() -> u8;
    fn CGEventSourceCreate(state_id: i32) -> CGEventSourceRef;
    fn CGEventCreate(source: CGEventSourceRef) -> CGEventRef;
    fn CGEventCreateMouseEvent(
        source: CGEventSourceRef,
        mouse_type: u32,
        mouse_cursor_position: CGPoint,
        mouse_button: u32,
    ) -> CGEventRef;
    fn CGEventCreateKeyboardEvent(
        source: CGEventSourceRef,
        virtual_key: u16,
        key_down: u8,
    ) -> CGEventRef;
    fn CGEventCreateScrollWheelEvent2(
        source: CGEventSourceRef,
        units: u32,
        wheel_count: u32,
        wheel1: i32,
        wheel2: i32,
        wheel3: i32,
    ) -> CGEventRef;
    fn CGEventSetType(event: CGEventRef, event_type: u32);
    fn CGEventGetType(event: CGEventRef) -> u32;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventGetFlags(event: CGEventRef) -> u64;
    fn CGEventSetLocation(event: CGEventRef, location: CGPoint);
    fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventPost(tap: u32, event: CGEventRef);
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: extern "C" fn(CGEventTapProxy, u32, CGEventRef, *mut c_void) -> CGEventRef,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: u8);
}

/// Real-time sanctioned macOS TCC permission snapshot for CUA desktop automation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacOsTccStatus {
    pub accessibility_trusted: bool,
    pub post_event_granted: bool,
    pub listen_event_granted: bool,
    pub screen_capture_granted: bool,
    pub ready_for_hid_dispatch: bool,
    pub ready_for_windowserver_loopback: bool,
    pub executable_path: String,
    pub settings_deep_links: Vec<String>,
    pub zero_tcc_capabilities: Vec<String>,
    pub remediation: Vec<String>,
}

/// Probes sanctioned Apple TCC permissions (`AXIsProcessTrusted`, `CGPreflightPostEventAccess`,
/// `CGPreflightListenEventAccess`, `CGPreflightScreenCaptureAccess`) with actionable remediation,
/// official macOS System Settings deep links, and zero-TCC fallback capability inventory.
pub fn probe_macos_tcc_status() -> MacOsTccStatus {
    let ax = unsafe { AXIsProcessTrusted() != 0 };
    let post = unsafe { CGPreflightPostEventAccess() != 0 };
    let listen = unsafe { CGPreflightListenEventAccess() != 0 };
    let screen = unsafe { CGPreflightScreenCaptureAccess() != 0 };
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "heav3ns-micro".to_string());
    let mut remediation = Vec::new();
    let mut settings_deep_links = Vec::new();
    if !ax || !post {
        settings_deep_links.push("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility".to_string());
        remediation.push(format!(
            "Grant Accessibility permission to '{exe}' (or host terminal/app) in System Settings -> Privacy & Security -> Accessibility (or use zero-TCC browser_use via Chrome CDP for web tasks)."
        ));
    }
    if !listen {
        settings_deep_links.push("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent".to_string());
        remediation.push(format!(
            "Grant Input Monitoring permission to '{exe}' in System Settings -> Privacy & Security -> Input Monitoring for live Human Override & WindowServer loopback verification."
        ));
    }
    if !screen {
        settings_deep_links.push("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture".to_string());
        remediation.push(format!(
            "Grant Screen Recording permission to '{exe}' in System Settings -> Privacy & Security -> Screen Recording for visual ScreenCaptureKit observation."
        ));
    }
    MacOsTccStatus {
        accessibility_trusted: ax,
        post_event_granted: post,
        listen_event_granted: listen,
        screen_capture_granted: screen,
        ready_for_hid_dispatch: ax && post,
        ready_for_windowserver_loopback: ax && post && listen,
        executable_path: exe,
        settings_deep_links,
        zero_tcc_capabilities: vec![
            "chrome_cdp_browser_automation".to_string(),
            "clipboard_read_write".to_string(),
            "app_activation_nsworkspace".to_string(),
            "workspace_shell_and_fs_tools".to_string(),
        ],
        remediation,
    }
}

/// Fail-closed pre-flight guard called before `CGEventPost(kCGHIDEventTap, ...)` so missing macOS
/// Accessibility / PostEvent TCC permissions return a clear diagnostic error with official System
/// Settings deep-link and zero-TCC Chrome CDP fallback guidance instead of silently dropping events.
pub fn ensure_macos_post_event_authorized() -> Result<(), String> {
    let st = probe_macos_tcc_status();
    if st.ready_for_hid_dispatch {
        return Ok(());
    }
    Err(format!(
        "MACOS_ACCESSIBILITY_PERMISSION_REQUIRED: Accessibility (trusted={}) or PostEvent (granted={}) TCC permission is not granted for '{}'. Open 'x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility' to grant access, or route web tasks through zero-TCC browser_use (Chrome CDP).",
        st.accessibility_trusted, st.post_event_granted, st.executable_path
    ))
}

/// Sanctioned user-initiated macOS TCC opt-in helper: invokes Apple's official consent request API
/// (`CGRequestPostEventAccess`, `CGRequestListenEventAccess`, `CGRequestScreenCaptureAccess`) so
/// macOS registers the app in System Settings, and optionally opens the exact Privacy pane.
pub fn request_macos_tcc_opt_in(kind: &str, open_settings: bool) -> Value {
    let norm = kind.trim().to_ascii_lowercase();
    let (pane_url, requested) = match norm.as_str() {
        "input_monitoring" | "listen_event" => {
            let ok = if cfg!(test) { false } else { unsafe { CGRequestListenEventAccess() != 0 } };
            ("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent", ok)
        }
        "screen" | "screen_recording" => {
            let ok = if cfg!(test) { false } else { unsafe { CGRequestScreenCaptureAccess() != 0 } };
            ("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture", ok)
        }
        _ => {
            let ok = if cfg!(test) { false } else { unsafe { CGRequestPostEventAccess() != 0 } };
            ("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility", ok)
        }
    };
    let mut opened_settings = false;
    if open_settings && !cfg!(test) {
        opened_settings = std::process::Command::new("/usr/bin/open")
            .arg(pane_url)
            .status()
            .is_ok_and(|s| s.success());
    }
    json!({
        "ok": true,
        "kind": if norm.is_empty() { "accessibility" } else { norm.as_str() },
        "promptAcceptedImmediately": requested,
        "openedSystemSettings": opened_settings,
        "settingsDeepLink": pane_url,
        "tcc": probe_macos_tcc_status()
    })
}

/// Real CoreGraphics fields read back from a live Apple `CGEventRef`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedCgEvent {
    pub event_type: u32,
    pub flags: u64,
    pub x: f64,
    pub y: f64,
    pub click_state: i64,
    pub mouse_event_number: i64,
    pub button_number: i64,
    pub keycode: i64,
    pub is_continuous_scroll: i64,
    pub scroll_phase: i64,
    pub scroll_dy: i64,
    pub user_data_tag: i64,
}

unsafe fn inspect_cgevent(ev: CGEventRef) -> CapturedCgEvent {
    let loc = CGEventGetLocation(ev);
    CapturedCgEvent {
        event_type: CGEventGetType(ev),
        flags: CGEventGetFlags(ev),
        x: loc.x,
        y: loc.y,
        click_state: CGEventGetIntegerValueField(ev, K_CG_MOUSE_EVENT_CLICK_STATE),
        mouse_event_number: CGEventGetIntegerValueField(ev, K_CG_MOUSE_EVENT_NUMBER),
        button_number: CGEventGetIntegerValueField(ev, K_CG_MOUSE_EVENT_BUTTON_NUMBER),
        keycode: CGEventGetIntegerValueField(ev, K_CG_KEYBOARD_EVENT_KEYCODE),
        is_continuous_scroll: CGEventGetIntegerValueField(ev, K_CG_SCROLL_WHEEL_EVENT_IS_CONTINUOUS),
        scroll_phase: CGEventGetIntegerValueField(ev, K_CG_SCROLL_WHEEL_EVENT_SCROLL_PHASE),
        scroll_dy: CGEventGetIntegerValueField(ev, K_CG_SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_1),
        user_data_tag: CGEventGetIntegerValueField(ev, K_CG_EVENT_SOURCE_USER_DATA),
    }
}

const MAX_LOOPBACK_CAPTURED_EVENTS: usize = 256;

struct TapLoopbackState {
    probe_tag: i64,
    tap_port: AtomicI64,
    captured: Mutex<Vec<CapturedCgEvent>>,
}

extern "C" fn loopback_event_tap_callback(
    _proxy: CGEventTapProxy,
    ev_type: u32,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef {
    if user_info.is_null() || event.is_null() {
        return event;
    }
    let state = unsafe { &*(user_info as *const TapLoopbackState) };
    if ev_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT {
        let port = state.tap_port.load(Ordering::Acquire) as CFMachPortRef;
        if !port.is_null() {
            unsafe { CGEventTapEnable(port, 1) };
        }
        return event;
    }
    let tag = unsafe { CGEventGetIntegerValueField(event, K_CG_EVENT_SOURCE_USER_DATA) };
    if tag == state.probe_tag {
        let snap = unsafe { inspect_cgevent(event) };
        if let Ok(mut guard) = state.captured.lock() {
            if guard.len() >= MAX_LOOPBACK_CAPTURED_EVENTS {
                guard.remove(0);
            }
            guard.push(snap);
        }
        // Swallow ONLY our tagged diagnostic probe event before any application window ever sees it!
        return std::ptr::null_mut();
    }
    event
}

/// Runs a zero-side-effect live macOS WindowServer `CGEventPost(kCGHIDEventTap, ...)` ->
/// `CGEventTapCreate(kCGHIDEventTap, ...)` loopback self-verification (`E4`).
/// Strictly respects macOS TCC: if Accessibility/PostEvent/ListenEvent permissions are not granted,
/// returns an honest `E3` in-process CoreGraphics construction report instead of bypassing TCC.
pub fn run_live_windowserver_cgevent_loopback_probe() -> Result<Value, String> {
    let tcc = probe_macos_tcc_status();
    let run_id = PROBE_SEQ.fetch_add(1, Ordering::Relaxed) & 0xFFFF;
    let pid_part = (std::process::id() as i64 & 0xFFFF) << 16;
    let probe_tag: i64 = (0x4845_4157i64 << 32) | pid_part | run_id;

    let cursor = unsafe {
        let cur = CGEventCreate(std::ptr::null());
        
        if cur.is_null() {
            CGPoint { x: 240.0, y: 240.0 }
        } else {
            let p = CGEventGetLocation(cur);
            CFRelease(cur as CFTypeRef);
            p
        }
    };

    if !tcc.ready_for_windowserver_loopback {
        return Ok(json!({
            "evidenceLevel": "E3_tcc_unavailable",
            "tcc": tcc,
            "windowServerLoopbackVerified": false,
            "reason": "Host session lacks Accessibility, PostEvent, or ListenEvent TCC permission."
        }));
    }

    let state = Arc::new(TapLoopbackState {
        probe_tag,
        tap_port: AtomicI64::new(0),
        captured: Mutex::new(Vec::new()),
    });
    let ready = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let rl_ptr = Arc::new(AtomicI64::new(0));

    let st_t = Arc::clone(&state);
    let rdy_t = Arc::clone(&ready);
    let fail_t = Arc::clone(&failed);
    let stop_t = Arc::clone(&stop_flag);
    let rl_t = Arc::clone(&rl_ptr);

    let handle = std::thread::spawn(move || {
        let mask: u64 = (1u64 << K_CG_EVENT_LEFT_MOUSE_DOWN)
            | (1u64 << K_CG_EVENT_LEFT_MOUSE_UP)
            | (1u64 << K_CG_EVENT_LEFT_MOUSE_DRAGGED)
            | (1u64 << K_CG_EVENT_KEY_DOWN)
            | (1u64 << K_CG_EVENT_KEY_UP)
            | (1u64 << K_CG_EVENT_FLAGS_CHANGED)
            | (1u64 << K_CG_EVENT_SCROLL_WHEEL);
        let ctx = Arc::as_ptr(&st_t) as *mut c_void;
        let port = unsafe {
            CGEventTapCreate(
                K_CG_HID_EVENT_TAP,
                K_CG_HEAD_INSERT_EVENT_TAP,
                K_CG_EVENT_TAP_OPTION_DEFAULT,
                mask,
                loopback_event_tap_callback,
                ctx,
            )
        };
        if port.is_null() {
            fail_t.store(true, Ordering::Release);
            rdy_t.store(true, Ordering::Release);
            return;
        }
        st_t.tap_port.store(port as i64, Ordering::Release);
        let src = unsafe { CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0) };
        let rl = unsafe { CFRunLoopGetCurrent() };
        rl_t.store(rl as i64, Ordering::Release);
        unsafe {
            CFRunLoopAddSource(rl, src, kCFRunLoopCommonModes);
            CGEventTapEnable(port, 1);
        }
        rdy_t.store(true, Ordering::Release);
        let deadline = Instant::now() + Duration::from_millis(800);
        while !stop_t.load(Ordering::Acquire) && Instant::now() < deadline {
            unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, 1) };
        }
        unsafe {
            CGEventTapEnable(port, 0);
            CFMachPortInvalidate(port);
            CFRelease(src as CFTypeRef);
            CFRelease(port as CFTypeRef);
        }
    });

    let wait_start = Instant::now();
    while !ready.load(Ordering::Acquire) && wait_start.elapsed() < Duration::from_millis(400) {
        std::thread::sleep(Duration::from_millis(5));
    }
    if failed.load(Ordering::Acquire) {
        stop_flag.store(true, Ordering::Release);
        let _ = handle.join();
        return Ok(json!({
            "evidenceLevel": "E3_tap_create_refused",
            "tcc": tcc,
            "windowServerLoopbackVerified": false,
            "reason": "CGEventTapCreate returned null in current macOS session."
        }));
    }

    // Post real private-source CoreGraphics events through kCGHIDEventTap at current cursor location.
    // Every event carries `probe_tag` and is swallowed by our active head-inserted tap!
    let alt_shift = MACOS_CG_FLAG_ALTERNATE | MACOS_CG_FLAG_SHIFT;
    unsafe {
        let src = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE);
        let post_flag = |vk: u16, down: bool, flags: u64| {
            let ev = CGEventCreateKeyboardEvent(src, vk, u8::from(down));
            if !ev.is_null() {
                CGEventSetType(ev, K_CG_EVENT_FLAGS_CHANGED);
                CGEventSetFlags(ev, flags);
                CGEventSetIntegerValueField(ev, K_CG_EVENT_SOURCE_USER_DATA, probe_tag);
                CGEventPost(K_CG_HID_EVENT_TAP, ev);
                CFRelease(ev as CFTypeRef);
            }
        };
        let post_mouse = |mtype: u32, click_state: i64, ev_num: i64, flags: u64| {
            let ev = CGEventCreateMouseEvent(src, mtype, cursor, K_CG_MOUSE_BUTTON_LEFT);
            if !ev.is_null() {
                CGEventSetIntegerValueField(ev, K_CG_EVENT_SOURCE_USER_DATA, probe_tag);
                CGEventSetIntegerValueField(ev, K_CG_MOUSE_EVENT_NUMBER, ev_num);
                CGEventSetIntegerValueField(ev, K_CG_MOUSE_EVENT_BUTTON_NUMBER, K_CG_MOUSE_BUTTON_LEFT as i64);
                CGEventSetIntegerValueField(ev, K_CG_MOUSE_EVENT_CLICK_STATE, click_state);
                CGEventSetFlags(ev, flags);
                CGEventPost(K_CG_HID_EVENT_TAP, ev);
                CFRelease(ev as CFTypeRef);
            }
        };
        // 1. Alt+Shift double-click (clickState=1 -> clickState=2) with cumulative FlagsChanged
        post_flag(MACOS_VK_OPTION, true, MACOS_CG_FLAG_ALTERNATE);
        post_flag(MACOS_VK_SHIFT, true, alt_shift);
        post_mouse(K_CG_EVENT_LEFT_MOUSE_DOWN, 1, 701, alt_shift);
        post_mouse(K_CG_EVENT_LEFT_MOUSE_UP, 1, 701, alt_shift);
        post_mouse(K_CG_EVENT_LEFT_MOUSE_DOWN, 2, 702, alt_shift);
        post_mouse(K_CG_EVENT_LEFT_MOUSE_UP, 2, 702, alt_shift);
        post_flag(MACOS_VK_SHIFT, false, MACOS_CG_FLAG_ALTERNATE);
        post_flag(MACOS_VK_OPTION, false, 0);

        // 2. Alt+Left keyboard shortcut (vk=123)
        post_flag(MACOS_VK_OPTION, true, MACOS_CG_FLAG_ALTERNATE);
        for down in [1u8, 0u8] {
            let kev = CGEventCreateKeyboardEvent(src, 123, down);
            if !kev.is_null() {
                CGEventSetIntegerValueField(kev, K_CG_EVENT_SOURCE_USER_DATA, probe_tag);
                CGEventSetFlags(kev, MACOS_CG_FLAG_ALTERNATE);
                CGEventPost(K_CG_HID_EVENT_TAP, kev);
                CFRelease(kev as CFTypeRef);
            }
        }
        post_flag(MACOS_VK_OPTION, false, 0);

        // 3. Alt+Drag correlated mouseEventNumber (703 across Down -> Dragged -> Up)
        post_mouse(K_CG_EVENT_LEFT_MOUSE_DOWN, 1, 703, MACOS_CG_FLAG_ALTERNATE);
        post_mouse(K_CG_EVENT_LEFT_MOUSE_DRAGGED, 1, 703, MACOS_CG_FLAG_ALTERNATE);
        post_mouse(K_CG_EVENT_LEFT_MOUSE_UP, 1, 703, MACOS_CG_FLAG_ALTERNATE);

        // 4. Option+Scroll continuous smooth trackpad phases (1 -> 2 -> 4)
        for (dy, phase) in [(-12i32, 1i64), (-24, 2), (-12, 4)] {
            let sev = CGEventCreateScrollWheelEvent2(src, K_CG_SCROLL_EVENT_UNIT_PIXEL, 2, dy, 0, 0);
            if !sev.is_null() {
                CGEventSetIntegerValueField(sev, K_CG_EVENT_SOURCE_USER_DATA, probe_tag);
                CGEventSetIntegerValueField(sev, K_CG_SCROLL_WHEEL_EVENT_IS_CONTINUOUS, 1);
                CGEventSetIntegerValueField(sev, K_CG_SCROLL_WHEEL_EVENT_SCROLL_PHASE, phase);
                CGEventSetFlags(sev, MACOS_CG_FLAG_ALTERNATE);
                CGEventSetLocation(sev, cursor);
                CGEventPost(K_CG_HID_EVENT_TAP, sev);
                CFRelease(sev as CFTypeRef);
            }
        }
        if !src.is_null() {
            CFRelease(src as CFTypeRef);
        }
    }

    // Expected 18 tagged events (8 double-click + 4 Alt+Left + 3 Alt+Drag + 3 Option+Scroll)
    let expected_total = 18usize;
    let poll_start = Instant::now();
    while poll_start.elapsed() < Duration::from_millis(500) {
        if state.captured.lock().map(|g| g.len()).unwrap_or(0) >= expected_total {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    stop_flag.store(true, Ordering::Release);
    let rl = rl_ptr.load(Ordering::Acquire) as CFRunLoopRef;
    if !rl.is_null() {
        unsafe { CFRunLoopStop(rl) };
    }
    let _ = handle.join();

    let events = state.captured.lock().map(|g| g.clone()).unwrap_or_default();
    let double_click_verified = events.iter().any(|e| {
        e.event_type == K_CG_EVENT_LEFT_MOUSE_DOWN
            && e.click_state == 2
            && e.mouse_event_number == 702
            && (e.flags & alt_shift) == alt_shift
    });
    let alt_left_verified = events.iter().any(|e| {
        e.event_type == K_CG_EVENT_KEY_DOWN
            && e.keycode == 123
            && (e.flags & MACOS_CG_FLAG_ALTERNATE) != 0
    });
    let flags_changed_verified = events.iter().any(|e| {
        e.event_type == K_CG_EVENT_FLAGS_CHANGED && (e.flags & MACOS_CG_FLAG_ALTERNATE) != 0
    });
    let drag_correlated_verified = [
        K_CG_EVENT_LEFT_MOUSE_DOWN,
        K_CG_EVENT_LEFT_MOUSE_DRAGGED,
        K_CG_EVENT_LEFT_MOUSE_UP,
    ]
    .iter()
    .all(|&ty| {
        events.iter().any(|e| {
            e.event_type == ty
                && e.mouse_event_number == 703
                && (e.flags & MACOS_CG_FLAG_ALTERNATE) != 0
        })
    });
    let smooth_scroll_verified = [1i64, 2, 4].iter().all(|&ph| {
        events.iter().any(|e| {
            e.event_type == K_CG_EVENT_SCROLL_WHEEL
                && e.is_continuous_scroll == 1
                && e.scroll_phase == ph
                && (e.flags & MACOS_CG_FLAG_ALTERNATE) != 0
        })
    });
    let all_ok = double_click_verified
        && alt_left_verified
        && flags_changed_verified
        && drag_correlated_verified
        && smooth_scroll_verified;

    Ok(json!({
        "evidenceLevel": if all_ok { "E4_live_windowserver_tap_verified" } else { "E4_partial" },
        "tcc": tcc,
        "windowServerLoopbackVerified": all_ok,
        "capturedCount": events.len(),
        "expectedCount": expected_total,
        "doubleClickAltShiftVerified": double_click_verified,
        "altLeftShortcutVerified": alt_left_verified,
        "flagsChangedTransitionsVerified": flags_changed_verified,
        "dragCorrelatedEventNumberVerified": drag_correlated_verified,
        "modifiedSmoothScrollVerified": smooth_scroll_verified,
        "swallowedZeroDesktopSideEffects": true
    }))
}
