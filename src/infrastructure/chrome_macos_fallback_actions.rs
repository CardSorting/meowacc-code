// [LAYER: INFRASTRUCTURE]
//! Interactive Tier-2 macOS Chrome action handlers extracted from `chrome_macos_fallback`
//! for bounded cyclomatic complexity across navigation, mouse/drag, fill, dropdown, scroll, upload, and wait.

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_input::build_drag_endpoint_args;
use crate::infrastructure::chrome_macos_fallback_helpers::{active_chrome_url_title, cached_snapshot_and_fp, cached_snapshot_lock, check_tier2_safety, extract_bounds_arr, guard_tier2_file_picker_when_cdp_pending, has_target_locator, invalidate_snapshot_cache, observe_enriched_web_area, resolve_ax_target, revalidate_tier2_page_identity_before_input, store_cached_snapshot, OSASCRIPT_TIMEOUT};
use crate::infrastructure::chrome_outcome_verifier::{attach_fingerprint_to_snapshot, evaluate_with_efficiency_ledger, patch_snapshot_checked_state, settle_until_predicate, SettlementBudget};
use crate::infrastructure::cua_live_presence::{is_external_human_override_active, publish_cua_presence_event, CuaPresenceUpdate};
use crate::infrastructure::macos_ax_native::{focus_cached_som_element_native, read_cached_som_checked_native, read_cached_som_value_native};
use crate::infrastructure::macos_desktop_ops::{dispatch_macos_drag, dispatch_macos_keyboard, dispatch_macos_mouse, dispatch_macos_mouse_with_modifiers, drive_macos_file_dialog_upload, ensure_macos_app_frontmost, observe_chrome_web_area};
use crate::infrastructure::macos_subprocess_guard::{run_command_bounded, sleep_interruptible};
use crate::plumbing::cua_input_primitives::{parse_action_modifiers, validate_mouse_gesture_capability, InputDeliveryBackend};
use crate::plumbing::cua_outcome_telemetry::{evaluate_click_transition_fp, evaluate_fill_transition, evaluate_generic_action_transition, evaluate_navigation_transition, evaluate_scroll_transition_fp, StateFingerprint, TransitionSignal};
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::vision_and_dom::{redact_cdp_url, validate_navigation_url};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) fn exec_tier2_navigate(
    action: &str,
    args: &Value,
    approval_pending: bool,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let t0 = Instant::now();
    if let Some(reason) = is_external_human_override_active() {
        return Err(format!("human_has_control: Human Override is active ({reason})."));
    }
    let url = args.get("url").and_then(Value::as_str).ok_or("Missing 'url'")?;
    let validated = validate_navigation_url(url)?;
    let (_, before_fp) = cached_snapshot_and_fp();
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: "navigating".into(), target_app: "Google Chrome".into(), target_window: String::new(),
        target_window_bounds: None, action_kind: "navigate".into(), action_title: "Opening page in Chrome".into(),
        action_detail: redact_cdp_url(&validated), cursor_point: None, target_bounds: None,
        is_synthetic_input: true, record_step: true, ..Default::default()
    });
    let escaped = validated.replace('\\', "\\\\").replace('"', "\\\"");
    let run = format!(r#"tell application "Google Chrome" to set URL of active tab of front window to "{escaped}""#);
    let mut cmd = Command::new("osascript");
    cmd.args(["-e", &run]);
    let out = run_command_bounded(&mut cmd, None, OSASCRIPT_TIMEOUT, cancel, true)
        .map_err(|e| format!("osascript failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("Chrome AppleScript navigate failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let _ = ensure_macos_app_frontmost("Google Chrome");
    invalidate_snapshot_cache();
    let max_el = args.get("max_elements").and_then(Value::as_u64).unwrap_or(96) as usize;
    let needle = validated.split('?').next().unwrap_or(&validated).trim_end_matches('/').to_ascii_lowercase();
    let settled = settle_until_predicate(
        SettlementBudget::for_navigation(), cancel, true,
        |_| Some(observe_enriched_web_area(max_el, approval_pending, cancel)),
        |(_, fp, u, _)| !u.is_empty() && (u.to_ascii_lowercase().contains(&needle) || (!before_fp.url.is_empty() && *u != before_fp.url)) && fp.element_count > 0,
    );
    if let Some(err) = settled.aborted_reason { return Err(err); }
    let (mut snap, after_fp, final_url, _) = settled.value.unwrap_or_else(|| observe_enriched_web_area(max_el, approval_pending, cancel));
    let elapsed = t0.elapsed().as_millis() as u64;
    let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
        evaluate_navigation_transition(l, action, &validated, &before_fp, &after_fp, settled.attempts, settled.elapsed_ms, elapsed)
    });
    if let Some(o) = snap.as_object_mut() {
        o.insert("action".into(), json!(action));
        o.insert("ok".into(), json!(true));
        o.insert("totalElapsedMs".into(), json!(elapsed));
        o.insert("transitionVerdict".into(), serde_json::to_value(&verdict).unwrap_or_else(|_| json!({})));
        o.insert("efficiency".into(), eff);
    }
    let (shared, _) = store_cached_snapshot(final_url, snap);
    Ok(Arc::try_unwrap(shared).unwrap_or_else(|a| (*a).clone()))
}

