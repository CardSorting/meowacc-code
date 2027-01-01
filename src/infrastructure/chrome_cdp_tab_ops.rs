// [LAYER: INFRASTRUCTURE]
//! Event-driven page-ready waiting, zero-freeze `beforeunload` dialog resolution, bounded
//! managed-tab navigation/deduplication, and idle managed-tab cleanup for Chrome CDP.

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_a11y::invalidate_a11y_target_cache;
use crate::infrastructure::chrome_cdp_session_pool::{attach_target_pooled, list_page_targets_synced, send_cdp_tracked, CdpSessionPool};
use crate::infrastructure::chrome_cdp_transport::{CdpConnection, CDP_IO_TIMEOUT};
use crate::plumbing::cdp_session_state::{is_no_dialog_showing_error, plan_tab_navigation_reuse, AutoHandledDialog, CdpBeforeUnloadPolicy, CdpProtocolEvent, CdpTabReusePlan};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Resolves an already-open `beforeunload` dialog on `sid` before issuing navigation/reload/close.
pub(crate) fn resolve_pending_beforeunload_if_any(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    sid: &str,
    policy: CdpBeforeUnloadPolicy,
    cancel: Option<&CancellationToken>,
) -> Result<Vec<AutoHandledDialog>, String> {
    let Some(dialog) = lock_unpoison(pool_mutex).pending_dialog_for_session(sid) else {
        return Ok(Vec::new());
    };
    if !dialog.dialog_type.eq_ignore_ascii_case("beforeunload") {
        return Ok(Vec::new());
    }
    if policy == CdpBeforeUnloadPolicy::Block {
        return Err(format!(
            "CHROME_JS_DIALOG_OPEN: Pending 'beforeunload' dialog blocks navigation (message='{}'). Call browser_use(action='dialog', accept=true|false) or pass beforeunload='accept'.",
            dialog.message
        ));
    }
    let accept = policy == CdpBeforeUnloadPolicy::Accept;
    let res = send_cdp_tracked(
        conn,
        pool_mutex,
        "Page.handleJavaScriptDialog",
        json!({ "accept": accept }),
        Some(sid),
        Duration::from_secs(3),
        CdpBeforeUnloadPolicy::Accept,
        cancel,
    );
    conn.clear_pending_dialog(sid);
    let mut pool = lock_unpoison(pool_mutex);
    pool.clear_pending_dialog(sid);
    match res {
        Ok(_) => {
            pool.health.dialogs_auto_handled = pool.health.dialogs_auto_handled.saturating_add(1);
            Ok(vec![AutoHandledDialog {
                dialog_type: dialog.dialog_type,
                message: dialog.message,
                accepted: accept,
            }])
        }
        Err(ref e) if is_no_dialog_showing_error(e) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Gracefully closes a Chrome tab (`Target.closeTarget`) using the Playwright pattern:
/// when `policy != Block`, ensures `Page.enable` is active on the target so any `beforeunload`
/// modal is routed through CDP instead of hanging a native sheet, then briefly drains (<=120ms)
/// to catch & resolve any async `Page.javascriptDialogOpening` fired after `Target.closeTarget`.
pub(crate) fn close_target_gracefully(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    tid: &str,
    policy: CdpBeforeUnloadPolicy,
    cancel: Option<&CancellationToken>,
) -> Result<Vec<AutoHandledDialog>, String> {
    let mut dialogs = Vec::new();
    let prev_active_tid = { lock_unpoison(pool_mutex).active_target_id.clone() };
    let sid_opt = if policy != CdpBeforeUnloadPolicy::Block {
        attach_target_pooled(conn, pool_mutex, tid, false, cancel).ok()
    } else {
        lock_unpoison(pool_mutex).session_id_for_target(tid, now_ms())
    };
    if let Some(ref sid) = sid_opt {
        dialogs.extend(resolve_pending_beforeunload_if_any(conn, pool_mutex, sid, policy, cancel)?);
    }
    let (_, inline_dialogs) = send_cdp_tracked(
        conn,
        pool_mutex,
        "Target.closeTarget",
        json!({ "targetId": tid }),
        None,
        Duration::from_secs(5),
        policy,
        cancel,
    )?;
    dialogs.extend(inline_dialogs);

    if policy != CdpBeforeUnloadPolicy::Block {
        if let Some(ref sid) = sid_opt {
            let drain_deadline = Instant::now() + Duration::from_millis(120);
            let accept = policy == CdpBeforeUnloadPolicy::Accept;
            let mut closed_confirmed = false;
            while !closed_confirmed && Instant::now() < drain_deadline {
                let slice = drain_deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(60));
                let Ok(evs) = conn.wait_for_events_slice(slice) else { break; };
                if evs.is_empty() {
                    break;
                }
                for ev in &evs {
                    match ev {
                        CdpProtocolEvent::TargetDestroyed { target_id } if target_id == tid => {
                            closed_confirmed = true;
                        }
                        CdpProtocolEvent::TargetDetached { session_id, target_id }
                            if session_id == sid || target_id.as_deref() == Some(tid) =>
                        {
                            closed_confirmed = true;
                        }
                        CdpProtocolEvent::JsDialogOpening { session_id, dialog }
                            if session_id == sid && dialog.dialog_type.eq_ignore_ascii_case("beforeunload") =>
                        {
                            let r = conn.send_cdp_with_events(
                                "Page.handleJavaScriptDialog",
                                json!({ "accept": accept }),
                                Some(sid),
                                Duration::from_secs(2),
                                CdpBeforeUnloadPolicy::Accept,
                                cancel,
                            );
                            if r.is_ok() {
                                dialogs.push(AutoHandledDialog {
                                    dialog_type: dialog.dialog_type.clone(),
                                    message: dialog.message.clone(),
                                    accepted: accept,
                                });
                            }
                        }
                        _ => {}
                    }
                }
                let queued = conn.take_queued_events();
                if !queued.is_empty() {
                    lock_unpoison(pool_mutex).apply_events(queued, now_ms());
                }
            }
        }
    }

    invalidate_a11y_target_cache(tid);
    {
        let mut pool = lock_unpoison(pool_mutex);
        let _ = pool.evict_target(tid);
        if prev_active_tid.as_deref() != Some(tid) {
            if let Some(prev) = prev_active_tid {
                if let Some(prev_sid) = pool.session_id_for_target(&prev, now_ms()) {
                    conn.attached_target_id = Some(prev);
                    conn.attached_session_id = Some(prev_sid);
                }
            }
        } else if conn.attached_target_id.as_deref() == Some(tid) {
            conn.attached_target_id = None;
            conn.attached_session_id = None;
        }
    }
    Ok(dialogs)
}

/// Returns true for read-only / idempotent actions that can safely retry once after
/// `SessionDetached` or `ExecutionContextDestroyed` without risking duplicate side effects.
pub(crate) fn is_safe_cdp_session_retry_action(eff_action: &str) -> bool {
    matches!(
        eff_action,
        "status"
            | "probe"
            | "tabs"
            | "list_tabs"
            | "attach"
            | "select_tab"
            | "snapshot"
            | "dom"
            | "observe"
            | "get_text"
            | "a11y_tree"
            | "a11y_snapshot"
            | "accessibility_tree"
            | "a11y_diff"
            | "a11y_audit"
            | "a11y_query"
            | "find_by_role"
            | "landmarks"
            | "navigate"
            | "goto"
            | "open"
            | "new_tab"
            | "cleanup_tabs"
    )
}

/// Checks whether a just-dispatched mutating action (`click`, `press`, `drag`, `fill`) opened
/// a JavaScript dialog (`alert`/`confirm`/`prompt`), preventing wasted settlement retries.
pub(crate) fn check_post_action_dialog_opened(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    sid: &str,
) -> Option<Value> {
    if let Ok(evs) = conn.drain_incoming_nonblocking() {
        if !evs.is_empty() {
            let queued = conn.take_queued_events();
            if !queued.is_empty() {
                lock_unpoison(pool_mutex).apply_events(queued, now_ms());
            }
        }
    }
    if conn.pending_dialog_for_session(sid).is_none() {
        if let Ok(evs) = conn.wait_for_events_slice(Duration::from_millis(6)) {
            if !evs.is_empty() {
                let queued = conn.take_queued_events();
                if !queued.is_empty() {
                    lock_unpoison(pool_mutex).apply_events(queued, now_ms());
                }
            }
        }
    }
    conn.pending_dialog_for_session(sid).map(|d| {
        json!({
            "type": d.dialog_type,
            "message": d.message,
            "url": d.url,
            "defaultPrompt": d.default_prompt,
            "actionRequired": "A JavaScript dialog opened as a result of this action. Call browser_use(action='dialog', accept=true|false) before further page commands."
        })
    })
}

/// Event-driven page-ready wait: listens passively on `poll(2)` for `Page.loadEventFired` /
/// `Page.frameStoppedLoading` / `Page.lifecycleEvent`, exits immediately if a JS dialog opens,
/// and falls back to sparse `document.readyState` checks (never hammering `Runtime.evaluate`).
pub(crate) fn wait_for_cdp_page_ready_event_driven(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    sid: &str,
    max_wait_ms: u64,
    cancel: Option<&CancellationToken>,
) {
    let deadline = Instant::now() + Duration::from_millis(max_wait_ms.clamp(250, 5_000));
    let mut last_eval = Instant::now() - Duration::from_millis(40);
    while Instant::now() < deadline {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            break;
        }
        let slice = deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(60));
        match conn.wait_for_events_slice(slice) {
            Ok(events) if !events.is_empty() => {
                lock_unpoison(pool_mutex).apply_events(events, now_ms());
            }
            Err(_) => break,
            _ => {}
        }
        {
            let pool = lock_unpoison(pool_mutex);
            if pool.pending_dialog_for_session(sid).is_some() {
                break;
            }
            if pool.is_session_loaded(sid) {
                return;
            }
        }
        if last_eval.elapsed() >= Duration::from_millis(180) {
            last_eval = Instant::now();
            if let Ok((v, _)) = send_cdp_tracked(
                conn,
                pool_mutex,
                "Runtime.evaluate",
                json!({
                    "expression": "document.readyState === 'complete' && Boolean(document.body && (document.body.innerText || '').trim().length > 0)",
                    "returnByValue": true,
                    "awaitPromise": false
                }),
                Some(sid),
                Duration::from_secs(2),
                CdpBeforeUnloadPolicy::Accept,
                cancel,
            ) {
                if v.pointer("/result/value").and_then(Value::as_bool) == Some(true) {
                    return;
                }
            }
        }
    }
}

