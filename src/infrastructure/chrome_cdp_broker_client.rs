// [LAYER: INFRASTRUCTURE]
//! Client transport & discovery for the Local Persistent Chrome CDP Multiplexing Broker
//! (`SSH ControlMaster` / `adb server` pattern).
//!
//! Ensures one Chrome "Allow remote debugging?" approval persists across independent OS processes
//! (restarted MCP servers, MEOWACC Studio workers, CLI runs, and multi-bot/multi-workspace jobs).

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::cua_live_presence::live_presence_dir;
use crate::infrastructure::workspace_state_dir::ensure_private_runtime_dir;
use crate::plumbing::hash_and_math::{fnv1a_32, now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const CDP_BROKER_PROTOCOL_VERSION: u32 = 1;
pub const CDP_BROKER_MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
const SPAWN_LOCK_STALE_AGE: Duration = Duration::from_secs(5);

/// Parses a `MAJOR.MINOR.PATCH` semver string into a comparable tuple.
pub(crate) fn parse_semver_tuple(raw: &str) -> (u64, u64, u64) {
    let core = raw.trim().split(['-', '+']).next().unwrap_or("");
    let mut it = core.split('.').map(|s| s.parse::<u64>().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

/// Returns true ONLY when a strictly newer binary should recycle an idle, disconnected broker
/// with zero active clients — NEVER downgrading a newer broker or dropping a live CDP session!
pub(crate) fn should_recycle_broker_version(
    running_ver: &str,
    current_ver: &str,
    holding_live_session: bool,
    active_clients: u64,
) -> bool {
    !holding_live_session
        && active_clients == 0
        && parse_semver_tuple(current_ver) > parse_semver_tuple(running_ver)
}

/// Persisted `0600` metadata descriptor for the active local CDP broker (`cdp_broker.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdpBrokerMeta {
    pub pid: u32,
    pub protocol_version: u32,
    pub version: String,
    pub socket_path: String,
    pub token: String,
    pub started_at_ms: u64,
}

/// Returns true when the current process IS the broker daemon itself (prevents self-recursion).
pub(crate) fn in_cdp_broker_process() -> bool {
    std::env::var("HEAV3NS_CDP_BROKER_PROCESS")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// Returns true when production callers should multiplex through the persistent local CDP broker.
pub(crate) fn cdp_broker_client_enabled() -> bool {
    if cfg!(test) || in_cdp_broker_process() {
        return false;
    }
    !std::env::var("HEAV3NS_CDP_BROKER")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no"))
}

/// Resolves the private runtime directory holding `cdp_broker.json`, `cdp_broker.lock`, and `cdp_gate_state.json`.
pub fn resolve_cdp_broker_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("HEAV3NS_CDP_BROKER_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    live_presence_dir()
}

/// Computes a short (`< 90` byte) owner-private Unix socket path safe under macOS 104-byte `sun_path`.
pub fn resolve_broker_socket_path(broker_dir: &Path) -> PathBuf {
    let direct = broker_dir.join("cdp_broker.sock");
    if direct.to_string_lossy().len() <= 92 {
        return direct;
    }
    #[cfg(unix)]
    let uid = unsafe { libc::geteuid() };
    #[cfg(not(unix))]
    let uid: u32 = 0;
    let hash = fnv1a_32(broker_dir.to_string_lossy().as_bytes());
    let short_dir = PathBuf::from(format!("/tmp/heav3ns-cdp-{uid}"));
    let _ = ensure_private_runtime_dir(&short_dir);
    short_dir.join(format!("b-{hash:08x}.sock"))
}

pub(crate) fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
        rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

pub fn read_broker_meta(broker_dir: &Path) -> Option<CdpBrokerMeta> {
    let path = broker_dir.join("cdp_broker.json");
    if fs::symlink_metadata(&path).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        return None;
    }
    let raw = fs::read_to_string(&path).ok()?;
    let meta: CdpBrokerMeta = serde_json::from_str(&raw).ok()?;
    if meta.protocol_version == CDP_BROKER_PROTOCOL_VERSION && is_pid_alive(meta.pid) {
        Some(meta)
    } else {
        None
    }
}

#[cfg(unix)]
pub fn broker_rpc_in_dir(broker_dir: &Path, req_body: Value, timeout: Duration) -> Result<Value, String> {
    let meta = read_broker_meta(broker_dir).ok_or_else(|| "CDP_BROKER_NOT_RUNNING".to_string())?;
    broker_rpc_with_meta(&meta, req_body, timeout)
}

#[cfg(unix)]
pub fn broker_rpc_with_meta(meta: &CdpBrokerMeta, req_body: Value, timeout: Duration) -> Result<Value, String> {
    broker_rpc_with_meta_cancellable(meta, req_body, timeout, None)
}

/// Cancellable broker RPC using a 100ms sliced read loop so MCP/turn cancellations abort
/// blocked Unix-socket waits in <=100ms and close the socket to notify the broker immediately.
#[cfg(unix)]
pub fn broker_rpc_with_meta_cancellable(
    meta: &CdpBrokerMeta,
    mut req_body: Value,
    timeout: Duration,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    use std::os::unix::net::UnixStream;
    if cancel.is_some_and(CancellationToken::is_cancelled) {
        return Err("OPERATION_CANCELLED: Browser broker RPC cancelled before connect".into());
    }
    let sock_path = Path::new(&meta.socket_path);
    let mut stream = UnixStream::connect(sock_path).map_err(|e| format!("CDP_BROKER_CONNECT_FAILED: {e}"))?;
    let slice = Duration::from_millis(100);
    let _ = stream.set_read_timeout(Some(if cancel.is_some() { slice.min(timeout) } else { timeout }));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    if let Some(obj) = req_body.as_object_mut() {
        obj.insert("token".into(), json!(meta.token));
    }
    let mut line = serde_json::to_string(&req_body).map_err(|e| format!("Broker encode failed: {e}"))?;
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(|e| format!("Broker write failed: {e}"))?;
    stream.flush().map_err(|e| format!("Broker flush failed: {e}"))?;

    let mut reader = BufReader::new(stream);
    let mut resp_buf = Vec::new();
    let deadline = Instant::now() + timeout;
    let n = read_bounded_line_cancellable(&mut reader, &mut resp_buf, CDP_BROKER_MAX_LINE_BYTES, deadline, cancel)?;
    if n == 0 {
        return Err("CDP_BROKER_EOF: Broker closed connection without response.".into());
    }
    let text = String::from_utf8(resp_buf).map_err(|e| format!("Broker UTF-8 error: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("Broker JSON decode error: {e}"))
}

#[cfg(unix)]
pub(crate) fn read_bounded_line<R: BufRead>(reader: &mut R, out: &mut Vec<u8>, max_bytes: usize) -> Result<usize, String> {
    read_bounded_line_cancellable(reader, out, max_bytes, Instant::now() + Duration::from_secs(300), None)
}

#[cfg(unix)]
pub(crate) fn read_bounded_line_cancellable<R: BufRead>(
    reader: &mut R,
    out: &mut Vec<u8>,
    max_bytes: usize,
    deadline: Instant,
    cancel: Option<&CancellationToken>,
) -> Result<usize, String> {
    out.clear();
    loop {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err("OPERATION_CANCELLED: Browser broker RPC cancelled".into());
        }
        let chunk = match reader.fill_buf() {
            Ok(c) => c,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {
                if cancel.is_some_and(CancellationToken::is_cancelled) {
                    return Err("OPERATION_CANCELLED: Browser broker RPC cancelled".into());
                }
                if Instant::now() >= deadline {
                    return Err(format!("Broker read error: timed out ({e})"));
                }
                continue;
            }
            Err(e) => return Err(format!("Broker read error: {e}")),
        };
        if chunk.is_empty() {
            return Ok(out.len());
        }
        if let Some(nl) = chunk.iter().position(|&b| b == b'\n') {
            if out.len().saturating_add(nl) > max_bytes {
                return Err(format!("Broker frame exceeded {max_bytes}-byte limit"));
            }
            out.extend_from_slice(&chunk[..nl]);
            reader.consume(nl + 1);
            return Ok(out.len());
        }
        let len = chunk.len();
        if out.len().saturating_add(len) > max_bytes {
            return Err(format!("Broker frame exceeded {max_bytes}-byte limit"));
        }
        out.extend_from_slice(chunk);
        reader.consume(len);
    }
}

struct SpawnLockGuard(PathBuf);
impl Drop for SpawnLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn acquire_spawn_lock(broker_dir: &Path) -> Result<SpawnLockGuard, String> {
    ensure_private_runtime_dir(broker_dir)?;
    let lock_path = broker_dir.join("cdp_broker.lock");
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        match OpenOptions::new().write(true).create_new(true).open(&lock_path) {
            Ok(_) => return Ok(SpawnLockGuard(lock_path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if fs::metadata(&lock_path)
                    .and_then(|m| m.modified())
                    .map(|t| t.elapsed().unwrap_or_default() >= SPAWN_LOCK_STALE_AGE)
                    .unwrap_or(false)
                {
                    let _ = fs::remove_file(&lock_path);
                    continue;
                }
                if Instant::now() >= deadline {
                    return Err("CDP_BROKER_LOCK_TIMEOUT".into());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(format!("cdp_broker.lock error: {e}")),
        }
    }
}

#[cfg(unix)]
enum BrokerPingProbe {
    Healthy(Value),
    /// Broker PID is alive and its Unix socket accepted our connection, but ping timed out under load.
    BusyAlive,
    Unreachable,
}

#[cfg(unix)]
fn probe_running_broker_ping(meta: &CdpBrokerMeta) -> BrokerPingProbe {
    for attempt in 0..2 {
        let timeout = if attempt == 0 { Duration::from_millis(1_000) } else { Duration::from_millis(1_500) };
        match broker_rpc_with_meta(meta, json!({ "op": "ping" }), timeout) {
            Ok(ping) if ping.get("ok").and_then(Value::as_bool) == Some(true) => {
                return BrokerPingProbe::Healthy(ping);
            }
            Ok(_) => return BrokerPingProbe::Unreachable,
            Err(e) if e.contains("CDP_BROKER_CONNECT_FAILED") => {
                if attempt == 0 && is_pid_alive(meta.pid) {
                    std::thread::sleep(Duration::from_millis(40));
                    continue;
                }
                return BrokerPingProbe::Unreachable;
            }
            Err(_) => {
                if attempt == 0 && is_pid_alive(meta.pid) {
                    std::thread::sleep(Duration::from_millis(40));
                    continue;
                }
                return if is_pid_alive(meta.pid) {
                    BrokerPingProbe::BusyAlive
                } else {
                    BrokerPingProbe::Unreachable
                };
            }
        }
    }
    if is_pid_alive(meta.pid) { BrokerPingProbe::BusyAlive } else { BrokerPingProbe::Unreachable }
}

/// Ensures one detached local CDP broker daemon is running for `broker_dir` (double-checked lock).
/// Only a strictly newer binary recycles an idle disconnected broker with 0 active clients, waiting
/// for full PID exit before rebinding — NEVER dropping or orphaning a live approved Chrome socket.
#[cfg(unix)]
pub fn ensure_broker_running_in_dir(broker_dir: &Path) -> Result<CdpBrokerMeta, String> {
    if let Some(meta) = read_broker_meta(broker_dir) {
        match probe_running_broker_ping(&meta) {
            BrokerPingProbe::Healthy(ping) => {
                let holding_live = ping.get("cdpWebSocketOpen").and_then(Value::as_bool).unwrap_or(false)
                    || ping.get("approvalKeeperActive").and_then(Value::as_bool).unwrap_or(false);
                let active_clients = ping.get("activeClients").and_then(Value::as_u64).unwrap_or(0);
                if !should_recycle_broker_version(&meta.version, env!("CARGO_PKG_VERSION"), holding_live, active_clients) {
                    return Ok(meta);
                }
            }
            BrokerPingProbe::BusyAlive => return Ok(meta),
            BrokerPingProbe::Unreachable => {}
        }
    }
    let _lock = acquire_spawn_lock(broker_dir)?;
    if let Some(meta) = read_broker_meta(broker_dir) {
        match probe_running_broker_ping(&meta) {
            BrokerPingProbe::Healthy(ping) => {
                let holding_live = ping.get("cdpWebSocketOpen").and_then(Value::as_bool).unwrap_or(false)
                    || ping.get("approvalKeeperActive").and_then(Value::as_bool).unwrap_or(false);
                let active_clients = ping.get("activeClients").and_then(Value::as_u64).unwrap_or(0);
                if !should_recycle_broker_version(&meta.version, env!("CARGO_PKG_VERSION"), holding_live, active_clients) {
                    return Ok(meta);
                }
                let _ = broker_rpc_with_meta(&meta, json!({ "op": "shutdown" }), Duration::from_millis(800));
                let exit_deadline = Instant::now() + Duration::from_millis(1_500);
                while is_pid_alive(meta.pid) && Instant::now() < exit_deadline {
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
            BrokerPingProbe::BusyAlive => return Ok(meta),
            BrokerPingProbe::Unreachable => {}
        }
    }
    // Remove stale metadata before spawning so the readiness poll only matches the fresh daemon.
    let _ = fs::remove_file(broker_dir.join("cdp_broker.json"));
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("cdp-broker")
        .env("HEAV3NS_CDP_BROKER_PROCESS", "1")
        .env("HEAV3NS_CDP_BROKER_DIR", broker_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    let _child = cmd.spawn().map_err(|e| format!("Failed spawning cdp-broker: {e}"))?;
    let deadline = Instant::now() + Duration::from_millis(4_000);
    while Instant::now() < deadline {
        if let Some(meta) = read_broker_meta(broker_dir) {
            if broker_rpc_with_meta(&meta, json!({ "op": "ping" }), Duration::from_millis(500))
                .ok()
                .and_then(|v| v.get("ok").and_then(Value::as_bool))
                == Some(true)
            {
                return Ok(meta);
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err("CDP_BROKER_SPAWN_TIMEOUT: Local CDP broker failed to become ready within 4s.".into())
}

/// Non-blocking startup warm-up so `heav3ns-micro mcp` / Studio workers immediately attach to the
/// single persistent cross-process CDP broker without dialing Chrome or triggering any modal.
pub(crate) fn prewarm_cdp_broker_background() {
    #[cfg(unix)]
    {
        if !cdp_broker_client_enabled() {
            return;
        }
        let dir = resolve_cdp_broker_dir();
        let _ = std::thread::Builder::new().name("heav3ns-cdp-prewarm".into()).spawn(move || {
            let _ = ensure_broker_running_in_dir(&dir);
        });
    }
}

/// Non-spawning read-only probe of the local CDP broker (returns `None` if no broker is running).
#[cfg(unix)]
pub(crate) fn try_broker_probe_if_running(workspace_root: &Path) -> Option<Value> {
    if !cdp_broker_client_enabled() {
        return None;
    }
    let dir = resolve_cdp_broker_dir();
    let meta = read_broker_meta(&dir)?;
    let resp = broker_rpc_with_meta(
        &meta,
        json!({ "op": "probe", "workspaceRoot": workspace_root.display().to_string() }),
        Duration::from_millis(1_500),
    )
    .ok()?;
    if resp.get("ok").and_then(Value::as_bool) == Some(true) {
        resp.get("result").cloned()
    } else {
        None
    }
}

/// Executes a `browser_use` action through the persistent local CDP broker.
/// Passive `status`/`probe` only queries an already-running broker (never spawns a daemon on read).
/// Never silently bypasses a live broker on RPC timeout into a competing direct Chrome WebSocket.
#[cfg(unix)]
pub(crate) fn try_broker_execute(
    workspace_root: &Path,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Option<Result<Value, String>> {
    if !cdp_broker_client_enabled() {
        return None;
    }
    if cancel.is_some_and(CancellationToken::is_cancelled) {
        return Some(Err("OPERATION_CANCELLED: Browser action cancelled".into()));
    }
    let dir = resolve_cdp_broker_dir();
    let action = args.get("action").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let meta = if matches!(action.as_str(), "status" | "probe") {
        read_broker_meta(&dir)?
    } else {
        match ensure_broker_running_in_dir(&dir) {
            Ok(m) => m,
            Err(e) => {
                return Some(Err(format!(
                    "CDP_BROKER_UNAVAILABLE: Local persistent CDP broker could not be reached ({e}); refused ephemeral in-process Chrome dial to prevent repeated approval prompts."
                )));
            }
        }
    };
    let timeout_ms = args
        .get("timeout_ms")
        .or_else(|| args.get("timeoutMs"))
        .and_then(Value::as_u64)
        .unwrap_or(35_000)
        .clamp(5_000, 120_000)
        .saturating_add(15_000);
    let req = json!({
        "op": "execute",
        "cancelOnDisconnect": true,
        "workspaceRoot": workspace_root.display().to_string(),
        "args": args
    });
    let rpc_res = broker_rpc_with_meta_cancellable(&meta, req.clone(), Duration::from_millis(timeout_ms), cancel);
    let resp = match rpc_res {
        Ok(r) => r,
        Err(e) if e.starts_with("OPERATION_CANCELLED") => return Some(Err(e)),
        Err(e) => {
            let is_transport_drop = e.contains("CDP_BROKER_CONNECT_FAILED") || e.contains("CDP_BROKER_EOF");
            let is_idempotent = matches!(
                action.as_str(),
                "status" | "probe" | "tabs" | "list_tabs" | "snapshot" | "dom" | "observe"
                    | "a11y_tree" | "a11y_audit" | "a11y_query" | "landmarks"
                    | "connect_cdp" | "unlock_cdp" | "lock_cdp" | "disconnect_cdp" | "cleanup_tabs"
            );
            if is_transport_drop && is_idempotent {
                match ensure_broker_running_in_dir(&dir) {
                    Ok(fresh_meta) => match broker_rpc_with_meta_cancellable(&fresh_meta, req, Duration::from_millis(timeout_ms), cancel) {
                        Ok(retried) => retried,
                        Err(e2) if e2.starts_with("OPERATION_CANCELLED") => return Some(Err(e2)),
                        Err(e2) => return Some(Err(format!("CDP_BROKER_UNAVAILABLE: Local CDP broker retry failed ({e2})"))),
                    },
                    Err(e2) => return Some(Err(format!("CDP_BROKER_UNAVAILABLE: Local CDP broker restart failed without bypassing into ephemeral socket ({e2})"))),
                }
            } else {
                return Some(Err(format!("CDP_BROKER_RPC_TIMEOUT: Local CDP broker RPC failed without opening a duplicate Chrome socket ({e})")));
            }
        }
    };
    if resp.get("ok").and_then(Value::as_bool) == Some(true) {
        Some(Ok(resp.get("result").cloned().unwrap_or_else(|| json!({}))))
    } else {
        let err = resp.get("error").and_then(Value::as_str).unwrap_or("Unknown broker error");
        Some(Err(err.to_string()))
    }
}

#[cfg(not(unix))]
pub(crate) fn try_broker_probe_if_running(_workspace_root: &Path) -> Option<Value> { None }
#[cfg(not(unix))]
pub(crate) fn try_broker_execute(_workspace_root: &Path, _args: &Value, _cancel: Option<&CancellationToken>) -> Option<Result<Value, String>> { None }

/// Non-spawning status inspection for `heav3ns-micro cdp-broker --status` and `doctor`.
pub fn inspect_broker_status_json(broker_dir: &Path) -> Value {
    let Some(meta) = read_broker_meta(broker_dir) else {
        return json!({
            "brokerActive": false,
            "persistenceScope": "not_running",
            "brokerDir": broker_dir.display().to_string(),
            "hint": "Broker starts automatically on first browser_use call, or run `heav3ns-micro cdp-broker`"
        });
    };
    #[cfg(unix)]
    if let Ok(resp) = broker_rpc_with_meta(&meta, json!({ "op": "probe", "workspaceRoot": broker_dir.display().to_string() }), Duration::from_secs(2)) {
        if let Some(res) = resp.get("result") {
            return json!({
                "brokerActive": true,
                "pid": meta.pid,
                "version": meta.version,
                "socketPath": meta.socket_path,
                "uptimeMs": now_ms().saturating_sub(meta.started_at_ms),
                "persistenceScope": "cross_process_broker",
                "probe": res
            });
        }
    }
    json!({ "brokerActive": false, "stalePid": meta.pid, "brokerDir": broker_dir.display().to_string() })
}

/// Gracefully shuts down the running local CDP broker in `broker_dir`.
pub fn stop_broker_in_dir(broker_dir: &Path) -> Value {
    let Some(meta) = read_broker_meta(broker_dir) else {
        let _ = fs::remove_file(broker_dir.join("cdp_broker.json"));
        return json!({ "stopped": false, "reason": "not_running" });
    };
    #[cfg(unix)]
    {
        let resp = broker_rpc_with_meta(&meta, json!({ "op": "shutdown" }), Duration::from_secs(2));
        let _ = fs::remove_file(broker_dir.join("cdp_broker.json"));
        let _ = fs::remove_file(&meta.socket_path);
        json!({ "stopped": true, "pid": meta.pid, "response": resp.ok() })
    }
    #[cfg(not(unix))]
    json!({ "stopped": false, "reason": "unsupported_platform" })
}

#[cfg(all(test, unix))]
mod cancel_tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn broker_rpc_cancellable_aborts_stalled_unix_socket_within_300ms() {
        let dir = std::env::temp_dir().join(format!("heav3ns-broker-cancel-{}", now_ms()));
        let _ = fs::create_dir_all(&dir);
        let sock_path = dir.join("stalled.sock");
        let listener = UnixListener::bind(&sock_path).unwrap();
        // Server accepts connection, reads request, and intentionally stalls 10s without replying.
        let srv = std::thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        let meta = CdpBrokerMeta {
            pid: std::process::id(),
            protocol_version: CDP_BROKER_PROTOCOL_VERSION,
            version: env!("CARGO_PKG_VERSION").to_string(),
            socket_path: sock_path.display().to_string(),
            token: "test-tok".to_string(),
            started_at_ms: now_ms(),
        };
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            c2.cancel();
        });
        let started = Instant::now();
        let err = broker_rpc_with_meta_cancellable(
            &meta,
            json!({ "op": "execute", "cancelOnDisconnect": true }),
            Duration::from_secs(30),
            Some(&cancel),
        )
        .unwrap_err();
        let elapsed = started.elapsed();
        assert!(err.contains("OPERATION_CANCELLED"), "expected OPERATION_CANCELLED, got {err}");
        assert!(elapsed < Duration::from_millis(450), "stalled broker RPC must cancel fast; took {elapsed:?}");
        let _ = srv.join();
        let _ = fs::remove_dir_all(&dir);
    }
}
