// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};

/// High-fidelity multimodal visual attachment carried on a `SessionMessage` outside text truncation
/// budgets so frontier vision models (e.g. `gpt-6.3-astra` with `detail: "original"`) receive
/// intact pixel buffers without corrupting or inflating text token budgets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaAttachment {
    /// Data URL (`data:image/jpeg;base64,...` or `data:image/png;base64,...`).
    #[serde(rename = "dataUrl")]
    pub data_url: String,
    /// MIME media type (e.g. `"image/jpeg"`, `"image/png"`).
    #[serde(rename = "mediaType")]
    pub media_type: String,
    /// OpenAI vision fidelity tier (`"original"`, `"high"`, `"low"`, `"auto"`).
    #[serde(default = "default_vision_detail")]
    pub detail: String,
    /// Logical coordinate space width in pixels/points matching the attached screenshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Logical coordinate space height in pixels/points matching the attached screenshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

fn default_vision_detail() -> String {
    "original".to_string()
}

impl MediaAttachment {
    pub fn screenshot(
        data_url: impl Into<String>,
        detail: impl Into<String>,
        width: Option<u32>,
        height: Option<u32>,
    ) -> Self {
        let url = data_url.into();
        let media_type = if url.starts_with("data:image/png") {
            "image/png".to_string()
        } else if url.starts_with("data:image/webp") {
            "image/webp".to_string()
        } else {
            "image/jpeg".to_string()
        };
        let d = detail.into();
        let normalized_detail = match d.trim().to_ascii_lowercase().as_str() {
            "low" => "low",
            "high" => "high",
            "auto" => "auto",
            _ => "original",
        };
        Self {
            data_url: url,
            media_type,
            detail: normalized_detail.to_string(),
            width,
            height,
        }
    }

    /// Extracts raw base64 payload (stripping `data:<mime>;base64,` prefix) for Anthropic/Gemini dialects.
    pub fn raw_base64(&self) -> Option<&str> {
        self.data_url
            .split_once(";base64,")
            .map(|(_, b64)| b64)
            .filter(|s| !s.is_empty())
    }

    /// Estimates vision token cost instead of counting raw base64 characters.
    pub fn estimated_vision_tokens(&self) -> usize {
        match self.detail.as_str() {
            "low" => 85,
            "original" => {
                let (w, h) = (self.width.unwrap_or(1440) as usize, self.height.unwrap_or(900) as usize);
                let tiles = w.div_ceil(512).max(1) * h.div_ceil(512).max(1);
                85 + tiles.min(16) * 170
            }
            _ => 765,
        }
    }
}

/// Structured safety check emitted by OpenAI `/v1/responses` `computer_call.pending_safety_checks`
/// and echoed back in `computer_call_output.acknowledged_safety_checks` after explicit user approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputerSafetyCheck {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}
