// [LAYER: INFRASTRUCTURE]
//! Cross-process Live Agent Presence & Bidirectional Human Override Bus (`~/.heav3ns/live_presence/`).
//!
//! Connects headless `heav3ns-micro mcp` / CLI CUA workers to the native macOS `MEOWACC` Overlay HUD,
//! Focus Screen Aura, and Live Multiplayer Agent Cursor with zero workspace pollution (`ADR-0029`):
//! - `presence.json`: atomic `0o600` live telemetry of who has control, what action is executing,
//!   exact cursor/target coordinates, controlled window bounds, and rolling step history.
//! - `human_override.json`: atomic `0o600` kill-switch written by `MEOWACC` Overlay when the user
//!   clicks "Take Over", presses `⌃⌥Esc` / `Esc×2`, or grabs physical mouse/keyboard.
//! - `overlay_bounds.json`: atomic `0o600` screen rect of the floating Overlay Pill so external
//!   MCP CUA clicks enforce cross-process `HS-27` self-click protection.

use crate::domain::types::cua_form_types::{MissingFieldPromptReply, MissingFieldPromptRequest};
use crate::infrastructure::workspace_state_dir::{
    ensure_private_runtime_dir, external_state_namespace_root, write_atomic_private,
};
use crate::plumbing::cua_focus_trap::{ActiveFocusRing, FocusTrapState, SimulatedCursorMode};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::secret_redactor::DeterministicSecretRedactor;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::SystemTime;

const MAX_RECENT_STEPS: usize = 10;
const MAX_CURSOR_WAYPOINTS: usize = 8;
const OVERRIDE_MAX_AGE_MS: u64 = 30 * 60 * 1_000;
const OVERLAY_BOUNDS_MAX_AGE_MS: u64 = 120 * 1_000;
const OVERLAY_ALIVE_PID_MAX_AGE_MS: u64 = 24 * 60 * 60 * 1_000;
const FIELD_ACTIVITY_FRESH_MS: u64 = 15_000;

/// Single step breadcrumb displayed in the Overlay Dynamic Island & Focus Screen activity timeline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CuaPresenceStep {
    pub seq: u64,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub target_app: String,
    pub at_ms: u64,
}

/// One recent simulated cursor waypoint rendered as a numbered ghost trail on the Overlay reticle.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CuaCursorWaypoint {
    pub seq: u64,
    pub point: [f64; 2],
    pub kind: String,
    pub label: String,
    pub at_ms: u64,
}

/// Wire payload atomically persisted to `~/.heav3ns/live_presence/presence.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaLivePresenceSnapshot {
    pub version: u32,
    pub seq: u64,
    pub pid: u32,
    pub source: String,
    pub active: bool,
    pub agent_id: String,
    pub agent_name: String,
    pub phase: String,
    pub target_app: String,
    pub target_window: String,
    pub target_window_bounds: Option<[f64; 4]>,
    pub action_kind: String,
    pub action_title: String,
    pub action_detail: String,
    pub cursor_point: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_from_point: Option<[f64; 2]>,
    #[serde(default)]
    pub cursor_mode: String,
    #[serde(default)]
    pub cursor_waypoints: Vec<CuaCursorWaypoint>,
    pub target_bounds: Option<[f64; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_focus: Option<ActiveFocusRing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_trap: Option<FocusTrapState>,
    #[serde(default)]
    pub session_context_badge: String,
    pub step_index: u64,
    pub started_at_ms: u64,
    pub updated_at_ms: u64,
    pub last_synthetic_action_ms: u64,
    pub recent_steps: Vec<CuaPresenceStep>,
}

