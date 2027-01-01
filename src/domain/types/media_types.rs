// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};

/// Snapshot of an active or completed FFmpeg computer-use screen recording session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingSessionState {
    pub session_id: String,
    /// `idle` | `recording` | `stopped` | `failed`
    pub status: String,
    pub output_path: String,
    pub device_label: String,
    pub codec: String,
    pub fps: u8,
    pub width: u32,
    pub height: u32,
    pub max_duration_secs: u32,
    pub started_at_ms: u64,
    pub stopped_at_ms: Option<u64>,
    pub duration_secs: Option<f64>,
    pub bytes_written: u64,
    pub keyframe_keys: Vec<String>,
    pub contact_sheet_key: Option<String>,
    pub last_error: Option<String>,
}

impl Default for RecordingSessionState {
    fn default() -> Self {
        Self {
            session_id: String::new(),
            status: "idle".to_string(),
            output_path: String::new(),
            device_label: String::new(),
            codec: "h264_videotoolbox".to_string(),
            fps: 5,
            width: 1440,
            height: 900,
            max_duration_secs: 120,
            started_at_ms: 0,
            stopped_at_ms: None,
            duration_secs: None,
            bytes_written: 0,
            keyframe_keys: Vec::new(),
            contact_sheet_key: None,
            last_error: None,
        }
    }
}

/// Captured visual frame artifact stored in the sharded JSONB `SovereignObjectStore`
/// and attached to computer-use multimodal turn context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedFrameArtifact {
    pub artifact_id: String,
    pub object_key: String,
    /// `ffmpeg_avfoundation` | `ffmpeg_keyframe` | `ffmpeg_contact_sheet` | `native_bridge`
    pub source: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    pub byte_size: usize,
    pub timestamp_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
    pub caption: String,
}

/// Host FFmpeg capability probe result (cross-platform OS, capture backend, hardware encoder).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegCapabilityProbe {
    pub available: bool,
    pub platform: String,
    pub capture_backend: String,
    pub hardware_encoder: String,
    pub ffmpeg_path: Option<String>,
    pub ffprobe_path: Option<String>,
    pub version_line: Option<String>,
    pub videotoolbox_available: bool,
    pub screen_device_index: Option<usize>,
    pub screen_device_name: Option<String>,
}
