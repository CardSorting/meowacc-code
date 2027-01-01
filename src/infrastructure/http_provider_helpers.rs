// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::ProgressCallback;
use crate::domain::types::messages::{ToolCall, ToolCallFunction};
use crate::domain::types::progress::{
    EngineProgressEvent, EngineProgressMetadata, EngineProgressPhase, EngineProgressStatus,
};
use crate::domain::types::tick_result::{
    finalize_provider_response, ProviderError, ProviderResponse, ProviderTokenUsage,
};
use crate::infrastructure::probe_cache::{shared_probe_cache_hub, shared_probe_http_client};
use crate::infrastructure::sse_and_response_parsers::{
    classify_stream_or_response_error, parse_multidialect_sse_stream, IncrementalSseAggregator,
};
use crate::plumbing::hash_and_math::{fnv1a_32, now_ms};
use serde_json::Value;
use std::time::{Duration, Instant};

const MAX_DISCOVERY_BODY_BYTES: usize = 2 * 1024 * 1024;
const OLLAMA_POSITIVE_TTL_MS: u64 = 5_000;
const OLLAMA_NEGATIVE_TTL_MS: u64 = 10_000;
const GATEWAY_POSITIVE_TTL_MS: u64 = 15_000;
const GATEWAY_NEGATIVE_TTL_MS: u64 = 10_000;

pub(crate) async fn read_bounded_response_text(resp: reqwest::Response, max_bytes: usize) -> Result<String, ProviderError> {
    read_bounded_response_text_with_progress(resp, max_bytes, None, None).await
}

pub(crate) async fn read_bounded_response_text_with_progress(
    mut resp: reqwest::Response, max_bytes: usize, on_progress: Option<&ProgressCallback>, req_sent_at: Option<Instant>,
) -> Result<String, ProviderError> {
    let (mut buf, started, mut seq, mut last_hb) = (Vec::new(), req_sent_at.unwrap_or_else(Instant::now), 1u64, Instant::now());
    loop {
        let chunk_deadline = Instant::now() + Duration::from_millis(35_000);
        let mut chunk_fut = Box::pin(resp.chunk());
        let next_chunk = loop {
            let rem = chunk_deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() { return Err(ProviderError::Timeout); }
            tokio::select! {
                biased;
                res = &mut chunk_fut => break res.map_err(|e| ProviderError::Transport(e.without_url().to_string()))?,
                _ = tokio::time::sleep(rem.min(Duration::from_secs(4))) => {
                    if Instant::now() >= chunk_deadline { return Err(ProviderError::Timeout); }
                    if on_progress.is_some() {
                        seq = seq.saturating_add(1);
                        emit_stream_progress(on_progress, EngineProgressPhase::Thinking, format!("Receiving model response ({}, {}s)…", format_stream_bytes(buf.len()), started.elapsed().as_secs()), None, seq);
                        last_hb = Instant::now();
                    }
                }
            }
        };
        let Some(chunk) = next_chunk else { break; };
        if buf.len().saturating_add(chunk.len()) > max_bytes { return Err(ProviderError::Transport(format!("HTTP response body exceeded {max_bytes}-byte safety cap"))); }
        buf.extend_from_slice(&chunk);
        if on_progress.is_some() && last_hb.elapsed() >= Duration::from_secs(1) {
            seq = seq.saturating_add(1);
            emit_stream_progress(on_progress, EngineProgressPhase::Responding, format!("Receiving model response ({}, {}s)…", format_stream_bytes(buf.len()), started.elapsed().as_secs()), None, seq);
            last_hb = Instant::now();
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Fast non-blocking probe (`150ms` timeout) returning all local Ollama model tags.
/// Uses positive (`5s`) + negative (`10s`) TTL caching and single-flight coalescing so
/// routine `models.list`/`models.select` calls never stall `150ms` when Ollama is offline.
pub async fn probe_local_ollama_models() -> Vec<String> {
    probe_local_ollama_models_with_refresh(false).await
}

/// Local Ollama model probe with explicit `force_refresh` fail-open bypass.
pub async fn probe_local_ollama_models_with_refresh(force_refresh: bool) -> Vec<String> {
    probe_ollama_tags_url_cached("http://127.0.0.1:11434/api/tags", 150, force_refresh).await
}

/// Cached + single-flight coalesced Ollama `/api/tags` probe against an explicit URL.
pub async fn probe_ollama_tags_url_cached(
    tags_url: &str,
    timeout_ms: u64,
    force_refresh: bool,
) -> Vec<String> {
    if crate::plumbing::egress_guard::enforce_local_only_egress(tags_url).is_err()
        || crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf_imds_only(tags_url).is_err()
    {
        return Vec::new();
    }
    let key = format!("ollama:{tags_url}");
    let url = tags_url.to_string();
    shared_probe_cache_hub()
        .get_or_probe(
            key,
            OLLAMA_POSITIVE_TTL_MS,
            OLLAMA_NEGATIVE_TTL_MS,
            force_refresh,
            || async move {
                let client = shared_probe_http_client();
                let Ok(resp) = client
                    .get(&url)
                    .timeout(Duration::from_millis(timeout_ms.clamp(50, 5_000)))
                    .send()
                    .await
                else {
                    return Vec::new();
                };
                if !resp.status().is_success() {
                    return Vec::new();
                }
                let Ok(raw) = read_bounded_response_text(resp, MAX_DISCOVERY_BODY_BYTES).await
                else {
                    return Vec::new();
                };
                let Ok(body) = serde_json::from_str::<Value>(&raw) else {
                    return Vec::new();
                };
                body.get("models")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|m| m.get("name").and_then(Value::as_str).map(String::from))
                            .collect()
                    })
                    .unwrap_or_default()
            },
        )
        .await
}