/// Ergonomic update struct emitted by CUA / Browser bridges before and after actions.
#[derive(Debug, Clone, Default)]
pub struct CuaPresenceUpdate {
    pub phase: String,
    pub target_app: String,
    pub target_window: String,
    pub target_window_bounds: Option<[f64; 4]>,
    pub action_kind: String,
    pub action_title: String,
    pub action_detail: String,
    pub cursor_point: Option<[f64; 2]>,
    pub cursor_from_point: Option<[f64; 2]>,
    pub cursor_mode: Option<SimulatedCursorMode>,
    pub target_bounds: Option<[f64; 4]>,
    pub active_focus: Option<ActiveFocusRing>,
    pub focus_trap: Option<FocusTrapState>,
    pub session_context_badge: Option<String>,
    pub is_synthetic_input: bool,
    pub record_step: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExternalHumanOverrideFile {
    active: bool,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    updated_at_ms: u64,
    #[serde(default)]
    overlay_pid: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExternalOverlayBoundsFile {
    bounds: Option<[f64; 4]>,
    #[serde(default)]
    updated_at_ms: u64,
    #[serde(default)]
    overlay_pid: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExternalMissingFieldActivityFile {
    request_id: String,
    #[serde(default)]
    user_typing: bool,
    #[serde(default)]
    extend_ms: u64,
    #[serde(default)]
    updated_at_ms: u64,
}

#[derive(Default)]
struct LivePresenceState {
    seq: u64,
    step_index: u64,
    started_at_ms: u64,
    last_synthetic_action_ms: u64,
    agent_id: String,
    agent_name: String,
    source: String,
    last_window_bounds: Option<[f64; 4]>,
    last_target_app: String,
    last_target_window: String,
    last_cursor: Option<[f64; 2]>,
    last_active_focus: Option<ActiveFocusRing>,
    last_focus_trap: Option<FocusTrapState>,
    last_context_badge: String,
    cursor_waypoints: VecDeque<CuaCursorWaypoint>,
    recent_steps: VecDeque<CuaPresenceStep>,
}

fn state_lock() -> &'static Mutex<LivePresenceState> {
    static STATE: OnceLock<Mutex<LivePresenceState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(LivePresenceState::default()))
}

/// Resolves the private external live-presence directory (`<state_root>/live_presence`).
pub fn live_presence_dir() -> PathBuf {
    #[cfg(test)]
    let allow_env_override = !is_blocked_by_presence_test_owner();
    #[cfg(not(test))]
    let allow_env_override = true;
    if allow_env_override {
        if let Ok(explicit) = std::env::var("HEAV3NS_LIVE_PRESENCE_DIR") {
            let trimmed = explicit.trim();
            if !trimmed.is_empty() && PathBuf::from(trimmed).is_absolute() {
                return PathBuf::from(trimmed);
            }
        }
    }
    let ns = external_state_namespace_root();
    ns.parent()
        .map(|p| p.join("live_presence"))
        .unwrap_or_else(|| ns.join("live_presence"))
}

fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return true;
    }
    #[cfg(unix)]
    {
        let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
        if rc == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

fn sanitize_text(raw: &str, max_chars: usize) -> String {
    let clean = DeterministicSecretRedactor::redact(raw.trim());
    clean.chars().take(max_chars).collect()
}

fn write_snapshot_sync(dir: &Path, mut snap: CuaLivePresenceSnapshot) {
    // Sanitize & serialize strictly inside the background I/O thread (or sync teardown/test)
    // so hot CUA actions pay 0ms regex & JSON serialization overhead!
    snap.target_app = sanitize_text(&snap.target_app, 64);
    snap.target_window = sanitize_text(&snap.target_window, 120);
    snap.action_title = sanitize_text(&snap.action_title, 110);
    snap.action_detail = sanitize_text(&snap.action_detail, 140);
    for st in &mut snap.recent_steps {
        st.title = sanitize_text(&st.title, 110);
        st.detail = sanitize_text(&st.detail, 140);
        st.target_app = sanitize_text(&st.target_app, 64);
    }
    if ensure_private_runtime_dir(dir).is_err() {
        return;
    }
    if let Ok(bytes) = serde_json::to_vec(&snap) {
        let _ = write_atomic_private(&dir.join("presence.json"), &bytes);
    }
}

/// Coalescing background presence writer — keeps `publish_cua_presence_event` <0.01ms on hot CUA paths
/// by offloading secret-redaction regexes, JSON encoding, and atomic `0o600` disk I/O off-thread.
fn enqueue_presence_write(snap: CuaLivePresenceSnapshot, flush_sync: bool) {
    let dir = live_presence_dir();
    if flush_sync || cfg!(test) {
        write_snapshot_sync(&dir, snap);
        return;
    }
    type PendingPresence = Option<(PathBuf, CuaLivePresenceSnapshot)>;
    static WRITER: OnceLock<std::sync::Arc<(Mutex<PendingPresence>, Condvar)>> = OnceLock::new();
    let slot = WRITER.get_or_init(|| {
        let pair = std::sync::Arc::new((Mutex::new(None::<(PathBuf, CuaLivePresenceSnapshot)>), Condvar::new()));
        let bg = std::sync::Arc::clone(&pair);
        let _ = std::thread::Builder::new().name("cua-presence-io".into()).spawn(move || loop {
            let next = {
                let mut g = lock_unpoison(&bg.0);
                while g.is_none() {
                    g = bg.1.wait_timeout(g, std::time::Duration::from_secs(5)).unwrap_or_else(|e| e.into_inner()).0;
                }
                g.take()
            };
            if let Some((d, s)) = next {
                write_snapshot_sync(&d, s);
            }
        });
        pair
    });
    *lock_unpoison(&slot.0) = Some((dir, snap));
    slot.1.notify_one();
}

fn write_snapshot(snap: CuaLivePresenceSnapshot) {
    let flush_sync = !snap.active;
    enqueue_presence_write(snap, flush_sync);
}

/// Marks the start or completion of a governed GUI bot session (e.g. `desktop-automator` via MCP).
pub fn publish_cua_session_state(active: bool, agent_id: &str, agent_name: &str, title: &str) {
    #[cfg(test)]
    if is_blocked_by_presence_test_owner() { return; }
    let now = now_ms();
    let mut g = lock_unpoison(state_lock());
    g.seq = g.seq.saturating_add(1);
    if active {
        g.started_at_ms = now;
        g.step_index = 0;
        g.recent_steps.clear();
        g.cursor_waypoints.clear();
        g.last_focus_trap = None;
        g.last_active_focus = None;
        g.agent_id = if agent_id.trim().is_empty() { "desktop-automator".to_string() } else { agent_id.trim().to_string() };
        g.agent_name = if agent_name.trim().is_empty() { "Desktop Automator".to_string() } else { agent_name.trim().to_string() };
        g.source = "mcp".to_string();
    } else if g.agent_id.is_empty() {
        g.agent_id = agent_id.to_string();
        g.agent_name = agent_name.to_string();
    }
    let clean_title = sanitize_text(title, 120);
    let snap = CuaLivePresenceSnapshot {
        version: 2,
        seq: g.seq,
        pid: std::process::id(),
        source: if g.source.is_empty() { "mcp".to_string() } else { g.source.clone() },
        active,
        agent_id: if g.agent_id.is_empty() { "desktop-automator".to_string() } else { g.agent_id.clone() },
        agent_name: if g.agent_name.is_empty() { "Desktop Automator".to_string() } else { g.agent_name.clone() },
        phase: if active { "starting".to_string() } else { "completed".to_string() },
        target_app: g.last_target_app.clone(),
        target_window: g.last_target_window.clone(),
        target_window_bounds: g.last_window_bounds,
        action_kind: if active { "session_start".to_string() } else { "session_end".to_string() },
        action_title: if active {
            if clean_title.is_empty() { "Taking control of task".to_string() } else { clean_title.clone() }
        } else {
            "Finished · You have control".to_string()
        },
        action_detail: if active { "Starting autonomous GUI session".to_string() } else { clean_title },
        cursor_point: g.last_cursor,
        cursor_from_point: None,
        cursor_mode: if active { SimulatedCursorMode::Flying.as_str().to_string() } else { SimulatedCursorMode::Idle.as_str().to_string() },
        cursor_waypoints: g.cursor_waypoints.iter().cloned().collect(),
        target_bounds: None,
        active_focus: if active { g.last_active_focus.clone() } else { None },
        focus_trap: if active { g.last_focus_trap.clone() } else { None },
        session_context_badge: g.last_context_badge.clone(),
        step_index: g.step_index,
        started_at_ms: if g.started_at_ms == 0 { now } else { g.started_at_ms },
        updated_at_ms: now,
        last_synthetic_action_ms: g.last_synthetic_action_ms,
        recent_steps: g.recent_steps.iter().cloned().collect(),
    };
    drop(g);
    let session_ended = !snap.active;
    if !session_ended {
        crate::infrastructure::chrome_outcome_verifier::reset_cua_efficiency_ledger();
    }
    write_snapshot(snap);
    if session_ended {
        #[cfg(all(target_os = "macos", feature = "desktop-cua"))]
        crate::infrastructure::macos_ax_native::release_native_ax_caches();
        crate::infrastructure::cua_media_sweeper::schedule_background_cua_media_sweep(None);
    }
}

/// Publishes a live action milestone (cursor move, click, fill, scroll, upload, navigate, observe)
/// so the macOS Overlay HUD and Focus Screen mirror every step in real time.
pub fn publish_cua_presence_event(ev: CuaPresenceUpdate) {
    #[cfg(test)]
    if is_blocked_by_presence_test_owner() { return; }
    let now = now_ms();
    let mut g = lock_unpoison(state_lock());
    g.seq = g.seq.saturating_add(1);
    if g.started_at_ms == 0 {
        g.started_at_ms = now;
    }
    if g.agent_id.is_empty() {
        g.agent_id = "desktop-automator".to_string();
        g.agent_name = "Desktop Automator".to_string();
        g.source = "mcp".to_string();
    }
    if !ev.target_app.trim().is_empty() {
        g.last_target_app = ev.target_app.trim().chars().take(64).collect();
    }
    if !ev.target_window.trim().is_empty() {
        g.last_target_window = ev.target_window.trim().chars().take(120).collect();
    }
    if let Some(wb) = ev.target_window_bounds {
        if wb[2] >= 32.0 && wb[3] >= 32.0 {
            g.last_window_bounds = Some(wb);
        }
    }
    let prev_cursor = g.last_cursor;
    let clean_title: String = ev.action_title.trim().chars().take(110).collect();
    let clean_detail: String = ev.action_detail.trim().chars().take(140).collect();
    if let Some(pt) = ev.cursor_point {
        let moved = prev_cursor.is_none_or(|p| (p[0] - pt[0]).hypot(p[1] - pt[1]) >= 4.0);
        g.last_cursor = Some(pt);
        if moved || ev.record_step {
            let wp_seq = g.seq;
            g.cursor_waypoints.push_back(CuaCursorWaypoint {
                seq: wp_seq,
                point: pt,
                kind: ev.action_kind.clone(),
                label: clean_title.chars().take(42).collect(),
                at_ms: now,
            });
            while g.cursor_waypoints.len() > MAX_CURSOR_WAYPOINTS {
                g.cursor_waypoints.pop_front();
            }
        }
    }
    if ev.active_focus.is_some() {
        g.last_active_focus = ev.active_focus.clone();
    }
    if let Some(ref trap) = ev.focus_trap {
        g.last_focus_trap = if trap.active { Some(trap.clone()) } else { None };
    } else if ev.action_kind == "snapshot" || ev.action_kind == "observe" {
        g.last_focus_trap = None;
    }
    if let Some(ref badge) = ev.session_context_badge {
        if !badge.trim().is_empty() {
            g.last_context_badge = badge.trim().chars().take(120).collect();
        }
    }
    if ev.is_synthetic_input {
        g.last_synthetic_action_ms = now;
    }
    if ev.record_step && !clean_title.is_empty() {
        g.step_index = g.step_index.saturating_add(1);
        let step_seq = g.seq;
        let step_app = g.last_target_app.clone();
        g.recent_steps.push_back(CuaPresenceStep {
            seq: step_seq,
            kind: ev.action_kind.clone(),
            title: clean_title.clone(),
            detail: clean_detail.clone(),
            target_app: step_app,
            at_ms: now,
        });
        while g.recent_steps.len() > MAX_RECENT_STEPS {
            g.recent_steps.pop_front();
        }
    }
    let resolved_phase = if ev.phase.is_empty() { "acting".to_string() } else { ev.phase };
    let resolved_mode = ev
        .cursor_mode
        .unwrap_or_else(|| SimulatedCursorMode::from_action_kind(&ev.action_kind, &resolved_phase));
    let snap = CuaLivePresenceSnapshot {
        version: 2,
        seq: g.seq,
        pid: std::process::id(),
        source: g.source.clone(),
        active: true,
        agent_id: g.agent_id.clone(),
        agent_name: g.agent_name.clone(),
        phase: resolved_phase,
        target_app: g.last_target_app.clone(),
        target_window: g.last_target_window.clone(),
        target_window_bounds: g.last_window_bounds,
        action_kind: ev.action_kind,
        action_title: clean_title,
        action_detail: clean_detail,
        cursor_point: ev.cursor_point.or(g.last_cursor),
        cursor_from_point: ev.cursor_from_point.or(prev_cursor),
        cursor_mode: resolved_mode.as_str().to_string(),
        cursor_waypoints: g.cursor_waypoints.iter().cloned().collect(),
        target_bounds: ev.target_bounds,
        active_focus: g.last_active_focus.clone(),
        focus_trap: g.last_focus_trap.clone(),
        session_context_badge: g.last_context_badge.clone(),
        step_index: g.step_index,
        started_at_ms: g.started_at_ms,
        updated_at_ms: now,
        last_synthetic_action_ms: g.last_synthetic_action_ms,
        recent_steps: g.recent_steps.iter().cloned().collect(),
    };
    drop(g);
    write_snapshot(snap);
}

/// Checks if the user engaged Human Override via the native `MEOWACC` Overlay (`human_override.json`).
/// Uses `stat()` mtime caching (~0.01ms syscall) so hot CUA loops avoid redundant JSON reads while
/// reacting instantaneously the millisecond `human_override.json` changes.
pub fn is_external_human_override_active() -> Option<String> {
    let path = live_presence_dir().join("human_override.json");
    let mtime = fs::metadata(&path).ok()?.modified().ok()?;
    static CACHE: OnceLock<Mutex<Option<(PathBuf, SystemTime, ExternalHumanOverrideFile)>>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new(None));
    let parsed = {
        let g = lock_unpoison(lock);
        if let Some((ref cp, cm, ref doc)) = *g {
            if *cp == path && cm == mtime {
                Some(doc.clone())
            } else {
                None
            }
        } else {
            None
        }
    };
    let parsed = match parsed {
        Some(doc) => doc,
        None => {
            let raw = fs::read_to_string(&path).ok()?;
            let doc: ExternalHumanOverrideFile = serde_json::from_str(&raw).ok()?;
            *lock_unpoison(lock) = Some((path, mtime, doc.clone()));
            doc
        }
    };
    if !parsed.active {
        return None;
    }
    let now = now_ms();
    if parsed.updated_at_ms > 0 && now.saturating_sub(parsed.updated_at_ms) > OVERRIDE_MAX_AGE_MS {
        return None;
    }
    if parsed.overlay_pid > 0 && !is_pid_alive(parsed.overlay_pid) {
        return None;
    }
    let reason = if parsed.reason.trim().is_empty() {
        "overlay_human_override".to_string()
    } else {
        parsed.reason
    };
    Some(reason)
}

