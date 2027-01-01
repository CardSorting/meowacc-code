// [LAYER: INFRASTRUCTURE]
//! Adversarial & cross-client persistence tests for the Local Persistent Chrome CDP Broker,
//! Background Approval Keeper, Durable Gate Persistence, and Zero-Trust Auth.

#![cfg(unix)]

use crate::domain::interfaces::IBrowserBridge;
use crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge;
use crate::infrastructure::chrome_cdp_bridge_tests::cdp_gate_test_lock;
use crate::infrastructure::chrome_cdp_broker::run_cdp_broker_daemon_in_dir;
use crate::infrastructure::chrome_cdp_broker_client::{
    broker_rpc_in_dir, broker_rpc_with_meta, parse_semver_tuple, read_broker_meta,
    should_recycle_broker_version, stop_broker_in_dir,
};
use crate::infrastructure::chrome_cdp_keeper::SharedCdpSocket;
use crate::infrastructure::chrome_cdp_transport::{hydrate_cdp_gate_from_dir, reset_cdp_gate_for_tests, CdpDiscoveryInfo};
use crate::infrastructure::chrome_cdp_ws::{CdpConnection, CdpLivenessProbe};
use crate::infrastructure::chrome_macos_fallback_helpers::{
    guard_tier2_file_picker_when_cdp_pending, is_tier2_file_picker_trigger,
};
use crate::plumbing::cdp_gate_policy::CdpEndpointKind;
use crate::plumbing::cdp_protocol::{compute_ws_accept, try_decode_ws_frame, WsOpcode};

