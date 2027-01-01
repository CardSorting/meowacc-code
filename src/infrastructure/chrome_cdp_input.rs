// [LAYER: INFRASTRUCTURE]
//! Chrome CDP input fidelity, element-to-element drag, Alt/modifier keyboard dispatch,
//! relative/query tab switching, and atomic pre-input Page Identity & Live-Refresh Revalidation.

use crate::domain::types::cua_media_sweeper_types::CuaMediaSweepPolicy;
use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_transport::{decode_base64_std, CdpConnection, CDP_IO_TIMEOUT};
use crate::infrastructure::cua_media_sweeper::sweep_workspace_media_dir;
use crate::infrastructure::workspace_state_dir::ensure_private_runtime_dir;
use crate::plumbing::cdp_a11y_scripts::build_a11y_wait_predicate_script;
use crate::plumbing::cua_direct_command_parser::{
    compute_relative_tab_index, select_unique_matching_tab, TabMatchOutcome,
};
use crate::plumbing::cua_input_primitives::{
    build_page_identity, build_page_identity_full, compile_key_chord_strict,
    evaluate_page_identity_fence, parse_action_modifiers, plan_cdp_mouse_click_sequence,
    plan_drag_trajectory, validate_mouse_gesture_capability, BrowserPageIdentity,
    InputDeliveryBackend,
};
use crate::plumbing::vision_and_dom::{
    decode_image_metadata, expression_targets_blocked_url, redact_cdp_url,
};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const CDP_CAPTURE_RING_SLOTS: usize = 4;
static CDP_RING_SEQ: AtomicUsize = AtomicUsize::new(0);

const PAGE_IDENTITY_PROBE_JS: &str = r#"(() => {
  const perfOrigin = (typeof performance !== 'undefined' && performance && typeof performance.timeOrigin === 'number')
    ? String(Math.round(performance.timeOrigin))
    : '';
  return {
    url: String(location.href || ''),
    title: String(document.title || ''),
    readyState: String(document.readyState || ''),
    visibilityState: String(document.visibilityState || 'visible'),
    isUnloading: Boolean(window.__heav3nsUnloading),
    epoch: perfOrigin
  };
})()"#;

