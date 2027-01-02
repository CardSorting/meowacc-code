// [LAYER: DOMAIN]
//! Contractual sovereignty interfaces for the nested `HEAV3NS-OVER` desktop bridge and FFmpeg
//! screen-capture/recording engine (split out of `interfaces/mod.rs` to stay in Tier 1 `< 800`L).

use crate::domain::types::media_types::{
    CapturedFrameArtifact, FfmpegCapabilityProbe, RecordingSessionState,
};
use crate::domain::types::overlay_types::{DesktopBridgeRequest, DesktopBridgeResponse};
use crate::domain::types::runtime::CancellationToken;
use std::path::Path;
use std::sync::Arc;

/// Outbound callback delivering a native desktop action request to the attached macOS Overlay Host.
pub type BridgeDispatchCallback = Arc<dyn Fn(&DesktopBridgeRequest) -> Result<(), String> + Send + Sync>;

/// Contractual sovereignty interface bridging the Rust runtime to a live native macOS Overlay Host
/// for real AXUIElement observation, CGEvent input synthesis, ScreenCaptureKit capture,
/// NSWorkspace focus control, and NSPasteboard clipboard access.
pub trait IDesktopBridge: Send + Sync {
    fn is_connected(&self) -> bool;
    fn attach_host_callback(&self, callback: BridgeDispatchCallback);
    fn detach_host(&self, reason: &str);
    fn pending_count(&self) -> usize;
    fn execute_native(
        &self,
        request: DesktopBridgeRequest,
        cancel: Option<&CancellationToken>,
    ) -> Result<DesktopBridgeResponse, String>;
    fn resolve_response(&self, response: DesktopBridgeResponse) -> bool;
    fn cancel_all_pending(&self, reason: &str);
}

/// Contractual sovereignty marker for the concrete `HostDesktopBridge` adapter.
pub trait IHostDesktopBridge: IDesktopBridge {}

/// Contractual sovereignty marker for the concrete cross-platform `OsNativeDesktopBridge` adapter.
pub trait IOsNativeDesktopBridge: IDesktopBridge {}

/// Contractual sovereignty interface bridging the Rust runtime to a live browser session
/// (Chrome DevTools Protocol over loopback WebSocket + macOS AppleScript Chrome fallback)
/// for real authenticated tab attachment, Shadow-DOM Set-of-Marks snapshots, trusted input
/// dispatch, screenshots, and dialog handling.
pub trait IBrowserBridge: Send + Sync {
    fn is_connected(&self) -> bool;
    fn backend_name(&self) -> &'static str;
    fn probe_status(&self) -> serde_json::Value;
    fn execute_browser(
        &self,
        args: &serde_json::Value,
        cancel: Option<&CancellationToken>,
    ) -> Result<serde_json::Value, String>;
    /// Rebinds workspace path confinement while sharing the exact same persistent CDP broker/socket.
    fn for_workspace(&self, _workspace_root: &Path) -> Option<Arc<dyn IBrowserBridge>> {
        None
    }
}

/// Contractual sovereignty marker for the concrete `ChromeCdpBrowserBridge` adapter.
pub trait IChromeCdpBrowserBridge: IBrowserBridge {}

/// Contractual sovereignty interface for FFmpeg computer-use screen recording, screenshots,
/// scene keyframe extraction, and contact-sheet generation (storing artifacts under `.heav3ns/media/`).
pub trait IFfmpegMediaEngine: Send + Sync {
    fn probe_capabilities(&self) -> FfmpegCapabilityProbe;
    fn capture_screenshot(
        &self,
        logical_width: u32,
        logical_height: u32,
        jpeg_quality: u8,
        screen_ordinal: usize,
    ) -> Result<CapturedFrameArtifact, String>;
    fn start_recording(
        &self,
        fps: u8,
        logical_width: u32,
        logical_height: u32,
        max_duration_secs: u32,
        screen_ordinal: usize,
    ) -> Result<RecordingSessionState, String>;
    fn stop_recording(&self) -> Result<RecordingSessionState, String>;
    fn recording_status(&self) -> RecordingSessionState;
    fn extract_keyframes(
        &self,
        video_path: Option<&Path>,
        sample_fps: f32,
        max_frames: usize,
        max_width: u32,
        scene_threshold: Option<f32>,
    ) -> Result<Vec<CapturedFrameArtifact>, String>;
    fn build_contact_sheet(
        &self,
        video_path: Option<&Path>,
        cols: u8,
        rows: u8,
        tile_width: u32,
        sample_fps: f32,
    ) -> Result<CapturedFrameArtifact, String>;
    fn probe_video_metadata(&self, video_path: &Path) -> Result<(f64, u32, u32, String), String>;
    fn prune_recordings(&self) -> (usize, u64);
}

/// Contractual sovereignty marker for the concrete `FfmpegMediaEngine` adapter.
pub trait IFfmpegMediaEngineAdapter: IFfmpegMediaEngine {}

/// Contractual sovereignty interface for durable persistence of the multi-scope
/// `CuaSessionBridge` (claims, reconciled desktop facts, hash-chained settlement receipts,
/// and SHA-256 finality seals) so anti-duplicate & finality state survives process restarts.
pub trait ICuaSessionPersistence: Send + Sync {
    fn load_scopes(
        &self,
    ) -> std::collections::BTreeMap<String, crate::domain::cua_session_bridge::CuaScopeLedger>;
    fn save_scopes(
        &self,
        scopes: &std::collections::BTreeMap<String, crate::domain::cua_session_bridge::CuaScopeLedger>,
    ) -> Result<(), String>;
    /// Monotonic version-fenced write preventing concurrent TOCTOU stale-snapshot overwrites.
    fn save_scopes_versioned(
        &self,
        version: u64,
        scopes: &std::collections::BTreeMap<String, crate::domain::cua_session_bridge::CuaScopeLedger>,
    ) -> Result<bool, String> {
        let _ = version;
        self.save_scopes(scopes)?;
        Ok(true)
    }
    /// Encodes borrowed scopes directly into wire bytes without requiring a full `BTreeMap::clone()`.
    /// Returns `Ok(None)` for custom/mock stores that prefer `save_scopes_versioned`.
    fn encode_scopes_borrowed(
        &self,
        _scopes: &std::collections::BTreeMap<String, crate::domain::cua_session_bridge::CuaScopeLedger>,
    ) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }
    /// Writes pre-encoded bridge bytes under monotonic version fencing after releasing in-memory locks.
    fn save_encoded_scopes_versioned(
        &self,
        _version: u64,
        _encoded: &[u8],
    ) -> Result<bool, String> {
        Ok(false)
    }
}

/// Contractual sovereignty marker for the concrete `FileCuaSessionPersistence` adapter.
pub trait IFileCuaSessionPersistence: ICuaSessionPersistence {}
