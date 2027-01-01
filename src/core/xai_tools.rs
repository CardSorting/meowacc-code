// [LAYER: CORE]
//! Core tool specification, keyword auto-unlocking, alias-to-action injection, DIP dispatch,
//! and `/xai-tools` slash command summary for the 16-action native xAI / Grok tool suite.

use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::tool_types::{ParamSchema, ParamType, ToolSpec};
use crate::domain::types::xai_tool_types::{
    infer_xai_action_from_tool_name, xai_native_tool_catalog,
};
use crate::plumbing::hash_and_math::lock_unpoison;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static SESSION_ACTIVE_MODEL_HINTS: OnceLock<Mutex<BTreeMap<String, String>>> = OnceLock::new();

/// Records the active model for a session (bounded to 64 entries) so `xai_native` uses the real active Grok model.
pub fn record_session_active_model(session_id: &str, model_id: &str) {
    let model = model_id.trim();
    if model.is_empty() {
        return;
    }
    let map = SESSION_ACTIVE_MODEL_HINTS.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut guard = lock_unpoison(map);
    if guard.len() >= 64 && !guard.contains_key(session_id) {
        if let Some(first_key) = guard.keys().next().cloned() {
            guard.remove(&first_key);
        }
    }
    guard.insert(session_id.to_string(), model.to_string());
}

/// Resolves the active model recorded for `session_id`, defaulting cleanly to `"grok-4.6"`.
pub fn resolve_session_active_model(session_id: &str) -> String {
    let Some(map) = SESSION_ACTIVE_MODEL_HINTS.get() else {
        return "grok-4.6".to_string();
    };
    lock_unpoison(map)
        .get(session_id)
        .cloned()
        .unwrap_or_else(|| "grok-4.6".to_string())
}

/// Builds the deferred `xai_native` tool specification (1 LRU slot covering all 16 native xAI capabilities).
pub fn xai_native_tool_spec() -> ToolSpec {
    use ParamType::*;
    ToolSpec {
        name: "xai_native",
        description: "Execute xAI / Grok native tools via OAuth or API key: server-side web_search, real-time X/Twitter x_search, Python code_execution, deep_research, 4/16-agent multi_agent research, generate_text, critique, Grok vision analyze_image, Imagine generate_image, edit_image (atomic 0600 save), async image_to_video (SSRF-safe MP4 save), Voice text_to_speech (eve/ara/rex/sal/leo), workspace transcribe_audio, subscription usage/usage_csv, and live /models-v2 catalog",
        is_mutating: false,
        is_core: false,
        parameters: vec![
            ("action", ParamSchema::opt(String, "Action: status | models | usage | usage_csv | web_search | x_search | code_execution | deep_research | multi_agent | generate_text | critique | analyze_image | generate_image | edit_image | image_to_video | text_to_speech | transcribe_audio")),
            ("query", ParamSchema::opt(String, "Search query or research objective (web_search, x_search, multi_agent)")),
            ("prompt", ParamSchema::opt(String, "Prompt text (generate_text, generate_image, edit_image, image_to_video)")),
            ("topic", ParamSchema::opt(String, "Research topic (deep_research)")),
            ("code", ParamSchema::opt(String, "Python code to execute in xAI code_interpreter (code_execution)")),
            ("content", ParamSchema::opt(String, "Code, design, or text to critique (critique)")),
            ("aspect", ParamSchema::opt(String, "Focus area for critique (e.g. security, correctness, performance)")),
            ("tone", ParamSchema::opt(String, "Critique tone: constructive | strict | balanced")),
            ("model", ParamSchema::opt(String, "Optional xAI model override (e.g. grok-4.7, grok-4.6, grok-imagine-image-2.0)")),
            ("reasoning_effort", ParamSchema::opt(String, "Reasoning effort: low | medium | high | xhigh")),
            ("response_format", ParamSchema::opt(String, "Set to 'json' for JSON output (generate_text)")),
            ("previous_response_id", ParamSchema::opt(String, "Optional previous xAI response_id to continue")),
            ("allowed_domains", ParamSchema::opt(Array, "Optional domain whitelist for web_search")),
            ("count", ParamSchema::opt(Integer, "Max X posts to return 1..10 (x_search)")),
            ("since", ParamSchema::opt(String, "Start date YYYY-MM-DD (x_search)")),
            ("until", ParamSchema::opt(String, "End date YYYY-MM-DD (x_search)")),
            ("depth", ParamSchema::opt(String, "Research depth: low | medium | high (deep_research)")),
            ("num_agents", ParamSchema::opt(Integer, "Agent count 4 or 16 (multi_agent)")),
            ("image", ParamSchema::opt(String, "Image workspace path, data URL, or HTTPS URL (analyze_image, image_to_video)")),
            ("images", ParamSchema::opt(Array, "Array of 1-3 workspace path or {path|data_url} references (edit_image)")),
            ("image_url", ParamSchema::opt(String, "Optional HTTPS URL, data URL, or workspace image path (generate_text, analyze_image)")),
            ("question", ParamSchema::opt(String, "Question about the image (analyze_image)")),
            ("n", ParamSchema::opt(Integer, "Number of images to generate 1..4 (generate_image)")),
            ("aspect_ratio", ParamSchema::opt(String, "Aspect ratio for multi-reference edit_image (e.g. 1:1, 16:9, auto)")),
            ("duration", ParamSchema::opt(Integer, "Video duration in seconds: 6 or 10 (image_to_video)")),
            ("resolution", ParamSchema::opt(String, "Video resolution: 480p or 720p (image_to_video)")),
            ("text", ParamSchema::opt(String, "Text to synthesize into speech <=5000 chars (text_to_speech)")),
            ("voice", ParamSchema::opt(String, "Grok voice: eve | ara | rex | sal | leo (text_to_speech)")),
            ("language", ParamSchema::opt(String, "Language code (BCP-47/auto for TTS; supported 2-letter code for STT)")),
            ("format", ParamSchema::opt(String, "Audio format: mp3 | wav (text_to_speech)")),
            ("speed", ParamSchema::opt(Number, "Speech speed 0.7..1.5 (text_to_speech)")),
            ("path", ParamSchema::opt(String, "Workspace-contained file path (transcribe_audio, analyze_image)")),
        ],
    }
}

