// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};

/// Visual primitive projected directly onto the user's top-layer transparent display overlay
/// for interactive teaching, pointing, highlighting, and guided walkthroughs without seizing the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenAnnotationKind {
    Circle,
    Box,
    Arrow,
    Callout,
    Spotlight,
    StepBadge,
}

impl ScreenAnnotationKind {
    pub fn parse_label(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "circle" | "ring" | "oval" => Some(Self::Circle),
            "box" | "rect" | "rectangle" | "highlight" => Some(Self::Box),
            "arrow" | "pointer" | "point" => Some(Self::Arrow),
            "callout" | "note" | "text" | "tooltip" => Some(Self::Callout),
            "spotlight" | "focus" | "dim" => Some(Self::Spotlight),
            "step" | "step_badge" | "badge" | "number" => Some(Self::StepBadge),
            _ => None,
        }
    }
}

/// Speed & intelligence tier governing reasoning effort, screenshot fidelity, and action batching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OverlaySpeedTier {
    Fastest,
    #[default]
    Balanced,
    DeepAstra,
}

impl OverlaySpeedTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fastest => "fastest",
            Self::Balanced => "balanced",
            Self::DeepAstra => "deep_astra",
        }
    }

    pub fn parse_label(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "fastest" | "fast" | "turbo" | "realtime" => Some(Self::Fastest),
            "balanced" | "default" | "standard" => Some(Self::Balanced),
            "deep" | "deep_astra" | "astra" | "xhigh" | "precision" => Some(Self::DeepAstra),
            _ => None,
        }
    }

    pub const fn recommended_reasoning_effort(&self) -> &'static str {
        match self {
            Self::Fastest => "low",
            Self::Balanced => "medium",
            Self::DeepAstra => "xhigh",
        }
    }

    pub const fn recommended_vision_detail(&self) -> &'static str {
        match self {
            Self::Fastest => "high",
            Self::Balanced => "original",
            Self::DeepAstra => "original",
        }
    }

    pub const fn recommended_stream_fps(&self) -> u8 {
        match self {
            Self::Fastest => 4,
            Self::Balanced => 2,
            Self::DeepAstra => 1,
        }
    }
}

/// Structured on-screen annotation payload broadcast to the macOS top-layer reticle overlay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenAnnotation {
    pub id: String,
    pub kind: ScreenAnnotationKind,
    /// Bounding rectangle `[x, y, width, height]` in 1x logical screen coordinates.
    pub bounds: [f64; 4],
    /// Optional origin point `[x, y]` for directional arrows pointing into `bounds`.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "fromPoint")]
    pub from_point: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "stepNumber")]
    pub step_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Auto-dismiss TTL in milliseconds (`0` = persist until cleared).
    #[serde(default = "default_annotation_ttl_ms", rename = "ttlMs")]
    pub ttl_ms: u64,
}

fn default_annotation_ttl_ms() -> u64 {
    6_000
}
