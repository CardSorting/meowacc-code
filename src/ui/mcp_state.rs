// [LAYER: UI]
//! Protocol state, JSON-RPC 2.0 envelope validator, and ABA-safe in-flight cancellation registry
//! for the native MCP server (`heav3ns-micro mcp`).

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::secret_redactor::DeterministicSecretRedactor;
use crate::ui::mcp_transport::McpTransportStats;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

/// Shared runtime context passed into every MCP tool call, progress emitter, and resource read.
pub struct McpContext {
    pub engine: Arc<AgentEngine>,
    pub bot_pool: Arc<BotRuntimePool>,
    pub overlay_state: Arc<Mutex<OverlaySessionState>>,
    pub worker_wake: Arc<Notify>,
    pub transport_stats: Arc<McpTransportStats>,
    pub local_only: bool,
    pub allow_direct_tools: bool,
}

/// Recursively redacts secret material from outbound JSON values before leaving MCP.
pub fn redact_json_secrets(val: &Value) -> Value {
    match val {
        Value::String(s) => Value::String(DeterministicSecretRedactor::redact(s)),
        Value::Array(items) => Value::Array(items.iter().map(redact_json_secrets).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), redact_json_secrets(v))).collect()),
        other => other.clone(),
    }
}

/// Truncates UTF-8 text cleanly at a valid char boundary to stay within `max_bytes`.
pub fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> (String, bool) {
    if s.len() <= max_bytes {
        return (s.to_string(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let suffix = format!("\n...[truncated: {} bytes omitted]", s.len() - end);
    (format!("{}{}", &s[..end], suffix), true)
}

pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-03-26", "2024-11-05"];
pub const MAX_INFLIGHT_MCP_REQUESTS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpLifecycle {
    Uninitialized,
    Initializing,
    Ready,
}

#[derive(Debug, Clone, Default)]
struct LifecycleInner {
    phase: McpLifecycle,
    protocol_version: Option<&'static str>,
    client_name: Option<String>,
    client_version: Option<String>,
}

impl Default for McpLifecycle {
    fn default() -> Self { Self::Uninitialized }
}

/// Thread-safe lifecycle state machine (never held across `.await`).
#[derive(Default)]
pub struct McpLifecycleState {
    inner: Mutex<LifecycleInner>,
}

impl McpLifecycleState {
    pub fn phase(&self) -> McpLifecycle {
        lock_unpoison(&self.inner).phase
    }

    pub fn is_initialized(&self) -> bool {
        lock_unpoison(&self.inner).phase != McpLifecycle::Uninitialized
    }

    pub fn negotiate_and_begin(&self, requested_ver: Option<&str>, client_info: Option<&Value>) -> Result<&'static str, &'static str> {
        let mut st = lock_unpoison(&self.inner);
        if st.phase != McpLifecycle::Uninitialized {
            return Err("Server already initialized");
        }
        let negotiated = requested_ver
            .and_then(|cv| SUPPORTED_PROTOCOL_VERSIONS.iter().copied().find(|v| *v == cv))
            .unwrap_or(SUPPORTED_PROTOCOL_VERSIONS[0]);
        st.phase = McpLifecycle::Initializing;
        st.protocol_version = Some(negotiated);
        if let Some(ci) = client_info.and_then(Value::as_object) {
            st.client_name = ci.get("name").and_then(Value::as_str).map(|s| s.chars().take(120).collect());
            st.client_version = ci.get("version").and_then(Value::as_str).map(|s| s.chars().take(64).collect());
        }
        Ok(negotiated)
    }

    pub fn mark_ready(&self) {
        let mut st = lock_unpoison(&self.inner);
        if st.phase == McpLifecycle::Initializing {
            st.phase = McpLifecycle::Ready;
        }
    }

    pub fn snapshot(&self) -> Value {
        let st = lock_unpoison(&self.inner);
        json!({
            "phase": format!("{:?}", st.phase),
            "protocolVersion": st.protocol_version,
            "clientName": st.client_name,
            "clientVersion": st.client_version
        })
    }
}

/// ABA-safe generation-stamped cancellation registry preventing duplicate live ID collisions.
#[derive(Default)]
pub struct InFlightRegistry {
    next_gen: AtomicU64,
    entries: Mutex<HashMap<String, (u64, CancellationToken, bool)>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterError {
    DuplicateId,
    CapacityExceeded,
}

impl InFlightRegistry {
    /// Registers a new live request token; fails closed on duplicate active ID or full table.
    pub fn try_register(self: &Arc<Self>, key: String, token: CancellationToken) -> Result<InFlightGuard, RegisterError> {
        let generation = self.next_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let mut map = lock_unpoison(&self.entries);
        if map.contains_key(&key) {
            return Err(RegisterError::DuplicateId);
        }
        if map.len() >= MAX_INFLIGHT_MCP_REQUESTS * 2 {
            return Err(RegisterError::CapacityExceeded);
        }
        map.insert(key.clone(), (generation, token, false));
        Ok(InFlightGuard { registry: Arc::clone(self), key, generation })
    }

    pub fn cancel(&self, key: &str) -> bool {
        if let Some((_, tok, by_client)) = lock_unpoison(&self.entries).get_mut(key) {
            *by_client = true;
            tok.cancel();
            return true;
        }
        false
    }

    pub fn cancel_all(&self) {
        for (_, tok, _) in lock_unpoison(&self.entries).values() {
            tok.cancel();
        }
    }

    pub fn was_client_cancelled(&self, key: &str, expected_gen: u64) -> bool {
        lock_unpoison(&self.entries)
            .get(key)
            .is_some_and(|(g, _, by_client)| *g == expected_gen && *by_client)
    }

    pub fn remove_if_gen(&self, key: &str, expected_gen: u64) {
        let mut map = lock_unpoison(&self.entries);
        if map.get(key).is_some_and(|(g, _, _)| *g == expected_gen) {
            map.remove(key);
        }
    }

    pub fn len(&self) -> usize {
        lock_unpoison(&self.entries).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// RAII witness ensuring an in-flight entry is removed ONLY if its generation still matches (ABA-safe).
pub struct InFlightGuard {
    registry: Arc<InFlightRegistry>,
    key: String,
    generation: u64,
}

impl InFlightGuard {
    pub fn was_client_cancelled(&self) -> bool {
        self.registry.was_client_cancelled(&self.key, self.generation)
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.registry.remove_if_gen(&self.key, self.generation);
    }
}

/// RFC 5424 logging levels supported by the MCP `logging/setLevel` & `notifications/message` spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum McpLogLevel {
    Debug = 0,
    Info = 1,
    Notice = 2,
    Warning = 3,
    Error = 4,
    Critical = 5,
    Alert = 6,
    Emergency = 7,
}

impl McpLogLevel {
    pub fn from_mcp_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "debug" => Some(Self::Debug),
            "info" => Some(Self::Info),
            "notice" => Some(Self::Notice),
            "warning" => Some(Self::Warning),
            "error" => Some(Self::Error),
            "critical" => Some(Self::Critical),
            "alert" => Some(Self::Alert),
            "emergency" => Some(Self::Emergency),
            _ => None,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Debug,
            1 => Self::Info,
            2 => Self::Notice,
            3 => Self::Warning,
            4 => Self::Error,
            5 => Self::Critical,
            6 => Self::Alert,
            _ => Self::Emergency,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Notice => "notice",
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Critical => "critical",
            Self::Alert => "alert",
            Self::Emergency => "emergency",
        }
    }
}

/// Bounded thread-safe registry of client-subscribed MCP resource URIs (`resources/subscribe`).
#[derive(Default)]
pub struct McpSubscriptionRegistry {
    uris: Mutex<BTreeSet<String>>,
}

impl McpSubscriptionRegistry {
    pub fn subscribe(&self, uri: &str) {
        let mut set = lock_unpoison(&self.uris);
        if set.len() < 32 {
            set.insert(uri.to_string());
        }
    }

    pub fn unsubscribe(&self, uri: &str) -> bool {
        lock_unpoison(&self.uris).remove(uri)
    }

    pub fn snapshot(&self) -> Vec<String> {
        lock_unpoison(&self.uris).iter().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        lock_unpoison(&self.uris).is_empty()
    }
}

/// Shared MCP server coordination state (lifecycle + ABA-safe cancellation registry + log level + subscriptions).
pub struct McpServerState {
    pub lifecycle: McpLifecycleState,
    pub inflight: Arc<InFlightRegistry>,
    pub subscriptions: Arc<McpSubscriptionRegistry>,
    min_log_level: AtomicU8,
}

impl Default for McpServerState {
    fn default() -> Self {
        Self {
            lifecycle: McpLifecycleState::default(),
            inflight: Arc::new(InFlightRegistry::default()),
            subscriptions: Arc::new(McpSubscriptionRegistry::default()),
            min_log_level: AtomicU8::new(McpLogLevel::Info as u8),
        }
    }
}

impl McpServerState {
    pub fn set_log_level(&self, level: McpLogLevel) {
        self.min_log_level.store(level as u8, Ordering::Release);
    }

    pub fn log_level(&self) -> McpLogLevel {
        McpLogLevel::from_u8(self.min_log_level.load(Ordering::Acquire))
    }

    pub fn should_emit_log(&self, level: McpLogLevel) -> bool {
        level >= self.log_level()
    }
}

/// Canonicalizes JSON-RPC 2.0 `string | number` request IDs into collision-free lookup keys.
pub fn canonical_id_key(id: &Value) -> String {
    match id {
        Value::String(s) => format!("s:{s}"),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() { format!("i:{i}") }
            else if let Some(u) = n.as_u64() { format!("u:{u}") }
            else { format!("f:{n}") }
        }
        _ => String::new(),
    }
}

pub fn is_valid_rpc_id(v: &Value) -> bool {
    v.is_string() || v.is_number() || v.is_null()
}

pub fn rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn rpc_err(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Strictly validated JSON-RPC 2.0 incoming message.
pub enum ParsedMcpFrame {
    Request { id: Value, method: String, params: Value },
    Notification { method: String, params: Value },
    Invalid { error_response: Value },
}

/// Validates a JSON value against JSON-RPC 2.0 envelope rules without panicking.
pub fn parse_jsonrpc_envelope(msg: &Value) -> ParsedMcpFrame {
    let Some(obj) = msg.as_object() else {
        return ParsedMcpFrame::Invalid { error_response: rpc_err(Value::Null, -32600, "Invalid Request: expected JSON object") };
    };
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        let id = obj.get("id").filter(|v| is_valid_rpc_id(v)).cloned().unwrap_or(Value::Null);
        return ParsedMcpFrame::Invalid { error_response: rpc_err(id, -32600, "Invalid Request: 'jsonrpc' must be '2.0'") };
    }
    if let Some(raw_id) = obj.get("id") {
        if !is_valid_rpc_id(raw_id) {
            return ParsedMcpFrame::Invalid { error_response: rpc_err(Value::Null, -32600, "Invalid Request: 'id' must be string, number, or null") };
        }
    }
    let Some(method) = obj.get("method").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        let id = obj.get("id").cloned().unwrap_or(Value::Null);
        return ParsedMcpFrame::Invalid { error_response: rpc_err(id, -32600, "Invalid Request: missing or invalid 'method'") };
    };
    let params = match obj.get("params") {
        None | Some(Value::Null) => json!({}),
        Some(v) if v.is_object() => v.clone(),
        Some(_) => {
            let id = obj.get("id").cloned().unwrap_or(Value::Null);
            return ParsedMcpFrame::Invalid { error_response: rpc_err(id, -32602, "Invalid params: expected JSON object") };
        }
    };
    match obj.get("id").cloned().filter(|v| !v.is_null()) {
        Some(id) => ParsedMcpFrame::Request { id, method: method.to_string(), params },
        None => ParsedMcpFrame::Notification { method: method.to_string(), params },
    }
}