pub(crate) fn exec_tier2_history(
    action: &str,
    approval_pending: bool,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let t0 = Instant::now();
    let (_, before_fp) = cached_snapshot_and_fp();
    let cmd_str = match action { "back" => "go back", "forward" => "go forward", _ => "reload" };
    let run = format!(r#"tell application "Google Chrome" to {cmd_str} active tab of front window"#);
    let mut cmd = Command::new("osascript");
    cmd.args(["-e", &run]);
    let _ = run_command_bounded(&mut cmd, None, OSASCRIPT_TIMEOUT, cancel, true)?;
    invalidate_snapshot_cache();
    let settled = settle_until_predicate(
        SettlementBudget::for_navigation(), cancel, true,
        |_| Some(observe_enriched_web_area(72, approval_pending, cancel)),
        |(_, fp, _, _)| !before_fp.diff_signals(fp).is_empty() || (action == "reload" && fp.element_count > 0),
    );
    if let Some(err) = settled.aborted_reason { return Err(err); }
    let (snap, after_fp, final_url, _) = settled.value.unwrap_or_else(|| observe_enriched_web_area(72, approval_pending, cancel));
    let (shared, _) = store_cached_snapshot(final_url, snap);
    let elapsed = t0.elapsed().as_millis() as u64;
    let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
        evaluate_navigation_transition(l, action, "", &before_fp, &after_fp, settled.attempts, settled.elapsed_ms, elapsed)
    });
    Ok(json!({ "backend": "macos_chrome_applescript+ax", "action": action, "ok": true, "url": after_fp.url, "transitionVerdict": verdict, "efficiency": eff, "postSnapshot": (*shared).clone() }))
}

