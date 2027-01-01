// [LAYER: INFRASTRUCTURE]
//! Persistent per-target bounded LRU CDP session pool, managed automation tab registry,
//! live protocol event state machine, and transport health telemetry shared across all
//! brokered RPCs, workspaces, and bots inside [`SharedCdpSocket`](crate::infrastructure::chrome_cdp_keeper::SharedCdpSocket).

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_a11y::invalidate_a11y_target_cache;
use crate::infrastructure::chrome_cdp_transport::{CdpConnection, CDP_IO_TIMEOUT};
use crate::plumbing::cdp_session_state::{AutoHandledDialog, CdpBeforeUnloadPolicy, CdpJsDialog, CdpProtocolEvent, CdpSessionHealthStats, DEFAULT_MAX_MANAGED_TABS, MAX_ATTACHED_CDP_SESSIONS};
use crate::plumbing::cua_input_primitives::BrowserPageIdentity;
use crate::plumbing::cua_outcome_telemetry::StateFingerprint;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::vision_and_dom::redact_cdp_url;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

/// Live per-tab CDP session state preserved across broker RPCs.
#[derive(Debug, Clone)]
pub(crate) struct AttachedCdpSession {
    pub(crate) session_id: String,
    pub(crate) last_used_ms: u64,
    pub(crate) last_url: String,
    pub(crate) last_loader_id: String,
    pub(crate) is_loading: bool,
    pub(crate) dom_content_loaded: bool,
    pub(crate) load_fired: bool,
    pub(crate) pending_dialog: Option<CdpJsDialog>,
    pub(crate) last_fp: StateFingerprint,
    pub(crate) last_page_identity: Option<BrowserPageIdentity>,
}

/// Bounded LRU multi-tab CDP session pool and managed tab ledger stored inside `SharedCdpSocket`.
#[derive(Debug, Default)]
pub(crate) struct CdpSessionPool {
    sessions: HashMap<String, AttachedCdpSession>,
    sid_to_tid: HashMap<String, String>,
    pub(crate) active_target_id: Option<String>,
    managed_target_ids: VecDeque<String>,
    pub(crate) health: CdpSessionHealthStats,
}

impl CdpSessionPool {
    pub(crate) fn max_managed_tabs() -> usize {
        std::env::var("HEAV3NS_CDP_MAX_MANAGED_TABS")
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(DEFAULT_MAX_MANAGED_TABS)
            .clamp(2, 24)
    }

    pub(crate) fn mark_connected(&mut self, now_ms: u64) {
        self.health.connected_at_ms = now_ms;
        self.health.consecutive_timeouts = 0;
    }

    /// Clears all live session IDs when the underlying Chrome WebSocket closes or resets.
    pub(crate) fn clear_on_socket_reset(&mut self) {
        let tids: Vec<String> = self.sessions.keys().cloned().collect();
        for tid in tids {
            invalidate_a11y_target_cache(&tid);
        }
        self.sessions.clear();
        self.sid_to_tid.clear();
        self.active_target_id = None;
        self.health.connected_at_ms = 0;
        self.health.consecutive_timeouts = 0;
    }

    pub(crate) fn session_id_for_target(&mut self, tid: &str, now_ms: u64) -> Option<String> {
        let s = self.sessions.get_mut(tid)?;
        s.last_used_ms = now_ms;
        self.active_target_id = Some(tid.to_string());
        Some(s.session_id.clone())
    }

    pub(crate) fn active_target_and_session(&self) -> Option<(String, String)> {
        let tid = self.active_target_id.as_deref()?;
        let sess = self.sessions.get(tid)?;
        Some((tid.to_string(), sess.session_id.clone()))
    }

