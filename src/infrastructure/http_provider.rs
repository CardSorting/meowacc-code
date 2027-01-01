// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::{BoxFuture, IHttpProvider, ILlmProvider, ProgressCallback};
use crate::domain::types::progress::EngineProgressPhase;
use crate::domain::types::provider_registry::{
    canonicalize_provider_id, infer_wire_dialect_from_endpoint, lookup_provider_descriptor,
    opencode_go_model_id, resolve_model_aware_wire_and_model, retired_provider_remediation,
    WireDialect,
};
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::tick_result::{
    is_retryable_http_status, ProviderError, ProviderRequest, ProviderResponse,
};
use crate::infrastructure::codex_oauth::{
    build_codex_oauth_post, resolve_codex_base_url, CodexAccountStore,
};
use crate::infrastructure::xai_oauth::XaiAccountStore;
use crate::infrastructure::xai_oauth_http::{build_xai_oauth_post, resolve_xai_cli_base_url};
use crate::infrastructure::sse_and_response_parsers::parse_responses_json;
use crate::infrastructure::wire_dialects::{
    build_anthropic_messages_payload, build_chat_completions_payload_with_endpoint,
    build_google_gemini_payload, build_openai_responses_payload,
};
use crate::infrastructure::ssrf_http::SsrfSafeDnsResolver;
use crate::plumbing::egress_guard::enforce_local_only_egress;
use serde_json::Value;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .pool_max_idle_per_host(16)
            .pool_idle_timeout(Some(Duration::from_secs(45)))
            .tcp_nodelay(true)
            .tcp_keepalive(Some(Duration::from_secs(20)))
            .tcp_keepalive_interval(Some(Duration::from_secs(10)))
            .tcp_keepalive_retries(Some(3))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(SsrfSafeDnsResolver::imds_blocked()))
            .build()
            .expect("fail-closed shared HTTP client with Policy::none() must build")
    })
}

/// Hard cap (`16 MiB`) on buffered HTTP/SSE response bodies to prevent OOM from runaway upstream streams.
pub const MAX_HTTP_RESPONSE_BODY_BYTES: usize = 16 * 1024 * 1024;
use crate::infrastructure::http_provider_helpers::{
    emit_stream_progress, is_event_stream_content_type, is_non_loopback_cleartext_http,
    looks_like_sse, parse_anthropic_response, parse_gemini_response, parse_openai_response,
    parse_retry_after_header, read_bounded_response_text_with_progress,
    stream_incremental_sse_response,
};
pub use crate::infrastructure::http_provider_helpers::{
    parse_sse_stream, probe_local_ollama_model, probe_local_ollama_models,
    probe_local_ollama_models_with_refresh, probe_ollama_tags_url_cached,
    probe_openai_compatible_models, probe_openai_compatible_models_with_refresh,
};

/// Sovereign 4-dialect HTTP LLM adapter supporting OpenAI Chat Completions, OpenAI `/v1/responses`,
/// Anthropic `/v1/messages`, and Google Gemini `:generateContent` across 65+ providers.
pub struct HttpProvider {
    pub(crate) name: String,
    pub(crate) endpoint: String,
    api_key: Option<String>,
    timeout_ms: u64,
    wire_dialect: WireDialect,
    explicit_wire_override: bool,
    pub(crate) client: reqwest::Client,
}

