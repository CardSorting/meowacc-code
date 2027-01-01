// [LAYER: PLUMBING]
//! Pure stateless RFC 6455 WebSocket + Chrome DevTools Protocol (CDP) wire helpers and
//! Shadow-DOM-piercing Set-of-Marks browser DOM scripts.
//! Zero I/O, zero external WebSocket crates, fail-closed loopback endpoint enforcement.

use serde_json::{json, Value};

/// Maximum single CDP WebSocket payload accepted in memory (`8 MiB`) to prevent OOM.
pub const MAX_CDP_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// RFC 6455 GUID concatenated with `Sec-WebSocket-Key` to derive `Sec-WebSocket-Accept`.
const WS_ACCEPT_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// RFC 6455 opcode classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WsOpcode {
    Continuation = 0x0,
    Text = 0x1,
    Binary = 0x2,
    Close = 0x8,
    Ping = 0x9,
    Pong = 0xA,
}

impl WsOpcode {
    pub fn from_byte(b: u8) -> Option<Self> {
        match b & 0x0F {
            0x0 => Some(Self::Continuation),
            0x1 => Some(Self::Text),
            0x2 => Some(Self::Binary),
            0x8 => Some(Self::Close),
            0x9 => Some(Self::Ping),
            0xA => Some(Self::Pong),
            _ => None,
        }
    }
}

/// Decoded RFC 6455 WebSocket frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsFrame {
    pub fin: bool,
    pub opcode: WsOpcode,
    pub payload: Vec<u8>,
}

/// Pure-Rust SHA-1 (FIPS 180-4) strictly for RFC 6455 `Sec-WebSocket-Accept` handshake validation.
/// Uses a zero-allocation 128-byte stack block for inputs <= 119 bytes (all WebSocket handshake keys).
pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut process_block = |chunk: &[u8]| {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    };

    let full_len = (data.len() / 64) * 64;
    for chunk in data[..full_len].chunks_exact(64) {
        process_block(chunk);
    }
    let rem = &data[full_len..];
    let mut tail = [0u8; 128];
    tail[..rem.len()].copy_from_slice(rem);
    tail[rem.len()] = 0x80;
    let total_tail = if rem.len() < 56 { 64 } else { 128 };
    tail[total_tail - 8..total_tail].copy_from_slice(&bit_len.to_be_bytes());
    for chunk in tail[..total_tail].chunks_exact(64) {
        process_block(chunk);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

/// Standard Base64 encoder (RFC 4648) for WebSocket keys and accept hashes.
pub fn base64_encode_std(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Computes the expected RFC 6455 `Sec-WebSocket-Accept` header value for a given client key.
pub fn compute_ws_accept(client_key: &str) -> String {
    let combined = format!("{}{WS_ACCEPT_GUID}", client_key.trim());
    base64_encode_std(&sha1_digest(combined.as_bytes()))
}

/// Builds an HTTP/1.1 WebSocket Upgrade request targeting a local CDP endpoint.
pub fn build_ws_upgrade_request(host: &str, port: u16, path: &str, ws_key: &str) -> String {
    let clean_path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
    format!(
        "GET {clean_path} HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {ws_key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )
}

/// Validates an HTTP/1.1 101 Switching Protocols response and verifies `Sec-WebSocket-Accept`.
pub fn validate_ws_upgrade_response(headers: &str, client_key: &str) -> Result<(), String> {
    let first_line = headers.lines().next().unwrap_or("");
    if !first_line.contains(" 101 ") && !first_line.ends_with(" 101") {
        return Err(format!("CDP WebSocket upgrade rejected: '{first_line}'"));
    }
    let expected = compute_ws_accept(client_key);
    let mut found_accept: Option<String> = None;
    for line in headers.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("sec-websocket-accept") {
                found_accept = Some(v.trim().to_string());
                break;
            }
        }
    }
    match found_accept {
        Some(actual) if actual == expected => Ok(()),
        Some(actual) => Err(format!("CDP WebSocket accept mismatch (got '{actual}', expected '{expected}')")),
        None => Err("CDP WebSocket upgrade missing Sec-WebSocket-Accept header".to_string()),
    }
}

/// Applies an RFC 6455 4-byte XOR mask in-place using 8-byte `u64` word-wide steps.
#[inline]
pub fn apply_ws_mask_in_place(buf: &mut [u8], mask: [u8; 4]) {
    let mask8 = u64::from_ne_bytes([
        mask[0], mask[1], mask[2], mask[3], mask[0], mask[1], mask[2], mask[3],
    ]);
    let mut chunks = buf.chunks_exact_mut(8);
    for chunk in &mut chunks {
        let mut word = [0u8; 8];
        word.copy_from_slice(chunk);
        let xored = u64::from_ne_bytes(word) ^ mask8;
        chunk.copy_from_slice(&xored.to_ne_bytes());
    }
    for (i, b) in chunks.into_remainder().iter_mut().enumerate() {
        *b ^= mask[i & 3];
    }
}

/// Encodes a masked client-to-server RFC 6455 frame into a caller-provided reusable buffer
/// (0 allocations when `out` has sufficient capacity; word-wide 8-byte XOR masking).
pub fn encode_ws_client_frame_into(
    opcode: WsOpcode,
    payload: &[u8],
    mask: [u8; 4],
    out: &mut Vec<u8>,
) {
    let len = payload.len();
    out.clear();
    out.reserve(len + 14);
    out.push(0x80 | (opcode as u8));
    if len < 126 {
        out.push(0x80 | (len as u8));
    } else if len <= u16::MAX as usize {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask);
    let start = out.len();
    out.extend_from_slice(payload);
    apply_ws_mask_in_place(&mut out[start..], mask);
}

/// Encodes a masked client-to-server RFC 6455 frame.
pub fn encode_ws_client_frame(opcode: WsOpcode, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 14);
    encode_ws_client_frame_into(opcode, payload, mask, &mut out);
    out
}

