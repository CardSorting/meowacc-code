// [LAYER: INFRASTRUCTURE]
//! Local Persistent Chrome CDP Multiplexing Broker Daemon (`heav3ns-micro cdp-broker`).
//!
//! Industry pattern (`ssh ControlMaster` / `adb server`):
//! - Holds ONE approved Chrome `DevToolsActivePort` WebSocket alive across independent processes
//!   (MCP restarts, MEOWACC Studio workers, CLI runs, and multi-bot/multi-workspace jobs).
//! - Owner-only `0600` Unix Domain Socket + peer UID verification (`getpeereid`) + `0600`
//!   constant-time bearer token (`cdp_broker.json`).
//! - Hydrates & persists durable cross-process CDP gate state (`cdp_gate_state.json`).
//! - Bounded concurrency (`MAX_ACTIVE_CLIENTS = 32`), 15s background keepalive, and clean idle exit.

use crate::domain::interfaces::IBrowserBridge;
use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge;
#[cfg(unix)]
use crate::infrastructure::chrome_cdp_broker_client::{
    broker_rpc_with_meta, ensure_broker_running_in_dir, read_bounded_line,
};
use crate::infrastructure::chrome_cdp_broker_client::{
    inspect_broker_status_json, resolve_broker_socket_path, resolve_cdp_broker_dir,
    stop_broker_in_dir, CdpBrokerMeta, CDP_BROKER_MAX_LINE_BYTES, CDP_BROKER_PROTOCOL_VERSION,
};
use crate::infrastructure::chrome_cdp_keeper::{process_shared_cdp_socket, SharedCdpSocket};
use crate::infrastructure::chrome_cdp_transport::{hydrate_cdp_gate_from_dir, is_cdp_hard_locked};
use crate::infrastructure::workspace_state_dir::{ensure_private_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::{fnv1a_32, now_ms};
use crate::plumbing::text_tokens::constant_time_eq;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_ACTIVE_CLIENTS: usize = 32;
const DISCONNECTED_IDLE_EXIT_SECS: u64 = 600;
const DEFAULT_CONNECTED_IDLE_EXIT_SECS: u64 = 28_800;

/// Single daemon-lifetime shared `poll(2)` disconnect hub replacing per-RPC monitor threads.
/// Owns cloned `UnixStream` handles for ABA-safe fd lifetime and drops registrations in `<1us`
/// (zero 80ms `join()` tail latency on fast CDP calls, <=40ms cancellation on client disconnect).
#[cfg(unix)]
struct BrokerDisconnectHub {
    next_id: AtomicU64,
    entries: Mutex<Vec<(u64, std::os::unix::net::UnixStream, CancellationToken)>>,
}

#[cfg(unix)]
struct DisconnectWatchGuard {
    hub: Arc<BrokerDisconnectHub>,
    id: u64,
}

#[cfg(unix)]
impl Drop for DisconnectWatchGuard {
    fn drop(&mut self) {
        if let Ok(mut list) = self.hub.entries.lock() {
            list.retain(|(eid, _, _)| *eid != self.id);
        }
    }
}

#[cfg(unix)]
impl BrokerDisconnectHub {
    fn spawn(shutdown: Arc<AtomicBool>) -> Arc<Self> {
        let hub = Arc::new(Self {
            next_id: AtomicU64::new(1),
            entries: Mutex::new(Vec::with_capacity(MAX_ACTIVE_CLIENTS)),
        });
        let weak = Arc::downgrade(&hub);
        let _ = std::thread::Builder::new().name("heav3ns-cdp-disc-hub".into()).spawn(move || {
            use std::os::unix::io::AsRawFd;
            let mut probe_byte = [0u8; 1];
            while !shutdown.load(Ordering::Acquire) {
                let Some(h) = weak.upgrade() else { break; };
                let (fds, ids_and_cancels): (Vec<libc::pollfd>, Vec<(u64, CancellationToken)>) = {
                    let guard = h.entries.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.is_empty() {
                        drop(guard);
                        std::thread::sleep(Duration::from_millis(35));
                        continue;
                    }
                    let mut pfds = Vec::with_capacity(guard.len());
                    let mut meta = Vec::with_capacity(guard.len());
                    for (id, sock, tok) in guard.iter() {
                        pfds.push(libc::pollfd { fd: sock.as_raw_fd(), events: libc::POLLIN, revents: 0 });
                        meta.push((*id, tok.clone()));
                    }
                    (pfds, meta)
                };
                let mut pfds = fds;
                let rc = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, 40) };
                if rc > 0 {
                    let mut dead_ids = Vec::new();
                    for (pfd, (id, tok)) in pfds.iter().zip(ids_and_cancels.iter()) {
                        let rev = pfd.revents;
                        if (rev & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0 {
                            tok.cancel();
                            dead_ids.push(*id);
                        } else if (rev & libc::POLLIN) != 0 {
                            let peek = unsafe {
                                libc::recv(pfd.fd, probe_byte.as_mut_ptr() as *mut libc::c_void, 1, libc::MSG_PEEK | libc::MSG_DONTWAIT)
                            };
                            if peek == 0 {
                                tok.cancel();
                                dead_ids.push(*id);
                            }
                        }
                    }
                    if !dead_ids.is_empty() {
                        let mut guard = h.entries.lock().unwrap_or_else(|e| e.into_inner());
                        guard.retain(|(eid, _, _)| !dead_ids.contains(eid));
                    }
                }
            }
        });
        hub
    }

    fn register(self: &Arc<Self>, sock: std::os::unix::net::UnixStream, cancel: CancellationToken) -> DisconnectWatchGuard {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.push((id, sock, cancel));
        DisconnectWatchGuard { hub: Arc::clone(self), id }
    }
}