pub(crate) fn exec_tier2_click_or_hover(
    action: &str,
    args: &Value,
    approval_pending: bool,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let t0 = Instant::now();
    let modifiers = parse_action_modifiers(args)?;
    let btn = args.get("button").and_then(Value::as_str).unwrap_or("");
    validate_mouse_gesture_capability(action, btn, modifiers, InputDeliveryBackend::MacosCgEventForeground)?;
    revalidate_tier2_page_identity_before_input(args, cancel)?;
    let _ = ensure_macos_app_frontmost("Google Chrome");
    let t_front = t0.elapsed().as_millis() as u64;
    let (x, y, meta) = resolve_ax_target(args, cancel)?;
    let t_res = t0.elapsed().as_millis() as u64;
    let role = meta.get("role").and_then(Value::as_str).unwrap_or("");
    let label = meta.get("label").and_then(Value::as_str).unwrap_or("");
    if action != "hover" && meta.get("enabled").and_then(Value::as_bool) == Some(false) {
        return Err(format!("ELEMENT_DISABLED: '{label}' ({role}) is currently disabled; complete required inputs or choose an enabled control."));
    }
    guard_tier2_file_picker_when_cdp_pending(action, role, label, args, approval_pending)?;
    check_tier2_safety(action, role, label, None)?;
    let som_id = meta.get("somId").and_then(Value::as_u64);
    let is_toggle = matches!(role, "checkbox" | "radiobutton" | "switch" | "tab" | "menuitem");
    let checked_before = meta.get("checked").and_then(Value::as_bool).or_else(|| som_id.and_then(read_cached_som_checked_native));
    let (before_snap, before_fp) = cached_snapshot_and_fp();
    let verb = match action {
        "hover" => "Hovering",
        "double_click" => "Double-clicking",
        "triple_click" => "Triple-clicking",
        "right_click" => "Right-clicking",
        "middle_click" => "Middle-clicking",
        _ => "Clicking",
    };
    let title = if label.is_empty() { format!("{verb} ({x:.0}, {y:.0})") } else { format!("{verb} '{label}'") };
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: "acting".into(), target_app: "Google Chrome".into(), target_window: String::new(),
        target_window_bounds: None, action_kind: action.to_string(), action_title: title,
        action_detail: role.to_string(), cursor_point: Some([x, y]),
        target_bounds: extract_bounds_arr(&meta, "bounds"), is_synthetic_input: true, record_step: true,
        ..Default::default()
    });
    let clicks = match action { "double_click" => 2, "triple_click" => 3, _ => 1 };
    let mut res = dispatch_macos_mouse_with_modifiers(action, x, y, clicks, 0, 0, modifiers)?;

    let (mut checked_after, mut post_snap, mut verdict_json, mut eff_json) = (None, None, None, None);
    if action != "hover" {
        let (mut settle_attempts, mut settle_ms, mut after_fp) = (1u32, 0u64, StateFingerprint::default());
        if is_toggle && !cfg!(test) {
            let toggle_res = settle_until_predicate(
                SettlementBudget::for_fill(), cancel, true,
                |_| som_id.and_then(read_cached_som_checked_native),
                |&ca| checked_before.is_some_and(|cb| cb != ca),
            );
            if let Some(err) = toggle_res.aborted_reason { return Err(err); }
            checked_after = toggle_res.value;
            settle_attempts = toggle_res.attempts.max(1);
            settle_ms = toggle_res.elapsed_ms;
        }
        let toggled = checked_before.is_some() && checked_after.is_some() && checked_before != checked_after;
        let observe_after = args.get("observe_after").and_then(Value::as_bool).unwrap_or(!toggled);
        if toggled && !observe_after {
            if let (Some(prev), Some(sid), Some(ca)) = (before_snap.as_ref(), som_id, checked_after) {
                let (patched, patched_fp) = patch_snapshot_checked_state(prev, sid, ca);
                after_fp = patched_fp.clone();
                *lock_unpoison(cached_snapshot_lock()) = Some((patched_fp.url.clone(), Instant::now(), Arc::new(patched), patched_fp));
            }
        } else if observe_after && !cfg!(test) {
            let obs_res = settle_until_predicate(
                SettlementBudget::for_click(), cancel, true,
                |_| observe_chrome_web_area(72).ok().map(|mut s| { let fp = attach_fingerprint_to_snapshot(&mut s); (s, fp) }),
                |(_, fp)| !before_fp.is_valid() || !before_fp.diff_signals(fp).is_empty(),
            );
            if let Some(err) = obs_res.aborted_reason { return Err(err); }
            settle_attempts = obs_res.attempts.max(1);
            settle_ms = obs_res.elapsed_ms;
            if let Some((fresh, fp)) = obs_res.value {
                after_fp = fp.clone();
                let (shared, _) = store_cached_snapshot(fp.url.clone(), fresh);
                post_snap = Some((*shared).clone());
            } else {
                invalidate_snapshot_cache();
            }
        } else {
            invalidate_snapshot_cache();
        }
        let elapsed = t0.elapsed().as_millis() as u64;
        let (v, eff) = evaluate_with_efficiency_ledger(|l| {
            evaluate_click_transition_fp(l, role, label, checked_before, checked_after, &before_fp, &after_fp, settle_attempts, settle_ms, elapsed)
        });
        verdict_json = serde_json::to_value(&v).ok();
        eff_json = Some(eff);
    }
    if let Some(o) = res.as_object_mut() {
        o.insert("backend".into(), json!("macos_chrome_applescript+ax"));
        o.insert("target".into(), meta);
        if let Some(cb) = checked_before { o.insert("checkedBefore".into(), json!(cb)); }
        if let Some(ca) = checked_after { o.insert("checkedAfter".into(), json!(ca)); }
        if let Some(v) = verdict_json { o.insert("transitionVerdict".into(), v); }
        if let Some(e) = eff_json { o.insert("efficiency".into(), e); }
        if let Some(ps) = post_snap { o.insert("postSnapshot".into(), ps); }
        o.insert("timingMs".into(), json!({ "frontmost": t_front, "resolve": t_res.saturating_sub(t_front), "total": t0.elapsed().as_millis() as u64 }));
    }
    Ok(res)
}

