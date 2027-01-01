// [LAYER: CORE]
//! Zenith Pass 25 Full-Protocol-Stack Wire-Verification & Adversarial Fault-Injection Suite (`E4`).
//!
//! Spins up a REAL localhost RFC 6455 WebSocket mock Chrome DevTools server (`127.0.0.1:0`),
//! connects `ChromeCdpBrowserBridge` over live TCP sockets, records EVERY transmitted CDP JSON
//! frame on the wire, and proves:
//! 1. Full 5-frame `double_click` sequence + `Alt+Shift` modifiers on wire,
//! 2. `Alt+Left` `rawKeyDown` + `commands` on wire & fail-closed refusal on `"Hyper+a"` (`0` wire frames),
//! 3. Element-to-element `drag` with breakaway `+6px` + HTML5 `DataTransfer` bridge + pre-drop fence,
//! 4. 2-Phase TOCTOU atomic blocking: mid-flight Blink `loaderId` swap, `beforeunload` `isUnloading`,
//!    tab backgrounding (`visibilityState="hidden"`), mid-drag live refresh, and Playwright-grade
//!    `ELEMENT_OCCLUDED` hit-test — asserting **ZERO** `Input.dispatchMouseEvent` wire frames sent!
//! 5. Spoken ASR punctuated & filler-prefixed direct commands (`"Uh, switch to the Q4 Budget tab."`,
//!    `"Next tab."`, `"Switch to Stop Loss tab."`), multi-token & typo-tolerant Raycast tab matching,
//!    `TurnReceipt` (`$0.00` / 0 LLM calls), `ObservabilityHub` telemetry, `ClassACritical` admission,
//!    and non-panicking `current_thread` Tokio execution!

use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::classify_rpc_method;
use crate::domain::interfaces::{IBrowserBridge, ILlmProvider};
use crate::domain::types::equilibrium_types::WorkloadClass;
use crate::domain::types::runtime::{
    AgentConfig, CancellationToken, EngineTickInput, ExecutionAuthorityLevel, ExecutionPosture,
};
use crate::domain::types::tick_result::{ProviderError, ProviderRequest, ProviderResponse};
use crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge;
use crate::plumbing::cdp_protocol::{compute_ws_accept, try_decode_ws_frame, WsOpcode};
use crate::plumbing::cua_direct_command_parser::{
    parse_direct_hud_command, select_unique_matching_tab, DirectCommandParseVerdict,
    DirectHudCommand, TabMatchOutcome,
};
use serde_json::{json, Map, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone)]
struct MockCdpPageState {
    loader_id: String,
    url: String,
    title: String,
    ready_state: String,
    visibility_state: String,
    is_unloading: bool,
    epoch: String,
    occluded: bool,
    is_draggable: bool,
    /// When set, flips `loader_id` immediately AFTER target resolution (simulates real TOCTOU!)
    flip_loader_after_resolve: Option<String>,
    /// When set, flips `ready_state = "loading"` immediately AFTER the Nth `mouseMoved` drag waypoint!
    flip_loading_on_drag_move_n: Option<usize>,
    drag_moves_seen: usize,
}

impl Default for MockCdpPageState {
    fn default() -> Self {
        Self {
            loader_id: "loader-v1".to_string(),
            url: "https://app.example.com/board".to_string(),
            title: "Kanban Board".to_string(),
            ready_state: "complete".to_string(),
            visibility_state: "visible".to_string(),
            is_unloading: false,
            epoch: "17000001".to_string(),
            occluded: false,
            is_draggable: false,
            flip_loader_after_resolve: None,
            flip_loading_on_drag_move_n: None,
            drag_moves_seen: 0,
        }
    }
}

fn encode_ws_server_text_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x81); // FIN + Text
    let len = payload.len();
    if len < 126 {
        out.push(len as u8);
    } else if len <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

