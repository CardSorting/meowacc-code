// [LAYER: CORE]
//! Pass 26 True Level-4 (`E4`) Real Hardware & Real Browser Engine Verification Suite:
//! 1. Launches an isolated ephemeral **real Google Chrome (`--headless=new`)** instance and drives
//!    `ChromeCdpBrowserBridge` over real Blink CDP WebSockets against real HTML5 DOM, real
//!    `Alt+Shift` double-clicks, real `Alt+Left` shortcuts, real HTML5 `[draggable="true"]`
//!    DataTransfer drags, real **Closed Shadow DOM** (`mode: "closed"`) occlusion + piercing,
//!    and real **`<canvas>` / WebGL** framebuffer pixel-delta verification (`Page.captureScreenshot`).
//! 2. Verifies real Blink multi-tab switching, URL drift (`PAGE_IDENTITY_CHANGED`), same-URL
//!    `location.reload()` (`PAGE_DOCUMENT_RELOADED`), streaming slow-reload (`PAGE_LIVE_REFRESH_IN_PROGRESS`),
//!    and real backgrounded tabs (`visibilityState === "hidden"` -> `PAGE_TAB_CHANGED`).
//! 3. On macOS, verifies sanctioned TCC pre-flight (`probe_macos_tcc_status`) and runs a
//!    zero-side-effect live WindowServer `CGEventPost(kCGHIDEventTap)` -> `CGEventTapCreate`
//!    loopback proof (`E4`) when Accessibility/PostEvent/ListenEvent permissions are granted.

use crate::domain::interfaces::IBrowserBridge;
use crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge;
use crate::infrastructure::os_desktop_driver::probe_os_desktop_capabilities;
use crate::plumbing::cdp_protocol::parse_devtools_active_port;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

static CHROME_RUN_SEQ: AtomicUsize = AtomicUsize::new(1);

struct LiveChromeGuard {
    child: Child,
    profile_dir: PathBuf,
    ws_url: String,
}

impl Drop for LiveChromeGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.profile_dir);
    }
}

fn find_chrome_binary() -> Option<PathBuf> {
    if let Ok(env_bin) = std::env::var("HEAV3NS_CHROME_BIN") {
        let p = PathBuf::from(env_bin);
        if p.exists() {
            return Some(p);
        }
    }
    for cand in [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    ] {
        let p = PathBuf::from(cand);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn launch_isolated_real_chrome() -> Option<LiveChromeGuard> {
    let bin = find_chrome_binary()?;
    let seq = CHROME_RUN_SEQ.fetch_add(1, Ordering::Relaxed);
    let profile_dir = std::env::temp_dir().join(format!("heav3ns_p26_chrome_{}_{}", std::process::id(), seq));
    let _ = std::fs::remove_dir_all(&profile_dir);
    std::fs::create_dir_all(&profile_dir).ok()?;

    let mut child = Command::new(&bin)
        .args([
            "--headless=new",
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-sync",
            "--disable-extensions",
            "--disable-default-apps",
            "--mute-audio",
            "--window-size=1280,800",
        ])
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let active_port_file = profile_dir.join("DevToolsActivePort");
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        if let Ok(raw) = std::fs::read_to_string(&active_port_file) {
            if let Some((port, path)) = parse_devtools_active_port(&raw) {
                let ws_url = format!("ws://127.0.0.1:{port}{path}");
                return Some(LiveChromeGuard { child, profile_dir, ws_url });
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&profile_dir);
    panic!("Real Chrome launched from {} but did not write DevToolsActivePort within 12s", bin.display());
}

struct LoopbackHttpFixture {
    base_url: String,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for LoopbackHttpFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn spawn_local_html_fixture() -> LoopbackHttpFixture {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback HTTP fixture");
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);

    let handle = std::thread::spawn(move || {
        while !stop_bg.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    std::thread::spawn(move || {
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let path = req
                            .lines()
                            .next()
                            .and_then(|l| l.split_whitespace().nth(1))
                            .unwrap_or("/");
                        if path == "/slow-reload" {
                            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<!doctype html><html><head><title>Slow Reload</title></head><body><button id=\"slow-btn\">Wait</button>";
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.flush();
                            std::thread::sleep(Duration::from_millis(900));
                            let _ = stream.write_all(b"</body></html>");
                            let _ = stream.flush();
                            return;
                        }
                        let body = fixture_html_for_path(path);
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                    });
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(8));
                }
                Err(_) => break,
            }
        }
    });

    LoopbackHttpFixture {
        base_url: format!("http://127.0.0.1:{port}"),
        stop,
        handle: Some(handle),
    }
}