pub(crate) fn exec_tier2_drag(args: &Value, cancel: Option<&CancellationToken>) -> Result<Value, String> {
    let t0 = Instant::now();
    let modifiers = parse_action_modifiers(args)?;
    validate_mouse_gesture_capability("drag", "left", modifiers, InputDeliveryBackend::MacosCgEventForeground)?;
    revalidate_tier2_page_identity_before_input(args, cancel)?;
    let _ = ensure_macos_app_frontmost("Google Chrome");
    let from_args = build_drag_endpoint_args(args, "from");
    let to_args = build_drag_endpoint_args(args, "to");
    let (fx, fy, from_meta) = resolve_ax_target(&from_args, cancel)?;
    let (tx, ty, to_meta) = resolve_ax_target(&to_args, cancel)?;
    check_tier2_safety("drag", from_meta.get("role").and_then(Value::as_str).unwrap_or(""), from_meta.get("label").and_then(Value::as_str).unwrap_or(""), None)?;
    check_tier2_safety("drag", to_meta.get("role").and_then(Value::as_str).unwrap_or(""), to_meta.get("label").and_then(Value::as_str).unwrap_or(""), None)?;
    let (_, before_fp) = cached_snapshot_and_fp();
    let steps = args.get("steps").and_then(Value::as_u64).map(|n| n as usize);
    let mut res = dispatch_macos_drag(fx, fy, tx, ty, steps, modifiers)?;
    invalidate_snapshot_cache();
    let after_fp = observe_post_action_fp_if_live();
    let elapsed = t0.elapsed().as_millis() as u64;
    let lbl = from_meta.get("label").and_then(Value::as_str).unwrap_or("element");
    let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
        evaluate_generic_action_transition(l, "drag", lbl, None, &before_fp, &after_fp, 1, elapsed, elapsed)
    });
    if let Some(o) = res.as_object_mut() {
        o.insert("backend".into(), json!("macos_chrome_applescript+ax"));
        o.insert("fromTarget".into(), from_meta);
        o.insert("toTarget".into(), to_meta);
        o.insert("transitionVerdict".into(), serde_json::to_value(&verdict).unwrap_or_else(|_| json!({})));
        o.insert("efficiency".into(), eff);
    }
    Ok(res)
}

pub(crate) fn exec_tier2_fill_or_type(
    action: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let t0 = Instant::now();
    revalidate_tier2_page_identity_before_input(args, cancel)?;
    let text = args.get("text").or_else(|| args.get("value")).and_then(Value::as_str).ok_or("Missing 'text' for browser fill/type")?;
    let is_blind = args.get("blindKeychainFill").and_then(Value::as_bool).unwrap_or(false);
    let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(action == "fill");
    let _ = ensure_macos_app_frontmost("Google Chrome");
    let t_front = t0.elapsed().as_millis() as u64;
    let mut target_meta = json!({ "source": "focused_element" });
    let mut resolved_som_id: Option<u64> = None;
    let mut field_label_str = String::from("focused_element");
    if has_target_locator(args) {
        let (x, y, meta) = resolve_ax_target(args, cancel)?;
        resolved_som_id = meta.get("somId").and_then(Value::as_u64);
        let role = meta.get("role").and_then(Value::as_str).unwrap_or("");
        let label = meta.get("label").and_then(Value::as_str).unwrap_or("");
        check_tier2_safety(action, role, label, if is_blind { None } else { Some(text) })?;
        if !label.is_empty() { field_label_str = label.to_string(); }
        publish_cua_presence_event(CuaPresenceUpdate {
            phase: "typing".into(), target_app: "Google Chrome".into(), target_window: String::new(),
            target_window_bounds: None, action_kind: "fill".into(),
            action_title: if is_blind {
                if label.is_empty() { "Blind keychain fill (redacted)".into() } else { format!("Blind keychain fill '{label}'") }
            } else if label.is_empty() { "Typing into field".into() } else { format!("Typing into '{label}'") },
            action_detail: if is_blind { "Zero-plaintext keychain lease".into() } else { format!("{} chars", text.chars().count()) },
            cursor_point: Some([x, y]), target_bounds: extract_bounds_arr(&meta, "bounds"),
            is_synthetic_input: true, record_step: true, ..Default::default()
        });
        if let Some(sid) = resolved_som_id { let _ = focus_cached_som_element_native(sid); }
        let _ = dispatch_macos_mouse("click", x, y, 1, 0, 0)?;
        sleep_interruptible(Duration::from_millis(12), cancel, true)?;
        target_meta = meta;
    } else {
        check_tier2_safety(action, "", "", if is_blind { None } else { Some(text) })?;
        publish_cua_presence_event(CuaPresenceUpdate {
            phase: "typing".into(), target_app: "Google Chrome".into(), target_window: String::new(),
            target_window_bounds: None, action_kind: "type".into(),
            action_title: if is_blind { "Blind keychain fill (redacted)".into() } else { "Typing text".into() },
            action_detail: if is_blind { "Zero-plaintext keychain lease".into() } else { format!("{} chars", text.chars().count()) },
            cursor_point: None, target_bounds: None, is_synthetic_input: true, record_step: true,
            ..Default::default()
        });
    }
    if clear {
        let _ = dispatch_macos_keyboard("press", None, Some("Cmd+a"));
        sleep_interruptible(Duration::from_millis(5), cancel, true)?;
        let _ = dispatch_macos_keyboard("press", None, Some("Backspace"));
        sleep_interruptible(Duration::from_millis(5), cancel, true)?;
    }
    let res = dispatch_macos_keyboard(action, Some(text), None)?;
    let expected_chars = text.chars().count();
    let (mut value_verified, mut observed_chars, mut settle_attempts, mut settle_ms) = (None, None, 1u32, 0u64);
    if let Some(sid) = resolved_som_id {
        if !cfg!(test) {
            let fill_res = settle_until_predicate(
                SettlementBudget::for_fill(), cancel, true,
                |_| read_cached_som_value_native(sid).map(|v| {
                    let matched = v == text || v.contains(text) || (is_blind && v.chars().count() >= expected_chars);
                    (matched, v.chars().count())
                }),
                |(matched, _)| *matched,
            );
            if let Some(err) = fill_res.aborted_reason { return Err(err); }
            settle_attempts = fill_res.attempts.max(1);
            settle_ms = fill_res.elapsed_ms;
            if let Some((matched, len)) = fill_res.value {
                value_verified = Some(matched || fill_res.did_settle());
                observed_chars = Some(len);
            }
        }
    }
    invalidate_snapshot_cache();
    let elapsed = t0.elapsed().as_millis() as u64;
    let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
        evaluate_fill_transition(l, &field_label_str, value_verified, observed_chars, expected_chars, settle_attempts, settle_ms, elapsed)
    });
    let verify = value_verified.map(|matched| json!({ "verified": true, "valueMatched": matched, "observedLength": observed_chars.unwrap_or(0), "settleAttempts": settle_attempts, "settleMs": settle_ms }));
    Ok(json!({
        "backend": "macos_chrome_applescript+ax", "action": action, "ok": true, "cleared": clear,
        "blindKeychainFill": is_blind, "typedChars": expected_chars, "target": target_meta,
        "postFillVerify": verify, "transitionVerdict": verdict, "efficiency": eff,
        "timingMs": { "frontmost": t_front, "total": elapsed }, "dispatch": res
    }))
}

