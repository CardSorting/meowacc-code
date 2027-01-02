// [LAYER: INFRASTRUCTURE]
use crate::domain::types::messages::Role;
use crate::domain::types::provider_registry::lookup_provider_descriptor;
use crate::domain::types::tick_result::ProviderRequest;
use crate::infrastructure::reasoning_shaper::{
    apply_chat_completions_reasoning_controls, apply_responses_reasoning_controls,
    is_gemini_thinking_capable, is_google_openai_compat_route, is_openai_reasoning_capable,
    scrub_openai_incompatible_temperature,
};
pub(crate) use crate::infrastructure::wire_dialects_anthropic::build_anthropic_messages_payload;
pub use crate::infrastructure::wire_dialects_anthropic::normalize_transcript_tool_continuity_cow;
#[cfg(test)]
pub(crate) use crate::infrastructure::wire_dialects_anthropic::normalize_transcript_tool_continuity;
use crate::plumbing::schema_and_sse::{
    sanitize_tool_schema, sanitize_tool_schema_for_gemini, sanitize_tool_schema_for_responses,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Enforces OpenAI's 64-char maximum `prompt_cache_key` length while preserving determinism
/// for long idempotent/per-job cache keys (e.g. `bot-desktop-automator-idem_<sha256>-<ws>`).
fn bound_prompt_cache_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() <= 64 {
        return trimmed.to_string();
    }
    let digest = Sha256::digest(trimmed.as_bytes());
    let mut hex = String::with_capacity(32);
    for b in &digest[..16] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    let prefix: String = trimmed.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(31).collect();
    format!("{prefix}-{hex}")
}

/// Builds an OpenAI Chat Completions (`/v1/chat/completions`) payload with schema sanitization
/// and provider-specific `max_completion_tokens` / `reasoning_effort` / `thinking` shaping.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn build_chat_completions_payload(provider_name: &str, req: &ProviderRequest) -> Value {
    let default_ep = lookup_provider_descriptor(provider_name)
        .map(|d| d.default_endpoint)
        .unwrap_or("");
    build_chat_completions_payload_with_endpoint(provider_name, default_ep, req)
}

