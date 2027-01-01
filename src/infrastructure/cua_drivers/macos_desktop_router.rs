// [LAYER: INFRASTRUCTURE]
//! Capability-Family Native macOS Desktop Driver Router (`src/infrastructure/cua_drivers/`).
//! Routes each [`CuaActionFamily`](crate::plumbing::cua_factory::CuaActionFamily) cleanly to
//! native macOS CoreGraphics/AX/window-isolation primitives with zero monolithic duplication.

use crate::domain::interfaces::IFfmpegMediaEngine;
use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::cua_live_presence::{is_external_human_override_active, publish_cua_presence_event, CuaPresenceUpdate};
use crate::infrastructure::macos_desktop_ops::{capture_macos_screen, dispatch_macos_drag, dispatch_macos_keyboard, dispatch_macos_mouse_with_modifiers, ensure_macos_app_frontmost, focus_macos_app, list_macos_windows, macos_clipboard_read, macos_clipboard_write, observe_macos_desktop};
use crate::infrastructure::macos_tcc_and_cgevent::request_macos_tcc_opt_in;
use crate::infrastructure::macos_window_capture::{activate_macos_pid_verified, capture_macos_window_isolated, dispatch_macos_draw_strokes_native, list_macos_windows_fast, resolve_macos_target_window};
use crate::plumbing::cua_factory::{lookup_cua_action, CuaActionFamily, MAX_CUA_BATCH_STEPS};
use crate::plumbing::cua_focus_trap::{extract_focus_and_trap_from_snapshot, SimulatedCursorMode};
use crate::plumbing::cua_input_primitives::parse_action_modifiers;
use crate::plumbing::hash_and_math::lock_unpoison;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Shared runtime state passed into each native macOS CUA driver family handler.
pub(crate) struct MacosDriverContext<'a> {
    pub media_dir: &'a Path,
    pub media: &'a Option<Arc<dyn IFfmpegMediaEngine>>,
    pub sticky_target_app: &'a Mutex<Option<String>>,
    pub capabilities_probe: fn() -> Value,
}

impl MacosDriverContext<'_> {
    fn resolve_effective_app(&self, params: &Value) -> (Option<String>, bool) {
        if let Some(explicit) = params.get("app").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            *lock_unpoison(self.sticky_target_app) = Some(explicit.to_string());
            return (Some(explicit.to_string()), true);
        }
        (lock_unpoison(self.sticky_target_app).clone(), false)
    }

    fn ensure_target_frontmost(&self, app: &str) {
        if let Some(win) = resolve_macos_target_window(Some(app), None, None) {
            if activate_macos_pid_verified(win.owner_pid, 400).is_ok() {
                return;
            }
        }
        let _ = ensure_macos_app_frontmost(app);
    }

    fn resolve_window_origin(&self, app: Option<&str>, params: &Value) -> Result<Option<(f64, f64)>, String> {
        let rel = params.get("relative_to_window").or_else(|| params.get("relativeToWindow")).and_then(Value::as_bool).unwrap_or(false);
        if !rel {
            return Ok(None);
        }
        let win_title = params.get("window_title").or_else(|| params.get("windowTitle")).and_then(Value::as_str).filter(|s| !s.is_empty());
        let explicit_wid = parse_window_id(params);
        let win = resolve_macos_target_window(app, win_title, explicit_wid)
            .ok_or_else(|| format!("WINDOW_NOT_FOUND: Cannot resolve window origin for relative_to_window (app={app:?})"))?;
        Ok(Some((win.bounds[0], win.bounds[1])))
    }
}