pub(crate) fn exec_tier2_select_option(args: &Value, cancel: Option<&CancellationToken>) -> Result<Value, String> {
    let t0 = Instant::now();
    let desired = args.get("value").or_else(|| args.get("text")).or_else(|| args.get("option")).and_then(Value::as_str).ok_or("Missing 'value' or 'text' for select_option")?;
    let (_, before_fp) = cached_snapshot_and_fp();
    let _ = ensure_macos_app_frontmost("Google Chrome");
    if has_target_locator(args) {
        let (x, y, meta) = resolve_ax_target(args, cancel)?;
        let role = meta.get("role").and_then(Value::as_str).unwrap_or("");
        let label = meta.get("label").and_then(Value::as_str).unwrap_or("");
        check_tier2_safety("select_option", role, label, None)?;
        publish_cua_presence_event(CuaPresenceUpdate {
            phase: "acting".into(), target_app: "Google Chrome".into(), action_kind: "click".into(),
            action_title: if label.is_empty() { "Opening dropdown".into() } else { format!("Opening '{label}'") },
            action_detail: role.to_string(), cursor_point: Some([x, y]),
            target_bounds: extract_bounds_arr(&meta, "bounds"), is_synthetic_input: true, record_step: false,
            ..Default::default()
        });
        let _ = dispatch_macos_mouse("click", x, y, 1, 0, 0)?;
    }
    invalidate_snapshot_cache();
    let want = desired.trim().to_ascii_lowercase();
    let find_opt = |ax: &Value| -> Option<Value> {
        ax.get("interactiveElements").and_then(Value::as_array).and_then(|arr| {
            arr.iter()
                .find(|e| e.get("label").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase() == want)
                .or_else(|| arr.iter().find(|e| e.get("label").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase().contains(&want)))
                .cloned()
        })
    };
    let menu_res = settle_until_predicate(
        SettlementBudget::for_menu_open(), cancel, true,
        |_| observe_chrome_web_area(140).ok().and_then(|ax| find_opt(&ax)),
        |_| true,
    );
    if let Some(err) = menu_res.aborted_reason { return Err(err); }
    let Some(opt) = menu_res.value else {
        return Err(format!("Dropdown option '{desired}' not found in open Chrome menu"));
    };
    let cx = opt.pointer("/center/0").and_then(Value::as_f64).unwrap_or(0.0);
    let cy = opt.pointer("/center/1").and_then(Value::as_f64).unwrap_or(0.0);
    let opt_label = opt.get("label").and_then(Value::as_str).unwrap_or(desired);
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: "acting".into(), target_app: "Google Chrome".into(), target_window: String::new(),
        target_window_bounds: None, action_kind: "select_option".into(),
        action_title: format!("Selecting '{opt_label}'"), action_detail: "Dropdown option".into(),
        cursor_point: Some([cx, cy]), target_bounds: extract_bounds_arr(&opt, "bounds"),
        is_synthetic_input: true, record_step: true, ..Default::default()
    });
    let _ = dispatch_macos_mouse("click", cx, cy, 1, 0, 0)?;
    let post = settle_until_predicate(
        SettlementBudget::for_click(), cancel, true,
        |_| observe_chrome_web_area(72).ok().map(|mut s| { let fp = attach_fingerprint_to_snapshot(&mut s); (s, fp) }),
        |(_, fp)| !before_fp.is_valid() || !before_fp.diff_signals(fp).is_empty(),
    );
    let (after_fp, post_snap) = if let Some((s, fp)) = post.value {
        let (shared, _) = store_cached_snapshot(fp.url.clone(), s);
        (fp, Some((*shared).clone()))
    } else {
        invalidate_snapshot_cache();
        (StateFingerprint::default(), None)
    };
    let elapsed = t0.elapsed().as_millis() as u64;
    let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
        evaluate_generic_action_transition(l, "select_option", opt_label, Some(TransitionSignal::OptionSelected), &before_fp, &after_fp, post.attempts.max(1), post.elapsed_ms, elapsed)
    });
    Ok(json!({ "backend": "macos_chrome_applescript+ax", "action": "select_option", "ok": true, "selectedOption": opt_label, "transitionVerdict": verdict, "efficiency": eff, "postSnapshot": post_snap, "timingMs": { "total": elapsed } }))
}