/// If a model invokes a direct `pi-xai-oauth` alias (e.g. `web_search`, `xai_x_search`, `xai_text_to_speech`),
/// injects the inferred `action` field so argument validation and dispatch work transparently.
pub fn inject_inferred_xai_action(raw_call_name: &str, args: &Value) -> Value {
    let mut cloned = args.clone();
    if let Some(inferred) = infer_xai_action_from_tool_name(raw_call_name) {
        if let Some(obj) = cloned.as_object_mut() {
            obj.entry("action".to_string())
                .or_insert_with(|| Value::String(inferred.to_string()));
        } else if cloned.is_null() {
            let mut map = Map::new();
            map.insert("action".to_string(), Value::String(inferred.to_string()));
            cloned = Value::Object(map);
        }
    }
    if let Some(obj) = cloned.as_object_mut() {
        if let Some(img_val) = obj.get("image").cloned() {
            match img_val {
                Value::Array(arr) => {
                    obj.remove("image");
                    obj.entry("images".to_string())
                        .or_insert(Value::Array(arr));
                }
                Value::Object(ref map) => {
                    if let Some(s) = map
                        .get("path")
                        .or_else(|| map.get("data_url"))
                        .and_then(Value::as_str)
                    {
                        obj.insert("image".to_string(), Value::String(s.to_string()));
                    }
                }
                _ => {}
            }
        }
    }
    cloned
}

/// Keyword predicate for auto-unlocking `xai_native` into the active deferred schema set.
pub fn matches_xai_native_keywords(lower: &str) -> bool {
    [
        "xai",
        "grok",
        "web_search",
        "x_search",
        "twitter",
        "x posts",
        "deep research",
        "multi-agent",
        "multi_agent",
        "code_interpreter",
        "generate image",
        "edit image",
        "image to video",
        "text to speech",
        "transcribe audio",
        "xai-usage",
        "xai-tools",
        "supergrok",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Dispatches `xai_native` through the pure DIP `IXaiNativeClient` port on `ICoreRuntime`.
pub async fn dispatch_xai_native_tool(
    args: &Map<String, Value>,
    cwd: &Path,
    active_model: &str,
    cancel: Option<&CancellationToken>,
) -> Result<(Value, bool), String> {
    let client = core_runtime()
        .create_xai_native_client()
        .ok_or_else(|| "xAI native tools client is unavailable in this runtime.".to_string())?;
    let val = client
        .execute_action(args, cwd, active_model, cancel)
        .await?;
    Ok((val, false))
}

/// Renders a crisp human-readable summary for `/xai-tools` in CLI, chat, and RPC slash commands.
pub fn render_xai_tools_slash_summary() -> String {
    let has_oauth = core_runtime()
        .create_xai_account_store()
        .has_active_account();
    let has_env = std::env::var("XAI_API_KEY")
        .ok()
        .is_some_and(|k| !k.trim().is_empty());
    let auth_label = if has_oauth {
        "xAI Grok OAuth connected (cli-chat-proxy.grok.com + api.x.ai)"
    } else if has_env {
        "XAI_API_KEY configured (api.x.ai)"
    } else {
        "Not signed in — open Model & Provider or Overlay Settings to Sign in with Grok or Import ~/.grok"
    };
    let mut lines = vec![
        format!("xAI Native Tools ({} actions) — {}", xai_native_tool_catalog().len(), auth_label),
        "Invoke via `xai_native` (action: ...) or direct aliases (`web_search`, `xai_x_search`, `xai_text_to_speech`, etc.):".to_string(),
    ];
    for tool in xai_native_tool_catalog() {
        lines.push(format!(
            "  - {:<18} [{}] ({}) — {}",
            tool.action, tool.category, tool.cost_risk, tool.description
        ));
    }
    lines.join("\n")
}
