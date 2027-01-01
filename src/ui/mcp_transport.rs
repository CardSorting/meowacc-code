// [LAYER: UI]
//! Resilient NDJSON transport primitives for the native MCP server (`heav3ns-micro mcp`).
//! Hardens stdio against fragile streams:
//! - `McpTransportStats`: lock-free counters for frames, bytes, parse errors, drops, duplicates, overloads, cancellations, broken pipe.
//! - `McpFrameWriter`: atomic, `EINTR`-safe, flushed, byte-capped writer that latches `broken_pipe` and triggers cooperative shutdown.
//! - `McpStreamReader`: BOM-tolerant, CRLF-safe, NUL-rejecting bounded NDJSON reader with finite oversized-frame draining and consecutive-error circuit breaker.

use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::lock_unpoison;
use serde::Serialize;
use serde_json::Value;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufRead, AsyncBufReadExt};

pub const MAX_MCP_FRAME_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_MCP_DRAIN_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_CONSECUTIVE_FRAME_ERRORS: u64 = 64;

/// Lock-free telemetry snapshot exposed via `heav3ns_status` and `heav3ns://telemetry`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpTransportSnapshot {
    pub frames_read: u64,
    pub frames_written: u64,
    pub bytes_read: u64,
    pub bytes_written: u64,
    pub parse_errors: u64,
    pub oversized_drops: u64,
    pub duplicate_id_rejects: u64,
    pub overloaded_rejects: u64,
    pub cancelled_requests: u64,
    pub write_errors: u64,
    pub consecutive_errors: u64,
    pub delegations_started: u64,
    pub direct_bypass_blocks: u64,
    pub progress_notifications_sent: u64,
    pub log_notifications_sent: u64,
    pub resource_updates_sent: u64,
    pub wait_delta_wakeups: u64,
    pub notifications_shed: u64,
    pub broken_pipe: bool,
    pub circuit_tripped: bool,
}

/// Lock-free transport health counters shared across reader, writer, and request dispatcher.
#[derive(Default)]
pub struct McpTransportStats {
    frames_read: AtomicU64,
    frames_written: AtomicU64,
    bytes_read: AtomicU64,
    bytes_written: AtomicU64,
    parse_errors: AtomicU64,
    oversized_drops: AtomicU64,
    duplicate_id_rejects: AtomicU64,
    overloaded_rejects: AtomicU64,
    cancelled_requests: AtomicU64,
    write_errors: AtomicU64,
    consecutive_errors: AtomicU64,
    delegations_started: AtomicU64,
    direct_bypass_blocks: AtomicU64,
    progress_notifications_sent: AtomicU64,
    log_notifications_sent: AtomicU64,
    resource_updates_sent: AtomicU64,
    wait_delta_wakeups: AtomicU64,
    notifications_shed: AtomicU64,
    broken_pipe: AtomicBool,
    circuit_tripped: AtomicBool,
}

impl McpTransportStats {
    pub fn record_frame_read(&self, bytes: usize) {
        self.frames_read.fetch_add(1, Ordering::Relaxed);
        self.bytes_read.fetch_add(bytes as u64, Ordering::Relaxed);
        self.consecutive_errors.store(0, Ordering::Relaxed);
    }
    pub fn record_frame_written(&self, bytes: usize) {
        self.frames_written.fetch_add(1, Ordering::Relaxed);
        self.bytes_written.fetch_add(bytes as u64, Ordering::Relaxed);
    }
    pub fn record_parse_error(&self) -> u64 {
        self.parse_errors.fetch_add(1, Ordering::Relaxed);
        let c = self.consecutive_errors.fetch_add(1, Ordering::Relaxed) + 1;
        if c >= MAX_CONSECUTIVE_FRAME_ERRORS {
            self.circuit_tripped.store(true, Ordering::Release);
        }
        c
    }
    pub fn record_oversized_drop(&self) -> u64 {
        self.oversized_drops.fetch_add(1, Ordering::Relaxed);
        self.record_parse_error()
    }
    pub fn record_duplicate_id(&self) { self.duplicate_id_rejects.fetch_add(1, Ordering::Relaxed); }
    pub fn record_overloaded(&self) { self.overloaded_rejects.fetch_add(1, Ordering::Relaxed); }
    pub fn record_cancelled(&self) { self.cancelled_requests.fetch_add(1, Ordering::Relaxed); }
    pub fn record_delegation(&self) { self.delegations_started.fetch_add(1, Ordering::Relaxed); }
    pub fn record_bypass_block(&self) { self.direct_bypass_blocks.fetch_add(1, Ordering::Relaxed); }
    pub fn record_progress_notification(&self) { self.progress_notifications_sent.fetch_add(1, Ordering::Relaxed); }
    pub fn record_log_notification(&self) { self.log_notifications_sent.fetch_add(1, Ordering::Relaxed); }
    pub fn record_resource_update(&self) { self.resource_updates_sent.fetch_add(1, Ordering::Relaxed); }
    pub fn record_wait_delta_wakeup(&self) { self.wait_delta_wakeups.fetch_add(1, Ordering::Relaxed); }
    pub fn record_notification_shed(&self) { self.notifications_shed.fetch_add(1, Ordering::Relaxed); }
    pub fn record_write_error(&self, broken: bool) {
        self.write_errors.fetch_add(1, Ordering::Relaxed);
        if broken { self.broken_pipe.store(true, Ordering::Release); }
    }
    pub fn is_broken(&self) -> bool { self.broken_pipe.load(Ordering::Acquire) }
    pub fn is_circuit_tripped(&self) -> bool { self.circuit_tripped.load(Ordering::Acquire) }

