// [LAYER: INFRASTRUCTURE]
//! Bounded snapshot cache, AppleScript tab/URL queries, safety checks, and AX target resolution
//! helpers for [`chrome_macos_fallback`](crate::infrastructure::chrome_macos_fallback).

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_outcome_verifier::{
    attach_fingerprint_to_snapshot, evaluate_with_efficiency_ledger,
};
use crate::infrastructure::cua_live_presence::{publish_cua_presence_event, CuaPresenceUpdate};
use crate::infrastructure::macos_ax_native::clear_cached_som_handles;
use crate::infrastructure::macos_desktop_ops::observe_chrome_web_area;
use crate::infrastructure::macos_subprocess_guard::run_command_bounded;
use crate::plumbing::computer_safety::{inspect_sensitive_desktop_target, SensitiveSurfaceVerdict};
use crate::plumbing::cua_focus_trap::{extract_focus_and_trap_from_snapshot, SimulatedCursorMode};
use crate::plumbing::cua_input_primitives::{
    build_page_identity, evaluate_page_identity_fence, BrowserPageIdentity,
};
use crate::plumbing::cua_outcome_telemetry::{evaluate_snapshot_novelty, StateFingerprint};
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::vision_and_dom::redact_cdp_url;
use crate::plumbing::web_a11y_tree::{normalize_a11y_ref, normalize_aria_role};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const SNAPSHOT_CACHE_TTL: Duration = Duration::from_millis(4_000);
pub(crate) const OSASCRIPT_TIMEOUT: Duration = Duration::from_secs(4);

type CachedFallbackSnapshot = Option<(String, Instant, Arc<Value>, StateFingerprint)>;

pub(crate) fn cached_snapshot_lock() -> &'static Mutex<CachedFallbackSnapshot> {
    static CACHE: OnceLock<Mutex<CachedFallbackSnapshot>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

pub(crate) fn cached_snapshot_and_fp() -> (Option<Arc<Value>>, StateFingerprint) {
    let g = lock_unpoison(cached_snapshot_lock());
    if let Some((_, _, ref val, ref fp)) = *g {
        return (Some(Arc::clone(val)), fp.clone());
    }
    (None, StateFingerprint::default())
}

pub(crate) fn store_cached_snapshot(url: String, mut snap: Value) -> (Arc<Value>, StateFingerprint) {
    let fp = attach_fingerprint_to_snapshot(&mut snap);
    let shared = Arc::new(snap);
    *lock_unpoison(cached_snapshot_lock()) = Some((url, Instant::now(), Arc::clone(&shared), fp.clone()));
    (shared, fp)
}

fn macos_a11y_ref_map_lock() -> &'static Mutex<HashMap<String, u64>> {
    static MAP: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn register_macos_a11y_ref_map(map: HashMap<String, u64>) {
    *lock_unpoison(macos_a11y_ref_map_lock()) = map;
}

pub(crate) fn resolve_macos_a11y_ref_som_id(raw_ref: &str) -> Option<u64> {
    let norm = normalize_a11y_ref(raw_ref);
    lock_unpoison(macos_a11y_ref_map_lock()).get(&norm).copied()
}

pub(crate) fn last_tier2_page_identity_lock() -> &'static Mutex<Option<BrowserPageIdentity>> {
    static PID: OnceLock<Mutex<Option<BrowserPageIdentity>>> = OnceLock::new();
    PID.get_or_init(|| Mutex::new(None))
}

pub(crate) fn record_tier2_page_identity(id: BrowserPageIdentity) {
    *lock_unpoison(last_tier2_page_identity_lock()) = Some(id);
}

pub(crate) fn invalidate_snapshot_cache() {
    *lock_unpoison(cached_snapshot_lock()) = None;
    *lock_unpoison(last_tier2_page_identity_lock()) = None;
    lock_unpoison(macos_a11y_ref_map_lock()).clear();
    clear_cached_som_handles();
}

