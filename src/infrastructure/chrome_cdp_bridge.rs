// [LAYER: INFRASTRUCTURE]
//! Live Chrome DevTools Protocol (CDP) + macOS AppleScript fallback browser bridge (`ChromeCdpBrowserBridge`).
//! Delegates WebSocket framing and discovery to [`chrome_cdp_transport`](crate::infrastructure::chrome_cdp_transport).

use crate::domain::interfaces::{IBrowserBridge, IChromeCdpBrowserBridge};
use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_a11y::{execute_cdp_a11y_audit, execute_cdp_a11y_diff, execute_cdp_a11y_query, execute_cdp_a11y_tree, execute_cdp_landmarks_or_jump, resolve_cdp_a11y_ref_center, validate_workspace_upload_path};
use crate::infrastructure::chrome_cdp_broker_client::{cdp_broker_client_enabled, prewarm_cdp_broker_background, try_broker_execute, try_broker_probe_if_running};
use crate::infrastructure::chrome_cdp_input::{build_drag_endpoint_args, dispatch_cdp_drag_sequence, dispatch_cdp_key_chord_strict, dispatch_cdp_mouse_click_sequence, dispatch_cdp_scroll_event, execute_cdp_dialog, execute_cdp_eval, execute_cdp_get_text, execute_cdp_screenshot, execute_cdp_set_file_input, execute_cdp_wait_for, page_identity_from_cdp_snapshot, probe_cdp_page_identity, resolve_tab_target_for_navigation, revalidate_cdp_page_identity_before_input};
use crate::infrastructure::chrome_cdp_keeper::{process_shared_cdp_socket, CdpConnGuard, SharedCdpSocket};
use crate::infrastructure::chrome_cdp_presence::{publish_cdp_generic_action_presence, publish_cdp_resolved_action_presence, publish_cdp_snapshot_focus_presence};
use crate::infrastructure::chrome_cdp_session_pool::{attach_target_pooled, ensure_attached_session_pooled, list_page_targets_synced, send_cdp_tracked, CdpSessionPool};
use crate::infrastructure::chrome_cdp_surface::{finish_cdp_surface_probe, prepare_cdp_surface_probe, resolve_closed_shadow_target_cdp};
use crate::infrastructure::chrome_cdp_tab_ops::{check_post_action_dialog_opened, close_target_gracefully, execute_cdp_cleanup_tabs, execute_cdp_history_or_reload, execute_cdp_managed_navigate, is_safe_cdp_session_retry_action, wait_for_cdp_page_ready_event_driven};
use crate::infrastructure::chrome_cdp_transport::{build_cdp_probe_status_json, discover_chrome_cdp_info, invalidate_chrome_cdp_discovery_cache, is_cdp_hard_locked, lock_cdp_manual, record_cdp_mid_session_drop, unlock_cdp_manual, CdpConnection, CdpDiscoveryInfo, CDP_IO_TIMEOUT};
pub use crate::infrastructure::chrome_cdp_transport::discover_chrome_cdp_ws_url;
use crate::infrastructure::chrome_cdp_ws::CdpLivenessProbe;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
use crate::infrastructure::chrome_macos_fallback::execute_macos_chrome_fallback;
use crate::infrastructure::chrome_outcome_verifier::{attach_fingerprint_to_snapshot, evaluate_with_efficiency_ledger, settle_until_predicate, SettlementBudget};
use crate::infrastructure::cua_live_presence::is_external_human_override_active;
use crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir;
use crate::plumbing::cdp_a11y_scripts::{build_a11y_enriched_som_script, build_a11y_role_resolve_script, build_aria_select_option_script};
use crate::plumbing::cdp_gate_policy::CdpEndpointKind;
use crate::plumbing::cdp_session_state::{classify_cdp_error, CdpBeforeUnloadPolicy, CdpTransportErrorKind};
use crate::plumbing::computer_safety::{inspect_sensitive_desktop_target, SensitiveSurfaceVerdict};
use crate::plumbing::cua_input_primitives::{validate_resolved_element_actionability, BrowserPageIdentity};
use crate::plumbing::cua_outcome_telemetry::{evaluate_click_transition_fp, evaluate_fill_transition, evaluate_generic_action_transition, evaluate_navigation_transition, evaluate_scroll_transition_fp, evaluate_snapshot_novelty, StateFingerprint, TransitionSignal};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::vision_and_dom::{redact_cdp_url, validate_navigation_url};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Concrete pure-Rust live Chrome CDP browser bridge with persistent broker multiplexing & macOS fallback.
pub struct ChromeCdpBrowserBridge {
    workspace_root: PathBuf,
    media_dir: PathBuf,
    socket: Arc<SharedCdpSocket>,
    use_broker: bool,
    use_keeper_grace: bool,
}

impl ChromeCdpBrowserBridge {
    fn with_config(workspace_root: &Path, socket: Arc<SharedCdpSocket>, use_broker: bool, use_keeper_grace: bool) -> Self {
        let workspace_root = std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
        let media_dir = resolve_workspace_runtime_dir(&workspace_root).join("media");
        Self { workspace_root, media_dir, socket, use_broker, use_keeper_grace }
    }

    /// Creates an isolated bridge (used by unit tests); production runtime uses [`Self::shared`].
    pub fn new(workspace_root: &Path) -> Self {
        Self::with_config(workspace_root, Arc::new(SharedCdpSocket::new()), false, false)
    }

    /// Creates an isolated bridge with Background Approval Keeper enabled (used by broker/keeper tests).
    #[cfg(test)]
    pub(crate) fn new_with_keeper_for_test(workspace_root: &Path) -> Self {
        Self::with_config(workspace_root, Arc::new(SharedCdpSocket::new()), false, true)
    }

    /// Creates a workspace-scoped bridge sharing the persistent local CDP broker (or process-wide
    /// shared socket when broker is disabled) so one Chrome "Allow" persists across all bots & restarts.
    pub fn shared(workspace_root: &Path) -> Self {
        let use_broker = cdp_broker_client_enabled();
        if use_broker { prewarm_cdp_broker_background(); }
        Self::with_config(workspace_root, process_shared_cdp_socket(), use_broker, true)
    }

    /// Creates a workspace-scoped bridge executing directly inside the local CDP broker daemon.
    pub(crate) fn with_broker_socket(workspace_root: &Path, socket: Arc<SharedCdpSocket>) -> Self {
        Self::with_config(workspace_root, socket, false, true)
    }

    fn record_page_identity(&self, tid: &str, id: BrowserPageIdentity) { lock_unpoison(&self.socket.session_pool).set_page_identity(tid, id); }
    fn get_target_fp(&self, tid: &str) -> StateFingerprint { lock_unpoison(&self.socket.session_pool).get_fp(tid) }
    fn revalidate_before_input(&self, conn: &mut CdpConnection, tid: &str, sid: &str, args: &Value, cancel: Option<&CancellationToken>) -> Result<BrowserPageIdentity, String> {
        let prev = lock_unpoison(&self.socket.session_pool).get_page_identity(tid);
        revalidate_cdp_page_identity_before_input(conn, tid, sid, prev.as_ref(), args, cancel)
    }