fn fixture_html_for_path(path: &str) -> &'static str {
    match path {
        "/input-fidelity" => r#"<!doctype html><html><head><title>Input Fidelity Lab</title><style>
body{margin:0;padding:24px;font-family:sans-serif;background:#111;color:#fff}
#dbl-target{position:fixed;left:40px;top:40px;width:180px;height:48px}
#probe-input{position:fixed;left:260px;top:40px;width:220px;height:36px}
#card-a{position:fixed;left:40px;top:140px;width:160px;height:60px;background:#2563eb;display:flex;align-items:center;justify-content:center}
#col-done{position:fixed;left:360px;top:140px;width:220px;height:140px;background:#14532d;display:flex;align-items:center;justify-content:center}
</style></head><body>
<button id="dbl-target">Action Target</button>
<input id="probe-input" type="text" value="" aria-label="Shortcut Probe"/>
<div id="card-a" draggable="true" role="button" aria-label="Card A">Card A</div>
<div id="col-done" role="region" aria-label="Done">Done</div>
<script>
window.__dbl = { count: 0, detail: 0, altKey: false, shiftKey: false };
window.__keys = [];
window.__dropped = '';
document.getElementById('dbl-target').addEventListener('dblclick', (e) => {
  window.__dbl = { count: window.__dbl.count + 1, detail: e.detail, altKey: e.altKey, shiftKey: e.shiftKey };
});
window.addEventListener('keydown', (e) => {
  window.__keys.push({ key: e.key, code: e.code, altKey: e.altKey });
  if (e.altKey) e.preventDefault();
});
const card = document.getElementById('card-a');
const done = document.getElementById('col-done');
card.addEventListener('dragstart', (e) => { if (e.dataTransfer) e.dataTransfer.setData('text/plain', 'card-42'); });
done.addEventListener('dragover', (e) => e.preventDefault());
done.addEventListener('drop', (e) => {
  e.preventDefault();
  window.__dropped = (e.dataTransfer && e.dataTransfer.getData('text/plain')) || 'dropped';
  done.textContent = 'Done: ' + window.__dropped;
});
</script></body></html>"#,
        "/closed-shadow" => r#"<!doctype html><html><head><title>Closed Shadow Lab</title><style>
body{margin:0;padding:0;background:#0f172a;color:#fff;font-family:sans-serif}
#covered-btn{position:fixed;left:100px;top:100px;width:160px;height:52px}
</style></head><body>
<button id="covered-btn">Confirm Order</button>
<x-closed-gate id="gate-host"></x-closed-gate>
<script>
window.__coveredClicks = 0;
window.__closedShadowClicks = 0;
document.getElementById('covered-btn').addEventListener('click', () => { window.__coveredClicks++; });
class XClosedGate extends HTMLElement {
  constructor() {
    super();
    const sr = this.attachShadow({ mode: 'closed' });
    sr.innerHTML = `
      <style>
        #gate-overlay { position: fixed; left: 80px; top: 80px; width: 220px; height: 100px; background: rgba(220,38,38,0.92); color: #fff; display: flex; align-items: center; justify-content: center; z-index: 9999; }
        #secret-btn { position: fixed; left: 100px; top: 300px; width: 180px; height: 48px; background: #16a34a; color: #fff; border: none; }
      </style>
      <div id="gate-overlay" role="dialog" aria-modal="true" aria-label="Closed Privacy Gate">Closed Privacy Gate</div>
      <button id="secret-btn" aria-label="Unlock Vault">Unlock Vault</button>
    `;
    sr.getElementById('secret-btn').addEventListener('click', () => { window.__closedShadowClicks++; });
  }
}
customElements.define('x-closed-gate', XClosedGate);
</script></body></html>"#,
        "/canvas-webgl" => r#"<!doctype html><html><head><title>Canvas WebGL Lab</title><style>
body{margin:0;padding:0;background:#111827}
#board-canvas{position:fixed;left:40px;top:40px;width:520px;height:320px;border:1px solid #334155}
#gl-canvas{position:fixed;left:600px;top:40px;width:260px;height:180px;border:1px solid #334155}
#canvas-modal{display:none;position:fixed;left:20px;top:20px;width:560px;height:360px;background:rgba(15,23,42,0.92);color:#fff;z-index:5000;align-items:center;justify-content:center}
</style></head><body>
<canvas id="board-canvas" width="520" height="320" data-renderer="canvas_2d"></canvas>
<canvas id="gl-canvas" width="260" height="180" data-renderer="webgl"></canvas>
<x-closed-canvas id="closed-canvas-host"></x-closed-canvas>
<div id="canvas-modal" role="dialog" aria-modal="true" aria-label="Canvas Blocker">Canvas Blocker</div>
<script>
window.__closedCanvasMoves = 0;
class XClosedCanvas extends HTMLElement {
  constructor() {
    super();
    const sr = this.attachShadow({ mode: 'closed' });
    sr.innerHTML = `<canvas id="closed-gl-canvas" width="320" height="180" data-renderer="webgl" style="position:fixed;left:600px;top:260px;width:320px;height:180px;border:1px solid #334155"></canvas>`;
    const c = sr.getElementById('closed-gl-canvas');
    const c2 = c.getContext('2d');
    let cx = 40, cy = 70, down = false;
    const draw = () => { c2.fillStyle = '#1e1b4b'; c2.fillRect(0, 0, c.width, c.height); c2.fillStyle = '#f59e0b'; c2.fillRect(cx, cy, 48, 48); };
    draw();
    c.addEventListener('mousedown', () => { down = true; });
    window.addEventListener('mousemove', (e) => {
      if (!down) return;
      const r = c.getBoundingClientRect();
      cx = Math.max(0, Math.min(c.width - 48, e.clientX - r.left - 24));
      cy = Math.max(0, Math.min(c.height - 48, e.clientY - r.top - 24));
      window.__closedCanvasMoves++;
      draw();
    });
    window.addEventListener('mouseup', () => { down = false; });
  }
}
customElements.define('x-closed-canvas', XClosedCanvas);
const bc = document.getElementById('board-canvas');
const ctx = bc.getContext('2d');
let box = { x: 60, y: 120, w: 72, h: 72, dragging: false };
window.__canvasMoves = 0;
function draw2d() {
  ctx.fillStyle = '#0f172a';
  ctx.fillRect(0, 0, bc.width, bc.height);
  ctx.fillStyle = '#38bdf8';
  ctx.fillRect(box.x, box.y, box.w, box.h);
}
draw2d();
bc.addEventListener('mousedown', (e) => { box.dragging = true; });
window.addEventListener('mousemove', (e) => {
  if (!box.dragging) return;
  const r = bc.getBoundingClientRect();
  box.x = Math.max(0, Math.min(bc.width - box.w, e.clientX - r.left - box.w / 2));
  box.y = Math.max(0, Math.min(bc.height - box.h, e.clientY - r.top - box.h / 2));
  window.__canvasMoves++;
  draw2d();
});
window.addEventListener('mouseup', () => { box.dragging = false; });

const glc = document.getElementById('gl-canvas');
const gl = glc.getContext('webgl') || glc.getContext('webgl2');
const gl2d = gl ? null : glc.getContext('2d');
let glPhase = 0;
function renderGl() {
  if (gl) {
    gl.clearColor(glPhase % 2 === 0 ? 0.85 : 0.10, glPhase % 2 === 0 ? 0.15 : 0.82, 0.25, 1.0);
    gl.clear(gl.COLOR_BUFFER_BIT);
  } else if (gl2d) {
    gl2d.fillStyle = glPhase % 2 === 0 ? '#dc2626' : '#16a34a';
    gl2d.fillRect(0, 0, glc.width, glc.height);
  }
}
renderGl();
glc.addEventListener('click', () => { glPhase++; renderGl(); });
</script></body></html>"#,
        "/page-a" => r#"<!doctype html><html><head><title>Main Board</title></head><body><h1>Main Board</h1><button id="act-btn">Run Action</button><script>window.__clicks=0;document.getElementById('act-btn').addEventListener('click',()=>{window.__clicks++;});</script></body></html>"#,
        "/page-b" => r#"<!doctype html><html><head><title>Drifted Checkout</title></head><body><h1>Drifted Checkout</h1><button id="act-btn">Run Action</button><script>window.__clicks=0;document.getElementById('act-btn').addEventListener('click',()=>{window.__clicks++;});</script></body></html>"#,
        "/budget" => r#"<!doctype html><html><head><title>Budget Tracker - Q4 2026</title></head><body><h1>Budget Tracker</h1></body></html>"#,
        "/stop-loss" => r#"<!doctype html><html><head><title>Stop Loss Monitor</title></head><body><h1>Stop Loss Monitor</h1></body></html>"#,
        _ => r#"<!doctype html><html><head><title>Default</title></head><body><p>OK</p></body></html>"#,
    }
}

fn connect_real_chrome_bridge(ws_url: &str, name: &str) -> ChromeCdpBrowserBridge {
    let dir = std::env::temp_dir().join(format!("heav3ns_p26_ws_{name}_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let bridge = ChromeCdpBrowserBridge::new(&dir);
    bridge.connect_direct_ws_for_test(ws_url).expect("connect ChromeCdpBrowserBridge to real Chrome");
    bridge
}

fn eval_result(bridge: &ChromeCdpBrowserBridge, expr: &str) -> Value {
    bridge
        .execute_browser(&json!({ "action": "eval", "expression": expr }), None)
        .expect("eval")["result"]
        .clone()
}

/// Navigates the test Chrome instance to our loopback HTTP fixture without weakening
/// production `validate_navigation_url` SSRF defenses, then calls `bridge.execute_browser("snapshot")`.
fn load_fixture_page(bridge: &ChromeCdpBrowserBridge, url: &str) {
    let _ = bridge.execute_browser(&json!({ "action": "snapshot" }), None);
    {
        let mut g = bridge.lock_conn_for_test();
        let conn = g.as_mut().expect("connected real Chrome CDP");
        let sid = conn.attached_session_id.clone().expect("attached CDP session");
        let _ = conn.send_cdp("Page.navigate", json!({ "url": url }), Some(&sid), Duration::from_secs(5), None);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(v) = bridge.execute_browser(
            &json!({ "action": "eval", "expression": "JSON.stringify({u:location.href,r:document.readyState})" }),
            None,
        ) {
            if let Some(s) = v["result"].as_str() {
                if s.contains(url) && s.contains("complete") {
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let _ = bridge.execute_browser(&json!({ "action": "snapshot" }), None).expect("snapshot after fixture load");
}

fn open_fixture_tab(bridge: &ChromeCdpBrowserBridge, url: &str) -> String {
    let mut g = bridge.lock_conn_for_test();
    let conn = g.as_mut().expect("connected real Chrome CDP");
    let created = conn
        .send_cdp("Target.createTarget", json!({ "url": url }), None, Duration::from_secs(5), None)
        .expect("Target.createTarget fixture tab");
    created["targetId"].as_str().unwrap_or("").to_string()
}

#[test]
fn e4_real_google_chrome_double_click_alt_shortcuts_html5_drag_closed_shadow_and_canvas_webgl() {
    let Some(chrome) = launch_isolated_real_chrome() else {
        eprintln!("SKIP: Google Chrome / Chromium binary not found on host");
        return;
    };
    let fixture = spawn_local_html_fixture();
    let bridge = connect_real_chrome_bridge(&chrome.ws_url, "input_surface");

    // 1. Real Blink double_click with Alt+Shift + Alt+Left shortcut + HTML5 DataTransfer drag
    load_fixture_page(&bridge, &format!("{}/input-fidelity", fixture.base_url));
    let dc = bridge
        .execute_browser(&json!({ "action": "double_click", "selector": "#dbl-target", "modifiers": ["alt", "shift"] }), None)
        .expect("real Chrome double_click");
    assert_eq!(dc["dispatchedEvents"], 5);
    let dbl = eval_result(&bridge, "window.__dbl");
    assert_eq!(dbl["count"], 1, "real Chrome dblclick must fire: {dbl}");
    assert_eq!(dbl["detail"], 2);
    assert_eq!(dbl["altKey"], true);
    assert_eq!(dbl["shiftKey"], true);

    let _ = bridge.execute_browser(&json!({ "action": "click", "selector": "#probe-input" }), None).expect("focus input");
    let _ = bridge.execute_browser(&json!({ "action": "press", "keys": "Alt+Left" }), None).expect("real Chrome Alt+Left");
    let keys = eval_result(&bridge, "window.__keys");
    let keys_arr = keys.as_array().expect("keys array");
    assert!(keys_arr.iter().any(|k| k["key"] == "ArrowLeft" && k["altKey"] == true), "real Chrome must deliver Alt+ArrowLeft: {keys}");
    assert_eq!(eval_result(&bridge, "document.getElementById('probe-input').value"), "");

    let drag = bridge
        .execute_browser(&json!({ "action": "drag", "from_label": "Card A", "to_label": "Done" }), None)
        .expect("real Chrome HTML5 drag");
    assert_eq!(drag["ok"], true);
    assert_eq!(eval_result(&bridge, "window.__dropped"), "card-42", "real HTML5 DataTransfer payload must transfer on drop");

    // 2. Real Blink Closed Shadow DOM (`mode: 'closed'`) occlusion detection AND piercing click!
    load_fixture_page(&bridge, &format!("{}/closed-shadow", fixture.base_url));
    let err_closed_occ = bridge
        .execute_browser(&json!({ "action": "click", "selector": "#covered-btn" }), None)
        .expect_err("Blink DOM.getNodeForLocation must block click occluded by closed Shadow DOM modal");
    assert!(err_closed_occ.contains("ELEMENT_OCCLUDED"), "unexpected error: {err_closed_occ}");
    assert_eq!(eval_result(&bridge, "window.__coveredClicks"), 0, "0 clicks must reach occluded light-DOM button");

    let pierced = bridge
        .execute_browser(&json!({ "action": "click", "label": "Unlock Vault" }), None)
        .expect("CDP DOM.getDocument(pierce: true) must locate & click button inside closed Shadow DOM");
    assert_eq!(pierced["target"]["closedShadowPierced"], true);
    assert_eq!(eval_result(&bridge, "window.__closedShadowClicks"), 1, "closed-shadow button click must register");

    // 3. Real Blink <canvas> 2D drag & WebGL click verified via clipped Page.captureScreenshot pixel delta (ZERO DOM mutations!)
    load_fixture_page(&bridge, &format!("{}/canvas-webgl", fixture.base_url));
    let cdrag = bridge
        .execute_browser(&json!({ "action": "drag", "from": [136, 196], "to": [420, 210] }), None)
        .expect("real Blink 2D canvas drag");
    assert_eq!(cdrag["surfaceVerification"]["surfaceKind"], "canvas_2d");
    assert_eq!(cdrag["surfaceVerification"]["visualDeltaVerified"], true, "clipped PNG delta must verify canvas drag: {cdrag}");
    let sigs = cdrag["transitionVerdict"]["signals"].as_array().cloned().unwrap_or_default();
    assert!(sigs.iter().any(|s| s == "canvas_visual_delta"), "canvas visual delta signal expected: {cdrag}");
    assert_eq!(cdrag["transitionVerdict"]["outcomeClass"], "useful");
    assert!(eval_result(&bridge, "window.__canvasMoves").as_u64().unwrap_or(0) >= 4);

    let gl_click = bridge
        .execute_browser(&json!({ "action": "click", "x": 720, "y": 130 }), None)
        .expect("real Blink WebGL canvas click");
    assert_eq!(gl_click["surfaceVerification"]["surfaceKind"], "webgl");
    assert_eq!(gl_click["surfaceVerification"]["visualDeltaVerified"], true, "clipped PNG delta must verify WebGL click: {gl_click}");

    // Closed-Shadow WebGL/Canvas drag target (Figma-style closed shadow host + canvas, ZERO DOM mutations!)
    let closed_cv_drag = bridge
        .execute_browser(&json!({ "action": "drag", "from": [664, 354], "to": [860, 380] }), None)
        .expect("real Blink closed-shadow canvas drag");
    assert_eq!(closed_cv_drag["fromTarget"]["cdpHitNode"]["insideClosedShadow"], true);
    assert_eq!(closed_cv_drag["surfaceVerification"]["surfaceKind"], "webgl");
    assert_eq!(closed_cv_drag["surfaceVerification"]["visualDeltaVerified"], true, "closed-shadow canvas drag must verify visual framebuffer delta: {closed_cv_drag}");
    assert!(eval_result(&bridge, "window.__closedCanvasMoves").as_u64().unwrap_or(0) >= 4);

    // Overlay dropped above <canvas> MUST still fail closed with ELEMENT_OCCLUDED!
    let _ = eval_result(&bridge, "document.getElementById('canvas-modal').style.display = 'flex'; true");
    let occ_canvas = bridge
        .execute_browser(&json!({ "action": "click", "selector": "#board-canvas" }), None)
        .expect_err("modal covering <canvas> must block with ELEMENT_OCCLUDED");
    assert!(occ_canvas.contains("ELEMENT_OCCLUDED"), "unexpected error: {occ_canvas}");
    assert!(Path::new(&chrome.profile_dir).exists());
}

#[test]
fn e4_real_google_chrome_page_identity_fence_multi_tab_live_reload_and_background_tab() {
    let Some(chrome) = launch_isolated_real_chrome() else {
        eprintln!("SKIP: Google Chrome / Chromium binary not found on host");
        return;
    };
    let fixture = spawn_local_html_fixture();
    let bridge = connect_real_chrome_bridge(&chrome.ws_url, "page_fence");

    load_fixture_page(&bridge, &format!("{}/page-a", fixture.base_url));
    let budget_tid = open_fixture_tab(&bridge, &format!("{}/budget", fixture.base_url));
    let _ = open_fixture_tab(&bridge, &format!("{}/stop-loss", fixture.base_url));
    std::thread::sleep(Duration::from_millis(350));

    // 1. Multi-tab switching on real Chrome tabs
    let sw1 = bridge
        .execute_browser(&json!({ "action": "switch_tab_by_query", "query": "budget" }), None)
        .expect("switch budget");
    assert_eq!(sw1["targetId"], budget_tid);
    let sw2 = bridge
        .execute_browser(&json!({ "action": "switch_tab_by_query", "query": "stop loss" }), None)
        .expect("switch stop loss");
    assert!(sw2["title"].as_str().unwrap_or("").contains("Stop Loss"));
    let sw_main = bridge
        .execute_browser(&json!({ "action": "switch_tab_by_query", "query": "main board" }), None)
        .expect("switch main board");
    let main_tid = sw_main["targetId"].as_str().unwrap_or("").to_string();
    let snap_a = bridge.execute_browser(&json!({ "action": "snapshot" }), None).expect("snap page-a");
    assert!(!snap_a["pageIdentity"]["loaderId"].as_str().unwrap_or("").is_empty());

    // 2. Real same-URL location.reload() -> Blink DocumentLoader + timeOrigin swap -> blocked!
    let _ = eval_result(&bridge, "setTimeout(() => location.reload(), 10); true");
    std::thread::sleep(Duration::from_millis(350));
    let reload_err = bridge
        .execute_browser(&json!({ "action": "click", "selector": "#act-btn" }), None)
        .expect_err("real Blink same-URL reload must block stale click");
    assert!(
        reload_err.contains("PAGE_DOCUMENT_RELOADED") || reload_err.contains("PAGE_LIVE_REFRESH_IN_PROGRESS"),
        "unexpected error: {reload_err}"
    );
    assert_eq!(eval_result(&bridge, "window.__clicks"), 0);

    // Re-observe fresh page-a, then drift URL to /page-b behind bridge's back -> PAGE_IDENTITY_CHANGED
    let _ = bridge.execute_browser(&json!({ "action": "snapshot" }), None).expect("re-snap page-a");
    let _ = eval_result(&bridge, "location.pathname = '/page-b'; true");
    std::thread::sleep(Duration::from_millis(350));
    let url_err = bridge
        .execute_browser(&json!({ "action": "click", "selector": "#act-btn" }), None)
        .expect_err("real URL drift must block click");
    assert!(url_err.contains("PAGE_IDENTITY_CHANGED"), "unexpected error: {url_err}");
    assert_eq!(eval_result(&bridge, "window.__clicks"), 0);

    // 3. Real live slow-loading refresh (streaming HTML keeps readyState === 'loading') -> PAGE_LIVE_REFRESH_IN_PROGRESS
    let _ = bridge.execute_browser(&json!({ "action": "snapshot" }), None).expect("snap page-b");
    let _ = eval_result(&bridge, "location.pathname = '/slow-reload'; true");
    std::thread::sleep(Duration::from_millis(160));
    let slow_err = bridge
        .execute_browser(&json!({ "action": "click", "selector": "#slow-btn" }), None)
        .expect_err("streaming slow reload must block click");
    assert!(
        slow_err.contains("PAGE_LIVE_REFRESH_IN_PROGRESS") || slow_err.contains("PAGE_IDENTITY_CHANGED"),
        "unexpected error: {slow_err}"
    );

    // 4. Real backgrounded tab (`Target.activateTarget` activates Budget while bridge still targets main_tid)
    std::thread::sleep(Duration::from_millis(850));
    let _ = bridge.execute_browser(&json!({ "action": "snapshot" }), None).expect("re-snap main");
    {
        let mut g = bridge.lock_conn_for_test();
        if let Some(conn) = g.as_mut() {
            let _ = conn.send_cdp("Target.activateTarget", json!({ "targetId": budget_tid }), None, Duration::from_secs(3), None);
        }
    }
    std::thread::sleep(Duration::from_millis(180));
    let bg_err = bridge
        .execute_browser(&json!({ "action": "click", "selector": "#slow-btn" }), None)
        .expect_err("backgrounded tab (visibilityState === hidden) must refuse click");
    assert!(bg_err.contains("PAGE_TAB_CHANGED"), "unexpected error: {bg_err}");
    assert!(!main_tid.is_empty());
}

#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
#[test]
fn e4_real_macos_windowserver_cgevent_tap_loopback_and_tcc_preflight() {
    use crate::infrastructure::macos_tcc_and_cgevent::{
        probe_macos_tcc_status, run_live_windowserver_cgevent_loopback_probe,
    };

    let caps = probe_os_desktop_capabilities();
    assert!(caps["macosTcc"].is_object(), "probe_os_desktop_capabilities must report macosTcc");
    let zero_tcc = caps["macosTcc"]["zeroTccCapabilities"].as_array().expect("zeroTccCapabilities array");
    assert!(zero_tcc.iter().any(|v| v == "chrome_cdp_browser_automation"));

    let tcc = probe_macos_tcc_status();
    let probe = run_live_windowserver_cgevent_loopback_probe().expect("WindowServer loopback probe");
    if tcc.ready_for_windowserver_loopback {
        assert_eq!(probe["evidenceLevel"], "E4_live_windowserver_tap_verified", "probe: {probe}");
        assert_eq!(probe["windowServerLoopbackVerified"], true, "probe: {probe}");
        assert_eq!(probe["doubleClickAltShiftVerified"], true, "probe: {probe}");
        assert_eq!(probe["altLeftShortcutVerified"], true, "probe: {probe}");
        assert_eq!(probe["flagsChangedTransitionsVerified"], true, "probe: {probe}");
        assert_eq!(probe["dragCorrelatedEventNumberVerified"], true, "probe: {probe}");
        assert_eq!(probe["modifiedSmoothScrollVerified"], true, "probe: {probe}");
        assert_eq!(probe["swallowedZeroDesktopSideEffects"], true, "probe: {probe}");
    } else {
        // Honest fail-closed reporting on headless CI runners without TCC grants
        assert_eq!(probe["windowServerLoopbackVerified"], false);
        assert!(!tcc.remediation.is_empty());
    }
}
