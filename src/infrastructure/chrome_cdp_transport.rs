// [LAYER: INFRASTRUCTURE]
//! Pure-Rust loopback RFC 6455 WebSocket transport & Chrome `DevToolsActivePort` / HTTP discovery
//! for [`ChromeCdpBrowserBridge`](crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge).
//!
//! Anti-loop hardening for Chrome M136–M159 (`chrome://inspect/#remote-debugging`):
//! - Distinguishes unattended `--remote-debugging-port` (`HTTP 200 /json/version`, zero popups)
//!   from Chrome's UI approval-gated mode (`HTTP 404 /json/version` + `DevToolsActivePort`).
//! - Caches the HTTP probe for 30s so `status`/`probe` never spam sockets.
//! - Enforces a process-wide single-flight handshake lock + cooldown circuit breaker so an
//!   infinite "Allow remote debugging?" dialog loop is impossible.

use crate::infrastructure::cua_live_presence::live_presence_dir;
use crate::infrastructure::workspace_state_dir::write_atomic_private;
use crate::plumbing::cdp_gate_policy::{classify_cdp_dial_error, CdpDialFailureKind, CdpDialRequest, CdpEndpointKind, CdpGateMachine, PersistedCdpGateState};
use crate::plumbing::cdp_protocol::{parse_devtools_active_port, parse_loopback_ws_url};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub(crate) use crate::infrastructure::chrome_cdp_ws::{CdpConnection, CDP_IO_TIMEOUT, CDP_KEEPALIVE_INTERVAL};
const DISCOVERY_CACHE_TTL_MS: u64 = 30_000;

/// Discovered Chrome CDP endpoint classification.
#[derive(Debug, Clone)]
pub struct CdpDiscoveryInfo {
    pub ws_url: String,
    pub source: &'static str,
    /// Protocol truth: `true` for `DevToolsActivePort` (`HTTP 404 /json/version`), `false` for
    /// `--remote-debugging-port` (`HTTP 200 /json/version`).
    pub requires_modal_approval: bool,
}

impl CdpDiscoveryInfo {
    pub fn endpoint_kind(&self) -> CdpEndpointKind {
        if self.requires_modal_approval {
            CdpEndpointKind::DevToolsActivePort
        } else {
            CdpEndpointKind::HeadlessHttp200
        }
    }
}

fn gate_persist_dir_override() -> &'static Mutex<Option<PathBuf>> {
    static DIR: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    DIR.get_or_init(|| Mutex::new(None))
}

fn active_gate_state_path() -> Option<PathBuf> {
    if let Some(dir) = lock_unpoison(gate_persist_dir_override()).clone() {
        return Some(dir.join("cdp_gate_state.json"));
    }
    if let Ok(env_dir) = std::env::var("HEAV3NS_CDP_BROKER_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("cdp_gate_state.json"));
        }
    }
    if cfg!(test) {
        return None;
    }
    Some(live_presence_dir().join("cdp_gate_state.json"))
}

fn persist_gate_machine_unlocked(g: &CdpGateMachine) {
    let Some(path) = active_gate_state_path() else { return; };
    if let Ok(bytes) = serde_json::to_vec(&g.export_persisted(now_ms())) {
        let _ = write_atomic_private(&path, &bytes);
    }
}

/// Hydrates durable cross-process CDP gate state (`ManualHardLock`, `ChromeDenied`, dual caps)
/// from `<dir>/cdp_gate_state.json` and pins persistence to `dir` (used by broker startup & tests).
pub(crate) fn hydrate_cdp_gate_from_dir(dir: &Path) {
    *lock_unpoison(gate_persist_dir_override()) = Some(dir.to_path_buf());
    let path = dir.join("cdp_gate_state.json");
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(persisted) = serde_json::from_str::<PersistedCdpGateState>(&raw) {
            let mut g = lock_unpoison(approval_gate());
            g.import_persisted(persisted, now_ms());
        }
    }
}

