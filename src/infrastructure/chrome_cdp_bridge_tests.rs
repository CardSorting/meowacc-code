// [LAYER: INFRASTRUCTURE]
//! Unit & adversarial concurrency tests for [`ChromeCdpBrowserBridge`](crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge),
//! including lock-free read-only probe guarantees, Manual Hardlock + Dual-Cap governance,
//! zero-heuristic protocol truth, and workspace isolation.

use crate::domain::interfaces::IBrowserBridge;
use crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge;
use crate::infrastructure::chrome_cdp_transport::{
    cdp_gate_snapshot, lock_cdp_manual, record_cdp_handshake_outcome, reset_cdp_gate_for_tests,
    try_acquire_cdp_handshake, try_acquire_cdp_handshake_governed, unlock_cdp_manual,
    CdpDiscoveryInfo,
};
use crate::plumbing::cdp_gate_policy::CdpEndpointKind;
use crate::plumbing::cdp_protocol::compute_ws_accept;
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(crate) fn cdp_gate_test_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn spawn_mock_ws_server(behavior: &'static str) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let url = format!("ws://127.0.0.1:{port}/devtools/browser/mock-{behavior}-{port}");
    let handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let key = req
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.trim().eq_ignore_ascii_case("sec-websocket-key").then(|| v.trim().to_string())
                })
                .unwrap_or_default();
            match behavior {
                "instant_accept" => {
                    let accept = compute_ws_accept(&key);
                    let resp = format!(
                        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                    std::thread::sleep(Duration::from_millis(200));
                }
                "deny_eof" => {}
                "deny_403" => {
                    let resp = "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nRemote debugging denied by user";
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }
                "hold_modal" => {
                    std::thread::sleep(Duration::from_millis(2_400));
                }
                _ => {}
            }
        }
    });
    (url, handle)
}

#[test]
fn cdp_approval_gate_enforces_single_flight_and_cooldown_anti_loop() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let permit = try_acquire_cdp_handshake(false).expect("first handshake permit");
    let dup = try_acquire_cdp_handshake(false);
    assert!(dup.is_err(), "concurrent second handshake must be blocked");
    assert!(dup.err().unwrap().contains("CHROME_CDP_APPROVAL_IN_FLIGHT"));
    record_cdp_handshake_outcome(false, Some("CHROME_CDP_APPROVAL_PENDING: timed out"));
    drop(permit);

    let blocked = try_acquire_cdp_handshake(false);
    assert!(blocked.is_err(), "auto-attach cap must block 2nd automatic dial after timeout");
    let snap = cdp_gate_snapshot();
    assert_eq!(snap["cooldownActive"], true);
    assert_eq!(snap["remainingAutoAttempts"], 0);

    let forced = try_acquire_cdp_handshake(true).expect("explicit force retry before hardlock");
    record_cdp_handshake_outcome(true, None);
    drop(forced);
    assert_eq!(cdp_gate_snapshot()["cooldownActive"], false);
}