pub(crate) fn build_chat_completions_payload_with_endpoint(
    provider_name: &str,
    endpoint: &str,
    req: &ProviderRequest,
) -> Value {
    let normalized_messages = normalize_transcript_tool_continuity_cow(&req.messages);
    let google_openai = is_google_openai_compat_route(provider_name, endpoint);
    let model_lower = req.model.to_ascii_lowercase();
    let prov_lower = provider_name.to_ascii_lowercase();
    let ep_low = endpoint.trim().to_ascii_lowercase();
    let is_official_openai_host =
        (prov_lower == "openai" && ep_low.is_empty()) || ep_low.contains("api.openai.com");
    // Preserve intra-turn `reasoning_content` on Assistant(tool_calls) for DeepSeek/Qwen/Kimi/GLM
    // and custom OpenAI-compatible reasoning servers (HyperFlare/vLLM/SGLang), cleared automatically
    // on the next User turn per DeepSeek's official multi-turn KV-caching specification.
    let preserve_intra_turn_reasoning = !google_openai
        && !is_official_openai_host
        && (model_lower.contains("deepseek")
            || model_lower.contains("qwen")
            || model_lower.contains("kimi")
            || model_lower.contains("glm")
            || prov_lower == "deepseek"
            || prov_lower == "custom"
            || prov_lower == "vllm"
            || prov_lower == "sglang"
            || prov_lower == "openai");
    let last_user_idx = normalized_messages
        .iter()
        .rposition(|m| m.role == Role::User)
        .unwrap_or(0);
    let openrouter_anthropic_cache = prov_lower == "openrouter"
        && (model_lower.starts_with("anthropic/") || model_lower.contains("claude"));
    let mut messages: Vec<Value> = normalized_messages
        .iter()
        .enumerate()
        .map(|(msg_idx, m)| {
            let mut obj = json!({ "role": m.role.as_str(), "content": m.content });
            if let Some(id) = &m.tool_call_id {
                obj["tool_call_id"] = Value::String(id.clone());
            }
            if let Some(name) = &m.name {
                obj["name"] = Value::String(name.clone());
            }
            if preserve_intra_turn_reasoning
                && m.role == Role::Assistant
                && msg_idx > last_user_idx
            {
                if let Some(rc) = m.reasoning_content.as_deref().filter(|s| !s.is_empty()) {
                    obj["reasoning_content"] = Value::String(rc.to_string());
                }
            }
            if let Some(calls) = m.tool_calls.as_ref().filter(|c| !c.is_empty()) {
                let wire_calls: Vec<Value> = calls
                    .iter()
                    .map(|tc| {
                        let mut tc_obj = json!({
                            "id": tc.id,
                            "type": tc.r#type,
                            "function": {
                                "name": tc.function.name,
                                "arguments": tc.function.arguments,
                            }
                        });
                        if google_openai {
                            if let Some(sig) =
                                tc.thought_signature.as_deref().filter(|s| !s.is_empty())
                            {
                                tc_obj["extra_content"] =
                                    json!({ "google": { "thought_signature": sig } });
                            }
                        }
                        tc_obj
                    })
                    .collect();
                obj["tool_calls"] = Value::Array(wire_calls);
            }
            obj
        })
        .collect();
    if openrouter_anthropic_cache && !messages.is_empty() {
        let mark_ephemeral = |msg: &mut Value| {
            if let Some(txt) = msg
                .get("content")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
            {
                msg["content"] = json!([{
                    "type": "text",
                    "text": txt,
                    "cache_control": { "type": "ephemeral" }
                }]);
            }
        };
        if messages[0].get("role").and_then(Value::as_str) == Some("system") {
            mark_ephemeral(&mut messages[0]);
        }
        let len = messages.len();
        if len > 1 {
            // Breakpoint 1: newest non-empty message (caches full history for next round).
            if let Some(tail_idx) = (1..len).rev().find(|&i| {
                messages[i]
                    .get("content")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty())
            }) {
                mark_ephemeral(&mut messages[tail_idx]);
                // Breakpoint 2: last non-empty user/tool message strictly before the latest
                // assistant message — lands on the EXACT prior round's cache write even under
                // multi-tool parallel rounds (where naive `len - 3` misses!).
                if let Some(last_asst_idx) = (1..tail_idx)
                    .rev()
                    .find(|&i| messages[i].get("role").and_then(Value::as_str) == Some("assistant"))
                {
                    if let Some(prev_anchor) = (1..last_asst_idx).rev().find(|&i| {
                        matches!(
                            messages[i].get("role").and_then(Value::as_str),
                            Some("user" | "tool")
                        ) && messages[i]
                            .get("content")
                            .and_then(Value::as_str)
                            .is_some_and(|s| !s.trim().is_empty())
                    }) {
                        mark_ephemeral(&mut messages[prev_anchor]);
                    }
                }
            }
        }
    }

    let is_xai = prov_lower == "xai" || prov_lower == "x-ai" || model_lower.starts_with("grok");
    let is_o_series = model_lower.starts_with("o1")
        || model_lower.starts_with("o3")
        || model_lower.starts_with("o4");
    let is_heav3ns_sol = model_lower == "sol"
        || model_lower.ends_with("-sol")
        || model_lower.starts_with("gpt-5")
        || model_lower.starts_with("gpt-6");
    let is_reasoning_or_modern = is_o_series
        || is_heav3ns_sol
        || model_lower.contains("terra")
        || model_lower.contains("luna")
        || model_lower.contains("astra");

    let mut payload = json!({ "model": req.model, "messages": messages });
    if is_official_openai_host
        && req
            .prompt_cache_key
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    {
        payload["prompt_cache_key"] = json!(bound_prompt_cache_key(req.prompt_cache_key.as_deref().unwrap_or("")));
    }

    if is_reasoning_or_modern {
        payload["max_completion_tokens"] = json!(req.max_tokens);
        if !is_o_series && !model_lower.contains("astra") {
            payload["temperature"] = json!(req.temperature);
        }
    } else {
        payload["max_tokens"] = json!(req.max_tokens);
        payload["temperature"] = json!(req.temperature);
    }

    if !req.tools.is_empty() {
        let sanitized_tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                let mut cloned = t.clone();
                if let Some(params) = cloned
                    .get_mut("function")
                    .and_then(|f| f.get_mut("parameters"))
                {
                    if is_xai {
                        sanitize_tool_schema_for_responses(params);
                    } else {
                        sanitize_tool_schema(params);
                    }
                }
                cloned
            })
            .collect();
        payload["tools"] = Value::Array(sanitized_tools);
        payload["tool_choice"] = Value::String("auto".to_string());
    }

    apply_chat_completions_reasoning_controls(
        &mut payload,
        provider_name,
        endpoint,
        &req.model,
        req.reasoning_effort.as_deref(),
        !req.tools.is_empty(),
    );
    scrub_openai_incompatible_temperature(&mut payload, provider_name, endpoint, &req.model);

    payload
}