fn eval_cdp_json(
    conn: &mut CdpConnection,
    sid: &str,
    expr: &str,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let res = conn.send_cdp(
        "Runtime.evaluate",
        json!({ "expression": expr, "returnByValue": true, "awaitPromise": true }),
        Some(sid),
        CDP_IO_TIMEOUT,
        cancel,
    )?;
    if let Some(exc) = res.get("exceptionDetails") {
        let desc = exc
            .pointer("/exception/description")
            .or_else(|| exc.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("JavaScript evaluation exception");
        return Err(format!("Browser JS error: {desc}"));
    }
    Ok(res.pointer("/result/value").cloned().unwrap_or(Value::Null))
}

/// Probes the live attached Chrome tab's Blink kernel `loaderId` (`Page.getFrameTree`),
/// URL, title, `document.readyState`, `visibilityState`, `isUnloading`, and `performance.timeOrigin`.
pub(crate) fn probe_cdp_page_identity(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    cancel: Option<&CancellationToken>,
) -> Result<BrowserPageIdentity, String> {
    let loader_id = conn
        .send_cdp("Page.getFrameTree", json!({}), Some(sid), Duration::from_secs(2), cancel)
        .ok()
        .and_then(|ft| ft.pointer("/frameTree/frame/loaderId").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_default();
    let v = eval_cdp_json(conn, sid, PAGE_IDENTITY_PROBE_JS, cancel)?;
    let url = v.get("url").and_then(Value::as_str).unwrap_or("");
    let title = v.get("title").and_then(Value::as_str).unwrap_or("");
    let ready = v.get("readyState").and_then(Value::as_str).unwrap_or("complete");
    let vis = v.get("visibilityState").and_then(Value::as_str).unwrap_or("visible");
    let unloading = v.get("isUnloading").and_then(Value::as_bool).unwrap_or(false);
    let epoch = v.get("epoch").and_then(Value::as_str).unwrap_or("");
    Ok(build_page_identity_full(
        tid,
        &redact_cdp_url(url),
        title,
        epoch,
        &loader_id,
        ready,
        vis,
        ready.eq_ignore_ascii_case("loading"),
        unloading,
    ))
}

/// Builds a [`BrowserPageIdentity`] from an already-captured CDP DOM snapshot object (plus optional Blink `loaderId`).
pub(crate) fn page_identity_from_cdp_snapshot(tid: &str, snap: &Value, loader_id: &str) -> BrowserPageIdentity {
    let url = snap.get("url").and_then(Value::as_str).unwrap_or("");
    let title = snap.get("title").and_then(Value::as_str).unwrap_or("");
    let ready = snap.get("readyState").and_then(Value::as_str).unwrap_or("complete");
    let vis = snap.get("visibilityState").and_then(Value::as_str).unwrap_or("visible");
    let unloading = snap.get("isUnloading").and_then(Value::as_bool).unwrap_or(false);
    let epoch = snap.get("documentEpoch").and_then(Value::as_str).unwrap_or("");
    build_page_identity_full(
        tid,
        &redact_cdp_url(url),
        title,
        epoch,
        loader_id,
        ready,
        vis,
        ready.eq_ignore_ascii_case("loading"),
        unloading,
    )
}

/// Atomic pre-input Browser Page Identity & Live-Refresh Revalidation Fence for Tier-1 CDP.
/// Verifies BOTH live `readyState != "loading"` AND that the attached tab/URL/document epoch still
/// matches the last observed (or caller-asserted) identity before ANY mutating input is dispatched.
pub(crate) fn revalidate_cdp_page_identity_before_input(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    last_observed: Option<&BrowserPageIdentity>,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<BrowserPageIdentity, String> {
    let live = probe_cdp_page_identity(conn, tid, sid, cancel)?;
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
    let explicit_epoch = args
        .get("expected_page_epoch")
        .or_else(|| args.get("expectedPageEpoch"))
        .and_then(Value::as_str)
        .unwrap_or("");

    let expected = if !explicit_tid.is_empty() || !explicit_url.is_empty() || !explicit_epoch.is_empty() {
        build_page_identity(explicit_tid, explicit_url, "", explicit_epoch, "complete", false)
    } else if let Some(prev) = last_observed {
        prev.clone()
    } else {
        // Still block live refresh even when no prior observation exists!
        build_page_identity("", "", "", "", "complete", false)
    };

    let verdict = evaluate_page_identity_fence(&expected, &live, allow_change);
    if let Some(err) = verdict.to_error_string() {
        return Err(err);
    }
    Ok(live)
}

/// Dispatches a full, modifier-preserving CDP mouse click/double-click/triple-click/right-click/middle-click/hover.
/// Emits complete `clickCount=1` then `clickCount=2` (and `3`) sequences so double-clicks NEVER drop.
pub(crate) fn dispatch_cdp_mouse_click_sequence(
    conn: &mut CdpConnection,
    sid: &str,
    action: &str,
    x: f64,
    y: f64,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<(u32, usize), String> {
    let modifiers = parse_action_modifiers(args)?;
    let explicit_btn = args.get("button").and_then(Value::as_str);
    validate_mouse_gesture_capability(
        action,
        explicit_btn.unwrap_or(""),
        modifiers,
        InputDeliveryBackend::ChromeCdp,
    )?;
    let seq = plan_cdp_mouse_click_sequence(action, x, y, explicit_btn, modifiers)?;
    let count = seq.len();
    for ev in seq {
        let mut params = json!({
            "type": ev.event_type,
            "x": ev.x,
            "y": ev.y,
            "modifiers": ev.modifiers,
            "buttons": ev.buttons
        });
        if ev.button != "none" {
            params["button"] = json!(ev.button);
            params["clickCount"] = json!(ev.click_count);
        }
        conn.send_cdp(
            "Input.dispatchMouseEvent",
            params,
            Some(sid),
            Duration::from_secs(5),
            cancel,
        )?;
    }
    Ok((modifiers, count))
}

/// Dispatches a modifier-preserving CDP `mouseWheel` scroll event.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_cdp_scroll_event(
    conn: &mut CdpConnection,
    sid: &str,
    x: f64,
    y: f64,
    dx: i64,
    dy: i64,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<u32, String> {
    let modifiers = parse_action_modifiers(args)?;
    validate_mouse_gesture_capability("scroll", "left", modifiers, InputDeliveryBackend::ChromeCdp)?;
    conn.send_cdp(
        "Input.dispatchMouseEvent",
        json!({
            "type": "mouseWheel",
            "x": x,
            "y": y,
            "deltaX": dx,
            "deltaY": dy,
            "modifiers": modifiers
        }),
        Some(sid),
        Duration::from_secs(5),
        cancel,
    )?;
    Ok(modifiers)
}

/// Extracts a sub-locator JSON object for a drag endpoint (`"from"` or `"to"`), supporting:
/// - `from_a11y_ref` / `to_a11y_ref`
/// - `from_som_id` / `to_som_id`
/// - `from_selector` / `to_selector`
/// - `from_role` + `from_name` / `to_role` + `to_name`
/// - `from_label` / `to_label`
/// - `from: [x, y]` / `to: [x, y]` OR `{ x, y }` OR `from_x`/`from_y` / `to_x`/`to_y`
pub(crate) fn build_drag_endpoint_args(args: &Value, side: &str) -> Value {
    let mut map = serde_json::Map::new();
    let camel = if side == "from" { "from" } else { "to" };
    if let Some(obj) = args.get(side).and_then(Value::as_object) {
        for (k, v) in obj {
            map.insert(k.clone(), v.clone());
        }
    } else if let Some(arr) = args.get(side).and_then(Value::as_array) {
        if arr.len() >= 2 {
            if let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64()) {
                map.insert("x".into(), json!(x));
                map.insert("y".into(), json!(y));
            }
        }
    }
    let key_pairs: &[(&str, &str)] = &[
        ("a11y_ref", "A11yRef"),
        ("som_id", "SomId"),
        ("selector", "Selector"),
        ("label", "Label"),
        ("name", "Name"),
        ("role", "Role"),
        ("landmark", "Landmark"),
        ("x", "X"),
        ("y", "Y"),
    ];
    for &(snake, pascal) in key_pairs {
        let snake_key = format!("{side}_{snake}");
        let camel_key = format!("{camel}{pascal}");
        if let Some(v) = args.get(&snake_key).or_else(|| args.get(&camel_key)) {
            if !v.is_null() {
                map.entry(snake.to_string()).or_insert_with(|| v.clone());
            }
        }
    }
    if side == "from" {
        if let (Some(x), Some(y)) = (args.get("x").and_then(Value::as_f64), args.get("y").and_then(Value::as_f64)) {
            map.entry("x".to_string()).or_insert_with(|| json!(x));
            map.entry("y".to_string()).or_insert_with(|| json!(y));
        }
    }
    Value::Object(map)
}

/// Executes an element-to-element or coordinate CDP drag gesture with breakaway initiation,
/// smooth minimum-jerk intermediate waypoints, modifier bitmask, pre-drop page identity fence,
/// and optional HTML5 `DataTransfer` bridge for `[draggable="true"]` web apps.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_cdp_drag_sequence(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    from: (f64, f64),
    to: (f64, f64),
    expected_page: Option<&BrowserPageIdentity>,
    is_html5_draggable: bool,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<(u32, usize), String> {
    let modifiers = parse_action_modifiers(args)?;
    validate_mouse_gesture_capability("drag", "left", modifiers, InputDeliveryBackend::ChromeCdp)?;
    let steps = args.get("steps").and_then(Value::as_u64).map(|n| n as usize);
    let trajectory = plan_drag_trajectory(from.0, from.1, to.0, to.1, steps)?;

    conn.send_cdp(
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseMoved", "x": from.0, "y": from.1, "modifiers": modifiers, "buttons": 0 }),
        Some(sid),
        Duration::from_secs(5),
        cancel,
    )?;
    conn.send_cdp(
        "Input.dispatchMouseEvent",
        json!({
            "type": "mousePressed", "x": from.0, "y": from.1,
            "button": "left", "buttons": 1, "clickCount": 1, "modifiers": modifiers
        }),
        Some(sid),
        Duration::from_secs(5),
        cancel,
    )?;
    let wp_count = trajectory.len();
    for pt in &trajectory {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            let _ = conn.send_cdp(
                "Input.dispatchMouseEvent",
                json!({
                    "type": "mouseReleased", "x": pt.x, "y": pt.y,
                    "button": "left", "buttons": 0, "clickCount": 1, "modifiers": modifiers
                }),
                Some(sid),
                Duration::from_secs(2),
                None,
            );
            return Err("drag cancelled".to_string());
        }
        conn.send_cdp(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseMoved", "x": pt.x, "y": pt.y,
                "button": "left", "buttons": 1, "modifiers": modifiers
            }),
            Some(sid),
            Duration::from_secs(5),
            cancel,
        )?;
        if !cfg!(test) {
            std::thread::sleep(Duration::from_millis(if pt.is_breakaway || pt.is_final { 18 } else { 8 }));
        }
    }
    // Pre-drop atomic page-identity revalidation: if the page navigated or began refreshing
    // mid-drag, release pointer cleanly and abort instead of dropping onto the wrong page!
    if let Err(drift_err) = revalidate_cdp_page_identity_before_input(conn, tid, sid, expected_page, args, cancel) {
        let _ = conn.send_cdp(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseReleased", "x": from.0, "y": from.1, "button": "left", "buttons": 0, "clickCount": 1, "modifiers": 0 }),
            Some(sid),
            Duration::from_secs(2),
            None,
        );
        return Err(drift_err);
    }
    conn.send_cdp(
        "Input.dispatchMouseEvent",
        json!({
            "type": "mouseReleased", "x": to.0, "y": to.1,
            "button": "left", "buttons": 0, "clickCount": 1, "modifiers": modifiers
        }),
        Some(sid),
        Duration::from_secs(5),
        cancel,
    )?;
    let want_html5 = is_html5_draggable
        || args.get("drag_mode").and_then(Value::as_str).is_some_and(|m| m.eq_ignore_ascii_case("html5"));
    if want_html5 {
        let js = format!(
            r#"(() => {{
  const src = document.elementFromPoint({fx}, {fy});
  const dst = document.elementFromPoint({tx}, {ty});
  if (!src || !dst) return false;
  const dt = typeof DataTransfer !== 'undefined' ? new DataTransfer() : null;
  const opts = (x, y) => ({{ bubbles: true, cancelable: true, clientX: x, clientY: y, dataTransfer: dt }});
  src.dispatchEvent(new DragEvent('dragstart', opts({fx}, {fy})));
  dst.dispatchEvent(new DragEvent('dragenter', opts({tx}, {ty})));
  dst.dispatchEvent(new DragEvent('dragover', opts({tx}, {ty})));
  dst.dispatchEvent(new DragEvent('drop', opts({tx}, {ty})));
  src.dispatchEvent(new DragEvent('dragend', opts({tx}, {ty})));
  return true;
}})()"#,
            fx = from.0, fy = from.1, tx = to.0, ty = to.1
        );
        let _ = eval_cdp_json(conn, sid, &js, cancel);
    }
    Ok((modifiers, wp_count))
}