    /// Registers a newly attached CDP session, evicting the oldest idle session if above
    /// [`MAX_ATTACHED_CDP_SESSIONS`]. Returns the evicted `sessionId` so the caller can invoke
    /// `Target.detachFromTarget` cleanly.
    pub(crate) fn register_attached_session(
        &mut self,
        tid: String,
        sid: String,
        now_ms: u64,
    ) -> Option<String> {
        let mut evicted_sid = None;
        if let Some(old) = self.sessions.remove(&tid) {
            self.sid_to_tid.remove(&old.session_id);
        }
        if self.sessions.len() >= MAX_ATTACHED_CDP_SESSIONS {
            let active = self.active_target_id.as_deref();
            if let Some(victim_tid) = self
                .sessions
                .iter()
                .filter(|(k, _)| Some(k.as_str()) != active)
                .min_by_key(|(_, v)| v.last_used_ms)
                .or_else(|| self.sessions.iter().min_by_key(|(_, v)| v.last_used_ms))
                .map(|(k, _)| k.clone())
            {
                if let Some(removed) = self.sessions.remove(&victim_tid) {
                    self.sid_to_tid.remove(&removed.session_id);
                    invalidate_a11y_target_cache(&victim_tid);
                    evicted_sid = Some(removed.session_id);
                }
            }
        }
        self.sid_to_tid.insert(sid.clone(), tid.clone());
        self.active_target_id = Some(tid.clone());
        self.sessions.insert(
            tid,
            AttachedCdpSession {
                session_id: sid,
                last_used_ms: now_ms,
                last_url: String::new(),
                last_loader_id: String::new(),
                is_loading: false,
                dom_content_loaded: false,
                load_fired: false,
                pending_dialog: None,
                last_fp: StateFingerprint::default(),
                last_page_identity: None,
            },
        );
        evicted_sid
    }

    pub(crate) fn evict_target(&mut self, tid: &str) -> Option<String> {
        invalidate_a11y_target_cache(tid);
        if self.active_target_id.as_deref() == Some(tid) {
            self.active_target_id = None;
        }
        self.remove_managed_target(tid);
        let removed = self.sessions.remove(tid)?;
        self.sid_to_tid.remove(&removed.session_id);
        Some(removed.session_id)
    }

    pub(crate) fn evict_session(&mut self, sid: &str) -> Option<String> {
        let tid = self.sid_to_tid.remove(sid)?;
        invalidate_a11y_target_cache(&tid);
        if self.active_target_id.as_deref() == Some(tid.as_str()) {
            self.active_target_id = None;
        }
        self.sessions.remove(&tid);
        Some(tid)
    }