/// Fast non-blocking probe (`150ms` timeout) for the primary local Ollama chat model.
pub async fn probe_local_ollama_model() -> Option<String> {
    probe_local_ollama_models().await.into_iter().next()
}

/// Bounded live `GET /models` discovery probe for OpenAI-compatible gateways (vLLM, LM Studio, Groq, Mistral, etc.).
pub async fn probe_openai_compatible_models(
    endpoint: &str,
    api_key: Option<&str>,
    timeout_ms: u64,
) -> Vec<String> {
    probe_openai_compatible_models_with_refresh(endpoint, api_key, timeout_ms, false).await
}

/// Cached + single-flight coalesced `GET /models` probe with explicit `force_refresh` fail-open bypass.
pub async fn probe_openai_compatible_models_with_refresh(
    endpoint: &str,
    api_key: Option<&str>,
    timeout_ms: u64,
    force_refresh: bool,
) -> Vec<String> {
    let base = endpoint.trim_end_matches('/');
    let url = if base.ends_with("/models") {
        base.to_string()
    } else {
        format!("{base}/models")
    };
    let has_key = api_key.is_some_and(|s| !s.trim().is_empty());
    if crate::plumbing::egress_guard::enforce_local_only_egress(&url).is_err()
        || crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf_imds_only(&url).is_err()
    {
        return Vec::new();
    }
    if has_key && is_non_loopback_cleartext_http(endpoint) {
        return Vec::new();
    }
    let key_fp = api_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|k| fnv1a_32(k.as_bytes()))
        .unwrap_or(0);
    let cache_key = format!("oai_models:{url}:{key_fp:08x}");
    let key_owned = api_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    shared_probe_cache_hub()
        .get_or_probe(
            cache_key,
            GATEWAY_POSITIVE_TTL_MS,
            GATEWAY_NEGATIVE_TTL_MS,
            force_refresh,
            || async move {
                let client = shared_probe_http_client();
                let mut req = client
                    .get(&url)
                    .timeout(Duration::from_millis(timeout_ms.clamp(100, 5_000)));
                if let Some(ref k) = key_owned {
                    req = req.bearer_auth(k);
                }
                let Ok(resp) = req.send().await else {
                    return Vec::new();
                };
                if !resp.status().is_success() {
                    return Vec::new();
                }
                let Ok(raw) = read_bounded_response_text(resp, MAX_DISCOVERY_BODY_BYTES).await
                else {
                    return Vec::new();
                };
                let Ok(body) = serde_json::from_str::<Value>(&raw) else {
                    return Vec::new();
                };
                body.get("data")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|m| m.get("id").and_then(Value::as_str).map(String::from))
                            .take(64)
                            .collect()
                    })
                    .unwrap_or_default()
            },
        )
        .await
}