impl HttpProvider {
    pub extern "Rust" fn new(
        name: impl Into<String>,
        endpoint: impl Into<String>,
        api_key: Option<String>,
        timeout_ms: u64,
    ) -> Self {
        let name_str = name.into();
        let endpoint_str = endpoint.into();
        let wire_dialect = lookup_provider_descriptor(&name_str)
            .map(|d| d.wire_dialect)
            .unwrap_or_else(|| infer_wire_dialect_from_endpoint(&endpoint_str));
        let bounded_timeout = timeout_ms.max(1_000);
        let client = if bounded_timeout >= 15_000 {
            shared_http_client().clone()
        } else {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_millis(bounded_timeout))
                .pool_max_idle_per_host(16)
                .pool_idle_timeout(Some(Duration::from_secs(45)))
                .tcp_nodelay(true)
                .tcp_keepalive(Some(Duration::from_secs(20)))
                .tcp_keepalive_interval(Some(Duration::from_secs(10)))
                .tcp_keepalive_retries(Some(3))
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .dns_resolver(Arc::new(SsrfSafeDnsResolver::imds_blocked()))
                .build()
                .unwrap_or_else(|_| shared_http_client().clone())
        };
        Self {
            name: name_str,
            endpoint: endpoint_str,
            api_key,
            timeout_ms: bounded_timeout,
            wire_dialect,
            explicit_wire_override: false,
            client,
        }
    }

    pub fn with_wire_dialect(mut self, wire_dialect: WireDialect) -> Self {
        self.wire_dialect = wire_dialect;
        self
    }

    pub fn with_explicit_wire_override(mut self, explicit: bool) -> Self {
        self.explicit_wire_override = explicit;
        self
    }

    #[inline]
    pub const fn wire_dialect(&self) -> WireDialect {
        self.wire_dialect
    }

    pub(crate) fn resolve_request_route(&self, raw_model: &str) -> (WireDialect, String) {
        let (model_wire, normalized_model) = resolve_model_aware_wire_and_model(
            &self.name,
            raw_model,
            &self.endpoint,
            self.wire_dialect,
        );
        if self.explicit_wire_override {
            (self.wire_dialect, normalized_model)
        } else {
            (model_wire, normalized_model)
        }
    }

    #[allow(dead_code)]
    pub(crate) fn resolve_url(&self, model: &str) -> String {
        let (dialect, wire_model) = self.resolve_request_route(model);
        self.resolve_url_for(dialect, &wire_model)
    }

    pub(crate) fn resolve_url_for(&self, dialect: WireDialect, model: &str) -> String {
        let trimmed = self.endpoint.trim_end_matches('/');
        match dialect {
            WireDialect::AnthropicMessages => {
                if trimmed.ends_with("/messages") {
                    trimmed.to_string()
                } else if trimmed.ends_with("/v1") {
                    format!("{trimmed}/messages")
                } else {
                    format!("{trimmed}/v1/messages")
                }
            }
            WireDialect::GoogleGemini => {
                if trimmed.contains(":generateContent") {
                    trimmed.to_string()
                } else if let Some((base, q)) = trimmed.split_once('?') {
                    format!(
                        "{}/models/{model}:generateContent?{q}",
                        base.trim_end_matches('/')
                    )
                } else {
                    format!("{trimmed}/models/{model}:generateContent")
                }
            }
            WireDialect::OpenAiResponses => {
                if trimmed.ends_with("/responses") {
                    trimmed.to_string()
                } else if canonicalize_provider_id(&self.name) == "deepseek"
                    && matches!(
                        trimmed.to_ascii_lowercase().as_str(),
                        "https://api.deepseek.com"
                            | "https://api.deepseek.com/v1"
                            | "https://api.deepseek.com/beta"
                            | "https://api.deepseeki.com"
                            | "https://api.deepseeki.com/v1"
                            | "https://api.deepseeki.com/beta"
                    )
                {
                    let base = trimmed
                        .strip_suffix("/v1")
                        .or_else(|| trimmed.strip_suffix("/beta"))
                        .unwrap_or(trimmed);
                    format!("{base}/responses")
                } else if trimmed.ends_with("/v1") {
                    format!("{trimmed}/responses")
                } else {
                    format!("{trimmed}/v1/responses")
                }
            }
            WireDialect::ChatCompletions => {
                if trimmed.ends_with("/chat/completions") {
                    trimmed.to_string()
                } else if trimmed.ends_with("/v1") {
                    format!("{trimmed}/chat/completions")
                } else {
                    format!("{trimmed}/v1/chat/completions")
                }
            }
        }
    }

    pub(crate) fn build_openai_payload(&self, req: &ProviderRequest) -> Value {
        build_chat_completions_payload_with_endpoint(&self.name, &self.endpoint, req)
    }

    pub(crate) fn build_responses_payload(&self, req: &ProviderRequest) -> Value {
        build_openai_responses_payload(&self.name, req)
    }

    pub(crate) fn build_anthropic_payload(&self, req: &ProviderRequest) -> Value {
        build_anthropic_messages_payload(&self.name, &self.endpoint, req)
    }

    pub(crate) fn build_gemini_payload(&self, req: &ProviderRequest) -> Value {
        build_google_gemini_payload(req)
    }

    pub(crate) fn apply_auth_headers(
        &self,
        builder: reqwest::RequestBuilder,
        dialect: WireDialect,
    ) -> reqwest::RequestBuilder {
        let mut builder = builder;
        let canon = canonicalize_provider_id(&self.name);
        if canon == "openrouter" {
            builder = builder
                .header("HTTP-Referer", "https://github.com/heav3ns/heav3ns-micro")
                .header("X-Title", "HEAV3NS-MICRO");
        }
        let Some(key) = self
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
        else {
            return builder;
        };
        match dialect {
            WireDialect::AnthropicMessages => {
                builder = builder.header("anthropic-version", "2023-06-01");
                if canon == "codewhale" {
                    return builder.bearer_auth(key);
                }
                let is_oauth = key.starts_with("sk-ant-oat")
                    || (canon.contains("subscription") && !key.starts_with("sk-ant-api"));
                if is_oauth {
                    builder = builder
                        .bearer_auth(key)
                        .header("anthropic-beta", "oauth-2025-04-20");
                } else {
                    builder = builder.header("x-api-key", key);
                    if !self
                        .endpoint
                        .to_ascii_lowercase()
                        .contains("api.anthropic.com")
                    {
                        builder = builder.bearer_auth(key);
                    }
                }
                builder
            }
            WireDialect::GoogleGemini => builder.header("x-goog-api-key", key),
            WireDialect::OpenAiResponses | WireDialect::ChatCompletions => builder.bearer_auth(key),
        }
    }
}