    fn snapshot_cdp_fp(&self, conn: &mut CdpConnection, tid: &str, sid: &str, max_el: usize, fetch_loader: bool, cancel: Option<&CancellationToken>) -> Result<(Value, StateFingerprint), String> {
        let mut snap = self.eval_json(conn, sid, &build_a11y_enriched_som_script(max_el), cancel)?;
        let fp = attach_fingerprint_to_snapshot(&mut snap);
        let cached_loader = {
            let mut pool = lock_unpoison(&self.socket.session_pool);
            pool.set_fp(tid, fp.clone());
            if fetch_loader {
                None
            } else {
                pool.get_page_identity(tid).filter(|prev| !prev.loader_id.is_empty()).map(|prev| prev.loader_id)
            }
        };
        let loader_id = match cached_loader {
            Some(lid) => lid,
            None => send_cdp_tracked(conn, &self.socket.session_pool, "Page.getFrameTree", json!({}), Some(sid), Duration::from_secs(2), CdpBeforeUnloadPolicy::Accept, cancel)
                .ok()
                .and_then(|(ft, _)| ft.pointer("/frameTree/frame/loaderId").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_default(),
        };
        let pid = page_identity_from_cdp_snapshot(tid, &snap, &loader_id);
        if let Some(o) = snap.as_object_mut() { o.insert("pageIdentity".into(), serde_json::to_value(&pid).unwrap_or_else(|_| json!({}))); }
        self.record_page_identity(tid, pid);
        Ok((snap, fp))
    }

    /// Returns the private external media directory used for browser screenshots.
    pub fn media_dir(&self) -> &Path { &self.media_dir }

    /// Confines a file-upload path to the workspace root and blocks credential/secret files fail-closed.
    pub fn validate_upload_path(&self, raw_path: &str) -> Result<PathBuf, String> { validate_workspace_upload_path(&self.workspace_root, raw_path) }

    fn ensure_connected_split_phase(&self, explicit: bool, force: bool, unlock: bool, hs_ms: u64, cancel: Option<&CancellationToken>) -> Result<(), String> {
        if self.socket.connected_atomic.load(Ordering::Acquire) && lock_unpoison(&self.socket.conn).is_some() { return Ok(()); }
        if explicit || force { invalidate_chrome_cdp_discovery_cache(); }
        let info = discover_chrome_cdp_info().ok_or_else(|| "CHROME_CDP_UNAVAILABLE: No live Chrome DevToolsActivePort or port 9222 found".to_string())?;
        self.ensure_connected_with_info_split(&info, explicit, force, unlock, hs_ms, cancel)
    }

    pub(crate) fn ensure_connected_with_info_split(&self, info: &CdpDiscoveryInfo, explicit: bool, force: bool, unlock: bool, hs_ms: u64, cancel: Option<&CancellationToken>) -> Result<(), String> {
        self.socket.connect_split_phase(info, explicit, force, unlock, hs_ms, self.use_keeper_grace, cancel)
    }

    fn list_page_targets(&self, conn: &mut CdpConnection, cancel: Option<&CancellationToken>) -> Result<Vec<Value>, String> {
        list_page_targets_synced(conn, &self.socket.session_pool, cancel)
    }

    fn attach_target(&self, conn: &mut CdpConnection, target_id: &str, activate: bool, cancel: Option<&CancellationToken>) -> Result<String, String> {
        attach_target_pooled(conn, &self.socket.session_pool, target_id, activate, cancel)
    }

    fn ensure_attached_session(&self, conn: &mut CdpConnection, args: &Value, cancel: Option<&CancellationToken>) -> Result<(String, String), String> {
        ensure_attached_session_pooled(conn, &self.socket.session_pool, args, cancel)
    }

    fn eval_json(&self, conn: &mut CdpConnection, sid: &str, expr: &str, cancel: Option<&CancellationToken>) -> Result<Value, String> {
        let (res, _) = send_cdp_tracked(conn, &self.socket.session_pool, "Runtime.evaluate", json!({ "expression": expr, "returnByValue": true, "awaitPromise": true }), Some(sid), CDP_IO_TIMEOUT, CdpBeforeUnloadPolicy::Accept, cancel)?;
        if let Some(exc) = res.get("exceptionDetails") {
            let desc = exc.pointer("/exception/description").or_else(|| exc.get("text")).and_then(Value::as_str).unwrap_or("JavaScript evaluation exception");
            return Err(format!("Browser JS error: {desc}"));
        }
        Ok(res.pointer("/result/value").cloned().unwrap_or(Value::Null))
    }

    fn execute_cdp_action(&self, conn: &mut CdpConnection, action: &str, args: &Value, cancel: Option<&CancellationToken>) -> Result<Value, String> {
        if crate::plumbing::cua_factory::browser_action_requires_human_override(action) {
            if let Some(reason) = is_external_human_override_active() {
                return Err(format!("human_has_control: Human Override is active ({reason})."));
            }
            if !matches!(action, "click" | "double_click" | "triple_click" | "right_click" | "middle_click" | "drag" | "hover" | "fill" | "type") {
                publish_cdp_generic_action_presence(action, args);
            }
        }
        match action {
            "status" | "probe" => {
                let tabs = self.list_page_targets(conn, cancel)?;
                let health = self.socket.session_health_snapshot();
                Ok(json!({ "backend": "chrome_cdp", "connected": true, "wsEndpoint": redact_cdp_url(&conn.ws_url), "attachedTargetId": conn.attached_target_id, "tabCount": tabs.len(), "tabs": tabs, "sessionHealth": health }))
            }
            "tabs" | "list_tabs" => {
                let tabs = self.list_page_targets(conn, cancel)?;
                let managed = lock_unpoison(&self.socket.session_pool).managed_target_ids_vec().len();
                Ok(json!({ "backend": "chrome_cdp", "tabCount": tabs.len(), "managedTabCount": managed, "managedTabCap": CdpSessionPool::max_managed_tabs(), "tabs": tabs }))
            }
            "cleanup_tabs" => execute_cdp_cleanup_tabs(conn, &self.socket.session_pool, args, cancel),
            "a11y_tree" | "a11y_snapshot" | "accessibility_tree" => {
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                if let Ok(pid) = probe_cdp_page_identity(conn, &tid, &sid, cancel) { self.record_page_identity(&tid, pid); }
                execute_cdp_a11y_tree(conn, &tid, &sid, args, cancel)
            }
            "a11y_diff" => {
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                if let Ok(pid) = probe_cdp_page_identity(conn, &tid, &sid, cancel) { self.record_page_identity(&tid, pid); }
                execute_cdp_a11y_diff(conn, &tid, &sid, args, cancel)
            }
            "a11y_audit" => {
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                execute_cdp_a11y_audit(conn, &tid, &sid, args, cancel)
            }
            "a11y_query" | "find_by_role" => {
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                if let Ok(pid) = probe_cdp_page_identity(conn, &tid, &sid, cancel) { self.record_page_identity(&tid, pid); }
                execute_cdp_a11y_query(conn, &tid, &sid, args, cancel)
            }
            "landmarks" | "jump_landmark" => {
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                if let Ok(pid) = probe_cdp_page_identity(conn, &tid, &sid, cancel) { self.record_page_identity(&tid, pid); }
                execute_cdp_landmarks_or_jump(conn, &tid, &sid, action, args, cancel)
            }
            "reopen_closed_tab" => {
                let (_tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let _ = dispatch_cdp_key_chord_strict(conn, &sid, if cfg!(target_os = "macos") { "Cmd+Shift+t" } else { "Ctrl+Shift+t" }, cancel)?;
                Ok(json!({ "backend": "chrome_cdp", "action": "reopen_closed_tab", "ok": true }))
            }
            "next_tab" | "prev_tab" | "previous_tab" | "last_tab" | "switch_tab_index" | "switch_tab_by_query" => {
                let tabs = self.list_page_targets(conn, cancel)?;
                let (tid, title, url) = resolve_tab_target_for_navigation(&tabs, action, args)?;
                let sid = self.attach_target(conn, &tid, true, cancel)?;
                let pid = probe_cdp_page_identity(conn, &tid, &sid, cancel).unwrap_or_else(|_| crate::plumbing::cua_input_primitives::build_page_identity(&tid, &url, &title, "", "complete", false));
                self.record_page_identity(&tid, pid.clone());
                Ok(json!({ "backend": "chrome_cdp", "action": action, "ok": true, "targetId": tid, "title": pid.title, "url": pid.url, "pageIdentity": pid, "tabCount": tabs.len() }))
            }
            "attach" | "select_tab" | "snapshot" | "dom" | "observe" => {
                let t0 = Instant::now();
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let max_el = args.get("max_elements").and_then(Value::as_u64).unwrap_or(64) as usize;
                let (mut snap, fp) = self.snapshot_cdp_fp(conn, &tid, &sid, max_el, true, cancel)?;
                publish_cdp_snapshot_focus_presence(&snap, true);
                let elapsed = t0.elapsed().as_millis() as u64;
                let (verdict, eff) = evaluate_with_efficiency_ledger(|l| evaluate_snapshot_novelty(l, &fp.combined_hash, elapsed));
                if let Some(o) = snap.as_object_mut() {
                    o.insert("backend".into(), json!("chrome_cdp"));
                    o.insert("targetId".into(), json!(tid));
                    o.insert("transitionVerdict".into(), serde_json::to_value(&verdict).unwrap_or_else(|_| json!({})));
                    o.insert("efficiency".into(), eff);
                }
                Ok(snap)
            }
            "navigate" | "goto" | "open" => {
                let t0 = Instant::now();
                let url = args.get("url").and_then(Value::as_str).ok_or_else(|| "Missing 'url' for browser navigate".to_string())?;
                let validated = validate_navigation_url(url)?;
                let open_new = args.get("new_tab").or_else(|| args.get("newTab")).and_then(Value::as_bool).unwrap_or(false);
                let before_fp = conn.attached_target_id.as_deref().map(|t| self.get_target_fp(t)).unwrap_or_default();
                let nav = execute_cdp_managed_navigate(conn, &self.socket.session_pool, &validated, open_new, args, cancel)?;
                let max_el = args.get("max_elements").and_then(Value::as_u64).unwrap_or(64) as usize;
                let (mut snap, after_fp) = self.snapshot_cdp_fp(conn, &nav.target_id, &nav.session_id, max_el, true, cancel)?;
                let elapsed = t0.elapsed().as_millis() as u64;
                let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
                    evaluate_navigation_transition(l, action, &validated, &before_fp, &after_fp, 1, elapsed, elapsed)
                });
                if let Some(o) = snap.as_object_mut() {
                    o.insert("backend".into(), json!("chrome_cdp"));
                    o.insert("targetId".into(), json!(nav.target_id));
                    o.insert("reusedExistingTab".into(), json!(nav.reused_existing));
                    o.insert("tabReuseReason".into(), json!(nav.reuse_reason));
                    if let Some(ref rid) = nav.reclaimed_target_id { o.insert("reclaimedTabId".into(), json!(rid)); }
                    if !nav.auto_handled_dialogs.is_empty() { o.insert("autoHandledDialogs".into(), json!(nav.auto_handled_dialogs)); }
                    o.insert("transitionVerdict".into(), serde_json::to_value(&verdict).unwrap_or_else(|_| json!({})));
                    o.insert("efficiency".into(), eff);
                }
                Ok(snap)
            }
            "click" | "double_click" | "triple_click" | "right_click" | "middle_click" | "hover" => {
                let t0 = Instant::now();
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let before_fp = self.get_target_fp(&tid);
                let (x, y, mut resolved_meta) = self.resolve_click_target(conn, &tid, &sid, args, false, false, cancel)?;
                let pending_surface = prepare_cdp_surface_probe(conn, &sid, action, (x, y), None, &mut resolved_meta, args, cancel)?;
                self.check_browser_safety(action, &resolved_meta, None)?;
                let _live_id_post = self.revalidate_before_input(conn, &tid, &sid, args, cancel)?;
                publish_cdp_resolved_action_presence(action, args, &resolved_meta, x, y);
                let (modifiers, dispatched_events) = dispatch_cdp_mouse_click_sequence(conn, &sid, action, x, y, args, cancel)?;
                let observe_after = args.get("observe_after").or_else(|| args.get("observeAfter")).and_then(Value::as_bool).unwrap_or(true);
                if action != "hover" && !observe_after {
                    return Ok(json!({ "backend": "chrome_cdp", "action": action, "ok": true, "x": x, "y": y, "modifiers": modifiers, "dispatchedEvents": dispatched_events, "target": resolved_meta, "observedAfter": false }));
                }
                if action != "hover" {
                    if let Some(dlg) = check_post_action_dialog_opened(conn, &self.socket.session_pool, &sid) {
                        return Ok(json!({ "backend": "chrome_cdp", "action": action, "ok": true, "x": x, "y": y, "modifiers": modifiers, "dispatchedEvents": dispatched_events, "target": resolved_meta, "dialogOpened": dlg }));
                    }
                    let surface_verdict = finish_cdp_surface_probe(conn, &sid, pending_surface, cancel);
                    let visual_changed = surface_verdict.as_ref().is_some_and(|v| v.visual_delta_verified);
                    let settled = settle_until_predicate(
                        SettlementBudget::for_click(), cancel, true,
                        |_| self.snapshot_cdp_fp(conn, &tid, &sid, 64, false, cancel).ok(),
                        |(_, fp)| visual_changed || !before_fp.is_valid() || !before_fp.diff_signals(fp).is_empty(),
                    );
                    if let Some(err) = settled.aborted_reason { return Err(err); }
                    let (post_snap, after_fp) = match settled.value {
                        Some((s, fp)) => { publish_cdp_snapshot_focus_presence(&s, false); (Some(s), fp) }
                        None => (None, StateFingerprint::default()),
                    };
                    let role = resolved_meta.get("role").and_then(Value::as_str).unwrap_or("");
                    let label = resolved_meta.get("label").and_then(Value::as_str).unwrap_or("");
                    let elapsed = t0.elapsed().as_millis() as u64;
                    let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
                        if visual_changed {
                            evaluate_generic_action_transition(l, action, label, Some(TransitionSignal::CanvasVisualDelta), &before_fp, &after_fp, settled.attempts.max(1), settled.elapsed_ms, elapsed)
                        } else {
                            evaluate_click_transition_fp(l, role, label, None, None, &before_fp, &after_fp, settled.attempts.max(1), settled.elapsed_ms, elapsed)
                        }
                    });
                    return Ok(json!({
                        "backend": "chrome_cdp", "action": action, "ok": true, "x": x, "y": y,
                        "modifiers": modifiers, "dispatchedEvents": dispatched_events,
                        "target": resolved_meta, "surfaceVerification": surface_verdict,
                        "transitionVerdict": verdict, "efficiency": eff, "postSnapshot": post_snap
                    }));
                }
                Ok(json!({ "backend": "chrome_cdp", "action": action, "ok": true, "x": x, "y": y, "modifiers": modifiers, "target": resolved_meta }))
            }
            "drag" => {
                let t0 = Instant::now();
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let live_id = self.revalidate_before_input(conn, &tid, &sid, args, cancel)?;
                let before_fp = self.get_target_fp(&tid);
                let from_args = build_drag_endpoint_args(args, "from");
                let to_args = build_drag_endpoint_args(args, "to");
                let (fx, fy, mut from_meta) = self.resolve_click_target(conn, &tid, &sid, &from_args, false, false, cancel)?;
                let (tx, ty, to_meta) = self.resolve_click_target(conn, &tid, &sid, &to_args, false, false, cancel)?;
                let pending_surface = prepare_cdp_surface_probe(conn, &sid, "drag", (fx, fy), Some((tx, ty)), &mut from_meta, args, cancel)?;
                self.check_browser_safety("drag", &from_meta, None)?;
                self.check_browser_safety("drag", &to_meta, None)?;
                let _live_post = self.revalidate_before_input(conn, &tid, &sid, args, cancel)?;
                publish_cdp_resolved_action_presence("drag", args, &to_meta, tx, ty);
                let is_html5 = from_meta.get("isDraggable").and_then(Value::as_bool).unwrap_or(false);
                let (modifiers, waypoints) = dispatch_cdp_drag_sequence(conn, &tid, &sid, (fx, fy), (tx, ty), Some(&live_id), is_html5, args, cancel)?;
                let surface_verdict = finish_cdp_surface_probe(conn, &sid, pending_surface, cancel);
                let visual_changed = surface_verdict.as_ref().is_some_and(|v| v.visual_delta_verified);
                let settled = settle_until_predicate(
                    SettlementBudget::for_click(), cancel, true,
                    |_| self.snapshot_cdp_fp(conn, &tid, &sid, 64, false, cancel).ok(),
                    |(_, fp)| visual_changed || !before_fp.is_valid() || !before_fp.diff_signals(fp).is_empty(),
                );
                if let Some(err) = settled.aborted_reason { return Err(err); }
                let (post_snap, after_fp) = match settled.value { Some((s, fp)) => { publish_cdp_snapshot_focus_presence(&s, false); (Some(s), fp) } None => (None, StateFingerprint::default()) };
                let elapsed = t0.elapsed().as_millis() as u64;
                let lbl = from_meta.get("label").and_then(Value::as_str).unwrap_or("element");
                let extra_sig = if visual_changed { Some(TransitionSignal::CanvasVisualDelta) } else { None };
                let (verdict, eff) = evaluate_with_efficiency_ledger(|l| evaluate_generic_action_transition(l, "drag", lbl, extra_sig, &before_fp, &after_fp, settled.attempts.max(1), settled.elapsed_ms, elapsed));
                Ok(json!({ "backend": "chrome_cdp", "action": "drag", "ok": true, "from": [fx, fy], "to": [tx, ty], "waypoints": waypoints, "modifiers": modifiers, "fromTarget": from_meta, "toTarget": to_meta, "surfaceVerification": surface_verdict, "transitionVerdict": verdict, "efficiency": eff, "postSnapshot": post_snap }))
            }
            "fill" | "type" => {
                let t0 = Instant::now();
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let text = args.get("text").or_else(|| args.get("value")).and_then(Value::as_str).ok_or("Missing 'text' for browser fill/type")?;
                let is_blind = args.get("blindKeychainFill").and_then(Value::as_bool).unwrap_or(false);
                let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(action == "fill");
                let (x, y, resolved_meta) = self.resolve_click_target(conn, &tid, &sid, args, true, false, cancel)?;
                validate_resolved_element_actionability(action, &resolved_meta, args)?;
                self.check_browser_safety(action, &resolved_meta, if is_blind { None } else { Some(text) })?;
                let _live_post = self.revalidate_before_input(conn, &tid, &sid, args, cancel)?;
                publish_cdp_resolved_action_presence(action, args, &resolved_meta, x, y);
                conn.send_cdp("Input.dispatchMouseEvent", json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "buttons": 1, "clickCount": 1 }), Some(&sid), Duration::from_secs(5), cancel)?;
                conn.send_cdp("Input.dispatchMouseEvent", json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "buttons": 0, "clickCount": 1 }), Some(&sid), Duration::from_secs(5), cancel)?;
                if clear {
                    let _ = dispatch_cdp_key_chord_strict(conn, &sid, if cfg!(target_os = "macos") { "Cmd+A" } else { "Ctrl+A" }, cancel);
                    let _ = dispatch_cdp_key_chord_strict(conn, &sid, "Backspace", cancel);
                }
                conn.send_cdp("Input.insertText", json!({ "text": text }), Some(&sid), Duration::from_secs(5), cancel)?;
                let expected_chars = text.chars().count();
                let check_res = settle_until_predicate(
                    SettlementBudget::for_fill(),
                    cancel,
                    true,
                    |_| self.eval_json(conn, &sid, "(() => { const a = document.activeElement; if (!a) return null; const v = ('value' in a ? String(a.value || '') : String(a.textContent || '')); return { len: v.length, has: v.length > 0 }; })()", cancel).ok(),
                    |v| v.get("len").and_then(Value::as_u64).is_some_and(|n| n as usize >= expected_chars),
                );
                let obs_len = check_res.value.as_ref().and_then(|v| v.get("len").and_then(Value::as_u64)).map(|n| n as usize);
                let verified = obs_len.map(|n| n >= expected_chars || (expected_chars == 0 && n == 0));
                let lbl = resolved_meta.get("label").and_then(Value::as_str).unwrap_or("focused_element");
                let elapsed = t0.elapsed().as_millis() as u64;
                let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
                    evaluate_fill_transition(l, lbl, verified, obs_len, expected_chars, check_res.attempts.max(1), check_res.elapsed_ms, elapsed)
                });
                Ok(json!({
                    "backend": "chrome_cdp", "action": action, "ok": true, "x": x, "y": y, "cleared": clear,
                    "typedChars": expected_chars, "target": resolved_meta, "transitionVerdict": verdict, "efficiency": eff
                }))
            }
            "select_option" => {
                let t0 = Instant::now();
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let before_fp = self.get_target_fp(&tid);
                let _live_id = self.revalidate_before_input(conn, &tid, &sid, args, cancel)?;
                let desired = args.get("value").or_else(|| args.get("text")).or_else(|| args.get("option")).or_else(|| args.get("label")).and_then(Value::as_str).ok_or("Missing 'value' or 'label' for select_option")?;
                let sel = args.get("selector").and_then(Value::as_str).filter(|s| !s.is_empty());
                let lbl = args.get("label").or_else(|| args.get("name")).and_then(Value::as_str).filter(|s| !s.is_empty());
                let lm = args.get("landmark").and_then(Value::as_str).filter(|s| !s.is_empty());
                if let Some(aref) = args.get("a11y_ref").or_else(|| args.get("a11yRef")).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    if let Ok((cx, cy, _)) = resolve_cdp_a11y_ref_center(conn, &tid, &sid, Some(aref), None, false, cancel) {
                        let _ = conn.send_cdp("Input.dispatchMouseEvent", json!({ "type": "mousePressed", "x": cx, "y": cy, "button": "left", "buttons": 1, "clickCount": 1 }), Some(&sid), Duration::from_secs(3), cancel);
                        let _ = conn.send_cdp("Input.dispatchMouseEvent", json!({ "type": "mouseReleased", "x": cx, "y": cy, "button": "left", "buttons": 0, "clickCount": 1 }), Some(&sid), Duration::from_secs(3), cancel);
                    }
                }
                let script = build_aria_select_option_script(sel, lbl, lm, desired);
                let mut res = self.eval_json(conn, &sid, &script, cancel)?;
                let ok_sel = res.get("ok").and_then(Value::as_bool) == Some(true);
                let observe_after = args.get("observe_after").or_else(|| args.get("observeAfter")).and_then(Value::as_bool).unwrap_or(true);
                let after_fp = if observe_after { self.snapshot_cdp_fp(conn, &tid, &sid, 64, false, cancel).map(|(_, fp)| fp).unwrap_or_default() } else { before_fp.clone() };
                let elapsed = t0.elapsed().as_millis() as u64;
                let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
                    evaluate_generic_action_transition(l, "select_option", desired, if ok_sel { Some(TransitionSignal::OptionSelected) } else { None }, &before_fp, &after_fp, 1, elapsed, elapsed)
                });
                if let Some(o) = res.as_object_mut() {
                    o.insert("backend".into(), json!("chrome_cdp"));
                    o.insert("action".into(), json!("select_option"));
                    o.insert("transitionVerdict".into(), serde_json::to_value(&verdict).unwrap_or_else(|_| json!({})));
                    o.insert("efficiency".into(), eff);
                }
                Ok(res)
            }
            "upload_file" => {
                let t0 = Instant::now();
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let before_fp = self.get_target_fp(&tid);
                let _live_id = self.revalidate_before_input(conn, &tid, &sid, args, cancel)?;
                let raw_path = args.get("file_path").or_else(|| args.get("path")).and_then(Value::as_str).ok_or("Missing 'file_path' for upload_file")?;
                let safe_path = self.validate_upload_path(raw_path)?;
                let selector = args.get("selector").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("input[type=\"file\"]");
                execute_cdp_set_file_input(conn, &sid, selector, &safe_path, cancel)?;
                let observe_after = args.get("observe_after").or_else(|| args.get("observeAfter")).and_then(Value::as_bool).unwrap_or(true);
                let after_fp = if observe_after { self.snapshot_cdp_fp(conn, &tid, &sid, 64, false, cancel).map(|(_, fp)| fp).unwrap_or_default() } else { before_fp.clone() };
                let elapsed = t0.elapsed().as_millis() as u64;
                let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
                    evaluate_generic_action_transition(l, "upload_file", selector, Some(TransitionSignal::FileUploaded), &before_fp, &after_fp, 1, elapsed, elapsed)
                });
                Ok(json!({ "backend": "chrome_cdp", "action": "upload_file", "ok": true, "selector": selector, "filePath": safe_path.display().to_string(), "transitionVerdict": verdict, "efficiency": eff }))
            }
            "get_text" => {
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                execute_cdp_get_text(conn, &tid, &sid, args, cancel)
            }
            "press" | "key" => {
                let t0 = Instant::now();
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let before_fp = self.get_target_fp(&tid);
                let _live_id = self.revalidate_before_input(conn, &tid, &sid, args, cancel)?;
                let spec = args.get("keys").or_else(|| args.get("key")).or_else(|| args.get("text")).and_then(Value::as_str).unwrap_or("Enter");
                let key_meta = dispatch_cdp_key_chord_strict(conn, &sid, spec, cancel)?;
                if let Some(dlg) = check_post_action_dialog_opened(conn, &self.socket.session_pool, &sid) {
                    return Ok(json!({ "backend": "chrome_cdp", "action": "press", "ok": true, "key": spec, "dispatchedKey": key_meta, "dialogOpened": dlg }));
                }
                if args.get("observe_after").or_else(|| args.get("observeAfter")).and_then(Value::as_bool) == Some(false) {
                    return Ok(json!({ "backend": "chrome_cdp", "action": "press", "ok": true, "key": spec, "dispatchedKey": key_meta, "observedAfter": false }));
                }
                let post = settle_until_predicate(
                    SettlementBudget::for_key_press(),
                    cancel,
                    true,
                    |_| self.snapshot_cdp_fp(conn, &tid, &sid, 64, false, cancel).ok(),
                    |(_, fp)| !before_fp.is_valid() || !before_fp.diff_signals(fp).is_empty(),
                );
                let (post_snap, after_fp) = match post.value { Some((s, fp)) => (Some(s), fp), None => (None, StateFingerprint::default()) };
                let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
                    evaluate_generic_action_transition(l, "press", spec, None, &before_fp, &after_fp, post.attempts.max(1), post.elapsed_ms, t0.elapsed().as_millis() as u64)
                });
                Ok(json!({ "backend": "chrome_cdp", "action": "press", "ok": true, "key": spec, "dispatchedKey": key_meta, "transitionVerdict": verdict, "efficiency": eff, "postSnapshot": post_snap }))
            }
            "scroll" => {
                let t0 = Instant::now();
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let before_fp = self.get_target_fp(&tid);
                let _live_id = self.revalidate_before_input(conn, &tid, &sid, args, cancel)?;
                let dx = args.get("delta_x").or_else(|| args.get("deltaX")).and_then(Value::as_i64).unwrap_or(0);
                let dy = args.get("delta_y").or_else(|| args.get("deltaY")).and_then(Value::as_i64).unwrap_or(500);
                let x = args.get("x").and_then(Value::as_f64).unwrap_or(400.0);
                let y = args.get("y").and_then(Value::as_f64).unwrap_or(400.0);
                let modifiers = dispatch_cdp_scroll_event(conn, &sid, x, y, dx, dy, args, cancel)?;
                if args.get("observe_after").or_else(|| args.get("observeAfter")).and_then(Value::as_bool) == Some(false) {
                    return Ok(json!({ "backend": "chrome_cdp", "action": "scroll", "ok": true, "deltaX": dx, "deltaY": dy, "modifiers": modifiers, "observedAfter": false }));
                }
                let post = settle_until_predicate(
                    SettlementBudget::for_scroll(),
                    cancel,
                    true,
                    |_| self.snapshot_cdp_fp(conn, &tid, &sid, 64, false, cancel).ok(),
                    |(_, fp)| !before_fp.is_valid() || !before_fp.diff_signals(fp).is_empty(),
                );
                let (post_snap, after_fp) = match post.value { Some((s, fp)) => (Some(s), fp), None => (None, StateFingerprint::default()) };
                let (verdict, eff) = evaluate_with_efficiency_ledger(|l| {
                    evaluate_scroll_transition_fp(l, dy, &before_fp, &after_fp, post.attempts.max(1), post.elapsed_ms, t0.elapsed().as_millis() as u64)
                });
                Ok(json!({
                    "backend": "chrome_cdp", "action": "scroll", "ok": true, "deltaX": dx, "deltaY": dy, "modifiers": modifiers,
                    "offscreenAbove": after_fp.offscreen_above, "offscreenBelow": after_fp.offscreen_below,
                    "transitionVerdict": verdict, "efficiency": eff, "postSnapshot": post_snap
                }))
            }
            "wait_for" => { let (_tid, sid) = self.ensure_attached_session(conn, args, cancel)?; execute_cdp_wait_for(conn, &sid, args, cancel) }
            "screenshot" => { let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?; execute_cdp_screenshot(conn, &self.media_dir, &tid, &sid, args, cancel) }
            "eval" | "evaluate" => { let (_tid, sid) = self.ensure_attached_session(conn, args, cancel)?; execute_cdp_eval(conn, &sid, args, cancel) }
            "dialog" => {
                let (_tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let res = execute_cdp_dialog(conn, &sid, args, cancel)?;
                conn.clear_pending_dialog(&sid);
                lock_unpoison(&self.socket.session_pool).clear_pending_dialog(&sid);
                Ok(res)
            }
            "new_tab" => {
                let url = args.get("url").and_then(Value::as_str).unwrap_or("about:blank");
                let validated = if url == "about:blank" { url.to_string() } else { validate_navigation_url(url)? };
                let nav = execute_cdp_managed_navigate(conn, &self.socket.session_pool, &validated, true, args, cancel)?;
                Ok(json!({
                    "backend": "chrome_cdp", "action": "new_tab", "targetId": nav.target_id,
                    "url": redact_cdp_url(&validated), "reusedExistingTab": nav.reused_existing,
                    "tabReuseReason": nav.reuse_reason, "reclaimedTabId": nav.reclaimed_target_id,
                    "autoHandledDialogs": nav.auto_handled_dialogs
                }))
            }
            "close_tab" => {
                let tid = args.get("target_id").or_else(|| args.get("targetId")).and_then(Value::as_str).map(str::to_string).or_else(|| conn.attached_target_id.clone()).ok_or("No target_id to close")?;
                let policy = CdpBeforeUnloadPolicy::parse(args.get("beforeunload").or_else(|| args.get("handle_beforeunload")).and_then(Value::as_str));
                let dialogs = close_target_gracefully(conn, &self.socket.session_pool, &tid, policy, cancel)?;
                Ok(json!({ "backend": "chrome_cdp", "action": "close_tab", "closedTargetId": tid, "autoHandledDialogs": dialogs }))
            }
            "back" | "forward" | "reload" => {
                let t0 = Instant::now();
                let (tid, sid) = self.ensure_attached_session(conn, args, cancel)?;
                let before_fp = self.get_target_fp(&tid);
                let dialogs = execute_cdp_history_or_reload(conn, &self.socket.session_pool, &sid, action, args, cancel)?;
                let (post_snap, after_fp) = self.snapshot_cdp_fp(conn, &tid, &sid, 64, true, cancel).map(|(s, fp)| (Some(s), fp)).unwrap_or((None, StateFingerprint::default()));
                let elapsed = t0.elapsed().as_millis() as u64;
                let (verdict, eff) = evaluate_with_efficiency_ledger(|l| evaluate_navigation_transition(l, action, "", &before_fp, &after_fp, 1, elapsed, elapsed));
                Ok(json!({ "backend": "chrome_cdp", "action": action, "ok": true, "autoHandledDialogs": dialogs, "transitionVerdict": verdict, "efficiency": eff, "postSnapshot": post_snap }))
            }
            "validate_url" => {
                let url = args.get("url").and_then(Value::as_str).unwrap_or("");
                match validate_navigation_url(url) {
                    Ok(clean) => Ok(json!({ "backend": "chrome_cdp", "valid": true, "url": redact_cdp_url(&clean) })),
                    Err(reason) => Ok(json!({ "backend": "chrome_cdp", "valid": false, "reason": reason })),
                }
            }
            other => Err(format!("Unsupported live browser_use action '{other}'")),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_click_target(&self, conn: &mut CdpConnection, tid: &str, sid: &str, args: &Value, focus: bool, clear: bool, cancel: Option<&CancellationToken>) -> Result<(f64, f64, Value), String> {
        let a11y_ref = args.get("a11y_ref").or_else(|| args.get("a11yRef")).and_then(Value::as_str).filter(|s| !s.is_empty());
        let backend_id = args.get("backend_node_id").or_else(|| args.get("backendDOMNodeId")).and_then(Value::as_i64);
        if a11y_ref.is_some() || backend_id.is_some() {
            return resolve_cdp_a11y_ref_center(conn, tid, sid, a11y_ref, backend_id, focus, cancel);
        }
        let som_id = args.get("som_id").or_else(|| args.get("somId")).and_then(Value::as_u64).filter(|&id| id > 0);
        let selector = args.get("selector").or_else(|| args.get("element_id")).and_then(Value::as_str).filter(|s| !s.is_empty());
        let label = args.get("name").or_else(|| args.get("label")).and_then(Value::as_str).filter(|s| !s.is_empty());
        let role = args.get("role").and_then(Value::as_str).filter(|s| !s.is_empty());
        let landmark = args.get("landmark").and_then(Value::as_str).filter(|s| !s.is_empty());
        let nth = args.get("nth").and_then(Value::as_u64).unwrap_or(0) as usize;
        if som_id.is_none() && selector.is_none() && label.is_none() && role.is_none() {
            if let (Some(x), Some(y)) = (args.get("x").and_then(Value::as_f64), args.get("y").and_then(Value::as_f64)) {
                if x > 0.0 || y > 0.0 {
                    return Ok((x, y, json!({ "source": "coordinates", "x": x, "y": y })));
                }
            }
            return Err("Specify a11y_ref, role+name, som_id, selector, label, or non-zero (x, y) coordinates".to_string());
        }
        let res = self.eval_json(conn, sid, &build_a11y_role_resolve_script(som_id, selector, label, role, landmark, nth, focus, clear), cancel)?;
        if res.get("found").and_then(Value::as_bool) != Some(true) {
            if let Ok(Some(hit)) = resolve_closed_shadow_target_cdp(conn, sid, selector, label, role, nth, cancel) {
                return Ok(hit);
            }
            return Err(format!("Element not found in live Chrome DOM (role={role:?}, name={label:?}, landmark={landmark:?}, som_id={som_id:?}, selector={selector:?})"));
        }
        Ok((res.get("x").and_then(Value::as_f64).unwrap_or(0.0), res.get("y").and_then(Value::as_f64).unwrap_or(0.0), res))
    }

    fn check_browser_safety(&self, action: &str, target: &Value, payload_text: Option<&str>) -> Result<(), String> {
        let role = target.get("role").and_then(Value::as_str).unwrap_or("");
        let label = target.get("label").and_then(Value::as_str).unwrap_or("");
        let eff_role = if target.get("isPassword").and_then(Value::as_bool).unwrap_or(false) { "password" } else { role };
        match inspect_sensitive_desktop_target("Google Chrome", "", eff_role, label, action, payload_text) {
            SensitiveSurfaceVerdict::RequireApproval { reason, .. } => Err(format!("sensitive_surface_approval_required: {reason}")),
            SensitiveSurfaceVerdict::Block { reason, .. } => Err(format!("sensitive_surface_blocked: {reason}")),
            SensitiveSurfaceVerdict::Allow => Ok(()),
        }
    }

    #[cfg(all(target_os = "macos", feature = "desktop-cua"))]
    fn fallback_macos_applescript(&self, action: &str, args: &Value, cdp_err: &str, cancel: Option<&CancellationToken>) -> Result<Value, String> {
        execute_macos_chrome_fallback(&self.media_dir, action, args, cdp_err, cancel, |raw| self.validate_upload_path(raw))
    }

    #[cfg(not(all(target_os = "macos", feature = "desktop-cua")))]
    fn fallback_macos_applescript(&self, action: &str, _args: &Value, cdp_err: &str, _cancel: Option<&CancellationToken>) -> Result<Value, String> {
        Err(format!("{cdp_err} (action '{action}')"))
    }
    fn tier2_macos_ready(&self) -> bool {
        cfg!(all(target_os = "macos", feature = "desktop-cua"))
            && (discover_chrome_cdp_info().is_some() || std::path::Path::new("/Applications/Google Chrome.app").exists())
    }
    fn local_backend_name(&self) -> &'static str {
        if self.socket.connected_atomic.load(Ordering::Acquire) || discover_chrome_cdp_info().is_some_and(|i| !i.requires_modal_approval) { "chrome_cdp" }
        else if cfg!(all(target_os = "macos", feature = "desktop-cua")) { "macos_chrome_applescript+ax" } else { "disconnected" }
    }
    #[allow(clippy::too_many_arguments)]
    fn handle_fatal_socket_loss(
        &self, mut guard: CdpConnGuard<'_>, endpoint_kind: CdpEndpointKind, dropped_ws: Option<String>,
        action: &str, eff_action: &str, args: &Value, err: &str, require_cdp: bool, unlock: bool, hs_ms: u64, cancel: Option<&CancellationToken>,
    ) -> Result<Value, String> {
        *guard = None;
        self.socket.connected_atomic.store(false, Ordering::Release);
        drop(guard);
        lock_unpoison(&self.socket.session_pool).clear_on_socket_reset();
        invalidate_chrome_cdp_discovery_cache();
        if action == "connect_cdp" {
            self.ensure_connected_split_phase(true, true, unlock, hs_ms, cancel)?;
            let mut g2 = self.socket.lock_conn_cancellable(cancel, Duration::from_secs(5))?;
            return self.execute_cdp_action(g2.as_mut().ok_or("CDP reconnect failed")?, "status", args, cancel);
        }
        if endpoint_kind != CdpEndpointKind::HeadlessHttp200 {
            let msg = format!("CHROME_CDP_SESSION_CLOSED: DevToolsActivePort CDP socket closed ({err}); refusing silent re-dial. Call browser_use(action='connect_cdp', force=true) to reconnect once.");
            record_cdp_mid_session_drop(dropped_ws.as_deref(), &msg);
            if require_cdp { return Err(msg); }
            return self.fallback_macos_applescript(action, args, &msg, cancel);
        }
        if let Err(reconn_err) = self.ensure_connected_split_phase(false, false, false, 5_000, cancel) {
            return Err(format!("{err} (reconnect failed: {reconn_err})"));
        }
        let mut g2 = self.socket.lock_conn_cancellable(cancel, Duration::from_secs(5))?;
        self.execute_cdp_action(g2.as_mut().ok_or("CDP reconnect failed")?, eff_action, args, cancel)
    }
}

