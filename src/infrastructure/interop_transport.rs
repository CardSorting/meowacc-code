// [LAYER: INFRASTRUCTURE]
//! Concrete cross-environment `IControlTransport` adapters enabling forward deployment across:
//! 1. **Reusable-Slab Stream JSONL (`StreamJsonlTransport`)** — stdio/pipes/sockets with zero
//!    per-frame `String` allocation and hard `max_frame_bytes` OOM defense.
//! 2. **Compact Binary `HCTL` v1 (`HctlStreamTransport`)** — 16-byte header + IEEE CRC32 +
//!    winner-take-all `flate2` compression for ultra-low-bandwidth / low-CPU edge links.
//! 3. **In-Memory Ring Bridge (`InMemoryRingTransport`)** — zero-OS-syscall frame channel for
//!    WASI, embedded FFI hosts, and deterministic zero-alloc testing.
//! 4. **Sidecar Socket Listeners (`bind_loopback_tcp_control`, `bind_unix_control_socket`)** —
//!    persistent container / Kubernetes / SSH-forwarded sidecar endpoints (`0o600` Unix socket,
//!    strict `127.0.0.1` loopback enforcement).

use crate::domain::interfaces::interop::{
    ControlTransportStats, ControlWireFormat, IControlTransport,
};
use crate::plumbing::wire_cursor::{
    decode_hctl_frame_into, encode_hctl_frame_into, ControlFrameHeader, HCTL_FLAG_JSON,
    HCTL_HEADER_LEN,
};
use std::collections::VecDeque;
use std::io::{BufRead, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(unix)]
use std::path::Path;
use std::time::Duration;

/// Deterministic timeout & socket-hygiene policy preventing slowloris / half-open hangs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlSocketPolicy {
    pub read_timeout_ms: u64,
    pub write_timeout_ms: u64,
    pub tcp_nodelay: bool,
}

impl Default for ControlSocketPolicy {
    fn default() -> Self {
        Self {
            read_timeout_ms: 15_000,
            write_timeout_ms: 5_000,
            tcp_nodelay: true,
        }
    }
}

/// Applies strict read/write timeouts and `TCP_NODELAY` to an accepted loopback TCP control stream.
pub fn configure_tcp_control_stream(
    stream: &TcpStream,
    policy: ControlSocketPolicy,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(Duration::from_millis(policy.read_timeout_ms.max(100))))
        .map_err(|e| format!("CONTROL_TCP_READ_TIMEOUT_ERR: {e}"))?;
    stream
        .set_write_timeout(Some(Duration::from_millis(policy.write_timeout_ms.max(100))))
        .map_err(|e| format!("CONTROL_TCP_WRITE_TIMEOUT_ERR: {e}"))?;
    stream
        .set_nodelay(policy.tcp_nodelay)
        .map_err(|e| format!("CONTROL_TCP_NODELAY_ERR: {e}"))?;
    Ok(())
}

/// Applies strict read/write timeouts to an accepted Unix domain control stream.
#[cfg(unix)]
pub fn configure_unix_control_stream(
    stream: &UnixStream,
    policy: ControlSocketPolicy,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(Duration::from_millis(policy.read_timeout_ms.max(100))))
        .map_err(|e| format!("CONTROL_UNIX_READ_TIMEOUT_ERR: {e}"))?;
    stream
        .set_write_timeout(Some(Duration::from_millis(policy.write_timeout_ms.max(100))))
        .map_err(|e| format!("CONTROL_UNIX_WRITE_TIMEOUT_ERR: {e}"))?;
    Ok(())
}

/// Bounded reusable-slab JSONL transport over any `BufRead + Write` pair.
pub struct StreamJsonlTransport<R: BufRead + Send, W: Write + Send> {
    reader: R,
    writer: W,
    kind: &'static str,
    max_frame_bytes: usize,
    stats: ControlTransportStats,
}