/// Result of a bounded, deduplicated, zero-freeze CDP navigation or managed tab creation.
pub(crate) struct ManagedNavOutcome {
    pub(crate) target_id: String,
    pub(crate) session_id: String,
    pub(crate) reused_existing: bool,
    pub(crate) reuse_reason: &'static str,
    pub(crate) reclaimed_target_id: Option<String>,
    pub(crate) auto_handled_dialogs: Vec<AutoHandledDialog>,
}

/// Executes `navigate` or `new_tab` using `plan_tab_navigation_reuse`, reclaiming oldest idle
/// managed tabs when at cap (never closing user tabs) and auto-resolving `beforeunload` dialogs.
pub(crate) fn execute_cdp_managed_navigate(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    validated_url: &str,
    want_new_tab: bool,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<ManagedNavOutcome, String> {
    let reuse_existing = args.get("reuse_existing_tab").or_else(|| args.get("reuseExistingTab")).and_then(Value::as_bool).unwrap_or(true);
    let force_reload = args.get("reload").and_then(Value::as_bool).unwrap_or(false);
    let force_new_tab = args.get("force_new_tab").or_else(|| args.get("forceNewTab")).and_then(Value::as_bool).unwrap_or(false);
    let policy = CdpBeforeUnloadPolicy::parse(
        args.get("beforeunload").or_else(|| args.get("handle_beforeunload")).and_then(Value::as_str),
    );
    let tabs = list_page_targets_synced(conn, pool_mutex, cancel)?;
    let (attached_tid, managed_ids) = {
        let p = lock_unpoison(pool_mutex);
        (p.active_target_id.clone().or_else(|| conn.attached_target_id.clone()), p.managed_target_ids_vec())
    };
    let plan = plan_tab_navigation_reuse(
        &tabs,
        validated_url,
        attached_tid.as_deref(),
        &managed_ids,
        reuse_existing,
        want_new_tab,
        force_new_tab,
        force_reload,
        CdpSessionPool::max_managed_tabs(),
    );
    let mut handled_dialogs = Vec::new();
    match plan {
        CdpTabReusePlan::ReuseExisting { target_id, needs_navigate, reason } => {
            let sid = attach_target_pooled(conn, pool_mutex, &target_id, true, cancel)?;
            {
                let mut pool = lock_unpoison(pool_mutex);
                pool.health.managed_tabs_reused = pool.health.managed_tabs_reused.saturating_add(1);
            }
            if needs_navigate {
                handled_dialogs.extend(resolve_pending_beforeunload_if_any(conn, pool_mutex, &sid, policy, cancel)?);
                lock_unpoison(pool_mutex).mark_navigation_started(&sid);
                let (nav_res, dialogs) = send_cdp_tracked(
                    conn,
                    pool_mutex,
                    "Page.navigate",
                    json!({ "url": validated_url }),
                    Some(&sid),
                    CDP_IO_TIMEOUT,
                    policy,
                    cancel,
                )?;
                handled_dialogs.extend(dialogs);
                if let Some(err_text) = nav_res.get("errorText").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                    if !err_text.eq_ignore_ascii_case("net::ERR_ABORTED") {
                        return Err(format!("CHROME_NAVIGATION_FAILED: Page.navigate to '{validated_url}' failed ({err_text})"));
                    }
                }
                let same_document = nav_res.get("loaderId").and_then(Value::as_str).unwrap_or("").is_empty();
                if same_document {
                    lock_unpoison(pool_mutex).mark_session_loaded(&sid);
                } else {
                    wait_for_cdp_page_ready_event_driven(conn, pool_mutex, &sid, 4_500, cancel);
                }
            }
            Ok(ManagedNavOutcome {
                target_id,
                session_id: sid,
                reused_existing: true,
                reuse_reason: reason,
                reclaimed_target_id: None,
                auto_handled_dialogs: handled_dialogs,
            })
        }
        CdpTabReusePlan::CreateNew { evict_managed_target_id, reason } => {
            if let Some(ref evict_tid) = evict_managed_target_id {
                if let Ok(d) = close_target_gracefully(conn, pool_mutex, evict_tid, CdpBeforeUnloadPolicy::Accept, cancel) {
                    handled_dialogs.extend(d);
                }
                let mut pool = lock_unpoison(pool_mutex);
                pool.health.managed_tabs_reclaimed = pool.health.managed_tabs_reclaimed.saturating_add(1);
            }
            let (created, dialogs) = send_cdp_tracked(
                conn,
                pool_mutex,
                "Target.createTarget",
                json!({ "url": validated_url }),
                None,
                CDP_IO_TIMEOUT,
                policy,
                cancel,
            )?;
            handled_dialogs.extend(dialogs);
            let tid = created
                .get("targetId")
                .and_then(Value::as_str)
                .ok_or("Target.createTarget returned no targetId")?
                .to_string();
            {
                let mut pool = lock_unpoison(pool_mutex);
                pool.record_managed_target(tid.clone());
                pool.health.managed_tabs_created = pool.health.managed_tabs_created.saturating_add(1);
            }
            let sid = attach_target_pooled(conn, pool_mutex, &tid, true, cancel)?;
            if validated_url != "about:blank" {
                wait_for_cdp_page_ready_event_driven(conn, pool_mutex, &sid, 4_500, cancel);
            }
            Ok(ManagedNavOutcome {
                target_id: tid,
                session_id: sid,
                reused_existing: false,
                reuse_reason: reason,
                reclaimed_target_id: evict_managed_target_id,
                auto_handled_dialogs: handled_dialogs,
            })
        }
    }
}