/// Queries live active Chrome tab `(windowIndex, tabIndex, loading, URL, title)` in a single
/// AppleScript call so Tier-2 macOS fallback NEVER serves stale snapshots or acts on wrong/loading tabs.
pub(crate) fn active_chrome_tab_identity(cancel: Option<&CancellationToken>) -> Option<BrowserPageIdentity> {
    if cfg!(test) {
        return None;
    }
    let mut cmd = Command::new("osascript");
    cmd.args([
        "-e",
        r#"tell application "Google Chrome"
            set w to front window
            set ti to active tab index of w
            set t to active tab of w
            return "1|||" & (ti as text) & "|||" & ((loading of t) as text) & "|||" & (URL of t) & "|||" & (title of t)
        end tell"#,
    ]);
    let out = run_command_bounded(&mut cmd, None, Duration::from_secs(2), cancel, false).ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let parts: Vec<&str> = s.trim().splitn(5, "|||").collect();
    if let [wi, ti, loading_s, url, title] = parts.as_slice() {
        let is_loading = loading_s.trim().eq_ignore_ascii_case("true");
        let tid = format!("chrome-w{}-t{}", wi.trim(), ti.trim());
        return Some(build_page_identity(
            &tid,
            &redact_cdp_url(url.trim()),
            title.trim(),
            "",
            if is_loading { "loading" } else { "complete" },
            is_loading,
        ));
    }
    None
}

