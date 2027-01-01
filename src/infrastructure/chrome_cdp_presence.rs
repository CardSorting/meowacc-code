// [LAYER: INFRASTRUCTURE]
//! Screen-projected simulated cursor, active keyboard focus ring, and WAI-ARIA focus-trap
//! live-presence publishers for [`chrome_cdp_bridge`](crate::infrastructure::chrome_cdp_bridge).

use crate::infrastructure::cua_live_presence::{publish_cua_presence_event, CuaPresenceUpdate};
use crate::plumbing::cua_focus_trap::{extract_focus_and_trap_from_snapshot, SimulatedCursorMode};
use crate::plumbing::vision_and_dom::redact_cdp_url;
use serde_json::Value;

fn rect4(v: Option<&Value>) -> Option<[f64; 4]> {
    let arr = v?.as_array()?;
    if arr.len() < 4 {
        return None;
    }
    let r = [
        arr[0].as_f64()?,
        arr[1].as_f64()?,
        arr[2].as_f64()?,
        arr[3].as_f64()?,
    ];
    (r.iter().all(|n| n.is_finite()) && r[2] >= 2.0 && r[3] >= 2.0).then_some(r)
}

/// Emits live simulated-cursor + target-bounds presence AFTER CDP target resolution so
/// `som_id` / `selector` / `label` clicks display exact global macOS screen coordinates!
pub(crate) fn publish_cdp_resolved_action_presence(
    action: &str,
    args: &Value,
    resolved_meta: &Value,
    viewport_x: f64,
    viewport_y: f64,
) {
    let is_blind = args
        .get("blindKeychainFill")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let label = resolved_meta
        .get("label")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| args.get("label").or_else(|| args.get("selector")).and_then(Value::as_str))
        .unwrap_or("");
    let role = resolved_meta
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("");
    let sx = resolved_meta
        .get("screenX")
        .and_then(Value::as_f64)
        .unwrap_or(viewport_x);
    let sy = resolved_meta
        .get("screenY")
        .and_then(Value::as_f64)
        .unwrap_or(viewport_y);
    let tgt_bounds = rect4(resolved_meta.get("screenBounds")).or_else(|| rect4(resolved_meta.get("bounds")));
    let win_bounds = rect4(resolved_meta.get("windowScreenBounds"));
    let phase = if matches!(action, "fill" | "type") {
        "typing"
    } else if action == "hover" {
        "hovering"
    } else {
        "acting"
    };
    let action_title = if is_blind {
        if label.is_empty() {
            "Blind keychain fill (redacted)".to_string()
        } else {
            format!("Blind keychain fill '{label}'")
        }
    } else if label.is_empty() {
        format!("Chrome · {} ({:.0}, {:.0})", action.replace('_', " "), sx, sy)
    } else {
        format!("{} '{label}'", action.replace('_', " "))
    };
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: phase.to_string(),
        target_app: "Google Chrome".to_string(),
        target_window: String::new(),
        target_window_bounds: win_bounds,
        action_kind: action.to_string(),
        action_title,
        action_detail: if is_blind {
            "Zero-plaintext keychain lease".to_string()
        } else {
            role.to_string()
        },
        cursor_point: (sx.is_finite() && sy.is_finite() && (sx > 0.0 || sy > 0.0)).then_some([sx, sy]),
        cursor_mode: Some(SimulatedCursorMode::from_action_kind(action, phase)),
        target_bounds: tgt_bounds,
        is_synthetic_input: true,
        record_step: true,
        ..Default::default()
    });
}

/// Emits live presence for non-element CDP actions (navigate, scroll, upload, press, select_option).
pub(crate) fn publish_cdp_generic_action_presence(action: &str, args: &Value) {
    let lbl = args.get("label").or_else(|| args.get("selector")).and_then(Value::as_str).unwrap_or("");
    let cx = args.get("x").and_then(Value::as_f64);
    let cy = args.get("y").and_then(Value::as_f64);
    let phase = if matches!(action, "press" | "key") { "typing" } else if action == "scroll" { "scrolling" } else if action == "upload_file" { "uploading" } else if matches!(action, "navigate" | "goto" | "open") { "navigating" } else { "acting" };
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: phase.to_string(),
        target_app: "Google Chrome".into(),
        action_kind: action.to_string(),
        action_title: if lbl.is_empty() { format!("Chrome · {}", action.replace('_', " ")) } else { format!("{} '{lbl}'", action.replace('_', " ")) },
        action_detail: args.get("url").or_else(|| args.get("file_path")).and_then(Value::as_str).map(redact_cdp_url).unwrap_or_default(),
        cursor_point: cx.zip(cy).map(|(x, y)| [x, y]),
        is_synthetic_input: true,
        record_step: true,
        ..Default::default()
    });
}

/// Emits live active keyboard focus ring & WAI-ARIA focus-trap telemetry from any CDP DOM snapshot.
pub(crate) fn publish_cdp_snapshot_focus_presence(snap: &Value, record_step: bool) {
    let (active_focus, focus_trap) = extract_focus_and_trap_from_snapshot(snap, false);
    let title = snap.get("title").and_then(Value::as_str).unwrap_or("");
    let url = snap.get("url").and_then(Value::as_str).unwrap_or("");
    let count = snap.get("interactiveCount").and_then(Value::as_u64).unwrap_or(0);
    let win_bounds = rect4(snap.get("windowScreenBounds"));
    let trapped = focus_trap.as_ref().is_some_and(|t| t.active);
    let action_title = if let Some(ft) = focus_trap.as_ref().filter(|t| t.active) {
        format!("Focus trap: {} ({})", ft.label, ft.kind.as_str())
    } else {
        format!("Observing {count} controls on page")
    };
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: if trapped { "focus_trapped".into() } else { "observing".into() },
        target_app: "Google Chrome".into(),
        target_window: title.to_string(),
        target_window_bounds: win_bounds,
        action_kind: "snapshot".into(),
        action_title,
        action_detail: if title.is_empty() { redact_cdp_url(url) } else { title.to_string() },
        cursor_mode: Some(if trapped {
            SimulatedCursorMode::Trapped
        } else {
            SimulatedCursorMode::Observing
        }),
        active_focus,
        focus_trap,
        is_synthetic_input: false,
        record_step,
        ..Default::default()
    });
}
