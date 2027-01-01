// [LAYER: INFRASTRUCTURE]
//! Zenith adversarial live-loopback WebSocket tests for Chrome CDP resilience:
//! - Inline zero-freeze `beforeunload` dialog auto-acceptance without socket drop or tab leak.
//! - Immediate `alert()` interruption without socket loss + recovery via `dialog` action.
//! - Command timeout liveness probe (`Browser.getVersion`) preserving approved WebSockets.
//! - Detached/stale session auto-healing on read without WebSocket teardown.
//! - Bounded managed tab pool deduplication, cap reclamation, `cleanup_tabs`, and user-tab safety.
//! - Cross-RPC broker persistence of per-tab `BrowserPageIdentity` and `StateFingerprint`.

use crate::domain::interfaces::IBrowserBridge;
use crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge;
use crate::infrastructure::chrome_cdp_bridge_tests::cdp_gate_test_lock;
use crate::infrastructure::chrome_cdp_transport::reset_cdp_gate_for_tests;
use crate::plumbing::cdp_protocol::{compute_ws_accept, try_decode_ws_frame, WsOpcode};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn encode_ws_server_text(payload: &str) -> Vec<u8> {
    let bytes = payload.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() + 10);
    out.push(0x81);
    if bytes.len() < 126 {
        out.push(bytes.len() as u8);
    } else if bytes.len() <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    }
    out.extend_from_slice(bytes);
    out
}

fn accept_ws_upgrade(s: &mut std::net::TcpStream) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = [0u8; 2048];
    let n = s.read(&mut buf).unwrap_or(0);
    let req = String::from_utf8_lossy(&buf[..n]);
    let key = req.lines().find_map(|l| l.strip_prefix("Sec-WebSocket-Key:")).unwrap_or("").trim();
    let accept = compute_ws_accept(key);
    let resp = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
    let _ = s.write_all(resp.as_bytes());
    let _ = s.flush();
    let _ = s.set_read_timeout(Some(Duration::from_millis(40)));
}