/// Attempts to decode one RFC 6455 frame from `buf`.
/// Returns `Ok(Some((frame, bytes_consumed)))`, `Ok(None)` when incomplete, or `Err` on violation.
pub fn try_decode_ws_frame(buf: &[u8]) -> Result<Option<(WsFrame, usize)>, String> {
    if buf.len() < 2 {
        return Ok(None);
    }
    let fin = (buf[0] & 0x80) != 0;
    let opcode = WsOpcode::from_byte(buf[0])
        .ok_or_else(|| format!("Unsupported WebSocket opcode 0x{:02x}", buf[0] & 0x0F))?;
    let masked = (buf[1] & 0x80) != 0;
    let len_code = (buf[1] & 0x7F) as usize;
    let (payload_len, mut offset) = if len_code < 126 {
        (len_code, 2usize)
    } else if len_code == 126 {
        if buf.len() < 4 {
            return Ok(None);
        }
        (u16::from_be_bytes([buf[2], buf[3]]) as usize, 4usize)
    } else {
        if buf.len() < 10 {
            return Ok(None);
        }
        let raw = u64::from_be_bytes([
            buf[2], buf[3], buf[4], buf[5], buf[6], buf[7], buf[8], buf[9],
        ]);
        if raw > MAX_CDP_FRAME_BYTES as u64 {
            return Err(format!("CDP WebSocket frame exceeds {MAX_CDP_FRAME_BYTES} byte cap ({raw})"));
        }
        (raw as usize, 10usize)
    };
    if payload_len > MAX_CDP_FRAME_BYTES {
        return Err(format!("CDP WebSocket frame exceeds {MAX_CDP_FRAME_BYTES} byte cap ({payload_len})"));
    }
    let mask_key = if masked {
        if buf.len() < offset + 4 {
            return Ok(None);
        }
        let k = [buf[offset], buf[offset + 1], buf[offset + 2], buf[offset + 3]];
        offset += 4;
        Some(k)
    } else {
        None
    };
    let total = offset.saturating_add(payload_len);
    if buf.len() < total {
        return Ok(None);
    }
    let mut payload = buf[offset..total].to_vec();
    if let Some(k) = mask_key {
        apply_ws_mask_in_place(&mut payload, k);
    }
    Ok(Some((WsFrame { fin, opcode, payload }, total)))
}

