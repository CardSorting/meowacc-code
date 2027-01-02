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
        description: "xAI/Grok native tools (web/X search, Python exec, research, vision, Imagine, video, TTS/STT, usage)",
        is_mutating: false,
        is_core: false,
        parameters: vec![
            ("action", ParamSchema::opt(String, "status|models|usage|usage_csv|web_search|x_search|code_execution|deep_research|multi_agent|generate_text|critique|analyze_image|generate_image|edit_image|image_to_video|text_to_speech|transcribe_audio")),
            ("query", ParamSchema::opt(String, "")),
            ("prompt", ParamSchema::opt(String, "")),
            ("topic", ParamSchema::opt(String, "")),
            ("code", ParamSchema::opt(String, "Python")),
            ("content", ParamSchema::opt(String, "")),
            ("aspect", ParamSchema::opt(String, "")),
            ("tone", ParamSchema::opt(String, "constructive|strict|balanced")),
            ("model", ParamSchema::opt(String, "")),
            ("reasoning_effort", ParamSchema::opt(String, "low|medium|high|xhigh")),
            ("response_format", ParamSchema::opt(String, "")),
            ("previous_response_id", ParamSchema::opt(String, "")),
            ("allowed_domains", ParamSchema::opt(Array, "")),
            ("count", ParamSchema::opt(Integer, "1..10")),
            ("since", ParamSchema::opt(String, "YYYY-MM-DD")),
            ("until", ParamSchema::opt(String, "YYYY-MM-DD")),
            ("depth", ParamSchema::opt(String, "low|medium|high")),
            ("num_agents", ParamSchema::opt(Integer, "4|16")),
            ("image", ParamSchema::opt(String, "path|url")),
            ("images", ParamSchema::opt(Array, "1-3 paths/urls")),
            ("image_url", ParamSchema::opt(String, "")),
            ("question", ParamSchema::opt(String, "")),
            ("n", ParamSchema::opt(Integer, "1..4")),
            ("aspect_ratio", ParamSchema::opt(String, "")),
            ("duration", ParamSchema::opt(Integer, "6|10")),
            ("resolution", ParamSchema::opt(String, "480p|720p")),
            ("text", ParamSchema::opt(String, "")),
            ("voice", ParamSchema::opt(String, "eve|ara|rex|sal|leo")),
            ("language", ParamSchema::opt(String, "")),
            ("format", ParamSchema::opt(String, "mp3|wav")),
            ("speed", ParamSchema::opt(Number, "0.7..1.5")),
            ("path", ParamSchema::opt(String, "")),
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
