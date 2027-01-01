// [LAYER: CORE]
//! Live Computer-Use hardening guard & extended action router wired directly into
//! `ToolRegistry::dispatch_computer_use_tool`:
//! - Recursive `_`-key sanitization (`sanitize_reserved_args`)
//! - Capability & manifest authorization (`CuaCapabilityGate`)
//! - Background-first delivery escalation enforcement (`enforce_delivery_target`)
//! - Snapshot token (`s<8hex>:<idx>`) + `ui_tree_revision` staleness fencing (`CuaSnapshotLedger`)
//! - Incremental AX diff (`since: "latest"`), capture-coordinate projection, decoded RGBA Pixel Guard,
//!   pure-Rust visual SoM region perception, 120Hz minimum-jerk cursor planner, fail-closed System-1
//!   form planner (`plan_form` / `fill_form`), and `verify_state` predicate polling.

use crate::core::tool_registry::ToolRegistry;
use crate::domain::cua_capability_gate::{CuaPermissionMode, CuaSessionManifest};
use crate::domain::cua_snapshot_ledger::{CuaCaptureRecord, CuaTokenError};
use crate::domain::types::computer_use_types::UiElement;
use crate::domain::types::overlay_types::DesktopBridgeRequest;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::cua_form_planner::{
    extract_form_entities, normalize_form_title, plan_form_actions, FormElement, FormEntity,
    FormPlanAction,
};
use crate::plumbing::cua_hardening::{
    enforce_delivery_target, plan_cursor_trajectory, sanitize_reserved_args, CuaDeliveryMode,
    CursorMotionStyle, CursorMotionTiming,
};
use crate::plumbing::cua_perception::{
    decode_png_rgba, evaluate_pixel_guard_rgba, parse_visual_regions_png, PixelGuardVerdict,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

fn decode_base64_std(raw: &str) -> Result<Vec<u8>, String> {
    let stripped = raw
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(raw)
        .trim();
    let mut out = Vec::with_capacity((stripped.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in stripped.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return Err("invalid base64 character".into()),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn match_state_predicate(pred: &Value, window_title: &str, elements: &[UiElement]) -> bool {
    if let Some(expected_title) = pred.pointer("/window/title_contains").and_then(Value::as_str) {
        if !window_title
            .to_ascii_lowercase()
            .contains(&expected_title.to_ascii_lowercase())
        {
            return false;
        }
    }
    if let Some(el_pred) = pred.get("element") {
        let sel_role = el_pred.pointer("/selector/role").and_then(Value::as_str);
        let sel_title = el_pred
            .pointer("/selector/title")
            .or_else(|| el_pred.pointer("/selector/label"))
            .and_then(Value::as_str);
        let sel_id = el_pred.pointer("/selector/id").and_then(Value::as_str);
        let expected_val = el_pred.get("value_equals").and_then(Value::as_str);
        let expected_contains = el_pred.get("value_contains").and_then(Value::as_str);
        let expected_focused = el_pred.get("focused").and_then(Value::as_bool);
        let expected_enabled = el_pred.get("enabled").and_then(Value::as_bool);
        let matched = elements.iter().any(|el| {
            let role_ok = sel_role.is_none_or(|r| el.role.eq_ignore_ascii_case(r));
            let title_ok = sel_title.is_none_or(|t| el.label.eq_ignore_ascii_case(t));
            let id_ok = sel_id.is_none_or(|i| el.id.eq_ignore_ascii_case(i));
            let val_ok = expected_val.is_none_or(|v| el.value == v);
            let contains_ok = expected_contains.is_none_or(|v| el.value.contains(v));
            let focused_ok = expected_focused.is_none_or(|f| el.focused == f);
            let enabled_ok = expected_enabled.is_none_or(|e| el.enabled == e);
            role_ok && title_ok && id_ok && val_ok && contains_ok && focused_ok && enabled_ok
        });
        if !matched {
            return false;
        }
    }
    true
}

impl ToolRegistry {
    /// Sanitizes caller args, enforces capability & delivery gates, and validates
    /// `element_token` / `ui_tree_revision` / `capture_id` before any bridge or virtual dispatch.
    /// Returns `Ok(Some(refusal_json))` when a structured non-fatal refusal should be returned
    /// directly to the caller, or `Ok(None)` when execution may proceed with enriched `args`.
    pub(crate) fn preprocess_cua_request(
        &self,
        act: &str,
        args: &mut Map<String, Value>,
    ) -> Result<Option<Value>, String> {
        let mut wrapped = Value::Object(args.clone());
        sanitize_reserved_args(&mut wrapped);
        if let Value::Object(clean) = wrapped {
            *args = clean;
        }

        let args_val = Value::Object(args.clone());
        {
            let mut gate = lock_unpoison(&self.cua_capability_gate);
            gate.authorize(act, &args_val, now_ms())?;
        }

        let delivery = CuaDeliveryMode::parse(
            args.get("delivery_mode")
                .or_else(|| args.get("deliveryMode"))
                .and_then(Value::as_str),
        );
        let target_kind = args_val
            .pointer("/target/kind")
            .or_else(|| args.get("target_kind"))
            .and_then(Value::as_str)
            .unwrap_or("window");
        let bring_to_front = args
            .get("bring_to_front")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if let Err(refusal) =
            enforce_delivery_target(delivery, target_kind.eq_ignore_ascii_case("desktop"), bring_to_front)
        {
            return Ok(Some(refusal));
        }
        // Fail-closed modifier & Alt key-chord admission at the Rust Core boundary (zero silent downgrade!)
        if crate::plumbing::cua_factory::cua_action_supports_modifiers(act) {
            let mods = crate::plumbing::cua_input_primitives::parse_action_modifiers(&args_val)?;
            if mods != 0 && delivery == CuaDeliveryMode::BackgroundStrict {
                return Ok(Some(json!({ "ok": false, "effect": "refused", "error": { "code": "modified_gesture_unsupported", "message": "MODIFIED_GESTURE_UNSUPPORTED: background_strict cannot guarantee modifier flags; escalate to foreground." } })));
            }
        } else if matches!(act, "key" | "keypress" | "hotkey") {
            if let Some(spec) = args.get("keys").or_else(|| args.get("key")).and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                let _ = crate::plumbing::cua_input_primitives::compile_key_chord_strict(spec)?;
            }
        }

        let default_scope = self.cua_scope_key();
        let session_id = args
            .get("session")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&default_scope)
            .to_string();

        let mut resolved_pid = args
            .get("pid")
            .or_else(|| args_val.pointer("/target/pid"))
            .and_then(Value::as_u64)
            .map(|p| p as u32);
        let mut resolved_win = args
            .get("window_id")
            .or_else(|| args.get("windowId"))
            .or_else(|| args_val.pointer("/target/window_id"))
            .and_then(Value::as_str)
            .map(str::to_string);

        // Enforce opaque `s<8hex>:<idx>` token freshness when supplied
        if let Some(tok) = args
            .get("element_token")
            .or_else(|| args.get("elementToken"))
            .and_then(Value::as_str)
            .filter(|t| t.starts_with('s') && t.len() >= 11 && t.as_bytes().get(9) == Some(&b':'))
        {
            let ledger = lock_unpoison(&self.cua_snapshot_ledger);
            match ledger.resolve_token(&session_id, tok) {
                Ok((snap, el)) => {
                    resolved_pid = Some(snap.pid);
                    resolved_win = Some(snap.window_id.clone());
                    let cx = el.bounds[0] as f64 + (el.bounds[2] as f64 / 2.0);
                    let cy = el.bounds[1] as f64 + (el.bounds[3] as f64 / 2.0);
                    args.entry("x".to_string()).or_insert_with(|| json!(cx));
                    args.entry("y".to_string()).or_insert_with(|| json!(cy));
                    args.entry("element_id".to_string())
                        .or_insert_with(|| json!(el.id));
                    args.entry("som_id".to_string())
                        .or_insert_with(|| json!(el.som_id));
                }
                Err(CuaTokenError::Stale { current_snapshots }) => {
                    return Ok(Some(json!({
                        "ok": false,
                        "effect": "refused",
                        "error": {
                            "code": "stale_element_token",
                            "message": format!("element_token '{tok}' belongs to an evicted snapshot"),
                            "retryable": true,
                            "currentSnapshots": current_snapshots,
                            "suggestion": "Call computer_use(action:'observe') to refresh element tokens."
                        }
                    })));
                }
                Err(err) => {
                    return Ok(Some(json!({
                        "ok": false,
                        "effect": "refused",
                        "error": {
                            "code": "invalid_element_token",
                            "message": format!("element_token '{tok}' could not be resolved: {err:?}"),
                            "retryable": true
                        }
                    })));
                }
            }
        }

        // Project capture-relative coordinates when capture_id is supplied
        if let Some(cap_id) = args
            .get("capture_id")
            .or_else(|| args.get("captureId"))
            .and_then(Value::as_str)
        {
            if let (Some(px_x), Some(px_y)) = (
                args.get("x").and_then(Value::as_f64),
                args.get("y").and_then(Value::as_f64),
            ) {
                let ledger = lock_unpoison(&self.cua_snapshot_ledger);
                let Some(cap) = ledger.get_capture_for_scope(cap_id, &session_id) else {
                    return Ok(Some(json!({
                        "ok": false,
                        "effect": "refused",
                        "error": {
                            "code": "unknown_capture_id",
                            "message": format!("Unknown, evicted, or cross-scope capture_id '{cap_id}'")
                        }
                    })));
                };
                let (nx, ny) = cap.screenshot_to_native(px_x, px_y);
                args.insert("x".to_string(), json!(nx));
                args.insert("y".to_string(), json!(ny));
                resolved_pid = resolved_pid.or(cap.pid);
                resolved_win = resolved_win.or_else(|| cap.window_id.clone());
            }
        }

        // Check monotonic ui_tree_revision fence when caller supplies expected revision
        if let Some(expected_rev) = args
            .get("ui_tree_revision")
            .or_else(|| args.get("uiTreeRevision"))
            .and_then(Value::as_u64)
        {
            let pid = resolved_pid.unwrap_or(0);
            let win_id = resolved_win.unwrap_or_else(|| {
                lock_unpoison(&self.display_state).active_window_id.clone()
            });
            let ledger = lock_unpoison(&self.cua_snapshot_ledger);
            if let Err(reason) = ledger.check_revision(pid, &win_id, expected_rev) {
                return Ok(Some(json!({
                    "ok": false,
                    "effect": "refused",
                    "delivery": delivery.as_str(),
                    "route": "accessibility",
                    "error": {
                        "code": "stale_revision",
                        "message": format!("ui_tree_revision check failed ({reason}); expected {expected_rev}"),
                        "currentRevision": ledger.current_revision(pid, &win_id),
                        "retryable": true,
                        "suggestion": "Call computer_use(action:'observe') for fresh snapshot and uiTreeRevision."
                    }
                })));
            }
        }

        // Live pre-click Pixel Guard when verify_target == "strict" and PNG crops are supplied
        if args
            .get("verify_target")
            .or_else(|| args.get("verifyTarget"))
            .and_then(Value::as_str)
            .is_some_and(|v| v.eq_ignore_ascii_case("strict"))
        {
            let cur_b64 = args
                .get("current_png_base64")
                .or_else(|| args.get("currentPngBase64"))
                .and_then(Value::as_str);
            let base_bytes = if let Some(b64) = args
                .get("baseline_png_base64")
                .or_else(|| args.get("baselinePngBase64"))
                .and_then(Value::as_str)
            {
                decode_base64_std(b64).ok()
            } else if let Some(cap_id) = args
                .get("capture_id")
                .or_else(|| args.get("captureId"))
                .and_then(Value::as_str)
            {
                lock_unpoison(&self.cua_snapshot_ledger)
                    .get_capture_for_scope(cap_id, &session_id)
                    .map(|c| c.png_bytes.clone())
            } else {
                None
            };
            if let (Some(base_raw), Some(cur_str)) = (base_bytes, cur_b64) {
                if let (Ok(img1), Ok(cur_raw)) =
                    (decode_png_rgba(&base_raw), decode_base64_std(cur_str))
                {
                    if let Ok(img2) = decode_png_rgba(&cur_raw) {
                        let tx = args.get("x").and_then(Value::as_f64).unwrap_or(0.0).max(0.0) as u32;
                        let ty = args.get("y").and_then(Value::as_f64).unwrap_or(0.0).max(0.0) as u32;
                        let half = args.get("crop_half_px").and_then(Value::as_u64).unwrap_or(14) as u32;
                        let rad = args.get("search_radius").and_then(Value::as_i64).unwrap_or(10) as i32;
                        match evaluate_pixel_guard_rgba(&img1, &img2, tx, ty, half, rad) {
                            PixelGuardVerdict::Ok => {}
                            PixelGuardVerdict::Relocated { dx, dy } => {
                                let auto_reloc = args
                                    .get("auto_relocate")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(true);
                                if auto_reloc {
                                    let nx = (tx as f64 + dx as f64).max(0.0);
                                    let ny = (ty as f64 + dy as f64).max(0.0);
                                    args.insert("x".to_string(), json!(nx));
                                    args.insert("y".to_string(), json!(ny));
                                } else {
                                    return Ok(Some(json!({
                                        "ok": false,
                                        "effect": "refused",
                                        "error": {
                                            "code": "target_relocated",
                                            "message": format!("Target relocated by ({dx}, {dy}) px since capture"),
                                            "dx": dx,
                                            "dy": dy,
                                            "retryable": true
                                        }
                                    })));
                                }
                            }
                            PixelGuardVerdict::Animating => {
                                return Ok(Some(json!({
                                    "ok": false,
                                    "effect": "refused",
                                    "error": {
                                        "code": "animating",
                                        "message": "Target region is animating; wait for settle before acting.",
                                        "retryable": true
                                    }
                                })));
                            }
                            PixelGuardVerdict::RegionChanged => {
                                return Ok(Some(json!({
                                    "ok": false,
                                    "effect": "refused",
                                    "error": {
                                        "code": "region_changed",
                                        "message": "Target pixel region changed since capture; refresh state.",
                                        "retryable": true
                                    }
                                })));
                            }
                        }
                    }
                }
            }
        }

        Ok(None)
    }

    /// Stamps `snapshotId`, `uiTreeRevision`, `elementToken` (`s<8hex>:<idx>`), and optional
    /// `since: "latest"` incremental diff onto observation payloads from either native or virtual runs.
    pub(crate) fn postprocess_cua_observation(
        &self,
        args: &Map<String, Value>,
        payload: &mut Value,
    ) {
        let default_scope = self.cua_scope_key();
        let session_id = args
            .get("session")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&default_scope);
        let since_latest = args.get("since").and_then(Value::as_str) == Some("latest");

        let (pid, win_id, elements) = {
            let disp = lock_unpoison(&self.display_state);
            let pid_val = payload
                .get("pid")
                .and_then(Value::as_u64)
                .map(|p| p as u32)
                .unwrap_or(0);
            let active = disp
                .windows
                .iter()
                .find(|w| w.id == disp.active_window_id)
                .or_else(|| disp.windows.first());
            match active {
                Some(w) => (pid_val, w.id.clone(), w.elements.clone()),
                None => (pid_val, disp.active_window_id.clone(), Vec::new()),
            }
        };

        let (stored, changed_indices, removed_tokens, incremental) = {
            let mut ledger = lock_unpoison(&self.cua_snapshot_ledger);
            ledger.record_snapshot(session_id, pid, &win_id, elements, since_latest)
        };

        if let Some(obj) = payload.as_object_mut() {
            obj.insert("snapshotId".to_string(), json!(stored.snapshot_id));
            obj.insert("uiTreeRevision".to_string(), json!(stored.ui_tree_revision));
            obj.insert("incremental".to_string(), json!(incremental));
            obj.insert("removedTokens".to_string(), json!(removed_tokens));

            // Stamp `elementToken` onto every returned element and filter when incremental=true
            if let Some(arr) = obj.get_mut("elements").and_then(Value::as_array_mut) {
                for (i, item) in arr.iter_mut().enumerate() {
                    if let (Some(map), Some(tok)) = (item.as_object_mut(), stored.element_tokens.get(i)) {
                        map.insert("elementToken".to_string(), json!(tok));
                    }
                }
                if incremental {
                    let filtered: Vec<Value> = changed_indices
                        .iter()
                        .filter_map(|&idx| arr.get(idx).cloned())
                        .collect();
                    *arr = filtered;
                }
            }

            // Register capture if caller/host returned screenshot base64 or data URL bytes
            if let Some(b64) = obj
                .get("screenshot_base64")
                .or_else(|| obj.get("screenshotPngBase64"))
                .or_else(|| obj.get("screenshotDataUrl"))
                .and_then(Value::as_str)
            {
                if let Ok(bytes) = decode_base64_std(b64) {
                    let ew = obj.get("screenshotWidth").and_then(Value::as_u64).unwrap_or(1280) as u32;
                    let eh = obj.get("screenshotHeight").and_then(Value::as_u64).unwrap_or(800) as u32;
                    let cap = lock_unpoison(&self.cua_snapshot_ledger).record_capture(CuaCaptureRecord {
                        capture_id: String::new(),
                        scope_key: session_id.to_string(),
                        pid: Some(pid),
                        window_id: Some(win_id),
                        png_bytes: bytes,
                        encoded_width: ew,
                        encoded_height: eh,
                        native_width: ew as f64,
                        native_height: eh as f64,
                        origin_x: 0.0,
                        origin_y: 0.0,
                    });
                    obj.insert("captureId".to_string(), json!(cap.capture_id));
                }
            }
        }
    }

    /// Dispatches the salvaged & superseded Zenith CUA actions (`verify_state`, `plan_form`,
    /// `fill_form`, `parse_visual_regions`, `plan_cursor_motion`, `pixel_guard`, `cua_policy`).
    pub(crate) async fn dispatch_cua_hardened_action(
        &self,
        act: &str,
        args: &Map<String, Value>,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<Option<Value>, String> {
        if let Some(unified_res) = self.dispatch_cua_unified_action(act, args) {
            return unified_res.map(Some);
        }
        match act {
            "verify_state" => {
                let expect = args
                    .get("expect")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "verify_state requires 'expect' array of predicates".to_string())?;
                let timeout_ms = args
                    .get("timeout_ms")
                    .or_else(|| args.get("timeoutMs"))
                    .and_then(Value::as_u64)
                    .unwrap_or(2_500)
                    .clamp(0, 15_000);
                let stable_needed = args
                    .get("stable_samples")
                    .or_else(|| args.get("stableSamples"))
                    .and_then(Value::as_u64)
                    .unwrap_or(2)
                    .clamp(1, 10);
                let poll_interval_ms = args
                    .get("poll_ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(50)
                    .clamp(10, 500);

                let start = Instant::now();
                let mut consecutive = 0u64;
                let mut samples = 0u64;

                loop {
                    if cancel_token.is_some_and(|c| c.is_cancelled()) {
                        return Ok(Some(json!({
                            "status": "cancelled",
                            "stable": false,
                            "samples": samples,
                            "elapsedMs": start.elapsed().as_millis() as u64
                        })));
                    }

                    // If native host is connected, pull a fresh live observation first
                    if let Some(bridge) = self.desktop_bridge().filter(|b| b.is_connected()) {
                        static VERIFY_SEQ: AtomicU64 = AtomicU64::new(1);
                        let req = DesktopBridgeRequest {
                            request_id: format!(
                                "verify-{}-{}",
                                now_ms(),
                                VERIFY_SEQ.fetch_add(1, Ordering::Relaxed)
                            ),
                            action: "observe".to_string(),
                            params: json!({ "includeScreenshot": false }),
                            timeout_ms: 2_500,
                            exclude_overlay_self: true,
                            gui_lock_token: None,
                            fencing_epoch: None,
                        };
                        let c_clone = cancel_token.cloned();
                        if let Ok(Ok(resp)) = tokio::task::spawn_blocking(move || {
                            bridge.execute_native(req, c_clone.as_ref())
                        })
                        .await
                        {
                            if resp.ok {
                                lock_unpoison(&self.display_state)
                                    .sync_from_native_observation(&resp.payload);
                            }
                        }
                    }

                    samples += 1;
                    let (win_title, elements) = {
                        let disp = lock_unpoison(&self.display_state);
                        let active = disp
                            .windows
                            .iter()
                            .find(|w| w.id == disp.active_window_id)
                            .or_else(|| disp.windows.first());
                        match active {
                            Some(w) => (w.title.clone(), w.elements.clone()),
                            None => (String::new(), Vec::new()),
                        }
                    };

                    if expect
                        .iter()
                        .all(|p| match_state_predicate(p, &win_title, &elements))
                    {
                        consecutive += 1;
                        if consecutive >= stable_needed {
                            let promoted = self.promote_cua_predicate_verified(
                                &win_title,
                                &format!("verify_state satisfied ({} predicate(s), {} samples)", expect.len(), samples),
                            );
                            return Ok(Some(json!({
                                "status": "satisfied",
                                "stable": true,
                                "samples": samples,
                                "windowTitle": win_title,
                                "promotedClaimId": promoted,
                                "elapsedMs": start.elapsed().as_millis() as u64
                            })));
                        }
                    } else {
                        consecutive = 0;
                    }

                    if start.elapsed().as_millis() as u64 >= timeout_ms {
                        return Ok(Some(json!({
                            "status": "unsatisfied",
                            "stable": false,
                            "samples": samples,
                            "windowTitle": win_title,
                            "elapsedMs": start.elapsed().as_millis() as u64
                        })));
                    }
                    tokio::time::sleep(Duration::from_millis(poll_interval_ms)).await;
                }
            }
            "plan_form" | "fill_form" => {
                let allow_submit = args
                    .get("allow_submit")
                    .or_else(|| args.get("submit"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let mut entities: Vec<FormEntity> = args
                    .get("entities")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                if entities.is_empty() {
                    if let Some(raw) = args.get("raw_text").or_else(|| args.get("text")).and_then(Value::as_str) {
                        entities = extract_form_entities(raw);
                    }
                }
                let (form_title, elements) = {
                    let disp = lock_unpoison(&self.display_state);
                    let active = disp
                        .windows
                        .iter()
                        .find(|w| w.id == disp.active_window_id)
                        .or_else(|| disp.windows.first());
                    match active {
                        Some(w) => {
                            let els: Vec<FormElement> = w
                                .elements
                                .iter()
                                .enumerate()
                                .map(|(idx, e)| FormElement {
                                    index: idx,
                                    element_token: format!("s{:08x}:{idx}", disp.frame_seq.max(1)),
                                    role: e.role.clone(),
                                    title: e.label.clone(),
                                    value: Some(e.value.clone()),
                                })
                                .collect();
                            (w.title.clone(), els)
                        }
                        None => (String::new(), Vec::new()),
                    }
                };
                let decisions = plan_form_actions(&elements, &entities, allow_submit)
                    .map_err(|e| e.to_string())?;
                let mut executed = Vec::new();
                let mut settlement_claim_id = None;
                if act == "fill_form" {
                    let guard = match self.claim_cua_mutating_action("fill_form", args) {
                        Ok(g) => g,
                        Err(dedup) => return Ok(Some(dedup)),
                    };
                    settlement_claim_id = Some(guard.claim().claim_id.clone());
                    let live_bridge = self.desktop_bridge().filter(|b| b.is_connected());
                    for d in &decisions {
                        match d.action {
                            FormPlanAction::Fill => {
                                if let Some(val) = d.entity_index.and_then(|i| entities.get(i)) {
                                    if let Some(ref bridge) = live_bridge {
                                        static FORM_SEQ: AtomicU64 = AtomicU64::new(1);
                                        let req = DesktopBridgeRequest {
                                            request_id: format!("form-fill-{}-{}", now_ms(), FORM_SEQ.fetch_add(1, Ordering::Relaxed)),
                                            action: "fill".to_string(),
                                            params: json!({ "som_id": d.element.index + 1, "text": val.value, "delivery_mode": "background_preferred" }),
                                            timeout_ms: 5_000,
                                            exclude_overlay_self: true,
                                            gui_lock_token: self.active_gui_lock_token().map(|(t, _)| t),
                                            fencing_epoch: self.active_gui_lock_token().map(|(_, e)| e),
                                        };
                                        let b_clone = std::sync::Arc::clone(bridge);
                                        let c_clone = cancel_token.cloned();
                                        let resp = tokio::task::spawn_blocking(move || b_clone.execute_native(req, c_clone.as_ref()))
                                            .await
                                            .map_err(|e| format!("fill_form bridge join error: {e}"))??;
                                        if !resp.ok {
                                            return Err(resp.error.unwrap_or_else(|| "fill_form native step failed".into()));
                                        }
                                        executed.push(resp.payload);
                                    } else {
                                        let res = lock_unpoison(&self.display_state).execute_action(&json!({
                                            "action": "fill",
                                            "som_id": d.element.index + 1,
                                            "text": val.value
                                        }))?;
                                        executed.push(res);
                                    }
                                }
                            }
                            FormPlanAction::Check | FormPlanAction::Click => {
                                if let Some(ref bridge) = live_bridge {
                                    static FORM_CLICK_SEQ: AtomicU64 = AtomicU64::new(1);
                                    let req = DesktopBridgeRequest {
                                        request_id: format!("form-click-{}-{}", now_ms(), FORM_CLICK_SEQ.fetch_add(1, Ordering::Relaxed)),
                                        action: "click".to_string(),
                                        params: json!({ "som_id": d.element.index + 1, "delivery_mode": "background_preferred" }),
                                        timeout_ms: 5_000,
                                        exclude_overlay_self: true,
                                        gui_lock_token: self.active_gui_lock_token().map(|(t, _)| t),
                                        fencing_epoch: self.active_gui_lock_token().map(|(_, e)| e),
                                    };
                                    let b_clone = std::sync::Arc::clone(bridge);
                                    let c_clone = cancel_token.cloned();
                                    let resp = tokio::task::spawn_blocking(move || b_clone.execute_native(req, c_clone.as_ref()))
                                        .await
                                        .map_err(|e| format!("fill_form bridge join error: {e}"))??;
                                    if !resp.ok {
                                        return Err(resp.error.unwrap_or_else(|| "fill_form native click failed".into()));
                                    }
                                    executed.push(resp.payload);
                                } else {
                                    let res = lock_unpoison(&self.display_state).execute_action(&json!({
                                        "action": "click",
                                        "som_id": d.element.index + 1
                                    }))?;
                                    executed.push(res);
                                }
                            }
                            FormPlanAction::RequireApproval | FormPlanAction::Skip => {}
                        }
                    }
                    guard.settle(true, executed.len().max(1), false, &format!("fill_form:{}", normalize_form_title(&form_title)));
                }
                Ok(Some(json!({
                    "action": act,
                    "formTitle": normalize_form_title(&form_title),
                    "allowSubmit": allow_submit,
                    "decisions": decisions,
                    "executedCount": executed.len(),
                    "settlementClaimId": settlement_claim_id,
                    "executed": executed
                })))
            }
            "parse_visual_regions" => {
                let min_conf = args
                    .get("min_confidence")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.45);
                let max_regions = args
                    .get("max_regions")
                    .and_then(Value::as_u64)
                    .unwrap_or(64) as usize;
                let (bytes, action_eligible) = if let Some(cap_id) =
                    args.get("capture_id").or_else(|| args.get("captureId")).and_then(Value::as_str)
                {
                    let scope = self.cua_scope_key();
                    let ledger = lock_unpoison(&self.cua_snapshot_ledger);
                    let cap = ledger
                        .get_capture_for_scope(cap_id, &scope)
                        .ok_or_else(|| format!("unknown or cross-scope capture_id '{cap_id}'"))?;
                    (cap.png_bytes.clone(), true)
                } else if let Some(b64) = args
                    .get("png_base64")
                    .or_else(|| args.get("imageBase64"))
                    .and_then(Value::as_str)
                {
                    (decode_base64_std(b64)?, false)
                } else {
                    return Err("parse_visual_regions requires capture_id or png_base64".into());
                };
                let parsed = parse_visual_regions_png(&bytes, min_conf, max_regions, action_eligible)?;
                Ok(Some(serde_json::to_value(parsed).unwrap_or(Value::Null)))
            }
            "pixel_guard" => {
                let b1 = args
                    .get("baseline_png_base64")
                    .and_then(Value::as_str)
                    .ok_or("pixel_guard requires baseline_png_base64")?;
                let b2 = args
                    .get("current_png_base64")
                    .and_then(Value::as_str)
                    .ok_or("pixel_guard requires current_png_base64")?;
                let img1 = decode_png_rgba(&decode_base64_std(b1)?)?;
                let img2 = decode_png_rgba(&decode_base64_std(b2)?)?;
                let x = args.get("x").and_then(Value::as_u64).unwrap_or(0) as u32;
                let y = args.get("y").and_then(Value::as_u64).unwrap_or(0) as u32;
                let half = args.get("crop_half_px").and_then(Value::as_u64).unwrap_or(12) as u32;
                let radius = args.get("search_radius").and_then(Value::as_i64).unwrap_or(10) as i32;
                let verdict: PixelGuardVerdict =
                    evaluate_pixel_guard_rgba(&img1, &img2, x, y, half, radius);
                Ok(Some(json!({ "action": "pixel_guard", "result": verdict })))
            }
            "plan_cursor_motion" => {
                let from_x = args.get("from_x").and_then(Value::as_f64).unwrap_or(0.0);
                let from_y = args.get("from_y").and_then(Value::as_f64).unwrap_or(0.0);
                let to_x = args.get("to_x").or_else(|| args.get("x")).and_then(Value::as_f64).unwrap_or(from_x);
                let to_y = args.get("to_y").or_else(|| args.get("y")).and_then(Value::as_f64).unwrap_or(from_y);
                let style = CursorMotionStyle::parse(args.get("style").and_then(Value::as_str));
                let timing = CursorMotionTiming::parse(args.get("timing").and_then(Value::as_str));
                let custom_ms = args.get("duration_ms").and_then(Value::as_f64);
                let bounds = {
                    let disp = lock_unpoison(&self.display_state);
                    Some((disp.width as f64, disp.height as f64))
                };
                let traj = plan_cursor_trajectory((from_x, from_y), (to_x, to_y), style, timing, custom_ms, bounds);
                Ok(Some(serde_json::to_value(traj).unwrap_or(Value::Null)))
            }
            "cua_policy" => {
                let mut gate = lock_unpoison(&self.cua_capability_gate);
                if let Some(mode_str) = args.get("mode").and_then(Value::as_str) {
                    let mode = CuaPermissionMode::parse(mode_str)?;
                    let manifest: Option<CuaSessionManifest> = args.get("manifest").and_then(|v| serde_json::from_value(v.clone()).ok());
                    let approved = args.get("approve_manifest").and_then(Value::as_bool).unwrap_or(false);
                    gate.configure(mode, manifest, approved, now_ms())?;
                }
                if let Some(pid) = args.get("register_owned_pid").and_then(Value::as_u64) { gate.register_owned_pid(pid as u32); }
                Ok(Some(json!({ "mode": gate.mode.as_str(), "manifestActive": gate.manifest.is_some(), "manifestApproved": gate.manifest_approved, "ownedPidCount": gate.driver_owned_pids.len() })))
            }
            _ => Ok(None),
        }
    }
}
