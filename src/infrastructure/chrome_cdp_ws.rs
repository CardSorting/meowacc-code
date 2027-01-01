// [LAYER: INFRASTRUCTURE]
//! Event-driven RFC 6455 Chrome CDP WebSocket transport (`CdpConnection`) featuring:
//! - POSIX `poll(2)` zero-stall non-blocking socket readiness & instant `POLLHUP`/`POLLERR` detection.
//! - Persistent fragmented-frame assembly across reads and timeouts (zero RFC 6455 stream corruption).
//! - Real-time `Page.javascriptDialogOpening` (`beforeunload` / `alert` / `confirm` / `prompt`)
//!   interception & inline resolution (<5ms instead of 12s freezes) without dropping the WebSocket.
//! - Real-time `Target.detachedFromTarget` / `Inspector.targetCrashed` interruption (<1ms).
//! - Fast `Browser.getVersion` liveness probe to distinguish slow tabs from dead sockets.

use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::cdp_gate_policy::CdpEndpointKind;
use crate::plumbing::cdp_protocol::{base64_encode_std, build_ws_upgrade_request, cdp_json_matches_rpc_id, encode_ws_client_frame_into, parse_loopback_ws_url, try_decode_ws_frame, validate_ws_upgrade_response, WsOpcode, MAX_CDP_FRAME_BYTES};
use crate::plumbing::cdp_session_state::{decide_js_dialog_action, is_no_dialog_showing_error, parse_cdp_protocol_event, AutoHandledDialog, CdpBeforeUnloadPolicy, CdpDialogDecision, CdpJsDialog, CdpProtocolEvent};
use crate::plumbing::hash_and_math::now_ms;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Serialize)]
struct CdpRpcEnvelope<'a> {
    id: u64,
    method: &'a str,
    params: &'a Value,
    #[serde(rename = "sessionId", skip_serializing_if = "Option::is_none")]
    session_id: Option<&'a str>,
}

pub(crate) const CDP_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const CDP_IO_TIMEOUT: Duration = Duration::from_secs(12);
pub(crate) const CDP_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
const MAX_QUEUED_CDP_EVENTS: usize = 256;
const MAX_UNACKED_KEEPALIVE_PINGS: u32 = 3;

static WS_KEY_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SocketPollState {
    Ready,
    Timeout,
    Hangup,
}

fn poll_stream_read(stream: &TcpStream, timeout_ms: i32) -> SocketPollState {
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        let mut pfd = libc::pollfd {
            fd: stream.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        loop {
            let rc = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
            if rc < 0 {
                if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return SocketPollState::Hangup;
            }
            if rc == 0 {
                return SocketPollState::Timeout;
            }
            if (pfd.revents & (libc::POLLERR | libc::POLLNVAL)) != 0 {
                return SocketPollState::Hangup;
            }
            // Check POLLIN before POLLHUP so unread trailing Close/403 bytes are drained cleanly.
            if (pfd.revents & libc::POLLIN) != 0 {
                return SocketPollState::Ready;
            }
            if (pfd.revents & libc::POLLHUP) != 0 {
                return SocketPollState::Hangup;
            }
            return SocketPollState::Timeout;
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (stream, timeout_ms);
        SocketPollState::Ready
    }
}

/// Outcome of a fast browser-level liveness probe (`Browser.getVersion`) after a command timeout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CdpLivenessProbe {
    Alive,
    TimedOut,
    Dead(String),
}

/// Structured outcome of a CDP JSON-RPC call (observed events are buffered in `CdpConnection`).
pub(crate) struct CdpSendOutcome {
    pub(crate) result: Value,
    pub(crate) auto_handled_dialogs: Vec<AutoHandledDialog>,
    pub(crate) rtt_ms: u64,
}

/// Live loopback RFC 6455 Chrome CDP WebSocket connection with persistent framing and event pump.
pub(crate) struct CdpConnection {
    pub(crate) ws_url: String,
    pub(crate) endpoint_kind: CdpEndpointKind,
    stream: TcpStream,
    read_buf: Vec<u8>,
    read_pos: usize,
    frag_buf: Vec<u8>,
    tx_json_buf: Vec<u8>,
    ws_tx_buf: Vec<u8>,
    in_frag: bool,
    queued_events: VecDeque<CdpProtocolEvent>,
    pending_keepalive_ids: VecDeque<u64>,
    active_dialogs: HashMap<String, CdpJsDialog>,
    abort_check: fn() -> bool,
    target_discovery_enabled: bool,
    unacked_pings: u32,
    next_id: u64,
    last_activity: Instant,
    last_rx_activity: Instant,
    pub(crate) attached_target_id: Option<String>,
    pub(crate) attached_session_id: Option<String>,
}