/// Strictly compiles and dispatches a keyboard chord (including `Alt` shortcuts & editing commands)
/// over CDP `Input.dispatchKeyEvent`, propagating errors instead of silently ignoring failures.
pub(crate) fn dispatch_cdp_key_chord_strict(
    conn: &mut CdpConnection,
    sid: &str,
    spec: &str,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let compiled = compile_key_chord_strict(spec)?;
    let (down, up) = compiled.to_cdp_events();
    conn.send_cdp("Input.dispatchKeyEvent", down, Some(sid), Duration::from_secs(3), cancel)?;
    conn.send_cdp("Input.dispatchKeyEvent", up, Some(sid), Duration::from_secs(3), cancel)?;
    Ok(json!({
        "key": compiled.key,
        "code": compiled.code,
        "modifiers": compiled.cdp_modifiers,
        "downType": compiled.cdp_down_type,
        "commands": compiled.cdp_commands
    }))
}

/// Selects a target tab ID from an open tab list for `next_tab`, `prev_tab`, `switch_tab_index`,
/// `last_tab`, or `switch_tab_by_query` with strict ambiguity refusal.
pub(crate) fn resolve_tab_target_for_navigation(
    tabs: &[Value],
    action: &str,
    args: &Value,
) -> Result<(String, String, String), String> {
    if tabs.is_empty() {
        return Err("CHROME_NO_TABS: Chrome has no open page tabs.".to_string());
    }
    match action {
        "next_tab" => {
            let idx = compute_relative_tab_index(tabs, 1).ok_or("CHROME_NO_TABS")?;
            let t = &tabs[idx];
            Ok((
                t["targetId"].as_str().unwrap_or("").to_string(),
                t["title"].as_str().unwrap_or("").to_string(),
                t["url"].as_str().unwrap_or("").to_string(),
            ))
        }
        "prev_tab" | "previous_tab" => {
            let idx = compute_relative_tab_index(tabs, -1).ok_or("CHROME_NO_TABS")?;
            let t = &tabs[idx];
            Ok((
                t["targetId"].as_str().unwrap_or("").to_string(),
                t["title"].as_str().unwrap_or("").to_string(),
                t["url"].as_str().unwrap_or("").to_string(),
            ))
        }
        "last_tab" => {
            let t = tabs.last().ok_or("CHROME_NO_TABS")?;
            Ok((
                t["targetId"].as_str().unwrap_or("").to_string(),
                t["title"].as_str().unwrap_or("").to_string(),
                t["url"].as_str().unwrap_or("").to_string(),
            ))
        }
        "switch_tab_index" => {
            let idx_1 = args
                .get("tab_index")
                .or_else(|| args.get("index"))
                .and_then(Value::as_u64)
                .unwrap_or(1) as usize;
            if idx_1 == 0 || idx_1 > tabs.len() {
                return Err(format!(
                    "TAB_INDEX_OUT_OF_RANGE: Requested tab {idx_1}, but Chrome has {} open tab(s).",
                    tabs.len()
                ));
            }
            let t = &tabs[idx_1 - 1];
            Ok((
                t["targetId"].as_str().unwrap_or("").to_string(),
                t["title"].as_str().unwrap_or("").to_string(),
                t["url"].as_str().unwrap_or("").to_string(),
            ))
        }
        "switch_tab_by_query" => {
            let q = args
                .get("query")
                .or_else(|| args.get("title_contains"))
                .or_else(|| args.get("url_contains"))
                .and_then(Value::as_str)
                .unwrap_or("");
            match select_unique_matching_tab(tabs, q) {
                TabMatchOutcome::Matched { target_id, title, url, .. } => Ok((target_id, title, url)),
                TabMatchOutcome::NotFound { query } => {
                    Err(format!("TAB_NOT_FOUND: No open browser tab matched '{query}'."))
                }
                TabMatchOutcome::Ambiguous { query, candidates } => Err(format!(
                    "TAB_AMBIGUOUS: Multiple open browser tabs matched '{query}': [{}]. Specify a more exact tab name.",
                    candidates.join(", ")
                )),
            }
        }
        other => Err(format!("Unsupported tab navigation action '{other}'")),
    }
}