/// Dispatches any `computer_use` action to its curated native macOS capability-family handler.
pub(crate) fn route_macos_desktop_action(
    ctx: &MacosDriverContext<'_>,
    action: &str,
    params: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<(Value, Option<String>, Option<String>), String> {
    let (eff_app_owned, was_explicit_app) = ctx.resolve_effective_app(params);
    let target_app = eff_app_owned.as_deref();
    let family = lookup_cua_action(action).map(|s| s.family);
    match family {
        Some(CuaActionFamily::Observation) => exec_observation(ctx, action, params, target_app, was_explicit_app),
        Some(CuaActionFamily::WindowControl) => exec_window_control(ctx, action, params, target_app),
        Some(CuaActionFamily::Pointer) => exec_pointer(ctx, action, params, target_app),
        Some(CuaActionFamily::CanvasStroke) => exec_canvas_stroke(ctx, action, params, target_app),
        Some(CuaActionFamily::KeyboardClipboard) => exec_keyboard_clipboard(ctx, action, params, target_app),
        Some(CuaActionFamily::CompositeBatch) => exec_composite_batch(ctx, action, params, target_app, cancel),
        Some(CuaActionFamily::LocalGovernance) => exec_local_or_permissions(action, params),
        None => Err(format!("os_native_desktop_unsupported: action '{action}' is not supported by OsNativeDesktopBridge")),
    }
}

fn exec_observation(
    ctx: &MacosDriverContext<'_>,
    action: &str,
    params: &Value,
    target_app: Option<&str>,
    was_explicit_app: bool,
) -> Result<(Value, Option<String>, Option<String>), String> {
    let win_title_param = params.get("window_title").or_else(|| params.get("windowTitle")).and_then(Value::as_str).filter(|s| !s.is_empty());
    let explicit_wid = parse_window_id(params);
    match action {
        "capture" | "capture_frame" | "screenshot" => {
            let full_screen = params.get("full_screen").or_else(|| params.get("fullScreen")).and_then(Value::as_bool).unwrap_or(false)
                || params.get("capture_scope").or_else(|| params.get("captureScope")).and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("full_screen"));
            let shot = if full_screen {
                capture_macos_screen(ctx.media_dir).or_else(|e| {
                    if let Some(ref media) = ctx.media {
                        media.capture_screenshot(1280, 800, 75, 0).map(|art| json!({ "artifact": art, "captureBackend": "ffmpeg" }))
                    } else {
                        Err(e)
                    }
                })?
            } else if was_explicit_app || explicit_wid.is_some() || win_title_param.is_some() {
                capture_macos_window_isolated(ctx.media_dir, target_app, win_title_param, explicit_wid)?
            } else if let Some(sticky) = target_app {
                capture_macos_window_isolated(ctx.media_dir, Some(sticky), None, None)
                    .or_else(|_| capture_macos_window_isolated(ctx.media_dir, None, None, None))
                    .or_else(|_| capture_macos_screen(ctx.media_dir))?
            } else {
                capture_macos_window_isolated(ctx.media_dir, None, None, None)
                    .or_else(|_| capture_macos_screen(ctx.media_dir))?
            };
            let obs_app_hint = shot.get("ownerApp").and_then(Value::as_str).or(target_app);
            let want_som = params.get("mode").and_then(Value::as_str).is_some_and(|m| matches!(m.trim().to_ascii_lowercase().as_str(), "som" | "ax"))
                || params.get("include_elements").or_else(|| params.get("includeElements")).and_then(Value::as_bool).unwrap_or(false);
            let need_ax_obs = want_som || shot.get("captureScope").and_then(Value::as_str) != Some("window_isolated");
            let obs = if need_ax_obs {
                observe_macos_desktop(obs_app_hint, 64).unwrap_or_else(|_| json!({ "app": obs_app_hint.unwrap_or("Desktop"), "windows": [], "elements": [] }))
            } else {
                json!({
                    "app": obs_app_hint.unwrap_or("Desktop"),
                    "windows": [{ "title": shot.get("windowTitle").cloned().unwrap_or_else(|| json!("")), "bounds": shot.get("windowBounds").cloned().unwrap_or(Value::Null) }],
                    "elements": [],
                    "accessibilityGranted": true
                })
            };
            let app_name = shot.get("ownerApp").and_then(Value::as_str).or_else(|| obs.get("app").and_then(Value::as_str)).map(str::to_string);
            let win_title = shot.get("windowTitle").and_then(Value::as_str).filter(|s| !s.is_empty()).or_else(|| obs.pointer("/windows/0/title").and_then(Value::as_str)).map(str::to_string);
            Ok((json!({
                "backend": "macos_os_native",
                "screenshot": shot,
                "app": app_name,
                "windowTitle": win_title,
                "windowBounds": shot.get("windowBounds").cloned().unwrap_or(Value::Null),
                "captureScope": shot.get("captureScope").cloned().unwrap_or_else(|| json!("full_screen")),
                "windows": obs["windows"],
                "setOfMarks": obs["elements"],
                "accessibilityGranted": obs["accessibilityGranted"],
                "capabilities": (ctx.capabilities_probe)()
            }), app_name, win_title))
        }
        "observe" | "env_observe" | "list_elements" | "elements" | "som" | "snapshot" | "ax_query" | "find_elements" | "query_elements" => {
            let max_el = params.get("max_elements").and_then(Value::as_u64).unwrap_or(64) as usize;
            let obs = observe_macos_desktop(target_app, max_el)?;
            let app_name = obs.get("app").and_then(Value::as_str).map(str::to_string);
            let win_title = obs.pointer("/windows/0/title").and_then(Value::as_str).map(str::to_string);
            let (active_focus, focus_trap) = extract_focus_and_trap_from_snapshot(&obs, true);
            let trapped = focus_trap.as_ref().is_some_and(|t| t.active);
            publish_cua_presence_event(CuaPresenceUpdate {
                phase: if trapped { "focus_trapped".into() } else { "observing".into() },
                target_app: app_name.clone().unwrap_or_else(|| "Desktop".into()),
                target_window: win_title.clone().unwrap_or_default(),
                action_kind: "observe".into(),
                action_title: if let Some(ft) = focus_trap.as_ref().filter(|t| t.active) {
                    format!("Focus trap: {} ({})", ft.label, ft.kind.as_str())
                } else {
                    format!("Observing {}", app_name.as_deref().unwrap_or("Desktop"))
                },
                action_detail: win_title.clone().unwrap_or_default(),
                cursor_mode: Some(if trapped { SimulatedCursorMode::Trapped } else { SimulatedCursorMode::Observing }),
                active_focus,
                focus_trap,
                is_synthetic_input: false,
                record_step: false,
                ..Default::default()
            });
            Ok((json!({
                "backend": "macos_os_native",
                "app": app_name,
                "windows": obs["windows"],
                "setOfMarks": obs["elements"],
                "elements": obs["elements"],
                "accessibilityGranted": obs["accessibilityGranted"],
                "axError": obs["axError"],
            }), app_name, win_title))
        }
        "list_windows" | "list_apps" | "windows" | "apps" => {
            let fast = list_macos_windows_fast();
            let list = if fast["apps"].as_array().is_some_and(|a| !a.is_empty()) { fast } else { list_macos_windows()? };
            Ok((json!({ "backend": "macos_os_native", "apps": list["apps"] }), None, None))
        }
        "capabilities" => Ok(((ctx.capabilities_probe)(), None, None)),
        _ => Err(format!("os_native_desktop_unsupported: observation action '{action}' is not supported by OsNativeDesktopBridge")),
    }
}

