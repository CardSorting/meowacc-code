// [LAYER: INFRASTRUCTURE]
//! Zero-popup Tier-2 macOS Chrome automation fallback (`macos_chrome_applescript+ax`).
//!
//! Enforces deadline-bounded subprocesses, cancellation/human-override awareness, and deterministic
//! adaptive post-action outcome verification (`transitionVerdict` + `efficiency`) across every action.

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_input::resolve_tab_target_for_navigation;
use crate::infrastructure::chrome_macos_a11y::execute_macos_a11y_action;
use crate::infrastructure::chrome_macos_fallback_actions::{exec_tier2_click_or_hover, exec_tier2_drag, exec_tier2_fill_or_type, exec_tier2_history, exec_tier2_navigate, exec_tier2_press, exec_tier2_scroll, exec_tier2_select_option, exec_tier2_upload_file, exec_tier2_wait_for};
use crate::infrastructure::chrome_macos_fallback_helpers::{build_ax_snapshot_payload, invalidate_snapshot_cache, list_chrome_tabs_osascript, OSASCRIPT_TIMEOUT};
use crate::infrastructure::macos_desktop_ops::{capture_macos_region, dispatch_macos_keyboard, ensure_macos_app_frontmost, observe_chrome_web_area};
use crate::infrastructure::macos_subprocess_guard::run_command_bounded;
use crate::infrastructure::macos_window_capture::capture_macos_window_isolated;
use crate::plumbing::cdp_gate_policy::{classify_tier2_cdp_diagnostic, Tier2CdpDiagnostic};
use crate::plumbing::vision_and_dom::{redact_cdp_url, validate_navigation_url};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