pub(crate) fn exec_tier2_press(args: &Value, cancel: Option<&CancellationToken>) -> Result<Value, String> {
    let t0 = Instant::now();
    revalidate_tier2_page_identity_before_input(args, cancel)?;
    let (_, before_fp) = cached_snapshot_and_fp();
    let _ = ensure_macos_app_frontmost("Google Chrome");
    let text = args.get("text").and_then(Value::as_str);
    let keys = args.get("keys").or_else(|| args.get("key")).and_then(Value::as_str);
    let spec = keys.or(text).unwrap_or("Return");
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: "typing".into(), target_app: "Google Chrome".into(), target_window: String::new(),
        target_window_bounds: None, action_kind: "press".into(), action_title: format!("Pressing {spec}"),
        action_detail: String::new(), cursor_point: None, target_bounds: None,
        is_synthetic_input: true, record_step: true, ..Default::default()
    });
    let mut res = dispatch_macos_keyboard("press", text, keys)?;
    let (after_fp, post_snap, settle_attempts, settle_ms) = settle_post_observation(&before_fp, SettlementBudget::for_key_press(), cancel)?;
    let elapsed = t0.elapsed().as_millis() as u64;
    let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
        evaluate_generic_action_transition(l, "press", spec, None, &before_fp, &after_fp, settle_attempts, settle_ms, elapsed)
    });
    if let Some(o) = res.as_object_mut() {
        o.insert("transitionVerdict".into(), serde_json::to_value(&verdict).unwrap_or_else(|_| json!({})));
        o.insert("efficiency".into(), eff);
        if let Some(ps) = post_snap { o.insert("postSnapshot".into(), ps); }
    }
    Ok(res)
}

