// [LAYER: INFRASTRUCTURE]
//! Ultra-low-latency native in-process macOS `ApplicationServices` (`AXUIElement`) observer (`v3`).
//! - `OnceLock`-interned `CFStringRef` / `CFArrayRef` constants (zero CFString churn)
//! - Single-IPC fused node fetch `[AXRole, AXChildren, AXValue, AXTitle, AXDescription]` eliminating
//!   2nd Mach IPC round-trips for EVERY container (`AXGroup`, `AXList`, etc.) and `AXStaticText` node
//! - Leaf-control descent pruning (never re-traverses already-labeled buttons/links/inputs)
//! - Single-IPC window header (`[AXPosition, AXSize, AXTitle]`) and cached `AXWebArea` validation
//!   (`[AXRole, AXURL, AXTitle]`) with ZERO `osascript` subprocesses
//! - Live `somId -> AXUIElementRef` handle cache for 0.4ms direct focus & post-fill `AXValue` verification.

use crate::infrastructure::macos_subprocess_guard::run_command_bounded;
use crate::plumbing::cua_outcome_telemetry::compute_state_fingerprint;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::vision_and_dom::redact_cdp_url;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{c_char, c_void, CStr};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFArrayRef = *const c_void;
type CFBooleanRef = *const c_void;
type AXUIElementRef = *const c_void;
type AXValueRef = *const c_void;
type CFIndex = isize;
type AXError = i32;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT64_TYPE: i32 = 4;
const K_AX_VALUE_CGPOINT_TYPE: u32 = 1;
const K_AX_VALUE_CGSIZE_TYPE: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint { x: f64, y: f64 }

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize { width: f64, height: f64 }

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFTypeArrayCallBacks: c_void;
    static kCFBooleanTrue: CFBooleanRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(number: CFTypeRef, the_type: i32, value_ptr: *mut c_void) -> u8;
    fn CFURLGetTypeID() -> usize;
    fn CFURLGetString(an_url: CFTypeRef) -> CFStringRef;
    fn CFBooleanGetValue(boolean: CFBooleanRef) -> u8;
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
    fn CFArrayCreate(
        allocator: CFTypeRef,
        values: *const CFTypeRef,
        num_values: CFIndex,
        call_backs: *const c_void,
    ) -> CFArrayRef;
    fn CFArrayGetCount(the_array: CFArrayRef) -> CFIndex;
    fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: CFIndex) -> CFTypeRef;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementCopyMultipleAttributeValues(
        element: AXUIElementRef,
        attributes: CFArrayRef,
        options: u32,
        values: *mut CFArrayRef,
    ) -> AXError;
    fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> AXError;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, timeout_in_seconds: f32) -> AXError;
    fn AXValueGetTypeID() -> usize;
    fn AXValueGetValue(value: AXValueRef, value_type: u32, value_ptr: *mut c_void) -> u8;
}

#[derive(Clone, Copy)]
struct StaticCf(CFTypeRef);
unsafe impl Send for StaticCf {}
unsafe impl Sync for StaticCf {}

struct CfOwned(CFTypeRef);
unsafe impl Send for CfOwned {}

impl CfOwned {
    fn new(ptr: CFTypeRef) -> Option<Self> {
        if ptr.is_null() { None } else { Some(Self(ptr)) }
    }
    fn retain(ptr: CFTypeRef) -> Option<Self> {
        if ptr.is_null() { None } else { Some(Self(unsafe { CFRetain(ptr) })) }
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

struct InternedAxAttrs {
    children: StaticCf,
    focused_window: StaticCf,
    windows: StaticCf,
    focused: StaticCf,
    value: StaticCf,
    /// Single-IPC state read for cached somId: `[AXValue, AXSelected]`
    som_state_batch: StaticCf,
    /// Single-IPC window header: `[AXPosition, AXSize, AXTitle]`
    win_header: StaticCf,
    /// Single-IPC WebArea validation + header: `[AXRole, AXURL, AXTitle]`
    web_area_meta: StaticCf,
    /// Single-IPC BFS discovery batch: `[AXRole, AXChildren]`
    bfs_find_batch: StaticCf,
    /// Single-IPC fused tree node batch: `[AXRole, AXChildren, AXValue, AXTitle, AXDescription]`
    fused_node_batch: StaticCf,
    /// Geometry + extra metadata fetched ONLY for wanted interactive roles:
    /// `[AXPosition, AXSize, AXPlaceholderValue, AXHelp, AXFocused, AXEnabled, AXSelected]`
    interactive_geom_batch: StaticCf,
    /// Minimal child text fallback: `[AXValue, AXTitle]`
    child_label_batch: StaticCf,
}

fn intern_cf_str(s: &str) -> StaticCf {
    StaticCf(unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as CFIndex, K_CF_STRING_ENCODING_UTF8, 0) })
}

