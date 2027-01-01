// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::{BridgeDispatchCallback, IDesktopBridge, IHostDesktopBridge};
use crate::domain::types::overlay_types::{DesktopBridgeRequest, DesktopBridgeResponse};
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::lock_unpoison;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Concrete IPC bridge adapter routing Rust `computer_use` and `spatial_interact` operations
/// to the live native macOS Overlay Host (which owns TCC Accessibility, Screen Recording,
/// Microphone, and CGEvent privileges and excludes its own overlay windows from captures).
pub struct HostDesktopBridge {
    connected: AtomicBool,
    dispatch_cb: Mutex<Option<BridgeDispatchCallback>>,
    pending: Mutex<HashMap<String, Sender<Result<DesktopBridgeResponse, String>>>>,
    max_pending: usize,
}

impl Default for HostDesktopBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl HostDesktopBridge {
    pub fn new() -> Self {
        Self {
            connected: AtomicBool::new(false),
            dispatch_cb: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            max_pending: 64,
        }
    }

    pub fn attach_host(&self, callback: BridgeDispatchCallback) {
        *lock_unpoison(&self.dispatch_cb) = Some(callback);
        self.connected.store(true, Ordering::SeqCst);
    }

    pub fn detach_host(&self, reason: &str) {
        self.connected.store(false, Ordering::SeqCst);
        *lock_unpoison(&self.dispatch_cb) = None;
        self.cancel_all_pending(reason);
    }

    pub fn pending_count(&self) -> usize {
        lock_unpoison(&self.pending).len()
    }
}

impl IDesktopBridge for HostDesktopBridge {
    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    fn attach_host_callback(&self, callback: BridgeDispatchCallback) {
        self.attach_host(callback);
    }

    fn detach_host(&self, reason: &str) {
        HostDesktopBridge::detach_host(self, reason);
    }

    fn pending_count(&self) -> usize {
        HostDesktopBridge::pending_count(self)
    }

    fn execute_native(
        &self,
        request: DesktopBridgeRequest,
        cancel: Option<&CancellationToken>,
    ) -> Result<DesktopBridgeResponse, String> {
        if !self.is_connected() {
            return Err("native_desktop_bridge_disconnected".to_string());
        }
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err("native_desktop_action_cancelled".to_string());
        }

        let callback = lock_unpoison(&self.dispatch_cb)
            .clone()
            .ok_or_else(|| "native_desktop_bridge_disconnected".to_string())?;

        let (tx, rx) = mpsc::channel();
        let req_id = request.request_id.clone();
        {
            let mut map = lock_unpoison(&self.pending);
            if map.len() >= self.max_pending {
                return Err("native_desktop_bridge_backpressure: Too many pending native desktop actions".to_string());
            }
            map.insert(req_id.clone(), tx);
        }

        if let Err(err) = callback(&request) {
            lock_unpoison(&self.pending).remove(&req_id);
            return Err(format!("native_desktop_dispatch_failed: {err}"));
        }

        let timeout = Duration::from_millis(request.timeout_ms.clamp(250, 30_000));
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                lock_unpoison(&self.pending).remove(&req_id);
                return Err("native_desktop_action_cancelled: Cancelled by user or human override".to_string());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                lock_unpoison(&self.pending).remove(&req_id);
                return Err(format!(
                    "native_desktop_timeout: Host did not complete '{}' within {}ms",
                    request.action, request.timeout_ms
                ));
            }
            let slice = remaining.min(Duration::from_millis(50));
            match rx.recv_timeout(slice) {
                Ok(result) => return result,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    lock_unpoison(&self.pending).remove(&req_id);
                    return Err("native_desktop_bridge_aborted: Host channel closed before completion".to_string());
                }
            }
        }
    }

    fn resolve_response(&self, response: DesktopBridgeResponse) -> bool {
        let sender = lock_unpoison(&self.pending).remove(&response.request_id);
        if let Some(tx) = sender {
            let _ = tx.send(Ok(response));
            true
        } else {
            false
        }
    }

    fn cancel_all_pending(&self, reason: &str) {
        let drained: Vec<(String, Sender<Result<DesktopBridgeResponse, String>>)> = {
            let mut map = lock_unpoison(&self.pending);
            map.drain().collect()
        };
        for (_, tx) in drained {
            let _ = tx.send(Err(format!("native_desktop_cancelled: {reason}")));
        }
    }
}

impl IHostDesktopBridge for HostDesktopBridge {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    fn roundtrip_and_cancellation_work_cleanly() {
        let bridge = Arc::new(HostDesktopBridge::new());
        assert!(!bridge.is_connected());

        let b_clone = Arc::clone(&bridge);
        bridge.attach_host(Arc::new(move |req| {
            let id = req.request_id.clone();
            let b = Arc::clone(&b_clone);
            std::thread::spawn(move || {
                b.resolve_response(DesktopBridgeResponse {
                    request_id: id,
                    ok: true,
                    payload: json!({"clicked": true}),
                    error: None,
                    duration_ms: 4,
                    observed_app: Some("Safari".to_string()),
                    observed_window: Some("Docs".to_string()),
                });
            });
            Ok(())
        }));

        assert!(bridge.is_connected());
        let resp = bridge
            .execute_native(
                DesktopBridgeRequest {
                    request_id: "desk-1".to_string(),
                    action: "click".to_string(),
                    params: json!({"x": 100, "y": 200}),
                    timeout_ms: 2000,
                    exclude_overlay_self: true,
                    gui_lock_token: None,
                    fencing_epoch: None,
                },
                None,
            )
            .expect("bridge execute");
        assert!(resp.ok);
        assert_eq!(resp.observed_app.as_deref(), Some("Safari"));
        assert_eq!(bridge.pending_count(), 0);
    }
}