/// Writes or clears `human_override.json` (used by tests and CLI override helpers).
pub fn set_external_human_override(active: bool, reason: Option<&str>) {
    let dir = live_presence_dir();
    if ensure_private_runtime_dir(&dir).is_err() {
        return;
    }
    let doc = ExternalHumanOverrideFile {
        active,
        reason: reason.unwrap_or("").to_string(),
        updated_at_ms: now_ms(),
        overlay_pid: std::process::id(),
    };
    if let Ok(bytes) = serde_json::to_vec(&doc) {
        let _ = write_atomic_private(&dir.join("human_override.json"), &bytes);
    }
}

fn read_live_overlay_bounds_doc() -> Option<ExternalOverlayBoundsFile> {
    let path = live_presence_dir().join("overlay_bounds.json");
    let mtime = fs::metadata(&path).ok()?.modified().ok()?;
    static CACHE: OnceLock<Mutex<Option<(PathBuf, SystemTime, ExternalOverlayBoundsFile)>>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new(None));
    let parsed = {
        let g = lock_unpoison(lock);
        if let Some((ref cp, cm, ref doc)) = *g {
            if *cp == path && cm == mtime { Some(doc.clone()) } else { None }
        } else {
            None
        }
    };
    let parsed = match parsed {
        Some(doc) => doc,
        None => {
            let raw = fs::read_to_string(&path).ok()?;
            let doc: ExternalOverlayBoundsFile = serde_json::from_str(&raw).ok()?;
            *lock_unpoison(lock) = Some((path, mtime, doc.clone()));
            doc
        }
    };
    if parsed.overlay_pid > 0 && !is_pid_alive(parsed.overlay_pid) {
        return None;
    }
    let max_age = if parsed.overlay_pid > 0 { OVERLAY_ALIVE_PID_MAX_AGE_MS } else { OVERLAY_BOUNDS_MAX_AGE_MS };
    let now = now_ms();
    if parsed.updated_at_ms > 0 && now.saturating_sub(parsed.updated_at_ms) > max_age {
        return None;
    }
    Some(parsed)
}