fn exec_window_control(
    _ctx: &MacosDriverContext<'_>,
    action: &str,
    params: &Value,
    target_app: Option<&str>,
) -> Result<(Value, Option<String>, Option<String>), String> {
    match action {
        "focus_app" | "focus_window" | "activate" => {
            let app = target_app.ok_or("Missing 'app' parameter for focus_app")?;
            let win_title_param = params.get("window_title").or_else(|| params.get("windowTitle")).and_then(Value::as_str).filter(|s| !s.is_empty());
            let explicit_wid = parse_window_id(params);
            if let Some(win) = resolve_macos_target_window(Some(app), win_title_param, explicit_wid) {
                if activate_macos_pid_verified(win.owner_pid, 600).is_ok() {
                    return Ok((json!({ "ok": true, "activatedApp": win.owner_name, "pid": win.owner_pid, "windowId": win.window_id }), Some(win.owner_name), Some(win.title)));
                }
            }
            let res = focus_macos_app(app)?;
            Ok((res, Some(app.to_string()), None))
        }
        _ => Err(format!("os_native_desktop_unsupported: window action '{action}' is not supported by OsNativeDesktopBridge")),
    }
}

fn exec_pointer(
    ctx: &MacosDriverContext<'_>,
    action: &str,
    params: &Value,
    target_app: Option<&str>,
) -> Result<(Value, Option<String>, Option<String>), String> {
    if let Some(app) = target_app { ctx.ensure_target_frontmost(app); }
    let origin = ctx.resolve_window_origin(target_app, params)?;
    let (rx, ry, resolved_bounds, resolved_label) = resolve_macos_coords_and_bounds(params)?;
    let (x, y) = if let Some((ox, oy)) = origin { (rx + ox, ry + oy) } else { (rx, ry) };
    let clicks = params.get("click_count").and_then(Value::as_u64).unwrap_or(match action { "double_click" => 2, "triple_click" => 3, _ => 1 }) as u32;
    let dx = params.get("delta_x").and_then(Value::as_i64).unwrap_or(0);
    let dy = params.get("delta_y").and_then(Value::as_i64).unwrap_or(0);
    let mods = parse_action_modifiers(params)?;
    let lbl = resolved_label.as_deref().filter(|s| !s.is_empty()).or_else(|| params.get("label").and_then(Value::as_str)).unwrap_or("");
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: if action == "scroll" { "scrolling".into() } else if matches!(action, "hover" | "move") { "hovering".into() } else { "acting".into() },
        target_app: target_app.unwrap_or("Desktop").to_string(),
        action_kind: if action == "scroll" { if dy >= 0 { "scroll_down".into() } else { "scroll_up".into() } } else { action.to_string() },
        action_title: if lbl.is_empty() { format!("{} ({:.0}, {:.0})", action.replace('_', " "), x, y) } else { format!("{} '{lbl}'", action.replace('_', " ")) },
        cursor_point: Some([x, y]),
        target_bounds: resolved_bounds,
        is_synthetic_input: true,
        record_step: true,
        ..Default::default()
    });
    let res = dispatch_macos_mouse_with_modifiers(action, x, y, clicks, dx, dy, mods)?;
    Ok((res, target_app.map(str::to_string), None))
}