    /// Reconciles live Chrome protocol events into the session pool (dialogs, detaches, crashes, loads).
    pub(crate) fn apply_protocol_event(&mut self, ev: CdpProtocolEvent, now_ms: u64) {
        self.health.events_drained = self.health.events_drained.saturating_add(1);
        match ev {
            CdpProtocolEvent::JsDialogOpening { session_id, dialog } => {
                if let Some(tid) = self.sid_to_tid.get(&session_id).cloned() {
                    if let Some(s) = self.sessions.get_mut(&tid) {
                        s.pending_dialog = Some(dialog);
                        s.last_used_ms = now_ms;
                    }
                }
            }
            CdpProtocolEvent::JsDialogClosed { session_id, .. } => {
                if let Some(tid) = self.sid_to_tid.get(&session_id).cloned() {
                    if let Some(s) = self.sessions.get_mut(&tid) {
                        s.pending_dialog = None;
                    }
                }
            }
            CdpProtocolEvent::TargetDetached { session_id, target_id } => {
                if !session_id.is_empty() {
                    let _ = self.evict_session(&session_id);
                }
                if let Some(tid) = target_id {
                    let _ = self.evict_target(&tid);
                }
            }
            CdpProtocolEvent::TargetDestroyed { target_id } => {
                let _ = self.evict_target(&target_id);
            }
            CdpProtocolEvent::TargetCrashed { session_id } => {
                let _ = self.evict_session(&session_id);
            }
            CdpProtocolEvent::FrameStartedLoading { session_id } => {
                if let Some(tid) = self.sid_to_tid.get(&session_id).cloned() {
                    if let Some(s) = self.sessions.get_mut(&tid) {
                        s.is_loading = true;
                        s.dom_content_loaded = false;
                        s.load_fired = false;
                    }
                }
            }
            CdpProtocolEvent::FrameStoppedLoading { session_id } => {
                if let Some(tid) = self.sid_to_tid.get(&session_id).cloned() {
                    if let Some(s) = self.sessions.get_mut(&tid) {
                        s.is_loading = false;
                        s.load_fired = true;
                    }
                }
            }
            CdpProtocolEvent::DomContentLoaded { session_id } => {
                if let Some(tid) = self.sid_to_tid.get(&session_id).cloned() {
                    if let Some(s) = self.sessions.get_mut(&tid) {
                        s.dom_content_loaded = true;
                    }
                }
            }
            CdpProtocolEvent::LoadEventFired { session_id } => {
                if let Some(tid) = self.sid_to_tid.get(&session_id).cloned() {
                    if let Some(s) = self.sessions.get_mut(&tid) {
                        s.is_loading = false;
                        s.dom_content_loaded = true;
                        s.load_fired = true;
                    }
                }
            }
            CdpProtocolEvent::FrameNavigated { session_id, url, loader_id } => {
                if let Some(tid) = self.sid_to_tid.get(&session_id).cloned() {
                    if let Some(s) = self.sessions.get_mut(&tid) {
                        s.last_url = url;
                        if !loader_id.is_empty() {
                            s.last_loader_id = loader_id;
                        }
                    }
                }
            }
            CdpProtocolEvent::NavigatedWithinDocument { session_id, url } => {
                if let Some(tid) = self.sid_to_tid.get(&session_id).cloned() {
                    if let Some(s) = self.sessions.get_mut(&tid) {
                        s.last_url = url;
                        s.is_loading = false;
                        s.dom_content_loaded = true;
                        s.load_fired = true;
                    }
                }
            }
            CdpProtocolEvent::LifecycleEvent { session_id, name } => {
                if let Some(tid) = self.sid_to_tid.get(&session_id).cloned() {
                    if let Some(s) = self.sessions.get_mut(&tid) {
                        match name.as_str() {
                            "DOMContentLoaded" => s.dom_content_loaded = true,
                            "load" | "networkAlmostIdle" | "networkIdle" => {
                                s.is_loading = false;
                                s.load_fired = true;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn apply_events(&mut self, events: Vec<CdpProtocolEvent>, now_ms: u64) {
        for ev in events {
            self.apply_protocol_event(ev, now_ms);
        }
    }

    pub(crate) fn mark_navigation_started(&mut self, sid: &str) {
        if let Some(tid) = self.sid_to_tid.get(sid).cloned() {
            if let Some(s) = self.sessions.get_mut(&tid) {
                s.is_loading = true;
                s.dom_content_loaded = false;
                s.load_fired = false;
            }
        }
    }

    pub(crate) fn mark_session_loaded(&mut self, sid: &str) {
        if let Some(tid) = self.sid_to_tid.get(sid).cloned() {
            if let Some(s) = self.sessions.get_mut(&tid) {
                s.is_loading = false;
                s.dom_content_loaded = true;
                s.load_fired = true;
            }
        }
    }

    pub(crate) fn is_session_loaded(&self, sid: &str) -> bool {
        let Some(tid) = self.sid_to_tid.get(sid) else { return false; };
        self.sessions.get(tid).is_some_and(|s| s.load_fired || (!s.is_loading && s.dom_content_loaded))
    }

    pub(crate) fn pending_dialog_for_session(&self, sid: &str) -> Option<CdpJsDialog> {
        let tid = self.sid_to_tid.get(sid)?;
        self.sessions.get(tid)?.pending_dialog.clone()
    }

    pub(crate) fn clear_pending_dialog(&mut self, sid: &str) {
        if let Some(tid) = self.sid_to_tid.get(sid).cloned() {
            if let Some(s) = self.sessions.get_mut(&tid) {
                s.pending_dialog = None;
            }
        }
    }

    pub(crate) fn get_fp(&self, tid: &str) -> StateFingerprint {
        self.sessions.get(tid).map(|s| s.last_fp.clone()).unwrap_or_default()
    }

    pub(crate) fn set_fp(&mut self, tid: &str, fp: StateFingerprint) {
        if let Some(s) = self.sessions.get_mut(tid) {
            s.last_fp = fp;
        }
    }

    pub(crate) fn get_page_identity(&self, tid: &str) -> Option<BrowserPageIdentity> {
        self.sessions.get(tid).and_then(|s| s.last_page_identity.clone())
    }

    pub(crate) fn set_page_identity(&mut self, tid: &str, pid: BrowserPageIdentity) {
        if let Some(s) = self.sessions.get_mut(tid) {
            s.last_page_identity = Some(pid);
        }
    }

    pub(crate) fn record_managed_target(&mut self, tid: String) {
        self.managed_target_ids.retain(|id| id != &tid);
        self.managed_target_ids.push_back(tid);
        let hard_cap = Self::max_managed_tabs().saturating_mul(2).max(16);
        while self.managed_target_ids.len() > hard_cap {
            self.managed_target_ids.pop_front();
        }
    }

    pub(crate) fn remove_managed_target(&mut self, tid: &str) {
        self.managed_target_ids.retain(|id| id != tid);
    }

    pub(crate) fn managed_target_ids_vec(&self) -> Vec<String> {
        self.managed_target_ids.iter().cloned().collect()
    }

    pub(crate) fn is_managed_target(&self, tid: &str) -> bool {
        self.managed_target_ids.iter().any(|id| id == tid)
    }

    /// Prunes closed target IDs from the managed registry and session table against live `Target.getTargets`.
    pub(crate) fn sync_live_targets(&mut self, live_tids: &[String]) {
        self.managed_target_ids.retain(|id| live_tids.iter().any(|l| l == id));
        let dead_attached: Vec<String> = self
            .sessions
            .keys()
            .filter(|k| !live_tids.iter().any(|l| l == *k))
            .cloned()
            .collect();
        for tid in dead_attached {
            let _ = self.evict_target(&tid);
        }
    }

    pub(crate) fn open_dialog_count(&self) -> usize {
        self.sessions.values().filter(|s| s.pending_dialog.is_some()).count()
    }

    pub(crate) fn health_snapshot(&self, now_ms: u64) -> Value {
        self.health.to_json(
            now_ms,
            self.sessions.len(),
            self.managed_target_ids.len(),
            Self::max_managed_tabs(),
            self.open_dialog_count(),
        )
    }
}

/// Sends a CDP command through `conn`, reconciles all in-flight protocol events into `pool`,
/// updates health telemetry, and returns `(result, auto_handled_dialogs)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn send_cdp_tracked(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    method: &str,
    params: Value,
    session_id: Option<&str>,
    timeout: Duration,
    beforeunload_policy: CdpBeforeUnloadPolicy,
    cancel: Option<&CancellationToken>,
) -> Result<(Value, Vec<AutoHandledDialog>), String> {
    let res = conn.send_cdp_with_events(method, params, session_id, timeout, beforeunload_policy, cancel);
    // CRITICAL: Flush queued protocol events into `session_pool` on BOTH Ok AND Err paths so
    // `JsDialogOpening`, `JsDialogClosed`, `TargetDetached`, and `TargetCrashed` are NEVER lost!
    let queued = conn.take_queued_events();
    if !queued.is_empty() {
        lock_unpoison(pool_mutex).apply_events(queued, now_ms());
    }
    let outcome = res?;
    let mut pool = lock_unpoison(pool_mutex);
    pool.health.commands_ok = pool.health.commands_ok.saturating_add(1);
    pool.health.consecutive_timeouts = 0;
    pool.health.last_rtt_ms = outcome.rtt_ms;
    if !outcome.auto_handled_dialogs.is_empty() {
        pool.health.dialogs_auto_handled = pool
            .health
            .dialogs_auto_handled
            .saturating_add(outcome.auto_handled_dialogs.len() as u64);
    }
    Ok((outcome.result, outcome.auto_handled_dialogs))
}

/// Lists all live Chrome page tabs and prunes dead targets from the session pool & managed ledger.
pub(crate) fn list_page_targets_synced(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    cancel: Option<&CancellationToken>,
) -> Result<Vec<Value>, String> {
    conn.enable_target_discovery_async();
    let (res, _) = send_cdp_tracked(
        conn,
        pool_mutex,
        "Target.getTargets",
        json!({}),
        None,
        CDP_IO_TIMEOUT,
        CdpBeforeUnloadPolicy::Accept,
        cancel,
    )?;
    let infos = res.get("targetInfos").and_then(Value::as_array).cloned().unwrap_or_default();
    let page_infos: Vec<Value> = infos
        .into_iter()
        .filter(|t| t.get("type").and_then(Value::as_str) == Some("page"))
        .collect();
    let live_tids: Vec<String> = page_infos
        .iter()
        .filter_map(|t| t.get("targetId").and_then(Value::as_str).map(str::to_string))
        .collect();
    let mut pool = lock_unpoison(pool_mutex);
    pool.sync_live_targets(&live_tids);
    let active_tid = pool
        .active_target_id
        .clone()
        .or_else(|| conn.attached_target_id.clone());
    let tabs = page_infos
        .into_iter()
        .map(|t| {
            let tid = t.get("targetId").and_then(Value::as_str).unwrap_or("");
            let url = t.get("url").and_then(Value::as_str).unwrap_or("");
            let title = t.get("title").and_then(Value::as_str).unwrap_or("");
            json!({
                "targetId": tid,
                "title": title,
                "url": redact_cdp_url(url),
                "attached": active_tid.as_deref() == Some(tid),
                "managed": pool.is_managed_target(tid)
            })
        })
        .collect();
    Ok(tabs)
}

/// Attaches to `target_id` using the bounded LRU `CdpSessionPool`, enabling `Page`, `Runtime`,
/// and `Page.setLifecycleEventsEnabled` once per session and cleanly detaching LRU victims.
pub(crate) fn attach_target_pooled(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    target_id: &str,
    activate: bool,
    cancel: Option<&CancellationToken>,
) -> Result<String, String> {
    conn.enable_target_discovery_async();
    if let Ok(events) = conn.drain_incoming_nonblocking() {
        if !events.is_empty() {
            lock_unpoison(pool_mutex).apply_events(events, now_ms());
        }
    }
    let cached_opt = { lock_unpoison(pool_mutex).session_id_for_target(target_id, now_ms()) };
    if let Some(cached_sid) = cached_opt {
        conn.attached_target_id = Some(target_id.to_string());
        conn.attached_session_id = Some(cached_sid.clone());
        if activate {
            let _ = send_cdp_tracked(
                conn,
                pool_mutex,
                "Target.activateTarget",
                json!({ "targetId": target_id }),
                None,
                Duration::from_secs(3),
                CdpBeforeUnloadPolicy::Accept,
                cancel,
            );
        }
        return Ok(cached_sid);
    }
    let (res, _) = send_cdp_tracked(
        conn,
        pool_mutex,
        "Target.attachToTarget",
        json!({ "targetId": target_id, "flatten": true }),
        None,
        CDP_IO_TIMEOUT,
        CdpBeforeUnloadPolicy::Accept,
        cancel,
    )?;
    let sid = res
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Target.attachToTarget returned no sessionId for '{target_id}'"))?
        .to_string();
    let evicted = lock_unpoison(pool_mutex).register_attached_session(target_id.to_string(), sid.clone(), now_ms());
    if let Some(old_sid) = evicted {
        let _ = conn.send_cdp("Target.detachFromTarget", json!({ "sessionId": old_sid }), None, Duration::from_secs(2), None);
    }
    conn.attached_target_id = Some(target_id.to_string());
    conn.attached_session_id = Some(sid.clone());
    let _ = send_cdp_tracked(conn, pool_mutex, "Page.enable", json!({}), Some(&sid), Duration::from_secs(3), CdpBeforeUnloadPolicy::Accept, cancel);
    let _ = send_cdp_tracked(conn, pool_mutex, "Runtime.enable", json!({}), Some(&sid), Duration::from_secs(3), CdpBeforeUnloadPolicy::Accept, cancel);
    let _ = send_cdp_tracked(conn, pool_mutex, "Page.setLifecycleEventsEnabled", json!({ "enabled": true }), Some(&sid), Duration::from_secs(2), CdpBeforeUnloadPolicy::Accept, cancel);
    if activate {
        let _ = send_cdp_tracked(conn, pool_mutex, "Target.activateTarget", json!({ "targetId": target_id }), None, Duration::from_secs(3), CdpBeforeUnloadPolicy::Accept, cancel);
    }
    Ok(sid)
}

/// Resolves & attaches the target tab requested by `args` (or reuses the active pooled session).
pub(crate) fn ensure_attached_session_pooled(
    conn: &mut CdpConnection,
    pool_mutex: &Mutex<CdpSessionPool>,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<(String, String), String> {
    if let Ok(events) = conn.drain_incoming_nonblocking() {
        if !events.is_empty() {
            lock_unpoison(pool_mutex).apply_events(events, now_ms());
        }
    }
    let req_tid = args.get("target_id").or_else(|| args.get("targetId")).and_then(Value::as_str).filter(|s| !s.is_empty());
    let url_hint = args.get("url_contains").or_else(|| args.get("urlContains")).and_then(Value::as_str).filter(|s| !s.is_empty());
    let title_hint = args.get("title_contains").or_else(|| args.get("titleContains")).and_then(Value::as_str).filter(|s| !s.is_empty());
    if let Some(tid) = req_tid {
        return Ok((tid.to_string(), attach_target_pooled(conn, pool_mutex, tid, true, cancel)?));
    }
    if url_hint.is_some() || title_hint.is_some() {
        let targets = list_page_targets_synced(conn, pool_mutex, cancel)?;
        if let Some(hit) = targets.iter().find(|t| {
            let u = t.get("url").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            let ti = t.get("title").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            url_hint.is_none_or(|h| u.contains(&h.to_ascii_lowercase()))
                && title_hint.is_none_or(|h| ti.contains(&h.to_ascii_lowercase()))
        }) {
            let tid = hit["targetId"].as_str().unwrap_or("").to_string();
            return Ok((tid.clone(), attach_target_pooled(conn, pool_mutex, &tid, true, cancel)?));
        }
        return Err("No open Chrome tab matched url_contains/title_contains filter".to_string());
    }
    let active_opt = { lock_unpoison(pool_mutex).active_target_and_session() };
    if let Some((tid, sid)) = active_opt {
        conn.attached_target_id = Some(tid.clone());
        conn.attached_session_id = Some(sid.clone());
        return Ok((tid, sid));
    }
    if let (Some(tid), Some(sid)) = (conn.attached_target_id.clone(), conn.attached_session_id.clone()) {
        lock_unpoison(pool_mutex).register_attached_session(tid.clone(), sid.clone(), now_ms());
        return Ok((tid, sid));
    }
    let targets = list_page_targets_synced(conn, pool_mutex, cancel)?;
    let chosen = targets
        .iter()
        .find(|t| {
            let u = t.get("url").and_then(Value::as_str).unwrap_or("");
            u.starts_with("https://") || u.starts_with("http://")
        })
        .or_else(|| targets.first())
        .ok_or_else(|| "Chrome has no open page tabs".to_string())?;
    let tid = chosen["targetId"].as_str().unwrap_or("").to_string();
    Ok((tid.clone(), attach_target_pooled(conn, pool_mutex, &tid, false, cancel)?))
}