/// Returns the live CG screen bounds `[x, y, w, h]` of the floating MEOWACC Overlay pill if fresh
/// and owned by a live process (`stat()` mtime-cached ~0.01ms syscall), enabling cross-process `HS-27`.
pub fn read_live_overlay_bounds() -> Option<[f64; 4]> {
    let parsed = read_live_overlay_bounds_doc()?;
    let bounds = parsed.bounds?;
    if bounds[2] < 16.0 || bounds[3] < 16.0 {
        return None;
    }
    Some(bounds)
}

/// Returns true iff `(x, y)` lies within the floating Overlay HUD pill (`HS-27` self-click guard).
pub fn point_hits_live_overlay(x: f64, y: f64) -> Option<[f64; 4]> {
    let b = read_live_overlay_bounds()?;
    if x >= b[0] - 4.0 && x <= b[0] + b[2] + 4.0 && y >= b[1] - 4.0 && y <= b[1] + b[3] + 4.0 {
        return Some(b);
    }
    None
}

/// Publishes a live missing-form-field prompt to `~/.heav3ns/live_presence/field_prompt.json`
/// so the native macOS Overlay Pill immediately surfaces an inline input prompt for the user.
pub fn publish_missing_field_prompt(prompt: &MissingFieldPromptRequest) -> Result<(), String> {
    let dir = live_presence_dir();
    ensure_private_runtime_dir(&dir)?;
    let is_same_request = read_active_missing_field_prompt()
        .is_some_and(|existing| existing.request_id == prompt.request_id);
    if !is_same_request {
        let _ = fs::remove_file(dir.join("field_reply.json"));
        let _ = fs::remove_file(dir.join("field_activity.json"));
    }
    let bytes = serde_json::to_vec(prompt).map_err(|e| format!("field_prompt encode error: {e}"))?;
    write_atomic_private(&dir.join("field_prompt.json"), &bytes)
}