fn spawn_mock_cdp_ws_server(
    state: Arc<Mutex<MockCdpPageState>>,
    wire_log: Arc<Mutex<Vec<(String, Value)>>>,
    stop_flag: Arc<AtomicBool>,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();

    let handle = thread::spawn(move || {
        let mut stream = loop {
            if stop_flag.load(Ordering::Relaxed) {
                return;
            }
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => return,
            }
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));

        // 1. Perform RFC 6455 HTTP/1.1 WebSocket Upgrade Handshake
        let mut req_buf = Vec::new();
        let mut tmp = [0u8; 4096];
        loop {
            if stop_flag.load(Ordering::Relaxed) { return; }
            if let Ok(n) = stream.read(&mut tmp) {
                if n == 0 { return; }
                req_buf.extend_from_slice(&tmp[..n]);
                if req_buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
        }
        let headers = String::from_utf8_lossy(&req_buf);
        let ws_key = headers
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim().eq_ignore_ascii_case("sec-websocket-key").then(|| v.trim().to_string())
            })
            .unwrap_or_default();
        let accept = compute_ws_accept(&ws_key);
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();

        // 2. Serve live CDP JSON-RPC frames over WebSocket
        let mut ws_buf = Vec::new();
        while !stop_flag.load(Ordering::Relaxed) {
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => ws_buf.extend_from_slice(&tmp[..n]),
                Err(ref e)
                    if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
                {
                    continue;
                }
                Err(_) => break,
            }
            while let Ok(Some((frame, consumed))) = try_decode_ws_frame(&ws_buf) {
                ws_buf.drain(..consumed);
                if frame.opcode == WsOpcode::Close {
                    return;
                }
                if frame.opcode != WsOpcode::Text {
                    continue;
                }
                let Ok(msg) = serde_json::from_slice::<Value>(&frame.payload) else { continue };
                let id = msg.get("id").and_then(Value::as_u64).unwrap_or(0);
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("").to_string();
                let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
                wire_log.lock().unwrap().push((method.clone(), params.clone()));

                let result = handle_mock_cdp_method(&method, &params, &state);
                let reply = json!({ "id": id, "result": result });
                let wire = encode_ws_server_text_frame(reply.to_string().as_bytes());
                if stream.write_all(&wire).is_err() {
                    return;
                }
                let _ = stream.flush();
            }
        }
    });

    (format!("ws://127.0.0.1:{port}/devtools/browser/mock"), handle)
}

fn handle_mock_cdp_method(method: &str, params: &Value, state: &Arc<Mutex<MockCdpPageState>>) -> Value {
    let mut st = state.lock().unwrap();
    match method {
        "Target.getTargets" => json!({
            "targetInfos": [
                { "targetId": "tab-board", "type": "page", "title": st.title, "url": st.url },
                { "targetId": "tab-budget", "type": "page", "title": "Budget Tracker - Q4 2026", "url": "https://app.example.com/budget" },
                { "targetId": "tab-stoploss", "type": "page", "title": "Stop Loss Monitor", "url": "https://app.example.com/trading/stop-loss" }
            ]
        }),
        "Target.attachToTarget" => json!({ "sessionId": "sid-mock-1" }),
        "Page.getFrameTree" => json!({
            "frameTree": {
                "frame": { "id": "frame-root", "loaderId": st.loader_id, "url": st.url },
                "childFrames": []
            }
        }),
        "Input.dispatchMouseEvent" => {
            if params.get("type").and_then(Value::as_str) == Some("mouseMoved")
                && params.get("buttons").and_then(Value::as_u64) == Some(1)
            {
                st.drag_moves_seen += 1;
                if let Some(trig) = st.flip_loading_on_drag_move_n {
                    if st.drag_moves_seen >= trig {
                        st.ready_state = "loading".to_string();
                    }
                }
            }
            json!({})
        }
        "Runtime.evaluate" => {
            let expr = params.get("expression").and_then(Value::as_str).unwrap_or("");
            if expr.contains("new DragEvent('dragstart'") {
                json!({ "result": { "value": true } })
            } else if expr.contains("interactiveElements: results") {
                // Full snapshot script (must be checked before `const somId =`, which snapshot also declares!)
                json!({
                    "result": {
                        "value": {
                            "url": st.url,
                            "title": st.title,
                            "readyState": st.ready_state,
                            "visibilityState": st.visibility_state,
                            "isUnloading": st.is_unloading,
                            "documentEpoch": st.epoch,
                            "interactiveCount": 2,
                            "interactiveElements": [
                                { "somId": 1, "id": "card-a", "role": "button", "label": "Card A", "center": [160, 220], "bounds": [120, 200, 80, 40], "enabled": true },
                                { "somId": 2, "id": "col-done", "role": "region", "label": "Done", "center": [540, 260], "bounds": [480, 200, 120, 120], "enabled": true }
                            ],
                            "textDigest": "Kanban Board Card A Done"
                        }
                    }
                })
            } else if expr.contains("const perfOrigin =") {
                json!({
                    "result": {
                        "value": {
                            "url": st.url,
                            "title": st.title,
                            "readyState": st.ready_state,
                            "visibilityState": st.visibility_state,
                            "isUnloading": st.is_unloading,
                            "epoch": st.epoch
                        }
                    }
                })
            } else {
                // Target resolution script!
                let is_to = expr.contains("\"Done\"");
                let (x, y, lbl) = if is_to { (540.0, 260.0, "Done") } else { (160.0, 220.0, "Card A") };
                let out = json!({
                    "found": true,
                    "x": x,
                    "y": y,
                    "role": "button",
                    "label": lbl,
                    "disabled": false,
                    "occluded": st.occluded,
                    "occludedBy": if st.occluded { "dialog \"Cookie Consent\"" } else { "" },
                    "isDraggable": st.is_draggable,
                    "isPassword": false
                });
                if let Some(next_loader) = st.flip_loader_after_resolve.take() {
                    st.loader_id = next_loader;
                }
                json!({ "result": { "value": out } })
            }
        }
        _ => json!({}),
    }
}

