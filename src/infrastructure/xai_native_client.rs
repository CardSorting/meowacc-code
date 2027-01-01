// [LAYER: INFRASTRUCTURE]
//! Concrete `IXaiNativeClient` adapter implementing all 16 native xAI / Grok tools
//! over pinned OAuth proxy (`cli-chat-proxy.grok.com/v1`) and public xAI API (`api.x.ai/v1`) routes.

use crate::domain::interfaces::auth::AuthBoxFuture;
use crate::domain::interfaces::IXaiNativeClient;
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::xai_tool_types::{xai_native_tool_catalog, XaiNativeToolAction};
use crate::infrastructure::http_provider::MAX_HTTP_RESPONSE_BODY_BYTES;
use crate::infrastructure::http_provider_helpers::{
    looks_like_sse, parse_retry_after_header, parse_sse_stream, read_bounded_response_text,
};
use crate::infrastructure::secret_vault::{OsSecretVault, VAULT_REF_PREFIX};
use crate::infrastructure::sse_and_response_parsers::parse_responses_json;
use crate::domain::interfaces::ISecretVault;
use crate::infrastructure::xai_native_media::{
    execute_edit_image, execute_generate_image, execute_image_to_video, execute_text_to_speech,
    execute_transcribe_audio, load_verified_image_reference,
};
use crate::infrastructure::xai_oauth::XaiAccountStore;
use crate::infrastructure::xai_oauth_extras::{
    fetch_xai_usage_snapshot, resolve_xai_api_base_url,
};
use crate::infrastructure::xai_oauth_http::{
    build_xai_oauth_post, discover_xai_live_models_cached, resolve_xai_cli_base_url,
    xai_user_agent,
};
use crate::plumbing::egress_guard::enforce_local_only_egress;
use crate::plumbing::oauth_pkce::normalize_xai_model_id;
use crate::plumbing::xai_media::{classify_xai_transport_error, is_safe_https_url};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::time::Duration;

const DEFAULT_XAI_MODEL: &str = "grok-4.6";
const DEFAULT_MULTI_AGENT_MODEL: &str = "grok-4.20-multi-agent-0309";

#[derive(Debug, Clone)]
enum ResolvedXaiCred {
    OAuth(String),
    ApiKey(String),
}

impl ResolvedXaiCred {
    fn token(&self) -> &str {
        match self {
            Self::OAuth(t) | Self::ApiKey(t) => t,
        }
    }

    fn is_oauth(&self) -> bool {
        matches!(self, Self::OAuth(_))
    }

    fn mode_label(&self) -> &'static str {
        match self {
            Self::OAuth(_) => "oauth-session",
            Self::ApiKey(_) => "api-key",
        }
    }
}

/// Concrete adapter powering the `xai_native` deferred tool across OAuth & API-key credentials.
#[derive(Debug, Clone, Default)]
pub struct XaiNativeClient;

impl XaiNativeClient {
    pub const fn new() -> Self {
        Self
    }

    async fn resolve_credential(&self) -> Result<ResolvedXaiCred, String> {
        let store = XaiAccountStore::default_store();
        if let Ok(Some(token)) = store.get_valid_active_credentials().await {
            if !token.trim().is_empty() {
                return Ok(ResolvedXaiCred::OAuth(token));
            }
        }
        if let Some(vault_key) = load_persisted_xai_api_key() {
            return Ok(ResolvedXaiCred::ApiKey(vault_key));
        }
        if let Ok(env_key) = std::env::var("XAI_API_KEY") {
            let trimmed = env_key.trim();
            if !trimmed.is_empty() {
                return Ok(ResolvedXaiCred::ApiKey(trimmed.to_string()));
            }
        }
        Err(
            "No xAI credentials available. Sign in via xAI Grok OAuth ('Sign in with Grok', 'Device Code', or 'Import ~/.grok') or save an xAI API key."
                .to_string(),
        )
    }

    fn active_or_default_model(&self, active_model: &str, override_model: Option<&str>) -> String {
        if let Some(m) = override_model.map(str::trim).filter(|s| !s.is_empty()) {
            return normalize_xai_model_id(m);
        }
        let norm = normalize_xai_model_id(active_model);
        if norm.starts_with("grok") {
            norm
        } else {
            DEFAULT_XAI_MODEL.to_string()
        }
    }

