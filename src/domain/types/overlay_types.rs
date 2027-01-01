// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Top-layer display overlay presentation state shared between the Rust runtime and native macOS HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OverlayPresentationMode {
    #[default]
    AmbientPill,
    CommandHud,
    HandsFreeVoice,
    AwaitingApproval,
    HumanOverridePaused,
}

impl OverlayPresentationMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AmbientPill => "ambient_pill",
            Self::CommandHud => "command_hud",
            Self::HandsFreeVoice => "hands_free_voice",
            Self::AwaitingApproval => "awaiting_approval",
            Self::HumanOverridePaused => "human_override_paused",
        }
    }

    pub fn parse_label(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "ambient_pill" | "pill" | "collapsed" => Some(Self::AmbientPill),
            "command_hud" | "hud" | "expanded" | "command_bar" => Some(Self::CommandHud),
            "hands_free_voice" | "hands_free" | "voice" => Some(Self::HandsFreeVoice),
            "awaiting_approval" | "approval" => Some(Self::AwaitingApproval),
            "human_override_paused" | "paused" | "human_override" => {
                Some(Self::HumanOverridePaused)
            }
            _ => None,
        }
    }
}

/// Outbound request emitted by the Rust runtime to execute a real native macOS desktop action via the Overlay Host.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopBridgeRequest {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub action: String,
    pub params: Value,
    #[serde(rename = "timeoutMs")]
    pub timeout_ms: u64,
    #[serde(rename = "excludeOverlaySelf")]
    pub exclude_overlay_self: bool,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "guiLockToken")]
    pub gui_lock_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "fencingEpoch")]
    pub fencing_epoch: Option<u64>,
}

/// Inbound response returned by the native macOS Overlay Host after executing a real desktop action or observation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopBridgeResponse {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub ok: bool,
    #[serde(default)]
    pub payload: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, rename = "durationMs")]
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "observedApp")]
    pub observed_app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "observedWindow")]
    pub observed_window: Option<String>,
}

/// Authoritative runtime snapshot of the top-layer display overlay & hands-free session state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlaySessionState {
    pub mode: OverlayPresentationMode,
    #[serde(rename = "handsFreeActive")]
    pub hands_free_active: bool,
    #[serde(rename = "humanOverrideActive")]
    pub human_override_active: bool,
    #[serde(rename = "humanOverrideReason", skip_serializing_if = "Option::is_none")]
    pub human_override_reason: Option<String>,
    #[serde(rename = "desktopBridgeConnected")]
    pub desktop_bridge_connected: bool,
    #[serde(rename = "activeTargetApp")]
    pub active_target_app: String,
    #[serde(rename = "activeWindowTitle")]
    pub active_window_title: String,
    #[serde(rename = "voiceState")]
    pub voice_state: String,
    #[serde(rename = "ttsEnabled")]
    pub tts_enabled: bool,
    #[serde(rename = "sensitiveSurfaceGuard")]
    pub sensitive_surface_guard: bool,
    #[serde(rename = "reticleEnabled")]
    pub reticle_enabled: bool,
    #[serde(default, rename = "overlayBounds", skip_serializing_if = "Option::is_none")]
    pub overlay_bounds: Option<[f64; 4]>,
    #[serde(default, rename = "approvalModalOpen")]
    pub approval_modal_open: bool,
    #[serde(default = "default_delivery_mode", rename = "deliveryMode")]
    pub delivery_mode: String,
    #[serde(default = "default_cursor_motion_style", rename = "cursorMotionStyle")]
    pub cursor_motion_style: String,
    #[serde(rename = "updatedAtMs")]
    pub updated_at_ms: u64,
}

fn default_delivery_mode() -> String {
    "background_preferred".to_string()
}

fn default_cursor_motion_style() -> String {
    "signature-arc".to_string()
}

impl Default for OverlaySessionState {
    fn default() -> Self {
        Self {
            mode: OverlayPresentationMode::AmbientPill,
            hands_free_active: false,
            human_override_active: false,
            human_override_reason: None,
            desktop_bridge_connected: false,
            active_target_app: "Desktop".to_string(),
            active_window_title: String::new(),
            voice_state: "idle".to_string(),
            tts_enabled: true,
            sensitive_surface_guard: true,
            reticle_enabled: true,
            overlay_bounds: None,
            approval_modal_open: false,
            delivery_mode: default_delivery_mode(),
            cursor_motion_style: default_cursor_motion_style(),
            updated_at_ms: 0,
        }
    }
}