impl IBrowserBridge for ChromeCdpBrowserBridge {
    fn is_connected(&self) -> bool {
        if self.use_broker { if let Some(s) = try_broker_probe_if_running(&self.workspace_root) { return s.get("connected").and_then(Value::as_bool).unwrap_or(false); } }
        self.socket.connected_atomic.load(Ordering::Acquire) || discover_chrome_cdp_info().is_some_and(|i| !i.requires_modal_approval) || self.tier2_macos_ready()
    }

    fn backend_name(&self) -> &'static str {
        if self.use_broker {
            if let Some(s) = try_broker_probe_if_running(&self.workspace_root) {
                return match s.get("backend").and_then(Value::as_str) { Some("chrome_cdp") => "chrome_cdp", Some("macos_chrome_applescript+ax") => "macos_chrome_applescript+ax", _ => "disconnected" };
            }
        }
        self.local_backend_name()
    }

    fn probe_status(&self) -> Value {
        if self.use_broker { if let Some(s) = try_broker_probe_if_running(&self.workspace_root) { return s; } }
        let mut snap = build_cdp_probe_status_json(
            self.socket.connected_atomic.load(Ordering::Acquire),
            self.tier2_macos_ready(),
            self.local_backend_name(),
            self.socket.session_health_snapshot(),
        );
        if self.use_broker { if let Some(o) = snap.as_object_mut() { o.insert("broker".into(), json!({ "active": false, "autoSpawnOnDemand": true, "persistenceScope": "cross_process_broker" })); } }
        snap
    }

    fn execute_browser(&self, args: &Value, cancel: Option<&CancellationToken>) -> Result<Value, String> {
        let action = args.get("action").and_then(Value::as_str).unwrap_or("snapshot").trim().to_ascii_lowercase();
        if matches!(action.as_str(), "list_downloads" | "collect_download") { return crate::infrastructure::browser_downloads::dispatch_download_action(&self.workspace_root, &action, args); }
        if self.use_broker { if let Some(r) = try_broker_execute(&self.workspace_root, args, cancel) { return r; } }
        let explicit_connect = action == "connect_cdp" || args.get("connect_cdp").or_else(|| args.get("connectCdp")).and_then(Value::as_bool).unwrap_or(false);
        let force_prompt = args.get("force").and_then(Value::as_bool).unwrap_or(false);
        let unlock_hard = args.get("unlock").and_then(Value::as_bool).unwrap_or(false);
        let default_hs_ms = if explicit_connect { 30_000 } else { 5_000 };
        let hs_ms = args.get("timeout_ms").or_else(|| args.get("timeoutMs")).and_then(Value::as_u64)
            .or_else(|| std::env::var("HEAV3NS_CDP_HANDSHAKE_TIMEOUT_MS").ok().and_then(|s| s.parse::<u64>().ok())).unwrap_or(default_hs_ms);

        // Non-blocking emergency governance controls: NEVER stall behind self.socket.conn or a slow handshake!
        if action == "lock_cdp" {
            let gate = lock_cdp_manual(args.get("reason").and_then(Value::as_str));
            let was_open = self.socket.conn.try_lock().ok().and_then(|mut g| g.take()).is_some();
            self.socket.connected_atomic.store(false, Ordering::Release);
            lock_unpoison(&self.socket.session_pool).clear_on_socket_reset();
            self.socket.keeper_cv.notify_all();
            return Ok(json!({ "backend": "chrome_cdp", "action": "lock_cdp", "closed": was_open, "approvalGate": gate }));
        }
        if action == "unlock_cdp" { return Ok(json!({ "backend": "chrome_cdp", "action": "unlock_cdp", "unlocked": true, "approvalGate": unlock_cdp_manual()? })); }
        if action == "disconnect_cdp" {
            let hard_lock = args.get("hard_lock").or_else(|| args.get("hardLock")).and_then(Value::as_bool).unwrap_or(false);
            let gate = if hard_lock { Some(lock_cdp_manual(Some("Manual hardlock engaged on disconnect_cdp"))) } else { None };
            let was_open = self.socket.conn.try_lock().ok().and_then(|mut g| g.take()).is_some();
            self.socket.connected_atomic.store(false, Ordering::Release);
            lock_unpoison(&self.socket.session_pool).clear_on_socket_reset();
            if hard_lock { self.socket.keeper_cv.notify_all(); }
            return Ok(json!({ "backend": "chrome_cdp", "action": "disconnect_cdp", "closed": was_open, "hardLocked": hard_lock, "approvalGate": gate }));
        }

        // Read-only `status`/`probe` MUST NEVER trigger a Chrome modal prompt or spend the auto-attach budget!
        if matches!(action.as_str(), "status" | "probe") && !self.socket.connected_atomic.load(Ordering::Acquire) && discover_chrome_cdp_info().is_none_or(|i| i.requires_modal_approval) {
            return Ok(self.probe_status());
        }

        // Split-phase lock-free dial (zero head-of-line blocking; concurrent callers degrade to Tier-2!).
        let require_cdp = args.get("require_cdp").or_else(|| args.get("requireCdp")).and_then(Value::as_bool).unwrap_or(false);
        if let Err(cdp_err) = self.ensure_connected_split_phase(explicit_connect, force_prompt, unlock_hard, hs_ms, cancel) {
            if action == "connect_cdp" || require_cdp { return Err(cdp_err); }
            return self.fallback_macos_applescript(&action, args, &cdp_err, cancel);
        }

        let eff_action = if action == "connect_cdp" { "status" } else { action.as_str() };
        let lock_wait_ms = args.get("timeout_ms").or_else(|| args.get("timeoutMs")).and_then(Value::as_u64).unwrap_or(15_000).clamp(3_000, 30_000);
        let mut guard = self.socket.lock_conn_cancellable(cancel, Duration::from_millis(lock_wait_ms))?;
        let endpoint_kind = guard.as_ref().map(|c| c.endpoint_kind).unwrap_or(CdpEndpointKind::DevToolsActivePort);
        let dropped_ws = guard.as_ref().map(|c| c.ws_url.clone());
        let first_try = guard
            .as_mut()
            .ok_or_else(|| "CDP connection missing".to_string())
            .and_then(|c| self.execute_cdp_action(c, eff_action, args, cancel));
        if let Some(c) = guard.as_mut() {
            let queued = c.take_queued_events();
            if !queued.is_empty() {
                lock_unpoison(&self.socket.session_pool).apply_events(queued, now_ms());
            }
        }
        if is_cdp_hard_locked() {
            *guard = None;
            self.socket.connected_atomic.store(false, Ordering::Release);
            lock_unpoison(&self.socket.session_pool).clear_on_socket_reset();
            return Err("CHROME_CDP_HARD_LOCKED: Manual hardlock engaged during CDP command; socket closed cleanly.".to_string());
        }
        match first_try {
            Ok(v) => Ok(v),
            Err(e) => match classify_cdp_error(&e) {
                CdpTransportErrorKind::CommandTimeout => {
                    let probe = guard.as_mut().map_or(CdpLivenessProbe::Dead("missing conn".into()), CdpConnection::probe_liveness_detailed);
                    let consec = {
                        let mut pool = lock_unpoison(&self.socket.session_pool);
                        pool.health.commands_timed_out = pool.health.commands_timed_out.saturating_add(1);
                        pool.health.consecutive_timeouts = if matches!(probe, CdpLivenessProbe::Alive) { 0 } else { pool.health.consecutive_timeouts.saturating_add(1) };
                        pool.health.consecutive_timeouts
                    };
                    match probe {
                        CdpLivenessProbe::Alive => Err(format!("CHROME_CDP_COMMAND_TIMEOUT: Tab command timed out while Chrome CDP WebSocket remains healthy & open ({e})")),
                        CdpLivenessProbe::TimedOut if endpoint_kind != CdpEndpointKind::HeadlessHttp200 && consec < 3 => {
                            Err(format!("CHROME_CDP_COMMAND_TIMEOUT: Chrome UI/tab was momentarily busy (liveness timeout {consec}/3); preserving approved CDP WebSocket ({e})"))
                        }
                        CdpLivenessProbe::TimedOut | CdpLivenessProbe::Dead(_) => self.handle_fatal_socket_loss(guard, endpoint_kind, dropped_ws, &action, eff_action, args, &e, require_cdp, unlock_hard, hs_ms, cancel),
                    }
                }
                CdpTransportErrorKind::ExecutionContextDestroyed => {
                    // CDP session is STILL alive after a navigation/redirect; wait briefly for new
                    // V8 document context to settle instead of leaking an orphaned session!
                    {
                        let mut pool = lock_unpoison(&self.socket.session_pool);
                        pool.health.stale_sessions_recovered = pool.health.stale_sessions_recovered.saturating_add(1);
                    }
                    if is_safe_cdp_session_retry_action(eff_action) {
                        if let Some(c) = guard.as_mut() {
                            if let Some(sid) = c.attached_session_id.clone() {
                                wait_for_cdp_page_ready_event_driven(c, &self.socket.session_pool, &sid, 1_500, cancel);
                            }
                            return self.execute_cdp_action(c, eff_action, args, cancel);
                        }
                    }
                    Err(format!("CHROME_CONTEXT_DESTROYED: Page navigated during '{eff_action}' while CDP session stayed open; re-observe before retrying ({e})"))
                }
                CdpTransportErrorKind::SessionDetached => {
                    if let Some(c) = guard.as_mut() {
                        let dead_tid = c.attached_target_id.take();
                        let dead_sid = c.attached_session_id.take();
                        let mut pool = lock_unpoison(&self.socket.session_pool);
                        if let Some(ref sid) = dead_sid { let _ = pool.evict_session(sid); }
                        if let Some(ref tid) = dead_tid { let _ = pool.evict_target(tid); }
                        pool.health.stale_sessions_recovered = pool.health.stale_sessions_recovered.saturating_add(1);
                    }
                    if is_safe_cdp_session_retry_action(eff_action) {
                        if let Some(c) = guard.as_mut() {
                            return self.execute_cdp_action(c, eff_action, args, cancel);
                        }
                    }
                    Err(format!("CHROME_TARGET_DETACHED: Active Chrome tab/context closed or navigated while WebSocket remained healthy; re-observe before retrying ({e})"))
                }
                CdpTransportErrorKind::TargetCrashed => {
                    if let Some(c) = guard.as_mut() {
                        let dead_tid = c.attached_target_id.take();
                        let dead_sid = c.attached_session_id.take();
                        let mut pool = lock_unpoison(&self.socket.session_pool);
                        if let Some(ref sid) = dead_sid { let _ = pool.evict_session(sid); }
                        if let Some(ref tid) = dead_tid { let _ = pool.evict_target(tid); }
                    }
                    Err(e)
                }
                CdpTransportErrorKind::FatalSocketLoss => {
                    self.handle_fatal_socket_loss(guard, endpoint_kind, dropped_ws, &action, eff_action, args, &e, require_cdp, unlock_hard, hs_ms, cancel)
                }
                CdpTransportErrorKind::JsDialogBlocking | CdpTransportErrorKind::Cancelled | CdpTransportErrorKind::ProtocolError => Err(e),
            },
        }
    }

    fn for_workspace(&self, workspace_root: &Path) -> Option<Arc<dyn IBrowserBridge>> {
        Some(Arc::new(Self::with_config(workspace_root, Arc::clone(&self.socket), self.use_broker, self.use_keeper_grace)))
    }
}

impl IChromeCdpBrowserBridge for ChromeCdpBrowserBridge {}

#[cfg(test)]
impl ChromeCdpBrowserBridge {
    pub(crate) fn lock_conn_for_test(&self) -> std::sync::MutexGuard<'_, Option<CdpConnection>> { lock_unpoison(&self.socket.conn) }
    pub(crate) fn connect_direct_ws_for_test(&self, ws_url: &str) -> Result<(), String> {
        let conn = CdpConnection::connect_cancellable(ws_url, CdpEndpointKind::HeadlessHttp200, 4_000, None, is_cdp_hard_locked)?;
        *lock_unpoison(&self.socket.conn) = Some(conn);
        self.socket.connected_atomic.store(true, Ordering::Release);
        {
            let mut pool = lock_unpoison(&self.socket.session_pool);
            pool.clear_on_socket_reset();
            pool.mark_connected(now_ms());
        }
        Ok(())
    }
}