fn encode_ws_server_frame(opcode: WsOpcode, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x80 | (opcode as u8));
    if payload.len() < 126 {
        out.push(payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("h3cdp_{tag}_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Starts a mock Chrome CDP WebSocket server that waits `approve_delay` before sending `HTTP 101`,
/// counts total TCP accepts (`accepts`), and answers `Target.getTargets` / `Runtime.evaluate`.
fn spawn_mock_chrome_cdp(approve_delay: Duration, accepts: Arc<AtomicUsize>, stop: Arc<AtomicBool>) -> (u16, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock chrome");
    let port = listener.local_addr().unwrap().port();
    let _ = listener.set_nonblocking(true);
    let h = std::thread::spawn(move || {
        while !stop.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut s, _)) => {
                    accepts.fetch_add(1, Ordering::AcqRel);
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let key = req.lines().find_map(|l| l.strip_prefix("Sec-WebSocket-Key:")).unwrap_or("").trim();
                    if !approve_delay.is_zero() {
                        let until = Instant::now() + approve_delay;
                        while Instant::now() < until && !stop.load(Ordering::Acquire) {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                    }
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let accept = compute_ws_accept(key);
                    let resp = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
                    if s.write_all(resp.as_bytes()).is_err() || s.flush().is_err() {
                        continue;
                    }
                    let mut rbuf = Vec::new();
                    let mut tmp = [0u8; 4096];
                    let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
                    while !stop.load(Ordering::Acquire) {
                        match s.read(&mut tmp) {
                            Ok(0) => break,
                            Ok(m) => {
                                rbuf.extend_from_slice(&tmp[..m]);
                                while let Ok(Some((frame, consumed))) = try_decode_ws_frame(&rbuf) {
                                    rbuf.drain(..consumed);
                                    if frame.opcode == WsOpcode::Ping {
                                        let pong = encode_ws_server_frame(WsOpcode::Pong, &frame.payload);
                                        let _ = s.write_all(&pong);
                                    } else if frame.opcode == WsOpcode::Text {
                                        if let Ok(v) = serde_json::from_slice::<Value>(&frame.payload) {
                                            let id = v["id"].as_u64().unwrap_or(0);
                                            let method = v["method"].as_str().unwrap_or("");
                                            let res = match method {
                                                "Target.getTargets" => json!({"id": id, "result": {"targetInfos": [{"targetId": "t1", "type": "page", "title": "KDP Draft", "url": "https://kdp.amazon.com/en_US/title-setup/kindle/A1HM1RY21718CV/content"}]}}),
                                                "Target.attachToTarget" => json!({"id": id, "result": {"sessionId": "s1"}}),
                                                "Runtime.evaluate" => json!({"id": id, "result": {"result": {"value": "ok-from-persistent-cdp"}}}),
                                                _ => json!({"id": id, "result": {}}),
                                            };
                                            let out = encode_ws_server_frame(WsOpcode::Text, res.to_string().as_bytes());
                                            let _ = s.write_all(&out);
                                            let _ = s.flush();
                                        }
                                    }
                                }
                            }
                            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                            Err(_) => break,
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(15)),
                Err(_) => break,
            }
        }
    });
    (port, h)
}

#[test]
fn broker_persists_single_chrome_approval_across_multiple_clients_and_rejects_bad_token() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let broker_dir = temp_test_dir("persist");
    let ws_a = temp_test_dir("wsa");
    let ws_b = temp_test_dir("wsb");

    let accepts = Arc::new(AtomicUsize::new(0));
    let stop_chrome = Arc::new(AtomicBool::new(false));
    let (port, chrome_h) = spawn_mock_chrome_cdp(Duration::ZERO, Arc::clone(&accepts), Arc::clone(&stop_chrome));
    let ws_url = format!("ws://127.0.0.1:{port}/devtools/browser/broker-persist");

    let shared_sock = Arc::new(SharedCdpSocket::new());
    let pre_bridge = ChromeCdpBrowserBridge::with_broker_socket(&ws_a, Arc::clone(&shared_sock));
    pre_bridge.connect_direct_ws_for_test(&ws_url).expect("single initial chrome connect");
    assert_eq!(accepts.load(Ordering::Acquire), 1, "exactly 1 chrome dial performed");

    let ready = Arc::new(AtomicBool::new(false));
    let ready_c = Arc::clone(&ready);
    let bdir_c = broker_dir.clone();
    let sock_c = Arc::clone(&shared_sock);
    let daemon_h = std::thread::spawn(move || {
        let _ = run_cdp_broker_daemon_in_dir(&bdir_c, sock_c, Some(ready_c));
    });
    let wait_until = Instant::now() + Duration::from_secs(2);
    while !ready.load(Ordering::Acquire) && Instant::now() < wait_until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(ready.load(Ordering::Acquire), "broker daemon became ready");

    // 1. Zero-trust auth: wrong token MUST be rejected!
    let mut bad_meta = read_broker_meta(&broker_dir).expect("broker meta present");
    bad_meta.token = "forged-wrong-token".into();
    let denied = broker_rpc_with_meta(&bad_meta, json!({"op": "ping"}), Duration::from_secs(1)).unwrap();
    assert_eq!(denied["ok"], json!(false));
    assert!(denied["error"].as_str().unwrap_or("").contains("BROKER_AUTH_FAILED"));

    // 2. Client A (workspace A) probes & evaluates JS over persistent socket
    let r1 = broker_rpc_in_dir(&broker_dir, json!({
        "op": "execute", "workspaceRoot": ws_a.display().to_string(),
        "args": {"action": "eval", "expression": "document.title"}
    }), Duration::from_secs(3)).unwrap();
    assert_eq!(r1["ok"], json!(true), "Client A eval ok: {r1}");
    assert_eq!(r1["result"]["result"], json!("ok-from-persistent-cdp"));
    assert_eq!(r1["result"]["broker"]["persistenceScope"], json!("cross_process_broker"));

    // 3. Independent Client B (workspace B) reuses EXACT SAME WebSocket with ZERO second Chrome dial!
    let r2 = broker_rpc_in_dir(&broker_dir, json!({
        "op": "execute", "workspaceRoot": ws_b.display().to_string(),
        "args": {"action": "status"}
    }), Duration::from_secs(3)).unwrap();
    assert_eq!(r2["ok"], json!(true), "Client B status ok: {r2}");
    assert_eq!(r2["result"]["backend"], json!("chrome_cdp"));
    assert_eq!(accepts.load(Ordering::Acquire), 1, "MUST NEVER trigger a second Chrome connection across clients/workspaces");

    let _ = stop_broker_in_dir(&broker_dir);
    stop_chrome.store(true, Ordering::Release);
    let _ = daemon_h.join();
    let _ = chrome_h.join();
    let _ = std::fs::remove_dir_all(&broker_dir);
    let _ = std::fs::remove_dir_all(&ws_a);
    let _ = std::fs::remove_dir_all(&ws_b);
}

#[test]
fn background_approval_keeper_catches_late_allow_click_with_zero_duplicate_modals() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let dir = temp_test_dir("keeper");
    let accepts = Arc::new(AtomicUsize::new(0));
    let stop_chrome = Arc::new(AtomicBool::new(false));
    // Simulate user taking 650ms to click "Allow" while auto caller only waits 200ms!
    let (port, chrome_h) = spawn_mock_chrome_cdp(Duration::from_millis(650), Arc::clone(&accepts), Arc::clone(&stop_chrome));
    let info = CdpDiscoveryInfo {
        ws_url: format!("ws://127.0.0.1:{port}/devtools/browser/late-click"),
        source: "test:devtools_active_port",
        requires_modal_approval: true,
    };

    std::env::set_var("HEAV3NS_CDP_AUTO_WAIT_MS", "200");
    std::env::set_var("HEAV3NS_CDP_APPROVAL_KEEPER_MS", "3000");
    let bridge = Arc::new(ChromeCdpBrowserBridge::new_with_keeper_for_test(&dir));

    // Caller 1 (auto) degrades cleanly at ~200ms WITHOUT closing Chrome's pending modal socket!
    let t0 = Instant::now();
    let first = bridge.ensure_connected_with_info_split(&info, false, false, false, 5_000, None);
    let elapsed1 = t0.elapsed();
    let err1 = first.unwrap_err();
    assert!(err1.contains("CHROME_CDP_APPROVAL_KEEPER_ACTIVE"), "expected keeper active, got: {err1}");
    assert!(elapsed1 < Duration::from_millis(550), "auto caller must not stall for keeper duration: {elapsed1:?}");

    // Concurrent Caller 2 coalesces onto the SAME keeper — ZERO second TCP dial to Chrome!
    let second = bridge.ensure_connected_with_info_split(&info, true, false, false, 2_000, None);
    assert!(second.is_ok(), "user late click at 650ms must auto-upgrade session cleanly: {second:?}");
    assert_eq!(accepts.load(Ordering::Acquire), 1, "EXACTLY 1 Chrome modal connection across late-click upgrade");

    // Subsequent eval runs over live persistent CDP immediately!
    let eval = bridge.execute_browser(&json!({"action": "eval", "expression": "1+1"}), None).unwrap();
    assert_eq!(eval["backend"], json!("chrome_cdp"));
    assert_eq!(eval["result"], json!("ok-from-persistent-cdp"));

    std::env::remove_var("HEAV3NS_CDP_AUTO_WAIT_MS");
    std::env::remove_var("HEAV3NS_CDP_APPROVAL_KEEPER_MS");
    let _ = bridge.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop_chrome.store(true, Ordering::Release);
    let _ = chrome_h.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn durable_hardlock_persists_on_disk_across_restarts_and_preempts_keeper() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let dir = temp_test_dir("durable_lock");
    hydrate_cdp_gate_from_dir(&dir);

    let bridge = ChromeCdpBrowserBridge::new(&dir);
    let _ = bridge.execute_browser(&json!({"action": "lock_cdp", "reason": "operator freeze"}), None).unwrap();
    assert!(dir.join("cdp_gate_state.json").is_file(), "hardlock persisted to disk");

    // Simulate full process/broker restart: reset RAM gate, then re-hydrate from disk!
    reset_cdp_gate_for_tests();
    hydrate_cdp_gate_from_dir(&dir);
    let blocked = bridge.execute_browser(&json!({"action": "connect_cdp", "force": true}), None).unwrap_err();
    assert!(blocked.contains("CHROME_CDP_HARD_LOCKED"), "persisted hardlock must survive restart: {blocked}");

    // Explicit unlock clears disk-persisted hardlock cleanly
    let _ = bridge.execute_browser(&json!({"action": "unlock_cdp"}), None).unwrap();
    reset_cdp_gate_for_tests();
    hydrate_cdp_gate_from_dir(&dir);
    assert_eq!(bridge.probe_status()["hardLocked"], json!(false));

    reset_cdp_gate_for_tests();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_eight_caller_storm_coalesces_to_single_chrome_dial_with_zero_duplicate_modals() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let dir = temp_test_dir("storm8");
    let accepts = Arc::new(AtomicUsize::new(0));
    let stop_chrome = Arc::new(AtomicBool::new(false));
    let (port, chrome_h) = spawn_mock_chrome_cdp(Duration::from_millis(350), Arc::clone(&accepts), Arc::clone(&stop_chrome));
    let info = Arc::new(CdpDiscoveryInfo {
        ws_url: format!("ws://127.0.0.1:{port}/devtools/browser/storm8"),
        source: "test:devtools_active_port",
        requires_modal_approval: true,
    });
    std::env::set_var("HEAV3NS_CDP_APPROVAL_KEEPER_MS", "3000");
    let bridge = Arc::new(ChromeCdpBrowserBridge::new_with_keeper_for_test(&dir));

    let barrier = Arc::new(std::sync::Barrier::new(8));
    let mut handles = Vec::new();
    for _ in 0..8 {
        let b = Arc::clone(&bridge);
        let i = Arc::clone(&info);
        let bar = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            bar.wait();
            b.ensure_connected_with_info_split(&i, true, false, false, 2_500, None)
        }));
    }
    for h in handles {
        let res = h.join().expect("join storm thread");
        assert!(res.is_ok(), "all 8 coalesced callers must succeed once Allow is clicked: {res:?}");
    }
    assert_eq!(accepts.load(Ordering::Acquire), 1, "8 simultaneous callers MUST produce EXACTLY 1 Chrome modal connection");

    std::env::remove_var("HEAV3NS_CDP_APPROVAL_KEEPER_MS");
    let _ = bridge.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop_chrome.store(true, Ordering::Release);
    let _ = chrome_h.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stale_persisted_chrome_denied_on_disk_retires_on_broker_hydration_and_allows_reconnect() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let dir = temp_test_dir("stale_denied");
    let stale_ms = crate::plumbing::hash_and_math::now_ms().saturating_sub(400_000);
    let stale_json = json!({
        "schema_version": 1,
        "hard_lock": "chrome_denied",
        "cooldown_until_ms": stale_ms.saturating_add(300_000),
        "last_failure_kind": "denied",
        "last_error": "CDP WebSocket upgrade rejected: 'HTTP/1.1 403 Forbidden'",
        "prompt_attempts": 4,
        "auto_attempts_used": 1,
        "endpoint_failed_dials": 1,
        "window_failure_timestamps_ms": [stale_ms],
        "last_ws_url": "ws://127.0.0.1:9222/devtools/browser/stale-uuid",
        "ever_connected": true,
        "updated_at_ms": stale_ms
    });
    std::fs::write(dir.join("cdp_gate_state.json"), stale_json.to_string()).unwrap();

    hydrate_cdp_gate_from_dir(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    let snap = bridge.probe_status();
    assert_eq!(snap["hardLocked"], json!(false), "expired chrome_denied must retire on hydration: {snap}");
    assert_eq!(snap["approvalGate"]["remainingAutoAttempts"], json!(0), "silent auto-attach stays capped");

    let accepts = Arc::new(AtomicUsize::new(0));
    let stop_chrome = Arc::new(AtomicBool::new(false));
    let (port, chrome_h) = spawn_mock_chrome_cdp(Duration::ZERO, Arc::clone(&accepts), Arc::clone(&stop_chrome));
    let info = CdpDiscoveryInfo {
        ws_url: format!("ws://127.0.0.1:{port}/devtools/browser/stale-uuid"),
        source: "test:devtools_active_port",
        requires_modal_approval: true,
    };
    bridge
        .ensure_connected_with_info_split(&info, true, true, false, 3_000, None)
        .expect("explicit connect_cdp(force=true) must succeed after expired chrome_denied retired");
    assert_eq!(accepts.load(Ordering::Acquire), 1);

    let _ = bridge.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop_chrome.store(true, Ordering::Release);
    let _ = chrome_h.join();
    reset_cdp_gate_for_tests();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn semver_broker_recycle_never_downgrades_newer_or_busy_or_live_session_broker() {
    assert_eq!(parse_semver_tuple("1.1.42"), (1, 1, 42));
    assert_eq!(parse_semver_tuple("1.1.39-rc1"), (1, 1, 39));
    // Older binary (1.1.39) MUST NEVER downgrade-kill a newer broker (1.1.42)!
    assert!(!should_recycle_broker_version("1.1.42", "1.1.39", false, 0));
    assert!(!should_recycle_broker_version("1.1.42", "1.1.42", false, 0));
    // Newer binary MUST NEVER kill a broker holding a live Chrome socket or active RPC!
    assert!(!should_recycle_broker_version("1.1.39", "1.1.42", true, 0));
    assert!(!should_recycle_broker_version("1.1.39", "1.1.42", false, 1));
    // Idle disconnected older broker with 0 active clients recycles cleanly.
    assert!(should_recycle_broker_version("1.1.39", "1.1.42", false, 0));
}

#[test]
fn broker_ping_is_lock_free_under_busy_cdp_rpc_and_old_teardown_preserves_rebound_socket() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let broker_dir = temp_test_dir("ping_lockfree");
    let ws_a = temp_test_dir("lf_wsa");
    let accepts = Arc::new(AtomicUsize::new(0));
    let stop_chrome = Arc::new(AtomicBool::new(false));
    let (port, chrome_h) = spawn_mock_chrome_cdp(Duration::ZERO, Arc::clone(&accepts), Arc::clone(&stop_chrome));
    let ws_url = format!("ws://127.0.0.1:{port}/devtools/browser/lockfree");

    let shared_sock = Arc::new(SharedCdpSocket::new());
    let pre_bridge = ChromeCdpBrowserBridge::with_broker_socket(&ws_a, Arc::clone(&shared_sock));
    pre_bridge.connect_direct_ws_for_test(&ws_url).expect("single initial connect");

    let ready = Arc::new(AtomicBool::new(false));
    let (ready_c, bdir_c, sock_c) = (Arc::clone(&ready), broker_dir.clone(), Arc::clone(&shared_sock));
    let daemon_h = std::thread::spawn(move || {
        let _ = run_cdp_broker_daemon_in_dir(&bdir_c, sock_c, Some(ready_c));
    });
    let wait_until = Instant::now() + Duration::from_secs(2);
    while !ready.load(Ordering::Acquire) && Instant::now() < wait_until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(ready.load(Ordering::Acquire));

    // Simulate 5 independent sequential MCP turns across distinct workspaces — ZERO second Chrome dial!
    for i in 0..5 {
        let r = broker_rpc_in_dir(&broker_dir, json!({
            "op": "execute",
            "workspaceRoot": format!("{}/turn-{i}", ws_a.display()),
            "args": {"action": "eval", "expression": "document.title"}
        }), Duration::from_secs(3)).expect("sequential turn rpc");
        assert_eq!(r["ok"], json!(true));
    }
    assert_eq!(accepts.load(Ordering::Acquire), 1, "5 sequential turns MUST reuse 1 approved Chrome socket");

    // Hold BOTH `conn` and `session_pool` mutexes (simulating a heavy mid-flight CDP call) and
    // verify `op: "ping"` still answers lock-free in <200ms!
    let _conn_hold = shared_sock.conn.lock().unwrap();
    let _pool_hold = shared_sock.session_pool.lock().unwrap();
    let t_ping = Instant::now();
    let ping = broker_rpc_in_dir(&broker_dir, json!({"op": "ping"}), Duration::from_millis(500)).expect("lock-free ping");
    assert_eq!(ping["ok"], json!(true));
    assert_eq!(ping["cdpWebSocketOpen"], json!(true));
    assert!(t_ping.elapsed() < Duration::from_millis(250), "ping must never stall behind CDP mutexes: {:?}", t_ping.elapsed());
    drop(_pool_hold);
    drop(_conn_hold);

    // Owner-checked socket cleanup: if a newer broker PID already owns `cdp_broker.json`,
    // shutting down the old broker MUST NOT unlink `cdp_broker.sock`!
    let mut meta = read_broker_meta(&broker_dir).expect("meta");
    let sock_path = PathBuf::from(&meta.socket_path);
    let mut foreign_meta = meta.clone();
    foreign_meta.pid = meta.pid.saturating_add(99_999);
    std::fs::write(broker_dir.join("cdp_broker.json"), serde_json::to_vec(&foreign_meta).unwrap()).unwrap();
    let _ = broker_rpc_with_meta(&meta, json!({"op": "shutdown"}), Duration::from_secs(2));
    let _ = daemon_h.join();
    assert!(sock_path.exists(), "exiting old broker MUST NOT unlink socket owned by newer broker PID");
    meta.pid = std::process::id();
    let _ = std::fs::remove_file(&sock_path);
    stop_chrome.store(true, Ordering::Release);
    let _ = chrome_h.join();
    let _ = std::fs::remove_dir_all(&broker_dir);
    let _ = std::fs::remove_dir_all(&ws_a);
}