/// Atomic Tier-2 pre-input Page Identity & Live-Refresh Revalidation Fence.
/// Blocks input whenever Chrome's active tab changed, navigated, or is currently reloading (`loading == true`).
pub(crate) fn revalidate_tier2_page_identity_before_input(
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<(), String> {
    let Some(live) = active_chrome_tab_identity(cancel) else {
        return Ok(());
    };
    let allow_change = args
        .get("allow_page_change")
        .or_else(|| args.get("allowPageChange"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let explicit_tid = args
        .get("expected_target_id")
        .or_else(|| args.get("expectedTargetId"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let explicit_url = args
        .get("expected_url")
        .or_else(|| args.get("expectedUrl"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let expected = if !explicit_tid.is_empty() || !explicit_url.is_empty() {
        build_page_identity(explicit_tid, explicit_url, "", "", "complete", false)
    } else if let Some(prev) = lock_unpoison(last_tier2_page_identity_lock()).clone() {
        prev
    } else {
        build_page_identity("", "", "", "", "complete", false)
    };
    let verdict = evaluate_page_identity_fence(&expected, &live, allow_change);
    if let Some(err) = verdict.to_error_string() {
        invalidate_snapshot_cache();
        return Err(err);
    }
    Ok(())
}

pub(crate) fn read_cached_snapshot_or_observe(max_el: usize, cancel: Option<&CancellationToken>) -> Result<Arc<Value>, String> {
    if cfg!(test) {
        let g = lock_unpoison(cached_snapshot_lock());
        if let Some((_, at, ref val, _)) = *g {
            if at.elapsed() < SNAPSHOT_CACHE_TTL {
                return Ok(Arc::clone(val));
            }
        }
    }
    let live_id = active_chrome_tab_identity(cancel);
    let cur_url = live_id
        .as_ref()
        .map(|id| id.url.clone())
        .unwrap_or_else(|| active_chrome_url_title(cancel).0);
    {
        let g = lock_unpoison(cached_snapshot_lock());
        if let Some((ref u, at, ref val, _)) = *g {
            let tab_matches = live_id.as_ref().is_none_or(|live| {
                !live.is_loading
                    && lock_unpoison(last_tier2_page_identity_lock())
                        .as_ref()
                        .is_none_or(|prev| prev.target_id.is_empty() || prev.target_id == live.target_id)
            });
            if *u == cur_url && tab_matches && at.elapsed() < SNAPSHOT_CACHE_TTL {
                return Ok(Arc::clone(val));
            }
        }
    }
    let fresh = observe_chrome_web_area(max_el)?;
    let (shared, _) = store_cached_snapshot(cur_url, fresh);
    if let Some(id) = live_id {
        record_tier2_page_identity(id);
    }
    Ok(shared)
}

pub(crate) fn list_chrome_tabs_osascript(cancel: Option<&CancellationToken>) -> Result<Vec<Value>, String> {
    let script = r#"tell application "Google Chrome"
        set out to ""
        set wi to 0
        repeat with w in windows
            set wi to wi + 1
            set actIdx to active tab index of w
            set ti to 0
            repeat with t in tabs of w
                set ti to ti + 1
                set out to out & (wi as text) & "|||" & (ti as text) & "|||" & ((ti = actIdx) as text) & "|||" & (URL of t) & "|||" & (title of t) & linefeed
            end repeat
        end repeat
        return out
    end tell"#;
    let mut cmd = Command::new("osascript");
    cmd.args(["-e", script]);
    let out = run_command_bounded(&mut cmd, None, OSASCRIPT_TIMEOUT, cancel, false)
        .map_err(|e| format!("osascript failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("CHROME_CDP_UNAVAILABLE: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let parts: Vec<&str> = line.splitn(5, "|||").collect();
            let (wi, ti, act, u, title) = match parts.as_slice() {
                [a, b, c, d, e] => (*a, *b, *c == "true", *d, *e),
                _ => ("1", "1", false, line, ""),
            };
            json!({
                "targetId": format!("chrome-w{wi}-t{ti}"),
                "windowIndex": wi.parse::<u32>().unwrap_or(1),
                "tabIndex": ti.parse::<u32>().unwrap_or(1),
                "attached": act,
                "url": redact_cdp_url(u.trim()),
                "title": title.trim()
            })
        })
        .collect())
}

pub(crate) fn active_chrome_url_title(cancel: Option<&CancellationToken>) -> (String, String) {
    let mut cmd = Command::new("osascript");
    cmd.args([
        "-e",
        r#"tell application "Google Chrome" to return (URL of active tab of front window) & "|||" & (title of active tab of front window)"#,
    ]);
    if let Ok(o) = run_command_bounded(&mut cmd, None, Duration::from_secs(2), cancel, false) {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout);
            if let Some((u, t)) = s.trim().split_once("|||") {
                return (redact_cdp_url(u.trim()), t.trim().to_string());
            }
        }
    }
    (String::new(), String::new())
}

pub(crate) fn check_tier2_safety(action: &str, role: &str, label: &str, payload: Option<&str>) -> Result<(), String> {
    match inspect_sensitive_desktop_target("Google Chrome", "", role, label, action, payload) {
        SensitiveSurfaceVerdict::RequireApproval { reason, .. } => Err(format!("sensitive_surface_approval_required: {reason}")),
        SensitiveSurfaceVerdict::Block { reason, .. } => Err(format!("sensitive_surface_blocked: {reason}")),
        SensitiveSurfaceVerdict::Allow => Ok(()),
    }
}

pub(crate) fn resolve_ax_target(args: &Value, cancel: Option<&CancellationToken>) -> Result<(f64, f64, Value), String> {
    let a11y_som_id = args
        .get("a11y_ref")
        .or_else(|| args.get("a11yRef"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .and_then(resolve_macos_a11y_ref_som_id);
    let som_id = a11y_som_id.or_else(|| args.get("som_id").or_else(|| args.get("somId")).and_then(Value::as_u64).filter(|&id| id > 0));
    let want_role = args.get("role").and_then(Value::as_str).map(normalize_aria_role).filter(|s| !s.is_empty());
    let label = args.get("name").or_else(|| args.get("label")).or_else(|| args.get("selector")).and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let nth = args.get("nth").and_then(Value::as_u64).unwrap_or(0) as usize;
    if som_id.is_none() && label.is_empty() && want_role.is_none() {
        if let (Some(x), Some(y)) = (args.get("x").and_then(Value::as_f64), args.get("y").and_then(Value::as_f64)) {
            if x > 0.0 || y > 0.0 {
                return Ok((x, y, json!({ "source": "coordinates", "x": x, "y": y, "role": "", "label": "" })));
            }
        }
        return Err("Specify a11y_ref, role+name, som_id, label, or non-zero (x, y) coordinates".to_string());
    }
    let ax = read_cached_snapshot_or_observe(140, cancel)?;
    let arr = ax.get("interactiveElements").and_then(Value::as_array).ok_or("No interactive elements in Chrome AXWebArea")?;
    let hit = if let Some(sid) = som_id {
        arr.iter().find(|e| e.get("somId").and_then(Value::as_u64) == Some(sid))
    } else {
        let mut exact_hits: Vec<&Value> = Vec::new();
        let mut partial_hits: Vec<&Value> = Vec::new();
        for e in arr {
            if let Some(ref wr) = want_role {
                let er = normalize_aria_role(e.get("role").and_then(Value::as_str).unwrap_or(""));
                if er != *wr {
                    continue;
                }
            }
            let el_lbl = e.get("label").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
            if label.is_empty() || el_lbl == label {
                exact_hits.push(e);
            } else if el_lbl.contains(&label) {
                partial_hits.push(e);
            }
        }
        let pool = if !exact_hits.is_empty() { exact_hits } else { partial_hits };
        pool.get(nth).copied().or_else(|| pool.first().copied())
    }
    .ok_or_else(|| format!("Target element not found in Chrome AXWebArea (som_id={som_id:?}, role={want_role:?}, label='{label}')"))?;
    let cx = hit.pointer("/center/0").and_then(Value::as_f64).unwrap_or(0.0);
    let cy = hit.pointer("/center/1").and_then(Value::as_f64).unwrap_or(0.0);
    Ok((cx, cy, hit.clone()))
}

pub(crate) fn has_target_locator(args: &Value) -> bool {
    let has_xy = matches!(
        (args.get("x").and_then(Value::as_f64), args.get("y").and_then(Value::as_f64)),
        (Some(x), Some(y)) if x > 0.0 || y > 0.0
    );
    has_xy
        || args.get("a11y_ref").or_else(|| args.get("a11yRef")).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())
        || args.get("som_id").or_else(|| args.get("somId")).and_then(Value::as_u64).is_some_and(|id| id > 0)
        || args.get("role").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())
        || args.get("name").or_else(|| args.get("label")).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())
}

pub(crate) fn extract_bounds_arr(v: &Value, key: &str) -> Option<[f64; 4]> {
    let a = v.get(key).and_then(Value::as_array)?;
    if a.len() < 4 {
        return None;
    }
    Some([
        a[0].as_f64().unwrap_or(0.0),
        a[1].as_f64().unwrap_or(0.0),
        a[2].as_f64().unwrap_or(0.0),
        a[3].as_f64().unwrap_or(0.0),
    ])
}

pub(crate) fn observe_enriched_web_area(max_el: usize, approval_pending: bool, cancel: Option<&CancellationToken>) -> (Value, StateFingerprint, String, String) {
    let mut ax = observe_chrome_web_area(max_el).unwrap_or_else(|_| {
        json!({ "interactiveCount": 0, "interactiveElements": [], "textDigest": "", "windowBounds": [0,0,0,0], "viewport": [0,0] })
    });
    let native_url = ax.get("url").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let native_title = ax.get("title").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let (url, title) = if !native_url.is_empty() {
        (native_url, native_title)
    } else {
        let (fb_url, fb_title) = active_chrome_url_title(cancel);
        (fb_url, if native_title.is_empty() { fb_title } else { native_title })
    };
    if let Some(o) = ax.as_object_mut() {
        o.insert("backend".into(), json!("macos_chrome_applescript+ax"));
        o.insert("url".into(), json!(url));
        o.insert("title".into(), json!(title));
        o.insert("cdpApprovalPending".into(), json!(approval_pending));
    }
    let fp = attach_fingerprint_to_snapshot(&mut ax);
    (ax, fp, url, title)
}

pub(crate) fn build_ax_snapshot_payload(max_el: usize, approval_pending: bool, cancel: Option<&CancellationToken>) -> Value {
    let started = Instant::now();
    let (mut ax, fp, url, title) = observe_enriched_web_area(max_el, approval_pending, cancel);
    let wb = extract_bounds_arr(&ax, "windowBounds");
    let count = ax.get("interactiveCount").and_then(Value::as_u64).unwrap_or(0);
    let elapsed = started.elapsed().as_millis() as u64;
    let (verdict, eff) = evaluate_with_efficiency_ledger(|l| evaluate_snapshot_novelty(l, &fp.combined_hash, elapsed));
    if let Some(o) = ax.as_object_mut() {
        o.insert("totalElapsedMs".into(), json!(elapsed));
        o.insert("transitionVerdict".into(), serde_json::to_value(&verdict).unwrap_or_else(|_| json!({})));
        o.insert("efficiency".into(), eff);
    }
    let (active_focus, focus_trap) = extract_focus_and_trap_from_snapshot(&ax, true);
    let trapped = focus_trap.as_ref().is_some_and(|t| t.active);
    let (shared, _) = store_cached_snapshot(url.clone(), ax);
    if let Some(live_id) = active_chrome_tab_identity(cancel) {
        record_tier2_page_identity(live_id);
    } else if !url.is_empty() {
        record_tier2_page_identity(build_page_identity("", &url, &title, "", "complete", false));
    }
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: if trapped { "focus_trapped".into() } else { "observing".into() },
        target_app: "Google Chrome".into(),
        target_window: title.clone(),
        target_window_bounds: wb,
        action_kind: "snapshot".into(),
        action_title: if let Some(ft) = focus_trap.as_ref().filter(|t| t.active) {
            format!("Focus trap: {} ({})", ft.label, ft.kind.as_str())
        } else {
            format!("Reading {count} controls on page")
        },
        action_detail: if title.is_empty() { url } else { title },
        cursor_mode: Some(if trapped {
            SimulatedCursorMode::Trapped
        } else {
            SimulatedCursorMode::Observing
        }),
        active_focus,
        focus_trap,
        is_synthetic_input: false,
        record_step: true,
        ..Default::default()
    });
    Arc::try_unwrap(shared).unwrap_or_else(|a| (*a).clone())
}

/// Returns true when a Tier-2 macOS Accessibility click target is a browser file-upload trigger
/// (e.g., Etsy "Upload", "Add a file", "Add photos", "Choose file") whose click opens a native
/// macOS Finder `NSOpenPanel` sheet that blocks the Chrome tab while CDP approval is pending.
pub(crate) fn is_tier2_file_picker_trigger(role: &str, label: &str) -> bool {
    let r = role.trim().to_ascii_lowercase();
    if !matches!(r.as_str(), "button" | "link" | "group" | "generic" | "file" | "") {
        return false;
    }
    let norm: String = label
        .trim()
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if norm.is_empty() {
        return false;
    }
    matches!(
        norm.as_str(),
        "upload"
            | "upload file"
            | "upload files"
            | "upload a file"
            | "upload photo"
            | "upload photos"
            | "upload a photo"
            | "upload image"
            | "upload images"
            | "upload pdf"
            | "upload manuscript"
            | "upload cover"
            | "add file"
            | "add files"
            | "add a file"
            | "add digital file"
            | "add digital files"
            | "add photo"
            | "add photos"
            | "add a photo"
            | "add photos and video"
            | "choose file"
            | "choose files"
            | "select file"
            | "select files"
            | "browse files"
            | "browse..."
    )
}

/// Fail-closed guard preventing Tier-2 macOS Accessibility from opening a blocking native Finder
/// `NSOpenPanel` file-picker sheet while Chrome CDP approval is pending, capped, or locked.
pub(crate) fn guard_tier2_file_picker_when_cdp_pending(
    action: &str,
    role: &str,
    label: &str,
    args: &Value,
    approval_pending: bool,
) -> Result<(), String> {
    if !approval_pending {
        return Ok(());
    }
    let allow_native = args
        .get("allow_native_file_dialog")
        .or_else(|| args.get("allowNativeFileDialog"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if allow_native {
        return Ok(());
    }
    let is_upload_action = action == "upload_file";
    let is_upload_click = action == "click" && is_tier2_file_picker_trigger(role, label);
    if is_upload_action || is_upload_click {
        return Err(format!(
            "CHROME_CDP_REQUIRED_FOR_UPLOAD: Blocked Tier-2 macOS '{}' (target='{}') while Chrome CDP is not connected so it cannot open an unguarded native macOS Finder file-picker sheet. Call browser_use(action='connect_cdp', force=true, timeout_ms=45000) ONCE to open Chrome's Remote Debugging prompt (or run `heav3ns-micro cdp-broker --connect`), click 'Allow' once in Chrome, then retry upload_file over persistent chrome_cdp (or pass allow_native_file_dialog=true for an intentional native Finder dialog).",
            action,
            if label.is_empty() { "file_input" } else { label }
        ));
    }
    Ok(())
}