fn exec_canvas_stroke(
    ctx: &MacosDriverContext<'_>,
    action: &str,
    params: &Value,
    target_app: Option<&str>,
) -> Result<(Value, Option<String>, Option<String>), String> {
    if let Some(app) = target_app { ctx.ensure_target_frontmost(app); }
    let origin = ctx.resolve_window_origin(target_app, params)?;
    let mods = parse_action_modifiers(params)?;
    match action {
        "drag" => {
            let (fx, fy, tx, ty) = parse_drag_endpoints(params, origin)?;
            let steps = params.get("steps").and_then(Value::as_u64).map(|n| n as usize);
            let res = dispatch_macos_drag(fx, fy, tx, ty, steps, mods)?;
            Ok((res, target_app.map(str::to_string), None))
        }
        "draw_strokes" | "stroke_path" => {
            let strokes = parse_canvas_strokes(params)?;
            let delay_ms = params.get("step_delay_ms").or_else(|| params.get("stepDelayMs")).and_then(Value::as_u64).unwrap_or(3);
            let step_px = params.get("max_step_px").or_else(|| params.get("maxStepPx")).and_then(Value::as_f64).unwrap_or(8.0);
            let res = dispatch_macos_draw_strokes_native(&strokes, delay_ms, step_px, mods, origin)?;
            Ok((res, target_app.map(str::to_string), None))
        }
        _ => Err(format!("os_native_desktop_unsupported: canvas action '{action}'")),
    }
}

fn exec_keyboard_clipboard(
    ctx: &MacosDriverContext<'_>,
    action: &str,
    params: &Value,
    target_app: Option<&str>,
) -> Result<(Value, Option<String>, Option<String>), String> {
    match action {
        "clipboard_read" | "get_clipboard" => Ok((macos_clipboard_read()?, None, None)),
        "clipboard_write" => {
            let text = params.get("text").or_else(|| params.get("value")).and_then(Value::as_str).unwrap_or("");
            Ok((macos_clipboard_write(text)?, None, None))
        }
        "type" | "set_value" | "fill" | "key" | "press" | "keypress" | "hotkey" => {
            if let Some(app) = target_app { ctx.ensure_target_frontmost(app); }
            let text = params.get("text").or_else(|| params.get("value")).and_then(Value::as_str);
            let keys = params.get("keys").or_else(|| params.get("key")).and_then(Value::as_str);
            let res = dispatch_macos_keyboard(action, text, keys)?;
            Ok((res, target_app.map(str::to_string), None))
        }
        _ => Err(format!("os_native_desktop_unsupported: keyboard action '{action}'")),
    }
}