fn activate_chrome_tab_osascript(wi: u64, ti: u64, cancel: Option<&CancellationToken>) {
    let sw = format!(r#"tell application "Google Chrome" to set active tab index of window {wi} to {ti}"#);
    let mut cmd = Command::new("osascript");
    cmd.args(["-e", &sw]);
    let _ = run_command_bounded(&mut cmd, None, OSASCRIPT_TIMEOUT, cancel, false);
}

fn attach_tier2_diag(val: &mut Value, diag: &Tier2CdpDiagnostic) {
    if let Some(o) = val.as_object_mut() {
        o.insert("cdpHardLocked".into(), json!(diag.hard_locked));
        o.insert("approvalKeeperActive".into(), json!(diag.keeper_active));
        o.insert("cdpModalOpenNow".into(), json!(diag.modal_open_now));
        o.insert("cdpReconnectAvailable".into(), json!(diag.reconnect_available));
        if let Some(h) = diag.recovery_hint {
            o.insert("cdpRecoveryHint".into(), json!(h));
        }
    }
}

fn exec_tier2_tab_action(
    action: &str,
    args: &Value,
    diag: &Tier2CdpDiagnostic,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    match action {
        "next_tab" | "prev_tab" | "previous_tab" | "last_tab" | "switch_tab_index" | "switch_tab_by_query" => {
            let tabs = list_chrome_tabs_osascript(cancel)?;
            let (tid, title, url) = resolve_tab_target_for_navigation(&tabs, action, args)?;
            if let Some(hit) = tabs.iter().find(|t| t["targetId"].as_str() == Some(tid.as_str())) {
                activate_chrome_tab_osascript(
                    hit["windowIndex"].as_u64().unwrap_or(1),
                    hit["tabIndex"].as_u64().unwrap_or(1),
                    cancel,
                );
            }
            let _ = ensure_macos_app_frontmost("Google Chrome");
            invalidate_snapshot_cache();
            Ok(json!({
                "backend": "macos_chrome_applescript+ax", "action": action, "ok": true,
                "targetId": tid, "title": title, "url": url, "tabCount": tabs.len()
            }))
        }
        "new_tab" | "reopen_closed_tab" => {
            if action == "new_tab" {
                let want_url = args.get("url").and_then(Value::as_str).unwrap_or("").trim();
                let force_new = args.get("force_new_tab").or_else(|| args.get("forceNewTab")).and_then(Value::as_bool).unwrap_or(false);
                if !want_url.is_empty() && !force_new {
                    let want_canon = crate::plumbing::cdp_session_state::canonical_match_url(want_url);
                    if let Ok(tabs) = list_chrome_tabs_osascript(cancel) {
                        if let Some(hit) = tabs.iter().find(|t| {
                            crate::plumbing::cdp_session_state::canonical_match_url(t["url"].as_str().unwrap_or("")) == want_canon
                        }) {
                            activate_chrome_tab_osascript(
                                hit["windowIndex"].as_u64().unwrap_or(1),
                                hit["tabIndex"].as_u64().unwrap_or(1),
                                cancel,
                            );
                            let _ = ensure_macos_app_frontmost("Google Chrome");
                            invalidate_snapshot_cache();
                            return Ok(json!({ "backend": "macos_chrome_applescript+ax", "action": "new_tab", "ok": true, "reusedExistingTab": true, "targetId": hit["targetId"], "url": hit["url"] }));
                        }
                    }
                }
            }
            let _ = ensure_macos_app_frontmost("Google Chrome");
            let chord = if action == "new_tab" { "Cmd+t" } else { "Cmd+Shift+t" };
            let _ = dispatch_macos_keyboard("press", None, Some(chord))?;
            invalidate_snapshot_cache();
            Ok(json!({ "backend": "macos_chrome_applescript+ax", "action": action, "ok": true, "reusedExistingTab": false }))
        }
        _ => {
            let tabs = list_chrome_tabs_osascript(cancel)?;
            let url_h = args.get("url_contains").or_else(|| args.get("urlContains")).and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            let title_h = args.get("title_contains").or_else(|| args.get("titleContains")).and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            let tid_h = args.get("target_id").or_else(|| args.get("targetId")).and_then(Value::as_str).unwrap_or("");
            if let Some(hit) = tabs.iter().find(|t| {
                (!tid_h.is_empty() && t["targetId"].as_str() == Some(tid_h))
                    || (!url_h.is_empty() && t["url"].as_str().unwrap_or("").to_ascii_lowercase().contains(&url_h))
                    || (!title_h.is_empty() && t["title"].as_str().unwrap_or("").to_ascii_lowercase().contains(&title_h))
            }) {
                activate_chrome_tab_osascript(
                    hit["windowIndex"].as_u64().unwrap_or(1),
                    hit["tabIndex"].as_u64().unwrap_or(1),
                    cancel,
                );
            }
            let _ = ensure_macos_app_frontmost("Google Chrome");
            let max_el = args.get("max_elements").and_then(Value::as_u64).unwrap_or(96) as usize;
            let mut snap = build_ax_snapshot_payload(max_el, diag.approval_pending, cancel);
            attach_tier2_diag(&mut snap, diag);
            Ok(snap)
        }
    }
}

/// Executes a Tier-2 zero-popup macOS Chrome action with workspace-confined upload validation,
/// deadline-bounded subprocesses, and adaptive closed-loop outcome verification.
pub(crate) fn execute_macos_chrome_fallback<F>(
    media_dir: &Path,
    action: &str,
    args: &Value,
    cdp_err: &str,
    cancel: Option<&CancellationToken>,
    validate_upload: F,
) -> Result<Value, String>
where
    F: Fn(&str) -> Result<PathBuf, String>,
{
    let diag = classify_tier2_cdp_diagnostic(cdp_err);
    match action {
        "status" | "probe" | "tabs" | "list_tabs" => {
            let tabs = list_chrome_tabs_osascript(cancel)?;
            Ok(json!({
                "backend": "macos_chrome_applescript+ax",
                "connected": true,
                "cdpHardLocked": diag.hard_locked,
                "approvalKeeperActive": diag.keeper_active,
                "cdpModalOpenNow": diag.modal_open_now,
                "cdpReconnectAvailable": diag.reconnect_available,
                "cdpApprovalPending": diag.approval_pending,
                "cdpDiagnostic": cdp_err,
                "cdpRecoveryHint": diag.recovery_hint,
                "backendCapabilities": { "domFill": false, "shadowDom": false, "fileUpload": if diag.approval_pending { "blocked_until_cdp_approved" } else { "native_dialog" }, "reactInputs": "best_effort_ax" },
                "tabCount": tabs.len(),
                "tabs": tabs
            }))
        }
        "next_tab" | "prev_tab" | "previous_tab" | "last_tab" | "switch_tab_index"
        | "switch_tab_by_query" | "new_tab" | "reopen_closed_tab" | "attach" | "select_tab" => {
            exec_tier2_tab_action(action, args, &diag, cancel)
        }
        "snapshot" | "dom" | "observe" | "get_text" => {
            let max_el = args.get("max_elements").and_then(Value::as_u64).unwrap_or(96) as usize;
            let mut snap = build_ax_snapshot_payload(max_el, diag.approval_pending, cancel);
            attach_tier2_diag(&mut snap, &diag);
            Ok(snap)
        }
        "a11y_tree" | "a11y_snapshot" | "accessibility_tree" | "a11y_diff" | "a11y_audit"
        | "a11y_query" | "find_by_role" | "landmarks" | "jump_landmark" => {
            let mut res = execute_macos_a11y_action(action, args, diag.approval_pending, cancel)?;
            attach_tier2_diag(&mut res, &diag);
            Ok(res)
        }
        "screenshot" => {
            let mut shot = capture_macos_window_isolated(media_dir, Some("Google Chrome"), None, None).or_else(|_| {
                let _ = ensure_macos_app_frontmost("Google Chrome");
                let ax = observe_chrome_web_area(8).unwrap_or_else(|_| json!({ "windowBounds": [0, 0, 0, 0] }));
                let b = ax.get("windowBounds").and_then(Value::as_array);
                let (x, y, w, h) = b
                    .filter(|a| a.len() >= 4)
                    .map(|a| (a[0].as_i64().unwrap_or(0), a[1].as_i64().unwrap_or(0), a[2].as_i64().unwrap_or(0), a[3].as_i64().unwrap_or(0)))
                    .unwrap_or((0, 0, 0, 0));
                capture_macos_region(media_dir, x, y, w, h)
            })?;
            if let Some(o) = shot.as_object_mut() {
                o.insert("backend".into(), json!("macos_chrome_applescript+ax+screencapture"));
                o.insert("cdpApprovalPending".into(), json!(diag.approval_pending));
                o.insert("cdpModalOpenNow".into(), json!(diag.modal_open_now));
                o.insert("cdpReconnectAvailable".into(), json!(diag.reconnect_available));
            }
            Ok(shot)
        }
        "navigate" | "goto" | "open" => exec_tier2_navigate(action, args, diag.approval_pending, cancel),
        "back" | "forward" | "reload" => exec_tier2_history(action, diag.approval_pending, cancel),
        "click" | "double_click" | "triple_click" | "right_click" | "middle_click" | "hover" => {
            exec_tier2_click_or_hover(action, args, diag.approval_pending, cancel)
        }
        "drag" => exec_tier2_drag(args, cancel),
        "fill" | "type" => exec_tier2_fill_or_type(action, args, cancel),
        "select_option" => exec_tier2_select_option(args, cancel),
        "press" | "key" => exec_tier2_press(args, cancel),
        "scroll" => exec_tier2_scroll(args, cancel),
        "upload_file" => exec_tier2_upload_file(args, diag.approval_pending, cancel, validate_upload),
        "wait_for" => exec_tier2_wait_for(args, cancel),
        "validate_url" => {
            let url = args.get("url").and_then(Value::as_str).unwrap_or("");
            match validate_navigation_url(url) {
                Ok(clean) => Ok(json!({ "backend": "macos_chrome_applescript+ax", "valid": true, "url": redact_cdp_url(&clean) })),
                Err(reason) => Ok(json!({ "backend": "macos_chrome_applescript+ax", "valid": false, "reason": reason })),
            }
        }
        _ => Err(format!("{cdp_err} (action '{action}' requires approved CDP)")),
    }
}
