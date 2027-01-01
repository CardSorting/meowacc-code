// [LAYER: INFRASTRUCTURE]
//! Native macOS desktop observation and input operations (`screencapture`, batched JXA
//! `System Events` AXUIElement traversal, CoreGraphics `CGEvent` mouse/pixel-scroll dispatch,
//! clipboard-preserving Unicode paste, `NSOpenPanel` file-upload automation, and `pbpaste`/`pbcopy`).
//! Respects macOS TCC permissions fail-closed (never bypasses Accessibility or Screen Recording).

use crate::domain::types::cua_media_sweeper_types::CuaMediaSweepPolicy;
use crate::infrastructure::cua_live_presence::{is_external_human_override_active, point_hits_live_overlay};
use crate::infrastructure::cua_media_sweeper::sweep_workspace_media_dir;
use crate::infrastructure::macos_ax_native::observe_chrome_web_area_native;
use crate::infrastructure::macos_input_native::{
    dispatch_macos_drag_native, dispatch_macos_key_combo_native,
    dispatch_macos_mouse_native_with_modifiers, dispatch_macos_unicode_text_native,
    ensure_macos_app_frontmost_native,
};
use crate::plumbing::cua_input_primitives::compile_key_chord_strict;
use crate::infrastructure::macos_subprocess_guard::run_command_bounded;
use crate::infrastructure::workspace_state_dir::ensure_private_runtime_dir;
use crate::plumbing::cua_outcome_telemetry::compute_state_fingerprint;
use crate::plumbing::secret_redactor::DeterministicSecretRedactor;
use crate::plumbing::vision_and_dom::decode_image_metadata;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Fixed 4-slot rolling ring buffer for ephemeral CUA desktop/browser captures (`*-slot-0..3.png`).
/// Overwrites in-place so unbounded screenshot accumulation is mathematically impossible by construction.
const EPHEMERAL_CAPTURE_RING_SLOTS: usize = 4;
static DESKTOP_RING_SEQ: AtomicUsize = AtomicUsize::new(0);
static BROWSER_REGION_RING_SEQ: AtomicUsize = AtomicUsize::new(0);

/// Captures a real macOS JPEG screenshot via `/usr/sbin/screencapture -x -t jpg` (~10-15x smaller
/// disk/RAM footprint & ~4x faster CPU encode than lossless Retina PNG) into a bounded 4-slot ring.
pub fn capture_macos_screen(media_dir: &Path) -> Result<Value, String> {
    ensure_private_runtime_dir(media_dir)?;
    let seq = DESKTOP_RING_SEQ.fetch_add(1, Ordering::Relaxed);
    let slot = seq % EPHEMERAL_CAPTURE_RING_SLOTS;
    let fname = format!("desktop-slot-{slot}.jpg");
    let fpath = media_dir.join(&fname);
    let _ = std::fs::remove_file(&fpath);
    let mut cmd = Command::new("/usr/sbin/screencapture");
    cmd.args(["-x", "-t", "jpg"]).arg(&fpath);
    let out = run_command_bounded(&mut cmd, None, Duration::from_secs(6), None, false)
        .map_err(|e| format!("screencapture launch failed: {e}"))?;
    if !out.status.success() || !fpath.exists() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("screencapture failed (check macOS Screen Recording TCC permission): {stderr}"));
    }
    let bytes = std::fs::read(&fpath).map_err(|e| format!("Failed reading screenshot: {e}"))?;
    if seq % 8 == 0 {
        let _ = sweep_workspace_media_dir(media_dir, &CuaMediaSweepPolicy::default());
    }
    let meta = decode_image_metadata(&bytes).unwrap_or_else(|_| json!({}));
    Ok(json!({
        "path": fpath.display().to_string(),
        "ringSlot": slot,
        "byteLength": bytes.len(),
        "metadata": meta,
        "captureBackend": "macos_screencapture_jpeg_ring"
    }))
}