impl IHttpProvider for HttpProvider {}

impl ILlmProvider for HttpProvider {
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn complete<'a>(
        &'a self,
        req: ProviderRequest,
        cancel: Option<CancellationToken>,
    ) -> BoxFuture<'a, Result<ProviderResponse, ProviderError>> {
        self.complete_with_progress(req, cancel, None)
    }

    fn complete_with_progress<'a>(
        &'a self,
        req: ProviderRequest,
        cancel: Option<CancellationToken>,
        on_progress: Option<ProgressCallback>,
    ) -> BoxFuture<'a, Result<ProviderResponse, ProviderError>> {
        Box::pin(async move {
            if cancel.as_ref().map(|t| t.is_cancelled()).unwrap_or(false) {
                return Err(ProviderError::Cancelled);
            }
            if let Some(retired_msg) = retired_provider_remediation(&self.name) {
                return Err(ProviderError::HttpStatus {
                    status: 400,
                    body: retired_msg.to_string(),
                    retryable: false,
                    retry_after_ms: None,
                });
            }
            let canon_provider = canonicalize_provider_id(&self.name);
            if canon_provider == "opencode-go" && opencode_go_model_id(&req.model).is_none() {
                return Err(ProviderError::HttpStatus {
                    status: 400,
                    body: format!(
                        "Model '{}' is not in OpenCode Go's supported roster; check `heav3ns-micro providers` or select a documented OpenCode Go model.",
                        req.model
                    ),
                    retryable: false,
                    retry_after_ms: None,
                });
            }
            let has_key = self
                .api_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty());
            if has_key && is_non_loopback_cleartext_http(&self.endpoint) {
                return Err(ProviderError::HttpStatus {
                    status: 400,
                    body: format!("Refusing to transmit API key for '{}' over non-loopback cleartext HTTP; use HTTPS.", self.name),
                    retryable: false,
                    retry_after_ms: None,
                });
            }

            let (mut effective_wire, wire_model) = self.resolve_request_route(&req.model);
            let mut effective_req = req;
            effective_req.model = wire_model;
            let mut url = self.resolve_url_for(effective_wire, &effective_req.model);
            if let Err(egress_err) = enforce_local_only_egress(&url) {
                return Err(ProviderError::Transport(egress_err));
            }
            if let Err(imds_err) = crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf_imds_only(&url) {
                return Err(ProviderError::Transport(imds_err));
            }
            let mut payload = match effective_wire {
                WireDialect::AnthropicMessages => self.build_anthropic_payload(&effective_req),
                WireDialect::GoogleGemini => self.build_gemini_payload(&effective_req),
                WireDialect::OpenAiResponses => self.build_responses_payload(&effective_req),
                WireDialect::ChatCompletions => self.build_openai_payload(&effective_req),
            };

            let has_explicit_sk = self
                .api_key
                .as_deref()
                .is_some_and(|k| k.trim().starts_with("sk-"));
            let has_any_api_key = self
                .api_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty());
            let use_codex_oauth = self.endpoint.trim_end_matches('/')
                == "https://api.openai.com/v1"
                && (canon_provider == "openai-codex"
                    || (canon_provider == "openai" && !has_any_api_key));
            let use_xai_oauth = canon_provider == "xai-auth"
                || self.endpoint.trim_end_matches('/') == "https://cli-chat-proxy.grok.com/v1";

            let http_fut = async {
                let codex_oauth = if use_codex_oauth {
                    CodexAccountStore::default_store()
                        .get_valid_active_credentials()
                        .await
                        .map_err(ProviderError::Transport)?
                } else {
                    None
                };
                let xai_oauth = if use_xai_oauth {
                    let stored = XaiAccountStore::default_store()
                        .get_valid_active_credentials()
                        .await
                        .map_err(ProviderError::Transport)?;
                    let resolved = stored.or_else(|| {
                        self.api_key
                            .as_deref()
                            .map(str::trim)
                            .filter(|k| !k.is_empty())
                            .map(String::from)
                    });
                    if resolved.is_none() {
                        return Err(ProviderError::HttpStatus {
                            status: 401,
                            body: "xAI Grok OAuth is not signed in. Open Model & Provider or Overlay Settings and click 'Sign in with Grok' or 'Import ~/.grok'.".to_string(),
                            retryable: false,
                            retry_after_ms: None,
                        });
                    }
                    resolved
                } else {
                    None
                };
                let sse_provider_name: &str = if codex_oauth.is_some() {
                    "openai-codex"
                } else if xai_oauth.is_some() {
                    "xai-auth"
                } else {
                    &self.name
                };
                let builder = if let Some((ref oauth_token, ref account_id)) = codex_oauth {
                    url = format!("{}/responses", resolve_codex_base_url());
                    if let Err(egress_err) = enforce_local_only_egress(&url)
                        .and_then(|()| crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf_imds_only(&url))
                    {
                        return Err(ProviderError::Transport(egress_err));
                    }
                    if effective_wire != WireDialect::OpenAiResponses
                        || canon_provider != "openai-codex"
                    {
                        effective_wire = WireDialect::OpenAiResponses;
                        payload = build_openai_responses_payload("openai-codex", &effective_req);
                    }
                    if let Some(obj) = payload.as_object_mut() {
                        obj.remove("temperature");
                        obj.insert("stream".to_string(), Value::Bool(true));
                    }
                    build_codex_oauth_post(
                        &self.client,
                        &url,
                        oauth_token,
                        account_id.as_deref(),
                        effective_req.prompt_cache_key.as_deref(),
                    )
                } else if let Some(ref xai_token) = xai_oauth {
                    url = format!("{}/responses", resolve_xai_cli_base_url());
                    if let Err(egress_err) = enforce_local_only_egress(&url)
                        .and_then(|()| crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf_imds_only(&url))
                    {
                        return Err(ProviderError::Transport(egress_err));
                    }
                    if effective_wire != WireDialect::OpenAiResponses
                        || canon_provider != "xai-auth"
                    {
                        effective_wire = WireDialect::OpenAiResponses;
                        payload = build_openai_responses_payload("xai-auth", &effective_req);
                    }
                    if let Some(obj) = payload.as_object_mut() {
                        obj.insert("stream".to_string(), Value::Bool(true));
                        obj.entry("store".to_string()).or_insert(Value::Bool(false));
                    }
                    build_xai_oauth_post(
                        &self.client,
                        &url,
                        xai_token,
                        &effective_req.model,
                        effective_req.prompt_cache_key.as_deref(),
                    )
                } else {
                    if matches!(
                        effective_wire,
                        WireDialect::ChatCompletions
                            | WireDialect::OpenAiResponses
                            | WireDialect::AnthropicMessages
                    ) {
                        if let Some(obj) = payload.as_object_mut() {
                            obj.entry("stream".to_string()).or_insert(Value::Bool(true));
                            if effective_wire == WireDialect::ChatCompletions {
                                obj.entry("stream_options".to_string())
                                    .or_insert_with(|| serde_json::json!({ "include_usage": true }));
                            }
                        }
                    }
                    self.apply_auth_headers(
                        self.client
                            .post(&url)
                            .header("content-type", "application/json"),
                        effective_wire,
                    )
                };
                emit_stream_progress(
                    on_progress.as_ref(),
                    EngineProgressPhase::Connecting,
                    "Waiting for model response…".to_string(),
                    None,
                    0,
                );
                let req_sent_at = std::time::Instant::now();
                let headers_timeout_ms = if self.timeout_ms >= 20_000 {
                    (self.timeout_ms / 2).clamp(20_000, 45_000)
                } else {
                    self.timeout_ms
                };
                let headers_deadline = req_sent_at + Duration::from_millis(headers_timeout_ms);
                let mut send_fut = Box::pin(builder.json(&payload).send());
                let mut wait_seq: u64 = 0;
                let resp = loop {
                    let rem = headers_deadline.saturating_duration_since(std::time::Instant::now());
                    if rem.is_zero() {
                        return Err(ProviderError::Timeout);
                    }
                    let tick = rem.min(Duration::from_secs(4));
                    tokio::select! {
                        biased;
                        res = &mut send_fut => break res.map_err(|e| ProviderError::Transport(e.without_url().to_string()))?,
                        _ = tokio::time::sleep(tick) => {
                            if std::time::Instant::now() >= headers_deadline {
                                return Err(ProviderError::Timeout);
                            }
                            if on_progress.is_some() {
                                wait_seq = wait_seq.saturating_add(1);
                                let secs = req_sent_at.elapsed().as_secs();
                                emit_stream_progress(
                                    on_progress.as_ref(),
                                    EngineProgressPhase::Connecting,
                                    format!("Waiting for model first byte ({secs}s)…"),
                                    Some(format!("Provider {sse_provider_name} is processing prompt")),
                                    wait_seq,
                                );
                            }
                        }
                    }
                };
                let rtt_ms = req_sent_at.elapsed().as_millis() as u64;
                let status = resp.status().as_u16();
                let retry_after_ms = parse_retry_after_header(resp.headers());
                let content_type = resp
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .map(String::from);

                if (200..300).contains(&status)
                    && is_event_stream_content_type(content_type.as_deref())
                {
                    let sse_idle_ms = if self.timeout_ms >= 15_000 {
                        (self.timeout_ms / 3).clamp(15_000, 35_000)
                    } else {
                        self.timeout_ms.max(1_000)
                    };
                    return stream_incremental_sse_response(
                        resp,
                        sse_provider_name,
                        MAX_HTTP_RESPONSE_BODY_BYTES,
                        on_progress.as_ref(),
                        req_sent_at,
                        rtt_ms,
                        sse_idle_ms,
                    )
                    .await;
                }

                let text = read_bounded_response_text_with_progress(
                    resp,
                    MAX_HTTP_RESPONSE_BODY_BYTES,
                    on_progress.as_ref(),
                    Some(req_sent_at),
                )
                .await?;

                if !(200..300).contains(&status) {
                    if status == 400 {
                        if let Some(res) = self
                            .try_heal_and_retry_http_400(
                                effective_wire,
                                &effective_req,
                                &url,
                                &payload,
                                &text,
                                codex_oauth.as_ref(),
                                xai_oauth.as_deref(),
                                on_progress.as_ref(),
                            )
                            .await
                        {
                            return res;
                        }
                    }

                    if codex_oauth.is_some() && status == 429 {
                        let switched = CodexAccountStore::default_store()
                            .record_rate_limit_and_check_switched(retry_after_ms);
                        if switched {
                            if let Some(res) = self
                                .try_retry_rotated_codex_429(
                                    effective_wire,
                                    &effective_req,
                                    &payload,
                                    on_progress.as_ref(),
                                )
                                .await
                            {
                                return res;
                            }
                        }
                    }
                    if xai_oauth.is_some() && status == 429 {
                        let switched = XaiAccountStore::default_store()
                            .record_rate_limit_and_check_switched(retry_after_ms);
                        if switched {
                            if let Some(res) = self
                                .try_retry_rotated_xai_429(
                                    effective_wire,
                                    &effective_req,
                                    &payload,
                                    on_progress.as_ref(),
                                )
                                .await
                            {
                                return res;
                            }
                        }
                    }
                    if status == 401 {
                        if let Some(res) = self
                            .try_refresh_and_retry_codex_401(
                                &canon_provider,
                                effective_wire,
                                &effective_req,
                                &payload,
                                codex_oauth.as_ref(),
                                has_explicit_sk,
                                on_progress.as_ref(),
                            )
                            .await
                        {
                            return res;
                        }
                        if use_xai_oauth {
                            if let Some(res) = self
                                .try_refresh_and_retry_xai_401(
                                    effective_wire,
                                    &effective_req,
                                    &payload,
                                    xai_oauth.as_deref(),
                                    on_progress.as_ref(),
                                )
                                .await
                            {
                                return res;
                            }
                        }
                    }

                    if (use_xai_oauth || canon_provider == "xai")
                        && matches!(status, 402 | 426)
                    {
                        let classified = crate::plumbing::xai_media::classify_xai_transport_error(
                            status,
                            "Responses",
                            use_xai_oauth,
                            &text,
                        );
                        return Err(ProviderError::HttpStatus {
                            status,
                            body: classified,
                            retryable: false,
                            retry_after_ms,
                        });
                    }

                    return Err(ProviderError::HttpStatus {
                        status,
                        body: text,
                        retryable: is_retryable_http_status(status),
                        retry_after_ms,
                    });
                }

                let was_sse = looks_like_sse(&text, content_type.as_deref());
                let mut parsed = if was_sse {
                    parse_sse_stream(&text, sse_provider_name)?
                } else {
                    let json_body: Value = serde_json::from_str(&text).map_err(|e| {
                        ProviderError::Transport(format!("Invalid JSON from provider: {e}"))
                    })?;
                    match effective_wire {
                        WireDialect::AnthropicMessages => parse_anthropic_response(&json_body)?,
                        WireDialect::GoogleGemini => parse_gemini_response(&json_body)?,
                        WireDialect::OpenAiResponses => {
                            parse_responses_json(&json_body, sse_provider_name)?
                        }
                        WireDialect::ChatCompletions => parse_openai_response(&json_body)?,
                    }
                };
                let total_ms = req_sent_at.elapsed().as_millis() as u64;
                let bounded_rtt = rtt_ms.min(total_ms);
                parsed.network_rtt_ms = Some(bounded_rtt);
                parsed.ttft_ms = Some(if was_sse { bounded_rtt } else { total_ms });
                parsed.provider_stream_ms = Some(if was_sse {
                    total_ms.saturating_sub(bounded_rtt)
                } else {
                    0
                });
                parsed.streaming = Some(was_sse);
                Ok(parsed)
            };

            let timeout_dur = Duration::from_millis(self.timeout_ms);
            if let Some(token) = cancel {
                tokio::select! {
                    biased;
                    _ = token.cancelled() => Err(ProviderError::Cancelled),
                    res = tokio::time::timeout(timeout_dur, http_fut) => res.unwrap_or(Err(ProviderError::Timeout)),
                }
            } else {
                tokio::time::timeout(timeout_dur, http_fut)
                    .await
                    .unwrap_or(Err(ProviderError::Timeout))
            }
        })
    }
}