impl<R: BufRead + Send, W: Write + Send> StreamJsonlTransport<R, W> {
    pub fn new(reader: R, writer: W, kind: &'static str, max_frame_bytes: usize) -> Self {
        Self {
            reader,
            writer,
            kind,
            max_frame_bytes: max_frame_bytes.max(1024),
            stats: ControlTransportStats::default(),
        }
    }
}

impl<R: BufRead + Send, W: Write + Send> IControlTransport for StreamJsonlTransport<R, W> {
    fn transport_kind(&self) -> &'static str {
        self.kind
    }

    fn wire_format(&self) -> ControlWireFormat {
        ControlWireFormat::Jsonl
    }

    fn max_frame_bytes(&self) -> usize {
        self.max_frame_bytes
    }

    fn recv_frame_into(&mut self, scratch: &mut Vec<u8>) -> Result<Option<usize>, String> {
        scratch.clear();
        let mut total = 0usize;
        let mut oversized = false;
        loop {
            let chunk = self
                .reader
                .fill_buf()
                .map_err(|e| format!("JSONL_READ_ERR: {e}"))?;
            if chunk.is_empty() {
                if total == 0 {
                    return Ok(None);
                }
                break;
            }
            let (consume, found_nl) = match chunk.iter().position(|&b| b == b'\n') {
                Some(idx) => (idx + 1, true),
                None => (chunk.len(), false),
            };
            total = total.saturating_add(consume);
            if total > self.max_frame_bytes {
                oversized = true;
            } else if !oversized {
                let copy_len = if found_nl { consume - 1 } else { consume };
                scratch.extend_from_slice(&chunk[..copy_len]);
            }
            self.reader.consume(consume);
            if found_nl {
                break;
            }
        }
        if oversized {
            scratch.clear();
            self.stats.rejected_oversized = self.stats.rejected_oversized.saturating_add(1);
            return Err(format!(
                "JSONL_FRAME_OVERSIZED: exceeded {}B cap",
                self.max_frame_bytes
            ));
        }
        if scratch.last() == Some(&b'\r') {
            scratch.pop();
        }
        self.stats.frames_rx = self.stats.frames_rx.saturating_add(1);
        self.stats.bytes_rx = self.stats.bytes_rx.saturating_add(scratch.len() as u64);
        Ok(Some(scratch.len()))
    }

    fn send_frame(&mut self, payload: &[u8]) -> Result<(), String> {
        if payload.len() > self.max_frame_bytes {
            return Err(format!(
                "JSONL_TX_OVERSIZED: {}B > {}B",
                payload.len(),
                self.max_frame_bytes
            ));
        }
        self.writer
            .write_all(payload)
            .and_then(|()| self.writer.write_all(b"\n"))
            .and_then(|()| self.writer.flush())
            .map_err(|e| format!("JSONL_WRITE_ERR: {e}"))?;
        self.stats.frames_tx = self.stats.frames_tx.saturating_add(1);
        self.stats.bytes_tx = self
            .stats
            .bytes_tx
            .saturating_add((payload.len() + 1) as u64);
        Ok(())
    }

    fn stats(&self) -> ControlTransportStats {
        self.stats
    }
}

/// Compact `HCTL` v1 binary framing transport over any `Read + Write` stream using dual
/// reusable RX/TX slabs (`0` steady-state heap allocations on raw frames).
pub struct HctlStreamTransport<R: Read + Send, W: Write + Send> {
    reader: R,
    writer: W,
    kind: &'static str,
    max_frame_bytes: usize,
    wire_slab: Vec<u8>,
    tx_slab: Vec<u8>,
    stats: ControlTransportStats,
}

impl<R: Read + Send, W: Write + Send> HctlStreamTransport<R, W> {
    pub fn new(reader: R, writer: W, kind: &'static str, max_frame_bytes: usize) -> Self {
        Self {
            reader,
            writer,
            kind,
            max_frame_bytes: max_frame_bytes.max(1024),
            wire_slab: Vec::with_capacity(4096),
            tx_slab: Vec::with_capacity(4096),
            stats: ControlTransportStats::default(),
        }
    }
}

