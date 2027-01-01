// [LAYER: INFRASTRUCTURE]
//! Dual-transport `IJoyEngine` adapter bridging `HEAV3NS-MICRO` and `MEOW-JOY` strictly
//! over the versioned `meow-joy/v1` protocol:
//! - `NativeJoyEngine` (default): zero-copy in-process `meow_joy::protocol::dispatch_request`
//!   backed by `MEOW-JOY`'s warm L1 hot caches.
//! - `ExternalServeJoyEngine`: decoupled persistent `meow-joy serve` NDJSON stdio daemon client
//!   activated via `MEOW_JOY_TRANSPORT=external` or explicit `ExternalServeJoyEngine::new(bin)`.

use crate::domain::interfaces::IJoyEngine;
use crate::plumbing::hash_and_math::lock_unpoison;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const MAX_DAEMON_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
static PROTO_REQ_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_req_id() -> String {
    format!("mj-{}", PROTO_REQ_SEQ.fetch_add(1, Ordering::Relaxed))
}

/// Zero-copy in-process transport calling `meow_joy::protocol::dispatch_request` directly.
#[derive(Debug, Default, Clone, Copy)]
pub struct NativeJoyEngine;

impl IJoyEngine for NativeJoyEngine {
    fn transport_name(&self) -> &str {
        "native-in-process"
    }

    fn engine_version(&self) -> String {
        meow_joy::engine_version().to_string()
    }

    fn invoke(&self, method: &str, params: Value) -> Result<Value, String> {
        let req = meow_joy::protocol::ProtocolRequest {
            v: meow_joy::protocol::PROTOCOL_WIRE_MAJOR,
            id: next_req_id(),
            method: method.to_string(),
            params,
        };
        let resp = meow_joy::protocol::dispatch_request(&req);
        if resp.ok {
            Ok(resp.result.unwrap_or(Value::Null))
        } else if let Some(err) = resp.error {
            Err(format!("{}: {}", err.code, err.message))
        } else {
            Err(format!("MEOW-JOY protocol error for method '{method}'"))
        }
    }

    fn evict_path(&self, path: &std::path::Path) {
        meow_joy::evict_file_cache(path);
    }
}

impl NativeJoyEngine {
    /// Flushes MEOW-JOY's off-lock FIFO WAL persistence queue cleanly (e.g. before daemon shutdown).
    pub fn flush_persistence(&self) -> bool {
        meow_joy::flush_persistence_queue()
    }
}

/// Flushes MEOW-JOY's global off-lock FIFO WAL persistence queue on worker shutdown.
pub fn flush_joy_persistence_queue() -> bool {
    meow_joy::flush_persistence_queue()
}

struct DaemonProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    version: String,
}

impl Drop for DaemonProcess {
    fn drop(&mut self) {
        let _ = writeln!(
            self.stdin,
            r#"{{"v":1,"id":"shutdown","method":"shutdown","params":{{}}}}"#
        );
        let _ = self.stdin.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_bounded_line(reader: &mut BufReader<ChildStdout>, max_bytes: usize) -> Result<String, String> {
    let mut buf = Vec::with_capacity(4096);
    let mut total = 0usize;
    loop {
        let chunk = reader
            .fill_buf()
            .map_err(|e| format!("External meow-joy daemon read failed: {e}"))?;
        if chunk.is_empty() {
            break;
        }
        if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if total + take > max_bytes {
                reader.consume(take);
                return Err(format!(
                    "External meow-joy daemon response exceeded {max_bytes}-byte bound"
                ));
            }
            buf.extend_from_slice(&chunk[..take]);
            total += take;
            reader.consume(take);
            break;
        } else {
            let take = chunk.len();
            if total + take > max_bytes {
                reader.consume(take);
                return Err(format!(
                    "External meow-joy daemon response exceeded {max_bytes}-byte bound"
                ));
            }
            buf.extend_from_slice(chunk);
            total += take;
            reader.consume(take);
        }
    }
    if total == 0 {
        return Err("External meow-joy daemon closed stdout unexpectedly".to_string());
    }
    String::from_utf8(buf).map_err(|e| format!("External meow-joy daemon sent invalid UTF-8: {e}"))
}

/// Decoupled out-of-process persistent NDJSON client talking to `meow-joy serve`.
/// Isolates Control-plane RPCs (`hello`, `capabilities`, `explain`) onto a dedicated channel so
/// heavy `WorkspaceIo` audits never cause head-of-line blocking for Control-plane queries.
pub struct ExternalServeJoyEngine {
    binary_path: PathBuf,
    control_daemon: Mutex<Option<DaemonProcess>>,
    io_daemon: Mutex<Option<DaemonProcess>>,
}

impl ExternalServeJoyEngine {
    pub fn new(binary_path: impl Into<PathBuf>) -> Self {
        Self {
            binary_path: binary_path.into(),
            control_daemon: Mutex::new(None),
            io_daemon: Mutex::new(None),
        }
    }

