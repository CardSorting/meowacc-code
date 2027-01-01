// [LAYER: INFRASTRUCTURE]
#![cfg_attr(not(all(target_os = "macos", feature = "desktop-cua")), allow(dead_code))]
//! Deadlock-free, deadline-bounded subprocess execution & interruptible sleep guards for macOS
//! CUA/Desktop operations (`osascript`, `screencapture`, `pbcopy`, `pbpaste`, `pgrep`).
//!
//! Guarantees:
//! - Concurrent stdout/stderr pipe draining (capped at `4 MiB`) prevents 64 KiB OS pipe-buffer deadlocks.
//! - Monotonic `Instant` deadline + `CancellationToken` + optional `HumanOverride` checks every 12ms.
//! - Deterministic `SIGKILL` + `wait()` reaping on timeout/cancellation leaves zero zombie processes.

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::cua_live_presence::is_external_human_override_active;
use std::io::{Read, Write};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const MAX_CAPTURED_STREAM_BYTES: usize = 4 * 1024 * 1024;
const POLL_SLICE: Duration = Duration::from_millis(12);

fn drain_bounded_stream<R: Read + Send + 'static>(mut reader: R) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut out = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if out.len() < MAX_CAPTURED_STREAM_BYTES {
                        let take = (MAX_CAPTURED_STREAM_BYTES - out.len()).min(n);
                        out.extend_from_slice(&buf[..take]);
                    }
                }
            }
        }
        out
    })
}

fn kill_and_reap(child: &mut Child) {
    let _ = child.kill();
    let reap_deadline = Instant::now() + Duration::from_millis(250);
    while Instant::now() < reap_deadline {
        if matches!(child.try_wait(), Ok(Some(_)) | Err(_)) {
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let _ = child.wait();
}

/// Executes `cmd` with strict monotonic wall-clock timeout, concurrent pipe draining (zero pipe
/// deadlock), optional `stdin` bytes, and cooperative `CancellationToken` / `HumanOverride` aborts.
pub(crate) fn run_command_bounded(
    cmd: &mut Command,
    stdin_bytes: Option<&[u8]>,
    timeout: Duration,
    cancel: Option<&CancellationToken>,
    check_human_override: bool,
) -> Result<Output, String> {
    if cancel.is_some_and(CancellationToken::is_cancelled) {
        return Err("SUBPROCESS_CANCELLED: cancelled before launch".to_string());
    }
    if check_human_override {
        if let Some(reason) = is_external_human_override_active() {
            return Err(format!("human_has_control: Human Override is active ({reason})."));
        }
    }

    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("subprocess launch failed: {e}"))?;

    let stdin_handle = if let Some(bytes) = stdin_bytes {
        let payload = bytes.to_vec();
        child.stdin.take().map(|mut pipe| {
            thread::spawn(move || {
                let _ = pipe.write_all(&payload);
                let _ = pipe.flush();
            })
        })
    } else {
        None
    };

    let stdout_handle = child.stdout.take().map(drain_bounded_stream);
    let stderr_handle = child.stderr.take().map(drain_bounded_stream);

    let deadline = Instant::now() + timeout.max(Duration::from_millis(25));
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if cancel.is_some_and(CancellationToken::is_cancelled) {
                    kill_and_reap(&mut child);
                    return Err("SUBPROCESS_CANCELLED: cancelled while waiting for command".to_string());
                }
                if check_human_override {
                    if let Some(reason) = is_external_human_override_active() {
                        kill_and_reap(&mut child);
                        return Err(format!("human_has_control: Human Override is active ({reason})."));
                    }
                }
                let now = Instant::now();
                if now >= deadline {
                    kill_and_reap(&mut child);
                    return Err(format!(
                        "SUBPROCESS_TIMEOUT: command exceeded {}ms deadline and was terminated cleanly",
                        timeout.as_millis()
                    ));
                }
                thread::sleep(POLL_SLICE.min(deadline.saturating_duration_since(now)));
            }
            Err(e) => {
                kill_and_reap(&mut child);
                return Err(format!("subprocess wait error: {e}"));
            }
        }
    };

    if let Some(h) = stdin_handle {
        let _ = h.join();
    }
    let stdout = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    Ok(Output { status, stdout, stderr })
}

/// Sleeps for up to `duration` in 12ms slices, aborting immediately on `CancellationToken` or
/// (when enabled) `HumanOverride`. Prevents multi-hundred-ms uninterruptible stalls.
pub(crate) fn sleep_interruptible(
    duration: Duration,
    cancel: Option<&CancellationToken>,
    check_human_override: bool,
) -> Result<(), String> {
    if duration.is_zero() {
        return Ok(());
    }
    let deadline = Instant::now() + duration;
    loop {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err("OPERATION_CANCELLED: interrupted during wait".to_string());
        }
        if check_human_override {
            if let Some(reason) = is_external_human_override_active() {
                return Err(format!("human_has_control: Human Override is active ({reason})."));
            }
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(());
        }
        thread::sleep(POLL_SLICE.min(deadline.saturating_duration_since(now)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_subprocess_kills_hung_process_without_stalling() {
        let started = Instant::now();
        let mut cmd = Command::new("/bin/sleep");
        cmd.arg("30");
        let err = run_command_bounded(&mut cmd, None, Duration::from_millis(120), None, false)
            .expect_err("hung sleep must time out");
        assert!(err.contains("SUBPROCESS_TIMEOUT"), "got: {err}");
        assert!(
            started.elapsed() < Duration::from_millis(900),
            "bounded subprocess stalled for {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn bounded_subprocess_aborts_immediately_on_cancellation_token() {
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        let trigger = thread::spawn(move || {
            thread::sleep(Duration::from_millis(45));
            c2.cancel();
        });
        let started = Instant::now();
        let mut cmd = Command::new("/bin/sleep");
        cmd.arg("30");
        let err = run_command_bounded(&mut cmd, None, Duration::from_secs(10), Some(&cancel), false)
            .expect_err("cancelled sleep must abort");
        let _ = trigger.join();
        assert!(err.contains("SUBPROCESS_CANCELLED"), "got: {err}");
        assert!(
            started.elapsed() < Duration::from_millis(600),
            "cancel abort took too long: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn bounded_subprocess_drains_large_stdout_without_pipe_buffer_deadlock() {
        // 192 KiB exceeds macOS 64 KiB pipe buffer; synchronous wait without concurrent drain would deadlock!
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "head -c 196608 /dev/zero | tr '\\0' 'A'"]);
        let out = run_command_bounded(&mut cmd, None, Duration::from_secs(3), None, false)
            .expect("192 KiB stdout must drain without pipe deadlock");
        assert!(out.status.success());
        assert_eq!(out.stdout.len(), 196_608);
    }

    #[test]
    fn bounded_subprocess_roundtrips_stdin_cleanly() {
        let mut cmd = Command::new("/bin/cat");
        let out = run_command_bounded(&mut cmd, Some(b"zenith-payload"), Duration::from_secs(2), None, false)
            .expect("cat with stdin");
        assert!(out.status.success());
        assert_eq!(out.stdout, b"zenith-payload");
    }
}
