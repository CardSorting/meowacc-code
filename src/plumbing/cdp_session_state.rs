// [LAYER: PLUMBING]
//! Pure deterministic Chrome CDP session resilience state machines:
//! - Strict transport vs. command-level error classification (`CdpTransportErrorKind`): guarantees
//!   command timeouts, JS dialogs, and detached tabs NEVER tear down an approved Chrome WebSocket.
//! - Zero-freeze `Page.javascriptDialogOpening` (`beforeunload` / `alert` / `confirm` / `prompt`)
//!   event policy engine (`decide_js_dialog_action`).
//! - Protocol event parser (`parse_cdp_protocol_event`) for lifecycle, dialog, and target events.
//! - Bounded managed-tab reuse & deduplication planner (`plan_tab_navigation_reuse`) that prevents
//!   infinite tab proliferation while never closing user-opened tabs.
//! - Deterministic transport/session health telemetry (`CdpSessionHealthStats`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Default ceiling for automation-created Chrome tabs before reclaiming the oldest idle managed tab.
pub const DEFAULT_MAX_MANAGED_TABS: usize = 8;
/// Maximum attached CDP target sessions held simultaneously in the bounded LRU session pool.
pub const MAX_ATTACHED_CDP_SESSIONS: usize = 16;

/// Typed classification of CDP command & transport errors.
/// Only `FatalSocketLoss` justifies tearing down the approved Chrome WebSocket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CdpTransportErrorKind {
    FatalSocketLoss,
    CommandTimeout,
    Cancelled,
    JsDialogBlocking,
    SessionDetached,
    ExecutionContextDestroyed,
    TargetCrashed,
    ProtocolError,
}

impl CdpTransportErrorKind {
    pub fn is_fatal_socket_loss(self) -> bool {
        matches!(self, Self::FatalSocketLoss)
    }

    pub fn is_session_invalidated(self) -> bool {
        matches!(self, Self::SessionDetached | Self::ExecutionContextDestroyed | Self::TargetCrashed)
    }

    pub fn requires_liveness_probe(self) -> bool {
        matches!(self, Self::CommandTimeout)
    }
}

/// Pure classifier separating true socket death from recoverable command/session/dialog errors.
pub fn classify_cdp_error(err: &str) -> CdpTransportErrorKind {
    let lower = err.to_ascii_lowercase();
    if err.contains("CHROME_JS_DIALOG_OPEN") {
        return CdpTransportErrorKind::JsDialogBlocking;
    }
    if err.contains("CHROME_TAB_CRASHED") || lower.contains("target crashed") || lower.contains("inspected target crashed") {
        return CdpTransportErrorKind::TargetCrashed;
    }
    if err.contains("CHROME_SESSION_DETACHED")
        || lower.contains("session with given id not found")
        || lower.contains("no target with given id")
        || lower.contains("target closed")
        || lower.contains("inspected target navigated or closed")
    {
        return CdpTransportErrorKind::SessionDetached;
    }
    if lower.contains("execution context was destroyed") || lower.contains("cannot find context with specified id") {
        return CdpTransportErrorKind::ExecutionContextDestroyed;
    }
    if err.contains("CHROME_CDP_COMMAND_TIMEOUT") || lower.contains("cdp read timeout") {
        return CdpTransportErrorKind::CommandTimeout;
    }
    if lower.contains("cdp request cancelled")
        || err.contains("CHROME_CDP_HANDSHAKE_CANCELLED")
        || err.contains("CHROME_CDP_HARD_LOCKED")
    {
        return CdpTransportErrorKind::Cancelled;
    }
    if lower.contains("cdp write failed")
        || lower.contains("cdp flush failed")
        || lower.contains("cdp websocket eof")
        || lower.contains("websocket closed")
        || lower.contains("cdp read error")
        || lower.contains("cdp keepalive read error")
        || lower.contains("cdp socket hangup")
        || lower.contains("cdp fragmented message exceeded")
        || lower.contains("unsupported websocket opcode")
        || lower.contains("cdp websocket frame exceeds")
        || lower.contains("broken pipe")
        || lower.contains("connection reset")
    {
        return CdpTransportErrorKind::FatalSocketLoss;
    }
    CdpTransportErrorKind::ProtocolError
}