pub(crate) fn execute_cdp_get_text(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let sel = args.get("selector").and_then(Value::as_str).unwrap_or("");
    let max_chars = args.get("max_chars").and_then(Value::as_u64).unwrap_or(12_000).clamp(256, 32_000);
    let script = format!(
        r#"(() => {{ const s = {sel_j}; const root = s ? document.querySelector(s) : document.body; if (!root) return {{ found: false, text: '' }}; const t = (root.innerText || root.textContent || '').replace(/[ \t]+/g, ' ').replace(/\n{{3,}}/g, '\n\n').trim(); return {{ found: true, url: location.href, title: document.title, totalChars: t.length, text: t.slice(0, {max_chars}) }}; }})()"#,
        sel_j = serde_json::to_string(sel).unwrap_or_else(|_| "\"\"".into()),
    );
    let mut res = eval_cdp_json(conn, sid, &script, cancel)?;
    if let Some(o) = res.as_object_mut() {
        o.insert("backend".into(), json!("chrome_cdp"));
        o.insert("targetId".into(), json!(tid));
    }
    Ok(res)
}

pub(crate) fn execute_cdp_wait_for(
    conn: &mut CdpConnection,
    sid: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let timeout_ms = args.get("timeout_ms").or_else(|| args.get("timeoutMs")).and_then(Value::as_u64).unwrap_or(8_000).clamp(200, 15_000);
    let sel = args.get("selector").and_then(Value::as_str).unwrap_or("");
    let txt = args.get("text").and_then(Value::as_str).unwrap_or("");
    let url_sub = args.get("url_contains").or_else(|| args.get("urlContains")).and_then(Value::as_str).unwrap_or("");
    let role = args.get("role").and_then(Value::as_str).unwrap_or("");
    let name = args.get("name").or_else(|| args.get("label")).and_then(Value::as_str).unwrap_or("");
    let lm = args.get("landmark").and_then(Value::as_str).unwrap_or("");
    let state = args.get("state").and_then(Value::as_str).unwrap_or("");
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let check_js = build_a11y_wait_predicate_script(sel, txt, url_sub, role, name, lm, state);
    while Instant::now() < deadline {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err("wait_for cancelled".to_string());
        }
        if eval_cdp_json(conn, sid, &check_js, cancel)?.as_bool() == Some(true) {
            return Ok(json!({ "backend": "chrome_cdp", "action": "wait_for", "matched": true }));
        }
        let slice = deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(200));
        if slice.is_zero() {
            break;
        }
        // Listen passively on poll(2) instead of blind sleep so POLLHUP/detach/crash/dialog react immediately.
        let _ = conn.wait_for_events_slice(slice)?;
    }
    Ok(json!({ "backend": "chrome_cdp", "action": "wait_for", "matched": false, "timedOut": true }))
}