impl<R: Read + Send, W: Write + Send> IControlTransport for HctlStreamTransport<R, W> {
    fn transport_kind(&self) -> &'static str {
        self.kind
    }

    fn wire_format(&self) -> ControlWireFormat {
        ControlWireFormat::HctlV1
    }

    fn max_frame_bytes(&self) -> usize {
        self.max_frame_bytes
    }

    fn recv_frame_into(&mut self, scratch: &mut Vec<u8>) -> Result<Option<usize>, String> {
        scratch.clear();
        let mut hdr_buf = [0u8; HCTL_HEADER_LEN];
        let mut read_so_far = 0usize;
        while read_so_far < HCTL_HEADER_LEN {
            match self.reader.read(&mut hdr_buf[read_so_far..]) {
                Ok(0) if read_so_far == 0 => return Ok(None),
                Ok(0) => return Err("HCTL_EOF_MID_HEADER".to_string()),
                Ok(n) => read_so_far += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("HCTL_READ_HEADER_ERR: {e}")),
            }
        }
        let hdr = ControlFrameHeader::decode_bytes(&hdr_buf).map_err(str::to_string)?;
        let wire_len = hdr.payload_len as usize;
        let max_wire = self.max_frame_bytes.saturating_add(64);
        if wire_len > max_wire {
            self.stats.rejected_oversized = self.stats.rejected_oversized.saturating_add(1);
            return Err(format!(
                "HCTL_FRAME_OVERSIZED: {wire_len}B > {max_wire}B cap"
            ));
        }
        let total = HCTL_HEADER_LEN + wire_len;
        self.wire_slab.clear();
        self.wire_slab.reserve(total.saturating_sub(self.wire_slab.capacity()));
        self.wire_slab.extend_from_slice(&hdr_buf);
        // Bounded exact read into reusable wire_slab without extra allocations on steady state
        let mut remaining = wire_len;
        let mut chunk = [0u8; 4096];
        while remaining > 0 {
            let want = remaining.min(chunk.len());
            self.reader
                .read_exact(&mut chunk[..want])
                .map_err(|e| format!("HCTL_READ_PAYLOAD_ERR: {e}"))?;
            self.wire_slab.extend_from_slice(&chunk[..want]);
            remaining -= want;
        }
        match decode_hctl_frame_into(&self.wire_slab, self.max_frame_bytes, scratch) {
            Ok(_h) => {
                self.stats.frames_rx = self.stats.frames_rx.saturating_add(1);
                self.stats.bytes_rx = self.stats.bytes_rx.saturating_add(total as u64);
                Ok(Some(scratch.len()))
            }
            Err(e) => {
                if e.contains("CRC32") {
                    self.stats.crc_errors = self.stats.crc_errors.saturating_add(1);
                }
                Err(e)
            }
        }
    }

    fn send_frame(&mut self, payload: &[u8]) -> Result<(), String> {
        encode_hctl_frame_into(payload, HCTL_FLAG_JSON, self.max_frame_bytes, &mut self.tx_slab)?;
        self.writer
            .write_all(&self.tx_slab)
            .and_then(|()| self.writer.flush())
            .map_err(|e| format!("HCTL_WRITE_ERR: {e}"))?;
        self.stats.frames_tx = self.stats.frames_tx.saturating_add(1);
        self.stats.bytes_tx = self.stats.bytes_tx.saturating_add(self.tx_slab.len() as u64);
        Ok(())
    }

    fn stats(&self) -> ControlTransportStats {
        self.stats
    }
}

/// Zero-OS-syscall ring-buffered control transport for WASI, embedded C-ABI/FFI hosts, and tests.
pub struct InMemoryRingTransport {
    rx: VecDeque<Vec<u8>>,
    tx: VecDeque<Vec<u8>>,
    format: ControlWireFormat,
    max_frame_bytes: usize,
    stats: ControlTransportStats,
}