/// Active JavaScript dialog (`beforeunload`, `alert`, `confirm`, `prompt`) reported by Chrome CDP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdpJsDialog {
    pub dialog_type: String,
    pub message: String,
    pub url: String,
    pub default_prompt: String,
    pub has_browser_handler: bool,
    pub opened_at_ms: u64,
}

/// Policy controlling how `beforeunload` dialogs are handled during navigation/reload/close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CdpBeforeUnloadPolicy {
    Accept,
    Dismiss,
    Block,
}

impl CdpBeforeUnloadPolicy {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.unwrap_or("").trim().to_ascii_lowercase().as_str() {
            "dismiss" | "stay" | "cancel" | "reject" => Self::Dismiss,
            "block" | "prompt" | "manual" | "report" => Self::Block,
            _ => Self::Accept,
        }
    }
}

/// Immediate transport action taken when `Page.javascriptDialogOpening` arrives mid-command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CdpDialogDecision {
    AutoAccept,
    AutoDismiss,
    InterruptWithError,
    ObserveOnly,
}

/// Returns true when Chrome rejects `Page.handleJavaScriptDialog` because the dialog already closed.
pub fn is_no_dialog_showing_error(err: &str) -> bool {
    err.to_ascii_lowercase().contains("no dialog is showing")
}

/// Decides how `send_cdp_with_events` responds to an incoming `Page.javascriptDialogOpening`
/// without blocking for the full 12s command timeout or tearing down the WebSocket.
pub fn decide_js_dialog_action(
    dialog: &CdpJsDialog,
    active_cdp_method: &str,
    policy: CdpBeforeUnloadPolicy,
) -> CdpDialogDecision {
    if active_cdp_method == "Page.handleJavaScriptDialog" {
        return CdpDialogDecision::ObserveOnly;
    }
    if dialog.dialog_type.eq_ignore_ascii_case("beforeunload") {
        let is_nav_or_close = matches!(
            active_cdp_method,
            "Page.navigate"
                | "Page.reload"
                | "Page.close"
                | "Target.closeTarget"
                | "Runtime.evaluate"
                | "Input.dispatchMouseEvent"
                | "Input.dispatchKeyEvent"
        );
        if !is_nav_or_close {
            return CdpDialogDecision::InterruptWithError;
        }
        return match policy {
            CdpBeforeUnloadPolicy::Accept => CdpDialogDecision::AutoAccept,
            CdpBeforeUnloadPolicy::Dismiss => CdpDialogDecision::AutoDismiss,
            CdpBeforeUnloadPolicy::Block => CdpDialogDecision::InterruptWithError,
        };
    }
    CdpDialogDecision::InterruptWithError
}

/// Record of a dialog automatically resolved by the transport (returned for full transparency).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoHandledDialog {
    pub dialog_type: String,
    pub message: String,
    pub accepted: bool,
}

/// Typed CDP unsolicited protocol events parsed from WebSocket Text frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CdpProtocolEvent {
    JsDialogOpening { session_id: String, dialog: CdpJsDialog },
    JsDialogClosed { session_id: String, result: bool },
    TargetDetached { session_id: String, target_id: Option<String> },
    TargetDestroyed { target_id: String },
    TargetCrashed { session_id: String },
    FrameStartedLoading { session_id: String },
    FrameStoppedLoading { session_id: String },
    DomContentLoaded { session_id: String },
    LoadEventFired { session_id: String },
    FrameNavigated { session_id: String, url: String, loader_id: String },
    NavigatedWithinDocument { session_id: String, url: String },
    LifecycleEvent { session_id: String, name: String },
}