pub(crate) fn execute_cdp_screenshot(
    conn: &mut CdpConnection,
    media_dir: &Path,
    tid: &str,
    sid: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let want_png = args.get("format").and_then(Value::as_str).is_some_and(|f| f.eq_ignore_ascii_case("png"));
    let cap_params = if want_png {
        json!({ "format": "png", "fromSurface": true })
    } else {
        json!({ "format": "jpeg", "quality": 82, "fromSurface": true })
    };
    let res = conn.send_cdp("Page.captureScreenshot", cap_params, Some(sid), CDP_IO_TIMEOUT, cancel)?;
    let b64 = res.get("data").and_then(Value::as_str).ok_or("Page.captureScreenshot returned no image data")?;
    let bytes = decode_base64_std(b64)?;
    ensure_private_runtime_dir(media_dir)?;
    let seq = CDP_RING_SEQ.fetch_add(1, Ordering::Relaxed);
    let slot = seq % CDP_CAPTURE_RING_SLOTS;
    let ext = if want_png { "png" } else { "jpg" };
    let fpath = media_dir.join(format!("browser-slot-{slot}.{ext}"));
    std::fs::write(&fpath, &bytes).map_err(|e| format!("Failed writing screenshot: {e}"))?;
    if seq % 8 == 0 {
        let _ = sweep_workspace_media_dir(media_dir, &CuaMediaSweepPolicy::default());
    }
    let meta = decode_image_metadata(&bytes).unwrap_or_else(|_| json!({}));
    Ok(json!({ "backend": "chrome_cdp", "action": "screenshot", "targetId": tid, "ringSlot": slot, "format": ext, "path": fpath.display().to_string(), "byteLength": bytes.len(), "metadata": meta }))
}