fn exec_composite_batch(
    ctx: &MacosDriverContext<'_>,
    action: &str,
    params: &Value,
    target_app: Option<&str>,
    cancel: Option<&CancellationToken>,
) -> Result<(Value, Option<String>, Option<String>), String> {
    if matches!(action, "wait" | "sleep") {
        let ms = params.get("ms").or_else(|| params.get("duration_ms")).or_else(|| params.get("amount")).and_then(Value::as_u64).unwrap_or(250).clamp(10, 10_000);
        let mut rem = ms;
        while rem > 0 {
            if cancel.is_some_and(CancellationToken::is_cancelled) { return Err("os_native_desktop_cancelled".into()); }
            if let Some(reason) = is_external_human_override_active() { return Err(format!("human_has_control: Human Override is active ({reason}).")); }
            let slice = rem.min(50);
            std::thread::sleep(std::time::Duration::from_millis(slice));
            rem -= slice;
        }
        return Ok((json!({ "ok": true, "action": "wait", "sleptMs": ms }), target_app.map(str::to_string), None));
    }
    let steps = params.get("actions").or_else(|| params.get("steps")).and_then(Value::as_array)
        .ok_or("execute_batch requires non-empty 'actions' array")?;
    if steps.is_empty() || steps.len() > MAX_CUA_BATCH_STEPS {
        return Err(format!("execute_batch requires 1..={MAX_CUA_BATCH_STEPS} sub-actions (got {})", steps.len()));
    }
    if let Some(app) = target_app { ctx.ensure_target_frontmost(app); }
    let inherit_rel = params.get("relative_to_window").or_else(|| params.get("relativeToWindow")).and_then(Value::as_bool).unwrap_or(false);
    let inherit_wid = parse_window_id(params);
    let inherit_title = params.get("window_title").or_else(|| params.get("windowTitle")).and_then(Value::as_str).map(str::to_string);
    let mut results = Vec::with_capacity(steps.len());
    for (idx, step) in steps.iter().enumerate() {
        if cancel.is_some_and(CancellationToken::is_cancelled) { return Err("os_native_desktop_cancelled".into()); }
        if let Some(reason) = is_external_human_override_active() { return Err(format!("human_has_control: Human Override is active ({reason}).")); }
        let mut sub = step.clone();
        if let Some(obj) = sub.as_object_mut() {
            if !obj.contains_key("app") { if let Some(app) = target_app { obj.insert("app".into(), json!(app)); } }
            if inherit_rel && !obj.contains_key("relative_to_window") && !obj.contains_key("relativeToWindow") {
                obj.insert("relative_to_window".into(), json!(true));
            }
            if let Some(wid) = inherit_wid {
                if !obj.contains_key("window_id") && !obj.contains_key("windowId") {
                    obj.insert("window_id".into(), json!(wid));
                }
            }
            if let Some(ref title) = inherit_title {
                if !obj.contains_key("window_title") && !obj.contains_key("windowTitle") {
                    obj.insert("window_title".into(), json!(title));
                }
            }
        }
        let sub_act = sub.get("action").or_else(|| sub.get("type")).and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
        if sub_act.is_empty() || matches!(sub_act.as_str(), "execute_batch" | "batch") {
            return Err(format!("execute_batch step #{idx}: invalid or nested batch action '{sub_act}'"));
        }
        let (step_res, _, _) = route_macos_desktop_action(ctx, &sub_act, &sub, cancel)
            .map_err(|e| format!("execute_batch step #{idx} ('{sub_act}') failed: {e}"))?;
        results.push(json!({ "step": idx, "action": sub_act, "result": step_res }));
    }
    let screenshot_after = params.get("screenshot_after").or_else(|| params.get("screenshotAfter")).and_then(Value::as_bool).unwrap_or(false);
    let final_shot = if screenshot_after {
        let mut sp = json!({});
        if let Some(app) = target_app { sp["app"] = json!(app); }
        route_macos_desktop_action(ctx, "screenshot", &sp, cancel).ok().map(|(v, _, _)| v)
    } else {
        None
    };
    Ok((json!({
        "ok": true,
        "action": "execute_batch",
        "completedSteps": results.len(),
        "steps": results,
        "postScreenshot": final_shot,
        "backend": "macos_os_native_batch"
    }), target_app.map(str::to_string), None))
}

fn exec_local_or_permissions(action: &str, params: &Value) -> Result<(Value, Option<String>, Option<String>), String> {
    if action == "request_permissions" {
        let kind = params.get("permission").or_else(|| params.get("kind")).and_then(Value::as_str).unwrap_or("accessibility");
        let open_settings = params.get("open_settings").or_else(|| params.get("openSettings")).and_then(Value::as_bool).unwrap_or(true);
        return Ok((request_macos_tcc_opt_in(kind, open_settings), None, None));
    }
    Err(format!("os_native_desktop_unsupported: action '{action}' is not supported by OsNativeDesktopBridge"))
}

fn parse_window_id(params: &Value) -> Option<u32> {
    params
        .get("window_id")
        .or_else(|| params.get("windowId"))
        .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
        .and_then(|n| u32::try_from(n).ok())
}