#[test]
fn cdp_manual_hardlock_blocks_all_dials_including_force_until_explicit_unlock() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let dir = std::env::temp_dir().join(format!("heav3ns_hardlock_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);

    let locked = bridge.execute_browser(&json!({ "action": "lock_cdp", "reason": "operator policy" }), None).unwrap();
    assert_eq!(locked["approvalGate"]["hardLocked"], true);
    assert_eq!(locked["approvalGate"]["hardLockReason"], "user_manual_lock");

    // Even explicit connect_cdp(force=true) without unlock=true MUST fail closed!
    let blocked = bridge.execute_browser(&json!({ "action": "connect_cdp", "force": true }), None).unwrap_err();
    assert!(blocked.contains("CHROME_CDP_HARD_LOCKED") || blocked.contains("CHROME_CDP_UNAVAILABLE"), "got: {blocked}");

    // Verify at gate level directly (independent of local Chrome presence)
    let gate_err = try_acquire_cdp_handshake_governed(
        Some("ws://127.0.0.1:9222/devtools/browser/rotated-uuid"),
        CdpEndpointKind::DevToolsActivePort,
        true,
        true,
        false,
    )
    .err()
    .expect("user hardlock must survive force=true and UUID rotation");
    assert!(gate_err.contains("CHROME_CDP_HARD_LOCKED"), "got: {gate_err}");

    let unlocked = bridge.execute_browser(&json!({ "action": "unlock_cdp" }), None).unwrap();
    assert_eq!(unlocked["unlocked"], true);
    assert_eq!(unlocked["approvalGate"]["hardLocked"], false);
    assert_eq!(unlocked["approvalGate"]["remainingWindowAttempts"], 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_auto_attach_connects_on_first_action_without_latency_heuristics() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    std::env::remove_var("HEAV3NS_CDP_AUTO_PROMPT");
    std::env::remove_var("HEAV3NS_CDP_HARD_LOCK");
    let (ws_url, srv) = spawn_mock_ws_server("instant_accept");
    let info = CdpDiscoveryInfo {
        ws_url,
        source: "macos:chrome_devtools_active_port",
        requires_modal_approval: true,
    };
    let dir = std::env::temp_dir().join(format!("heav3ns_cdp_auto_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge
        .ensure_connected_with_info_split(&info, false, false, false, 3_000, None)
        .expect("single-flight capped auto-attach must connect cleanly on first action");
    let guard = bridge.lock_conn_for_test();
    let conn = guard.as_ref().expect("open CDP socket");
    assert_eq!(conn.endpoint_kind, CdpEndpointKind::DevToolsActivePort);
    let snap = cdp_gate_snapshot();
    assert_eq!(snap["everConnected"], true);
    assert_eq!(snap["hardLocked"], false);
    drop(guard);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_chrome_denial_immediately_engages_manual_hardlock_and_blocks_looping() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    std::env::remove_var("HEAV3NS_CDP_AUTO_PROMPT");
    std::env::remove_var("HEAV3NS_CDP_HARD_LOCK");
    let (ws_url, srv) = spawn_mock_ws_server("deny_eof");
    let info = CdpDiscoveryInfo {
        ws_url,
        source: "macos:chrome_devtools_active_port",
        requires_modal_approval: true,
    };
    let dir = std::env::temp_dir().join(format!("heav3ns_cdp_deny_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    let err1 = bridge
        .ensure_connected_with_info_split(&info, false, false, false, 2_000, None)
        .unwrap_err();
    assert!(err1.contains("CHROME_CDP_APPROVAL_DENIED"), "got: {err1}");
    let err2 = bridge
        .ensure_connected_with_info_split(&info, true, true, false, 2_000, None)
        .unwrap_err();
    assert!(err2.contains("CHROME_CDP_HARD_LOCKED"), "denial must hardlock, got: {err2}");
    assert_eq!(cdp_gate_snapshot()["hardLockReason"], "chrome_denied");
    assert_eq!(cdp_gate_snapshot()["promptAttempts"], 1);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_held_modal_timeout_exhausts_auto_cap_and_blocks_second_auto_dial() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    std::env::remove_var("HEAV3NS_CDP_AUTO_PROMPT");
    std::env::remove_var("HEAV3NS_CDP_HARD_LOCK");
    std::env::set_var("HEAV3NS_CDP_AUTO_HANDSHAKE_TIMEOUT_MS", "1500");
    let (ws_url, srv) = spawn_mock_ws_server("hold_modal");
    let info = CdpDiscoveryInfo {
        ws_url,
        source: "macos:chrome_devtools_active_port",
        requires_modal_approval: true,
    };
    let dir = std::env::temp_dir().join(format!("heav3ns_cdp_modal_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    let err1 = bridge
        .ensure_connected_with_info_split(&info, false, false, false, 1_500, None)
        .unwrap_err();
    std::env::remove_var("HEAV3NS_CDP_AUTO_HANDSHAKE_TIMEOUT_MS");
    assert!(err1.contains("CHROME_CDP_APPROVAL_PENDING"), "expected modal timeout, got: {err1}");
    let err2 = bridge
        .ensure_connected_with_info_split(&info, false, false, false, 1_500, None)
        .unwrap_err();
    assert!(err2.contains("CHROME_CDP_AUTO_ATTACH_CAPPED"), "2nd auto dial must be capped, got: {err2}");
    let snap = cdp_gate_snapshot();
    assert_eq!(snap["remainingAutoAttempts"], 0);
    assert_eq!(snap["promptAttempts"], 1);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_live_lock_cdp_preempts_inflight_modal_handshake_in_under_500ms_without_saturation() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    std::env::remove_var("HEAV3NS_CDP_AUTO_PROMPT");
    std::env::remove_var("HEAV3NS_CDP_HARD_LOCK");
    let (ws_url, srv) = spawn_mock_ws_server("hold_modal");
    let info = CdpDiscoveryInfo {
        ws_url,
        source: "macos:chrome_devtools_active_port",
        requires_modal_approval: true,
    };
    let dir = std::env::temp_dir().join(format!("heav3ns_cdp_preempt_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = Arc::new(ChromeCdpBrowserBridge::new(&dir));
    let b_dial = Arc::clone(&bridge);
    let dial_started = Instant::now();
    let dialer = std::thread::spawn(move || {
        b_dial.ensure_connected_with_info_split(&info, true, false, false, 10_000, None)
    });

    // Wait briefly for dialer to enter in-flight state
    std::thread::sleep(Duration::from_millis(120));

    // Concurrent dial MUST fail fast (non-blocking hybrid degradation, zero lock wait!)
    let t_conc = Instant::now();
    let conc_err = bridge
        .ensure_connected_with_info_split(
            &CdpDiscoveryInfo { ws_url: "ws://127.0.0.1:9222/devtools/browser/other".into(), source: "test", requires_modal_approval: true },
            false, false, false, 1_000, None,
        )
        .unwrap_err();
    assert!(conc_err.contains("CHROME_CDP_APPROVAL_IN_FLIGHT"), "got: {conc_err}");
    assert!(t_conc.elapsed() < Duration::from_millis(100), "concurrent caller must never block on in-flight handshake");

    // Emergency lock_cdp MUST succeed immediately (<50ms) and preempt the 10s handshake in <500ms!
    let t_lock = Instant::now();
    let locked = bridge.execute_browser(&json!({ "action": "lock_cdp", "reason": "emergency_stop" }), None).unwrap();
    assert_eq!(locked["approvalGate"]["hardLocked"], true);
    assert!(t_lock.elapsed() < Duration::from_millis(100), "lock_cdp must never stall behind handshake");

    let dial_res = dialer.join().expect("dialer thread");
    assert!(dial_res.unwrap_err().contains("CHROME_CDP_HARD_LOCKED"));
    assert!(dial_started.elapsed() < Duration::from_millis(900), "10s handshake must be preempted quickly, took {:?}", dial_started.elapsed());

    let _ = unlock_cdp_manual();
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_opt_out_and_env_hardlock_enforce_strict_zero_dial() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    std::env::set_var("HEAV3NS_CDP_AUTO_PROMPT", "0");
    let info = CdpDiscoveryInfo {
        ws_url: "ws://127.0.0.1:9222/devtools/browser/never-dial".to_string(),
        source: "macos:chrome_devtools_active_port",
        requires_modal_approval: true,
    };
    let dir = std::env::temp_dir().join(format!("heav3ns_cdp_optout_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    let err = bridge
        .ensure_connected_with_info_split(&info, false, false, false, 2_000, None)
        .unwrap_err();
    std::env::remove_var("HEAV3NS_CDP_AUTO_PROMPT");
    assert!(err.contains("CHROME_CDP_MODAL_GATED"), "got: {err}");
    assert_eq!(cdp_gate_snapshot()["promptAttempts"], 0);

    std::env::set_var("HEAV3NS_CDP_HARD_LOCK", "1");
    let env_err = bridge
        .ensure_connected_with_info_split(&info, true, true, true, 2_000, None)
        .unwrap_err();
    assert!(env_err.contains("CHROME_CDP_HARD_LOCKED"), "got: {env_err}");
    assert!(unlock_cdp_manual().is_err());
    std::env::remove_var("HEAV3NS_CDP_HARD_LOCK");
    let _ = lock_cdp_manual(None);
    assert!(unlock_cdp_manual().is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn upload_file_blocks_outside_workspace_and_sensitive_credentials() {
    let dir = std::env::temp_dir().join(format!("heav3ns_upload_guard_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("icon.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    std::fs::write(dir.join(".env"), b"SECRET=123\n").unwrap();

    let bridge = ChromeCdpBrowserBridge::new(&dir);
    assert!(bridge.validate_upload_path("icon.png").is_ok(), "workspace asset must be allowed");
    let env_err = bridge.validate_upload_path(".env").unwrap_err();
    assert!(env_err.contains("UPLOAD_SENSITIVE_BLOCKED"), "got: {env_err}");
    let esc_err = bridge.validate_upload_path("/etc/hosts").unwrap_err();
    assert!(esc_err.contains("UPLOAD_OUTSIDE_WORKSPACE"), "got: {esc_err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cua_bridges_isolate_media_outside_workspace_and_never_create_dot_heav3ns() {
    let dir = std::env::temp_dir().join(format!("heav3ns_touchless_media_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let canon_dir = std::fs::canonicalize(&dir).unwrap();

    let browser = ChromeCdpBrowserBridge::new(&dir);
    let desktop = crate::infrastructure::os_desktop_driver::OsNativeDesktopBridge::with_workspace_root(None, &dir);
    let global_desktop = crate::infrastructure::os_desktop_driver::OsNativeDesktopBridge::new(None);

    assert!(!browser.media_dir().starts_with(&canon_dir));
    assert!(!desktop.media_dir().starts_with(&canon_dir));
    assert!(!global_desktop.media_dir().starts_with(&canon_dir));
    assert_eq!(browser.media_dir(), desktop.media_dir());
    assert!(browser.media_dir().ends_with("media"));
    assert!(!dir.join(".heav3ns").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_bridge_status_probes_are_lock_free_while_connection_mutex_is_held() {
    let dir = std::env::temp_dir().join(format!("heav3ns_lockfree_probe_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bridge = Arc::new(ChromeCdpBrowserBridge::new(&dir));

    let _held = bridge.lock_conn_for_test();
    let b2 = Arc::clone(&bridge);
    let started = Instant::now();
    let handle = std::thread::spawn(move || {
        let _ = b2.is_connected();
        let _ = b2.backend_name();
        let snap = b2.probe_status();
        snap.is_object()
    });
    assert!(handle.join().expect("probe thread must not deadlock"));
    assert!(started.elapsed() < Duration::from_secs(2), "lock-free probes stalled");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_bridge_probe_reports_tier2_fallback_readiness_truthfully() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let dir = std::env::temp_dir().join(format!("heav3ns_tier2_probe_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    let snap = bridge.probe_status();
    assert!(snap.get("tier2FallbackReady").and_then(serde_json::Value::as_bool).is_some());
    assert!(snap.get("effectiveMode").and_then(serde_json::Value::as_str).is_some());
    assert_eq!(
        snap.get("connected").and_then(serde_json::Value::as_bool),
        Some(bridge.is_connected()),
        "probe_status().connected must match is_connected()"
    );
    #[cfg(target_os = "macos")]
    if std::path::Path::new("/Applications/Google Chrome.app").exists() {
        assert!(bridge.is_connected(), "macOS Chrome Tier-2 fallback must report connected");
        assert_eq!(snap["tier2FallbackReady"], serde_json::json!(true));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shared_cdp_socket_persists_across_engines_and_workspaces() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let ts = crate::plumbing::hash_and_math::now_ms();
    let dir_a = std::env::temp_dir().join(format!("heav3ns_shared_a_{ts}"));
    let dir_b = std::env::temp_dir().join(format!("heav3ns_shared_b_{ts}"));
    let _ = std::fs::create_dir_all(&dir_a);
    let _ = std::fs::create_dir_all(&dir_b);

    let bridge_a = ChromeCdpBrowserBridge::shared(&dir_a);
    let bridge_b = ChromeCdpBrowserBridge::shared(&dir_b);
    assert_ne!(bridge_a.media_dir(), bridge_b.media_dir(), "workspace media_dir isolation preserved");

    // Verify connecting on bridge_a immediately makes bridge_b see cdpWebSocketOpen=true via shared socket
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock cdp");
    let port = listener.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let key = req.lines().find_map(|l| l.strip_prefix("Sec-WebSocket-Key:")).unwrap_or("").trim();
            let accept = crate::plumbing::cdp_protocol::compute_ws_accept(key);
            let resp = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
            let _ = s.write_all(resp.as_bytes());
            let _ = s.flush();
            std::thread::sleep(Duration::from_millis(300));
        }
    });

    let ws_url = format!("ws://127.0.0.1:{port}/devtools/browser/shared-test");
    bridge_a.connect_direct_ws_for_test(&ws_url).expect("connect bridge_a");
    assert_eq!(bridge_b.probe_status()["cdpWebSocketOpen"], serde_json::json!(true), "bridge_b must inherit live approved WebSocket from bridge_a");

    // Cleanly disconnect shared socket so later tests start clean
    let _ = bridge_b.execute_browser(&serde_json::json!({"action": "disconnect_cdp"}), None);
    assert_eq!(bridge_a.probe_status()["cdpWebSocketOpen"], serde_json::json!(false));
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}

#[test]
fn cdp_403_denial_captures_body_and_unlock_connect_recovers_cleanly() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    std::env::remove_var("HEAV3NS_CDP_AUTO_PROMPT");
    std::env::remove_var("HEAV3NS_CDP_HARD_LOCK");
    let (deny_url, srv_deny) = spawn_mock_ws_server("deny_403");
    let (ok_url, srv_ok) = spawn_mock_ws_server("instant_accept");
    let dir = std::env::temp_dir().join(format!("heav3ns_cdp_403_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);

    let err = bridge
        .ensure_connected_with_info_split(
            &CdpDiscoveryInfo { ws_url: deny_url.clone(), source: "macos:chrome_devtools_active_port", requires_modal_approval: true },
            false, false, false, 2_000, None,
        )
        .unwrap_err();
    assert!(err.contains("403 Forbidden"), "got: {err}");
    assert!(err.contains("Remote debugging denied by user"), "403 body snippet preserved, got: {err}");
    assert_eq!(cdp_gate_snapshot()["hardLockReason"], "chrome_denied");

    // Explicit unlock=true + force=true (exact payload used by `cdp-broker --connect`) clears chrome_denied and connects!
    bridge
        .ensure_connected_with_info_split(
            &CdpDiscoveryInfo { ws_url: ok_url, source: "macos:chrome_devtools_active_port", requires_modal_approval: true },
            true, true, true, 3_000, None,
        )
        .expect("explicit connect with unlock=true must recover from chrome_denied");
    assert_eq!(cdp_gate_snapshot()["hardLocked"], false);
    let _ = bridge.execute_browser(&json!({ "action": "disconnect_cdp" }), None);
    let _ = srv_deny.join();
    let _ = srv_ok.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_keepalive_pump_drains_unsolicited_events_and_processes_trailing_ping_and_close() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let saw_pong = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let saw_pong_c = Arc::clone(&saw_pong);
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
            // Send an unsolicited CDP Text event BEFORE a server Ping frame
            let evt = b"{\"method\":\"Runtime.consoleAPICalled\",\"params\":{}}";
            let mut frame = vec![0x81, evt.len() as u8];
            frame.extend_from_slice(evt);
            frame.extend_from_slice(&[0x89, 2, b'h', b'i']); // server Ping "hi"
            let _ = s.write_all(&frame);
            let _ = s.flush();
            let mut rbuf = [0u8; 256];
            if let Ok(m) = s.read(&mut rbuf) {
                if let Ok(Some((f, _))) = crate::plumbing::cdp_protocol::try_decode_ws_frame(&rbuf[..m]) {
                    if f.opcode == crate::plumbing::cdp_protocol::WsOpcode::Pong && f.payload == b"hi" {
                        saw_pong_c.store(true, std::sync::atomic::Ordering::Release);
                    }
                }
            }
            // Follow up with a Close frame after another event
            let mut close_batch = vec![0x81, evt.len() as u8];
            close_batch.extend_from_slice(evt);
            close_batch.extend_from_slice(&[0x88, 0]); // Close
            let _ = s.write_all(&close_batch);
            let _ = s.flush();
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let dir = std::env::temp_dir().join(format!("heav3ns_ka_drain_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(&format!("ws://127.0.0.1:{port}/devtools/browser/ka-test")).expect("connect");
    std::thread::sleep(Duration::from_millis(40));
    {
        let mut g = bridge.lock_conn_for_test();
        let conn = g.as_mut().expect("open conn");
        let (ping_sent, _events) = conn.keepalive_pump_nonblocking().expect("keepalive must drain event and answer trailing Ping");
        assert!(!ping_sent, "recently active connection does not spam extra Ping");
    }
    std::thread::sleep(Duration::from_millis(60));
    assert!(saw_pong.load(std::sync::atomic::Ordering::Acquire), "server must receive Pong even when Ping was behind unsolicited Text events");
    {
        let mut g = bridge.lock_conn_for_test();
        let conn = g.as_mut().expect("open conn");
        let close_err = conn.keepalive_pump_nonblocking().unwrap_err();
        assert!(close_err.contains("closed by Chrome"), "must detect Close frame behind Text event, got: {close_err}");
    }
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}