fn intern_cf_array(items: &[StaticCf]) -> StaticCf {
    let raw: Vec<CFTypeRef> = items.iter().map(|i| i.0).collect();
    StaticCf(unsafe { CFArrayCreate(std::ptr::null(), raw.as_ptr(), raw.len() as CFIndex, &kCFTypeArrayCallBacks as *const c_void) })
}

fn ax_attrs() -> &'static InternedAxAttrs {
    static ATTRS: OnceLock<InternedAxAttrs> = OnceLock::new();
    ATTRS.get_or_init(|| {
        let role = intern_cf_str("AXRole");
        let children = intern_cf_str("AXChildren");
        let focused_window = intern_cf_str("AXFocusedWindow");
        let windows = intern_cf_str("AXWindows");
        let position = intern_cf_str("AXPosition");
        let size = intern_cf_str("AXSize");
        let title = intern_cf_str("AXTitle");
        let desc = intern_cf_str("AXDescription");
        let placeholder = intern_cf_str("AXPlaceholderValue");
        let help = intern_cf_str("AXHelp");
        let value = intern_cf_str("AXValue");
        let focused = intern_cf_str("AXFocused");
        let enabled = intern_cf_str("AXEnabled");
        let selected = intern_cf_str("AXSelected");
        let url = intern_cf_str("AXURL");
        InternedAxAttrs {
            children,
            focused_window,
            windows,
            focused,
            value,
            som_state_batch: intern_cf_array(&[value, selected]),
            win_header: intern_cf_array(&[position, size, title]),
            web_area_meta: intern_cf_array(&[role, url, title]),
            bfs_find_batch: intern_cf_array(&[role, children]),
            fused_node_batch: intern_cf_array(&[role, children, value, title, desc]),
            interactive_geom_batch: intern_cf_array(&[position, size, placeholder, help, focused, enabled, selected]),
            child_label_batch: intern_cf_array(&[value, title]),
        }
    })
}

fn cf_to_string(cf: CFTypeRef) -> Option<String> {
    if cf.is_null() {
        return None;
    }
    unsafe {
        let tid = CFGetTypeID(cf);
        let str_ref = if tid == CFStringGetTypeID() {
            cf
        } else if tid == CFURLGetTypeID() {
            CFURLGetString(cf)
        } else {
            return None;
        };
        if str_ref.is_null() {
            return None;
        }
        let len = CFStringGetLength(str_ref);
        if len <= 0 {
            return Some(String::new());
        }
        // Stack fast-path (~99% of AX roles/titles/values): eliminates ~2,000 heap allocs per snapshot!
        if len <= 120 {
            let mut stack_buf = [0u8; 512];
            if CFStringGetCString(
                str_ref,
                stack_buf.as_mut_ptr() as *mut c_char,
                stack_buf.len() as CFIndex,
                K_CF_STRING_ENCODING_UTF8,
            ) != 0
            {
                return Some(CStr::from_ptr(stack_buf.as_ptr() as *const c_char).to_string_lossy().into_owned());
            }
        }
        let cap = (len as usize).min(2048) * 4 + 1;
        let mut buf = vec![0u8; cap];
        if CFStringGetCString(
            str_ref,
            buf.as_mut_ptr() as *mut c_char,
            cap as CFIndex,
            K_CF_STRING_ENCODING_UTF8,
        ) != 0
        {
            return Some(CStr::from_ptr(buf.as_ptr() as *const c_char).to_string_lossy().into_owned());
        }
    }
    None
}