/// Captures a specific rectangular region (`x,y,w,h`) as compact JPEG into a bounded 4-slot ring.
pub fn capture_macos_region(media_dir: &Path, x: i64, y: i64, w: i64, h: i64) -> Result<Value, String> {
    if w < 16 || h < 16 {
        return capture_macos_screen(media_dir);
    }
    ensure_private_runtime_dir(media_dir)?;
    let seq = BROWSER_REGION_RING_SEQ.fetch_add(1, Ordering::Relaxed);
    let slot = seq % EPHEMERAL_CAPTURE_RING_SLOTS;
    let fpath = media_dir.join(format!("browser-slot-{slot}.jpg"));
    let _ = std::fs::remove_file(&fpath);
    let rect = format!("{x},{y},{w},{h}");
    let mut cmd = Command::new("/usr/sbin/screencapture");
    cmd.args(["-x", "-t", "jpg", "-R", &rect]).arg(&fpath);
    let out = run_command_bounded(&mut cmd, None, Duration::from_secs(6), None, false)
        .map_err(|e| format!("screencapture region launch failed: {e}"))?;
    if !out.status.success() || !fpath.exists() {
        return capture_macos_screen(media_dir);
    }
    let bytes = std::fs::read(&fpath).map_err(|e| format!("Failed reading screenshot: {e}"))?;
    if seq % 8 == 0 {
        let _ = sweep_workspace_media_dir(media_dir, &CuaMediaSweepPolicy::default());
    }
    let meta = decode_image_metadata(&bytes).unwrap_or_else(|_| json!({}));
    Ok(json!({
        "path": fpath.display().to_string(),
        "ringSlot": slot,
        "byteLength": bytes.len(),
        "metadata": meta,
        "captureBackend": "macos_screencapture_region_jpeg_ring"
    }))
}

/// Ensures `app_name` (e.g. `"Google Chrome"`) is frontmost before dispatching Tier-2 inputs.
/// Uses native in-process `AXUIElement` (~0.4ms when already active, ~4ms AX raise); falls back
/// to `osascript` only if native AX activation returns an error.
pub fn ensure_macos_app_frontmost(app_name: &str) -> Result<bool, String> {
    let clean = app_name.trim();
    if clean.is_empty() || clean.len() > 128 || clean.contains('"') || clean.contains('\n') {
        return Err("Invalid macOS application name".to_string());
    }
    if let Ok(switched) = ensure_macos_app_frontmost_native(clean) {
        return Ok(switched);
    }
    let clean_json = serde_json::to_string(clean).unwrap_or_else(|_| "\"\"".into());
    let check_jxa = format!(
        r#"(() => {{
  const se = Application('System Events');
  const front = se.applicationProcesses.whose({{ frontmost: true }})();
  if (front.length && String(front[0].name()) === {clean_json}) return 'ALREADY_FRONT';
  return 'NEED_ACTIVATE';
}})()"#
    );
    let mut check_cmd = Command::new("osascript");
    check_cmd.args(["-l", "JavaScript", "-e", &check_jxa]);
    if let Ok(out) = run_command_bounded(&mut check_cmd, None, Duration::from_secs(3), None, false) {
        if out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "ALREADY_FRONT" {
            return Ok(false);
        }
    }
    let _ = focus_macos_app(clean)?;
    let raise_script = format!(
        r#"tell application "{clean}"
            if (count of windows) > 0 then set index of window 1 to 1
        end tell"#
    );
    let mut raise_cmd = Command::new("osascript");
    raise_cmd.args(["-e", &raise_script]);
    let _ = run_command_bounded(&mut raise_cmd, None, Duration::from_secs(3), None, false);
    std::thread::sleep(Duration::from_millis(120));
    Ok(true)
}