pub(crate) fn execute_cdp_eval(
    conn: &mut CdpConnection,
    sid: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let expr = args.get("expression").or_else(|| args.get("script")).and_then(Value::as_str).unwrap_or("document.title");
    if let Some(reason) = expression_targets_blocked_url(expr) {
        return Err(format!("Blocked unsafe URL literal in browser eval: {reason}"));
    }
    let result = eval_cdp_json(conn, sid, expr, cancel)?;
    Ok(json!({ "backend": "chrome_cdp", "action": "eval", "result": result }))
}

pub(crate) fn execute_cdp_dialog(
    conn: &mut CdpConnection,
    sid: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let accept = args.get("accept").and_then(Value::as_bool).unwrap_or(true);
    let mut p = json!({ "accept": accept });
    if let Some(t) = args.get("text").and_then(Value::as_str) {
        p["promptText"] = json!(t);
    }
    conn.send_cdp("Page.handleJavaScriptDialog", p, Some(sid), Duration::from_secs(5), cancel)?;
    Ok(json!({ "backend": "chrome_cdp", "action": "dialog", "handled": true, "accepted": accept }))
}

pub(crate) fn execute_cdp_set_file_input(
    conn: &mut CdpConnection,
    sid: &str,
    selector: &str,
    safe_path: &Path,
    cancel: Option<&CancellationToken>,
) -> Result<(), String> {
    let _ = conn.send_cdp("DOM.enable", json!({}), Some(sid), Duration::from_secs(3), cancel);
    let doc = conn.send_cdp("DOM.getDocument", json!({ "depth": 1, "pierce": true }), Some(sid), Duration::from_secs(5), cancel)?;
    let root_id = doc.pointer("/root/nodeId").and_then(Value::as_i64).ok_or("DOM.getDocument returned no root nodeId")?;
    let q = conn.send_cdp("DOM.querySelector", json!({ "nodeId": root_id, "selector": selector }), Some(sid), Duration::from_secs(5), cancel)?;
    let node_id = q.get("nodeId").and_then(Value::as_i64).filter(|&n| n > 0).ok_or_else(|| format!("File input '{selector}' not found in live DOM"))?;
    conn.send_cdp("DOM.setFileInputFiles", json!({ "nodeId": node_id, "files": [safe_path.display().to_string()] }), Some(sid), Duration::from_secs(8), cancel)?;
    Ok(())
}