impl InMemoryRingTransport {
    pub fn new(format: ControlWireFormat, max_frame_bytes: usize) -> Self {
        Self {
            rx: VecDeque::with_capacity(16),
            tx: VecDeque::with_capacity(16),
            format,
            max_frame_bytes: max_frame_bytes.max(1024),
            stats: ControlTransportStats::default(),
        }
    }

    pub fn push_inbound(&mut self, frame: Vec<u8>) -> Result<(), String> {
        if frame.len() > self.max_frame_bytes {
            self.stats.rejected_oversized = self.stats.rejected_oversized.saturating_add(1);
            return Err("RING_INBOUND_OVERSIZED".to_string());
        }
        self.rx.push_back(frame);
        Ok(())
    }

    pub fn pop_outbound(&mut self) -> Option<Vec<u8>> {
        self.tx.pop_front()
    }
}

impl IControlTransport for InMemoryRingTransport {
    fn transport_kind(&self) -> &'static str {
        "in-memory-ring"
    }

    fn wire_format(&self) -> ControlWireFormat {
        self.format
    }

    fn max_frame_bytes(&self) -> usize {
        self.max_frame_bytes
    }

    fn recv_frame_into(&mut self, scratch: &mut Vec<u8>) -> Result<Option<usize>, String> {
        scratch.clear();
        let Some(frame) = self.rx.pop_front() else {
            return Ok(None);
        };
        if frame.len() > self.max_frame_bytes {
            self.stats.rejected_oversized = self.stats.rejected_oversized.saturating_add(1);
            return Err("RING_FRAME_OVERSIZED".to_string());
        }
        scratch.extend_from_slice(&frame);
        self.stats.frames_rx = self.stats.frames_rx.saturating_add(1);
        self.stats.bytes_rx = self.stats.bytes_rx.saturating_add(scratch.len() as u64);
        Ok(Some(scratch.len()))
    }

    fn send_frame(&mut self, payload: &[u8]) -> Result<(), String> {
        if payload.len() > self.max_frame_bytes {
            return Err("RING_TX_OVERSIZED".to_string());
        }
        self.tx.push_back(payload.to_vec());
        self.stats.frames_tx = self.stats.frames_tx.saturating_add(1);
        self.stats.bytes_tx = self.stats.bytes_tx.saturating_add(payload.len() as u64);
        Ok(())
    }

    fn stats(&self) -> ControlTransportStats {
        self.stats
    }
}

/// Binds a strict loopback (`127.0.0.1`) TCP control listener for sidecar / SSH-forwarded deployments.
pub fn bind_loopback_tcp_control(port: u16) -> Result<(TcpListener, SocketAddr), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener =
        TcpListener::bind(addr).map_err(|e| format!("CONTROL_TCP_BIND_FAILED ({addr}): {e}"))?;
    let bound = listener
        .local_addr()
        .map_err(|e| format!("CONTROL_TCP_ADDR_ERR: {e}"))?;
    Ok((listener, bound))
}

/// Binds a private `0o600` Unix domain socket (`AF_UNIX`) refusing symlink targets for container sidecars.
#[cfg(unix)]
pub fn bind_unix_control_socket(socket_path: &Path) -> Result<UnixListener, String> {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::symlink_metadata(socket_path) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "CONTROL_UNIX_SYMLINK_REFUSED: {}",
                socket_path.display()
            ));
        }
        let _ = std::fs::remove_file(socket_path);
    }
    if let Some(parent) = socket_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        crate::infrastructure::workspace_state_dir::ensure_private_runtime_dir(parent)?;
    }
    let listener = UnixListener::bind(socket_path)
        .map_err(|e| format!("CONTROL_UNIX_BIND_FAILED ({}): {e}", socket_path.display()))?;
    let _ = std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600));
    Ok(listener)
}