/// Parses an unsolicited CDP JSON-RPC notification (no `"id"`) into a typed [`CdpProtocolEvent`].
pub fn parse_cdp_protocol_event(msg: &Value, now_ms: u64) -> Option<CdpProtocolEvent> {
    if msg.get("id").is_some() {
        return None;
    }
    let method = msg.get("method").and_then(Value::as_str)?;
    let sid = msg.get("sessionId").and_then(Value::as_str).unwrap_or("").to_string();
    let params = msg.get("params").unwrap_or(&Value::Null);
    match method {
        "Page.javascriptDialogOpening" => Some(CdpProtocolEvent::JsDialogOpening {
            session_id: sid,
            dialog: CdpJsDialog {
                dialog_type: params.get("type").and_then(Value::as_str).unwrap_or("alert").to_string(),
                message: params.get("message").and_then(Value::as_str).unwrap_or("").chars().take(240).collect(),
                url: params.get("url").and_then(Value::as_str).unwrap_or("").chars().take(240).collect(),
                default_prompt: params.get("defaultPrompt").and_then(Value::as_str).unwrap_or("").chars().take(120).collect(),
                has_browser_handler: params.get("hasBrowserHandler").and_then(Value::as_bool).unwrap_or(false),
                opened_at_ms: now_ms,
            },
        }),
        "Page.javascriptDialogClosed" => Some(CdpProtocolEvent::JsDialogClosed {
            session_id: sid,
            result: params.get("result").and_then(Value::as_bool).unwrap_or(false),
        }),
        "Target.detachedFromTarget" => {
            let detached_sid = params.get("sessionId").and_then(Value::as_str).unwrap_or(&sid).to_string();
            let tid = params.get("targetId").and_then(Value::as_str).map(str::to_string);
            Some(CdpProtocolEvent::TargetDetached { session_id: detached_sid, target_id: tid })
        }
        "Target.targetDestroyed" => {
            let tid = params.get("targetId").and_then(Value::as_str)?.to_string();
            Some(CdpProtocolEvent::TargetDestroyed { target_id: tid })
        }
        "Inspector.targetCrashed" => Some(CdpProtocolEvent::TargetCrashed { session_id: sid }),
        "Page.frameStartedLoading" => Some(CdpProtocolEvent::FrameStartedLoading { session_id: sid }),
        "Page.frameStoppedLoading" => Some(CdpProtocolEvent::FrameStoppedLoading { session_id: sid }),
        "Page.domContentEventFired" => Some(CdpProtocolEvent::DomContentLoaded { session_id: sid }),
        "Page.loadEventFired" => Some(CdpProtocolEvent::LoadEventFired { session_id: sid }),
        "Page.frameNavigated" => {
            // Only top-level frame navigations (no `parentId`) update the tab's document identity.
            let frame = params.get("frame")?;
            if frame.get("parentId").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
                return None;
            }
            Some(CdpProtocolEvent::FrameNavigated {
                session_id: sid,
                url: frame.get("url").and_then(Value::as_str).unwrap_or("").to_string(),
                loader_id: frame.get("loaderId").and_then(Value::as_str).unwrap_or("").to_string(),
            })
        }
        "Page.navigatedWithinDocument" => Some(CdpProtocolEvent::NavigatedWithinDocument {
            session_id: sid,
            url: params.get("url").and_then(Value::as_str).unwrap_or("").to_string(),
        }),
        "Page.lifecycleEvent" => {
            let name = params.get("name").and_then(Value::as_str)?;
            if matches!(name, "DOMContentLoaded" | "load" | "networkAlmostIdle" | "networkIdle" | "firstContentfulPaint") {
                Some(CdpProtocolEvent::LifecycleEvent { session_id: sid, name: name.to_string() })
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Returns true when a tab URL is a reusable blank/new-tab placeholder.
pub fn is_blank_tab_url(url: &str) -> bool {
    let u = url.trim().to_ascii_lowercase();
    u.is_empty()
        || u == "about:blank"
        || u.starts_with("chrome://newtab")
        || u.starts_with("chrome://new-tab-page")
        || u.starts_with("edge://newtab")
}

/// Produces a deterministic canonical URL for tab deduplication: lowercases scheme+host,
/// strips `#fragment` and trailing `/`, and drops volatile tracking parameters (`utm_*`, `fbclid`, `gclid`).
pub fn canonical_match_url(raw: &str) -> String {
    let no_frag = raw.trim().split('#').next().unwrap_or("").trim();
    let (base, query_opt) = match no_frag.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (no_frag, None),
    };
    let clean_base = if let Some((scheme, rest)) = base.split_once("://") {
        match rest.find('/') {
            Some(idx) => {
                let host = rest[..idx].to_ascii_lowercase();
                let path = rest[idx..].trim_end_matches('/');
                format!("{}://{}{}", scheme.to_ascii_lowercase(), host, path)
            }
            None => format!("{}://{}", scheme.to_ascii_lowercase(), rest.to_ascii_lowercase()),
        }
    } else {
        base.trim_end_matches('/').to_ascii_lowercase()
    };
    let Some(q) = query_opt else {
        return clean_base;
    };
    let mut kept: Vec<&str> = q
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("").trim().to_ascii_lowercase();
            !key.is_empty()
                && !key.starts_with("utm_")
                && !matches!(key.as_str(), "fbclid" | "gclid" | "mc_cid" | "mc_eid")
        })
        .collect();
    if kept.is_empty() {
        clean_base
    } else {
        kept.sort_unstable();
        format!("{clean_base}?{}", kept.join("&"))
    }
}

