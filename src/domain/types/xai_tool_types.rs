// [LAYER: DOMAIN]
//! Pure domain descriptors, action catalog, alias inference, and device-auth types
//! for HEAV3NS-MICRO's native xAI / Grok tool suite (`pi-xai-oauth` parity + Zenith hardening).

use serde::{Deserialize, Serialize};

pub const XAI_TTS_VOICES: &[&str] = &["eve", "ara", "rex", "sal", "leo"];
pub const XAI_TTS_FORMATS: &[&str] = &["mp3", "wav"];
pub const XAI_IMAGE_EDIT_ASPECT_RATIOS: &[&str] = &[
    "1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3", "2:1", "1:2", "19.5:9", "9:19.5", "20:9",
    "9:20", "auto",
];
pub const XAI_STT_LANGUAGES: &[&str] = &[
    "ar", "cs", "da", "nl", "en", "fil", "fr", "de", "hi", "id", "it", "ja", "ko", "mk", "ms",
    "fa", "pl", "pt", "ro", "ru", "es", "sv", "th", "tr", "vi",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XaiNativeToolAction {
    Status,
    Models,
    Usage,
    UsageCsv,
    WebSearch,
    XSearch,
    CodeExecution,
    DeepResearch,
    MultiAgent,
    GenerateText,
    Critique,
    AnalyzeImage,
    GenerateImage,
    EditImage,
    ImageToVideo,
    TextToSpeech,
    TranscribeAudio,
}

impl XaiNativeToolAction {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "status" | "tools" | "list" | "catalog" => Some(Self::Status),
            "models" | "xai_models" | "catalog_models" => Some(Self::Models),
            "usage" | "xai_usage" | "billing" | "credits" => Some(Self::Usage),
            "usage_csv" | "csv" => Some(Self::UsageCsv),
            "web_search" | "xai_web_search" | "xai_grok_web_search" | "search_web" => {
                Some(Self::WebSearch)
            }
            "x_search" | "xai_x_search" | "twitter_search" => Some(Self::XSearch),
            "code_execution" | "xai_code_execution" | "code_interpreter" => {
                Some(Self::CodeExecution)
            }
            "deep_research" | "xai_deep_research" => Some(Self::DeepResearch),
            "multi_agent" | "xai_multi_agent" => Some(Self::MultiAgent),
            "generate_text" | "xai_generate_text" => Some(Self::GenerateText),
            "critique" | "xai_critique" => Some(Self::Critique),
            "analyze_image" | "xai_analyze_image" => Some(Self::AnalyzeImage),
            "generate_image" | "xai_generate_image" | "imagine" => Some(Self::GenerateImage),
            "edit_image" | "xai_edit_image" => Some(Self::EditImage),
            "image_to_video" | "xai_image_to_video" => Some(Self::ImageToVideo),
            "text_to_speech" | "xai_text_to_speech" | "tts" => Some(Self::TextToSpeech),
            "transcribe_audio" | "xai_transcribe_audio" | "stt" => Some(Self::TranscribeAudio),
            _ => None,
        }
    }

    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Models => "models",
            Self::Usage => "usage",
            Self::UsageCsv => "usage_csv",
            Self::WebSearch => "web_search",
            Self::XSearch => "x_search",
            Self::CodeExecution => "code_execution",
            Self::DeepResearch => "deep_research",
            Self::MultiAgent => "multi_agent",
            Self::GenerateText => "generate_text",
            Self::Critique => "critique",
            Self::AnalyzeImage => "analyze_image",
            Self::GenerateImage => "generate_image",
            Self::EditImage => "edit_image",
            Self::ImageToVideo => "image_to_video",
            Self::TextToSpeech => "text_to_speech",
            Self::TranscribeAudio => "transcribe_audio",
        }
    }

    pub const fn is_media_or_side_call(&self) -> bool {
        !matches!(self, Self::Status | Self::Models | Self::Usage | Self::UsageCsv)
    }
}