/// Parses SSE streams across OpenAI Chat, OpenAI Responses, Anthropic Messages, and Gemini dialects.
pub fn parse_sse_stream(
    raw_sse: &str,
    provider_label: &str,
) -> Result<ProviderResponse, ProviderError> {
    parse_multidialect_sse_stream(raw_sse, provider_label, extract_openai_usage)
}

pub(crate) fn extract_openai_usage(body: &Value) -> Option<ProviderTokenUsage> {
    let u = body.get("usage")?;
    let prompt_tokens = u
        .get("prompt_tokens")
        .or_else(|| u.get("input_tokens"))
        .and_then(Value::as_u64)? as usize;
    let completion_tokens = u
        .get("completion_tokens")
        .or_else(|| u.get("output_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let cached_prompt_tokens = u
        .get("prompt_tokens_details")
        .and_then(|d| d.get("cached_tokens"))
        .or_else(|| {
            u.get("input_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
        })
        .or_else(|| u.get("prompt_cache_hit_tokens"))
        .or_else(|| u.get("cache_read_input_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let reasoning_tokens = u
        .get("completion_tokens_details")
        .and_then(|d| d.get("reasoning_tokens"))
        .or_else(|| {
            u.get("output_tokens_details")
                .and_then(|d| d.get("reasoning_tokens"))
        })
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let cache_creation_tokens = u
        .get("cache_creation_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let clamped_cached = cached_prompt_tokens.min(prompt_tokens);
    let clamped_cc = cache_creation_tokens.min(prompt_tokens.saturating_sub(clamped_cached));
    let cache_creation_1h_tokens =
        crate::infrastructure::response_json_parsers::extract_anthropic_cache_1h_tokens(u)
            .min(clamped_cc);
    Some(ProviderTokenUsage {
        prompt_tokens,
        completion_tokens,
        cached_prompt_tokens: clamped_cached,
        reasoning_tokens,
        cache_creation_tokens: clamped_cc,
        cache_creation_1h_tokens,
        provider_reported_cost_usd:
            crate::infrastructure::response_json_parsers::extract_provider_reported_cost(u),
        accumulated_round_cost_usd: None,
        is_exact: true,
    })
}

pub(crate) fn parse_retry_after_header(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    if let Some(ms_val) = headers.get("retry-after-ms").and_then(|v| v.to_str().ok()) {
        if let Ok(ms) = ms_val.trim().parse::<u64>() {
            return Some(ms);
        }
    }
    if let Some(sec_val) = headers.get("retry-after").and_then(|v| v.to_str().ok()) {
        if let Ok(secs) = sec_val.trim().parse::<f64>() {
            if secs.is_finite() && secs >= 0.0 {
                return Some((secs * 1000.0) as u64);
            }
        }
    }
    None
}

pub(crate) fn is_event_stream_content_type(content_type: Option<&str>) -> bool {
    content_type.is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"))
}

pub(crate) fn looks_like_sse(text: &str, content_type: Option<&str>) -> bool {
    if is_event_stream_content_type(content_type) {
        return true;
    }
    let trimmed = text.trim_start();
    trimmed.starts_with("data:")
        || trimmed.starts_with("event:")
        || (trimmed.starts_with(':')
            && (trimmed.contains("\ndata:") || trimmed.contains("\nevent:")))
}

pub(crate) fn is_non_loopback_cleartext_http(endpoint: &str) -> bool {
    let low = endpoint.trim().to_ascii_lowercase();
    let Some(rest) = low.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    let host = if host_port.starts_with('[') {
        host_port
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    !matches!(host, "localhost" | "127.0.0.1" | "::1")
}

pub(crate) fn emit_stream_progress(
    on_progress: Option<&ProgressCallback>,
    phase: EngineProgressPhase,
    message: String,
    detail: Option<String>,
    sequence: u64,
) {
    let Some(cb) = on_progress else { return };
    let activity_id = match phase {
        EngineProgressPhase::Thinking => "llm-stream-thinking",
        EngineProgressPhase::Connecting => "llm-stream-connecting",
        _ => "llm-stream-responding",
    };
    let preview_text = detail.clone();
    cb(EngineProgressEvent {
        activity_id: activity_id.to_string(),
        phase,
        status: EngineProgressStatus::InProgress,
        message,
        detail,
        timestamp: now_ms(),
        elapsed_ms: None,
        sequence,
        metadata: Some(EngineProgressMetadata {
            source: Some("provider".to_string()),
            scope: Some("turn".to_string()),
            attempt: None,
            item_type: Some("llm".to_string()),
            completed_steps: None,
            total_steps: None,
            preview_kind: preview_text.as_ref().map(|_| "message".to_string()),
            preview_text,
            ..Default::default()
        }),
    });
}

pub(crate) fn emit_stream_diff_progress(
    on_progress: Option<&ProgressCallback>,
    file_path: Option<String>,
    diff_text: String,
    sequence: u64,
) {
    let Some(cb) = on_progress else { return };
    let label = file_path
        .clone()
        .unwrap_or_else(|| "Workspace edit".to_string());
    cb(EngineProgressEvent {
        activity_id: "llm-stream-diff".to_string(),
        phase: EngineProgressPhase::Responding,
        status: EngineProgressStatus::InProgress,
        message: format!("Streaming diff · {label}"),
        detail: Some(format!("Live edit in progress for {label}")),
        timestamp: now_ms(),
        elapsed_ms: None,
        sequence,
        metadata: Some(EngineProgressMetadata {
            source: Some("provider".to_string()),
            scope: Some("turn".to_string()),
            attempt: None,
            item_type: Some("tool".to_string()),
            files: file_path.map(|p| vec![p]),
            preview_kind: Some("diff".to_string()),
            preview_text: Some(diff_text),
            ..Default::default()
        }),
    });
}

pub(crate) fn format_stream_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format!("{} KB", (bytes + 512) / 1024)
    }
}

pub(crate) async fn stream_incremental_sse_response(
    mut resp: reqwest::Response,
    provider_label: &str,
    max_bytes: usize,
    on_progress: Option<&ProgressCallback>,
    req_sent_at: Instant,
    network_rtt_ms: u64,
    chunk_idle_timeout_ms: u64,
) -> Result<ProviderResponse, ProviderError> {
    let mut agg = IncrementalSseAggregator::new(provider_label, extract_openai_usage, max_bytes);
    let mut seq: u64 = 1;
    let mut bytes_received: usize = 0;
    let mut first_token_at: Option<Instant> = None;
    let mut last_emit = on_progress.map(|_| Instant::now());
    let mut last_semantic_progress = Instant::now();
    let mut last_semantic_sig: (usize, usize, usize, usize) = (0, 0, 0, 0);
    if on_progress.is_some() {
        emit_stream_progress(
            on_progress,
            EngineProgressPhase::Thinking,
            "Thinking…".to_string(),
            Some("Model stream opened".to_string()),
            seq,
        );
    }
    let idle_ms = chunk_idle_timeout_ms.clamp(1_000, 45_000);
    let no_progress_ms = idle_ms.saturating_mul(2).clamp(idle_ms, 60_000);
    const SSE_THINKING_HEARTBEAT_SECS: u64 = 5;
    loop {
        let chunk_wait_start = Instant::now();
        let chunk_deadline = chunk_wait_start + Duration::from_millis(idle_ms);
        let semantic_deadline = last_semantic_progress + Duration::from_millis(no_progress_ms);
        let eff_deadline = chunk_deadline.min(semantic_deadline);
        let mut chunk_fut = Box::pin(resp.chunk());
        let next_chunk = loop {
            let remaining = eff_deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(ProviderError::Timeout);
            }
            let tick = remaining.min(Duration::from_secs(SSE_THINKING_HEARTBEAT_SECS));
            tokio::select! {
                biased;
                res = &mut chunk_fut => break res.map_err(|e| ProviderError::Transport(e.without_url().to_string()))?,
                _ = tokio::time::sleep(tick) => {
                    if Instant::now() >= eff_deadline {
                        return Err(ProviderError::Timeout);
                    }
                    if on_progress.is_some() {
                        seq = seq.saturating_add(1);
                        let wait_s = chunk_wait_start.elapsed().as_secs();
                        let total_s = req_sent_at.elapsed().as_secs();
                        emit_stream_progress(
                            on_progress,
                            EngineProgressPhase::Thinking,
                            format!("Model thinking ({total_s}s elapsed, {wait_s}s since last chunk)…"),
                            Some(format!("Received {} so far", format_stream_bytes(bytes_received))),
                            seq,
                        );
                    }
                }
            }
        };
        let Some(chunk) = next_chunk else {
            break;
        };
        bytes_received = bytes_received.saturating_add(chunk.len());
        agg.push_bytes(&chunk)?;
        let cur_sig = agg.semantic_progress_signature();
        let has_any_semantic = cur_sig != (0, 0, 0, 0);
        if cur_sig != last_semantic_sig || (first_token_at.is_none() && has_any_semantic) {
            last_semantic_sig = cur_sig;
            last_semantic_progress = Instant::now();
            if first_token_at.is_none() && has_any_semantic {
                first_token_at = Some(Instant::now());
            }
        } else if last_semantic_progress.elapsed() >= Duration::from_millis(no_progress_ms) {
            return Err(ProviderError::Timeout);
        }
        if let Some(prev) = last_emit {
            let (text_preview, tool_name, tool_bytes) = agg.stream_snapshot();
            let first_content = seq == 1 && (text_preview.is_some() || tool_name.is_some());
            if first_content || prev.elapsed() >= Duration::from_millis(120) {
                seq = seq.saturating_add(1);
                let (msg, detail) = if let Some(ref tname) = tool_name {
                    (
                        format!("Drafting {tname} ({})…", format_stream_bytes(tool_bytes)),
                        text_preview.or_else(|| Some(format!("Streaming arguments for {tname}…"))),
                    )
                } else {
                    (
                        format!(
                            "Receiving model response ({})…",
                            format_stream_bytes(bytes_received)
                        ),
                        text_preview,
                    )
                };
                emit_stream_progress(
                    on_progress,
                    EngineProgressPhase::Responding,
                    msg,
                    detail,
                    seq,
                );
                if let Some((file_path, diff_text)) = agg.stream_diff_preview() {
                    seq = seq.saturating_add(1);
                    emit_stream_diff_progress(on_progress, file_path, diff_text, seq);
                }
                last_emit = Some(Instant::now());
            }
        }
    }
    let finished_at = Instant::now();
    let mut parsed = agg.finish()?;
    let total_ms = finished_at.duration_since(req_sent_at).as_millis() as u64;
    let ttft_ms = first_token_at
        .map(|t| t.duration_since(req_sent_at).as_millis() as u64)
        .unwrap_or(total_ms)
        .min(total_ms);
    parsed.ttft_ms = Some(ttft_ms);
    parsed.provider_stream_ms = Some(total_ms.saturating_sub(ttft_ms));
    parsed.network_rtt_ms = Some(network_rtt_ms.min(total_ms));
    parsed.streaming = Some(true);
    Ok(parsed)
}

pub(crate) fn parse_openai_response(body: &Value) -> Result<ProviderResponse, ProviderError> {
    if let Some(err) = classify_stream_or_response_error(body, "", &body.to_string()) {
        return Err(err);
    }
    let choice = body
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| {
            ProviderError::Transport("Missing choices[0] in OpenAI response".to_string())
        })?;
    let msg = choice.get("message").unwrap_or(choice);
    let content = msg
        .get("content")
        .and_then(|c| c.as_str())
        .map(String::from);
    let mut tool_calls = Vec::new();
    if let Some(raw_calls) = msg.get("tool_calls").and_then(|tc| tc.as_array()) {
        for (idx, tc) in raw_calls.iter().enumerate() {
            let id = tc
                .get("id")
                .and_then(|v| v.as_str())
                .map(String::from)
                .unwrap_or_else(|| format!("call_{}", idx + 1));
            if let Some(func) = tc.get("function") {
                let name = func
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let raw_args = match func.get("arguments") {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) => other.to_string(),
                    None => "{}".to_string(),
                };
                let sig = tc
                    .pointer("/extra_content/google/thought_signature")
                    .or_else(|| tc.pointer("/extra_content/google/thoughtSignature"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                if !name.is_empty() {
                    tool_calls.push(ToolCall {
                        id,
                        r#type: "function".to_string(),
                        function: ToolCallFunction {
                            name,
                            arguments: raw_args,
                        },
                        thought_signature: sig,
                    });
                }
            }
        }
    }
    let mut resp = finalize_provider_response(content, tool_calls, "openai");
    resp.reasoning_content = msg.get("reasoning_content").or_else(|| msg.get("reasoning")).and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
    resp.finish_reason = choice.get("finish_reason").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
    resp.reasoning_only_fallback = resp.content.is_none() && resp.tool_calls.is_empty() && resp.reasoning_content.is_some();
    resp.usage = extract_openai_usage(body);
    Ok(resp)
}

pub(crate) fn parse_anthropic_response(body: &Value) -> Result<ProviderResponse, ProviderError> {
    if let Some(err) = classify_stream_or_response_error(body, "", &body.to_string()) {
        return Err(err);
    }
    let blocks = body
        .get("content")
        .and_then(|c| c.as_array())
        .ok_or_else(|| {
            ProviderError::Transport("Missing content array in Anthropic response".to_string())
        })?;
    let mut text_parts = Vec::new();
    let mut tool_calls = Vec::new();
    for (idx, block) in blocks.iter().enumerate() {
        match block.get("type").and_then(|t| t.as_str()) {
            Some("text") => {
                if let Some(t) = block
                    .get("text")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    text_parts.push(t.to_string());
                }
            }
            Some("tool_use") => {
                let id = block
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| format!("toolu_{}", idx + 1));
                let name = block
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let input = block
                    .get("input")
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "{}".to_string());
                if !name.is_empty() {
                    tool_calls.push(ToolCall {
                        id,
                        r#type: "function".to_string(),
                        function: ToolCallFunction {
                            name,
                            arguments: input,
                        },
                        thought_signature: None,
                    });
                }
            }
            _ => {}
        }
    }
    let mut resp = finalize_provider_response(Some(text_parts.join("\n")), tool_calls, "anthropic");
    if let Some(u) = body.get("usage") {
        let uncached = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0) as usize;
        let cache_read = u
            .get("cache_read_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let cache_create = u
            .get("cache_creation_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let cache_create_1h =
            crate::infrastructure::response_json_parsers::extract_anthropic_cache_1h_tokens(u)
                .min(cache_create);
        let out_tok = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0) as usize;
        let total_prompt = uncached
            .saturating_add(cache_read)
            .saturating_add(cache_create);
        resp.usage = Some(ProviderTokenUsage {
            prompt_tokens: total_prompt,
            completion_tokens: out_tok,
            cached_prompt_tokens: cache_read.min(total_prompt),
            reasoning_tokens: 0,
            cache_creation_tokens: cache_create,
            cache_creation_1h_tokens: cache_create_1h,
            provider_reported_cost_usd:
                crate::infrastructure::response_json_parsers::extract_provider_reported_cost(u),
            accumulated_round_cost_usd: None,
            is_exact: true,
        });
    }
    Ok(resp)
}

pub(crate) fn parse_gemini_response(body: &Value) -> Result<ProviderResponse, ProviderError> {
    if let Some(err) = classify_stream_or_response_error(body, "", &body.to_string()) {
        return Err(err);
    }
    let candidate = body
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first());
    let raw_parts = candidate
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array());
    if raw_parts.is_none() {
        if let Some(reason) = candidate
            .and_then(|c| c.get("finishReason"))
            .and_then(Value::as_str)
        {
            if !matches!(reason, "STOP" | "MAX_TOKENS") {
                return Err(ProviderError::HttpStatus {
                    status: 200,
                    body: format!("Gemini candidate blocked: finishReason = {reason}"),
                    retryable: false,
                    retry_after_ms: None,
                });
            }
        }
    }
    let parts = raw_parts.ok_or_else(|| {
        ProviderError::Transport(
            "Missing candidates[0].content.parts in Gemini response".to_string(),
        )
    })?;
    let mut text_parts = Vec::new();
    let mut thought_parts = Vec::new();
    let mut tool_calls = Vec::new();
    for (idx, part) in parts.iter().enumerate() {
        let is_thought = part.get("thought").and_then(Value::as_bool) == Some(true);
        if let Some(t) = part
            .get("text")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            if is_thought {
                thought_parts.push(t.to_string());
            } else {
                text_parts.push(t.to_string());
            }
        }
        if let Some(fc) = part.get("functionCall") {
            let name = fc
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let args = fc
                .get("args")
                .map(|v| v.to_string())
                .unwrap_or_else(|| "{}".to_string());
            let sig = part
                .get("thoughtSignature")
                .or_else(|| part.get("thought_signature"))
                .or_else(|| fc.get("thoughtSignature"))
                .or_else(|| fc.get("thought_signature"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from);
            if !name.is_empty() {
                tool_calls.push(ToolCall {
                    id: format!("gemini_call_{}", idx + 1),
                    r#type: "function".to_string(),
                    function: ToolCallFunction {
                        name,
                        arguments: args,
                    },
                    thought_signature: sig,
                });
            }
        }
    }
    if text_parts.is_empty() && tool_calls.is_empty() && !thought_parts.is_empty() {
        text_parts = thought_parts;
    }
    let mut resp = finalize_provider_response(Some(text_parts.join("\n")), tool_calls, "gemini");
    if let Some(um) = body.get("usageMetadata") {
        let prompt_tokens = um
            .get("promptTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let candidates_tokens = um
            .get("candidatesTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let thoughts_tokens = um
            .get("thoughtsTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let cached_tokens = um
            .get("cachedContentTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        resp.usage = Some(ProviderTokenUsage {
            prompt_tokens,
            completion_tokens: candidates_tokens.saturating_add(thoughts_tokens),
            cached_prompt_tokens: cached_tokens.min(prompt_tokens),
            reasoning_tokens: thoughts_tokens,
            cache_creation_tokens: 0,
            cache_creation_1h_tokens: 0,
            provider_reported_cost_usd:
                crate::infrastructure::response_json_parsers::extract_provider_reported_cost(um),
            accumulated_round_cost_usd: None,
            is_exact: true,
        });
    }
    Ok(resp)
}