/// Closes idle automation-created managed tabs while preserving the active tab and NEVER closing user tabs.
pub(crate) fn execute_cdp_cleanup_tabs(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let keep_count = args.get("keep_count").or_else(|| args.get("keepCount")).and_then(Value::as_u64).unwrap_or(1) as usize;
    let include_active = args.get("include_active").or_else(|| args.get("includeActive")).and_then(Value::as_bool).unwrap_or(false);
    let tabs = list_page_targets_synced(conn, pool_mutex, cancel)?;
    let (active_tid, managed) = {
        let p = lock_unpoison(pool_mutex);
        (p.active_target_id.clone().or_else(|| conn.attached_target_id.clone()), p.managed_target_ids_vec())
    };
    let candidates: Vec<String> = managed
        .into_iter()
        .filter(|id| include_active || active_tid.as_deref() != Some(id.as_str()))
        .collect();
    let to_close_len = candidates.len().saturating_sub(keep_count);
    let mut closed = Vec::new();
    for tid in candidates.into_iter().take(to_close_len) {
        if close_target_gracefully(conn, pool_mutex, &tid, CdpBeforeUnloadPolicy::Accept, cancel).is_ok() {
            let mut pool = lock_unpoison(pool_mutex);
            pool.health.managed_tabs_reclaimed = pool.health.managed_tabs_reclaimed.saturating_add(1);
            closed.push(tid);
        }
    }
    let remaining_managed = lock_unpoison(pool_mutex).managed_target_ids_vec().len();
    Ok(json!({
        "backend": "chrome_cdp",
        "action": "cleanup_tabs",
        "closedTabIds": closed,
        "closedCount": closed.len(),
        "remainingManagedTabs": remaining_managed,
        "openTabCount": tabs.len().saturating_sub(closed.len()),
        "userTabsUntouched": true
    }))
}