    async fn post_xai_responses(
        &self,
        cred: &ResolvedXaiCred,
        mut payload: Value,
        cancel: Option<&CancellationToken>,
    ) -> Result<(String, Option<String>, Option<String>), String> {
        let model_id = payload
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_XAI_MODEL)
            .to_string();
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("stream".to_string(), Value::Bool(true));
            if cred.is_oauth() {
                obj.entry("store".to_string()).or_insert(Value::Bool(false));
                obj.entry("include".to_string())
                    .or_insert_with(|| json!(["reasoning.encrypted_content"]));
            }
        }
        let url = if cred.is_oauth() {
            format!("{}/responses", resolve_xai_cli_base_url())
        } else {
            format!("{}/responses", resolve_xai_api_base_url())
        };
        enforce_local_only_egress(&url)?;
        crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(&url, true)?;
        let client = crate::infrastructure::ssrf_http::build_fail_closed_http_client(
            Duration::from_secs(15),
            Some(Duration::from_secs(600)),
            4,
            false,
        )
        .map_err(|e| format!("Failed building xAI Responses client: {e}"))?;

        let mut active_token = cred.token().to_string();
        let mut active_payload = payload;
        let mut did_auth_or_heal_retry = false;

        loop {
            let builder = if cred.is_oauth() {
                build_xai_oauth_post(&client, &url, &active_token, &model_id, None)
            } else {
                client
                    .post(&url)
                    .header("Accept", "text/event-stream")
                    .header("Content-Type", "application/json")
                    .header("User-Agent", xai_user_agent())
                    .bearer_auth(&active_token)
            };
            let send_fut = builder.json(&active_payload).send();
            let resp = if let Some(tok) = cancel {
                tokio::select! {
                    _ = tok.cancelled() => return Err("xAI native tool request was cancelled.".to_string()),
                    r = send_fut => r.map_err(|e| format!("xAI Responses request failed: {}", e.without_url()))?,
                }
            } else {
                send_fut
                    .await
                    .map_err(|e| format!("xAI Responses request failed: {}", e.without_url()))?
            };
            let status = resp.status().as_u16();
            let retry_after_ms = parse_retry_after_header(resp.headers());
            let ct = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .map(String::from);
            let text = read_bounded_response_text(resp, MAX_HTTP_RESPONSE_BODY_BYTES)
                .await
                .map_err(|e| format!("xAI Responses body read error: {e}"))?;

            if !(200..300).contains(&status) {
                if !did_auth_or_heal_retry && cred.is_oauth() {
                    if status == 401 {
                        if let Ok(refreshed) = XaiAccountStore::default_store()
                            .force_refresh_active(&active_token)
                            .await
                        {
                            active_token = refreshed;
                            did_auth_or_heal_retry = true;
                            continue;
                        }
                    } else if status == 429 {
                        let store = XaiAccountStore::default_store();
                        if store.record_rate_limit_and_check_switched(retry_after_ms) {
                            if let Ok(Some(rotated)) = store.get_valid_active_credentials().await {
                                active_token = rotated;
                                did_auth_or_heal_retry = true;
                                continue;
                            }
                        }
                    } else if status == 400
                        && (text.to_ascii_lowercase().contains("encrypted_content")
                            || text.to_ascii_lowercase().contains("reasoning"))
                    {
                        if let Some(obj) = active_payload.as_object_mut() {
                            if obj.remove("reasoning").is_some() {
                                did_auth_or_heal_retry = true;
                                continue;
                            }
                        }
                    }
                }
                return Err(classify_xai_transport_error(
                    status,
                    "Responses",
                    cred.is_oauth(),
                    &text,
                ));
            }
            let prov_name = if cred.is_oauth() { "xai-auth" } else { "xai" };
            if looks_like_sse(&text, ct.as_deref()) {
                let parsed = parse_sse_stream(&text, prov_name)
                    .map_err(|e| format!("Failed parsing xAI Responses stream: {e}"))?;
                return Ok((parsed.content.unwrap_or_default(), None, None));
            }
            let val: Value = serde_json::from_str(&text)
                .map_err(|_| "xAI Responses returned invalid JSON.".to_string())?;
            let response_id = val.get("id").and_then(Value::as_str).map(String::from);
            let reasoning = val
                .pointer("/reasoning/content/0/text")
                .and_then(Value::as_str)
                .map(String::from);
            let parsed = parse_responses_json(&val, prov_name)
                .map_err(|e| format!("Failed parsing xAI Responses payload: {e}"))?;
            return Ok((parsed.content.unwrap_or_default(), reasoning, response_id));
        }
    }

    async fn run_action(
        &self,
        args: &Map<String, Value>,
        cwd: &Path,
        active_model: &str,
        cancel: Option<&CancellationToken>,
    ) -> Result<Value, String> {
        let raw_action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("status");
        let action = XaiNativeToolAction::parse(raw_action).ok_or_else(|| {
            format!(
                "Unknown xai_native action '{raw_action}'. Use action='status' to list all 16 supported native xAI actions."
            )
        })?;

        if action == XaiNativeToolAction::Status {
            let cred_state = match self.resolve_credential().await {
                Ok(c) => json!({ "configured": true, "authMode": c.mode_label() }),
                Err(_) => json!({ "configured": false, "authMode": "none" }),
            };
            return Ok(json!({
                "action": "status",
                "credentials": cred_state,
                "tools": xai_native_tool_catalog(),
            }));
        }

        let cred = self.resolve_credential().await?;
        match action {
            XaiNativeToolAction::Models => {
                if !cred.is_oauth() {
                    return Ok(json!({
                        "action": "models",
                        "authMode": "api-key",
                        "models": [
                            "grok-4.7", "grok-4.6", "grok-4.5", "grok-4.3",
                            "grok-4.20-0309-reasoning", "grok-4.20-multi-agent-0309"
                        ],
                    }));
                }
                let models = discover_xai_live_models_cached(cred.token()).await;
                Ok(json!({
                    "action": "models",
                    "authMode": "oauth-session",
                    "count": models.len(),
                    "models": models,
                }))
            }
            XaiNativeToolAction::Usage | XaiNativeToolAction::UsageCsv => {
                if !cred.is_oauth() {
                    return Err(
                        "xAI subscription usage requires an xAI Grok OAuth login (not an API key)."
                            .to_string(),
                    );
                }
                let snap = fetch_xai_usage_snapshot(cred.token()).await?;
                if action == XaiNativeToolAction::UsageCsv {
                    Ok(json!({
                        "action": "usage_csv",
                        "badge": snap.render_status_badge(),
                        "csv": snap.render_csv(),
                    }))
                } else {
                    Ok(json!({
                        "action": "usage",
                        "badge": snap.render_status_badge(),
                        "summary": snap.render_text(),
                        "usage": snap,
                    }))
                }
            }
            XaiNativeToolAction::WebSearch => {
                let query = args
                    .get("query")
                    .or_else(|| args.get("prompt"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "web_search requires a non-empty 'query'.".to_string())?;
                let mut tool = json!({
                    "type": "web_search",
                    "enable_image_understanding": true,
                });
                if let Some(domains) = args
                    .get("allowed_domains")
                    .or_else(|| args.get("allowedDomains"))
                    .and_then(Value::as_array)
                {
                    let clean: Vec<String> = domains
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect();
                    if !clean.is_empty() {
                        tool["filters"] = json!({ "allowed_domains": clean });
                    }
                }
                let model = self.active_or_default_model(
                    active_model,
                    args.get("model").and_then(Value::as_str),
                );
                let prompt = format!(
                    "Search the web for: {query}\n\nSummarize the key results clearly with source URLs where available."
                );
                let (content, _, response_id) = self
                    .post_xai_responses(
                        &cred,
                        json!({ "model": model, "input": prompt, "tools": [tool] }),
                        cancel,
                    )
                    .await?;
                Ok(json!({
                    "action": "web_search",
                    "query": query,
                    "model": model,
                    "text": content,
                    "responseId": response_id,
                }))
            }
            XaiNativeToolAction::XSearch => {
                let query = args
                    .get("query")
                    .or_else(|| args.get("prompt"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "x_search requires a non-empty 'query'.".to_string())?;
                let count = args.get("count").and_then(Value::as_u64).unwrap_or(5).clamp(1, 10);
                let since = args
                    .get("since")
                    .or_else(|| args.get("from_date"))
                    .and_then(Value::as_str);
                let until = args
                    .get("until")
                    .or_else(|| args.get("to_date"))
                    .and_then(Value::as_str);
                let mut tool = json!({
                    "type": "x_search",
                    "enable_image_understanding": true,
                });
                if let Some(s) = since {
                    tool["from_date"] = json!(s);
                }
                if let Some(u) = until {
                    tool["to_date"] = json!(u);
                }
                let mut prompt = format!(
                    "Use Grok's native real-time X (Twitter) search to find the most relevant posts about: {query}. Return up to {count} top posts with usernames, dates, key quotes, engagement, and sentiment."
                );
                if let Some(s) = since {
                    prompt.push_str(&format!(" Only posts since {s}."));
                }
                if let Some(u) = until {
                    prompt.push_str(&format!(" Only posts until {u}."));
                }
                let model = self.active_or_default_model(
                    active_model,
                    args.get("model").and_then(Value::as_str),
                );
                let (content, _, response_id) = self
                    .post_xai_responses(
                        &cred,
                        json!({
                            "model": model,
                            "input": [{ "role": "user", "content": [{ "type": "input_text", "text": prompt }] }],
                            "reasoning": { "effort": "medium" },
                            "tools": [tool],
                        }),
                        cancel,
                    )
                    .await?;
                Ok(json!({
                    "action": "x_search",
                    "query": query,
                    "model": model,
                    "text": content,
                    "responseId": response_id,
                }))
            }
            XaiNativeToolAction::CodeExecution => {
                let code = args
                    .get("code")
                    .or_else(|| args.get("prompt"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "code_execution requires non-empty Python 'code'.".to_string())?;
                let model = self.active_or_default_model(
                    active_model,
                    args.get("model").and_then(Value::as_str),
                );
                let prompt = format!("Execute this Python code and show the exact output:\n\n{code}");
                let (content, _, response_id) = self
                    .post_xai_responses(
                        &cred,
                        json!({
                            "model": model,
                            "input": [{ "role": "user", "content": [{ "type": "input_text", "text": prompt }] }],
                            "reasoning": { "effort": "low" },
                            "tools": [{ "type": "code_interpreter" }],
                        }),
                        cancel,
                    )
                    .await?;
                Ok(json!({
                    "action": "code_execution",
                    "model": model,
                    "text": content,
                    "responseId": response_id,
                }))
            }
            XaiNativeToolAction::DeepResearch => {
                let topic = args
                    .get("topic")
                    .or_else(|| args.get("query"))
                    .or_else(|| args.get("prompt"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "deep_research requires a non-empty 'topic'.".to_string())?;
                let depth = args.get("depth").and_then(Value::as_str).unwrap_or("high");
                let effort = if depth.eq_ignore_ascii_case("high") {
                    "high"
                } else {
                    "medium"
                };
                let model = self.active_or_default_model(
                    active_model,
                    args.get("model").and_then(Value::as_str),
                );
                let prompt = format!(
                    "Conduct deep {depth} research on: {topic}.\n\nGather authoritative facts, recent developments, competing perspectives, clear conclusions, and cited sources."
                );
                let (content, _, response_id) = self
                    .post_xai_responses(
                        &cred,
                        json!({
                            "model": model,
                            "input": [{ "role": "user", "content": [{ "type": "input_text", "text": prompt }] }],
                            "reasoning": { "effort": effort },
                            "tools": [{ "type": "web_search" }, { "type": "x_search" }],
                        }),
                        cancel,
                    )
                    .await?;
                Ok(json!({
                    "action": "deep_research",
                    "topic": topic,
                    "depth": depth,
                    "model": model,
                    "text": content,
                    "responseId": response_id,
                }))
            }
            XaiNativeToolAction::MultiAgent => {
                let query = args
                    .get("query")
                    .or_else(|| args.get("topic"))
                    .or_else(|| args.get("prompt"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "multi_agent requires a non-empty 'query'.".to_string())?;
                let num_agents = if args
                    .get("num_agents")
                    .or_else(|| args.get("numAgents"))
                    .and_then(Value::as_u64)
                    == Some(16)
                {
                    16
                } else {
                    4
                };
                let effort = args
                    .get("reasoning_effort")
                    .and_then(Value::as_str)
                    .unwrap_or(if num_agents == 16 { "high" } else { "medium" });
                let model = if cred.is_oauth() {
                    let entitled = discover_xai_live_models_cached(cred.token()).await;
                    if let Some(found) = entitled
                        .iter()
                        .find(|m| m.to_ascii_lowercase().contains("multi-agent"))
                    {
                        found.clone()
                    } else if !entitled.is_empty() {
                        return Err(
                            "This xAI account's /models-v2 catalog does not include a multi-agent model. Use action='deep_research' with your active Grok model instead."
                                .to_string(),
                        );
                    } else {
                        DEFAULT_MULTI_AGENT_MODEL.to_string()
                    }
                } else {
                    DEFAULT_MULTI_AGENT_MODEL.to_string()
                };
                let prompt = format!(
                    "You are leading a team of {num_agents} researchers. Research thoroughly with citations: {query}"
                );
                let (content, _, response_id) = self
                    .post_xai_responses(
                        &cred,
                        json!({
                            "model": model,
                            "input": [{ "role": "user", "content": [{ "type": "input_text", "text": prompt }] }],
                            "reasoning": { "effort": effort },
                            "tools": [{ "type": "web_search" }, { "type": "x_search" }],
                        }),
                        cancel,
                    )
                    .await?;
                Ok(json!({
                    "action": "multi_agent",
                    "agentsUsed": if effort == "high" { 16 } else { 4 },
                    "model": model,
                    "text": content,
                    "responseId": response_id,
                }))
            }
            XaiNativeToolAction::GenerateText => {
                let prompt = args
                    .get("prompt")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "generate_text requires a non-empty 'prompt'.".to_string())?;
                let model = self.active_or_default_model(
                    active_model,
                    args.get("model").and_then(Value::as_str),
                );
                let input = if let Some(img_val) =
                    args.get("image_url").or_else(|| args.get("image"))
                {
                    let img_url = resolve_vision_image_url(cwd, img_val)?;
                    json!([{
                        "role": "user",
                        "content": [
                            { "type": "input_text", "text": prompt },
                            { "type": "input_image", "image_url": img_url, "detail": "high" }
                        ]
                    }])
                } else {
                    json!(prompt)
                };
                let mut body = json!({ "model": model, "input": input });
                let default_eff = if model.starts_with("grok-4.5")
                    || model.starts_with("grok-4.6")
                    || model.starts_with("grok-4.7")
                {
                    "high"
                } else {
                    "medium"
                };
                let effort = args
                    .get("reasoning_effort")
                    .and_then(Value::as_str)
                    .unwrap_or(default_eff);
                if effort != "none" && effort != "off" {
                    body["reasoning"] = json!({ "effort": effort });
                }
                if args.get("response_format").and_then(Value::as_str) == Some("json") {
                    body["text"] = json!({ "format": { "type": "json_object" } });
                }
                if let Some(prev) = args.get("previous_response_id").and_then(Value::as_str) {
                    body["previous_response_id"] = json!(prev);
                }
                let (content, reasoning, response_id) =
                    self.post_xai_responses(&cred, body, cancel).await?;
                Ok(json!({
                    "action": "generate_text",
                    "model": model,
                    "text": content,
                    "reasoning": reasoning,
                    "responseId": response_id,
                }))
            }
            XaiNativeToolAction::Critique => {
                let content_in = args
                    .get("content")
                    .or_else(|| args.get("prompt"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "critique requires non-empty 'content'.".to_string())?;
                let aspect = args
                    .get("aspect")
                    .and_then(Value::as_str)
                    .unwrap_or("overall quality and correctness");
                let tone = args
                    .get("tone")
                    .and_then(Value::as_str)
                    .unwrap_or("constructive");
                let model = self.active_or_default_model(
                    active_model,
                    args.get("model").and_then(Value::as_str),
                );
                let prompt = format!(
                    "Provide a {tone} critique focused on {aspect}.\n\nContent to critique:\n{content_in}\n\nStructure your response with:\n- Strengths\n- Weaknesses / Issues\n- Specific suggestions for improvement\n- Overall assessment (score 1-10)"
                );
                let (text, _, response_id) = self
                    .post_xai_responses(
                        &cred,
                        json!({
                            "model": model,
                            "input": [{ "role": "user", "content": [{ "type": "input_text", "text": prompt }] }],
                            "reasoning": { "effort": "high" },
                        }),
                        cancel,
                    )
                    .await?;
                Ok(json!({
                    "action": "critique",
                    "aspect": aspect,
                    "tone": tone,
                    "model": model,
                    "text": text,
                    "responseId": response_id,
                }))
            }
            XaiNativeToolAction::AnalyzeImage => {
                let raw_image = args
                    .get("image")
                    .or_else(|| args.get("image_url"))
                    .or_else(|| args.get("path"))
                    .ok_or_else(|| "analyze_image requires 'image' (workspace path, data URL, or HTTPS URL).".to_string())?;
                let image_url = resolve_vision_image_url(cwd, raw_image)?;
                let question = args
                    .get("question")
                    .or_else(|| args.get("prompt"))
                    .and_then(Value::as_str)
                    .unwrap_or("Describe this image in detail, including objects, text, layout, and notable details.");
                let model = self.active_or_default_model(
                    active_model,
                    args.get("model").and_then(Value::as_str),
                );
                let (text, _, response_id) = self
                    .post_xai_responses(
                        &cred,
                        json!({
                            "model": model,
                            "input": [{
                                "role": "user",
                                "content": [
                                    { "type": "input_image", "image_url": image_url, "detail": "high" },
                                    { "type": "input_text", "text": question }
                                ]
                            }],
                            "reasoning": { "effort": "medium" },
                        }),
                        cancel,
                    )
                    .await?;
                Ok(json!({
                    "action": "analyze_image",
                    "model": model,
                    "question": question,
                    "text": text,
                    "responseId": response_id,
                }))
            }
            XaiNativeToolAction::GenerateImage => execute_generate_image(cred.token(), args).await,
            XaiNativeToolAction::EditImage => execute_edit_image(cred.token(), cwd, args).await,
            XaiNativeToolAction::ImageToVideo => {
                execute_image_to_video(cred.token(), cwd, args, cancel).await
            }
            XaiNativeToolAction::TextToSpeech => {
                execute_text_to_speech(cred.token(), cwd, args).await
            }
            XaiNativeToolAction::TranscribeAudio => {
                execute_transcribe_audio(cred.token(), cwd, args).await
            }
            XaiNativeToolAction::Status => unreachable!(),
        }
    }
}

fn load_persisted_xai_api_key() -> Option<String> {
    if cfg!(test) && std::env::var("HEAV3NS_CONFIG_PATH").is_err() {
        return None;
    }
    let cfg_path = std::env::var("HEAV3NS_CONFIG_PATH")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .filter(|h| !h.trim().is_empty())
                .map(|h| std::path::PathBuf::from(h).join(".heav3ns").join("config.json"))
        })?;
    let raw = std::fs::read_to_string(cfg_path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let raw_key = val
        .pointer("/providerKeys/xai")
        .or_else(|| val.pointer("/provider_keys/xai"))
        .and_then(Value::as_str)
        .or_else(|| {
            let prov = val.get("provider").and_then(Value::as_str).unwrap_or("");
            if prov.eq_ignore_ascii_case("xai") || prov.eq_ignore_ascii_case("x-ai") {
                val.get("apiKey")
                    .or_else(|| val.get("api_key"))
                    .and_then(Value::as_str)
            } else {
                None
            }
        })?
        .trim();
    if raw_key.is_empty() {
        return None;
    }
    if let Some(slot) = raw_key.strip_prefix(VAULT_REF_PREFIX) {
        let vault = OsSecretVault::default();
        return vault
            .get_secret(slot.trim())
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty());
    }
    Some(raw_key.to_string())
}

fn resolve_vision_image_url(cwd: &Path, raw: &Value) -> Result<String, String> {
    if let Some(s) = raw.as_str() {
        let trimmed = s.trim();
        if is_safe_https_url(trimmed, 8192) {
            return Ok(trimmed.to_string());
        }
    }
    let (data_url, _) = load_verified_image_reference(cwd, raw)?;
    Ok(data_url)
}

impl IXaiNativeClient for XaiNativeClient {
    fn execute_action<'a>(
        &'a self,
        args: &'a Map<String, Value>,
        cwd: &'a Path,
        active_model: &'a str,
        cancel: Option<&'a CancellationToken>,
    ) -> AuthBoxFuture<'a, Result<Value, String>> {
        Box::pin(async move { self.run_action(args, cwd, active_model, cancel).await })
    }
}