impl CdpConnection {
    /// Cancellable & hardlock-preemptible RFC 6455 WebSocket handshake.
    /// Polls upgrade headers in <=100ms slices so operator `lock_cdp` or `CancellationToken`
    /// aborts an in-flight modal handshake or command in <100ms with zero head-of-line saturation.
    pub(crate) fn connect_cancellable(
        ws_url: &str,
        endpoint_kind: CdpEndpointKind,
        handshake_timeout_ms: u64,
        cancel: Option<&CancellationToken>,
        abort_check: fn() -> bool,
    ) -> Result<Self, String> {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err("CHROME_CDP_HANDSHAKE_CANCELLED: Cancelled before CDP TCP dial.".to_string());
        }
        if abort_check() {
            return Err("CHROME_CDP_HARD_LOCKED: Handshake aborted by active Manual Hardlock.".to_string());
        }
        let (host, port, path) = parse_loopback_ws_url(ws_url)?;
        let addr_str = if host == "localhost" {
            format!("127.0.0.1:{port}")
        } else if host == "::1" {
            format!("[::1]:{port}")
        } else {
            format!("{host}:{port}")
        };
        let sock: SocketAddr = addr_str.parse().map_err(|e| format!("Invalid CDP socket '{addr_str}': {e}"))?;
        let mut stream = TcpStream::connect_timeout(&sock, CDP_CONNECT_TIMEOUT)
            .map_err(|e| format!("CDP TCP connect failed ({addr_str}): {e}"))?;
        let _ = stream.set_nodelay(true);
        let _ = stream.set_write_timeout(Some(CDP_IO_TIMEOUT));

        let seq = WS_KEY_SEQ.fetch_add(1, Ordering::Relaxed);
        let nonce_seed = format!("{}:{}:{}", now_ms(), std::process::id(), seq);
        let mut key_bytes = [0u8; 16];
        for (i, b) in nonce_seed.as_bytes().iter().cycle().take(16).enumerate() {
            key_bytes[i] = b.wrapping_add((i as u8).wrapping_mul(31));
        }
        let ws_key = base64_encode_std(&key_bytes);
        let req = build_ws_upgrade_request(&host, port, &path, &ws_key);
        stream.write_all(req.as_bytes()).map_err(|e| format!("CDP handshake write failed: {e}"))?;
        stream.flush().map_err(|e| format!("CDP handshake flush failed: {e}"))?;

        let hs_ms = handshake_timeout_ms.clamp(1_000, 300_000);
        let deadline = Instant::now() + Duration::from_millis(hs_ms);