    fn spawn_daemon(&self) -> Result<DaemonProcess, String> {
        let mut child = Command::new(&self.binary_path)
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                format!(
                    "Failed to spawn external meow-joy daemon '{}': {e}",
                    self.binary_path.display()
                )
            })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Failed to attach stdin to external meow-joy daemon".to_string())?;
        let stdout_raw = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to attach stdout to external meow-joy daemon".to_string())?;
        let mut stdout = BufReader::new(stdout_raw);
        let ready_line = read_bounded_line(&mut stdout, MAX_DAEMON_RESPONSE_BYTES)?;
        let ready_val: Value = serde_json::from_str(ready_line.trim())
            .map_err(|e| format!("Invalid ready handshake from external meow-joy daemon: {e}"))?;
        if ready_val.get("type").and_then(Value::as_str) != Some("ready")
            || ready_val.get("protocol").and_then(Value::as_str) != Some("meow-joy/v1")
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "Unexpected handshake from external meow-joy daemon: {}",
                ready_line.trim()
            ));
        }
        let version = ready_val
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        Ok(DaemonProcess {
            child,
            stdin,
            stdout,
            version,
        })
    }

    fn send_once(proc: &mut DaemonProcess, req_id: &str, method: &str, params: &Value) -> Result<Value, String> {
        let wire = json!({
            "v": 1,
            "id": req_id,
            "method": method,
            "params": params,
        });
        let encoded = serde_json::to_string(&wire)
            .map_err(|e| format!("Failed to serialize meow-joy/v1 request: {e}"))?;
        writeln!(proc.stdin, "{encoded}")
            .and_then(|_| proc.stdin.flush())
            .map_err(|e| format!("External meow-joy daemon write failed: {e}"))?;
        let line = read_bounded_line(&mut proc.stdout, MAX_DAEMON_RESPONSE_BYTES)?;
        let resp: Value = serde_json::from_str(line.trim())
            .map_err(|e| format!("Malformed JSON response from external meow-joy daemon: {e}"))?;
        if resp.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(resp.get("result").cloned().unwrap_or(Value::Null))
        } else {
            let code = resp
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(Value::as_str)
                .unwrap_or("DAEMON_ERROR");
            let msg = resp
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("External meow-joy daemon returned error");
            Err(format!("{code}: {msg}"))
        }
    }
}

impl IJoyEngine for ExternalServeJoyEngine {
    fn transport_name(&self) -> &str {
        "external-serve-daemon"
    }

    fn engine_version(&self) -> String {
        let mut guard = lock_unpoison(&self.control_daemon);
        if let Some(ref proc) = *guard {
            return proc.version.clone();
        }
        if let Ok(proc) = self.spawn_daemon() {
            let ver = proc.version.clone();
            *guard = Some(proc);
            return ver;
        }
        "external".to_string()
    }

    fn invoke(&self, method: &str, params: Value) -> Result<Value, String> {
        let req_id = next_req_id();
        let slot = if matches!(
            method,
            "hello"
                | "capabilities"
                | "explain"
                | "skills.list"
                | "skills.get"
                | "trust.rules"
                | "pressure.status"
                | "pressure.list"
                | "pressure.gate"
                | "pressure.dossier"
                | "cache.stats"
        ) {
            &self.control_daemon
        } else {
            &self.io_daemon
        };
        let mut guard = lock_unpoison(slot);
        if guard.is_none() {
            *guard = Some(self.spawn_daemon()?);
        }
        if let Some(ref mut proc) = *guard {
            match Self::send_once(proc, &req_id, method, &params) {
                Ok(v) => return Ok(v),
                Err(first_err) if first_err.contains("write failed") || first_err.contains("closed stdout") => {
                    // Auto-restart once on broken pipe / EOF
                    *guard = Some(self.spawn_daemon()?);
                    if let Some(ref mut fresh) = *guard {
                        return Self::send_once(fresh, &req_id, method, &params);
                    }
                    return Err(first_err);
                }
                Err(e) => return Err(e),
            }
        }
        Err("External meow-joy daemon unavailable".to_string())
    }

    fn evict_path(&self, path: &std::path::Path) {
        let mut guard = lock_unpoison(&self.io_daemon);
        if let Some(ref mut proc) = *guard {
            let req_id = next_req_id();
            let _ = Self::send_once(
                proc,
                &req_id,
                "cache.evict",
                &json!({ "path": path.to_string_lossy() }),
            );
        }
    }
}

/// Resolves the process-wide `IJoyEngine` transport:
/// - Default: `NativeJoyEngine` (zero-copy in-process `meow-joy/v1`)
/// - Opt-in decoupled daemon: `MEOW_JOY_TRANSPORT=external` (uses `MEOW_JOY_BIN` or `meow-joy` on PATH)
pub fn build_joy_engine_from_env() -> Arc<dyn IJoyEngine> {
    let transport = std::env::var("MEOW_JOY_TRANSPORT")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if matches!(transport.as_str(), "external" | "daemon" | "serve") {
        let bin = std::env::var("MEOW_JOY_BIN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "meow-joy".to_string());
        return Arc::new(ExternalServeJoyEngine::new(bin));
    }
    Arc::new(NativeJoyEngine)
}

/// Process-wide shared `IJoyEngine` singleton for tools, RPCs, slash commands, and `doctor`.
pub fn shared_joy_engine() -> Arc<dyn IJoyEngine> {
    static ENGINE: OnceLock<Arc<dyn IJoyEngine>> = OnceLock::new();
    Arc::clone(ENGINE.get_or_init(build_joy_engine_from_env))
}