/// Extracts interactive web controls & visible page text directly from Google Chrome's `AXWebArea`
/// Accessibility subtree using batched `el.properties()` (single AppleEvent per node, ~5-6x faster)
/// and viewport bounds filtering so Tier-2 macOS fallback reads complex SPAs accurately.
pub fn observe_chrome_web_area(max_elements: usize) -> Result<Value, String> {
    if let Ok(native) = observe_chrome_web_area_native(max_elements) {
        if native.get("found").and_then(Value::as_bool) == Some(true)
            || native.get("interactiveCount").and_then(Value::as_u64).unwrap_or(0) > 0
        {
            return Ok(native);
        }
    }
    let cap = max_elements.clamp(8, 160);
    let jxa = format!(
        r#"(() => {{
  const se = Application('System Events');
  const hits = se.applicationProcesses.whose({{ name: 'Google Chrome' }})();
  if (!hits.length) return JSON.stringify({{ found: false, elements: [], interactiveElements: [], interactiveCount: 0, textDigest: '', windowBounds: [0,0,0,0], viewport: [0,0] }});
  const proc = hits[0];
  const wins = proc.windows();
  if (!wins.length) return JSON.stringify({{ found: false, elements: [], interactiveElements: [], interactiveCount: 0, textDigest: '', windowBounds: [0,0,0,0], viewport: [0,0] }});
  const w0 = wins[0];
  let wpos = [0,0], wsize = [1280,800];
  try {{ const wp = w0.properties(); if (wp.position) wpos = wp.position; if (wp.size) wsize = wp.size; }} catch (_) {{}}
  const wx = Math.round(wpos[0]||0), wy = Math.round(wpos[1]||0), ww = Math.round(wsize[0]||0), wh = Math.round(wsize[1]||0);
  const windowBounds = [wx, wy, ww, wh];
  let webArea = null;
  const findQ = [w0];
  let scanned = 0;
  while (findQ.length && scanned < 280) {{
    const cur = findQ.shift();
    scanned++;
    let r = '';
    try {{ r = String(cur.role() || ''); }} catch (_) {{}}
    if (r === 'AXWebArea') {{ webArea = cur; break; }}
    try {{
      const ch = cur.uiElements();
      for (let i = 0; i < ch.length && findQ.length < 280; i++) findQ.push(ch[i]);
    }} catch (_) {{}}
  }}
  const root = webArea || w0;
  const wanted = new Set([
    'AXButton','AXLink','AXTextField','AXTextArea','AXCheckBox','AXRadioButton',
    'AXPopUpButton','AXComboBox','AXTab','AXMenuItem','AXDisclosureTriangle','AXSwitch'
  ]);
  const elements = [];
  const texts = [];
  const seenText = new Set();
  const q = [root];
  let visited = 0;
  while (q.length && visited < 1200 && elements.length < {cap}) {{
    const cur = q.shift();
    visited++;
    let ch = [];
    try {{ ch = cur.uiElements(); }} catch (_) {{ continue; }}
    for (let i = 0; i < ch.length && elements.length < {cap}; i++) {{
      const el = ch[i];
      let p = null;
      try {{ p = el.properties(); }} catch (_) {{ continue; }}
      const role = String(p.role || '');
      if (!role) continue;
      if (role === 'AXStaticText' || role === 'AXHeading') {{
        const txt = String(p.value || p.title || p.description || '').replace(/\s+/g, ' ').trim();
        if (txt && !seenText.has(txt) && texts.length < 180) {{
          seenText.add(txt);
          texts.push(txt.slice(0, 180));
        }}
      }} else if (wanted.has(role)) {{
        const pos = p.position || [0,0];
        const size = p.size || [0,0];
        const x = Math.round(pos[0]||0), y = Math.round(pos[1]||0);
        const w = Math.round(size[0]||0), h = Math.round(size[1]||0);
        const inView = w >= 4 && h >= 4 && (x + w) > (wx - 20) && x < (wx + ww + 20) && (y + h) > (wy - 20) && y < (wy + wh + 20);
        if (inView) {{
          const title = String(p.title || '').trim();
          const desc = String(p.description || '').trim();
          const help = String(p.help || '').trim();
          const val = (p.value !== null && p.value !== undefined) ? String(p.value).trim().slice(0, 100) : '';
          let label = title || desc || help || val;
          if (!label) {{
            try {{
              const sub = el.uiElements();
              for (let k = 0; k < Math.min(sub.length, 3); k++) {{
                const sp = sub[k].properties();
                const st = String(sp.value || sp.title || sp.description || '').trim();
                if (st) {{ label = st; break; }}
              }}
            }} catch (_) {{}}
          }}
          const somId = elements.length + 1;
          elements.push({{
            somId,
            id: 'web-ax-' + somId,
            role: role.replace(/^AX/, '').toLowerCase(),
            label: (label || role.replace(/^AX/, '').toLowerCase()).replace(/\s+/g, ' ').slice(0, 140),
            value: val,
            bounds: [x, y, w, h],
            center: [Math.round(x + w/2), Math.round(y + h/2)],
            focused: Boolean(p.focused),
            enabled: p.enabled !== false
          }});
        }}
      }}
      if (q.length < 650 && role !== 'AXStaticText' && role !== 'AXImage') q.push(el);
    }}
  }}
  return JSON.stringify({{
    found: Boolean(webArea),
    windowBounds,
    viewport: [ww, wh],
    visitedNodes: visited,
    interactiveCount: elements.length,
    interactiveElements: elements,
    textDigest: texts.join(' | ').slice(0, 4500)
  }});
}})()"#
    );
    let mut cmd = Command::new("osascript");
    cmd.args(["-l", "JavaScript", "-e", &jxa]);
    let out = run_command_bounded(&mut cmd, None, Duration::from_secs(6), None, false)
        .map_err(|e| format!("observe_chrome_web_area launch failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("observe_chrome_web_area failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let mut parsed: Value = serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim())
        .map_err(|e| format!("observe_chrome_web_area JSON error: {e}"))?;
    let els = parsed.get("interactiveElements").and_then(Value::as_array).cloned().unwrap_or_default();
    let digest = parsed.get("textDigest").and_then(Value::as_str).unwrap_or("").to_string();
    let fp = compute_state_fingerprint("", &els, &digest, None, 0, 0, &[]);
    if let Some(o) = parsed.as_object_mut() {
        o.insert("stateHash".into(), json!(fp.combined_hash));
        o.insert("stateFingerprint".into(), serde_json::to_value(&fp).unwrap_or_else(|_| json!({})));
        o.entry("offscreenAbove".to_string()).or_insert(json!(0));
        o.entry("offscreenBelow".to_string()).or_insert(json!(0));
    }
    Ok(parsed)
}