pub(crate) fn exec_tier2_scroll(args: &Value, cancel: Option<&CancellationToken>) -> Result<Value, String> {
    let t0 = Instant::now();
    let modifiers = parse_action_modifiers(args)?;
    validate_mouse_gesture_capability("scroll", "left", modifiers, InputDeliveryBackend::MacosCgEventForeground)?;
    revalidate_tier2_page_identity_before_input(args, cancel)?;
    let _ = ensure_macos_app_frontmost("Google Chrome");
    let dx = args.get("delta_x").or_else(|| args.get("deltaX")).and_then(Value::as_i64).unwrap_or(0);
    let dy = args.get("delta_y").or_else(|| args.get("deltaY")).and_then(Value::as_i64).unwrap_or(500);
    let (_, before_fp) = cached_snapshot_and_fp();
    let mut wb: Option<[f64; 4]> = None;
    let (x, y) = if let (Some(x), Some(y)) = (args.get("x").and_then(Value::as_f64), args.get("y").and_then(Value::as_f64)) {
        (x, y)
    } else {
        let ax = observe_chrome_web_area(8).unwrap_or_else(|_| json!({ "windowBounds": [100, 100, 1200, 800] }));
        wb = extract_bounds_arr(&ax, "windowBounds");
        wb.map(|b| (b[0] + b[2] * 0.55, b[1] + b[3] * 0.55)).unwrap_or((640.0, 480.0))
    };
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: "scrolling".into(), target_app: "Google Chrome".into(), target_window: String::new(),
        target_window_bounds: wb, action_kind: if dy >= 0 { "scroll_down".into() } else { "scroll_up".into() },
        action_title: if dy >= 0 { "Scrolling down".into() } else { "Scrolling up".into() },
        action_detail: format!("{} px", dy.abs()), cursor_point: Some([x, y]),
        target_bounds: None, is_synthetic_input: true, record_step: true, ..Default::default()
    });
    let mut res = dispatch_macos_mouse_with_modifiers("scroll", x, y, 1, dx, dy, modifiers)?;
    let (after_fp, post_snap, settle_attempts, settle_ms) = settle_post_observation(&before_fp, SettlementBudget::for_scroll(), cancel)?;
    let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
        evaluate_scroll_transition_fp(l, dy, &before_fp, &after_fp, settle_attempts, settle_ms, t0.elapsed().as_millis() as u64)
    });
    if let Some(o) = res.as_object_mut() {
        o.insert("backend".into(), json!("macos_chrome_applescript+ax"));
        o.insert("offscreenAbove".into(), json!(after_fp.offscreen_above));
        o.insert("offscreenBelow".into(), json!(after_fp.offscreen_below));
        o.insert("transitionVerdict".into(), serde_json::to_value(&verdict).unwrap_or_else(|_| json!({})));
        o.insert("efficiency".into(), eff);
        if let Some(ps) = post_snap { o.insert("postSnapshot".into(), ps); }
    }
    Ok(res)
}

pub(crate) fn exec_tier2_upload_file<F>(
    args: &Value,
    approval_pending: bool,
    cancel: Option<&CancellationToken>,
    validate_upload: F,
) -> Result<Value, String>
where
    F: Fn(&str) -> Result<PathBuf, String>,
{
    let t0 = Instant::now();
    guard_tier2_file_picker_when_cdp_pending("upload_file", "file", args.get("label").and_then(Value::as_str).unwrap_or(""), args, approval_pending)?;
    let raw_path = args.get("file_path").or_else(|| args.get("path")).and_then(Value::as_str).ok_or("Missing 'file_path' for upload_file")?;
    let safe_path = validate_upload(raw_path)?;
    let fname = safe_path.file_name().and_then(|n| n.to_str()).unwrap_or(raw_path);
    let (_, before_fp) = cached_snapshot_and_fp();
    let _ = ensure_macos_app_frontmost("Google Chrome");
    if has_target_locator(args) {
        let (x, y, meta) = resolve_ax_target(args, cancel)?;
        let role = meta.get("role").and_then(Value::as_str).unwrap_or("");
        let label = meta.get("label").and_then(Value::as_str).unwrap_or("");
        check_tier2_safety("upload_file", role, label, None)?;
        publish_cua_presence_event(CuaPresenceUpdate {
            phase: "uploading".into(), target_app: "Google Chrome".into(), target_window: String::new(),
            target_window_bounds: None, action_kind: "upload_file".into(),
            action_title: format!("Uploading {fname}"), action_detail: label.to_string(),
            cursor_point: Some([x, y]), target_bounds: extract_bounds_arr(&meta, "bounds"),
            is_synthetic_input: true, record_step: true, ..Default::default()
        });
        let _ = dispatch_macos_mouse("click", x, y, 1, 0, 0)?;
        sleep_interruptible(Duration::from_millis(650), cancel, true)?;
    } else {
        publish_cua_presence_event(CuaPresenceUpdate {
            phase: "uploading".into(), target_app: "Google Chrome".into(), target_window: String::new(),
            target_window_bounds: None, action_kind: "upload_file".into(),
            action_title: format!("Uploading {fname}"), action_detail: "macOS file chooser".into(),
            cursor_point: None, target_bounds: None, is_synthetic_input: true, record_step: true,
            ..Default::default()
        });
    }
    let mut res = drive_macos_file_dialog_upload(&safe_path)?;
    invalidate_snapshot_cache();
    let after_fp = observe_post_action_fp_if_live();
    let elapsed = t0.elapsed().as_millis() as u64;
    let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
        evaluate_generic_action_transition(l, "upload_file", fname, Some(TransitionSignal::FileUploaded), &before_fp, &after_fp, 1, elapsed, elapsed)
    });
    if let Some(o) = res.as_object_mut() {
        o.insert("transitionVerdict".into(), serde_json::to_value(&verdict).unwrap_or_else(|_| json!({})));
        o.insert("efficiency".into(), eff);
    }
    Ok(res)
}