        let mut header_buf = Vec::with_capacity(1024);
        let mut tmp = [0u8; 1024];
        let header_end;
        loop {
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return Err("CHROME_CDP_HANDSHAKE_CANCELLED: Cancelled while awaiting Chrome approval.".to_string());
            }
            if abort_check() {
                return Err("CHROME_CDP_HARD_LOCKED: In-flight handshake preempted by live Manual Hardlock.".to_string());
            }
            let now_inst = Instant::now();
            if now_inst >= deadline {
                return Err(format!(
                    "CHROME_CDP_APPROVAL_PENDING: Chrome held the remote-debugging handshake open for {}s waiting for user approval ('Allow remote debugging?' dialog). Click Allow once during browser_use(action='connect_cdp', force=true) or launch Chrome with --remote-debugging-port=9222.",
                    hs_ms / 1000
                ));
            }
            let slice_ms = deadline.saturating_duration_since(now_inst).min(Duration::from_millis(100)).as_millis().clamp(20, 100) as i32;
            match poll_stream_read(&stream, slice_ms) {
                SocketPollState::Timeout => continue,
                SocketPollState::Hangup => {
                    return Err("CHROME_CDP_APPROVAL_DENIED: Chrome closed the remote-debugging handshake (Cancel/denied or stale port).".to_string());
                }
                SocketPollState::Ready => {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
                    match stream.read(&mut tmp) {
                        Ok(0) => {
                            return Err("CHROME_CDP_APPROVAL_DENIED: Chrome closed the remote-debugging handshake (Cancel/denied or stale port).".to_string());
                        }
                        Ok(n) => {
                            header_buf.extend_from_slice(&tmp[..n]);
                            if let Some(pos) = header_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                header_end = pos + 4;
                                break;
                            }
                            if header_buf.len() > 16_384 {
                                return Err("CDP HTTP upgrade headers exceeded 16 KiB".to_string());
                            }
                        }
                        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                        Err(e) => return Err(format!("CDP handshake read failed: {e}")),
                    }
                }
            }
        }
        // All reads are guarded by POSIX poll(2) before calling stream.read(); pin SO_RCVTIMEO
        // once at connect time so hot read loops emit 0 setsockopt() kernel syscalls.
        let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
        let header_str = String::from_utf8_lossy(&header_buf[..header_end]);
        if let Err(err) = validate_ws_upgrade_response(&header_str, &ws_key) {
            let body = String::from_utf8_lossy(&header_buf[header_end..]).trim().chars().take(160).collect::<String>();
            return Err(if body.is_empty() { err } else { format!("{err} ({body})") });
        }
        let now_inst = Instant::now();
        Ok(Self {
            ws_url: ws_url.to_string(),
            endpoint_kind,
            stream,
            read_buf: header_buf[header_end..].to_vec(),
            read_pos: 0,
            frag_buf: Vec::new(),
            tx_json_buf: Vec::with_capacity(512),
            ws_tx_buf: Vec::with_capacity(540),
            in_frag: false,
            queued_events: VecDeque::new(),
            pending_keepalive_ids: VecDeque::with_capacity(8),
            active_dialogs: HashMap::new(),
            abort_check,
            target_discovery_enabled: false,
            unacked_pings: 0,
            next_id: 1,
            last_activity: now_inst,
            last_rx_activity: now_inst,
            attached_target_id: None,
            attached_session_id: None,
        })
    }

    fn record_protocol_event(&mut self, ev: CdpProtocolEvent) {
        match &ev {
            CdpProtocolEvent::JsDialogOpening { session_id, dialog } => {
                if self.active_dialogs.len() >= 32 && !self.active_dialogs.contains_key(session_id) {
                    if let Some(oldest) = self
                        .active_dialogs
                        .iter()
                        .min_by_key(|(_, d)| d.opened_at_ms)
                        .map(|(k, _)| k.clone())
                    {
                        self.active_dialogs.remove(&oldest);
                    }
                }
                self.active_dialogs.insert(session_id.clone(), dialog.clone());
            }
            CdpProtocolEvent::JsDialogClosed { session_id, .. }
            | CdpProtocolEvent::TargetDetached { session_id, .. }
            | CdpProtocolEvent::TargetCrashed { session_id } => {
                self.active_dialogs.remove(session_id);
            }
            _ => {}
        }
        while self.queued_events.len() >= MAX_QUEUED_CDP_EVENTS {
            self.queued_events.pop_front();
        }
        self.queued_events.push_back(ev);
    }

    /// Returns the currently open JS dialog on `session_id` observed by the transport, if any.
    pub(crate) fn pending_dialog_for_session(&self, session_id: &str) -> Option<CdpJsDialog> {
        self.active_dialogs.get(session_id).cloned()
    }

    /// Clears a tracked pending dialog on `session_id` (e.g. after explicit `dialog` resolution).
    pub(crate) fn clear_pending_dialog(&mut self, session_id: &str) {
        self.active_dialogs.remove(session_id);
    }

    /// Enables browser-level `Target.setDiscoverTargets` asynchronously once per socket (0ms RTT)
    /// so Chrome proactively pushes `Target.targetDestroyed` and `Target.detachedFromTarget`.
    pub(crate) fn enable_target_discovery_async(&mut self) {
        if !self.target_discovery_enabled {
            self.target_discovery_enabled = true;
            let _ = self.send_rpc_frame("Target.setDiscoverTargets", &json!({ "discover": true }), None);
        }
    }

    /// Drains all bounded protocol events observed across `Ok` and `Err` transport paths.
    pub(crate) fn take_queued_events(&mut self) -> Vec<CdpProtocolEvent> {
        self.queued_events.drain(..).collect()
    }

    fn next_mask(&self) -> [u8; 4] {
        let t = now_ms().wrapping_add(self.next_id.wrapping_mul(0x9E37_79B9));
        [(t & 0xFF) as u8, ((t >> 8) & 0xFF) as u8, ((t >> 16) & 0xFF) as u8, ((t >> 24) & 0xFF) as u8]
    }

    fn send_ws(&mut self, opcode: WsOpcode, payload: &[u8]) -> Result<(), String> {
        let mask = self.next_mask();
        encode_ws_client_frame_into(opcode, payload, mask, &mut self.ws_tx_buf);
        self.stream.write_all(&self.ws_tx_buf).map_err(|e| format!("CDP write failed: {e}"))?;
        self.stream.flush().map_err(|e| format!("CDP flush failed: {e}"))?;
        if self.ws_tx_buf.capacity() > 65_536 {
            self.ws_tx_buf.clear();
            self.ws_tx_buf.shrink_to(8_192);
        }
        self.last_activity = Instant::now();
        Ok(())
    }

    fn send_rpc_frame(&mut self, method: &str, params: &Value, session_id: Option<&str>) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.tx_json_buf.clear();
        let envelope = CdpRpcEnvelope { id, method, params, session_id };
        serde_json::to_writer(&mut self.tx_json_buf, &envelope)
            .map_err(|e| format!("CDP serialize error: {e}"))?;
        let mask = self.next_mask();
        encode_ws_client_frame_into(WsOpcode::Text, &self.tx_json_buf, mask, &mut self.ws_tx_buf);
        self.stream.write_all(&self.ws_tx_buf).map_err(|e| format!("CDP write failed: {e}"))?;
        self.stream.flush().map_err(|e| format!("CDP flush failed: {e}"))?;
        if self.tx_json_buf.capacity() > 65_536 {
            self.tx_json_buf.clear();
            self.tx_json_buf.shrink_to(8_192);
        }
        if self.ws_tx_buf.capacity() > 65_536 {
            self.ws_tx_buf.clear();
            self.ws_tx_buf.shrink_to(8_192);
        }
        self.last_activity = Instant::now();
        Ok(id)
    }

    fn consume_keepalive_reply(&mut self, raw: &str) -> bool {
        if let Some(pos) = self.pending_keepalive_ids.iter().position(|&kid| cdp_json_matches_rpc_id(raw, kid)) {
            self.pending_keepalive_ids.remove(pos);
            return true;
        }
        false
    }

    #[inline]
    fn buffered_unread_len(&self) -> usize {
        self.read_buf.len().saturating_sub(self.read_pos)
    }

    fn compact_read_buf_if_needed(&mut self) {
        if self.read_pos == 0 {
            return;
        }
        let unread = self.buffered_unread_len();
        if unread == 0 {
            self.read_buf.clear();
            self.read_pos = 0;
            if self.read_buf.capacity() > 65_536 {
                self.read_buf.shrink_to(8_192);
            }
        } else if self.read_pos >= 65_536 || (self.read_pos >= 8_192 && self.read_pos >= unread) {
            self.read_buf.copy_within(self.read_pos.., 0);
            self.read_buf.truncate(unread);
            self.read_pos = 0;
        }
    }

    /// Decodes the next complete RFC 6455 message already buffered in `self.read_buf`,
    /// preserving fragmented frame state on `self` across timeouts/calls with O(1) cursor advance.
    fn try_pop_buffered_message(&mut self) -> Result<Option<String>, String> {
        while let Some((frame, consumed)) = try_decode_ws_frame(&self.read_buf[self.read_pos..])? {
            self.read_pos += consumed;
            self.compact_read_buf_if_needed();
            let now_inst = Instant::now();
            self.last_activity = now_inst;
            self.last_rx_activity = now_inst;
            self.unacked_pings = 0;
            match frame.opcode {
                WsOpcode::Ping => {
                    let _ = self.send_ws(WsOpcode::Pong, &frame.payload);
                }
                WsOpcode::Pong => {}
                WsOpcode::Close => return Err("CDP WebSocket closed by Chrome".to_string()),
                WsOpcode::Text | WsOpcode::Binary => {
                    if frame.fin {
                        self.in_frag = false;
                        self.frag_buf.clear();
                        return String::from_utf8(frame.payload).map(Some).map_err(|e| format!("CDP non-UTF8 frame: {e}"));
                    }
                    self.frag_buf.clear();
                    self.frag_buf.extend_from_slice(&frame.payload);
                    self.in_frag = true;
                }
                WsOpcode::Continuation => {
                    if self.in_frag {
                        if self.frag_buf.len().saturating_add(frame.payload.len()) > MAX_CDP_FRAME_BYTES {
                            self.frag_buf.clear();
                            self.in_frag = false;
                            return Err("CDP fragmented message exceeded cap".to_string());
                        }
                        self.frag_buf.extend_from_slice(&frame.payload);
                        if frame.fin {
                            self.in_frag = false;
                            let out = std::mem::take(&mut self.frag_buf);
                            return String::from_utf8(out).map(Some).map_err(|e| format!("CDP non-UTF8 frame: {e}"));
                        }
                    }
                }
            }
        }
        Ok(None)
    }

    /// Zero-stall non-blocking socket drain using POSIX `poll(2)` (0ms timeout):
    /// detects dead sockets (`POLLHUP`/`EOF`/`Close`), replies to `Ping`, and extracts all
    /// unsolicited `CdpProtocolEvent`s queued in the kernel receive buffer.
    pub(crate) fn drain_incoming_nonblocking(&mut self) -> Result<Vec<CdpProtocolEvent>, String> {
        let mut chunk = [0u8; 8192];
        loop {
            match poll_stream_read(&self.stream, 0) {
                SocketPollState::Timeout => break,
                SocketPollState::Hangup => return Err("CDP socket hangup (POLLHUP)".to_string()),
                SocketPollState::Ready => {
                    match self.stream.read(&mut chunk) {
                        Ok(0) => return Err("CDP WebSocket EOF".to_string()),
                        Ok(n) => {
                            self.compact_read_buf_if_needed();
                            self.read_buf.extend_from_slice(&chunk[..n]);
                            if self.buffered_unread_len() > MAX_CDP_FRAME_BYTES / 2 {
                                break;
                            }
                        }
                        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => break,
                        Err(e) => return Err(format!("CDP read error: {e}")),
                    }
                }
            }
        }
        let mut events = Vec::new();
        while let Some(raw) = self.try_pop_buffered_message()? {
            if self.consume_keepalive_reply(&raw) { continue; }
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                if let Some(ev) = parse_cdp_protocol_event(&parsed, now_ms()) {
                    self.record_protocol_event(ev.clone());
                    events.push(ev);
                }
            }
        }
        Ok(events)
    }

    /// Waits passively on `poll(2)` up to `slice` for incoming Chrome lifecycle/dialog events
    /// without firing polling `Runtime.evaluate` RPCs.
    pub(crate) fn wait_for_events_slice(&mut self, slice: Duration) -> Result<Vec<CdpProtocolEvent>, String> {
        let ms = slice.as_millis().clamp(1, 500) as i32;
        if self.buffered_unread_len() == 0 {
            match poll_stream_read(&self.stream, ms) {
                SocketPollState::Timeout => return Ok(Vec::new()),
                SocketPollState::Hangup => return Err("CDP socket hangup (POLLHUP)".to_string()),
                SocketPollState::Ready => {}
            }
        }
        self.drain_incoming_nonblocking()
    }

    /// Background non-blocking keepalive & liveness pump (called every 15s by the persistent CDP broker).
    /// Sends Chromium-native JSON-RPC `Browser.getVersion` over a standard `WsOpcode::Text` frame
    /// (NEVER outbound `WsOpcode::Ping`, which Chromium's embedded `net::WebSocketEncoder` closes with EOF!)
    /// and detects zombie sleep/wake sockets after 3 consecutive unanswered keepalive probes.
    pub(crate) fn keepalive_pump_nonblocking(&mut self) -> Result<(bool, Vec<CdpProtocolEvent>), String> {
        let _ = self.drain_incoming_nonblocking()?;
        let events = self.take_queued_events();
        if self.unacked_pings >= MAX_UNACKED_KEEPALIVE_PINGS {
            return Err(format!(
                "CDP WebSocket closed: zombie socket ({} consecutive unanswered keepalive probes)",
                self.unacked_pings
            ));
        }
        if self.last_activity.elapsed() >= CDP_KEEPALIVE_INTERVAL
            || self.last_rx_activity.elapsed() >= CDP_KEEPALIVE_INTERVAL.saturating_mul(2)
        {
            let id = self.send_rpc_frame("Browser.getVersion", &json!({}), None)?;
            if self.pending_keepalive_ids.len() >= 8 { self.pending_keepalive_ids.pop_front(); }
            self.pending_keepalive_ids.push_back(id);
            self.unacked_pings = self.unacked_pings.saturating_add(1);
            return Ok((true, events));
        }
        Ok((false, events))
    }

    #[cfg(test)]
    pub(crate) fn force_idle_for_keepalive_test(&mut self) {
        let stale = Instant::now() - CDP_KEEPALIVE_INTERVAL - Duration::from_secs(1);
        self.last_activity = stale;
        self.last_rx_activity = stale;
    }

    fn read_ws_message(&mut self, deadline: Instant, cancel: Option<&CancellationToken>) -> Result<String, String> {
        let mut chunk = [0u8; 8192];
        loop {
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return Err("CDP request cancelled".to_string());
            }
            if (self.abort_check)() {
                return Err("CHROME_CDP_HARD_LOCKED: In-flight CDP command preempted by live Manual Hardlock.".to_string());
            }
            if let Some(msg) = self.try_pop_buffered_message()? {
                return Ok(msg);
            }
            let now_inst = Instant::now();
            if now_inst >= deadline {
                return Err("CDP read timeout waiting for response".to_string());
            }
            let slice_ms = deadline.saturating_duration_since(now_inst).min(Duration::from_millis(100)).as_millis().clamp(10, 100) as i32;
            match poll_stream_read(&self.stream, slice_ms) {
                SocketPollState::Timeout => continue,
                SocketPollState::Hangup => return Err("CDP socket hangup (POLLHUP)".to_string()),
                SocketPollState::Ready => {
                    match self.stream.read(&mut chunk) {
                        Ok(0) => return Err("CDP WebSocket EOF".to_string()),
                        Ok(n) => {
                            self.compact_read_buf_if_needed();
                            self.read_buf.extend_from_slice(&chunk[..n]);
                        }
                        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                        Err(e) => return Err(format!("CDP read error: {e}")),
                    }
                }
            }
        }
    }

    /// Sends a CDP command with unified transport-level pre-flight & inline JS dialog guarding,
    /// balanced open/close event tracking (zero stale `pending_dialog` traps), and instant
    /// session-detach / tab-crash / hardlock preemption.
    pub(crate) fn send_cdp_with_events(
        &mut self,
        method: &str,
        params: Value,
        session_id: Option<&str>,
        timeout: Duration,
        beforeunload_policy: CdpBeforeUnloadPolicy,
        cancel: Option<&CancellationToken>,
    ) -> Result<CdpSendOutcome, String> {
        let t0 = Instant::now();
        let events = self.drain_incoming_nonblocking()?;
        let mut auto_handled_dialogs = Vec::new();
        if let Some(sid) = session_id {
            for ev in &events {
                match ev {
                    CdpProtocolEvent::TargetDetached { session_id: es, .. } if es == sid => {
                        return Err(format!("CHROME_SESSION_DETACHED: Target session '{sid}' detached before '{method}'."));
                    }
                    CdpProtocolEvent::TargetCrashed { session_id: es } if es == sid => {
                        return Err(format!("CHROME_TAB_CRASHED: Target session '{sid}' crashed before '{method}'."));
                    }
                    _ => {}
                }
            }
            // Unified pre-flight dialog guard: covers 100% of CDP calls (click, screenshot, eval, a11y, nav).
            if !matches!(
                method,
                "Page.handleJavaScriptDialog" | "Target.closeTarget" | "Target.detachFromTarget" | "Browser.getVersion" | "Target.getTargets"
            ) {
                if let Some(dialog) = self.active_dialogs.get(sid).cloned() {
                    let decision = decide_js_dialog_action(&dialog, method, beforeunload_policy);
                    match decision {
                        CdpDialogDecision::AutoAccept | CdpDialogDecision::AutoDismiss => {
                            let accept = decision == CdpDialogDecision::AutoAccept;
                            let resolve_res = self.send_cdp_with_events(
                                "Page.handleJavaScriptDialog",
                                json!({ "accept": accept }),
                                Some(sid),
                                Duration::from_secs(3),
                                CdpBeforeUnloadPolicy::Accept,
                                cancel,
                            );
                            self.active_dialogs.remove(sid);
                            self.record_protocol_event(CdpProtocolEvent::JsDialogClosed {
                                session_id: sid.to_string(),
                                result: accept,
                            });
                            match resolve_res {
                                Ok(_) => {
                                    auto_handled_dialogs.push(AutoHandledDialog {
                                        dialog_type: dialog.dialog_type,
                                        message: dialog.message,
                                        accepted: accept,
                                    });
                                }
                                Err(ref e) if is_no_dialog_showing_error(e) => {}
                                Err(e) => return Err(e),
                            }
                        }
                        CdpDialogDecision::InterruptWithError => {
                            return Err(format!(
                                "CHROME_JS_DIALOG_OPEN: Pending '{}' dialog blocks '{}' (message='{}'). Call browser_use(action='dialog', accept=true|false) to handle it.",
                                dialog.dialog_type, method, dialog.message
                            ));
                        }
                        CdpDialogDecision::ObserveOnly => {}
                    }
                }
            }
        }

        let id = self.send_rpc_frame(method, &params, session_id)?;
        let deadline = Instant::now() + timeout;
        loop {
            let raw = self.read_ws_message(deadline, cancel).map_err(|e| {
                let expr_hint = params.get("expression").and_then(Value::as_str).map(|s| s.chars().take(80).collect::<String>()).unwrap_or_default();
                format!("{e} (method={method}, id={id}, expr='{expr_hint}')")
            })?;
            if self.consume_keepalive_reply(&raw) { continue; }
            let parsed: Value = match serde_json::from_str(&raw) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if parsed.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(err) = parsed.get("error") {
                    let msg = err.get("message").and_then(Value::as_str).unwrap_or("Unknown CDP error");
                    if method == "Page.handleJavaScriptDialog" && is_no_dialog_showing_error(msg) {
                        if let Some(sid) = session_id {
                            self.active_dialogs.remove(sid);
                            self.record_protocol_event(CdpProtocolEvent::JsDialogClosed {
                                session_id: sid.to_string(),
                                result: false,
                            });
                        }
                    }
                    return Err(format!("CDP {method} failed: {msg}"));
                }
                if method == "Page.handleJavaScriptDialog" {
                    if let Some(sid) = session_id {
                        self.active_dialogs.remove(sid);
                        let acc = params.get("accept").and_then(Value::as_bool).unwrap_or(true);
                        self.record_protocol_event(CdpProtocolEvent::JsDialogClosed {
                            session_id: sid.to_string(),
                            result: acc,
                        });
                    }
                }
                return Ok(CdpSendOutcome {
                    result: parsed.get("result").cloned().unwrap_or_else(|| json!({})),
                    auto_handled_dialogs,
                    rtt_ms: t0.elapsed().as_millis() as u64,
                });
            }
            if let Some(ev) = parse_cdp_protocol_event(&parsed, now_ms()) {
                self.record_protocol_event(ev.clone());
                match &ev {
                    CdpProtocolEvent::JsDialogOpening { session_id: ev_sid, dialog }
                        if session_id.is_none_or(|s| ev_sid.is_empty() || s == ev_sid) =>
                    {
                        let decision = decide_js_dialog_action(dialog, method, beforeunload_policy);
                        let target_sid = if !ev_sid.is_empty() { Some(ev_sid.as_str()) } else { session_id };
                        match decision {
                            CdpDialogDecision::AutoAccept | CdpDialogDecision::AutoDismiss => {
                                let accept = decision == CdpDialogDecision::AutoAccept;
                                let _ = self.send_rpc_frame("Page.handleJavaScriptDialog", &json!({ "accept": accept }), target_sid);
                                // Emit balanced JsDialogClosed immediately so session_pool never retains a
                                // stale pending_dialog when Chrome finishes Page.navigate before Closed arrives.
                                if let Some(tsid) = target_sid {
                                    self.active_dialogs.remove(tsid);
                                    self.record_protocol_event(CdpProtocolEvent::JsDialogClosed {
                                        session_id: tsid.to_string(),
                                        result: accept,
                                    });
                                }
                                auto_handled_dialogs.push(AutoHandledDialog {
                                    dialog_type: dialog.dialog_type.clone(),
                                    message: dialog.message.clone(),
                                    accepted: accept,
                                });
                                continue;
                            }
                            CdpDialogDecision::InterruptWithError => {
                                return Err(format!(
                                    "CHROME_JS_DIALOG_OPEN: JavaScript '{}' dialog blocked '{}' (message='{}'). Call browser_use(action='dialog', accept=true|false) to handle it.",
                                    dialog.dialog_type, method, dialog.message
                                ));
                            }
                            CdpDialogDecision::ObserveOnly => {}
                        }
                    }
                    CdpProtocolEvent::TargetDetached { session_id: ev_sid, .. }
                        if session_id.is_some_and(|s| s == ev_sid) =>
                    {
                        return Err(format!("CHROME_SESSION_DETACHED: Target session '{ev_sid}' detached during '{method}'."));
                    }
                    CdpProtocolEvent::TargetCrashed { session_id: ev_sid }
                        if session_id.is_some_and(|s| s == ev_sid) =>
                    {
                        return Err(format!("CHROME_TAB_CRASHED: Target session '{ev_sid}' crashed during '{method}'."));
                    }
                    _ => {}
                }
            }
        }
    }

    /// Compatibility wrapper delegating to [`Self::send_cdp_with_events`].
    pub(crate) fn send_cdp(
        &mut self,
        method: &str,
        params: Value,
        session_id: Option<&str>,
        timeout: Duration,
        cancel: Option<&CancellationToken>,
    ) -> Result<Value, String> {
        self.send_cdp_with_events(method, params, session_id, timeout, CdpBeforeUnloadPolicy::Accept, cancel)
            .map(|o| o.result)
    }

    /// Zero-`serde_json::Value` CDP RPC returning the raw JSON-RPC response text for large typed
    /// payloads (`Accessibility.getFullAXTree`) while still processing interleaved protocol events.
    pub(crate) fn send_cdp_raw_json(
        &mut self,
        method: &str,
        params: Value,
        session_id: Option<&str>,
        timeout: Duration,
        cancel: Option<&CancellationToken>,
    ) -> Result<String, String> {
        let events = self.drain_incoming_nonblocking()?;
        if let Some(sid) = session_id {
            for ev in &events {
                match ev {
                    CdpProtocolEvent::TargetDetached { session_id: es, .. } if es == sid => {
                        return Err(format!("CHROME_SESSION_DETACHED: Target session '{sid}' detached before '{method}'."));
                    }
                    CdpProtocolEvent::TargetCrashed { session_id: es } if es == sid => {
                        return Err(format!("CHROME_TAB_CRASHED: Target session '{sid}' crashed before '{method}'."));
                    }
                    _ => {}
                }
            }
        }
        let id = self.send_rpc_frame(method, &params, session_id)?;
        let deadline = Instant::now() + timeout;
        loop {
            let raw = self.read_ws_message(deadline, cancel)?;
            if cdp_json_matches_rpc_id(&raw, id) { return Ok(raw); }
            if self.consume_keepalive_reply(&raw) { continue; }
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                if parsed.get("id").and_then(Value::as_u64) == Some(id) {
                    return Ok(raw);
                }
                if let Some(ev) = parse_cdp_protocol_event(&parsed, now_ms()) {
                    self.record_protocol_event(ev.clone());
                    match &ev {
                        CdpProtocolEvent::TargetDetached { session_id: ev_sid, .. }
                            if session_id.is_some_and(|s| s == ev_sid) =>
                        {
                            return Err(format!("CHROME_SESSION_DETACHED: Target session '{ev_sid}' detached during '{method}'."));
                        }
                        CdpProtocolEvent::TargetCrashed { session_id: ev_sid }
                            if session_id.is_some_and(|s| s == ev_sid) =>
                        {
                            return Err(format!("CHROME_TAB_CRASHED: Target session '{ev_sid}' crashed during '{method}'."));
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// Fast browser-level liveness probe (`Browser.getVersion`, 2.5s budget) distinguishing:
    /// - `Alive`: Chrome answered cleanly (tab was merely slow).
    /// - `TimedOut`: TCP socket stayed open while Chrome's UI thread was busy (do NOT tear down an approved socket!).
    /// - `Dead`: True transport loss (`EOF`/`POLLHUP`/`Broken pipe`/`Close`).
    pub(crate) fn probe_liveness_detailed(&mut self) -> CdpLivenessProbe {
        match self.send_cdp("Browser.getVersion", json!({}), None, Duration::from_millis(2_500), None) {
            Ok(_) => CdpLivenessProbe::Alive,
            Err(e) => {
                if crate::plumbing::cdp_session_state::classify_cdp_error(&e).is_fatal_socket_loss() {
                    CdpLivenessProbe::Dead(e)
                } else {
                    CdpLivenessProbe::TimedOut
                }
            }
        }
    }

    /// Fast browser-level liveness probe returning `true` when Chrome answers `Browser.getVersion`.
    #[allow(dead_code)]
    pub(crate) fn verify_liveness_probe(&mut self) -> bool {
        matches!(self.probe_liveness_detailed(), CdpLivenessProbe::Alive)
    }
}