/// Infers an implicit `xai_native` action when a model calls a direct alias like `web_search` or `xai_x_search`.
pub fn infer_xai_action_from_tool_name(raw_tool_name: &str) -> Option<&'static str> {
    let trimmed = raw_tool_name.trim();
    if trimmed.eq_ignore_ascii_case("xai_native") || trimmed.eq_ignore_ascii_case("xai_tools") {
        return None;
    }
    XaiNativeToolAction::parse(trimmed).map(|a| a.as_str())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct XaiNativeToolDescriptor {
    pub action: String,
    pub alias: String,
    pub category: String,
    pub cost_risk: String,
    pub description: String,
}

/// RFC 8628 OAuth Device Authorization challenge (never includes opaque `device_code` in UI URLs).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct XaiDeviceAuthChallenge {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub interval_seconds: u64,
    pub expires_in_seconds: u64,
}

/// Returns the deterministic catalog of all 16 native xAI tools and their cost-risk categories.
pub fn xai_native_tool_catalog() -> Vec<XaiNativeToolDescriptor> {
    let mk = |action: &str, alias: &str, category: &str, cost_risk: &str, desc: &str| {
        XaiNativeToolDescriptor {
            action: action.to_string(),
            alias: alias.to_string(),
            category: category.to_string(),
            cost_risk: cost_risk.to_string(),
            description: desc.to_string(),
        }
    };
    vec![
        mk("web_search", "web_search", "Search", "Model tokens + native web search", "Grok native server-side web search with optional allowed_domains filter"),
        mk("x_search", "xai_x_search", "Search", "Model tokens + native X search", "Grok native real-time X (Twitter) search with date bounds and engagement summary"),
        mk("code_execution", "xai_code_execution", "Execution", "Model tokens + code interpreter", "Execute and analyze Python code in xAI's native server-side code_interpreter"),
        mk("deep_research", "xai_deep_research", "Research", "High/variable web + X research", "Multi-step web + X research using the active Grok model"),
        mk("multi_agent", "xai_multi_agent", "Research", "High/variable: 4 or 16 agents", "Parallel 4- or 16-agent research via grok-4.20-multi-agent-0309 with web + X tools"),
        mk("generate_text", "xai_generate_text", "Generation", "Separate model-token usage", "Separate Grok Responses generation with explicit model, reasoning_effort, JSON format, or vision input"),
        mk("critique", "xai_critique", "Reasoning", "High-reasoning token usage", "Structured high-reasoning critique for code, architecture, security, or writing"),
        mk("analyze_image", "xai_analyze_image", "Vision", "Model tokens + image input", "Analyze a workspace-contained PNG/JPEG, strict data URL, or HTTPS image with Grok vision"),
        mk("generate_image", "xai_generate_image", "Image", "Charged per generated image (1-4)", "Generate 1-4 images using grok-imagine-image-2.0"),
        mk("edit_image", "xai_edit_image", "Image", "Imagine usage per edit", "Edit 1-3 workspace PNG/JPEG or data URL references and save verified output atomically (0600)"),
        mk("image_to_video", "xai_image_to_video", "Video", "High-cost 6s/10s async video", "Animate 1 workspace PNG/JPEG via grok-imagine-video-1.5-preview and save verified MP4 (0600)"),
        mk("text_to_speech", "xai_text_to_speech", "Voice", "Charged per synthesized char", "Synthesize Grok speech (eve, ara, rex, sal, leo) into verified MP3/WAV (0600)"),
        mk("transcribe_audio", "xai_transcribe_audio", "Voice", "Speech-to-text per audio file", "Transcribe a workspace-contained audio file (WAV/MP3/FLAC/OGG/M4A/WebM/AAC up to 20 MiB)"),
        mk("usage", "xai_usage", "Billing", "Zero tokens (OAuth billing GET)", "Inspect xAI OAuth subscription credit usage, reset window, and prepaid balance"),
        mk("usage_csv", "xai_usage_csv", "Billing", "Zero tokens (OAuth billing GET)", "Export formula-safe RFC 4180 CSV of validated xAI subscription usage"),
        mk("models", "xai_models", "Catalog", "Zero tokens (OAuth models GET)", "List live entitled models returned by cli-chat-proxy.grok.com/v1/models-v2"),
    ]
}