    pub fn snapshot(&self) -> McpTransportSnapshot {
        McpTransportSnapshot {
            frames_read: self.frames_read.load(Ordering::Relaxed),
            frames_written: self.frames_written.load(Ordering::Relaxed),
            bytes_read: self.bytes_read.load(Ordering::Relaxed),
            bytes_written: self.bytes_written.load(Ordering::Relaxed),
            parse_errors: self.parse_errors.load(Ordering::Relaxed),
            oversized_drops: self.oversized_drops.load(Ordering::Relaxed),
            duplicate_id_rejects: self.duplicate_id_rejects.load(Ordering::Relaxed),
            overloaded_rejects: self.overloaded_rejects.load(Ordering::Relaxed),
            cancelled_requests: self.cancelled_requests.load(Ordering::Relaxed),
            write_errors: self.write_errors.load(Ordering::Relaxed),
            consecutive_errors: self.consecutive_errors.load(Ordering::Relaxed),
            delegations_started: self.delegations_started.load(Ordering::Relaxed),
            direct_bypass_blocks: self.direct_bypass_blocks.load(Ordering::Relaxed),
            progress_notifications_sent: self.progress_notifications_sent.load(Ordering::Relaxed),
            log_notifications_sent: self.log_notifications_sent.load(Ordering::Relaxed),
            resource_updates_sent: self.resource_updates_sent.load(Ordering::Relaxed),
            wait_delta_wakeups: self.wait_delta_wakeups.load(Ordering::Relaxed),
            notifications_shed: self.notifications_shed.load(Ordering::Relaxed),
            broken_pipe: self.broken_pipe.load(Ordering::Acquire),
            circuit_tripped: self.circuit_tripped.load(Ordering::Acquire),
        }
    }
}

/// Atomic, `EINTR`-safe, byte-capped NDJSON writer with broken-pipe latching and shutdown trigger.
pub struct McpFrameWriter<W: Write + Send> {
    sink: Mutex<W>,
    max_frame_bytes: usize,
    stats: Arc<McpTransportStats>,
    shutdown: CancellationToken,
}

impl<W: Write + Send> McpFrameWriter<W> {
    pub fn new(sink: W, max_frame_bytes: usize, stats: Arc<McpTransportStats>, shutdown: CancellationToken) -> Self {
        Self { sink: Mutex::new(sink), max_frame_bytes, stats, shutdown }
    }

    /// Writes a single JSON-RPC 2.0 frame atomically followed by `\n` and flushes.
    /// Returns `false` if the sink is broken/closed (and cancels `shutdown`).
    pub fn write_frame(&self, value: &Value) -> bool {
        if self.stats.is_broken() { return false; }
        let mut line = match serde_json::to_vec(value) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("[heav3ns-mcp] serialization error: {e}");
                self.stats.record_write_error(false);
                return true;
            }
        };
        if line.len() > self.max_frame_bytes {
            let id = value.get("id").cloned().unwrap_or(Value::Null);
            let fallback = serde_json::json!({
                "jsonrpc": "2.0", "id": id,
                "error": { "code": -32004, "message": format!("Response exceeds {} byte frame cap", self.max_frame_bytes) }
            });
            line = serde_json::to_vec(&fallback).unwrap_or_default();
        }
        line.push(b'\n');

        let mut sink = lock_unpoison(&self.sink);
        if let Err(err) = write_all_eintr(&mut *sink, &line).and_then(|_| flush_eintr(&mut *sink)) {
            let broken = matches!(err.kind(), io::ErrorKind::BrokenPipe | io::ErrorKind::UnexpectedEof | io::ErrorKind::NotConnected);
            self.stats.record_write_error(broken);
            eprintln!("[heav3ns-mcp] stdout write error (broken={broken}): {err}");
            if broken {
                self.shutdown.cancel();
                return false;
            }
            return true;
        }
        self.stats.record_frame_written(line.len());
        true
    }
}