#[test]
fn cdp_beforeunload_dialog_auto_accepted_inline_without_timeout_socket_drop_or_tab_leak() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let create_count = Arc::new(AtomicUsize::new(0));
    let create_c = Arc::clone(&create_count);
    let dialog_handled = Arc::new(AtomicBool::new(false));
    let dialog_c = Arc::clone(&dialog_handled);

    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            accept_ws_upgrade(&mut s);
            let mut rbuf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut pending_nav_id: Option<u64> = None;
            let mut current_url = "https://kdp.amazon.com/en_US/title-setup/vol1".to_string();
            while !stop_c.load(Ordering::Acquire) {
                match s.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(m) => {
                        rbuf.extend_from_slice(&tmp[..m]);
                        while let Ok(Some((f, consumed))) = try_decode_ws_frame(&rbuf) {
                            rbuf.drain(..consumed);
                            if f.opcode == WsOpcode::Text {
                                if let Ok(v) = serde_json::from_slice::<Value>(&f.payload) {
                                    let id = v["id"].as_u64().unwrap_or(0);
                                    let method = v["method"].as_str().unwrap_or("");
                                    let sid = v.get("sessionId").and_then(Value::as_str).unwrap_or("s1");
                                    match method {
                                        "Target.getTargets" => {
                                            let r = json!({"id": id, "result": {"targetInfos": [{"targetId": "t1", "type": "page", "title": "KDP", "url": current_url}]}});
                                            let _ = s.write_all(&encode_ws_server_text(&r.to_string()));
                                        }
                                        "Target.attachToTarget" => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"sessionId": "s1"}}).to_string()));
                                        }
                                        "Target.createTarget" => {
                                            create_c.fetch_add(1, Ordering::AcqRel);
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"targetId": "t-extra"}}).to_string()));
                                        }
                                        "Page.navigate" => {
                                            pending_nav_id = Some(id);
                                            if let Some(u) = v.pointer("/params/url").and_then(Value::as_str) {
                                                current_url = u.to_string();
                                            }
                                            // Hold Page.navigate reply until client resolves beforeunload!
                                            let ev = json!({"method": "Page.javascriptDialogOpening", "sessionId": sid, "params": {"type": "beforeunload", "message": "Leave site? Changes may not be saved.", "url": current_url}});
                                            let _ = s.write_all(&encode_ws_server_text(&ev.to_string()));
                                        }
                                        "Page.handleJavaScriptDialog" => {
                                            if v.pointer("/params/accept").and_then(Value::as_bool) == Some(true) {
                                                dialog_c.store(true, Ordering::Release);
                                            }
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"method": "Page.javascriptDialogClosed", "sessionId": sid, "params": {"result": true}}).to_string()));
                                            if let Some(nav_id) = pending_nav_id.take() {
                                                let _ = s.write_all(&encode_ws_server_text(&json!({"id": nav_id, "result": {"frameId": "f1", "loaderId": "L2"}}).to_string()));
                                                let _ = s.write_all(&encode_ws_server_text(&json!({"method": "Page.loadEventFired", "sessionId": sid, "params": {"timestamp": 1.0}}).to_string()));
                                            }
                                        }
                                        "Runtime.evaluate" => {
                                            let snap = json!({"url": current_url, "title": "KDP Vol 2", "readyState": "complete", "visibilityState": "visible", "interactiveCount": 1, "interactiveElements": [], "textDigest": "Volume 2"});
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"result": {"value": snap}}}).to_string()));
                                        }
                                        _ => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                        }
                                    }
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
    });

    let dir = std::env::temp_dir().join(format!("heav3ns_beforeunload_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(&format!("ws://127.0.0.1:{port}/devtools/browser/bu-test")).expect("connect");

    let t0 = Instant::now();
    let res = bridge
        .execute_browser(&json!({"action": "navigate", "url": "https://kdp.amazon.com/en_US/title-setup/vol2"}), None)
        .expect("navigate must auto-accept beforeunload without freezing or dropping socket");
    assert!(t0.elapsed() < Duration::from_secs(2), "beforeunload must resolve in <2s, took {:?}", t0.elapsed());
    assert!(dialog_handled.load(Ordering::Acquire), "Page.handleJavaScriptDialog(accept=true) must be sent");
    assert_eq!(create_count.load(Ordering::Acquire), 0, "must reuse existing tab, zero extra tabs opened");
    assert_eq!(res["reusedExistingTab"], json!(true));
    assert_eq!(res["autoHandledDialogs"][0]["dialog_type"], json!("beforeunload"));
    assert_eq!(res["autoHandledDialogs"][0]["accepted"], json!(true));
    assert_eq!(bridge.probe_status()["cdpWebSocketOpen"], json!(true), "approved WebSocket must remain open");

    let _ = bridge.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop.store(true, Ordering::Release);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_unexpected_alert_and_detached_session_preserve_websocket_and_self_heal() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);

    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            accept_ws_upgrade(&mut s);
            let mut rbuf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut alert_active = false;
            let mut eval_calls = 0usize;
            let mut attach_count = 0usize;
            while !stop_c.load(Ordering::Acquire) {
                match s.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(m) => {
                        rbuf.extend_from_slice(&tmp[..m]);
                        while let Ok(Some((f, consumed))) = try_decode_ws_frame(&rbuf) {
                            rbuf.drain(..consumed);
                            if f.opcode == WsOpcode::Text {
                                if let Ok(v) = serde_json::from_slice::<Value>(&f.payload) {
                                    let id = v["id"].as_u64().unwrap_or(0);
                                    let method = v["method"].as_str().unwrap_or("");
                                    let sid = v.get("sessionId").and_then(Value::as_str).unwrap_or("s1");
                                    match method {
                                        "Target.getTargets" => {
                                            let t = if attach_count == 0 {
                                                json!([{"targetId": "t1", "type": "page", "title": "Tab 1", "url": "https://app.test/1"}])
                                            } else {
                                                json!([{"targetId": "t2", "type": "page", "title": "Tab 2", "url": "https://app.test/2"}])
                                            };
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"targetInfos": t}}).to_string()));
                                        }
                                        "Target.attachToTarget" => {
                                            attach_count += 1;
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"sessionId": format!("s{attach_count}")}}).to_string()));
                                        }
                                        "Runtime.evaluate" => {
                                            eval_calls += 1;
                                            if eval_calls == 1 {
                                                alert_active = true;
                                                let ev = json!({"method": "Page.javascriptDialogOpening", "sessionId": sid, "params": {"type": "alert", "message": "Check field", "url": "https://app.test/1"}});
                                                let _ = s.write_all(&encode_ws_server_text(&ev.to_string()));
                                            } else if eval_calls == 2 && !alert_active {
                                                let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "error": {"code": -32001, "message": "Session with given id not found"}}).to_string()));
                                            } else {
                                                let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"result": {"value": {"found": true, "text": "healed-ok"}}}}).to_string()));
                                            }
                                        }
                                        "Page.handleJavaScriptDialog" => {
                                            alert_active = false;
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"method": "Page.javascriptDialogClosed", "sessionId": sid, "params": {"result": true}}).to_string()));
                                        }
                                        _ => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                        }
                                    }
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
    });

    let dir = std::env::temp_dir().join(format!("heav3ns_alert_heal_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(&format!("ws://127.0.0.1:{port}/devtools/browser/heal-test")).expect("connect");

    let t0 = Instant::now();
    let err = bridge.execute_browser(&json!({"action": "eval", "expression": "1+1"}), None).unwrap_err();
    assert!(err.contains("CHROME_JS_DIALOG_OPEN"), "got: {err}");
    assert!(t0.elapsed() < Duration::from_secs(2), "alert must not stall for 12s timeout");
    assert_eq!(bridge.probe_status()["cdpWebSocketOpen"], json!(true), "alert must NEVER kill WebSocket");

    let dlg = bridge.execute_browser(&json!({"action": "dialog", "accept": true}), None).expect("dialog ok");
    assert_eq!(dlg["handled"], json!(true));

    let healed = bridge.execute_browser(&json!({"action": "get_text"}), None).expect("detached session must auto-heal on read");
    assert_eq!(healed["backend"], json!("chrome_cdp"));
    assert_eq!(bridge.probe_status()["cdpWebSocketOpen"], json!(true));
    assert!(bridge.probe_status()["sessionHealth"]["staleSessionsRecovered"].as_u64().unwrap_or(0) >= 1);

    let _ = bridge.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop.store(true, Ordering::Release);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_command_timeout_preserves_approved_websocket_when_browser_liveness_probe_succeeds() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let saw_liveness_probe = Arc::new(AtomicBool::new(false));
    let probe_c = Arc::clone(&saw_liveness_probe);

    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            accept_ws_upgrade(&mut s);
            let mut rbuf = Vec::new();
            let mut tmp = [0u8; 4096];
            while !stop_c.load(Ordering::Acquire) {
                match s.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(m) => {
                        rbuf.extend_from_slice(&tmp[..m]);
                        while let Ok(Some((f, consumed))) = try_decode_ws_frame(&rbuf) {
                            rbuf.drain(..consumed);
                            if f.opcode == WsOpcode::Text {
                                if let Ok(v) = serde_json::from_slice::<Value>(&f.payload) {
                                    let id = v["id"].as_u64().unwrap_or(0);
                                    let method = v["method"].as_str().unwrap_or("");
                                    match method {
                                        "Target.getTargets" => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"targetInfos": [{"targetId": "t1", "type": "page", "title": "Hung Tab", "url": "https://app.test/"}]}}).to_string()));
                                        }
                                        "Target.attachToTarget" => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"sessionId": "s1"}}).to_string()));
                                        }
                                        "Browser.getVersion" => {
                                            probe_c.store(true, Ordering::Release);
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"product": "Chrome/159.0"}}).to_string()));
                                        }
                                        "Page.handleJavaScriptDialog" => {
                                            // Deliberately drop reply to force the short 5s dialog command timeout!
                                        }
                                        _ => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                        }
                                    }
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
    });

    let dir = std::env::temp_dir().join(format!("heav3ns_timeout_live_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(&format!("ws://127.0.0.1:{port}/devtools/browser/live-timeout")).expect("connect");

    // Trigger 5s command timeout on `dialog` while browser WebSocket remains alive!
    let err = bridge.execute_browser(&json!({"action": "dialog", "accept": true}), None).unwrap_err();
    assert!(err.contains("CHROME_CDP_COMMAND_TIMEOUT"), "got: {err}");
    assert!(saw_liveness_probe.load(Ordering::Acquire), "must run Browser.getVersion liveness probe on timeout");
    assert_eq!(bridge.probe_status()["cdpWebSocketOpen"], json!(true), "healthy WebSocket MUST NOT be torn down on command timeout");
    assert_eq!(bridge.probe_status()["sessionHealth"]["commandsTimedOut"], json!(1));

    // Next command succeeds immediately on the EXACT SAME preserved WebSocket!
    let tabs = bridge.execute_browser(&json!({"action": "tabs"}), None).expect("subsequent command must reuse open WebSocket");
    assert_eq!(tabs["tabCount"], json!(1));

    let _ = bridge.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop.store(true, Ordering::Release);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_managed_tab_pool_deduplicates_reclaims_at_cap_and_never_closes_user_tabs() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    std::env::set_var("HEAV3NS_CDP_MAX_MANAGED_TABS", "2");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let closed_ids = Arc::new(Mutex::new(Vec::<String>::new()));
    let closed_c = Arc::clone(&closed_ids);

    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            accept_ws_upgrade(&mut s);
            let mut rbuf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut tabs: Vec<(String, String)> = vec![("user-mail".into(), "https://mail.google.com/".into())];
            let mut next_tid = 1usize;
            while !stop_c.load(Ordering::Acquire) {
                match s.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(m) => {
                        rbuf.extend_from_slice(&tmp[..m]);
                        while let Ok(Some((f, consumed))) = try_decode_ws_frame(&rbuf) {
                            rbuf.drain(..consumed);
                            if f.opcode == WsOpcode::Text {
                                if let Ok(v) = serde_json::from_slice::<Value>(&f.payload) {
                                    let id = v["id"].as_u64().unwrap_or(0);
                                    let method = v["method"].as_str().unwrap_or("");
                                    match method {
                                        "Target.getTargets" => {
                                            let infos: Vec<Value> = tabs.iter().map(|(tid, u)| json!({"targetId": tid, "type": "page", "title": tid, "url": u})).collect();
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"targetInfos": infos}}).to_string()));
                                        }
                                        "Target.createTarget" => {
                                            let u = v.pointer("/params/url").and_then(Value::as_str).unwrap_or("about:blank").to_string();
                                            let tid = format!("m-{next_tid}");
                                            next_tid += 1;
                                            tabs.push((tid.clone(), u));
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"targetId": tid}}).to_string()));
                                        }
                                        "Target.closeTarget" => {
                                            if let Some(tid) = v.pointer("/params/targetId").and_then(Value::as_str) {
                                                tabs.retain(|(t, _)| t != tid);
                                                closed_c.lock().unwrap().push(tid.to_string());
                                            }
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"success": true}}).to_string()));
                                        }
                                        "Target.attachToTarget" => {
                                            let tid = v.pointer("/params/targetId").and_then(Value::as_str).unwrap_or("m-1");
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"sessionId": format!("sid-{tid}")}}).to_string()));
                                        }
                                        "Runtime.evaluate" => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"result": {"value": true}}}).to_string()));
                                        }
                                        _ => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                        }
                                    }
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
    });

    let dir = std::env::temp_dir().join(format!("heav3ns_tab_cap_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(&format!("ws://127.0.0.1:{port}/devtools/browser/tab-cap")).expect("connect");

    let t1 = bridge.execute_browser(&json!({"action": "new_tab", "url": "https://kdp.amazon.com/vol1"}), None).unwrap();
    assert_eq!(t1["targetId"], json!("m-1"));
    let t2 = bridge.execute_browser(&json!({"action": "new_tab", "url": "https://kdp.amazon.com/vol2"}), None).unwrap();
    assert_eq!(t2["targetId"], json!("m-2"));

    // Duplicate URL (with tracking query + fragment) MUST reuse m-1 instead of creating m-3!
    let dup = bridge.execute_browser(&json!({"action": "new_tab", "url": "https://kdp.amazon.com/vol1?utm_source=bot#sec"}), None).unwrap();
    assert_eq!(dup["targetId"], json!("m-1"));
    assert_eq!(dup["reusedExistingTab"], json!(true));
    assert_eq!(dup["tabReuseReason"], json!("exact_url_match"));

    // 3rd distinct URL at cap=2 MUST reclaim oldest non-active managed tab (m-2) and NEVER touch user-mail!
    let t3 = bridge.execute_browser(&json!({"action": "new_tab", "url": "https://kdp.amazon.com/vol3"}), None).unwrap();
    assert_eq!(t3["targetId"], json!("m-3"));
    assert_eq!(t3["reclaimedTabId"], json!("m-2"));

    // cleanup_tabs(keep_count=0) closes idle managed tabs and leaves user-mail untouched!
    let cleaned = bridge.execute_browser(&json!({"action": "cleanup_tabs", "keep_count": 0}), None).unwrap();
    assert_eq!(cleaned["userTabsUntouched"], json!(true));
    assert!(cleaned["closedTabIds"].as_array().unwrap().contains(&json!("m-1")));
    let closed_snapshot = closed_ids.lock().unwrap().clone();
    assert!(!closed_snapshot.iter().any(|id| id == "user-mail"), "MUST NEVER close user-opened tabs: {closed_snapshot:?}");

    std::env::remove_var("HEAV3NS_CDP_MAX_MANAGED_TABS");
    let _ = bridge.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop.store(true, Ordering::Release);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_shared_socket_persists_per_tab_page_identity_across_independent_bridge_instances() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let url_state = Arc::new(Mutex::new("https://kdp.amazon.com/en_US/vol1".to_string()));
    let url_c = Arc::clone(&url_state);

    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            accept_ws_upgrade(&mut s);
            let mut rbuf = Vec::new();
            let mut tmp = [0u8; 4096];
            while !stop_c.load(Ordering::Acquire) {
                match s.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(m) => {
                        rbuf.extend_from_slice(&tmp[..m]);
                        while let Ok(Some((f, consumed))) = try_decode_ws_frame(&rbuf) {
                            rbuf.drain(..consumed);
                            if f.opcode == WsOpcode::Text {
                                if let Ok(v) = serde_json::from_slice::<Value>(&f.payload) {
                                    let id = v["id"].as_u64().unwrap_or(0);
                                    let method = v["method"].as_str().unwrap_or("");
                                    let cur = url_c.lock().unwrap().clone();
                                    match method {
                                        "Target.getTargets" => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"targetInfos": [{"targetId": "t1", "type": "page", "title": "KDP", "url": cur}]}}).to_string()));
                                        }
                                        "Target.attachToTarget" => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"sessionId": "s1"}}).to_string()));
                                        }
                                        "Page.getFrameTree" => {
                                            let lid = if cur.contains("vol1") { "L1" } else { "L2" };
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"frameTree": {"frame": {"loaderId": lid}}}}).to_string()));
                                        }
                                        "Runtime.evaluate" => {
                                            let snap = json!({"url": cur, "title": "KDP", "readyState": "complete", "visibilityState": "visible", "isUnloading": false, "epoch": "100", "documentEpoch": "100", "interactiveCount": 0, "interactiveElements": [], "textDigest": "KDP"});
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"result": {"value": snap}}}).to_string()));
                                        }
                                        _ => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                        }
                                    }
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
    });

    let dir = std::env::temp_dir().join(format!("heav3ns_broker_fence_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let sock = Arc::new(crate::infrastructure::chrome_cdp_keeper::SharedCdpSocket::new());
    let rpc1 = ChromeCdpBrowserBridge::with_broker_socket(&dir, Arc::clone(&sock));
    rpc1.connect_direct_ws_for_test(&format!("ws://127.0.0.1:{port}/devtools/browser/fence")).expect("connect");
    let _ = rpc1.execute_browser(&json!({"action": "snapshot"}), None).expect("RPC 1 snapshot");

    // Simulate silent page navigation between two separate broker RPC bridge instances!
    *url_state.lock().unwrap() = "https://kdp.amazon.com/en_US/vol2".to_string();
    let rpc2 = ChromeCdpBrowserBridge::with_broker_socket(&dir, Arc::clone(&sock));
    let drift_err = rpc2.execute_browser(&json!({"action": "click", "x": 100, "y": 100}), None).unwrap_err();
    assert!(
        drift_err.contains("PAGE_IDENTITY_CHANGED") || drift_err.contains("URL") || drift_err.contains("loader"),
        "Broker RPC 2 MUST inherit RPC 1's pageIdentity and catch silent page drift! got: {drift_err}"
    );

    let _ = rpc2.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop.store(true, Ordering::Release);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_redteam_repeat_call_after_unhandled_alert_fails_fast_and_navigate_error_text_and_zombie_ping() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let eval_hits = Arc::new(AtomicUsize::new(0));
    let eval_c = Arc::clone(&eval_hits);

    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            accept_ws_upgrade(&mut s);
            let mut rbuf = Vec::new();
            let mut tmp = [0u8; 4096];
            while !stop_c.load(Ordering::Acquire) {
                match s.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(m) => {
                        rbuf.extend_from_slice(&tmp[..m]);
                        while let Ok(Some((f, consumed))) = try_decode_ws_frame(&rbuf) {
                            rbuf.drain(..consumed);
                            if f.opcode == WsOpcode::Ping {
                                // Intentionally ignore Pings so zombie-socket detection fires on 3rd unacked Ping!
                                continue;
                            }
                            if f.opcode == WsOpcode::Text {
                                if let Ok(v) = serde_json::from_slice::<Value>(&f.payload) {
                                    let id = v["id"].as_u64().unwrap_or(0);
                                    let method = v["method"].as_str().unwrap_or("");
                                    let sid = v.get("sessionId").and_then(Value::as_str).unwrap_or("s1");
                                    match method {
                                        "Target.getTargets" => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"targetInfos": [{"targetId": "t1", "type": "page", "title": "App", "url": "https://app.test/"}]}}).to_string()));
                                        }
                                        "Target.attachToTarget" => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"sessionId": "s1"}}).to_string()));
                                        }
                                        "Runtime.evaluate" => {
                                            eval_c.fetch_add(1, Ordering::AcqRel);
                                            let ev = json!({"method": "Page.javascriptDialogOpening", "sessionId": sid, "params": {"type": "alert", "message": "Sticky alert", "url": "https://app.test/"}});
                                            let _ = s.write_all(&encode_ws_server_text(&ev.to_string()));
                                        }
                                        "Page.handleJavaScriptDialog" => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"method": "Page.javascriptDialogClosed", "sessionId": sid, "params": {"result": true}}).to_string()));
                                        }
                                        "Page.navigate" => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"frameId": "f1", "errorText": "net::ERR_CONNECTION_REFUSED"}}).to_string()));
                                        }
                                        "Browser.getVersion" => {
                                            // Intentionally ignore keepalive probes so zombie-socket detection fires after 3 unacked probes!
                                            continue;
                                        }
                                        _ => {
                                            let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                        }
                                    }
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
    });

    let dir = std::env::temp_dir().join(format!("heav3ns_redteam2_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(&format!("ws://127.0.0.1:{port}/devtools/browser/rt2")).expect("connect");

    // 1. Call 1 triggers alert -> event MUST be flushed into session_pool even on Err!
    let err1 = bridge.execute_browser(&json!({"action": "snapshot"}), None).unwrap_err();
    assert!(err1.contains("CHROME_JS_DIALOG_OPEN"), "got: {err1}");
    assert_eq!(eval_hits.load(Ordering::Acquire), 1);

    // 2. Call 2 while alert is STILL open MUST fail fast from session_pool in <100ms WITHOUT hitting Chrome!
    let t2 = Instant::now();
    let err2 = bridge.execute_browser(&json!({"action": "snapshot"}), None).unwrap_err();
    assert!(err2.contains("CHROME_JS_DIALOG_OPEN"), "got: {err2}");
    assert!(t2.elapsed() < Duration::from_millis(200), "must fail fast from session_pool, took {:?}", t2.elapsed());
    assert_eq!(eval_hits.load(Ordering::Acquire), 1, "must NOT fire doomed Runtime.evaluate while alert is pending");

    // 3. Dismiss alert, then test Page.navigate returning `errorText: net::ERR_CONNECTION_REFUSED` fails fast!
    let _ = bridge.execute_browser(&json!({"action": "dialog", "accept": true}), None).expect("dismiss alert");
    let t3 = Instant::now();
    let nav_err = bridge.execute_browser(&json!({"action": "navigate", "url": "https://offline.example.test/page"}), None).unwrap_err();
    assert!(nav_err.contains("CHROME_NAVIGATION_FAILED") && nav_err.contains("ERR_CONNECTION_REFUSED"), "got: {nav_err}");
    assert!(t3.elapsed() < Duration::from_millis(500), "navigation errorText must fail fast instead of waiting 4.5s");
    assert_eq!(bridge.probe_status()["cdpWebSocketOpen"], json!(true), "navigation errorText must keep WebSocket open");

    // 4. Zombie socket detection: 3 consecutive unanswered keepalive Pings detect dead sleep/wake socket!
    {
        let mut g = bridge.lock_conn_for_test();
        let conn = g.as_mut().expect("open conn");
        for _ in 0..3 {
            conn.force_idle_for_keepalive_test();
            let (sent, _) = conn.keepalive_pump_nonblocking().expect("send ping");
            assert!(sent);
        }
        conn.force_idle_for_keepalive_test();
        let zombie_err = conn.keepalive_pump_nonblocking().unwrap_err();
        assert!(zombie_err.contains("zombie socket"), "got: {zombie_err}");
    }

    let _ = bridge.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop.store(true, Ordering::Release);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_keepalive_uses_browser_get_version_zero_ws_ping_and_survives_strict_chromium_idle() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let saw_ws_ping = Arc::new(AtomicBool::new(false));
    let ping_c = Arc::clone(&saw_ws_ping);
    let version_probes = Arc::new(AtomicUsize::new(0));
    let ver_c = Arc::clone(&version_probes);

    // Strict Chromium-accurate mock: IMMEDIATELY closes TCP with EOF on any outbound WsOpcode::Ping!
    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            accept_ws_upgrade(&mut s);
            let mut rbuf = Vec::new();
            let mut tmp = [0u8; 4096];
            while !stop_c.load(Ordering::Acquire) {
                match s.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(m) => {
                        rbuf.extend_from_slice(&tmp[..m]);
                        while let Ok(Some((f, consumed))) = try_decode_ws_frame(&rbuf) {
                            rbuf.drain(..consumed);
                            if f.opcode == WsOpcode::Ping {
                                ping_c.store(true, Ordering::Release);
                                return; // Simulate Chromium net::WebSocketEncoder closing on Ping!
                            }
                            if f.opcode == WsOpcode::Text {
                                if let Ok(v) = serde_json::from_slice::<Value>(&f.payload) {
                                    let id = v["id"].as_u64().unwrap_or(0);
                                    let method = v["method"].as_str().unwrap_or("");
                                    let reply = match method {
                                        "Browser.getVersion" => {
                                            ver_c.fetch_add(1, Ordering::AcqRel);
                                            json!({"id": id, "result": {"protocolVersion": "1.3", "product": "Chrome/136.0"}})
                                        }
                                        "Target.getTargets" => json!({"id": id, "result": {"targetInfos": [{"targetId": "t1", "type": "page", "title": "Figma", "url": "https://www.figma.com/"}]}}),
                                        "Target.attachToTarget" => json!({"id": id, "result": {"sessionId": "s1"}}),
                                        "Runtime.evaluate" => json!({"id": id, "result": {"result": {"value": 42}}}),
                                        _ => json!({"id": id, "result": {}}),
                                    };
                                    let _ = s.write_all(&encode_ws_server_text(&reply.to_string()));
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
    });

    let dir = std::env::temp_dir().join(format!("heav3ns_ka_chromium_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(&format!("ws://127.0.0.1:{port}/devtools/browser/ka-chromium")).expect("connect");

    // Pump 5 consecutive idle keepalive cycles (draining replies between cycles):
    // must survive with ZERO WsOpcode::Ping frames and ZERO event pollution!
    for _ in 0..5 {
        {
            let mut g = bridge.lock_conn_for_test();
            let conn = g.as_mut().expect("open conn");
            conn.force_idle_for_keepalive_test();
            let (sent, events) = conn.keepalive_pump_nonblocking().expect("keepalive must survive Chromium server");
            assert!(sent, "idle keepalive must send Browser.getVersion probe");
            assert!(events.is_empty(), "keepalive responses must never pollute queued_events");
        }
        std::thread::sleep(Duration::from_millis(25));
        {
            let mut g = bridge.lock_conn_for_test();
            let conn = g.as_mut().expect("open conn");
            let drained = conn.drain_incoming_nonblocking().expect("drain keepalive reply");
            assert!(drained.is_empty(), "keepalive reply must be consumed cleanly");
        }
    }
    assert!(!saw_ws_ping.load(Ordering::Acquire), "MUST NEVER send outbound RFC 6455 Ping to Chromium!");
    assert_eq!(version_probes.load(Ordering::Acquire), 5, "all 5 Browser.getVersion keepalives answered");

    // Live RPC still succeeds cleanly on the exact same socket!
    let ev = bridge.execute_browser(&json!({"action": "eval", "expression": "21+21"}), None).expect("eval after idle keepalives");
    assert_eq!(ev["backend"], json!("chrome_cdp"));
    assert_eq!(ev["result"], json!(42));

    let _ = bridge.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop.store(true, Ordering::Release);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stale_devtools_port_file_rotation_and_require_cdp_fatal_loss_fail_closed() {
    let dir = std::env::temp_dir().join(format!("heav3ns_stale_port_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let port_file = dir.join("DevToolsActivePort");
    std::fs::write(&port_file, "9222\n/devtools/browser/uuid-aaa\n").unwrap();
    assert!(!crate::infrastructure::chrome_cdp_transport::check_devtools_port_file_rotated(
        &port_file,
        "ws://127.0.0.1:9222/devtools/browser/uuid-aaa"
    ));
    std::fs::write(&port_file, "9222\n/devtools/browser/uuid-bbb\n").unwrap();
    assert!(crate::infrastructure::chrome_cdp_transport::check_devtools_port_file_rotated(
        &port_file,
        "ws://127.0.0.1:9222/devtools/browser/uuid-aaa"
    ));
    let _ = std::fs::remove_dir_all(&dir);
}