fn parse_point_value(v: &Value) -> Option<(f64, f64)> {
    if let Some(arr) = v.as_array() {
        if arr.len() >= 2 { return Some((arr[0].as_f64()?, arr[1].as_f64()?)); }
    }
    if let Some(obj) = v.as_object() {
        return Some((obj.get("x")?.as_f64()?, obj.get("y")?.as_f64()?));
    }
    None
}

pub(crate) fn parse_drag_endpoints(params: &Value, origin: Option<(f64, f64)>) -> Result<(f64, f64, f64, f64), String> {
    let from = params.get("from").and_then(parse_point_value).or_else(|| {
        Some((params.get("from_x").or_else(|| params.get("x"))?.as_f64()?, params.get("from_y").or_else(|| params.get("y"))?.as_f64()?))
    }).ok_or("drag requires 'from: [x, y]' (or from_x/from_y)")?;
    let to = params.get("to").and_then(parse_point_value).or_else(|| {
        Some((
            params.get("to_x").or_else(|| params.get("end_x")).or_else(|| params.get("endX"))?.as_f64()?,
            params.get("to_y").or_else(|| params.get("end_y")).or_else(|| params.get("endY"))?.as_f64()?,
        ))
    }).ok_or("drag requires 'to: [x, y]' (or to_x/to_y)")?;
    let (ox, oy) = origin.unwrap_or((0.0, 0.0));
    Ok((from.0 + ox, from.1 + oy, to.0 + ox, to.1 + oy))
}

pub(crate) fn parse_canvas_strokes(params: &Value) -> Result<Vec<Vec<(f64, f64)>>, String> {
    if let Some(arr) = params.get("strokes").and_then(Value::as_array) {
        let mut out = Vec::with_capacity(arr.len());
        for (i, stroke) in arr.iter().enumerate() {
            let pts_arr = stroke.as_array().or_else(|| stroke.get("points").and_then(Value::as_array))
                .ok_or_else(|| format!("strokes[{i}] must be an array of [x, y] points"))?;
            let mut poly = Vec::with_capacity(pts_arr.len());
            for pt in pts_arr {
                poly.push(parse_point_value(pt).ok_or_else(|| format!("strokes[{i}] contains invalid [x, y] point"))?);
            }
            out.push(poly);
        }
        return Ok(out);
    }
    if let Some(pts_arr) = params.get("points").or_else(|| params.get("path")).and_then(Value::as_array) {
        let mut poly = Vec::with_capacity(pts_arr.len());
        for pt in pts_arr {
            poly.push(parse_point_value(pt).ok_or("points contains invalid [x, y] point")?);
        }
        return Ok(vec![poly]);
    }
    Err("draw_strokes requires 'strokes: [[[x,y], ...], ...]' or 'points: [[x,y], ...]'".into())
}

type ResolvedCoordsAndBounds = (f64, f64, Option<[f64; 4]>, Option<String>);

fn resolve_macos_coords_and_bounds(params: &Value) -> Result<ResolvedCoordsAndBounds, String> {
    if let (Some(x), Some(y)) = (params.get("x").and_then(Value::as_f64), params.get("y").and_then(Value::as_f64)) {
        return Ok((x, y, None, None));
    }
    if let Some(som_id) = params.get("som_id").or_else(|| params.get("somId")).and_then(Value::as_u64) {
        let app = params.get("app").and_then(Value::as_str);
        let obs = observe_macos_desktop(app, 80)?;
        if let Some(el) = obs.get("elements").and_then(Value::as_array).and_then(|arr| arr.iter().find(|e| e.get("somId").and_then(Value::as_u64) == Some(som_id))) {
            let cx = el.pointer("/center/0").and_then(Value::as_f64).unwrap_or(0.0);
            let cy = el.pointer("/center/1").and_then(Value::as_f64).unwrap_or(0.0);
            let bounds = el.get("bounds").and_then(Value::as_array).filter(|b| b.len() >= 4).map(|b| [
                b[0].as_f64().unwrap_or(0.0), b[1].as_f64().unwrap_or(0.0),
                b[2].as_f64().unwrap_or(0.0), b[3].as_f64().unwrap_or(0.0),
            ]);
            let lbl = el.get("label").and_then(Value::as_str).map(str::to_string);
            return Ok((cx, cy, bounds, lbl));
        }
        return Err(format!("Accessibility som_id {som_id} not found on active window"));
    }
    Err("Specify (x, y) coordinates or som_id for native macOS mouse action".to_string())
}