fn approval_gate() -> &'static Mutex<CdpGateMachine> {
    static GATE: OnceLock<Mutex<CdpGateMachine>> = OnceLock::new();
    GATE.get_or_init(|| {
        let mut m = CdpGateMachine::default();
        if let Some(path) = active_gate_state_path() {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(persisted) = serde_json::from_str::<PersistedCdpGateState>(&raw) {
                    m.import_persisted(persisted, now_ms());
                }
            }
        }
        Mutex::new(m)
    })
}

fn discovery_cache() -> &'static Mutex<(u64, Option<CdpDiscoveryInfo>)> {
    static CACHE: OnceLock<Mutex<(u64, Option<CdpDiscoveryInfo>)>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new((0, None)))
}

/// Immediately invalidates the 30s CDP discovery cache (called on socket EOF/failure so a
/// restarted Chrome process with a new `DevToolsActivePort` UUID is picked up immediately).
pub(crate) fn invalidate_chrome_cdp_discovery_cache() {
    let mut g = lock_unpoison(discovery_cache());
    *g = (0, None);
}

pub(crate) fn cdp_env_hard_locked() -> bool {
    std::env::var("HEAV3NS_CDP_HARD_LOCK")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
}

/// Resolves single-flight auto-attach policy for `DevToolsActivePort` endpoints.
/// Enabled by default (capped strictly at 1 auto attempt per endpoint via `CdpGateMachine`);
/// set `HEAV3NS_CDP_AUTO_PROMPT=0` to opt out, or `HEAV3NS_CDP_HARD_LOCK=1` to hardlock all dials.
pub(crate) fn cdp_auto_attach_policy() -> (bool, u64) {
    let opt_out = std::env::var("HEAV3NS_CDP_AUTO_PROMPT")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no"));
    let timeout_ms = std::env::var("HEAV3NS_CDP_AUTO_HANDSHAKE_TIMEOUT_MS")
        .or_else(|_| std::env::var("HEAV3NS_CDP_HANDSHAKE_TIMEOUT_MS"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(12_000)
        .clamp(1_500, 30_000);
    (!opt_out && !cdp_env_hard_locked(), timeout_ms)
}

/// Resolves Background Approval Keeper duration (`180s` default) and auto-caller grace wait (`4s` default).
pub(crate) fn cdp_approval_keeper_policy() -> (u64, u64) {
    let keeper_ms = std::env::var("HEAV3NS_CDP_APPROVAL_KEEPER_MS")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(180_000)
        .clamp(1_000, 300_000);
    let auto_wait_ms = std::env::var("HEAV3NS_CDP_AUTO_WAIT_MS")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(4_000)
        .clamp(150, 30_000);
    (keeper_ms, auto_wait_ms)
}

pub(crate) fn set_cdp_keeper_deadline(deadline_ms: u64) {
    lock_unpoison(approval_gate()).approval_keeper_deadline_ms = deadline_ms;
}

/// RAII guard guaranteeing `in_flight` and keeper deadline reset even on early return or panic.
pub(crate) struct CdpHandshakePermit;

impl Drop for CdpHandshakePermit {
    fn drop(&mut self) {
        let mut g = lock_unpoison(approval_gate());
        g.in_flight = false;
        g.approval_keeper_deadline_ms = 0;
    }
}

pub(crate) fn is_cdp_hard_locked() -> bool {
    let env_locked = cdp_env_hard_locked();
    lock_unpoison(approval_gate()).is_hard_locked(now_ms(), env_locked)
}

pub(crate) fn lock_cdp_manual(reason: Option<&str>) -> Value {
    let mut g = lock_unpoison(approval_gate());
    g.lock_manual(reason);
    persist_gate_machine_unlocked(&g);
    let (auto_attach, _) = cdp_auto_attach_policy();
    g.snapshot(now_ms(), auto_attach, cdp_env_hard_locked())
}

pub(crate) fn unlock_cdp_manual() -> Result<Value, String> {
    let env_locked = cdp_env_hard_locked();
    let mut g = lock_unpoison(approval_gate());
    g.unlock_manual(env_locked)?;
    persist_gate_machine_unlocked(&g);
    let (auto_attach, _) = cdp_auto_attach_policy();
    Ok(g.snapshot(now_ms(), auto_attach, env_locked))
}

#[cfg(test)]
pub(crate) fn try_acquire_cdp_handshake(force: bool) -> Result<CdpHandshakePermit, String> {
    try_acquire_cdp_handshake_governed(None, CdpEndpointKind::DevToolsActivePort, force, force, false)
}

/// Governed single-flight permit backed by pure `CdpGateMachine` (hardlock + dual caps).
pub(crate) fn try_acquire_cdp_handshake_governed(
    ws_url: Option<&str>,
    endpoint_kind: CdpEndpointKind,
    is_explicit_connect: bool,
    force: bool,
    unlock: bool,
) -> Result<CdpHandshakePermit, String> {
    let (auto_attach_enabled, _) = cdp_auto_attach_policy();
    let mut g = lock_unpoison(approval_gate());
    let prev_lock = g.hard_lock;
    let res = g.try_begin_dial(CdpDialRequest {
        ws_url, endpoint_kind, is_explicit_connect, force, unlock, auto_attach_enabled,
        env_hard_locked: cdp_env_hard_locked(), now_ms: now_ms(),
    });
    if g.hard_lock != prev_lock { persist_gate_machine_unlocked(&g); }
    res?;
    Ok(CdpHandshakePermit)
}

#[cfg(test)]
pub(crate) fn record_cdp_handshake_outcome(ok: bool, err_msg: Option<&str>) {
    record_cdp_handshake_outcome_governed(None, ok, err_msg);
}

pub(crate) fn record_cdp_handshake_outcome_governed(
    ws_url: Option<&str>,
    ok: bool,
    err_msg: Option<&str>,
) {
    let failure_kind: Option<CdpDialFailureKind> = if ok {
        None
    } else {
        Some(classify_cdp_dial_error(err_msg.unwrap_or("")))
    };
    let mut g = lock_unpoison(approval_gate());
    g.record_outcome(ws_url, ok, failure_kind, err_msg, now_ms());
    persist_gate_machine_unlocked(&g);
}

pub(crate) fn record_cdp_mid_session_drop(ws_url: Option<&str>, err_msg: &str) {
    let mut g = lock_unpoison(approval_gate());
    g.record_mid_session_drop(ws_url, err_msg, now_ms());
    persist_gate_machine_unlocked(&g);
}

pub(crate) fn cdp_gate_snapshot() -> Value {
    let (auto_attach, _) = cdp_auto_attach_policy();
    let g = lock_unpoison(approval_gate());
    g.snapshot(now_ms(), auto_attach, cdp_env_hard_locked())
}

/// Builds the lock-free diagnostic JSON for `ChromeCdpBrowserBridge::probe_status()`.
pub(crate) fn build_cdp_probe_status_json(
    already_connected: bool,
    tier2_ready: bool,
    fallback_backend: &str,
    session_health: Value,
) -> Value {
    let gate = cdp_gate_snapshot();
    let (auto_attach, _) = cdp_auto_attach_policy();
    let hard_locked = gate["hardLocked"].as_bool().unwrap_or(false);
    let keeper_active = gate["approvalKeeperActive"].as_bool().unwrap_or(false);
    let cooldown_active = gate["cooldownActive"].as_bool().unwrap_or(false);
    let half_open_ready = gate["halfOpenReady"].as_bool().unwrap_or(false);
    let endpoint_state = gate["endpointState"].as_str().unwrap_or("unprobed");
    let rem_auto = gate["remainingAutoAttempts"].as_u64().unwrap_or(0);
    match discover_chrome_cdp_info() {
        Some(info) => {
            let cdp_mode = if already_connected {
                "connected_persistent"
            } else if hard_locked {
                "manual_hard_locked"
            } else if keeper_active {
                "approval_keeper_active"
            } else if !info.requires_modal_approval {
                "headless_remote_debugging"
            } else if cooldown_active {
                "chrome_ui_approval_cooldown"
            } else if half_open_ready {
                endpoint_state
            } else if rem_auto == 0 {
                "auto_attach_capped"
            } else if auto_attach {
                "devtools_active_port_ready"
            } else {
                "chrome_ui_approval_gated"
            };
            let reconnect_available = !already_connected
                && !hard_locked
                && !keeper_active
                && info.requires_modal_approval
                && (cooldown_active || rem_auto == 0 || !auto_attach);
            let eff_mode = if already_connected {
                "chrome_cdp"
            } else if hard_locked {
                if tier2_ready { "macos_chrome_applescript+ax" } else { "hard_locked" }
            } else if keeper_active {
                if tier2_ready { "macos_chrome_applescript+ax" } else { "approval_keeper_waiting" }
            } else if !info.requires_modal_approval {
                "chrome_cdp_headless"
            } else if auto_attach && !cooldown_active && rem_auto > 0 {
                "chrome_cdp_auto_attach"
            } else if tier2_ready {
                "macos_chrome_applescript+ax"
            } else {
                "disconnected"
            };
            let recovery_hint = if already_connected {
                None
            } else if hard_locked {
                Some("Chrome CDP is hard-locked (NO dialog is open). Run `heav3ns-micro cdp-broker --connect` or browser_use(action='unlock_cdp') to authorize.")
            } else if keeper_active {
                Some("Chrome's 'Allow remote debugging?' prompt IS OPEN RIGHT NOW in the persistent broker keeper. Click Allow once in Chrome.")
            } else if reconnect_available {
                Some("NO Chrome dialog is open right now (CDP auto-attach is capped/idle). Continue non-upload work via Tier-2 macOS fallback, or call browser_use(action='connect_cdp', force=true, timeout_ms=45000) ONCE if live CDP is required.")
            } else {
                None
            };
            json!({
                "connected": already_connected || (!hard_locked && !info.requires_modal_approval) || tier2_ready,
                "cdpWebSocketOpen": already_connected,
                "tier2FallbackReady": tier2_ready,
                "backend": if already_connected || (!hard_locked && !info.requires_modal_approval) { "chrome_cdp" } else { fallback_backend },
                "effectiveMode": eff_mode,
                "cdpMode": cdp_mode,
                "approvalKeeperActive": keeper_active,
                "cdpModalOpenNow": keeper_active,
                "cdpReconnectAvailable": reconnect_available,
                "cdpRecoveryHint": recovery_hint,
                "approvalKeeperRemainingMs": gate["approvalKeeperRemainingMs"],
                "hardLocked": hard_locked,
                "hardLockReason": gate["hardLockReason"],
                "requiresModalApproval": info.requires_modal_approval,
                "discoverySource": info.source,
                "wsEndpoint": crate::plumbing::vision_and_dom::redact_cdp_url(&info.ws_url),
                "approvalGate": gate,
                "sessionHealth": session_health
            })
        }
        None => json!({
            "connected": tier2_ready, "cdpWebSocketOpen": false, "tier2FallbackReady": tier2_ready,
            "backend": fallback_backend,
            "effectiveMode": if tier2_ready { "macos_chrome_applescript+ax" } else { "disconnected" },
            "cdpMode": if hard_locked { "manual_hard_locked" } else { "unavailable" },
            "cdpModalOpenNow": false, "cdpReconnectAvailable": false,
            "hardLocked": hard_locked, "hardLockReason": gate["hardLockReason"],
            "discoverySource": "none", "approvalGate": gate, "sessionHealth": session_health,
            "hint": "Launch Chrome with --remote-debugging-port=9222 for zero-prompt CDP, or use Tier-2 macOS Chrome bridge"
        }),
    }
}

#[cfg(test)]
pub(crate) fn reset_cdp_gate_for_tests() {
    *lock_unpoison(gate_persist_dir_override()) = None;
    let mut g = lock_unpoison(approval_gate());
    *g = CdpGateMachine::default();
    invalidate_chrome_cdp_discovery_cache();
}

/// Discovers Chrome CDP endpoint with 30s caching and zero WebSocket dials.
/// Distinguishes unattended `--remote-debugging-port` (`HTTP 200 /json/version`, zero popups)
/// from Chrome M136+ UI approval-gated `DevToolsActivePort` (`HTTP 404 /json/version`).
pub fn discover_chrome_cdp_info() -> Option<CdpDiscoveryInfo> {
    if let Ok(env_url) = std::env::var("HEAV3NS_CHROME_CDP_URL") {
        let trimmed = env_url.trim();
        if !trimmed.is_empty() && parse_loopback_ws_url(trimmed).is_ok() {
            return Some(CdpDiscoveryInfo {
                ws_url: trimmed.to_string(),
                source: "env:HEAV3NS_CHROME_CDP_URL",
                requires_modal_approval: false,
            });
        }
    }
    let cache = discovery_cache();
    let now = now_ms();
    {
        let g = lock_unpoison(cache);
        if g.0 > now {
            return g.1.clone();
        }
    }
    let fresh = discover_chrome_cdp_info_uncached();
    let mut g = lock_unpoison(cache);
    *g = (now.saturating_add(DISCOVERY_CACHE_TTL_MS), fresh.clone());
    fresh
}

pub fn discover_chrome_cdp_ws_url() -> Option<(String, &'static str)> {
    discover_chrome_cdp_info().map(|i| (i.ws_url, i.source))
}

enum JsonVersionProbe {
    Unreachable,
    OkWithWs(String),
    ListeningNoJsonVersion,
}

fn discover_chrome_cdp_info_uncached() -> Option<CdpDiscoveryInfo> {
    // 1. Check standard `--remote-debugging-port=9222` HTTP endpoint first (never triggers Chrome modal).
    let probe_9222 = probe_http_json_version(9222);
    if let JsonVersionProbe::OkWithWs(ws) = probe_9222 {
        return Some(CdpDiscoveryInfo {
            ws_url: ws,
            source: "http:127.0.0.1:9222/json/version",
            requires_modal_approval: false,
        });
    }
    // 2. Check Chrome `DevToolsActivePort` files. If `/json/version` on that port returned 200,
    //    it's zero-prompt; if it returned 404, Chrome is in UI approval-gated mode!
    for (path, label) in candidate_devtools_active_port_paths() {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Some((port, ws_path)) = parse_devtools_active_port(&raw) {
                let status = if port == 9222 {
                    match probe_9222 {
                        JsonVersionProbe::ListeningNoJsonVersion => JsonVersionProbe::ListeningNoJsonVersion,
                        JsonVersionProbe::Unreachable => JsonVersionProbe::Unreachable,
                        JsonVersionProbe::OkWithWs(ref w) => JsonVersionProbe::OkWithWs(w.clone()),
                    }
                } else {
                    probe_http_json_version(port)
                };
                match status {
                    JsonVersionProbe::OkWithWs(ws) => {
                        return Some(CdpDiscoveryInfo { ws_url: ws, source: label, requires_modal_approval: false });
                    }
                    JsonVersionProbe::ListeningNoJsonVersion => {
                        return Some(CdpDiscoveryInfo {
                            ws_url: format!("ws://127.0.0.1:{port}{ws_path}"),
                            source: label,
                            requires_modal_approval: true,
                        });
                    }
                    JsonVersionProbe::Unreachable => continue,
                }
            }
        }
    }
    None
}

fn probe_http_json_version(port: u16) -> JsonVersionProbe {
    let Ok(addr) = format!("127.0.0.1:{port}").parse::<SocketAddr>() else {
        return JsonVersionProbe::Unreachable;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(120)) else {
        return JsonVersionProbe::Unreachable;
    };
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(150)));
    let req = format!("GET /json/version HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return JsonVersionProbe::Unreachable;
    }
    let mut raw = Vec::with_capacity(2048);
    let mut buf = [0u8; 2048];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw);
                // Chrome M136–M159 approval-gated mode sends `HTTP/1.1 404` and holds the socket open;
                // return immediately on non-200 headers instead of stalling until read timeout (~0.4ms vs 400ms)!
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
                        break;
                    }
                    if serde_json::from_str::<Value>(body.trim()).is_ok() {
                        break;
                    }
                }
                if raw.len() >= 16_384 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&raw);
    if !text.starts_with("HTTP/") {
        return JsonVersionProbe::Unreachable;
    }
    if let Some((_, body)) = text.split_once("\r\n\r\n") {
        if let Ok(val) = serde_json::from_str::<Value>(body.trim()) {
            if let Some(ws) = val.get("webSocketDebuggerUrl").and_then(Value::as_str) {
                if parse_loopback_ws_url(ws).is_ok() {
                    return JsonVersionProbe::OkWithWs(ws.to_string());
                }
            }
        }
    }
    JsonVersionProbe::ListeningNoJsonVersion
}