#[test]
fn coalesced_auto_callers_degrade_fast_and_for_workspace_shares_live_cdp_socket() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let dir_a = temp_test_dir("coal_a");
    let dir_b = temp_test_dir("coal_b");
    let file_b = dir_b.join("listing-photo.jpg");
    std::fs::write(&file_b, b"fake-jpeg").unwrap();

    let accepts = Arc::new(AtomicUsize::new(0));
    let stop_chrome = Arc::new(AtomicBool::new(false));
    let (port, chrome_h) = spawn_mock_chrome_cdp(Duration::from_millis(900), Arc::clone(&accepts), Arc::clone(&stop_chrome));
    let info = CdpDiscoveryInfo {
        ws_url: format!("ws://127.0.0.1:{port}/devtools/browser/fast-coalesce"),
        source: "test:devtools_active_port",
        requires_modal_approval: true,
    };

    std::env::set_var("HEAV3NS_CDP_AUTO_WAIT_MS", "2000");
    std::env::set_var("HEAV3NS_CDP_APPROVAL_KEEPER_MS", "3000");
    let bridge_a = Arc::new(ChromeCdpBrowserBridge::new_with_keeper_for_test(&dir_a));
    // Rebound workspace B shares the exact same underlying SharedCdpSocket!
    let bridge_b = bridge_a.for_workspace(&dir_b).expect("for_workspace supported");

    // Start keeper in background via explicit caller, then fire a non-explicit caller that joins
    // the already-active keeper: it MUST degrade swiftly (<=250ms slice) instead of stalling 2000ms!
    let ba_c = Arc::clone(&bridge_a);
    let info_c = info.clone();
    let explicit_h = std::thread::spawn(move || ba_c.ensure_connected_with_info_split(&info_c, true, false, false, 2_500, None));
    std::thread::sleep(Duration::from_millis(80));

    let t_join = Instant::now();
    let join_err = bridge_a.ensure_connected_with_info_split(&info, false, false, false, 2_000, None).unwrap_err();
    let join_elapsed = t_join.elapsed();
    assert!(join_err.contains("CHROME_CDP_APPROVAL_KEEPER_ACTIVE"), "got: {join_err}");
    assert!(join_elapsed < Duration::from_millis(650), "joined non-explicit caller must degrade in <=250ms slice, took {join_elapsed:?}");

    explicit_h.join().expect("explicit join").expect("late allow click upgrades socket");
    assert_eq!(accepts.load(Ordering::Acquire), 1, "still exactly 1 Chrome dial");

    // Workspace B immediately sees the live connected socket AND permits upload_file inside dir_b!
    let eval_b = bridge_b.execute_browser(&json!({"action": "eval", "expression": "1+1"}), None).expect("bridge_b shares socket");
    assert_eq!(eval_b["backend"], json!("chrome_cdp"));
    assert!(bridge_a.validate_upload_path(&file_b.to_string_lossy()).is_err(), "dir_a rejects dir_b file");
    let rebound = ChromeCdpBrowserBridge::with_broker_socket(&dir_b, Arc::new(SharedCdpSocket::new()));
    assert!(rebound.validate_upload_path(&file_b.to_string_lossy()).is_ok(), "rebound dir_b allows dir_b file");

    std::env::remove_var("HEAV3NS_CDP_AUTO_WAIT_MS");
    std::env::remove_var("HEAV3NS_CDP_APPROVAL_KEEPER_MS");
    let _ = bridge_a.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop_chrome.store(true, Ordering::Release);
    let _ = chrome_h.join();
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}