struct BrokerRuntime {
    broker_dir: PathBuf,
    socket_path: PathBuf,
    token: String,
    started_at_ms: u64,
    socket: Arc<SharedCdpSocket>,
    shutdown: Arc<AtomicBool>,
    last_activity_ms: AtomicU64,
    active_clients: AtomicUsize,
    #[cfg(unix)]
    disconnect_hub: Arc<BrokerDisconnectHub>,
}

fn generate_broker_token() -> String {
    let mut bytes = [0u8; 24];
    let seeded = fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes))
        .is_ok();
    if !seeded {
        let seed = format!("{}:{}:{}", now_ms(), std::process::id(), fnv1a_32(b"heav3ns-cdp-broker"));
        for (i, b) in bytes.iter_mut().enumerate() {
            let h = fnv1a_32(format!("{seed}:{i}").as_bytes());
            *b = (h & 0xFF) as u8;
        }
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn connected_idle_exit_secs() -> u64 {
    std::env::var("HEAV3NS_CDP_BROKER_IDLE_SECS")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_CONNECTED_IDLE_EXIT_SECS)
        .clamp(30, 86_400)
}

#[cfg(unix)]
fn verify_peer_uid(stream: &std::os::unix::net::UnixStream) -> bool {
    use std::os::unix::io::AsRawFd;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let rc = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut cred as *mut libc::ucred).cast::<libc::c_void>(),
                &mut len,
            )
        };
        rc == 0
            && len as usize == std::mem::size_of::<libc::ucred>()
            && cred.uid == unsafe { libc::geteuid() }
    }
    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        let mut euid: libc::uid_t = 0;
        let mut egid: libc::gid_t = 0;
        let rc = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut euid, &mut egid) };
        rc == 0 && euid == unsafe { libc::geteuid() }
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )))]
    {
        let _ = stream.as_raw_fd();
        false
    }
}