/// Non-blocking, priority-aware stdio frame dispatcher running all advisory notification `Write`/`flush`
/// syscalls on ONE dedicated OS thread (`heav3ns-mcp-stdout`) so Tokio async worker threads NEVER
/// starve under stdout pipe backpressure:
/// - Critical frames (`write_response`): zero-hop direct write when no async notifications are pending
///   (eliminating OS-thread wakeup latency on responses), falling back to FIFO channel delivery when queued.
/// - Advisory frames (`write_notification`): non-blocking `try_send` that sheds cleanly when
///   backpressured so heartbeats can never stall `notifications/cancelled` or RPC responses.
pub struct McpAsyncFrameDispatcher<W: Write + Send + 'static> {
    writer: Arc<McpFrameWriter<W>>,
    pending_async: Arc<std::sync::atomic::AtomicUsize>,
    tx: Mutex<Option<std::sync::mpsc::SyncSender<Value>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    stats: Arc<McpTransportStats>,
    shutdown: CancellationToken,
}

impl<W: Write + Send + 'static> McpAsyncFrameDispatcher<W> {
    pub fn spawn(
        writer: McpFrameWriter<W>,
        stats: Arc<McpTransportStats>,
        shutdown: CancellationToken,
    ) -> Self {
        let writer = Arc::new(writer);
        let pending_async = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (tx, rx) = std::sync::mpsc::sync_channel::<Value>(512);
        let w_bg = Arc::clone(&writer);
        let p_bg = Arc::clone(&pending_async);
        let handle = std::thread::Builder::new()
            .name("heav3ns-mcp-stdout".into())
            .spawn(move || {
                while let Ok(frame) = rx.recv() {
                    let ok = w_bg.write_frame(&frame);
                    p_bg.fetch_sub(1, Ordering::AcqRel);
                    if !ok {
                        break;
                    }
                }
            })
            .ok();
        Self {
            writer,
            pending_async,
            tx: Mutex::new(Some(tx)),
            thread: Mutex::new(handle),
            stats,
            shutdown,
        }
    }

    pub fn write_response(&self, value: &Value) -> bool {
        if self.stats.is_broken() {
            return false;
        }
        // Zero-hop fast-path when no async notifications are queued: eliminates OS-thread wakeup jitter.
        if self.pending_async.load(Ordering::Acquire) == 0 {
            return self.writer.write_frame(value);
        }
        let sender = lock_unpoison(&self.tx).clone();
        let Some(tx) = sender else {
            return self.writer.write_frame(value);
        };
        self.pending_async.fetch_add(1, Ordering::AcqRel);
        if tx.send(value.clone()).is_err() {
            self.pending_async.fetch_sub(1, Ordering::AcqRel);
            self.shutdown.cancel();
            return false;
        }
        true
    }

    pub fn write_notification(&self, value: &Value) -> bool {
        if self.stats.is_broken() {
            return false;
        }
        let sender = lock_unpoison(&self.tx).clone();
        let Some(tx) = sender else {
            return false;
        };
        self.pending_async.fetch_add(1, Ordering::AcqRel);
        match tx.try_send(value.clone()) {
            Ok(()) => true,
            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                self.pending_async.fetch_sub(1, Ordering::AcqRel);
                self.stats.record_notification_shed();
                true
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                self.pending_async.fetch_sub(1, Ordering::AcqRel);
                self.shutdown.cancel();
                false
            }
        }
    }

    pub fn is_broken_or_tripped(&self) -> bool {
        self.stats.is_broken() || self.stats.is_circuit_tripped()
    }

    /// Closes the channel and waits for the dedicated writer thread to flush all queued frames.
    pub fn finish_and_join(&self) {
        let _ = lock_unpoison(&self.tx).take();
        if let Some(h) = lock_unpoison(&self.thread).take() {
            let _ = h.join();
        }
    }
}

impl<W: Write + Send + 'static> Drop for McpAsyncFrameDispatcher<W> {
    fn drop(&mut self) {
        self.finish_and_join();
    }
}