/// Polls user typing or explicit `+2m` deadline-extension signals written by the native Overlay Pill.
/// Consumes `extend_ms` once so a single button press never re-applies on subsequent poll ticks.
pub fn poll_missing_field_activity(request_id: &str) -> Option<(bool, u64)> {
    let dir = live_presence_dir();
    let path = dir.join("field_activity.json");
    let raw = fs::read_to_string(&path).ok()?;
    let mut doc: ExternalMissingFieldActivityFile = serde_json::from_str(&raw).ok()?;
    if doc.request_id != request_id {
        return None;
    }
    let age_ms = now_ms().saturating_sub(doc.updated_at_ms);
    let active_typing = doc.user_typing && age_ms <= FIELD_ACTIVITY_FRESH_MS;
    let extend_ms = doc.extend_ms.min(300_000);
    if extend_ms > 0 {
        doc.extend_ms = 0;
        if let Ok(bytes) = serde_json::to_vec(&doc) {
            let _ = write_atomic_private(&path, &bytes);
        }
    }
    if !active_typing && extend_ms == 0 {
        return None;
    }
    Some((active_typing, extend_ms))
}

/// Emits a fresh `awaiting_user_input` presence heartbeat while paused for human form context so
/// `ExternalCuaPresenceMonitor` keeps the Focus Screen & Pill visibly anchored instead of expiring.
pub fn publish_awaiting_user_input_heartbeat(target_app: &str, label: &str, remaining_secs: u64) {
    let mins = remaining_secs / 60;
    let secs = remaining_secs % 60;
    let clean_label: String = label.trim().chars().take(48).collect();
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: "awaiting_user_input".to_string(),
        target_app: target_app.to_string(),
        action_kind: "request_field".to_string(),
        action_title: format!("Paused for your answer: {clean_label}"),
        action_detail: format!("Waiting in banner ({mins}:{secs:02} left · typing extends timer)"),
        record_step: false,
        ..Default::default()
    });
}