/// Checks whether a specific `DevToolsActivePort` file now holds a different live WebSocket URL
/// than `dialed_ws_url` (indicating Chrome rotated its endpoint UUID rather than user denial).
pub(crate) fn check_devtools_port_file_rotated(path: &Path, dialed_ws_url: &str) -> bool {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    let Some((port, ws_path)) = parse_devtools_active_port(&raw) else {
        return false;
    };
    let fresh = format!("ws://127.0.0.1:{port}{ws_path}");
    fresh != dialed_ws_url
}

/// Returns true in production when `source`'s on-disk `DevToolsActivePort` rotated away from
/// `dialed_ws_url` mid-dial, preventing a false 5-minute `ChromeDenied` hardlock on stale UUIDs.
pub(crate) fn is_stale_devtools_endpoint(source: &str, dialed_ws_url: &str) -> bool {
    if cfg!(test) || source.starts_with("test:") || source.starts_with("env:") {
        return false;
    }
    for (path, label) in candidate_devtools_active_port_paths() {
        if label == source {
            return check_devtools_port_file_rotated(&path, dialed_ws_url);
        }
    }
    false
}

fn candidate_devtools_active_port_paths() -> Vec<(PathBuf, &'static str)> {
    let mut out = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        #[cfg(target_os = "macos")]
        {
            let base = h.join("Library/Application Support");
            out.push((base.join("Google/Chrome/DevToolsActivePort"), "macos:chrome_devtools_active_port"));
            out.push((base.join("Google/Chrome Beta/DevToolsActivePort"), "macos:chrome_beta_devtools_active_port"));
            out.push((base.join("Google/Chrome Canary/DevToolsActivePort"), "macos:chrome_canary_devtools_active_port"));
            out.push((base.join("Chromium/DevToolsActivePort"), "macos:chromium_devtools_active_port"));
            out.push((base.join("BraveSoftware/Brave-Browser/DevToolsActivePort"), "macos:brave_devtools_active_port"));
            out.push((base.join("Microsoft Edge/DevToolsActivePort"), "macos:edge_devtools_active_port"));
            out.push((base.join("Arc/User Data/DevToolsActivePort"), "macos:arc_devtools_active_port"));
        }
        #[cfg(target_os = "linux")]
        {
            let cfg = h.join(".config");
            out.push((cfg.join("google-chrome/DevToolsActivePort"), "linux:chrome_devtools_active_port"));
            out.push((cfg.join("chromium/DevToolsActivePort"), "linux:chromium_devtools_active_port"));
            out.push((cfg.join("BraveSoftware/Brave-Browser/DevToolsActivePort"), "linux:brave_devtools_active_port"));
        }
    }
    out
}

pub(crate) fn decode_base64_std(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return Err("Invalid base64 character in CDP screenshot".to_string()),
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}