/// Zero-allocation O(1) prefix matcher detecting whether a raw CDP JSON-RPC frame carries
/// top-level `"id": <want_id>` before `"result"`/`"error"` (covers both `{"id":N,...}` and
/// `{"sessionId":"...","id":N,...}` so multi-MB `getFullAXTree` frames skip `serde_json::Value`).
pub fn cdp_json_matches_rpc_id(raw: &str, want_id: u64) -> bool {
    let b = raw.as_bytes();
    let mut i = 0usize;
    let skip_ws = |idx: &mut usize| {
        while *idx < b.len() && b[*idx].is_ascii_whitespace() {
            *idx += 1;
        }
    };
    skip_ws(&mut i);
    if b.get(i) != Some(&b'{') {
        return false;
    }
    i += 1;
    for _ in 0..3 {
        skip_ws(&mut i);
        if b.get(i) != Some(&b'"') {
            return false;
        }
        i += 1;
        let ks = i;
        while i < b.len() && b[i] != b'"' {
            if b[i] == b'\\' {
                i += 2;
                continue;
            }
            i += 1;
        }
        if i >= b.len() {
            return false;
        }
        let key = &b[ks..i];
        i += 1;
        skip_ws(&mut i);
        if b.get(i) != Some(&b':') {
            return false;
        }
        i += 1;
        skip_ws(&mut i);
        if key == b"id" {
            let ds = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i == ds || !matches!(b.get(i), Some(b',' | b'}' | b' ' | b'\t' | b'\r' | b'\n')) {
                return false;
            }
            return std::str::from_utf8(&b[ds..i])
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                == Some(want_id);
        }
        if key == b"sessionId" && b.get(i) == Some(&b'"') {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                if b[i] == b'\\' {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if i >= b.len() {
                return false;
            }
            i += 1;
            skip_ws(&mut i);
            if b.get(i) != Some(&b',') {
                return false;
            }
            i += 1;
            continue;
        }
        return false;
    }
    false
}

/// Parses Chrome's `DevToolsActivePort` file (`<port>\n<ws_path>`).
pub fn parse_devtools_active_port(content: &str) -> Option<(u16, String)> {
    let mut lines = content.lines().map(str::trim).filter(|l| !l.is_empty());
    let port: u16 = lines.next()?.parse().ok()?;
    let path = lines.next()?;
    if port == 0 || !path.starts_with('/') {
        return None;
    }
    Some((port, path.to_string()))
}

/// Parses a `ws://` CDP URL and enforces strict loopback-only host policy (fail-closed SSRF guard).
pub fn parse_loopback_ws_url(url: &str) -> Result<(String, u16, String), String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("ws://")
        .ok_or_else(|| format!("CDP_URL_UNSUPPORTED: expected loopback ws:// URL, got '{trimmed}'"))?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port_str) = if authority.starts_with('[') {
        let end = authority.find(']').ok_or_else(|| "Invalid IPv6 host in CDP URL".to_string())?;
        let h = &authority[1..end];
        let p = authority[end + 1..].strip_prefix(':').unwrap_or("9222");
        (h, p)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h, p),
            None => (authority, "9222"),
        }
    };
    let is_loopback = host == "127.0.0.1"
        || host == "::1"
        || host.eq_ignore_ascii_case("localhost");
    if !is_loopback {
        return Err(format!("CDP_LOOPBACK_REQUIRED: refused non-loopback CDP host '{host}'"));
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| format!("Invalid CDP port '{port_str}'"))?;
    if port == 0 {
        return Err("CDP port cannot be 0".to_string());
    }
    Ok((host.to_string(), port, path.to_string()))
}

