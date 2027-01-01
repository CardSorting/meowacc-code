// [LAYER: INFRASTRUCTURE]
//! Cross-platform OS Desktop Capability Probe & Local OS Desktop Bridge (`OsNativeDesktopBridge`).
//! Delegates macOS execution to the curated capability-family router in
//! [`crate::infrastructure::cua_drivers::macos_desktop_router`] while deriving Human Override
//! gating directly from [`crate::plumbing::cua_factory::cua_action_requires_human_override`].

use crate::domain::interfaces::{BridgeDispatchCallback, IDesktopBridge, IFfmpegMediaEngine, IOsNativeDesktopBridge};
use crate::domain::types::overlay_types::{DesktopBridgeRequest, DesktopBridgeResponse};
use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_bridge::discover_chrome_cdp_ws_url;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
use crate::infrastructure::cua_drivers::macos_desktop_router::{route_macos_desktop_action, MacosDriverContext};
use crate::infrastructure::cua_live_presence::{is_external_human_override_active, publish_cua_presence_event, CuaPresenceUpdate};
use crate::infrastructure::ffmpeg_media::FfmpegMediaEngine;
use crate::infrastructure::workspace_state_dir::{external_state_namespace_root, resolve_workspace_runtime_dir};
use crate::plumbing::computer_safety::{inspect_sensitive_desktop_target, SensitiveSurfaceVerdict};
use crate::plumbing::cua_factory::cua_action_requires_human_override;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::platform_desktop::{detect_linux_display_server, DesktopOs, LinuxDisplayServer};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Probes host OS desktop automation, Chrome CDP, and FFmpeg capture capabilities across macOS/Windows/Linux.
pub fn probe_os_desktop_capabilities() -> Value {
    let os = DesktopOs::current();
    let linux_server = if os == DesktopOs::Linux {
        Some(detect_linux_display_server(
            std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
            std::env::var("DISPLAY").ok().as_deref(),
            std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
        ))
    } else {
        None
    };
    let has = |bin: &str| FfmpegMediaEngine::resolve_binary(bin).is_some();
    let cdp_live = discover_chrome_cdp_ws_url().is_some();
    let (display_server, input_backends, capture_backends, clipboard_backends) = match os {
        DesktopOs::MacOs => (
            "macos-quartz",
            vec!["cgevent", "ax-ui-element", "jxa-system-events"],
            vec!["screencapture", "screencapturekit", "ffmpeg-avfoundation"],
            vec!["nspasteboard"],
        ),
        DesktopOs::Windows => (
            "windows-win32",
            vec!["win32-sendinput", "powershell-user32"],
            vec!["ffmpeg-gdigrab", "ffmpeg-ddagrab"],
            vec!["win32-clipboard"],
        ),
        DesktopOs::Linux => match linux_server.unwrap_or(LinuxDisplayServer::Headless) {
            LinuxDisplayServer::Wayland => ("linux-wayland", vec!["ydotool", "wtype"], vec!["grim"], vec!["wl-clipboard"]),
            LinuxDisplayServer::X11 => ("linux-x11", vec!["xdotool", "wmctrl"], vec!["ffmpeg-x11grab"], vec!["xclip"]),
            LinuxDisplayServer::Headless => ("linux-headless", vec![], vec![], vec![]),
        },
        DesktopOs::Other => ("unknown", vec![], vec![], vec![]),
    };
    #[cfg(all(target_os = "macos", feature = "desktop-cua"))]
    let macos_tcc = serde_json::to_value(crate::infrastructure::macos_tcc_and_cgevent::probe_macos_tcc_status()).unwrap_or_else(|_| json!({}));
    #[cfg(not(all(target_os = "macos", feature = "desktop-cua")))]
    let macos_tcc = Value::Null;
    json!({
        "os": os.as_str(),
        "displayServer": display_server,
        "ffmpegAvailable": has("ffmpeg"),
        "ffprobeAvailable": has("ffprobe"),
        "chromeCdpAvailable": cdp_live,
        "macosTcc": macos_tcc,
        "inputBackends": input_backends,
        "captureBackends": capture_backends,
        "clipboardBackends": clipboard_backends,
        "supportsBatchedComputerCall": true,
        "supportsCrossPlatformSafetyGuard": true
    })
}