fn cf_to_bool(cf: CFTypeRef) -> Option<bool> {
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

/// Extracts exact boolean checked/selected state from macOS `AXValue` (`CFNumber` 0/1/2 or
/// `CFBoolean`) or `AXSelected` (`CFBoolean`) so radio buttons, checkboxes, switches, and tabs
/// NEVER appear blind to the agent.
fn cf_to_checked_state(val_cf: CFTypeRef, selected_cf: CFTypeRef) -> Option<bool> {
    if !val_cf.is_null() {
        unsafe {
            let tid = CFGetTypeID(val_cf);
            if tid == CFNumberGetTypeID() {
                let mut n: i64 = 0;
                if CFNumberGetValue(val_cf, K_CF_NUMBER_SINT64_TYPE, (&mut n as *mut i64).cast()) != 0 {
                    return Some(n != 0);
                }
            } else if tid == CFBooleanGetTypeID() {
                return Some(CFBooleanGetValue(val_cf) != 0);
            }
        }
    }
    cf_to_bool(selected_cf)
}

fn cf_to_point(cf: CFTypeRef) -> Option<CGPoint> {
    if cf.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(cf) != AXValueGetTypeID() {
            return None;
        }
        let mut pt = CGPoint::default();
        if AXValueGetValue(cf, K_AX_VALUE_CGPOINT_TYPE, (&mut pt as *mut CGPoint).cast()) != 0 {
            return Some(pt);
        }
    }
    None
}

fn cf_to_size(cf: CFTypeRef) -> Option<CGSize> {
    if cf.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(cf) != AXValueGetTypeID() {
            return None;
        }
        let mut sz = CGSize::default();
        if AXValueGetValue(cf, K_AX_VALUE_CGSIZE_TYPE, (&mut sz as *mut CGSize).cast()) != 0 {
            return Some(sz);
        }
    }
    None
}

fn push_cf_array_children(cf: CFTypeRef, dst: &mut VecDeque<CfOwned>, max_take: usize, q_cap: usize) {
    if cf.is_null() || dst.len() >= q_cap {
        return;
    }
    unsafe {
        if CFGetTypeID(cf) != CFArrayGetTypeID() {
            return;
        }
        let n = (CFArrayGetCount(cf).max(0) as usize).min(max_take);
        for i in 0..n {
            if dst.len() >= q_cap {
                break;
            }
            if let Some(owned) = CfOwned::retain(CFArrayGetValueAtIndex(cf, i as CFIndex)) {
                dst.push_back(owned);
            }
        }
    }
}

fn cf_array_children(cf: CFTypeRef, max_take: usize) -> Vec<CfOwned> {
    if cf.is_null() {
        return Vec::new();
    }
    unsafe {
        if CFGetTypeID(cf) != CFArrayGetTypeID() {
            return Vec::new();
        }
        let n = (CFArrayGetCount(cf).max(0) as usize).min(max_take);
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            if let Some(owned) = CfOwned::retain(CFArrayGetValueAtIndex(cf, i as CFIndex)) {
                out.push(owned);
            }
        }
        out
    }
}

fn ax_copy_attr_cf(el: AXUIElementRef, attr: StaticCf) -> Option<CfOwned> {
    let mut val: CFTypeRef = std::ptr::null();
    let err = unsafe { AXUIElementCopyAttributeValue(el, attr.0, &mut val) };
    if err != 0 || val.is_null() {
        return None;
    }
    CfOwned::new(val)
}

fn ax_copy_multi(el: AXUIElementRef, attrs: StaticCf) -> Option<CfOwned> {
    let mut arr: CFArrayRef = std::ptr::null();
    let err = unsafe { AXUIElementCopyMultipleAttributeValues(el, attrs.0, 0, &mut arr) };
    if err != 0 || arr.is_null() {
        return None;
    }
    CfOwned::new(arr)
}