/// Normalizes a human key specification (e.g. `"Enter"`, `"Cmd+A"`, `"Alt+ArrowLeft"`, `"F5"`)
/// into CDP `Input.dispatchKeyEvent` parameters (`key`, `code`, `windowsVirtualKeyCode`,
/// `modifiers`, `type`, `commands`) using the strict Alt/modifier-safe compiler.
pub fn normalize_cdp_key(spec: &str) -> Value {
    if let Ok(compiled) = crate::plumbing::cua_input_primitives::compile_key_chord_strict(spec) {
        let (down, _) = compiled.to_cdp_events();
        return down;
    }
    json!({
        "type": "rawKeyDown",
        "key": spec.trim(),
        "code": spec.trim(),
        "windowsVirtualKeyCode": 0,
        "modifiers": 0,
        "text": ""
    })
}

/// Generates a Shadow-DOM-piercing Set-of-Marks DOM extractor script executed via CDP `Runtime.evaluate`.
/// Extracts live interactive elements with real bounding boxes, ARIA labels, masked password values,
/// active modals/banners, and a bounded visible text digest (works on Angular/Material/Play Console).
pub fn build_som_snapshot_script(max_elements: usize) -> String {
    let cap = max_elements.clamp(8, 250);
    format!(
        r#"(() => {{
  const MAX = {cap};
  const INTERACTIVE = 'a[href],button,input,select,textarea,[role="button"],[role="link"],[role="tab"],[role="menuitem"],[role="checkbox"],[role="radio"],[role="switch"],[role="combobox"],[role="textbox"],[role="option"],[tabindex]:not([tabindex="-1"]),[contenteditable="true"]';
  const results = [];
  const seen = new Set();
  const dialogs = [];
  const somMap = [];
  let offscreenAbove = 0;
  let offscreenBelow = 0;
  function collectRoots(root, out) {{
    out.push(root);
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
    let n;
    while ((n = walker.nextNode())) {{
      if (n.shadowRoot) collectRoots(n.shadowRoot, out);
    }}
  }}
  const roots = [];
  try {{ collectRoots(document, roots); }} catch (_) {{ roots.push(document); }}
  const vw = window.innerWidth || 1280;
  const vh = window.innerHeight || 800;
  function cssSelector(el) {{
    if (el.id) return '#' + CSS.escape(el.id);
    const dt = el.getAttribute && (el.getAttribute('data-testid') || el.getAttribute('debug-id') || el.getAttribute('name'));
    if (dt) return el.tagName.toLowerCase() + '[' + (el.getAttribute('data-testid') ? 'data-testid' : (el.getAttribute('debug-id') ? 'debug-id' : 'name')) + '="' + dt.replace(/"/g, '\\"') + '"]';
    const aria = el.getAttribute && el.getAttribute('aria-label');
    if (aria && aria.length < 64) return el.tagName.toLowerCase() + '[aria-label="' + aria.replace(/"/g, '\\"') + '"]';
    return el.tagName.toLowerCase();
  }}
  function cleanText(s, limit) {{
    return String(s || '').replace(/\s+/g, ' ').trim().slice(0, limit);
  }}
  for (const r of roots) {{
    if (results.length >= MAX) break;
    let dNodes = [];
    try {{ dNodes = r.querySelectorAll('[role="dialog"],[role="alertdialog"],[role="alert"],dialog[open]'); }} catch (_) {{}}
    for (const d of dNodes) {{
      if (dialogs.length >= 6) break;
      const t = cleanText(d.innerText || d.textContent, 240);
      if (t) dialogs.push(t);
    }}
    let nodes = [];
    try {{ nodes = r.querySelectorAll(INTERACTIVE); }} catch (_) {{}}
    for (const el of nodes) {{
      if (results.length >= MAX) break;
      if (seen.has(el)) continue;
      seen.add(el);
      const rect = el.getBoundingClientRect ? el.getBoundingClientRect() : null;
      if (!rect || rect.width < 2 || rect.height < 2) continue;
      const style = window.getComputedStyle ? window.getComputedStyle(el) : null;
      if (style && (style.visibility === 'hidden' || style.display === 'none' || Number(style.opacity) === 0)) continue;
      const inView = rect.bottom >= 0 && rect.top <= vh && rect.right >= 0 && rect.left <= vw;
      if (!inView) {{
        if (rect.bottom < 0) offscreenAbove++;
        else if (rect.top > vh) offscreenBelow++;
      }}
      const tag = (el.tagName || '').toUpperCase();
      const inputType = (el.getAttribute && el.getAttribute('type') || '').toLowerCase();
      const role = (el.getAttribute && el.getAttribute('role')) || (tag === 'A' ? 'link' : tag === 'BUTTON' ? 'button' : tag === 'INPUT' ? (inputType || 'input') : tag.toLowerCase());
      const label = cleanText((el.getAttribute && (el.getAttribute('aria-label') || el.getAttribute('placeholder') || el.getAttribute('title'))) || el.innerText || el.textContent || el.value || '', 120);
      const isSecret = inputType === 'password' || /password|passwd|secret|token|cvv|ssn/i.test((el.name || '') + ' ' + (el.id || '') + ' ' + label);
      const val = isSecret ? (el.value ? '[REDACTED_PASSWORD]' : '') : cleanText(typeof el.value === 'string' ? el.value : '', 120);
      const somId = results.length + 1;
      somMap.push(el);
      const isDisabled = Boolean(el.disabled || (el.getAttribute && el.getAttribute('aria-disabled') === 'true'));
      results.push({{
        somId,
        id: el.id || ('som-' + somId),
        tag,
        role,
        inputType,
        label,
        value: val,
        href: tag === 'A' ? String(el.href || '').slice(0, 240) : '',
        selector: cssSelector(el),
        disabled: isDisabled,
        enabled: !isDisabled,
        focused: document.activeElement === el,
        checked: Boolean(el.checked || (el.getAttribute && el.getAttribute('aria-checked') === 'true')),
        inViewport: inView,
        bounds: [Math.round(rect.left), Math.round(rect.top), Math.round(rect.width), Math.round(rect.height)],
        center: [Math.round(rect.left + rect.width / 2), Math.round(rect.top + rect.height / 2)]
      }});
    }}
  }}
  window.__heav3nsSomElements = somMap;
  const bodyText = cleanText(document.body ? (document.body.innerText || document.body.textContent) : '', 4000);
  const chromeTop = Math.max(0, Math.min(240, Math.round((window.outerHeight || vh) - vh)));
  const winScreenBounds = [Math.round(window.screenX || 0), Math.round(window.screenY || 0), Math.round(window.outerWidth || vw), Math.round(window.outerHeight || vh)];
  let focusTrap = null;
  try {{
    const trapSel = 'dialog[open],[aria-modal="true"],[role="dialog"],[role="alertdialog"],[role="menu"][aria-expanded="true"],[role="listbox"]';
    const trapNodes = [];
    for (const r of roots) {{
      try {{ for (const tn of r.querySelectorAll(trapSel)) trapNodes.push(tn); }} catch (_) {{}}
    }}
    const visibleTrap = trapNodes.reverse().find((n) => {{
      const tr = n.getBoundingClientRect ? n.getBoundingClientRect() : null;
      if (!tr || tr.width < 24 || tr.height < 24) return false;
      const st = window.getComputedStyle ? window.getComputedStyle(n) : null;
      return !(st && (st.display === 'none' || st.visibility === 'hidden' || Number(st.opacity) === 0));
    }});
    if (visibleTrap) {{
      const tr = visibleTrap.getBoundingClientRect();
      const roleAttr = (visibleTrap.getAttribute && visibleTrap.getAttribute('role') || '').toLowerCase();
      const isAriaModal = visibleTrap.getAttribute && visibleTrap.getAttribute('aria-modal') === 'true';
      const isPopover = roleAttr === 'menu' || roleAttr === 'listbox';
      const trapKind = isPopover ? 'dropdown_popover' : (isAriaModal ? 'aria_modal' : 'modal_dialog');
      const trapLabel = cleanText((visibleTrap.getAttribute && (visibleTrap.getAttribute('aria-label') || visibleTrap.getAttribute('title'))) || visibleTrap.innerText || visibleTrap.textContent, 80) || 'Modal Dialog';
      let trappedCount = 0;
      try {{ trappedCount = visibleTrap.querySelectorAll(INTERACTIVE).length; }} catch (_) {{}}
      focusTrap = {{
        active: true,
        kind: trapKind,
        label: trapLabel,
        bounds: [Math.round(tr.left), Math.round(tr.top), Math.round(tr.width), Math.round(tr.height)],
        screenBounds: [Math.round(winScreenBounds[0] + tr.left), Math.round(winScreenBounds[1] + chromeTop + tr.top), Math.round(tr.width), Math.round(tr.height)],
        trappedElementCount: trappedCount,
        escapeHint: isPopover ? 'Select option or press Esc to close menu' : 'Interact inside modal or press Esc'
      }};
    }}
  }} catch (_) {{}}
  let activeFocus = null;
  try {{
    const ae = document.activeElement;
    if (ae && ae !== document.body && ae !== document.documentElement && ae.getBoundingClientRect) {{
      const ar = ae.getBoundingClientRect();
      if (ar.width >= 2 && ar.height >= 2) {{
        const aTag = (ae.tagName || '').toLowerCase();
        const aRole = (ae.getAttribute && ae.getAttribute('role')) || aTag;
        const aLabel = cleanText((ae.getAttribute && (ae.getAttribute('aria-label') || ae.getAttribute('placeholder') || ae.getAttribute('title'))) || ae.innerText || ae.value || '', 80);
        activeFocus = {{
          id: ae.id || aTag,
          role: aRole,
          label: aLabel,
          bounds: [Math.round(ar.left), Math.round(ar.top), Math.round(ar.width), Math.round(ar.height)],
          screenBounds: [Math.round(winScreenBounds[0] + ar.left), Math.round(winScreenBounds[1] + chromeTop + ar.top), Math.round(ar.width), Math.round(ar.height)]
        }};
      }}
    }}
  }} catch (_) {{}}
  return {{
    url: String(location.href || ''),
    title: String(document.title || ''),
    readyState: String(document.readyState || ''),
    visibilityState: String(document.visibilityState || 'visible'),
    isUnloading: Boolean(window.__heav3nsUnloading),
    documentEpoch: String(Math.round((typeof performance !== 'undefined' && performance && typeof performance.timeOrigin === 'number') ? performance.timeOrigin : 0)),
    viewport: {{ width: vw, height: vh, scrollX: Math.round(window.scrollX || 0), scrollY: Math.round(window.scrollY || 0), offsetY: chromeTop }},
    viewportOffsetY: chromeTop,
    windowScreenBounds: winScreenBounds,
    offscreenAbove,
    offscreenBelow,
    interactiveCount: results.length,
    interactiveElements: results,
    dialogs,
    focusTrap,
    activeFocus,
    textDigest: bodyText
  }};
}})()"#
    )
}