/// Runs the CLI entrypoint for `heav3ns-micro cdp-broker [--status | --connect | --lock | --unlock | --stop]`.
pub fn run_cdp_broker_cli(action: &str) -> i32 {
    let dir = resolve_cdp_broker_dir();
    match action {
        "status" => {
            println!("{}", serde_json::to_string_pretty(&inspect_broker_status_json(&dir)).unwrap_or_default());
            0
        }
        "stop" => {
            println!("{}", serde_json::to_string_pretty(&stop_broker_in_dir(&dir)).unwrap_or_default());
            0
        }
        "connect" | "lock" | "unlock" => {
            #[cfg(unix)]
            {
                let args = match action {
                    "connect" => json!({ "action": "connect_cdp", "force": true, "unlock": true, "timeout_ms": 45_000 }),
                    "lock" => json!({ "action": "lock_cdp", "reason": "Locked via heav3ns-micro cdp-broker --lock" }),
                    _ => json!({ "action": "unlock_cdp" }),
                };
                match ensure_broker_running_in_dir(&dir).and_then(|meta| {
                    broker_rpc_with_meta(&meta, json!({ "op": "execute", "workspaceRoot": dir.display().to_string(), "args": args }), Duration::from_secs(55))
                }) {
                    Ok(v) => {
                        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                        if v.get("ok").and_then(Value::as_bool) == Some(true) { 0 } else { 1 }
                    }
                    Err(e) => {
                        eprintln!("{}", json!({ "ok": false, "error": e }));
                        1
                    }
                }
            }
            #[cfg(not(unix))]
            {
                eprintln!("cdp-broker CLI action '{action}' is only supported on Unix/macOS.");
                1
            }
        }
        _ => match run_cdp_broker_daemon_in_dir(&dir, process_shared_cdp_socket(), None) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("cdp-broker error: {e}");
                1
            }
        },
    }
}