/// Observes frontmost (or requested) macOS app, its windows, and interactive Accessibility UI elements
/// via JXA (`osascript -l JavaScript`). Gracefully reports `accessibilityGranted: false` when TCC denies AX.
pub fn observe_macos_desktop(target_app: Option<&str>, max_elements: usize) -> Result<Value, String> {
    let cap = max_elements.clamp(8, 120);
    let app_json = serde_json::to_string(&target_app.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let jxa = format!(
        r#"(() => {{
  const se = Application('System Events');
  const requested = {app_json}.trim();
  const reqLow = requested.toLowerCase().replace(/\.app$/, '');
  let proc = null;
  if (reqLow) {{
    const all = se.applicationProcesses.whose({{ backgroundOnly: false }})();
    let bestRank = 99;
    for (let i = 0; i < all.length; i++) {{
      let nm = '';
      try {{ nm = String(all[i].name() || ''); }} catch (_) {{ continue; }}
      const nLow = nm.toLowerCase().replace(/\.app$/, '');
      let rank = 99;
      if (nLow === reqLow) rank = 0;
      else if (nLow.startsWith(reqLow) || reqLow.startsWith(nLow)) rank = 1;
      else if (nLow.includes(reqLow) || reqLow.includes(nLow)) rank = 2;
      if (rank < bestRank) {{ bestRank = rank; proc = all[i]; if (rank === 0) break; }}
    }}
    if (!proc) return JSON.stringify({{ app: requested, found: false, accessibilityGranted: false, axError: 'Requested application not running', windows: [], elements: [] }});
  }} else {{
    const front = se.applicationProcesses.whose({{ frontmost: true }})();
    if (front.length > 0) proc = front[0];
  }}
  if (!proc) return JSON.stringify({{ app: 'Desktop', accessibilityGranted: false, windows: [], elements: [] }});
  const appName = String(proc.name());
  let axOk = true;
  let axError = '';
  const windows = [];
  const elements = [];
  try {{
    const wins = proc.windows();
    for (let i = 0; i < Math.min(wins.length, 8); i++) {{
      const w = wins[i];
      let title = '', pos = [0, 0], size = [0, 0];
      try {{ const wp = w.properties(); title = String(wp.name || ''); pos = wp.position || [0,0]; size = wp.size || [0,0]; }} catch (_) {{}}
      windows.push({{ index: i, title, bounds: [Math.round(pos[0]||0), Math.round(pos[1]||0), Math.round(size[0]||0), Math.round(size[1]||0)] }});
    }}
    if (wins.length > 0) {{
      const wanted = new Set(['AXButton','AXTextField','AXTextArea','AXLink','AXMenuItem','AXTab','AXCheckBox','AXPopUpButton','AXRadioButton','AXComboBox','AXDisclosureTriangle']);
      const queue = [wins[0]];
      let visited = 0;
      while (queue.length > 0 && elements.length < {cap} && visited < 550) {{
        const cur = queue.shift();
        visited++;
        let children = [];
        try {{ children = cur.uiElements(); }} catch (_) {{ continue; }}
        for (let i = 0; i < children.length && elements.length < {cap}; i++) {{
          const el = children[i];
          let p = null;
          try {{ p = el.properties(); }} catch (_) {{ continue; }}
          const role = String(p.role || '');
          if (wanted.has(role)) {{
            const pos = p.position || [0,0];
            const size = p.size || [0,0];
            const w = Math.round(size[0]||0), h = Math.round(size[1]||0);
            if (w >= 4 && h >= 4) {{
              const somId = elements.length + 1;
              const x = Math.round(pos[0]||0), y = Math.round(pos[1]||0);
              const title = String(p.title || '').trim();
              const desc = String(p.description || '').trim();
              const val = (p.value !== null && p.value !== undefined) ? String(p.value).trim().slice(0, 80) : '';
              elements.push({{
                somId,
                id: 'ax-' + somId,
                role: role.replace(/^AX/, '').toLowerCase(),
                label: (title || desc || val || role).slice(0, 120),
                value: val,
                bounds: [x, y, w, h],
                center: [Math.round(x + w/2), Math.round(y + h/2)],
                enabled: p.enabled !== false
              }});
            }}
          }}
          if (queue.length < 220 && role !== 'AXStaticText') queue.push(el);
        }}
      }}
    }}
  }} catch (e) {{
    axOk = false;
    axError = String(e);
  }}
  return JSON.stringify({{ app: appName, accessibilityGranted: axOk, axError, windows, elements }});
}})()"#
    );
    let mut cmd = Command::new("osascript");
    cmd.args(["-l", "JavaScript", "-e", &jxa]);
    let out = run_command_bounded(&mut cmd, None, Duration::from_secs(6), None, false)
        .map_err(|e| format!("JXA observe launch failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("JXA observe failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    serde_json::from_str(&text).map_err(|e| format!("JXA observe JSON parse failed: {e}"))
}

/// Lists all visible foreground macOS applications and their top windows.
pub fn list_macos_windows() -> Result<Value, String> {
    let jxa = r#"(() => {
  const se = Application('System Events');
  const procs = se.applicationProcesses.whose({ backgroundOnly: false })();
  const apps = [];
  for (let i = 0; i < Math.min(procs.length, 30); i++) {
    const p = procs[i];
    let name = '', front = false, wins = [];
    try { name = String(p.name()); } catch (_e) { continue; }
    try { front = Boolean(p.frontmost()); } catch (_e) { front = false; }
    try {
      const ws = p.windows();
      for (let j = 0; j < Math.min(ws.length, 6); j++) {
        let wt = '', pos = [0,0], sz = [0,0];
        try { const wp = ws[j].properties(); wt = String(wp.name || ''); pos = wp.position || [0,0]; sz = wp.size || [0,0]; } catch (_e) { wt = ''; }
        wins.push({ title: wt, bounds: [Math.round(pos[0]||0), Math.round(pos[1]||0), Math.round(sz[0]||0), Math.round(sz[1]||0)] });
      }
    } catch (_e) { wins = []; }
    apps.push({ app: name, frontmost: front, windowCount: wins.length, windows: wins });
  }
  return JSON.stringify({ apps });
})()"#;
    let mut cmd = Command::new("osascript");
    cmd.args(["-l", "JavaScript", "-e", jxa]);
    let out = run_command_bounded(&mut cmd, None, Duration::from_secs(5), None, false)
        .map_err(|e| format!("list_macos_windows failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("list_macos_windows error: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim())
        .map_err(|e| format!("list_macos_windows JSON error: {e}"))
}