/// Builds a Shadow-DOM-piercing element resolver script that locates an element by `som_id`,
/// CSS `selector`, or visible `label`/`text`, scrolls it into view, optionally focuses/clears it,
/// and returns `{ found, x, y, width, height, tag, role, label, isPassword }`.
pub fn build_element_resolve_script(
    som_id: Option<u64>,
    selector: Option<&str>,
    label: Option<&str>,
    focus: bool,
    clear: bool,
) -> String {
    let som_json = som_id.map(|v| v.to_string()).unwrap_or_else(|| "null".to_string());
    let sel_json = serde_json::to_string(&selector.unwrap_or("")).unwrap_or_else(|_| "\"\"".to_string());
    let lbl_json = serde_json::to_string(&label.unwrap_or("")).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
  const somId = {som_json};
  const sel = {sel_json};
  const lbl = {lbl_json}.trim().toLowerCase();
  function findInRoots(pred) {{
    const stack = [document];
    while (stack.length) {{
      const r = stack.pop();
      if (sel) {{
        try {{ const hit = r.querySelector(sel); if (hit) return hit; }} catch (_) {{}}
      }}
      const walker = document.createTreeWalker(r, NodeFilter.SHOW_ELEMENT);
      let n;
      while ((n = walker.nextNode())) {{
        if (n.shadowRoot) stack.push(n.shadowRoot);
        if (pred && pred(n)) return n;
      }}
    }}
    return null;
  }}
  let el = null;
  if (somId && Array.isArray(window.__heav3nsSomElements) && window.__heav3nsSomElements[somId - 1]) {{
    const cand = window.__heav3nsSomElements[somId - 1];
    if (cand && cand.isConnected) el = cand;
  }}
  if (!el && sel) {{
    el = findInRoots(null);
  }}
  if (!el && lbl) {{
    el = findInRoots((n) => {{
      const rect = n.getBoundingClientRect ? n.getBoundingClientRect() : null;
      if (!rect || rect.width < 2 || rect.height < 2) return false;
      const t = ((n.getAttribute && (n.getAttribute('aria-label') || n.getAttribute('placeholder') || n.getAttribute('title'))) || n.innerText || n.textContent || '').replace(/\s+/g, ' ').trim().toLowerCase();
      return t === lbl || (t.length > 0 && t.length <= 160 && t.includes(lbl));
    }});
  }}
  if (!el) return {{ found: false }};
  try {{
    const r0 = el.getBoundingClientRect();
    const outOfView = r0.top < 24 || r0.bottom > (window.innerHeight - 24) || r0.left < 16 || r0.right > (window.innerWidth - 16);
    if (outOfView) {{
      el.scrollIntoView({{ block: 'center', inline: 'center', behavior: 'instant' }});
    }}
  }} catch (_) {{}}
  if ({focus}) {{
    try {{ el.focus(); }} catch (_) {{}}
  }}
  if ({clear}) {{
    try {{
      if ('value' in el) {{
        el.value = '';
        el.dispatchEvent(new Event('input', {{ bubbles: true }}));
      }} else if (el.isContentEditable) {{
        el.textContent = '';
      }}
    }} catch (_) {{}}
  }}
  const rect = el.getBoundingClientRect();
  const inputType = (el.getAttribute && el.getAttribute('type') || '').toLowerCase();
  const tag = (el.tagName || '').toUpperCase();
  const role = (el.getAttribute && el.getAttribute('role')) || tag.toLowerCase();
  const text = ((el.getAttribute && (el.getAttribute('aria-label') || el.getAttribute('placeholder'))) || el.innerText || el.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 120);
  const chromeTop = Math.max(0, Math.min(240, Math.round((window.outerHeight || window.innerHeight || 800) - (window.innerHeight || 800))));
  const wx = Math.round(window.screenX || 0);
  const wy = Math.round(window.screenY || 0);
  const cx = Math.round(rect.left + rect.width / 2);
  const cy = Math.round(rect.top + rect.height / 2);
  const isDisabled = Boolean(el.disabled || (el.getAttribute && el.getAttribute('aria-disabled') === 'true'));
  const isDraggable = Boolean(el.draggable || (el.closest && el.closest('[draggable="true"]')));
  const surfaceKind = tag === 'CANVAS'
    ? ((((el.getAttribute && (el.getAttribute('data-renderer') || el.id || el.className)) || '').toString().toLowerCase().includes('webgl')) ? 'webgl' : 'canvas_2d')
    : (tag === 'SVG' ? 'svg_canvas' : (tag.includes('-') && !el.shadowRoot ? 'closed_shadow_host' : 'standard_dom'));
  let occluded = false;
  let occludedBy = '';
  try {{
    const topHit = ((el.getRootNode && el.getRootNode().elementFromPoint) ? el.getRootNode().elementFromPoint(cx, cy) : null) || document.elementFromPoint(cx, cy);
    if (topHit && topHit !== el && !el.contains(topHit) && !topHit.contains(el)) {{
      const sameLabel = el.id && topHit.tagName === 'LABEL' && topHit.htmlFor === el.id;
      if (!sameLabel) {{
        occluded = true;
        occludedBy = ((topHit.getAttribute && (topHit.getAttribute('role') || topHit.getAttribute('aria-label'))) || topHit.tagName || 'overlay').toString().slice(0, 64);
      }}
    }}
  }} catch (_) {{}}
  return {{
    found: true,
    x: cx,
    y: cy,
    screenX: wx + cx,
    screenY: wy + chromeTop + cy,
    width: Math.round(rect.width),
    height: Math.round(rect.height),
    bounds: [Math.round(rect.left), Math.round(rect.top), Math.round(rect.width), Math.round(rect.height)],
    screenBounds: [Math.round(wx + rect.left), Math.round(wy + chromeTop + rect.top), Math.round(rect.width), Math.round(rect.height)],
    windowScreenBounds: [wx, wy, Math.round(window.outerWidth || window.innerWidth || 1280), Math.round(window.outerHeight || window.innerHeight || 800)],
    id: String(el.id || ''),
    tag,
    role,
    label: text,
    disabled: isDisabled,
    occluded,
    occludedBy,
    isDraggable,
    surfaceKind,
    isPassword: inputType === 'password'
  }};
}})()"#
    )
}