/// Executes `back`, `forward`, or `reload` with zero-freeze `beforeunload` policy and event-driven settle.
pub(crate) fn execute_cdp_history_or_reload(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    sid: &str,
    action: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Vec<AutoHandledDialog>, String> {
    let policy = CdpBeforeUnloadPolicy::parse(args.get("beforeunload").or_else(|| args.get("handle_beforeunload")).and_then(Value::as_str));
    let mut dialogs = resolve_pending_beforeunload_if_any(conn, pool_mutex, sid, policy, cancel)?;
    lock_unpoison(pool_mutex).mark_navigation_started(sid);
    match action {
        "reload" => {
            let (_, d) = send_cdp_tracked(conn, pool_mutex, "Page.reload", json!({}), Some(sid), CDP_IO_TIMEOUT, policy, cancel)?;
            dialogs.extend(d);
        }
        "back" | "forward" => {
            let expr = if action == "back" { "history.back(); true" } else { "history.forward(); true" };
            let (_, d) = send_cdp_tracked(
                conn,
                pool_mutex,
                "Runtime.evaluate",
                json!({ "expression": expr, "returnByValue": true, "awaitPromise": true }),
                Some(sid),
                CDP_IO_TIMEOUT,
                policy,
                cancel,
            )?;
            dialogs.extend(d);
        }
        _ => {}
    }
    wait_for_cdp_page_ready_event_driven(conn, pool_mutex, sid, 2_500, cancel);
    Ok(dialogs)
}