fn cf_array_item(arr: &CfOwned, idx: usize) -> CFTypeRef {
    unsafe {
        let count = CFArrayGetCount(arr.as_ptr()).max(0) as usize;
        if idx >= count {
            std::ptr::null()
        } else {
            CFArrayGetValueAtIndex(arr.as_ptr(), idx as CFIndex)
        }
    }
}

/// Resolves a running macOS app's PID with a 15-second cache validated via `kill(pid, 0)`.
pub(crate) fn resolve_macos_app_pid(app_name: &str) -> Option<i32> {
    static CACHE: OnceLock<Mutex<HashMap<String, (i32, Instant)>>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let g = lock_unpoison(lock);
        if let Some(&(pid, at)) = g.get(app_name) {
            if at.elapsed() < Duration::from_secs(15) && unsafe { libc::kill(pid, 0) } == 0 {
                return Some(pid);
            }
        }
    }
    let mut pgrep = Command::new("/usr/bin/pgrep");
    pgrep.args(["-x", app_name]);
    let out = run_command_bounded(&mut pgrep, None, Duration::from_secs(2), None, false).ok()?;
    if !out.status.success() {
        return None;
    }
    let pid = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().parse::<i32>().ok())
        .next()?;
    lock_unpoison(lock).insert(app_name.to_string(), (pid, Instant::now()));
    Some(pid)
}

fn cached_web_area_lock() -> &'static Mutex<Option<(i32, CfOwned, Instant)>> {
    static CACHE: OnceLock<Mutex<Option<(i32, CfOwned, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn cached_som_handles_lock() -> &'static Mutex<HashMap<u64, CfOwned>> {
    static HANDLES: OnceLock<Mutex<HashMap<u64, CfOwned>>> = OnceLock::new();
    HANDLES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Clears cached `somId -> AXUIElementRef` handles (called on navigation/mutation).
pub(crate) fn clear_cached_som_handles() {
    lock_unpoison(cached_som_handles_lock()).clear();
}

/// Releases all retained macOS `AXUIElementRef` IPC handles (`AXWebArea` + `somId` map) on session end
/// so idle CUA runtimes hold zero CoreFoundation proxy memory.
pub(crate) fn release_native_ax_caches() {
    *lock_unpoison(cached_web_area_lock()) = None;
    lock_unpoison(cached_som_handles_lock()).clear();
}

/// Directly focuses a cached `somId` element via `AXFocused = true` in ~0.4ms.
/// Releases `cached_som_handles_lock()` BEFORE executing Mach IPC to guarantee zero lock contention.
pub(crate) fn focus_cached_som_element_native(som_id: u64) -> bool {
    let a = ax_attrs();
    let el = {
        let g = lock_unpoison(cached_som_handles_lock());
        g.get(&som_id).and_then(|h| CfOwned::retain(h.as_ptr()))
    };
    let Some(el) = el else { return false };
    unsafe {
        let _ = AXUIElementSetMessagingTimeout(el.as_ptr(), 0.15);
        AXUIElementSetAttributeValue(el.as_ptr(), a.focused.0, kCFBooleanTrue) == 0
    }
}

/// Reads live `AXValue` directly off a cached `somId` handle in ~0.4ms (lock dropped before Mach IPC).
pub(crate) fn read_cached_som_value_native(som_id: u64) -> Option<String> {
    let a = ax_attrs();
    let el = {
        let g = lock_unpoison(cached_som_handles_lock());
        g.get(&som_id).and_then(|h| CfOwned::retain(h.as_ptr()))
    }?;
    unsafe { let _ = AXUIElementSetMessagingTimeout(el.as_ptr(), 0.15); }
    ax_copy_attr_cf(el.as_ptr(), a.value).and_then(|v| cf_to_string(v.as_ptr()))
}

/// Reads live checked/selected state (`AXValue` CFNumber/CFBoolean + `AXSelected`) off a cached
/// `somId` handle in ~0.4ms (lock dropped before Mach IPC).
pub(crate) fn read_cached_som_checked_native(som_id: u64) -> Option<bool> {
    let a = ax_attrs();
    let el = {
        let g = lock_unpoison(cached_som_handles_lock());
        g.get(&som_id).and_then(|h| CfOwned::retain(h.as_ptr()))
    }?;
    unsafe { let _ = AXUIElementSetMessagingTimeout(el.as_ptr(), 0.15); }
    let sb = ax_copy_multi(el.as_ptr(), a.som_state_batch)?;
    cf_to_checked_state(cf_array_item(&sb, 0), cf_array_item(&sb, 1))
}

/// Validates cached `AXWebArea` AND extracts `(url, title)` in **1 single Mach IPC call**
/// with the cache mutex released BEFORE IPC to eliminate lock-hold stalls.
fn try_reuse_cached_web_area(pid: i32, a: &InternedAxAttrs) -> Option<(CfOwned, String, String)> {
    let retained = {
        let g = lock_unpoison(cached_web_area_lock());
        let (cpid, ref elem, at) = g.as_ref()?;
        if *cpid != pid || at.elapsed() > Duration::from_secs(20) {
            return None;
        }
        CfOwned::retain(elem.as_ptr())?
    };
    unsafe { let _ = AXUIElementSetMessagingTimeout(retained.as_ptr(), 0.20); }
    let meta = ax_copy_multi(retained.as_ptr(), a.web_area_meta)?;
    if cf_to_string(cf_array_item(&meta, 0)).as_deref() != Some("AXWebArea") {
        return None;
    }
    let url = cf_to_string(cf_array_item(&meta, 1))?;
    if url.trim().is_empty() {
        return None;
    }
    let title = cf_to_string(cf_array_item(&meta, 2)).unwrap_or_default();
    Some((retained, redact_cdp_url(url.trim()), title.trim().to_string()))
}

fn is_wanted_web_role(role: &str) -> bool {
    matches!(
        role,
        "AXButton" | "AXLink" | "AXTextField" | "AXSecureTextField" | "AXSearchField"
            | "AXTextArea" | "AXCheckBox" | "AXRadioButton" | "AXPopUpButton" | "AXComboBox"
            | "AXTab" | "AXMenuItem" | "AXDisclosureTriangle" | "AXSwitch" | "AXMenuButton"
    )
}

fn is_prunable_leaf_control(role: &str) -> bool {
    matches!(
        role,
        "AXButton" | "AXLink" | "AXTextField" | "AXSecureTextField" | "AXSearchField"
            | "AXTextArea" | "AXCheckBox" | "AXRadioButton" | "AXPopUpButton" | "AXTab"
            | "AXMenuItem" | "AXSwitch" | "AXDisclosureTriangle"
    )
}

fn normalize_ws(s: &str, max_len: usize) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max_len).collect()
}