/// Writes an atomic `0o600` reply to a pending missing-field prompt (used by MCP/CLI/tests).
pub fn write_missing_field_reply(reply: &MissingFieldPromptReply) -> Result<(), String> {
    let dir = live_presence_dir();
    ensure_private_runtime_dir(&dir)?;
    let bytes = serde_json::to_vec(reply).map_err(|e| format!("field_reply encode error: {e}"))?;
    write_atomic_private(&dir.join("field_reply.json"), &bytes)
}

/// Polls for a matching reply in `~/.heav3ns/live_presence/field_reply.json`, immediately
/// overwriting with zeros and unlinking the reply file so secrets never linger on disk.
pub fn poll_missing_field_reply(request_id: &str) -> Option<MissingFieldPromptReply> {
    let dir = live_presence_dir();
    let reply_path = dir.join("field_reply.json");
    let raw = fs::read_to_string(&reply_path).ok()?;
    let parsed: MissingFieldPromptReply = serde_json::from_str(&raw).ok()?;
    if parsed.request_id != request_id {
        return None;
    }
    if let Ok(meta) = fs::metadata(&reply_path) {
        if let Ok(mut f) = fs::OpenOptions::new().write(true).open(&reply_path) {
            const ZERO_PAGE: [u8; 4096] = [0u8; 4096];
            let mut rem = (meta.len() as usize).min(65_536);
            while rem > 0 { let n = rem.min(4096); if std::io::Write::write_all(&mut f, &ZERO_PAGE[..n]).is_err() { break; } rem -= n; }
        }
    }
    let _ = fs::remove_file(&reply_path);
    let _ = fs::remove_file(dir.join("field_prompt.json"));
    Some(parsed)
}