pub(crate) fn exec_tier2_wait_for(args: &Value, cancel: Option<&CancellationToken>) -> Result<Value, String> {
    let timeout_ms = args.get("timeout_ms").or_else(|| args.get("timeoutMs")).and_then(Value::as_u64).unwrap_or(6_000).clamp(250, 15_000);
    let txt = args.get("text").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    let url_sub = args.get("url_contains").or_else(|| args.get("urlContains")).and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    let want_role = args.get("role").and_then(Value::as_str).map(crate::plumbing::web_a11y_tree::normalize_aria_role).unwrap_or_default();
    let want_name = args.get("name").or_else(|| args.get("label")).and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    while Instant::now() < deadline {
        if cancel.is_some_and(CancellationToken::is_cancelled) { return Err("wait_for cancelled".to_string()); }
        let (cur_url, _) = active_chrome_url_title(cancel);
        let url_ok = url_sub.is_empty() || cur_url.to_ascii_lowercase().contains(&url_sub);
        let need_ax = !txt.is_empty() || !want_role.is_empty() || !want_name.is_empty();
        let ax_ok = if !need_ax { true } else {
            observe_chrome_web_area(72).ok().is_some_and(|v| {
                let t_ok = txt.is_empty() || v.get("textDigest").and_then(Value::as_str).is_some_and(|s| s.to_ascii_lowercase().contains(&txt));
                let r_ok = (want_role.is_empty() && want_name.is_empty()) || v.get("interactiveElements").and_then(Value::as_array).is_some_and(|arr| {
                    arr.iter().any(|e| {
                        let er = crate::plumbing::web_a11y_tree::normalize_aria_role(e.get("role").and_then(Value::as_str).unwrap_or(""));
                        let el = e.get("label").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                        (want_role.is_empty() || er == want_role) && (want_name.is_empty() || el.contains(&want_name))
                    })
                });
                t_ok && r_ok
            })
        };
        if url_ok && ax_ok {
            return Ok(json!({ "backend": "macos_chrome_applescript+ax", "action": "wait_for", "matched": true, "url": cur_url }));
        }
        sleep_interruptible(Duration::from_millis(250), cancel, false)?;
    }
    Ok(json!({ "backend": "macos_chrome_applescript+ax", "action": "wait_for", "matched": false, "timedOut": true }))
}

fn observe_post_action_fp_if_live() -> StateFingerprint {
    if cfg!(test) {
        return StateFingerprint::default();
    }
    observe_chrome_web_area(72)
        .ok()
        .map(|mut s| {
            let fp = attach_fingerprint_to_snapshot(&mut s);
            let _ = store_cached_snapshot(fp.url.clone(), s);
            fp
        })
        .unwrap_or_default()
}

fn settle_post_observation(
    before_fp: &StateFingerprint,
    budget: SettlementBudget,
    cancel: Option<&CancellationToken>,
) -> Result<(StateFingerprint, Option<Value>, u32, u64), String> {
    if cfg!(test) {
        invalidate_snapshot_cache();
        return Ok((StateFingerprint::default(), None, 1, 0));
    }
    let post = settle_until_predicate(
        budget, cancel, true,
        |_| observe_chrome_web_area(72).ok().map(|mut s| { let fp = attach_fingerprint_to_snapshot(&mut s); (s, fp) }),
        |(_, fp)| !before_fp.is_valid() || !before_fp.diff_signals(fp).is_empty(),
    );
    if let Some(err) = post.aborted_reason { return Err(err); }
    let attempts = post.attempts.max(1);
    let elapsed_ms = post.elapsed_ms;
    if let Some((s, fp)) = post.value {
        let (shared, _) = store_cached_snapshot(fp.url.clone(), s);
        Ok((fp, Some((*shared).clone()), attempts, elapsed_ms))
    } else {
        invalidate_snapshot_cache();
        Ok((StateFingerprint::default(), None, attempts, elapsed_ms))
    }
}