/// Concrete local OS desktop bridge (`IOsNativeDesktopBridge`) enabling real macOS observation & control.
pub struct OsNativeDesktopBridge {
    connected: AtomicBool,
    media: Option<Arc<dyn IFfmpegMediaEngine>>,
    media_dir: PathBuf,
    sticky_target_app: Mutex<Option<String>>,
}

impl OsNativeDesktopBridge {
    /// Creates an OS desktop bridge storing media strictly outside any user repository
    /// under `<state_root>/workspace-state/_global/media`.
    pub fn new(media: Option<Arc<dyn IFfmpegMediaEngine>>) -> Self {
        let media_dir = external_state_namespace_root().join("_global").join("media");
        Self { connected: AtomicBool::new(true), media, media_dir, sticky_target_app: Mutex::new(None) }
    }

    /// Creates a workspace-scoped OS desktop bridge storing screenshots strictly in the
    /// private external workspace runtime directory (`<state_root>/workspace-state/<hash>/media`),
    /// NEVER inside `<workspace_root>/.heav3ns/`.
    pub fn with_workspace_root(
        media: Option<Arc<dyn IFfmpegMediaEngine>>,
        workspace_root: &std::path::Path,
    ) -> Self {
        let media_dir = resolve_workspace_runtime_dir(workspace_root).join("media");
        Self {
            connected: AtomicBool::new(true),
            media,
            media_dir,
            sticky_target_app: Mutex::new(None),
        }
    }

    /// Returns the private external media directory used for desktop screenshot artifacts.
    pub fn media_dir(&self) -> &std::path::Path {
        &self.media_dir
    }

    #[cfg(all(target_os = "macos", feature = "desktop-cua"))]
    fn execute_macos_action(&self, action: &str, params: &Value, cancel: Option<&CancellationToken>) -> Result<(Value, Option<String>, Option<String>), String> {
        let ctx = MacosDriverContext {
            media_dir: &self.media_dir,
            media: &self.media,
            sticky_target_app: &self.sticky_target_app,
            capabilities_probe: probe_os_desktop_capabilities,
        };
        route_macos_desktop_action(&ctx, action, params, cancel)
    }
}

impl IDesktopBridge for OsNativeDesktopBridge {
    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    fn attach_host_callback(&self, _callback: BridgeDispatchCallback) {
        self.connected.store(true, Ordering::SeqCst);
    }

    fn detach_host(&self, _reason: &str) {
        self.connected.store(false, Ordering::SeqCst);
    }

    fn pending_count(&self) -> usize {
        0
    }

    fn execute_native(
        &self,
        request: DesktopBridgeRequest,
        cancel: Option<&CancellationToken>,
    ) -> Result<DesktopBridgeResponse, String> {
        if !self.is_connected() {
            return Err("os_native_desktop_bridge_disconnected".to_string());
        }
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err("os_native_desktop_cancelled".to_string());
        }
        let target_app = request.params.get("app").and_then(Value::as_str).unwrap_or("Desktop");
        let target_title = request.params.get("windowTitle").and_then(Value::as_str).unwrap_or("");
        let target_role = request.params.get("role").and_then(Value::as_str).unwrap_or("");
        let target_label = request.params.get("label").and_then(Value::as_str).unwrap_or("");
        let payload_txt = request.params.get("text").and_then(Value::as_str);
        match inspect_sensitive_desktop_target(target_app, target_title, target_role, target_label, &request.action, payload_txt) {
            SensitiveSurfaceVerdict::RequireApproval { reason, .. } => {
                return Err(format!("sensitive_surface_approval_required: {reason}"));
            }
            SensitiveSurfaceVerdict::Block { reason, .. } => {
                return Err(format!("sensitive_surface_blocked: {reason}"));
            }
            SensitiveSurfaceVerdict::Allow => {}
        }
        let started = now_ms();
        let action = request.action.to_ascii_lowercase();
        if cua_action_requires_human_override(&action) {
            if let Some(reason) = is_external_human_override_active() {
                return Err(format!("human_has_control: Human Override is active ({reason})."));
            }
            if !matches!(action.as_str(), "click" | "double_click" | "right_click" | "hover" | "move" | "scroll") {
                publish_cua_presence_event(CuaPresenceUpdate {
                    phase: if matches!(action.as_str(), "type" | "set_value" | "key" | "press" | "hotkey") { "typing".into() } else { "acting".into() },
                    target_app: target_app.to_string(),
                    target_window: target_title.to_string(),
                    action_kind: action.clone(),
                    action_title: if target_label.is_empty() { format!("Desktop · {}", action.replace('_', " ")) } else { format!("{} '{}'", action.replace('_', " "), target_label) },
                    action_detail: target_title.to_string(),
                    is_synthetic_input: true,
                    record_step: true,
                    ..Default::default()
                });
            }
        }