/// Reads the currently active missing-field prompt if one is displayed by the Overlay Pill.
pub fn read_active_missing_field_prompt() -> Option<MissingFieldPromptRequest> {
    let raw = fs::read_to_string(live_presence_dir().join("field_prompt.json")).ok()?;
    serde_json::from_str::<MissingFieldPromptRequest>(&raw).ok()
}

/// Clears any pending missing-field prompt cleanly on timeout, cancel, or completion.
pub fn clear_missing_field_prompt() {
    let dir = live_presence_dir();
    let _ = fs::remove_file(dir.join("field_prompt.json"));
    let _ = fs::remove_file(dir.join("field_activity.json"));
}

/// Returns true if a live `MEOWACC` Overlay process is running (even when its pill is collapsed/hidden,
/// because `MEOWACC` auto-surfaces the prompt pill as soon as `field_prompt.json` arrives).
pub fn is_live_overlay_present() -> bool {
    if let Some(doc) = read_live_overlay_bounds_doc() {
        return doc.overlay_pid > 0 || doc.bounds.is_some();
    }
    false
}

#[cfg(test)]
static PRESENCE_TEST_OWNER: OnceLock<Mutex<Option<std::thread::ThreadId>>> = OnceLock::new();
#[cfg(test)]
fn is_blocked_by_presence_test_owner() -> bool {
    let cur = std::thread::current().id();
    matches!(*lock_unpoison(PRESENCE_TEST_OWNER.get_or_init(|| Mutex::new(None))), Some(owner) if owner != cur)
}
#[cfg(test)]
pub(crate) struct PresenceTestGuard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
#[cfg(test)]
impl Drop for PresenceTestGuard {
    fn drop(&mut self) {
        *lock_unpoison(PRESENCE_TEST_OWNER.get_or_init(|| Mutex::new(None))) = None;
    }
}
#[cfg(test)]
pub(crate) fn presence_test_guard() -> PresenceTestGuard {
    static TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let guard = lock_unpoison(TEST_LOCK.get_or_init(|| Mutex::new(())));
    *lock_unpoison(PRESENCE_TEST_OWNER.get_or_init(|| Mutex::new(None))) = Some(std::thread::current().id());
    PresenceTestGuard(guard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_presence_writes_atomically_outside_repo_and_honors_override_and_hs27_bounds() {
        let _guard = presence_test_guard();
        let tmp = std::env::temp_dir().join(format!("heav3ns_presence_test_{}", now_ms()));
        let _ = fs::remove_dir_all(&tmp);
        std::env::set_var("HEAV3NS_LIVE_PRESENCE_DIR", &tmp);

        publish_cua_session_state(true, "desktop-automator", "Desktop Automator", "Play Console Store Settings");
        publish_cua_presence_event(CuaPresenceUpdate {
            phase: "acting".into(), target_app: "Google Chrome".into(),
            target_window: "Store settings - Google Play Console".into(),
            target_window_bounds: Some([40.0, 60.0, 1360.0, 820.0]),
            action_kind: "click".into(), action_title: "Clicking 'Edit'".into(),
            action_detail: "App category".into(), cursor_point: Some([512.0, 340.0]),
            target_bounds: Some([480.0, 322.0, 64.0, 36.0]),
            is_synthetic_input: true, record_step: true, ..Default::default()
        });

        let raw = fs::read_to_string(tmp.join("presence.json")).expect("presence.json written");
        let snap: CuaLivePresenceSnapshot = serde_json::from_str(&raw).expect("valid JSON");
        assert!(snap.active && snap.target_app == "Google Chrome" && snap.action_title == "Clicking 'Edit'");
        assert_eq!(snap.cursor_point, Some([512.0, 340.0]));
        assert_eq!(snap.recent_steps.len(), 1);
        // Bidirectional human override
        assert!(is_external_human_override_active().is_none());
        set_external_human_override(true, Some("pill_take_over"));
        assert_eq!(is_external_human_override_active().as_deref(), Some("pill_take_over"));
        set_external_human_override(false, None);
        assert!(is_external_human_override_active().is_none());
        // Cross-process HS-27 overlay bounds check
        let bounds_doc = ExternalOverlayBoundsFile { bounds: Some([500.0, 14.0, 448.0, 70.0]), updated_at_ms: now_ms(), overlay_pid: std::process::id() };
        write_atomic_private(&tmp.join("overlay_bounds.json"), &serde_json::to_vec(&bounds_doc).unwrap()).unwrap();
        assert!(point_hits_live_overlay(620.0, 42.0).is_some(), "click inside overlay pill must be caught");
        assert!(point_hits_live_overlay(620.0, 340.0).is_none(), "click outside overlay pill must pass");

        publish_cua_session_state(false, "desktop-automator", "Desktop Automator", "Done");
        let ended: CuaLivePresenceSnapshot = serde_json::from_str(&fs::read_to_string(tmp.join("presence.json")).unwrap()).unwrap();
        assert!(!ended.active);
        assert_eq!(ended.phase, "completed");

        // Live PID with hidden pill (`bounds: None`) and 10-min-old timestamp MUST still report overlay present
        let hidden_overlay_doc = ExternalOverlayBoundsFile { bounds: None, updated_at_ms: now_ms().saturating_sub(600_000), overlay_pid: std::process::id() };
        write_atomic_private(&tmp.join("overlay_bounds.json"), &serde_json::to_vec(&hidden_overlay_doc).unwrap()).unwrap();
        assert!(is_live_overlay_present(), "live overlay PID must remain detected even when pill is hidden/idle");

        // Field activity typing + one-shot +2m extend signal + non-clobbering deadline republish
        let req = MissingFieldPromptRequest {
            version: 1, request_id: "fld-hb-1".into(), pid: std::process::id(),
            domain: "play.google.com".into(), target_app: "Google Chrome".into(),
            canonical_key: "iarc_details".into(), label: "IARC Questionnaire".into(),
            sensitivity: crate::plumbing::form_field_classifier::FieldSensitivity::KnowledgePool,
            storage_note: "Saved in Workspace Knowledge Pool".into(), question: "Are playable characters anime humanoids?".into(),
            required: true, scope: "workspace".into(), created_at_ms: now_ms(), expires_at_ms: now_ms() + 180_000,
        };
        publish_missing_field_prompt(&req).unwrap();
        let act = ExternalMissingFieldActivityFile { request_id: "fld-hb-1".into(), user_typing: true, extend_ms: 120_000, updated_at_ms: now_ms() };
        write_atomic_private(&tmp.join("field_activity.json"), &serde_json::to_vec(&act).unwrap()).unwrap();
        assert_eq!(poll_missing_field_activity("fld-hb-1"), Some((true, 120_000)));
        assert_eq!(poll_missing_field_activity("fld-hb-1"), Some((true, 0)));

        // Re-publishing same request_id to extend deadline must NOT erase an arriving reply
        let rep = MissingFieldPromptReply { request_id: "fld-hb-1".into(), provided: true, skipped: false, value: "Yes, anime stylized".into(), scope: "workspace".into(), replied_at_ms: now_ms() };
        write_missing_field_reply(&rep).unwrap();
        publish_missing_field_prompt(&req).unwrap();
        assert_eq!(poll_missing_field_reply("fld-hb-1").map(|r| r.value), Some("Yes, anime stylized".into()));

        publish_awaiting_user_input_heartbeat("Google Chrome", "IARC Questionnaire", 175);
        let hb: CuaLivePresenceSnapshot = serde_json::from_str(&fs::read_to_string(tmp.join("presence.json")).unwrap()).unwrap();
        assert!(hb.phase == "awaiting_user_input" && hb.action_detail.contains("2:55"));
        std::env::remove_var("HEAV3NS_LIVE_PRESENCE_DIR");
        let _ = fs::remove_dir_all(&tmp);
    }
}