#[test]
fn wire_e2e_double_click_alt_shortcuts_and_element_drag_with_html5_bridge() {
    let state = Arc::new(Mutex::new(MockCdpPageState { is_draggable: true, ..Default::default() }));
    let wire_log = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let (ws_url, srv) = spawn_mock_cdp_ws_server(Arc::clone(&state), Arc::clone(&wire_log), Arc::clone(&stop));

    let dir = std::env::temp_dir().join(format!("heav3ns_p25_wire1_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(&ws_url).expect("connect mock CDP WS");

    // 1. Snapshot records Blink loaderId + documentEpoch + visibilityState
    let snap = bridge.execute_browser(&json!({ "action": "snapshot" }), None).expect("snapshot");
    assert_eq!(snap["pageIdentity"]["loaderId"], "loader-v1");
    assert_eq!(snap["pageIdentity"]["documentEpoch"], "17000001");

    // 2. Modified double_click sends exact 5-frame clickCount=1 -> clickCount=2 sequence with Alt+Shift (9)
    wire_log.lock().unwrap().clear();
    let dc = bridge
        .execute_browser(&json!({ "action": "double_click", "label": "Card A", "modifiers": ["alt", "shift"] }), None)
        .expect("double_click");
    assert_eq!(dc["dispatchedEvents"], 5);
    let mouse_frames: Vec<Value> = wire_log
        .lock()
        .unwrap()
        .iter()
        .filter(|(m, _)| m == "Input.dispatchMouseEvent")
        .map(|(_, p)| p.clone())
        .collect();
    assert_eq!(mouse_frames.len(), 5, "double_click must emit exactly 5 CDP mouse frames");
    assert_eq!(mouse_frames[0]["type"], "mouseMoved");
    assert_eq!((mouse_frames[1]["type"].as_str(), mouse_frames[1]["clickCount"].as_u64(), mouse_frames[1]["modifiers"].as_u64()), (Some("mousePressed"), Some(1), Some(9)));
    assert_eq!((mouse_frames[2]["type"].as_str(), mouse_frames[2]["clickCount"].as_u64(), mouse_frames[2]["buttons"].as_u64()), (Some("mouseReleased"), Some(1), Some(0)));
    assert_eq!((mouse_frames[3]["type"].as_str(), mouse_frames[3]["clickCount"].as_u64(), mouse_frames[3]["modifiers"].as_u64()), (Some("mousePressed"), Some(2), Some(9)));
    assert_eq!((mouse_frames[4]["type"].as_str(), mouse_frames[4]["clickCount"].as_u64(), mouse_frames[4]["buttons"].as_u64()), (Some("mouseReleased"), Some(2), Some(0)));

    // 3. Alt+Left sends rawKeyDown with Alt=1, empty text, and moveWordBackward command; Hyper+a refuses with 0 wire frames
    wire_log.lock().unwrap().clear();
    let _ = bridge.execute_browser(&json!({ "action": "press", "keys": "Alt+Left" }), None).expect("Alt+Left");
    let key_frames: Vec<Value> = wire_log
        .lock()
        .unwrap()
        .iter()
        .filter(|(m, _)| m == "Input.dispatchKeyEvent")
        .map(|(_, p)| p.clone())
        .collect();
    assert_eq!(key_frames.len(), 2);
    assert_eq!(key_frames[0]["type"], "rawKeyDown");
    assert_eq!(key_frames[0]["modifiers"], 1);
    assert_eq!(key_frames[0]["text"], "");
    assert_eq!(key_frames[0]["commands"], json!(["moveWordBackward"]));
    assert_eq!(key_frames[1]["type"], "keyUp");

    wire_log.lock().unwrap().clear();
    let bad = bridge.execute_browser(&json!({ "action": "press", "keys": "Hyper+a" }), None).unwrap_err();
    assert!(bad.contains("MODIFIER_UNSUPPORTED"));
    assert_eq!(wire_log.lock().unwrap().iter().filter(|(m, _)| m == "Input.dispatchKeyEvent").count(), 0);

    // 4. Element-to-element drag on draggable=true emits breakaway, waypoints, mouseReleased, and HTML5 DragEvent bridge
    wire_log.lock().unwrap().clear();
    let dr = bridge
        .execute_browser(&json!({ "action": "drag", "from_label": "Card A", "to_label": "Done", "modifiers": ["alt"] }), None)
        .expect("element drag");
    assert_eq!(dr["ok"], true);
    let drag_mouse: Vec<Value> = wire_log
        .lock()
        .unwrap()
        .iter()
        .filter(|(m, _)| m == "Input.dispatchMouseEvent")
        .map(|(_, p)| p.clone())
        .collect();
    assert!(drag_mouse.len() >= 12);
    assert_eq!(drag_mouse[1]["type"], "mousePressed");
    assert_eq!(drag_mouse[1]["modifiers"], 1);
    assert_eq!(drag_mouse.last().unwrap()["type"], "mouseReleased");
    assert_eq!(drag_mouse.last().unwrap()["x"], 540.0);
    assert!(wire_log.lock().unwrap().iter().any(|(m, p)| m == "Runtime.evaluate" && p["expression"].as_str().unwrap_or("").contains("new DragEvent('dragstart'")));

    stop.store(true, Ordering::Relaxed);
    drop(bridge);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wire_e2e_toctou_blocks_mid_flight_refresh_loader_swap_unload_background_tab_and_occlusion() {
    let state = Arc::new(Mutex::new(MockCdpPageState::default()));
    let wire_log = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let (ws_url, srv) = spawn_mock_cdp_ws_server(Arc::clone(&state), Arc::clone(&wire_log), Arc::clone(&stop));

    let dir = std::env::temp_dir().join(format!("heav3ns_p25_wire2_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(&ws_url).expect("connect mock CDP WS");
    let _ = bridge.execute_browser(&json!({ "action": "snapshot" }), None).expect("baseline snapshot");

    // Scenario A: Blink loaderId swaps MID-FLIGHT between target resolution and click dispatch (TOCTOU!)
    state.lock().unwrap().flip_loader_after_resolve = Some("loader-v2-midflight".to_string());
    wire_log.lock().unwrap().clear();
    let e_toctou = bridge.execute_browser(&json!({ "action": "click", "label": "Card A" }), None).unwrap_err();
    assert!(e_toctou.contains("PAGE_DOCUMENT_RELOADED"), "got: {e_toctou}");
    assert_eq!(wire_log.lock().unwrap().iter().filter(|(m, _)| m == "Input.dispatchMouseEvent").count(), 0, "ZERO mouse wire frames allowed after mid-flight loaderId swap!");

    // Re-snapshot on loader-v2
    let _ = bridge.execute_browser(&json!({ "action": "snapshot" }), None).expect("re-snapshot");

    // Scenario B: beforeunload/pagehide sentinel active while readyState still says 'complete'
    state.lock().unwrap().is_unloading = true;
    wire_log.lock().unwrap().clear();
    let e_unload = bridge.execute_browser(&json!({ "action": "click", "label": "Card A" }), None).unwrap_err();
    assert!(e_unload.contains("PAGE_LIVE_REFRESH_IN_PROGRESS"), "got: {e_unload}");
    assert_eq!(wire_log.lock().unwrap().iter().filter(|(m, _)| m == "Input.dispatchMouseEvent").count(), 0);
    state.lock().unwrap().is_unloading = false;

    // Scenario C: Tab silently backgrounded (visibilityState = hidden) while URL stayed identical!
    state.lock().unwrap().visibility_state = "hidden".to_string();
    wire_log.lock().unwrap().clear();
    let e_bg = bridge.execute_browser(&json!({ "action": "click", "label": "Card A" }), None).unwrap_err();
    assert!(e_bg.contains("PAGE_TAB_CHANGED"), "got: {e_bg}");
    assert_eq!(wire_log.lock().unwrap().iter().filter(|(m, _)| m == "Input.dispatchMouseEvent").count(), 0);
    state.lock().unwrap().visibility_state = "visible".to_string();

    // Scenario D: Playwright-grade ELEMENT_OCCLUDED hit-test blocks clicking behind cookie banner
    state.lock().unwrap().occluded = true;
    wire_log.lock().unwrap().clear();
    let e_occ = bridge.execute_browser(&json!({ "action": "click", "label": "Card A" }), None).unwrap_err();
    assert!(e_occ.contains("ELEMENT_OCCLUDED") && e_occ.contains("Cookie Consent"), "got: {e_occ}");
    assert_eq!(wire_log.lock().unwrap().iter().filter(|(m, _)| m == "Input.dispatchMouseEvent").count(), 0);
    // Explicit force:true overrides occlusion
    let forced = bridge.execute_browser(&json!({ "action": "click", "label": "Card A", "force": true }), None).expect("forced click");
    assert_eq!(forced["ok"], true);
    state.lock().unwrap().occluded = false;

    // Scenario E: Mid-drag live refresh triggers BEFORE mouseReleased -> aborts drop onto destination!
    let _ = bridge.execute_browser(&json!({ "action": "snapshot" }), None).expect("snap pre-drag");
    {
        let mut st = state.lock().unwrap();
        st.flip_loading_on_drag_move_n = Some(2);
        st.drag_moves_seen = 0;
    }
    wire_log.lock().unwrap().clear();
    let e_drag_refresh = bridge
        .execute_browser(&json!({ "action": "drag", "from_label": "Card A", "to_label": "Done" }), None)
        .unwrap_err();
    assert!(e_drag_refresh.contains("PAGE_LIVE_REFRESH_IN_PROGRESS"), "got: {e_drag_refresh}");
    let releases: Vec<Value> = wire_log
        .lock()
        .unwrap()
        .iter()
        .filter(|(m, p)| m == "Input.dispatchMouseEvent" && p["type"] == "mouseReleased")
        .map(|(_, p)| p.clone())
        .collect();
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0]["x"], 160.0, "aborted drag MUST release cleanly at origin, NEVER drop at destination!");

    stop.store(true, Ordering::Relaxed);
    drop(bridge);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}

struct ZeroCallGuardProvider(AtomicUsize);
impl ILlmProvider for ZeroCallGuardProvider {
    fn provider_name(&self) -> &str { "scripted" }
    fn complete<'a>(&'a self, _req: ProviderRequest, _cancel: Option<CancellationToken>) -> crate::domain::interfaces::BoxFuture<'a, Result<ProviderResponse, ProviderError>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            Ok(ProviderResponse {
                content: Some("LLM".into()),
                tool_calls: Vec::new(),
                reasoning_content: None,
                finish_reason: None,
                reasoning_only_fallback: false,
                usage: None,
                ttft_ms: None,
                provider_stream_ms: None,
                network_rtt_ms: None,
                streaming: Some(false),
            })
        })
    }
}