/// Focuses / activates a named macOS application (e.g., `"Google Chrome"`).
pub fn focus_macos_app(app_name: &str) -> Result<Value, String> {
    let clean = app_name.trim();
    if clean.is_empty() || clean.len() > 128 || clean.contains('"') || clean.contains('\n') {
        return Err("Invalid macOS application name".to_string());
    }
    let script = format!(r#"tell application "{clean}" to activate"#);
    let mut cmd = Command::new("osascript");
    cmd.args(["-e", &script]);
    let out = run_command_bounded(&mut cmd, None, Duration::from_secs(4), None, false)
        .map_err(|e| format!("focus_macos_app failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("Failed to activate '{clean}': {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(json!({ "ok": true, "activatedApp": clean }))
}

/// Dispatches native CoreGraphics `CGEvent` mouse click / double-click / triple-click / right-click /
/// middle-click / hover / smooth pixel scroll with optional modifier mask (`Alt=1, Ctrl=2, Meta=4, Shift=8`).
pub fn dispatch_macos_mouse(
    action: &str,
    x: f64,
    y: f64,
    click_count: u32,
    delta_x: i64,
    delta_y: i64,
) -> Result<Value, String> {
    dispatch_macos_mouse_with_modifiers(action, x, y, click_count, delta_x, delta_y, 0)
}

/// Modifier-preserving macOS mouse dispatcher (fails closed if a modified gesture cannot be delivered
/// by the JXA fallback instead of silently downgrading to an unmodified click).
pub fn dispatch_macos_mouse_with_modifiers(
    action: &str,
    x: f64,
    y: f64,
    click_count: u32,
    delta_x: i64,
    delta_y: i64,
    cdp_modifiers: u32,
) -> Result<Value, String> {
    if let Some(reason) = is_external_human_override_active() {
        return Err(format!("human_has_control: Human Override is active ({reason})."));
    }
    let act = action.to_ascii_lowercase();
    if matches!(act.as_str(), "click" | "double_click" | "triple_click" | "right_click" | "middle_click") {
        if let Some(b) = point_hits_live_overlay(x, y) {
            return Err(format!(
                "HS27_SELF_CLICK_BLOCKED: Refused click at ({x:.0},{y:.0}) intersecting live MEOWACC Overlay HUD [{:.0},{:.0} {:.0}x{:.0}]",
                b[0], b[1], b[2], b[3]
            ));
        }
    }
    match dispatch_macos_mouse_native_with_modifiers(&act, x, y, click_count, delta_x, delta_y, cdp_modifiers) {
        Ok(fast) => return Ok(fast),
        Err(e) if cdp_modifiers != 0 || act == "middle_click" => {
            // NEVER silently downgrade a modified mouse gesture into an unmodified JXA fallback!
            return Err(format!("MODIFIED_GESTURE_UNSUPPORTED: Native CGEvent failed for modified '{act}': {e}"));
        }
        Err(_) => {}
    }
    let jxa = format!(
        r#"ObjC.import('CoreGraphics');
const TAG = 0x48454156;
const pt = $.CGPointMake({x}, {y});
const act = {act_json};
const mv = $.CGEventCreateMouseEvent(null, $.kCGEventMouseMoved, pt, $.kCGMouseButtonLeft);
$.CGEventSetIntegerValueField(mv, $.kCGEventSourceUserData, TAG);
$.CGEventPost($.kCGHIDEventTap, mv);
if (act === 'scroll') {{
  delay(0.03);
  const steps = 4;
  const stepY = Math.round({total_dy} / steps);
  const stepX = Math.round({total_dx} / steps);
  for (let s = 0; s < steps; s++) {{
    const ev = $.CGEventCreateScrollWheelEvent(null, 1, 2, stepY, stepX);
    $.CGEventSetIntegerValueField(ev, $.kCGEventSourceUserData, TAG);
    $.CGEventSetLocation(ev, pt);
    $.CGEventPost($.kCGHIDEventTap, ev);
    delay(0.02);
  }}
}} else if (act !== 'hover' && act !== 'move') {{
  delay(0.02);
  const isRight = act === 'right_click';
  const downType = isRight ? $.kCGEventRightMouseDown : $.kCGEventLeftMouseDown;
  const upType = isRight ? $.kCGEventRightMouseUp : $.kCGEventLeftMouseUp;
  const btn = isRight ? $.kCGMouseButtonRight : $.kCGMouseButtonLeft;
  const count = {clicks};
  for (let c = 1; c <= count; c++) {{
    const d = $.CGEventCreateMouseEvent(null, downType, pt, btn);
    $.CGEventSetIntegerValueField(d, $.kCGEventSourceUserData, TAG);
    $.CGEventSetIntegerValueField(d, $.kCGMouseEventClickState, c);
    $.CGEventPost($.kCGHIDEventTap, d);
    const u = $.CGEventCreateMouseEvent(null, upType, pt, btn);
    $.CGEventSetIntegerValueField(u, $.kCGEventSourceUserData, TAG);
    $.CGEventSetIntegerValueField(u, $.kCGMouseEventClickState, c);
    $.CGEventPost($.kCGHIDEventTap, u);
  }}
}}
JSON.stringify({{ ok: true, action: act, x: {x}, y: {y} }});"#,
        act_json = serde_json::to_string(&act).unwrap_or_else(|_| "\"click\"".into()),
        total_dy = (-delta_y).clamp(-1600, 1600),
        total_dx = delta_x.clamp(-1600, 1600),
        clicks = click_count.clamp(1, 3),
    );
    let mut cmd = Command::new("osascript");
    cmd.args(["-l", "JavaScript", "-e", &jxa]);
    let out = run_command_bounded(&mut cmd, None, Duration::from_secs(4), None, true)
        .map_err(|e| format!("CGEvent dispatch failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("CGEvent error (check Accessibility TCC permission): {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(json!({ "ok": true, "action": act, "x": x, "y": y, "deltaX": delta_x, "deltaY": delta_y, "backend": "macos_cgevent" }))
}

/// Dispatches native `CoreGraphics` drag from `(from_x, from_y)` to `(to_x, to_y)` with optional modifiers.
pub fn dispatch_macos_drag(
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
    steps: Option<usize>,
    cdp_modifiers: u32,
) -> Result<Value, String> {
    dispatch_macos_drag_native(from_x, from_y, to_x, to_y, steps, cdp_modifiers)
}

/// Inserts arbitrary multiline or Unicode text instantaneously via clipboard-preserving `Cmd+V`,
/// restoring the user's previous pasteboard contents immediately after paste settles.
pub fn dispatch_macos_paste_text(text: &str) -> Result<Value, String> {
    let mut pbpaste = Command::new("pbpaste");
    let saved = run_command_bounded(&mut pbpaste, None, Duration::from_secs(2), None, false)
        .ok()
        .map(|o| o.stdout);
    macos_clipboard_write(text)?;
    let paste_res = dispatch_macos_keyboard("press", None, Some("Cmd+v"));
    std::thread::sleep(Duration::from_millis(45));
    if let Some(prev_bytes) = saved {
        let mut pbcopy = Command::new("pbcopy");
        let _ = run_command_bounded(&mut pbcopy, Some(&prev_bytes), Duration::from_secs(2), None, false);
    }
    paste_res?;
    Ok(json!({
        "ok": true,
        "action": "paste_text",
        "typedChars": text.chars().count(),
        "clipboardRestored": true,
        "backend": "macos_clipboard_paste"
    }))
}

/// Drives an open macOS `NSOpenPanel` file chooser via `Cmd+Shift+G` (Go to Folder) and pastes
/// a pre-validated canonical workspace file path cleanly.
pub fn drive_macos_file_dialog_upload(canonical_path: &Path) -> Result<Value, String> {
    let path_str = canonical_path.to_string_lossy();
    dispatch_macos_keyboard("press", None, Some("Cmd+Shift+g"))?;
    std::thread::sleep(Duration::from_millis(380));
    dispatch_macos_paste_text(&path_str)?;
    std::thread::sleep(Duration::from_millis(220));
    dispatch_macos_keyboard("press", None, Some("Return"))?;
    std::thread::sleep(Duration::from_millis(520));
    dispatch_macos_keyboard("press", None, Some("Return"))?;
    std::thread::sleep(Duration::from_millis(300));
    Ok(json!({
        "ok": true,
        "action": "upload_file",
        "filePath": path_str,
        "backend": "macos_nsopenpanel_go_to_folder"
    }))
}

/// Dispatches native macOS keyboard text or shortcut via `CoreGraphics` `CGEvent` (~3–18ms,
/// tagged with `0x48454156` so `HumanOverrideMonitor` stays clean). Falls back to clipboard-preserving
/// `Cmd+v` for multiline or long (`> 160` chars) payloads, and to `System Events` only if unmapped.
pub fn dispatch_macos_keyboard(action: &str, text: Option<&str>, keys: Option<&str>) -> Result<Value, String> {
    if let Some(reason) = is_external_human_override_active() {
        return Err(format!("human_has_control: Human Override is active ({reason})."));
    }
    let act = action.to_ascii_lowercase();
    if matches!(act.as_str(), "type" | "set_value" | "fill") {
        let payload = text.ok_or("Missing 'text' for keyboard typing")?;
        if payload.contains('\n') || payload.contains('\r') || payload.len() > 160 {
            return dispatch_macos_paste_text(payload);
        }
        if let Ok(fast) = dispatch_macos_unicode_text_native(payload) {
            return Ok(fast);
        }
        if !payload.is_ascii() || payload.len() > 40 {
            return dispatch_macos_paste_text(payload);
        }
        let lit = serde_json::to_string(payload).unwrap_or_else(|_| "\"\"".into());
        let jxa = format!("const se = Application('System Events'); se.keystroke({lit}); JSON.stringify({{ ok: true, action: 'type' }});");
        let mut cmd = Command::new("osascript");
        cmd.args(["-l", "JavaScript", "-e", &jxa]);
        let out = run_command_bounded(&mut cmd, None, Duration::from_secs(4), None, true)
            .map_err(|e| format!("macOS keyboard dispatch failed: {e}"))?;
        if !out.status.success() {
            return Err(format!("macOS keyboard error (check Accessibility TCC permission): {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        return Ok(json!({ "ok": true, "action": act, "typedChars": payload.chars().count(), "backend": "macos_system_events" }));
    }

    let spec = keys.or(text).unwrap_or("Return");
    // Fail closed on unknown modifiers or invalid chords BEFORE attempting any backend!
    let compiled = compile_key_chord_strict(spec)?;
    match dispatch_macos_key_combo_native(spec) {
        Ok(fast) => return Ok(fast),
        Err(err) if (compiled.cdp_modifiers & crate::plumbing::cua_input_primitives::MOD_ALT) != 0 => {
            // NEVER silently downgrade an Alt/Option shortcut to System Events (which drops Alt)!
            return Err(format!("ALT_SHORTCUT_NATIVE_FAILED: {err}"));
        }
        Err(_) => {}
    }
    let parts: Vec<&str> = spec.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
    let main = parts.last().copied().unwrap_or("Return");
    let mut mods = Vec::new();
    for &m in parts.iter().take(parts.len().saturating_sub(1)) {
        match m.to_ascii_lowercase().as_str() {
            "cmd" | "command" | "meta" => mods.push("'command down'"),
            "shift" => mods.push("'shift down'"),
            "alt" | "option" | "opt" => mods.push("'option down'"),
            "ctrl" | "control" => mods.push("'control down'"),
            _ => {}
        }
    }
    let mod_clause = if mods.is_empty() { "{}".to_string() } else { format!("{{ using: [{}] }}", mods.join(",")) };
    let key_code: Option<u32> = match main.to_ascii_lowercase().as_str() {
        "enter" | "return" => Some(36),
        "tab" => Some(48),
        "space" => Some(49),
        "backspace" | "delete" => Some(51),
        "escape" | "esc" => Some(53),
        "home" => Some(115),
        "pageup" | "page_up" => Some(116),
        "forwarddelete" => Some(117),
        "end" => Some(119),
        "pagedown" | "page_down" => Some(121),
        "left" | "arrowleft" => Some(123),
        "right" | "arrowright" => Some(124),
        "down" | "arrowdown" => Some(125),
        "up" | "arrowup" => Some(126),
        _ => None,
    };
    let jxa = if let Some(kc) = key_code {
        format!("const se = Application('System Events'); se.keyCode({kc}, {mod_clause}); JSON.stringify({{ ok: true, action: 'key', keyCode: {kc} }});")
    } else {
        let lit = serde_json::to_string(main).unwrap_or_else(|_| "\"\"".into());
        format!("const se = Application('System Events'); se.keystroke({lit}, {mod_clause}); JSON.stringify({{ ok: true, action: 'key' }});")
    };
    let mut cmd = Command::new("osascript");
    cmd.args(["-l", "JavaScript", "-e", &jxa]);
    let out = run_command_bounded(&mut cmd, None, Duration::from_secs(4), None, true)
        .map_err(|e| format!("macOS keyboard dispatch failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("macOS keyboard error (check Accessibility TCC permission): {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(json!({ "ok": true, "action": act, "key": spec, "backend": "macos_system_events" }))
}

/// Reads macOS pasteboard (`pbpaste`) with automatic secret redaction and a 2s deadlock bound.
pub fn macos_clipboard_read() -> Result<Value, String> {
    let mut cmd = Command::new("pbpaste");
    let out = run_command_bounded(&mut cmd, None, Duration::from_secs(2), None, false)
        .map_err(|e| format!("pbpaste failed: {e}"))?;
    let raw = String::from_utf8_lossy(&out.stdout).into_owned();
    let redacted = DeterministicSecretRedactor::redact(&raw);
    let truncated: String = redacted.chars().take(16_384).collect();
    Ok(json!({ "ok": true, "backend": "macos_nspasteboard", "text": truncated, "length": raw.len() }))
}

/// Writes text to macOS pasteboard (`pbcopy`) with a 2s deadlock bound.
pub fn macos_clipboard_write(text: &str) -> Result<Value, String> {
    let mut cmd = Command::new("pbcopy");
    let out = run_command_bounded(&mut cmd, Some(text.as_bytes()), Duration::from_secs(2), None, false)
        .map_err(|e| format!("pbcopy failed: {e}"))?;
    if !out.status.success() {
        return Err("pbcopy exited non-zero".to_string());
    }
    Ok(json!({ "ok": true, "backend": "macos_nspasteboard", "writtenBytes": text.len() }))
}