/// Builds a native OpenAI Responses API (`/v1/responses`) payload (`openai-codex`, `concentrate`).
pub(crate) fn build_openai_responses_payload(provider_name: &str, req: &ProviderRequest) -> Value {
    let normalized_messages = normalize_transcript_tool_continuity_cow(&req.messages);
    let mut leading_system = Vec::new();
    let mut input: Vec<Value> = Vec::new();
    let mut conversation_started = false;

    for m in normalized_messages.iter() {
        match m.role {
            Role::System => {
                if m.content.trim().is_empty() {
                    continue;
                }
                if !conversation_started {
                    leading_system.push(m.content.clone());
                } else {
                    input.push(json!({
                        "type": "message",
                        "role": "user",
                        "content": [{ "type": "input_text", "text": format!("<system_note>\n{}\n</system_note>", m.content) }]
                    }));
                }
            }
            Role::User => {
                conversation_started = true;
                input.push(json!({
                    "type": "message",
                    "role": "user",
                    "content": [{ "type": "input_text", "text": m.content }]
                }));
            }
            Role::Assistant => {
                conversation_started = true;
                if !m.content.trim().is_empty() {
                    input.push(json!({
                        "type": "message",
                        "role": "assistant",
                        "content": [{ "type": "output_text", "text": m.content }]
                    }));
                }
                if let Some(calls) = &m.tool_calls {
                    for tc in calls {
                        input.push(json!({
                            "type": "function_call",
                            "call_id": tc.id,
                            "name": tc.function.name,
                            "arguments": tc.function.arguments
                        }));
                    }
                }
            }
            Role::Tool => {
                conversation_started = true;
                input.push(json!({
                    "type": "function_call_output",
                    "call_id": m.tool_call_id.clone().unwrap_or_else(|| "call_1".to_string()),
                    "output": m.content
                }));
            }
        }
    }

    let instructions = if leading_system.is_empty() {
        "You are HEAV3NS-MICRO, a sovereign software engineering agent.".to_string()
    } else {
        leading_system.join("\n\n")
    };

    let profile = lookup_provider_descriptor(provider_name)
        .and_then(|d| d.responses_profile)
        .unwrap_or("standard");

    let mut payload = json!({
        "model": req.model, "store": false, "instructions": instructions,
        "input": input, "max_output_tokens": req.max_tokens,
    });
    if let Some(k) = req
        .prompt_cache_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload["prompt_cache_key"] = Value::String(bound_prompt_cache_key(k));
    }
    if profile != "codex"
        && profile != "xai_oauth"
        && !is_openai_reasoning_capable(&req.model.trim().to_ascii_lowercase())
    {
        payload["temperature"] = json!(req.temperature);
    }
    if profile == "xai_oauth" {
        payload["include"] = json!(["reasoning.encrypted_content"]);
    }

    let tools: Vec<Value> = req
        .tools
        .iter()
        .filter_map(|t| {
            let f = t.get("function")?;
            let name = f.get("name")?.as_str()?;
            let mut params = f
                .get("parameters")
                .cloned()
                .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
            sanitize_tool_schema_for_responses(&mut params);
            Some(json!({
                "type": "function",
                "name": name,
                "description": f.get("description").and_then(Value::as_str).unwrap_or(""),
                "parameters": params
            }))
        })
        .collect();
    if !tools.is_empty() {
        payload["tools"] = Value::Array(tools);
        payload["tool_choice"] = json!("auto");
        payload["parallel_tool_calls"] = json!(true);
    }

    apply_responses_reasoning_controls(
        &mut payload,
        provider_name,
        &req.model,
        req.reasoning_effort.as_deref(),
    );

    payload
}