fn write_all_eintr<W: Write>(writer: &mut W, mut buf: &[u8]) -> io::Result<()> {
    while !buf.is_empty() {
        match writer.write(buf) {
            Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "zero-byte write")),
            Ok(n) => buf = &buf[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn flush_eintr<W: Write>(writer: &mut W) -> io::Result<()> {
    loop {
        match writer.flush() {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Typed outcome of reading one NDJSON frame from a fragile async stream.
#[derive(Debug)]
pub enum ReadFrameOutcome {
    Frame(String),
    Eof,
    Blank,
    Malformed { message: String, oversized: bool },
    FatalIo(io::Error),
}

/// Bounded, BOM-tolerant, CRLF-safe, NUL-rejecting NDJSON reader with finite oversized drain.
pub struct McpStreamReader<R: AsyncBufRead + Unpin> {
    reader: R,
    max_frame_bytes: usize,
    max_drain_bytes: usize,
    saw_first_frame: bool,
    stats: Arc<McpTransportStats>,
}

impl<R: AsyncBufRead + Unpin> McpStreamReader<R> {
    pub fn new(reader: R, max_frame_bytes: usize, stats: Arc<McpTransportStats>) -> Self {
        Self { reader, max_frame_bytes, max_drain_bytes: MAX_MCP_DRAIN_BYTES, saw_first_frame: false, stats }
    }

    #[cfg(test)]
    pub fn with_drain_cap(mut self, cap: usize) -> Self {
        self.max_drain_bytes = cap;
        self
    }

    /// Reads the next NDJSON frame, recovering cleanly from oversized/invalid UTF-8/NUL frames.
    pub async fn read_next(&mut self) -> ReadFrameOutcome {
        let mut buf: Vec<u8> = Vec::new();
        loop {
            let chunk = match self.reader.fill_buf().await {
                Ok(c) => c,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return ReadFrameOutcome::FatalIo(e),
            };
            if chunk.is_empty() {
                if buf.is_empty() {
                    return ReadFrameOutcome::Eof;
                }
                return self.finalize_frame(buf);
            }
            if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
                let take = pos + 1;
                if buf.len().saturating_add(take) > self.max_frame_bytes {
                    self.reader.consume(take);
                    self.stats.record_oversized_drop();
                    return ReadFrameOutcome::Malformed {
                        message: format!("NDJSON frame exceeds {} byte cap", self.max_frame_bytes),
                        oversized: true,
                    };
                }
                buf.extend_from_slice(&chunk[..pos]);
                self.reader.consume(take);
                return self.finalize_frame(buf);
            }
            let n = chunk.len();
            if buf.len().saturating_add(n) > self.max_frame_bytes {
                self.reader.consume(n);
                let drain_res = self.drain_until_newline().await;
                self.stats.record_oversized_drop();
                return match drain_res {
                    Err(e) => ReadFrameOutcome::FatalIo(e),
                    Ok(true) => ReadFrameOutcome::Eof,
                    Ok(false) => ReadFrameOutcome::Malformed {
                        message: format!("NDJSON frame exceeds {} byte cap", self.max_frame_bytes),
                        oversized: true,
                    },
                };
            }
            buf.extend_from_slice(chunk);
            self.reader.consume(n);
        }
    }

    async fn drain_until_newline(&mut self) -> io::Result<bool> {
        let mut drained = 0usize;
        loop {
            let more = match self.reader.fill_buf().await {
                Ok(c) => c,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            if more.is_empty() { return Ok(true); }
            if let Some(p) = more.iter().position(|&b| b == b'\n') {
                self.reader.consume(p + 1);
                return Ok(false);
            }
            let m = more.len();
            self.reader.consume(m);
            drained = drained.saturating_add(m);
            if drained > self.max_drain_bytes {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "oversized unterminated frame exceeded drain cap"));
            }
        }
    }

    fn finalize_frame(&mut self, mut buf: Vec<u8>) -> ReadFrameOutcome {
        if buf.ends_with(b"\r") { buf.pop(); }
        let raw_len = buf.len();
        if buf.contains(&0) {
            self.stats.record_parse_error();
            return ReadFrameOutcome::Malformed { message: "NDJSON frame contains illegal NUL byte".to_string(), oversized: false };
        }
        let mut text = match String::from_utf8(buf) {
            Ok(s) => s,
            Err(e) => {
                self.stats.record_parse_error();
                return ReadFrameOutcome::Malformed { message: format!("Invalid UTF-8 frame: {e}"), oversized: false };
            }
        };
        if !self.saw_first_frame {
            self.saw_first_frame = true;
            if let Some(stripped) = text.strip_prefix('\u{feff}') {
                text = stripped.to_string();
            }
        }
        let trimmed = text.trim();
        if trimmed.is_empty() { return ReadFrameOutcome::Blank; }
        self.stats.record_frame_read(raw_len);
        ReadFrameOutcome::Frame(trimmed.to_string())
    }
}