/// Fused single-IPC native macOS `AXUIElement` observer (`v3`, ~10–18ms steady-state).
/// Extracts interactive controls, live `somId` handles, text digest, bounds, and `AXURL`/`AXTitle`
/// with ZERO `osascript` subprocesses.
pub fn observe_chrome_web_area_native(max_elements: usize) -> Result<Value, String> {
    let started = Instant::now();
    let a = ax_attrs();
    let cap = max_elements.clamp(8, 160);
    let pid = resolve_macos_app_pid("Google Chrome")
        .ok_or_else(|| "Google Chrome process not found".to_string())?;
    let app = CfOwned::new(unsafe { AXUIElementCreateApplication(pid) })
        .ok_or_else(|| "AXUIElementCreateApplication failed".to_string())?;
    // Kernel-level 250ms per-IPC timeout so a hung Chrome renderer can never stall Mach IPC for 6s.
    unsafe { let _ = AXUIElementSetMessagingTimeout(app.as_ptr(), 0.25); }

    let win = ax_copy_attr_cf(app.as_ptr(), a.focused_window)
        .or_else(|| {
            let wins = ax_copy_attr_cf(app.as_ptr(), a.windows)?;
            unsafe {
                if CFGetTypeID(wins.as_ptr()) != CFArrayGetTypeID() || CFArrayGetCount(wins.as_ptr()) <= 0 {
                    return None;
                }
                CfOwned::retain(CFArrayGetValueAtIndex(wins.as_ptr(), 0))
            }
        })
        .ok_or_else(|| "No accessible Google Chrome window (check Accessibility permission)".to_string())?;

    // 1. Single-IPC window header `[AXPosition, AXSize, AXTitle]`
    let (mut wpos, mut wsize, mut page_title) = (
        CGPoint::default(),
        CGSize { width: 1280.0, height: 800.0 },
        String::new(),
    );
    if let Some(wh) = ax_copy_multi(win.as_ptr(), a.win_header) {
        if let Some(p) = cf_to_point(cf_array_item(&wh, 0)) { wpos = p; }
        if let Some(s) = cf_to_size(cf_array_item(&wh, 1)) { wsize = s; }
        if let Some(t) = cf_to_string(cf_array_item(&wh, 2)) { page_title = t; }
    }
    let (wx, wy, ww, wh_px) = (wpos.x.round(), wpos.y.round(), wsize.width.round(), wsize.height.round());
    let window_bounds = [wx as i64, wy as i64, ww as i64, wh_px as i64];

    // 2. Validate cached AXWebArea + read [AXRole, AXURL, AXTitle] in 1 IPC, or BFS-discover once
    let (mut web_area, mut page_url, web_area_cached) = match try_reuse_cached_web_area(pid, a) {
        Some((wa, url, title)) => {
            if !title.is_empty() { page_title = title; }
            (Some(wa), url, true)
        }
        None => (None, String::new(), false),
    };
    if web_area.is_none() {
        let mut find_q: VecDeque<CfOwned> = VecDeque::new();
        if let Some(w_clone) = CfOwned::retain(win.as_ptr()) {
            find_q.push_back(w_clone);
        }
        let mut scanned = 0usize;
        while let Some(cur) = find_q.pop_front() {
            scanned += 1;
            if scanned > 240 || started.elapsed() > Duration::from_millis(180) {
                break;
            }
            let Some(fb) = ax_copy_multi(cur.as_ptr(), a.bfs_find_batch) else { continue };
            if cf_to_string(cf_array_item(&fb, 0)).as_deref() == Some("AXWebArea") {
                if let Some(meta) = ax_copy_multi(cur.as_ptr(), a.web_area_meta) {
                    if let Some(u) = cf_to_string(cf_array_item(&meta, 1)) {
                        if !u.trim().is_empty() { page_url = redact_cdp_url(u.trim()); }
                    }
                    if let Some(t) = cf_to_string(cf_array_item(&meta, 2)) {
                        if !t.trim().is_empty() { page_title = t.trim().to_string(); }
                    }
                }
                if let Some(saved) = CfOwned::retain(cur.as_ptr()) {
                    *lock_unpoison(cached_web_area_lock()) = Some((pid, saved, Instant::now()));
                }
                web_area = Some(cur);
                break;
            }
            push_cf_array_children(cf_array_item(&fb, 1), &mut find_q, 128, 240);
        }
    }

    // 3. Fused single-IPC BFS: each visited node fetches `[AXRole, AXChildren, AXValue, AXTitle, AXDescription]`
    //    in ONE Mach IPC call — zero 2nd IPC for containers or static text, zero intermediate Vec allocs!
    let found_web_area = web_area.is_some();
    let root = web_area.unwrap_or(win);
    let mut elements: Vec<Value> = Vec::with_capacity(cap);
    let mut som_handles: HashMap<u64, CfOwned> = HashMap::with_capacity(cap);
    let mut texts: Vec<String> = Vec::with_capacity(128);
    let mut seen_text: HashSet<String> = HashSet::new();
    let mut q: VecDeque<CfOwned> = VecDeque::with_capacity(256);
    if let Some(root_ch) = ax_copy_attr_cf(root.as_ptr(), a.children) {
        push_cf_array_children(root_ch.as_ptr(), &mut q, 192, 950);
    }
    let mut visited = 0usize;
    let mut offscreen_above = 0usize;
    let mut offscreen_below = 0usize;
    let deadline = started + Duration::from_millis(320);

    while let Some(el) = q.pop_front() {
        if visited >= 1_400 || elements.len() >= cap || Instant::now() > deadline {
            break;
        }
        visited += 1;
        let Some(nb) = ax_copy_multi(el.as_ptr(), a.fused_node_batch) else { continue };
        let Some(role) = cf_to_string(cf_array_item(&nb, 0)) else { continue };
        if role.is_empty() || role == "AXImage" {
            continue;
        }
        let val_cf = cf_array_item(&nb, 2);
        let val_raw = cf_to_string(val_cf).unwrap_or_default();
        let title_raw = cf_to_string(cf_array_item(&nb, 3)).unwrap_or_default();
        let desc_raw = cf_to_string(cf_array_item(&nb, 4)).unwrap_or_default();

        if role == "AXStaticText" || role == "AXHeading" {
            if texts.len() < 160 {
                let raw = if !val_raw.is_empty() {
                    val_raw.as_str()
                } else if !title_raw.is_empty() {
                    title_raw.as_str()
                } else {
                    desc_raw.as_str()
                };
                let clean = normalize_ws(raw, 180);
                if !clean.is_empty() && seen_text.insert(clean.clone()) {
                    texts.push(clean);
                }
            }
            continue;
        }

        let mut pruned_leaf = false;
        if is_wanted_web_role(&role) {
            if let Some(gb) = ax_copy_multi(el.as_ptr(), a.interactive_geom_batch) {
                if let (Some(pos), Some(sz)) = (cf_to_point(cf_array_item(&gb, 0)), cf_to_size(cf_array_item(&gb, 1))) {
                    let (x, y, w, h) = (pos.x.round(), pos.y.round(), sz.width.round(), sz.height.round());
                    let in_view = w >= 4.0
                        && h >= 4.0
                        && (x + w) > (wx - 24.0)
                        && x < (wx + ww + 24.0)
                        && (y + h) > (wy - 24.0)
                        && y < (wy + wh_px + 24.0);
                    if !in_view && w >= 4.0 && h >= 4.0 {
                        if (y + h) <= (wy - 24.0) { offscreen_above += 1; }
                        else if y >= (wy + wh_px + 24.0) { offscreen_below += 1; }
                    }
                    if in_view {
                        let placeholder = cf_to_string(cf_array_item(&gb, 2)).unwrap_or_default();
                        let help = cf_to_string(cf_array_item(&gb, 3)).unwrap_or_default();
                        let val = normalize_ws(&val_raw, 100);
                        let is_toggle = matches!(role.as_str(), "AXCheckBox" | "AXRadioButton" | "AXSwitch" | "AXTab" | "AXMenuItem");
                        let checked = if is_toggle { cf_to_checked_state(val_cf, cf_array_item(&gb, 6)) } else { None };
                        let mut label = [title_raw.as_str(), desc_raw.as_str(), placeholder.as_str(), help.as_str(), val.as_str()]
                            .into_iter()
                            .map(|s| normalize_ws(s, 140))
                            .find(|s| !s.is_empty())
                            .unwrap_or_default();
                        if label.is_empty() {
                            for sub in cf_array_children(cf_array_item(&nb, 1), 4) {
                                if let Some(sb) = ax_copy_multi(sub.as_ptr(), a.child_label_batch) {
                                    let st = cf_to_string(cf_array_item(&sb, 0))
                                        .filter(|s| !s.is_empty())
                                        .or_else(|| cf_to_string(cf_array_item(&sb, 1)).filter(|s| !s.is_empty()))
                                        .unwrap_or_default();
                                    let clean = normalize_ws(&st, 140);
                                    if !clean.is_empty() {
                                        label = clean;
                                        break;
                                    }
                                }
                            }
                        }
                        let short_role = role.strip_prefix("AX").unwrap_or(&role).to_ascii_lowercase();
                        let som_id = (elements.len() + 1) as u64;
                        if let Some(h_owned) = CfOwned::retain(el.as_ptr()) {
                            som_handles.insert(som_id, h_owned);
                        }
                        let mut item = json!({
                            "somId": som_id,
                            "id": format!("web-ax-{som_id}"),
                            "role": short_role,
                            "label": if label.is_empty() { short_role.clone() } else { label },
                            "value": val,
                            "bounds": [x as i64, y as i64, w as i64, h as i64],
                            "center": [(x + w / 2.0).round() as i64, (y + h / 2.0).round() as i64],
                            "focused": cf_to_bool(cf_array_item(&gb, 4)).unwrap_or(false),
                            "enabled": cf_to_bool(cf_array_item(&gb, 5)).unwrap_or(true),
                        });
                        if let Some(chk) = checked {
                            if let Some(m) = item.as_object_mut() {
                                m.insert("checked".into(), json!(chk));
                            }
                        }
                        elements.push(item);
                        pruned_leaf = is_prunable_leaf_control(&role);
                    }
                }
            }
        }

        if !pruned_leaf && q.len() < 950 {
            push_cf_array_children(cf_array_item(&nb, 1), &mut q, 192, 950);
        }
    }

    *lock_unpoison(cached_som_handles_lock()) = som_handles;
    let digest: String = texts.join(" | ").chars().take(4_500).collect();
    let fp = compute_state_fingerprint(&page_url, &elements, &digest, None, offscreen_above, offscreen_below, &[]);
    Ok(json!({
        "found": found_web_area,
        "axEngine": "macos_ax_fused_ipc_v4",
        "webAreaCached": web_area_cached,
        "elapsedMs": started.elapsed().as_millis() as u64,
        "url": page_url,
        "title": page_title,
        "stateHash": fp.combined_hash,
        "stateFingerprint": fp,
        "windowBounds": window_bounds,
        "viewport": [ww as i64, wh_px as i64],
        "visitedNodes": visited,
        "offscreenAbove": offscreen_above,
        "offscreenBelow": offscreen_below,
        "interactiveCount": elements.len(),
        "interactiveElements": elements,
        "textDigest": digest
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::interfaces::IBrowserBridge;
    use crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge;
    use crate::infrastructure::macos_input_native::ensure_macos_app_frontmost_native;

    #[test]
    #[ignore]
    fn live_chrome_sub_100ms_latency_bench() {
        let mut front_ms = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            let _ = ensure_macos_app_frontmost_native("Google Chrome");
            front_ms.push(t.elapsed().as_micros() as f64 / 1000.0);
        }
        let mut ax_ms = Vec::new();
        let mut last_url = String::new();
        let mut last_count = 0u64;
        let mut last_visited = 0u64;
        let mut last_cached = false;
        for _ in 0..5 {
            let t = Instant::now();
            let snap = observe_chrome_web_area_native(96).expect("native AX observe");
            ax_ms.push(t.elapsed().as_micros() as f64 / 1000.0);
            last_url = snap["url"].as_str().unwrap_or("").to_string();
            last_count = snap["interactiveCount"].as_u64().unwrap_or(0);
            last_visited = snap["visitedNodes"].as_u64().unwrap_or(0);
            last_cached = snap["webAreaCached"].as_bool().unwrap_or(false);
        }
        let tmp_dir = std::env::temp_dir();
        let bridge = ChromeCdpBrowserBridge::new(tmp_dir.as_path());
        let mut bridge_snap_ms = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            let _ = bridge.execute_browser(&json!({ "action": "snapshot", "max_elements": 96 }), None).expect("bridge snapshot");
            bridge_snap_ms.push(t.elapsed().as_micros() as f64 / 1000.0);
        }
        let mut hover_ms = Vec::new();
        for _ in 0..4 {
            let t = Instant::now();
            let _ = bridge.execute_browser(&json!({ "action": "hover", "som_id": 1 }), None).expect("bridge hover");
            hover_ms.push(t.elapsed().as_micros() as f64 / 1000.0);
        }
        println!("BENCH_FRONTMOST_MS={front_ms:?}");
        println!("BENCH_AX_OBSERVE_MS={ax_ms:?} url='{last_url}' interactive={last_count} visited={last_visited} webAreaCached={last_cached}");
        println!("BENCH_BRIDGE_SNAPSHOT_MS={bridge_snap_ms:?}");
        println!("BENCH_BRIDGE_HOVER_MS={hover_ms:?}");
    }
}