/// Builds a Google Gemini (`:generateContent`) payload with sanitized schemas, `thoughtSignature`
/// preservation, in-place mid-transcript `<system_note>` positioning, and `thinkingConfig`.
pub(crate) fn build_google_gemini_payload(req: &ProviderRequest) -> Value {
    let normalized_messages = normalize_transcript_tool_continuity_cow(&req.messages);
    let mut system_parts = Vec::new();
    let mut contents: Vec<Value> = Vec::new();
    let mut conversation_started = false;
    let push_gemini_parts = |contents: &mut Vec<Value>, role: &str, mut parts: Vec<Value>| {
        if parts.is_empty() {
            return;
        }
        if let Some(last) = contents
            .last_mut()
            .filter(|v| v.get("role").and_then(Value::as_str) == Some(role))
        {
            if let Some(arr) = last.get_mut("parts").and_then(Value::as_array_mut) {
                arr.append(&mut parts);
                return;
            }
        }
        contents.push(json!({ "role": role, "parts": parts }));
    };

    for m in normalized_messages.iter() {
        match m.role {
            Role::System if !m.content.trim().is_empty() => {
                if !conversation_started {
                    system_parts.push(json!({ "text": m.content }));
                } else {
                    push_gemini_parts(
                        &mut contents,
                        "user",
                        vec![
                            json!({ "text": format!("<system_note>\n{}\n</system_note>", m.content) }),
                        ],
                    );
                }
            }
            Role::User => {
                conversation_started = true;
                push_gemini_parts(&mut contents, "user", vec![json!({ "text": m.content })]);
            }
            Role::Assistant => {
                conversation_started = true;
                if contents.is_empty() {
                    push_gemini_parts(
                        &mut contents,
                        "user",
                        vec![json!({ "text": "[resumed session context]" })],
                    );
                }
                let mut parts = Vec::new();
                if !m.content.is_empty() {
                    parts.push(json!({ "text": m.content }));
                }
                if let Some(calls) = &m.tool_calls {
                    for tc in calls {
                        let parsed = serde_json::from_str::<Value>(&tc.function.arguments)
                            .unwrap_or_else(|_| json!({}));
                        let args = if parsed.is_object() {
                            parsed
                        } else {
                            json!({})
                        };
                        let mut fc_part =
                            json!({ "functionCall": { "name": tc.function.name, "args": args } });
                        if let Some(sig) = tc.thought_signature.as_deref().filter(|s| !s.is_empty())
                        {
                            fc_part["thoughtSignature"] = Value::String(sig.to_string());
                        }
                        parts.push(fc_part);
                    }
                }
                push_gemini_parts(&mut contents, "model", parts);
            }
            Role::Tool => {
                conversation_started = true;
                let fr_part = json!({
                    "functionResponse": {
                        "name": m.name.clone().unwrap_or_else(|| "tool".to_string()),
                        "response": { "result": m.content }
                    }
                });
                push_gemini_parts(&mut contents, "user", vec![fr_part]);
            }
            _ => {}
        }
    }

    let decls: Vec<Value> = req
        .tools
        .iter()
        .filter_map(|t| {
            let mut f = t.get("function")?.clone();
            if let Some(params) = f.get_mut("parameters") {
                sanitize_tool_schema_for_gemini(params);
            }
            Some(f)
        })
        .collect();

    let mut gen_cfg = json!({
        "maxOutputTokens": req.max_tokens,
        "temperature": req.temperature
    });
    if let Some(raw_eff) = req
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let eff = raw_eff.to_ascii_lowercase();
        let model_low = req.model.to_ascii_lowercase();
        if !is_gemini_thinking_capable(&model_low) {
        } else if matches!(eff.as_str(), "off" | "none" | "disabled") {
            if !model_low.contains("2.5-pro")
                && !model_low.starts_with("gemini-3")
                && !model_low.starts_with("gemini-4")
            {
                gen_cfg["thinkingConfig"] = json!({ "thinkingBudget": 0 });
            }
        } else {
            let level = match eff.as_str() {
                "low" | "minimal" => "LOW",
                "medium" | "med" => "MEDIUM",
                _ => "HIGH",
            };
            gen_cfg["thinkingConfig"] = json!({ "thinkingLevel": level });
        }
    }

    let mut payload = json!({
        "contents": contents,
        "generationConfig": gen_cfg
    });
    if !system_parts.is_empty() {
        payload["systemInstruction"] = json!({ "parts": system_parts });
    }
    if !decls.is_empty() {
        payload["tools"] = json!([{ "functionDeclarations": decls }]);
    }
    payload
}