/// Deterministic tab reuse / bounded creation plan produced before touching Chrome tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CdpTabReusePlan {
    ReuseExisting { target_id: String, needs_navigate: bool, reason: &'static str },
    CreateNew { evict_managed_target_id: Option<String>, reason: &'static str },
}

/// Plans deterministic tab selection/reuse/reclamation for `navigate` and `new_tab`:
/// 1. Deduplicates identical canonical URLs (unless `force_new_tab=true`).
/// 2. Reuses blank/new-tab placeholders before allocating a new Chrome tab.
/// 3. Enforces `max_managed_tabs` by reclaiming the oldest idle automation-created tab
///    (NEVER closing user-opened tabs!).
#[allow(clippy::too_many_arguments)]
pub fn plan_tab_navigation_reuse(
    tabs: &[Value],
    target_url: &str,
    attached_tid: Option<&str>,
    managed_ids: &[String],
    reuse_existing: bool,
    want_new_tab: bool,
    force_new_tab: bool,
    force_reload: bool,
    max_managed_tabs: usize,
) -> CdpTabReusePlan {
    let want_canon = canonical_match_url(target_url);
    let cap = max_managed_tabs.clamp(2, 24);
    fn tab_id(t: &Value) -> &str {
        t.get("targetId").and_then(Value::as_str).unwrap_or("")
    }
    fn tab_url(t: &Value) -> &str {
        t.get("url").and_then(Value::as_str).unwrap_or("")
    }

    // 1. Exact canonical URL deduplication (stops infinite duplicate tabs even if caller passes new_tab=true!)
    if !force_new_tab && !is_blank_tab_url(target_url) {
        if let Some(hit) = tabs.iter().find(|t| canonical_match_url(tab_url(t)) == want_canon) {
            return CdpTabReusePlan::ReuseExisting {
                target_id: tab_id(hit).to_string(),
                needs_navigate: force_reload,
                reason: "exact_url_match",
            };
        }
    }

    // 2. Standard in-place navigation: reuse active attached tab or a managed/blank tab before creating new.
    if !want_new_tab {
        if reuse_existing {
            if let Some(tid) = attached_tid.filter(|id| tabs.iter().any(|t| tab_id(t) == *id)) {
                return CdpTabReusePlan::ReuseExisting {
                    target_id: tid.to_string(),
                    needs_navigate: true,
                    reason: "reuse_attached_tab",
                };
            }
            if let Some(m_tid) = managed_ids.iter().rev().find(|id| tabs.iter().any(|t| tab_id(t) == id.as_str())) {
                return CdpTabReusePlan::ReuseExisting {
                    target_id: m_tid.clone(),
                    needs_navigate: true,
                    reason: "reuse_managed_tab",
                };
            }
        }
        if let Some(blank) = tabs.iter().find(|t| is_blank_tab_url(tab_url(t))) {
            return CdpTabReusePlan::ReuseExisting {
                target_id: tab_id(blank).to_string(),
                needs_navigate: !is_blank_tab_url(target_url),
                reason: "reuse_blank_tab",
            };
        }
        if let Some(tid) = attached_tid.filter(|id| tabs.iter().any(|t| tab_id(t) == *id)) {
            return CdpTabReusePlan::ReuseExisting {
                target_id: tid.to_string(),
                needs_navigate: true,
                reason: "reuse_attached_tab",
            };
        }
        if let Some(first) = tabs.iter().find(|t| {
            let u = tab_url(t);
            u.starts_with("https://") || u.starts_with("http://")
        }).or_else(|| tabs.first()) {
            return CdpTabReusePlan::ReuseExisting {
                target_id: tab_id(first).to_string(),
                needs_navigate: true,
                reason: "reuse_existing_page_tab",
            };
        }
    }

    // 3. New tab requested (or Chrome has 0 tabs): reuse blank tab first unless force_new_tab=true!
    if !force_new_tab {
        if let Some(blank) = tabs.iter().find(|t| is_blank_tab_url(tab_url(t))) {
            return CdpTabReusePlan::ReuseExisting {
                target_id: tab_id(blank).to_string(),
                needs_navigate: !is_blank_tab_url(target_url),
                reason: "reuse_blank_tab",
            };
        }
    }

    // 4. Enforce bounded managed-tab ceiling (reclaim oldest idle automation-created tab; NEVER user tabs!).
    let live_managed: Vec<&String> = managed_ids
        .iter()
        .filter(|id| tabs.iter().any(|t| tab_id(t) == id.as_str()))
        .collect();
    if live_managed.len() >= cap {
        let evict = live_managed
            .iter()
            .find(|id| Some(id.as_str()) != attached_tid)
            .or_else(|| live_managed.first())
            .map(|id| (*id).clone());
        return CdpTabReusePlan::CreateNew {
            evict_managed_target_id: evict,
            reason: "managed_tab_cap_reclaim",
        };
    }

    CdpTabReusePlan::CreateNew {
        evict_managed_target_id: None,
        reason: "new_managed_tab",
    }
}

/// Deterministic bounded health & resilience telemetry for a live CDP session pool.
#[derive(Debug, Default, Clone)]
pub struct CdpSessionHealthStats {
    pub connected_at_ms: u64,
    pub commands_ok: u64,
    pub commands_timed_out: u64,
    pub consecutive_timeouts: u32,
    pub dialogs_auto_handled: u64,
    pub stale_sessions_recovered: u64,
    pub keepalive_pings_sent: u64,
    pub events_drained: u64,
    pub managed_tabs_created: u64,
    pub managed_tabs_reused: u64,
    pub managed_tabs_reclaimed: u64,
    pub last_rtt_ms: u64,
}

impl CdpSessionHealthStats {
    pub fn to_json(
        &self,
        now_ms: u64,
        attached_sessions: usize,
        managed_tabs: usize,
        max_managed_tabs: usize,
        open_dialogs: usize,
    ) -> Value {
        json!({
            "connectedUptimeMs": if self.connected_at_ms > 0 { now_ms.saturating_sub(self.connected_at_ms) } else { 0 },
            "commandsOk": self.commands_ok,
            "commandsTimedOut": self.commands_timed_out,
            "consecutiveTimeouts": self.consecutive_timeouts,
            "dialogsAutoHandled": self.dialogs_auto_handled,
            "staleSessionsRecovered": self.stale_sessions_recovered,
            "keepalivePingsSent": self.keepalive_pings_sent,
            "eventsDrained": self.events_drained,
            "attachedSessions": attached_sessions,
            "attachedSessionsCap": MAX_ATTACHED_CDP_SESSIONS,
            "managedTabs": managed_tabs,
            "managedTabsCap": max_managed_tabs,
            "managedTabsCreated": self.managed_tabs_created,
            "managedTabsReused": self.managed_tabs_reused,
            "managedTabsReclaimed": self.managed_tabs_reclaimed,
            "openDialogs": open_dialogs,
            "lastRttMs": self.last_rtt_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_classifier_separates_command_timeout_and_session_loss_from_fatal_socket_loss() {
        assert_eq!(classify_cdp_error("CDP read timeout waiting for response (method=Page.navigate)"), CdpTransportErrorKind::CommandTimeout);
        assert!(!classify_cdp_error("CDP read timeout waiting for response").is_fatal_socket_loss());
        assert!(classify_cdp_error("CDP read timeout waiting for response").requires_liveness_probe());

        assert_eq!(classify_cdp_error("CDP WebSocket EOF (method=Runtime.evaluate)"), CdpTransportErrorKind::FatalSocketLoss);
        assert_eq!(classify_cdp_error("CDP write failed: Broken pipe"), CdpTransportErrorKind::FatalSocketLoss);
        assert_eq!(classify_cdp_error("CDP socket hangup (POLLHUP)"), CdpTransportErrorKind::FatalSocketLoss);

        assert_eq!(classify_cdp_error("CDP Runtime.evaluate failed: Session with given id not found"), CdpTransportErrorKind::SessionDetached);
        assert!(classify_cdp_error("CDP Runtime.evaluate failed: Execution context was destroyed").is_session_invalidated());
        assert_eq!(classify_cdp_error("CHROME_JS_DIALOG_OPEN: type=alert"), CdpTransportErrorKind::JsDialogBlocking);
        assert_eq!(classify_cdp_error("CHROME_TAB_CRASHED: tab crashed"), CdpTransportErrorKind::TargetCrashed);
        assert_eq!(classify_cdp_error("CDP request cancelled"), CdpTransportErrorKind::Cancelled);
    }

    #[test]
    fn beforeunload_dialog_policy_auto_accepts_navigation_and_interrupts_unexpected_alerts() {
        let bu = CdpJsDialog {
            dialog_type: "beforeunload".into(),
            message: "Leave site?".into(),
            url: "https://kdp.amazon.com/title".into(),
            default_prompt: String::new(),
            has_browser_handler: true,
            opened_at_ms: 1_000,
        };
        assert_eq!(decide_js_dialog_action(&bu, "Page.navigate", CdpBeforeUnloadPolicy::Accept), CdpDialogDecision::AutoAccept);
        assert_eq!(decide_js_dialog_action(&bu, "Page.reload", CdpBeforeUnloadPolicy::Dismiss), CdpDialogDecision::AutoDismiss);
        assert_eq!(decide_js_dialog_action(&bu, "Target.closeTarget", CdpBeforeUnloadPolicy::Block), CdpDialogDecision::InterruptWithError);
        assert_eq!(decide_js_dialog_action(&bu, "Page.handleJavaScriptDialog", CdpBeforeUnloadPolicy::Accept), CdpDialogDecision::ObserveOnly);

        let alert = CdpJsDialog { dialog_type: "alert".into(), ..bu };
        assert_eq!(decide_js_dialog_action(&alert, "Runtime.evaluate", CdpBeforeUnloadPolicy::Accept), CdpDialogDecision::InterruptWithError);
    }

    #[test]
    fn protocol_event_parser_decodes_dialogs_detaches_crashes_and_top_frame_navigations() {
        let ev = parse_cdp_protocol_event(
            &json!({ "method": "Page.javascriptDialogOpening", "sessionId": "s1", "params": { "type": "beforeunload", "message": "Unsaved", "url": "https://a.test" } }),
            42,
        ).unwrap();
        assert!(matches!(ev, CdpProtocolEvent::JsDialogOpening { ref session_id, ref dialog } if session_id == "s1" && dialog.dialog_type == "beforeunload"));

        // Subframe navigation (with parentId) MUST be ignored; top-level frame is parsed.
        assert!(parse_cdp_protocol_event(&json!({ "method": "Page.frameNavigated", "sessionId": "s1", "params": { "frame": { "parentId": "root", "url": "https://ads.test" } } }), 42).is_none());
        let nav = parse_cdp_protocol_event(&json!({ "method": "Page.frameNavigated", "sessionId": "s1", "params": { "frame": { "url": "https://kdp.amazon.com", "loaderId": "L9" } } }), 42).unwrap();
        assert!(matches!(nav, CdpProtocolEvent::FrameNavigated { ref loader_id, .. } if loader_id == "L9"));

        let det = parse_cdp_protocol_event(&json!({ "method": "Target.detachedFromTarget", "params": { "sessionId": "s1", "targetId": "t1" } }), 42).unwrap();
        assert!(matches!(det, CdpProtocolEvent::TargetDetached { ref session_id, target_id: Some(ref tid) } if session_id == "s1" && tid == "t1"));

        // Responses with an `id` are NEVER treated as events.
        assert!(parse_cdp_protocol_event(&json!({ "id": 1, "method": "Page.loadEventFired" }), 42).is_none());
    }

    #[test]
    fn tab_reuse_planner_deduplicates_urls_reuses_blank_and_caps_managed_tabs_without_touching_user_tabs() {
        let tabs = vec![
            json!({ "targetId": "user-1", "url": "https://mail.google.com/mail/u/0/#inbox" }),
            json!({ "targetId": "m-1", "url": "https://kdp.amazon.com/en_US/bookshelf?utm_source=abc" }),
            json!({ "targetId": "m-2", "url": "https://kdp.amazon.com/en_US/title-setup/v2" }),
        ];
        let managed = vec!["m-1".to_string(), "m-2".to_string()];

        // 1. Exact canonical match (ignoring utm_source + #fragment) reuses m-1 even when want_new_tab=true!
        let p1 = plan_tab_navigation_reuse(&tabs, "https://kdp.amazon.com/en_US/bookshelf/#top", Some("m-2"), &managed, true, true, false, false, 2);
        assert_eq!(p1, CdpTabReusePlan::ReuseExisting { target_id: "m-1".into(), needs_navigate: false, reason: "exact_url_match" });

        // 2. New distinct URL at managed cap=2 reclaims oldest non-active managed tab (m-1), NEVER user-1!
        let p2 = plan_tab_navigation_reuse(&tabs, "https://kdp.amazon.com/en_US/title-setup/v3", Some("m-2"), &managed, true, true, false, false, 2);
        assert_eq!(p2, CdpTabReusePlan::CreateNew { evict_managed_target_id: Some("m-1".into()), reason: "managed_tab_cap_reclaim" });

        // 3. Blank tab placeholder is reused before creating any new tab!
        let with_blank = vec![
            json!({ "targetId": "user-1", "url": "https://mail.google.com/" }),
            json!({ "targetId": "b-1", "url": "about:blank" }),
        ];
        let p3 = plan_tab_navigation_reuse(&with_blank, "https://example.com/page", Some("user-1"), &[], true, true, false, false, 8);
        assert_eq!(p3, CdpTabReusePlan::ReuseExisting { target_id: "b-1".into(), needs_navigate: true, reason: "reuse_blank_tab" });
    }
}