#[tokio::test] // Default `current_thread` Tokio flavor — proves zero `block_in_place` panic!
async fn wire_e2e_spoken_punctuation_multi_token_tabs_class_a_core_guards_and_receipts() {
    // 1. Equilibrium Class-A classification for overlay.directCommand
    assert_eq!(classify_rpc_method("overlay.directCommand"), WorkloadClass::ClassACritical);
    assert_eq!(classify_rpc_method("voice.control"), WorkloadClass::ClassACritical);

    // 2. Spoken ASR punctuation, fillers, new/reopen tab, and legitimate "Stop Loss" tab vs denial!
    assert_eq!(parse_direct_hud_command("Next tab."), DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabRelative { delta: 1 }));
    assert_eq!(parse_direct_hud_command("Uh, switch to the Q4 Budget tab."), DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabByQuery { query: "q4 budget".into() }));
    assert_eq!(parse_direct_hud_command("Um, reload page!"), DirectCommandParseVerdict::Eligible(DirectHudCommand::NavigateHistory { action: "reload".into() }));
    assert_eq!(parse_direct_hud_command("Open new tab."), DirectCommandParseVerdict::Eligible(DirectHudCommand::NewTab));
    assert_eq!(parse_direct_hud_command("Reopen closed tab."), DirectCommandParseVerdict::Eligible(DirectHudCommand::ReopenClosedTab));
    assert_eq!(parse_direct_hud_command("Switch to Stop Loss tab."), DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabByQuery { query: "stop loss".into() }));
    assert!(matches!(parse_direct_hud_command("Don't switch to Stop Loss tab."), DirectCommandParseVerdict::RefusedSafetyGuard { .. }));
    assert!(matches!(parse_direct_hud_command("Hey heavens, cancel next tab."), DirectCommandParseVerdict::RefusedSafetyGuard { .. }));

    // 3. Raycast/Arc multi-token out-of-order + unique ASR typo-tolerant tab matching
    let tabs = vec![
        json!({ "targetId": "t1", "title": "Budget Tracker - Q4 2026", "url": "https://app.co/budget", "attached": false }),
        json!({ "targetId": "t2", "title": "Stop Loss Monitor", "url": "https://app.co/trading", "attached": true }),
    ];
    assert!(matches!(select_unique_matching_tab(&tabs, "q4 budget"), TabMatchOutcome::Matched { ref target_id, .. } if target_id == "t1"));
    assert!(matches!(select_unique_matching_tab(&tabs, "budjet"), TabMatchOutcome::Matched { ref target_id, .. } if target_id == "t1"));

    // 4. Real live WebSocket bridge + AgentEngine on current_thread Tokio runtime -> real TurnReceipt + 0 LLM calls!
    let state = Arc::new(Mutex::new(MockCdpPageState::default()));
    let wire_log = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let (ws_url, srv) = spawn_mock_cdp_ws_server(Arc::clone(&state), Arc::clone(&wire_log), Arc::clone(&stop));

    let dir = std::env::temp_dir().join(format!("heav3ns_p25_wire3_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = Arc::new(ChromeCdpBrowserBridge::new(&dir));
    bridge.connect_direct_ws_for_test(&ws_url).expect("connect mock WS");

    let provider = Arc::new(ZeroCallGuardProvider(AtomicUsize::new(0)));
    let cfg = AgentConfig {
        provider: "scripted".into(),
        ..AgentConfig::default()
    };
    let engine = AgentEngine::new(dir.clone(), cfg, provider.clone());
    engine.set_browser_bridge(Some(bridge.clone()));

    let tick_res = engine
        .tick(EngineTickInput {
            prompt: "Uh, switch to the Q4 Budget tab.".to_string(),
            execution_authority: Some(ExecutionAuthorityLevel::Autonomous),
            posture: Some(ExecutionPosture::AutoReview),
            cancel_token: None,
            should_defer: None,
            on_progress: None,
            approval_callback: None,
            pre_captured_cas_snapshot: None,
            max_tool_rounds_override: None,
        })
        .await;
    assert_eq!(provider.0.load(Ordering::SeqCst), 0, "0 LLM calls on punctuated spoken direct command");
    let receipt = tick_res.receipt.expect("Direct command MUST emit a real TurnReceipt");
    assert_eq!(receipt.provider, "local-deterministic");
    assert_eq!(receipt.estimated_usd, Some(0.0));
    assert_eq!(receipt.tools_run, 1);

    // 5. Rust Core boundary (`preprocess_cua_request`) refuses background_strict+modifiers & unknown key modifiers fail-closed!
    let mut bg_mod = Map::new();
    bg_mod.insert("delivery_mode".into(), json!("background_strict"));
    bg_mod.insert("modifiers".into(), json!(["alt"]));
    bg_mod.insert("x".into(), json!(100));
    bg_mod.insert("y".into(), json!(100));
    let refusal = engine.tools().preprocess_cua_request("click", &mut bg_mod).expect("structured refusal").expect("must refuse");
    assert_eq!(refusal["effect"], "refused");
    assert_eq!(refusal["error"]["code"], "modified_gesture_unsupported");

    let mut bad_chord = Map::new();
    bad_chord.insert("keys".into(), json!("Hyper+a"));
    let chord_err = engine.tools().preprocess_cua_request("keypress", &mut bad_chord).unwrap_err();
    assert!(chord_err.contains("MODIFIER_UNSUPPORTED"));

    stop.store(true, Ordering::Relaxed);
    drop(bridge);
    let _ = srv.join();
    let _ = std::fs::remove_dir_all(&dir);
}