/// Starts the persistent Unix Domain Socket CDP broker daemon in `broker_dir`.
/// Optionally signals `ready_flag` once bound and accepting clients (used by tests).
#[cfg(unix)]
pub(crate) fn run_cdp_broker_daemon_in_dir(
    broker_dir: &Path,
    shared_socket: Arc<SharedCdpSocket>,
    ready_flag: Option<Arc<AtomicBool>>,
) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    ensure_private_runtime_dir(broker_dir)?;
    hydrate_cdp_gate_from_dir(broker_dir);
    let socket_path = resolve_broker_socket_path(broker_dir);
    if socket_path.exists() {
        let _ = fs::remove_file(&socket_path);
    }
    let listener = UnixListener::bind(&socket_path)
        .map_err(|e| format!("Failed binding CDP broker socket '{}': {e}", socket_path.display()))?;
    let _ = fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600));
    let _ = listener.set_nonblocking(true);

    let started = now_ms();
    let token = generate_broker_token();
    let meta = CdpBrokerMeta {
        pid: std::process::id(),
        protocol_version: CDP_BROKER_PROTOCOL_VERSION,
        version: env!("CARGO_PKG_VERSION").to_string(),
        socket_path: socket_path.display().to_string(),
        token: token.clone(),
        started_at_ms: started,
    };
    let meta_bytes = serde_json::to_vec_pretty(&meta).map_err(|e| format!("Broker meta encode: {e}"))?;
    write_atomic_private(&broker_dir.join("cdp_broker.json"), &meta_bytes)?;

    shared_socket.ensure_keepalive_started();
    let shutdown = Arc::new(AtomicBool::new(false));
    let disconnect_hub = BrokerDisconnectHub::spawn(Arc::clone(&shutdown));
    let rt = Arc::new(BrokerRuntime {
        broker_dir: broker_dir.to_path_buf(),
        socket_path: socket_path.clone(),
        token,
        started_at_ms: started,
        socket: shared_socket,
        shutdown,
        last_activity_ms: AtomicU64::new(started),
        active_clients: AtomicUsize::new(0),
        disconnect_hub,
    });

    if let Some(flag) = ready_flag {
        flag.store(true, Ordering::Release);
    }

    let max_conn_idle_ms = connected_idle_exit_secs().saturating_mul(1_000);
    let max_disc_idle_ms = DISCONNECTED_IDLE_EXIT_SECS.saturating_mul(1_000);

    while !rt.shutdown.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => {
                rt.last_activity_ms.store(now_ms(), Ordering::Release);
                if rt.active_clients.load(Ordering::Acquire) >= MAX_ACTIVE_CLIENTS {
                    let mut s = stream;
                    let _ = s.write_all(b"{\"ok\":false,\"error\":\"CDP_BROKER_BUSY: Too many concurrent clients\"}\n");
                    continue;
                }
                let rt_c = Arc::clone(&rt);
                rt_c.active_clients.fetch_add(1, Ordering::AcqRel);
                let _ = std::thread::Builder::new().name("heav3ns-cdp-rpc".into()).spawn(move || {
                    handle_client(rt_c.clone(), stream);
                    rt_c.last_activity_ms.store(now_ms(), Ordering::Release);
                    rt_c.active_clients.fetch_sub(1, Ordering::AcqRel);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
                if rt.active_clients.load(Ordering::Acquire) > 0 {
                    continue;
                }
                let idle_ms = now_ms().saturating_sub(rt.last_activity_ms.load(Ordering::Acquire));
                let ws_open = rt.socket.connected_atomic.load(Ordering::Acquire);
                let keeper = rt.socket.is_keeper_active_atomic();
                if !keeper && ((ws_open && idle_ms >= max_conn_idle_ms) || (!ws_open && idle_ms >= max_disc_idle_ms)) {
                    break;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }

    // Clean teardown: close live socket & remove descriptor/socket files ONLY if still owned by this PID
    // (never unlink a newer broker's live Unix socket during version recycle!).
    if let Ok(mut g) = rt.socket.conn.try_lock() {
        *g = None;
    }
    rt.socket.connected_atomic.store(false, Ordering::Release);
    let meta_path = rt.broker_dir.join("cdp_broker.json");
    let still_owner = fs::read_to_string(&meta_path)
        .ok()
        .and_then(|s| serde_json::from_str::<CdpBrokerMeta>(&s).ok())
        .is_some_and(|m| m.pid == std::process::id());
    if still_owner {
        let _ = fs::remove_file(&rt.socket_path);
        let _ = fs::remove_file(&meta_path);
    }
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn run_cdp_broker_daemon_in_dir(
    _broker_dir: &Path,
    _shared_socket: Arc<SharedCdpSocket>,
    _ready_flag: Option<Arc<AtomicBool>>,
) -> Result<(), String> {
    Err("CDP Unix-socket broker is only supported on Unix/macOS platforms.".into())
}

#[cfg(unix)]
fn handle_client(rt: Arc<BrokerRuntime>, stream: std::os::unix::net::UnixStream) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    if !verify_peer_uid(&stream) {
        let mut s = stream;
        let _ = s.write_all(b"{\"ok\":false,\"error\":\"BROKER_AUTH_FAILED: Peer UID mismatch\"}\n");
        return;
    }
    let Ok(mut writer) = stream.try_clone() else { return; };
    let monitor_sock = stream.try_clone().ok();
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    let resp = match read_bounded_line(&mut reader, &mut buf, CDP_BROKER_MAX_LINE_BYTES) {
        Ok(0) => return,
        Ok(_) => match serde_json::from_slice::<Value>(&buf) {
            Ok(req) => {
                let watch_disc = req.get("op").and_then(Value::as_str) == Some("execute")
                    && req.get("cancelOnDisconnect").and_then(Value::as_bool) == Some(true);
                let rpc_cancel = CancellationToken::new();
                let _watch_guard = if watch_disc {
                    monitor_sock.map(|sock| rt.disconnect_hub.register(sock, rpc_cancel.clone()))
                } else {
                    None
                };
                dispatch_broker_request(&rt, &req, if watch_disc { Some(&rpc_cancel) } else { None })
            }
            Err(e) => json!({ "ok": false, "error": format!("Invalid broker JSON: {e}") }),
        },
        Err(e) => json!({ "ok": false, "error": e }),
    };
    if let Ok(mut encoded) = serde_json::to_string(&resp) {
        encoded.push('\n');
        let _ = writer.write_all(encoded.as_bytes());
        let _ = writer.flush();
    }
}

fn dispatch_broker_request(rt: &BrokerRuntime, req: &Value, rpc_cancel: Option<&CancellationToken>) -> Value {
    let tok = req.get("token").and_then(Value::as_str).unwrap_or("");
    if !constant_time_eq(tok.as_bytes(), rt.token.as_bytes()) {
        return json!({ "ok": false, "error": "BROKER_AUTH_FAILED: Invalid broker token" });
    }
    let op = req.get("op").and_then(Value::as_str).unwrap_or("");
    let uptime_ms = now_ms().saturating_sub(rt.started_at_ms);
    let broker_meta_json = json!({
        "active": true,
        "pid": std::process::id(),
        "version": env!("CARGO_PKG_VERSION"),
        "protocolVersion": CDP_BROKER_PROTOCOL_VERSION,
        "persistenceScope": "cross_process_broker",
        "keepaliveIntervalSecs": 15,
        "uptimeMs": uptime_ms,
        "hardLocked": is_cdp_hard_locked(),
    });

    match op {
        "ping" => {
            // 100% lock-free fast-path so ping NEVER stalls behind a busy CDP command or mutex!
            let active_clients = rt.active_clients.load(Ordering::Acquire).saturating_sub(1);
            let session_health = rt.socket.try_session_health_snapshot().unwrap_or(Value::Null);
            json!({
                "ok": true,
                "pid": std::process::id(),
                "protocolVersion": CDP_BROKER_PROTOCOL_VERSION,
                "version": env!("CARGO_PKG_VERSION"),
                "uptimeMs": uptime_ms,
                "activeClients": active_clients,
                "cdpWebSocketOpen": rt.socket.connected_atomic.load(Ordering::Acquire),
                "approvalKeeperActive": rt.socket.is_keeper_active_atomic(),
                "sessionHealth": session_health
            })
        }
        "probe" | "status" => {
            let ws_root = req.get("workspaceRoot").and_then(Value::as_str).map(PathBuf::from).unwrap_or_else(|| rt.broker_dir.clone());
            let bridge = ChromeCdpBrowserBridge::with_broker_socket(&ws_root, Arc::clone(&rt.socket));
            let mut snap = bridge.probe_status();
            if let Some(obj) = snap.as_object_mut() {
                obj.insert("broker".into(), broker_meta_json);
            }
            json!({ "ok": true, "result": snap })
        }
        "execute" => {
            let ws_root = req.get("workspaceRoot").and_then(Value::as_str).map(PathBuf::from).unwrap_or_else(|| rt.broker_dir.clone());
            let args = req.get("args").cloned().unwrap_or_else(|| json!({}));
            let bridge = ChromeCdpBrowserBridge::with_broker_socket(&ws_root, Arc::clone(&rt.socket));
            match bridge.execute_browser(&args, rpc_cancel) {
                Ok(mut val) => {
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert("broker".into(), broker_meta_json);
                    }
                    json!({ "ok": true, "result": val })
                }
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        "shutdown" => {
            rt.shutdown.store(true, Ordering::Release);
            if let Ok(mut g) = rt.socket.conn.try_lock() {
                *g = None;
            }
            rt.socket.connected_atomic.store(false, Ordering::Release);
            json!({ "ok": true, "shuttingDown": true, "pid": std::process::id() })
        }
        other => json!({ "ok": false, "error": format!("Unknown broker op '{other}'") }),
    }
}

#[cfg(all(test, unix))]
mod disconnect_hub_tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use std::time::Instant;

    #[test]
    fn disconnect_hub_has_zero_drop_tail_and_cancels_on_peer_close_fast() {
        let shutdown = Arc::new(AtomicBool::new(false));
        let hub = BrokerDisconnectHub::spawn(Arc::clone(&shutdown));

        // 1. Register + immediate drop on a live socket takes <5ms (zero 80ms thread join stall!).
        let (_client_a, server_a) = UnixStream::pair().unwrap();
        let t0 = Instant::now();
        let guard_a = hub.register(server_a, CancellationToken::new());
        drop(guard_a);
        assert!(t0.elapsed() < Duration::from_millis(20), "register+drop must be O(1), took {:?}", t0.elapsed());

        // 2. Dropping the client side cancels rpc_cancel automatically in <200ms!
        let (client_b, server_b) = UnixStream::pair().unwrap();
        let cancel_b = CancellationToken::new();
        let _guard_b = hub.register(server_b, cancel_b.clone());
        let t1 = Instant::now();
        drop(client_b);
        while !cancel_b.is_cancelled() && t1.elapsed() < Duration::from_millis(400) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cancel_b.is_cancelled(), "peer disconnect must cancel rpc_cancel via shared poll hub");
        assert!(t1.elapsed() < Duration::from_millis(250), "disconnect detection took {:?}", t1.elapsed());
        shutdown.store(true, Ordering::Release);
    }
}