#[test]
fn tier2_file_picker_guard_and_require_cdp_prevent_blocking_finder_sheets() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    // Upload trigger detection
    assert!(is_tier2_file_picker_trigger("button", "Upload"));
    assert!(is_tier2_file_picker_trigger("button", "Add a file"));
    assert!(is_tier2_file_picker_trigger("button", "Add photos"));
    assert!(is_tier2_file_picker_trigger("button", "Choose file"));
    assert!(!is_tier2_file_picker_trigger("button", "Save draft"));
    assert!(!is_tier2_file_picker_trigger("button", "Apply"));
    assert!(!is_tier2_file_picker_trigger("textbox", "Upload"));

    // While CDP approval is pending, BOTH `upload_file` and clicking `"Upload"` fail closed!
    let up_err = guard_tier2_file_picker_when_cdp_pending("upload_file", "file", "", &json!({}), true).unwrap_err();
    assert!(up_err.contains("CHROME_CDP_REQUIRED_FOR_UPLOAD"), "got: {up_err}");
    let click_err = guard_tier2_file_picker_when_cdp_pending("click", "button", "Upload", &json!({}), true).unwrap_err();
    assert!(click_err.contains("CHROME_CDP_REQUIRED_FOR_UPLOAD"), "got: {click_err}");
    // Non-upload buttons remain allowed, and explicit opt-in or non-pending CDP remains allowed.
    assert!(guard_tier2_file_picker_when_cdp_pending("click", "button", "Save draft", &json!({}), true).is_ok());
    assert!(guard_tier2_file_picker_when_cdp_pending("upload_file", "file", "", &json!({"allow_native_file_dialog": true}), true).is_ok());
    assert!(guard_tier2_file_picker_when_cdp_pending("upload_file", "file", "", &json!({}), false).is_ok());

    // `require_cdp: true` fails fast instead of silently degrading to Tier-2 when locked!
    let dir = temp_test_dir("require_cdp");
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    let _ = bridge.execute_browser(&json!({"action": "lock_cdp", "reason": "test"}), None).unwrap();
    let req_err = bridge.execute_browser(&json!({"action": "snapshot", "require_cdp": true}), None).unwrap_err();
    assert!(
        req_err.contains("CHROME_CDP_HARD_LOCKED") || req_err.contains("CHROME_CDP_UNAVAILABLE"),
        "require_cdp must refuse Tier-2 fallback, got: {req_err}"
    );
    let _ = bridge.execute_browser(&json!({"action": "unlock_cdp"}), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn single_liveness_probe_timeout_preserves_approved_devtools_active_port_socket() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind silent mock chrome");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let key = req.lines().find_map(|l| l.strip_prefix("Sec-WebSocket-Key:")).unwrap_or("").trim();
            let accept = compute_ws_accept(key);
            let resp = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
            let _ = s.write_all(resp.as_bytes());
            let _ = s.flush();
            // Hold TCP socket open without answering Browser.getVersion (simulates busy Chrome modal)!
            while !stop_c.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    });

    let ws_url = format!("ws://127.0.0.1:{port}/devtools/browser/busy-modal");
    let mut conn = CdpConnection::connect_cancellable(
        &ws_url,
        CdpEndpointKind::DevToolsActivePort,
        3_000,
        None,
        || false,
    )
    .expect("connect DevToolsActivePort mock");
    assert_eq!(conn.probe_liveness_detailed(), CdpLivenessProbe::TimedOut);

    stop.store(true, Ordering::Release);
    let _ = srv.join();
    assert!(matches!(conn.probe_liveness_detailed(), CdpLivenessProbe::Dead(_)));
}