#[cfg(test)]
mod tests {
    use super::{
        compute_ws_accept, encode_ws_client_frame, normalize_cdp_key, parse_devtools_active_port,
        parse_loopback_ws_url, try_decode_ws_frame, validate_ws_upgrade_response, WsOpcode,
    };

    #[test]
    fn rfc6455_accept_vector_matches_spec() {
        // RFC 6455 §1.3 canonical test vector
        assert_eq!(
            compute_ws_accept("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
        let resp = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n";
        assert!(validate_ws_upgrade_response(resp, "dGhlIHNhbXBsZSBub25jZQ==").is_ok());
        assert!(validate_ws_upgrade_response("HTTP/1.1 403 Forbidden\r\n\r\n", "dGhlIHNhbXBsZSBub25jZQ==").is_err());
    }

    #[test]
    fn websocket_frame_roundtrip_small_and_medium() {
        for payload in [b"hello cdp".as_slice(), &vec![b'x'; 2048]] {
            let encoded = encode_ws_client_frame(WsOpcode::Text, payload, [0x37, 0xFA, 0x21, 0x3D]);
            let (frame, consumed) = try_decode_ws_frame(&encoded).unwrap().unwrap();
            assert_eq!(consumed, encoded.len());
            assert!(frame.fin);
            assert_eq!(frame.opcode, WsOpcode::Text);
            assert_eq!(frame.payload, payload);
        }
    }

    #[test]
    fn devtools_active_port_and_loopback_guard() {
        let (port, path) = parse_devtools_active_port("9222\n/devtools/browser/abc-123\n").unwrap();
        assert_eq!(port, 9222);
        assert_eq!(path, "/devtools/browser/abc-123");
        assert!(parse_loopback_ws_url("ws://127.0.0.1:9222/devtools/browser/abc").is_ok());
        assert!(parse_loopback_ws_url("ws://localhost:9222/devtools/page/1").is_ok());
        assert!(parse_loopback_ws_url("ws://evil.example.com:9222/devtools/browser/1").is_err());
        assert!(parse_loopback_ws_url("http://127.0.0.1:9222/json").is_err());
    }

    #[test]
    fn normalizes_cdp_keys_and_modifiers() {
        let enter = normalize_cdp_key("Enter");
        assert_eq!(enter["windowsVirtualKeyCode"], 13);
        let cmd_a = normalize_cdp_key("Cmd+A");
        assert_eq!(cmd_a["modifiers"], 4);
        assert_eq!(cmd_a["code"], "KeyA");
    }
}