#[cfg(test)]
mod stall_guard_tests {
    use super::*;
    use crate::domain::types::messages::{Role, SessionMessage};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn sse_keepalive_only_freeze_times_out_promptly_instead_of_hanging() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 4096];
                let _ = sock.read(&mut req_buf).await;
                let hdr = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
                let _ = sock.write_all(hdr.as_bytes()).await;
                // Drip empty SSE keepalive comments every 150ms without emitting any content/tool tokens.
                for _ in 0..40 {
                    let ping = b"8\r\n: ping\n\n\r\n";
                    if sock.write_all(ping).await.is_err() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
            }
        });

        // timeout_ms=2500 -> idle_ms=2500, no_progress_ms=5000 (far shorter than 120s freeze),
        // and outer timeout_ms=2500 ensures bounded abort even under continuous keepalives.
        let prov = HttpProvider::new("openai", format!("http://127.0.0.1:{port}/v1"), None, 1_500);
        let req = ProviderRequest {
            model: "gpt-5.4".to_string(),
            messages: vec![SessionMessage::new(Role::User, "hi")],
            tools: Vec::new(),
            max_tokens: 64,
            temperature: 0.0,
            reasoning_effort: None,
            prompt_cache_key: None,
        };
        let started = std::time::Instant::now();
        let err = prov.complete(req, None).await.unwrap_err();
        let elapsed = started.elapsed();
        assert!(matches!(err, ProviderError::Timeout), "expected Timeout on keepalive-only stall, got {err:?}");
        assert!(elapsed < Duration::from_secs(4), "keepalive stall took too long: {elapsed:?}");
        srv.abort();
    }

    #[tokio::test]
    async fn non_sse_slow_json_response_emits_live_progress_heartbeats() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 4096];
                let _ = sock.read(&mut req_buf).await;
                let body = r#"{"choices":[{"message":{"role":"assistant","content":"hello"}}]}"#;
                let hdr = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len());
                let _ = sock.write_all(hdr.as_bytes()).await;
                let mid = body.len() / 2;
                let _ = sock.write_all(&body.as_bytes()[..mid]).await;
                tokio::time::sleep(Duration::from_millis(4_300)).await;
                let _ = sock.write_all(&body.as_bytes()[mid..]).await;
            }
        });
        let prov = HttpProvider::new("openai", format!("http://127.0.0.1:{port}/v1"), None, 15_000);
        let events = Arc::new(AtomicUsize::new(0));
        let ev_c = Arc::clone(&events);
        let cb: ProgressCallback = Arc::new(move |_| { ev_c.fetch_add(1, Ordering::Relaxed); });
        let req = ProviderRequest { model: "gpt-5.4".into(), messages: vec![SessionMessage::new(Role::User, "hi")], tools: Vec::new(), max_tokens: 64, temperature: 0.0, reasoning_effort: None, prompt_cache_key: None };
        let resp = prov.complete_with_progress(req, None, Some(cb)).await.unwrap();
        assert_eq!(resp.content.as_deref(), Some("hello"));
        assert!(events.load(Ordering::Relaxed) >= 2, "slow non-SSE response must emit live progress heartbeats");
        srv.abort();
    }
}