        #[cfg(all(target_os = "macos", feature = "desktop-cua"))]
        {
            let (payload, obs_app, obs_win) = self.execute_macos_action(&action, &request.params, cancel)?;
            Ok(DesktopBridgeResponse {
                request_id: request.request_id,
                ok: true,
                payload,
                error: None,
                duration_ms: now_ms().saturating_sub(started),
                observed_app: obs_app.or_else(|| Some(target_app.to_string())),
                observed_window: obs_win.or_else(|| (!target_title.is_empty()).then(|| target_title.to_string())),
            })
        }

        #[cfg(not(all(target_os = "macos", feature = "desktop-cua")))]
        {
            let payload = if matches!(action.as_str(), "capture" | "screenshot" | "observe") {
                if let Some(ref media) = self.media {
                    match media.capture_screenshot(1280, 800, 75, 0) {
                        Ok(art) => json!({ "backend": "os_native_ffmpeg", "artifact": art, "capabilities": probe_os_desktop_capabilities() }),
                        Err(e) => json!({ "backend": "os_native_probe", "warning": e, "capabilities": probe_os_desktop_capabilities() }),
                    }
                } else {
                    json!({ "backend": "os_native_probe", "capabilities": probe_os_desktop_capabilities() })
                }
            } else {
                return Err(format!("os_native_desktop_unsupported: action '{}' requires native macOS Overlay Host", request.action));
            };
            Ok(DesktopBridgeResponse {
                request_id: request.request_id,
                ok: true,
                payload,
                error: None,
                duration_ms: now_ms().saturating_sub(started),
                observed_app: Some(target_app.to_string()),
                observed_window: (!target_title.is_empty()).then(|| target_title.to_string()),
            })
        }
    }

    fn resolve_response(&self, _response: DesktopBridgeResponse) -> bool {
        false
    }

    fn cancel_all_pending(&self, _reason: &str) {}
}

impl IOsNativeDesktopBridge for OsNativeDesktopBridge {}

#[cfg(all(test, target_os = "macos", feature = "desktop-cua"))]
mod desktop_capture_and_stroke_tests {
    use super::*;
    use crate::infrastructure::cua_drivers::macos_desktop_router::{parse_canvas_strokes, parse_drag_endpoints};

    #[test]
    fn parse_drag_and_canvas_strokes_support_arrays_objects_and_window_offsets() {
        let drag_args = json!({ "from": [10, 20], "to": { "x": 110, "y": 220 } });
        assert_eq!(parse_drag_endpoints(&drag_args, Some((50.0, 25.0))).unwrap(), (60.0, 45.0, 160.0, 245.0));

        let strokes_args = json!({ "strokes": [ [[0, 0], [40, 0]], { "points": [{"x": 10, "y": 10}, {"x": 10, "y": 50}] } ] });
        let parsed = parse_canvas_strokes(&strokes_args).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], vec![(0.0, 0.0), (40.0, 0.0)]);
        assert_eq!(parsed[1], vec![(10.0, 10.0), (10.0, 50.0)]);
    }

    #[test]
    fn explicit_missing_app_screenshot_fails_closed_instead_of_snapping_wrong_window() {
        let dir = std::env::temp_dir().join(format!("heav3ns_win_iso_{}", now_ms()));
        let _ = std::fs::create_dir_all(&dir);
        let bridge = OsNativeDesktopBridge::with_workspace_root(None, &dir);
        let err = bridge
            .execute_macos_action("screenshot", &json!({ "app": "NonExistentApp_Zenith_99999" }), None)
            .unwrap_err();
        assert!(err.contains("WINDOW_NOT_FOUND"), "must fail closed instead of capturing wrong foreground app; got: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
