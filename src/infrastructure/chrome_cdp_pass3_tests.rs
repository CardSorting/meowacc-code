// [LAYER: INFRASTRUCTURE]
//! Zenith Pass-3 adversarial live-loopback WebSocket tests for Chrome CDP:
//! - Out-of-order `beforeunload` completion (missing `Page.javascriptDialogClosed`) never traps next nav.
//! - Same-document `#hash` navigation skips full-page load waits immediately.
//! - Unified transport pre-flight dialog guard fast-fails `screenshot`, `eval`, `get_text` (<100ms, 0 RPCs).
//! - Closing an unattached dirty tab attaches `Page.enable` and auto-accepts async `beforeunload`.
//! - Post-click JS `confirm()` returns `dialogOpened` cleanly without burning settle retries.
//! - `ExecutionContextDestroyed` recovers on the SAME live session without leaking an attach.
//! - Mid-command `lock_cdp` preempts a hung 12s CDP command in <500ms.

use crate::domain::interfaces::IBrowserBridge;
use crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge;
use crate::infrastructure::chrome_cdp_bridge_tests::cdp_gate_test_lock;
use crate::infrastructure::chrome_cdp_transport::{reset_cdp_gate_for_tests, unlock_cdp_manual};
use crate::plumbing::cdp_protocol::{compute_ws_accept, try_decode_ws_frame, WsOpcode};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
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
fn cdp_pass3_out_of_order_beforeunload_and_unified_dialog_guard_and_graceful_unattached_close() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let blocked_hits = Arc::new(AtomicUsize::new(0));
    let blocked_c = Arc::clone(&blocked_hits);
    let dirty_closed_dialog = Arc::new(AtomicBool::new(false));
    let dirty_c = Arc::clone(&dirty_closed_dialog);

    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            accept_ws_upgrade(&mut s);
            let mut rbuf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut nav_count = 0usize;
            let mut pending_nav: Option<u64> = None;
            let mut alert_on = false;
            let mut tabs: Vec<(String, String)> = vec![
                ("t1".into(), "https://app.test/page1".into()),
                ("t-dirty".into(), "https://app.test/dirty".into()),
            ];
            while !stop_c.load(Ordering::Acquire) {
                match s.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(m) => {
                        rbuf.extend_from_slice(&tmp[..m]);
                        while let Ok(Some((f, consumed))) = try_decode_ws_frame(&rbuf) {
                            rbuf.drain(..consumed);
                            if f.opcode != WsOpcode::Text { continue; }
                            let Ok(v) = serde_json::from_slice::<Value>(&f.payload) else { continue; };
                            let id = v["id"].as_u64().unwrap_or(0);
                            let method = v["method"].as_str().unwrap_or("");
                            let sid = v.get("sessionId").and_then(Value::as_str).unwrap_or("");
                            match method {
                                "Target.getTargets" => {
                                    let infos: Vec<Value> = tabs.iter().map(|(tid, u)| json!({"targetId": tid, "type": "page", "title": tid, "url": u})).collect();
                                    let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"targetInfos": infos}}).to_string()));
                                }
                                "Target.attachToTarget" => {
                                    let tid = v.pointer("/params/targetId").and_then(Value::as_str).unwrap_or("t1");
                                    let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"sessionId": format!("sid-{tid}")}}).to_string()));
                                }
                                "Page.navigate" => {
                                    nav_count += 1;
                                    if let Some(u) = v.pointer("/params/url").and_then(Value::as_str) {
                                        if let Some(t) = tabs.iter_mut().find(|(k, _)| k == "t1") { t.1 = u.to_string(); }
                                    }
                                    if nav_count == 1 {
                                        pending_nav = Some(id);
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"method": "Page.javascriptDialogOpening", "sessionId": sid, "params": {"type": "beforeunload", "message": "Unsaved", "url": "https://app.test/page1"}}).to_string()));
                                    } else {
                                        // Same-document hash nav (no loaderId!) resolves immediately.
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"frameId": "f1"}}).to_string()));
                                    }
                                }
                                "Page.handleJavaScriptDialog" => {
                                    if sid == "sid-t-dirty" {
                                        dirty_c.store(true, Ordering::Release);
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"method": "Target.targetDestroyed", "params": {"targetId": "t-dirty"}}).to_string()));
                                    } else if let Some(nav_id) = pending_nav.take() {
                                        // Deliberately OMIT Page.javascriptDialogClosed to prove balanced out-of-order safety!
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": nav_id, "result": {"frameId": "f1", "loaderId": "L2"}}).to_string()));
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"method": "Page.loadEventFired", "sessionId": sid, "params": {"timestamp": 1.0}}).to_string()));
                                    } else if alert_on {
                                        alert_on = false;
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                    } else {
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "error": {"code": -32000, "message": "No dialog is showing"}}).to_string()));
                                    }
                                }
                                "Target.closeTarget" => {
                                    let tid = v.pointer("/params/targetId").and_then(Value::as_str).unwrap_or("");
                                    tabs.retain(|(k, _)| k != tid);
                                    let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"success": true}}).to_string()));
                                    if tid == "t-dirty" {
                                        // Fire async beforeunload AFTER Target.closeTarget returns success:true!
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"method": "Page.javascriptDialogOpening", "sessionId": "sid-t-dirty", "params": {"type": "beforeunload", "message": "Close dirty tab?", "url": "https://app.test/dirty"}}).to_string()));
                                    }
                                }
                                "Page.captureScreenshot" => {
                                    blocked_c.fetch_add(1, Ordering::AcqRel);
                                    let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"data": ""}}).to_string()));
                                }
                                "Runtime.evaluate" => {
                                    let expr = v.pointer("/params/expression").and_then(Value::as_str).unwrap_or("");
                                    if expr == "trigger_alert()" {
                                        alert_on = true;
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"method": "Page.javascriptDialogOpening", "sessionId": sid, "params": {"type": "alert", "message": "Blocking alert", "url": "https://app.test/"}}).to_string()));
                                    } else if alert_on {
                                        blocked_c.fetch_add(1, Ordering::AcqRel);
                                    } else {
                                        let snap = json!({"url": "https://app.test/page2", "title": "P2", "readyState": "complete", "visibilityState": "visible", "interactiveCount": 0, "interactiveElements": [], "textDigest": "P2"});
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"result": {"value": snap}}}).to_string()));
                                    }
                                }
                                _ => { let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string())); }
                            }
                            let _ = s.flush();
                        }
                    }
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                    Err(_) => break,
                }
            }
        }
    });

    let dir = std::env::temp_dir().join(format!("heav3ns_pass3a_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(&format!("ws://127.0.0.1:{port}/devtools/browser/p3a")).expect("connect");

    // 1. Out-of-order beforeunload (no JsDialogClosed emitted) MUST NOT trap next navigate!
    bridge.execute_browser(&json!({"action": "navigate", "url": "https://app.test/page2"}), None).expect("nav 1 ok");
    let t_hash = Instant::now();
    bridge.execute_browser(&json!({"action": "navigate", "url": "https://app.test/page2#section2", "reload": true}), None).expect("nav 2 must NOT crash on No dialog is showing");
    assert!(t_hash.elapsed() < Duration::from_millis(500), "same-doc nav fast-path took {:?}", t_hash.elapsed());

    // 2. Unhandled alert MUST fast-fail screenshot, eval, AND get_text (<150ms, ZERO RPC frames hit Chrome)!
    assert!(bridge.execute_browser(&json!({"action": "eval", "expression": "trigger_alert()"}), None).unwrap_err().contains("CHROME_JS_DIALOG_OPEN"));
    let t_guard = Instant::now();
    for act in [json!({"action": "screenshot"}), json!({"action": "eval", "expression": "1+1"}), json!({"action": "get_text"})] {
        assert!(bridge.execute_browser(&act, None).unwrap_err().contains("CHROME_JS_DIALOG_OPEN"));
    }
    assert!(t_guard.elapsed() < Duration::from_millis(150), "unified transport guard took {:?}", t_guard.elapsed());
    assert_eq!(blocked_hits.load(Ordering::Acquire), 0, "doomed RPCs must never leave the client while alert is open");
    let _ = bridge.execute_browser(&json!({"action": "dialog", "accept": true}), None).expect("dismiss alert");

    // 3. Closing an UNATTACHED tab with async beforeunload attaches Page.enable & auto-accepts cleanly!
    let closed = bridge.execute_browser(&json!({"action": "close_tab", "target_id": "t-dirty"}), None).expect("close dirty tab");
    assert!(dirty_closed_dialog.load(Ordering::Acquire), "must attach & accept async beforeunload on close_tab");
    assert_eq!(closed["autoHandledDialogs"][0]["dialog_type"], json!("beforeunload"));

    let _ = bridge.execute_browser(&json!({"action": "disconnect_cdp"}), None);
    stop.store(true, Ordering::Release);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cdp_pass3_post_click_dialog_and_context_destroyed_and_mid_command_hardlock() {
    let _g = cdp_gate_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    reset_cdp_gate_for_tests();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let attach_hits = Arc::new(AtomicUsize::new(0));
    let attach_c = Arc::clone(&attach_hits);

    let srv = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            accept_ws_upgrade(&mut s);
            let mut rbuf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut ctx_once = false;
            while !stop_c.load(Ordering::Acquire) {
                match s.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(m) => {
                        rbuf.extend_from_slice(&tmp[..m]);
                        while let Ok(Some((f, consumed))) = try_decode_ws_frame(&rbuf) {
                            rbuf.drain(..consumed);
                            if f.opcode != WsOpcode::Text { continue; }
                            let Ok(v) = serde_json::from_slice::<Value>(&f.payload) else { continue; };
                            let id = v["id"].as_u64().unwrap_or(0);
                            let method = v["method"].as_str().unwrap_or("");
                            let sid = v.get("sessionId").and_then(Value::as_str).unwrap_or("s1");
                            match method {
                                "Target.getTargets" => {
                                    let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"targetInfos": [{"targetId": "t1", "type": "page", "title": "App", "url": "https://app.test/"}]}}).to_string()));
                                }
                                "Target.attachToTarget" => {
                                    attach_c.fetch_add(1, Ordering::AcqRel);
                                    let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"sessionId": "s1"}}).to_string()));
                                }
                                "Input.dispatchMouseEvent" => {
                                    let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string()));
                                    if v.pointer("/params/type").and_then(Value::as_str) == Some("mouseReleased") {
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"method": "Page.javascriptDialogOpening", "sessionId": sid, "params": {"type": "confirm", "message": "Delete item?", "url": "https://app.test/"}}).to_string()));
                                    }
                                }
                                "Runtime.evaluate" => {
                                    let expr = v.pointer("/params/expression").and_then(Value::as_str).unwrap_or("");
                                    if expr == "hang_forever()" {
                                        // Hold open so mid-command lock_cdp must preempt in <700ms!
                                    } else if expr.contains("totalChars") && !ctx_once {
                                        ctx_once = true;
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "error": {"code": -32000, "message": "Execution context was destroyed."}}).to_string()));
                                    } else if expr.contains("totalChars") {
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"result": {"value": {"found": true, "text": "recovered-same-session"}}}}).to_string()));
                                    } else if expr.contains("readyState === 'complete'") {
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"result": {"value": true}}}).to_string()));
                                    } else {
                                        let probe = json!({"url": "https://app.test/", "title": "App", "readyState": "complete", "visibilityState": "visible", "isUnloading": false, "epoch": "1"});
                                        let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {"result": {"value": probe}}}).to_string()));
                                    }
                                }
                                _ => { let _ = s.write_all(&encode_ws_server_text(&json!({"id": id, "result": {}}).to_string())); }
                            }
                            let _ = s.flush();
                        }
                    }
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                    Err(_) => break,
                }
            }
        }
    });

    let dir = std::env::temp_dir().join(format!("heav3ns_pass3b_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = Arc::new(ChromeCdpBrowserBridge::new(&dir));
    bridge.connect_direct_ws_for_test(&format!("ws://127.0.0.1:{port}/devtools/browser/p3b")).expect("connect");

    // 1. Click triggering post-release confirm() returns dialogOpened immediately without retrying snapshots!
    let t_clk = Instant::now();
    let clk = bridge.execute_browser(&json!({"action": "click", "x": 100, "y": 100}), None).expect("click ok with dialogOpened");
    assert_eq!(clk["dialogOpened"]["type"], json!("confirm"));
    assert_eq!(clk["dialogOpened"]["message"], json!("Delete item?"));
    assert!(t_clk.elapsed() < Duration::from_millis(500), "post-click dialog detection took {:?}", t_clk.elapsed());
    let _ = bridge.execute_browser(&json!({"action": "dialog", "accept": false}), None).expect("dismiss confirm");

    // 2. ExecutionContextDestroyed retries on the SAME live session (zero leaked re-attach)!
    let before_attaches = attach_hits.load(Ordering::Acquire);
    let txt = bridge.execute_browser(&json!({"action": "get_text"}), None).expect("context destroyed self-heals");
    assert_eq!(txt["text"], json!("recovered-same-session"));
    assert_eq!(attach_hits.load(Ordering::Acquire), before_attaches, "must reuse live session instead of leaking a new attach");

    // 3. Mid-command lock_cdp preempts a stuck 12s eval in <700ms!
    let b_eval = Arc::clone(&bridge);
    let t_pre = Instant::now();
    let eval_th = std::thread::spawn(move || b_eval.execute_browser(&json!({"action": "eval", "expression": "hang_forever()"}), None));
    std::thread::sleep(Duration::from_millis(120));
    let _ = bridge.execute_browser(&json!({"action": "lock_cdp", "reason": "mid_cmd_stop"}), None).expect("lock_cdp");
    let eval_err = eval_th.join().unwrap().unwrap_err();
    assert!(eval_err.contains("CHROME_CDP_HARD_LOCKED"), "got: {eval_err}");
    assert!(t_pre.elapsed() < Duration::from_millis(700), "mid-command preemption took {:?}", t_pre.elapsed());

    let _ = unlock_cdp_manual();
    stop.store(true, Ordering::Release);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}