#[cfg(test)]
mod kv_and_reasoning_continuity_tests {
    use super::*;
    use crate::domain::types::messages::{SessionMessage, ToolCall, ToolCallFunction};
    use crate::infrastructure::sse_and_response_parsers::IncrementalSseAggregator;

    #[test]
    fn chat_completions_preserves_intra_turn_reasoning_and_forwards_custom_endpoint_effort() {
        let mut prior_asst = SessionMessage::new(Role::Assistant, "Old reply");
        prior_asst.reasoning_content = Some("Old turn thought (must be cleared)".into());

        let mut active_asst = SessionMessage::new(Role::Assistant, "");
        active_asst.reasoning_content = Some("Check burst_cap and ttl<=0 edge cases".into());
        active_asst.tool_calls = Some(vec![ToolCall {
            id: "call_1".into(),
            r#type: "function".into(),
            function: ToolCallFunction {
                name: "view_file".into(),
                arguments: r#"{"path":"cache.py"}"#.into(),
            },
            thought_signature: None,
        }]);

        let req = ProviderRequest {
            model: "DeepSeek-V4.1-Flash-1214".into(),
            messages: vec![
                SessionMessage::new(Role::System, "Sys"),
                SessionMessage::new(Role::User, "Turn 1"),
                prior_asst,
                SessionMessage::new(Role::User, "Turn 2"),
                active_asst,
                SessionMessage::tool_result("call_1", "view_file", r#"{"content":"x=1"}"#),
            ],
            tools: vec![],
            max_tokens: 4096,
            temperature: 0.0,
            reasoning_effort: Some("low".into()),
            prompt_cache_key: Some("sess-123".into()),
        };

        // Custom OpenAI-compatible HyperFlare/Modal endpoint: forwards reasoning_effort AND
        // preserves intra-turn reasoning_content while clearing prior-turn reasoning_content!
        let custom_payload = build_chat_completions_payload_with_endpoint(
            "openai",
            "http://127.0.0.1:8000/v1",
            &req,
        );
        assert_eq!(custom_payload["reasoning_effort"], json!("low"));
        let msgs = custom_payload["messages"].as_array().unwrap();
        assert!(
            msgs[2].get("reasoning_content").is_none(),
            "prior user turn reasoning_content must be cleared"
        );
        assert_eq!(
            msgs[4]["reasoning_content"],
            json!("Check burst_cap and ttl<=0 edge cases"),
            "active intra-turn assistant tool call must preserve reasoning_content"
        );

        // Official api.openai.com host: NEVER sends non-standard reasoning_content field!
        let oai_payload = build_chat_completions_payload_with_endpoint(
            "openai",
            "https://api.openai.com/v1",
            &req,
        );
        assert!(oai_payload["messages"][4].get("reasoning_content").is_none());
    }

    #[test]
    fn fast_delta_sse_captures_reasoning_content_and_advances_semantic_progress() {
        let mut agg = IncrementalSseAggregator::new("openai", |_| None, 1024 * 1024);
        let sig0 = agg.semantic_progress_signature();
        let sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Step 1: inspect \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"boundary ttl=0\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"view_file\",\"arguments\":\"{\\\"path\\\":\\\"a.py\\\"}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        agg.push_bytes(sse.as_bytes()).unwrap();
        let sig1 = agg.semantic_progress_signature();
        assert!(
            sig1.1 > sig0.1,
            "reasoning_content chunks must advance semantic_progress_signature to prevent false idle timeouts"
        );
        let resp = agg.finish().unwrap();
        assert_eq!(
            resp.reasoning_content.as_deref(),
            Some("Step 1: inspect boundary ttl=0")
        );
        assert_eq!(resp.tool_calls.len(), 1);
        assert_eq!(resp.tool_calls[0].function.name, "view_file");
    }
}
