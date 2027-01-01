// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::ProgressCallback;
use crate::domain::types::provider_registry::WireDialect;
use crate::domain::types::tick_result::{
    is_retryable_http_status, ProviderError, ProviderRequest, ProviderResponse,
};
use crate::infrastructure::codex_oauth::{
    build_codex_oauth_post, resolve_codex_base_url, CodexAccountStore,
};
use crate::infrastructure::xai_oauth::XaiAccountStore;
use crate::infrastructure::xai_oauth_http::{build_xai_oauth_post, resolve_xai_cli_base_url};
use crate::infrastructure::http_provider::{HttpProvider, MAX_HTTP_RESPONSE_BODY_BYTES};
use crate::infrastructure::http_provider_helpers::{
    is_event_stream_content_type, looks_like_sse, parse_openai_response, parse_retry_after_header,
    parse_sse_stream, read_bounded_response_text_with_progress, stream_incremental_sse_response,
};
use crate::infrastructure::sse_and_response_parsers::parse_responses_json;
use crate::infrastructure::wire_dialects::build_openai_responses_payload;
use serde_json::Value;

impl HttpProvider {
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn try_heal_and_retry_http_400(
        &self,
        effective_wire: WireDialect,
        effective_req: &ProviderRequest,
        url: &str,
        payload: &Value,
        text: &str,
        codex_oauth: Option<&(String, Option<String>)>,
        xai_oauth: Option<&str>,
        on_progress: Option<&ProgressCallback>,
    ) -> Option<Result<ProviderResponse, ProviderError>> {
        let mut needs_retry = false;
        let mut healed_payload = payload.clone();
        let mut retry_url = url.to_string();
        let mut retry_wire = effective_wire;

        match effective_wire {
            WireDialect::ChatCompletions => {
                if text.contains("use /v1/responses") {
                    retry_wire = WireDialect::OpenAiResponses;
                    retry_url = self.resolve_url_for(retry_wire, &effective_req.model);
                    healed_payload = self.build_responses_payload(effective_req);
                    if let Some(obj) = healed_payload.as_object_mut() {
                        obj.insert("stream".to_string(), Value::Bool(true));
                    }
                    needs_retry = true;
                }
                if !needs_retry
                    && text.contains("stream_options")
                    && healed_payload.get("stream_options").is_some()
                {
                    if let Some(obj) = healed_payload.as_object_mut() {
                        if obj.remove("stream_options").is_some() {
                            needs_retry = true;
                        }
                    }
                }
                if !needs_retry
                    && text.contains("max_completion_tokens")
                    && healed_payload.get("max_tokens").is_some()
                {
                    if let Some(tokens) = healed_payload
                        .as_object_mut()
                        .and_then(|o| o.remove("max_tokens"))
                    {
                        healed_payload["max_completion_tokens"] = tokens;
                        needs_retry = true;
                    }
                }
                if !needs_retry
                    && text.contains("reasoning_effort")
                    && text.contains("does not support 'none'")
                {
                    if let Some(obj) = healed_payload.as_object_mut() {
                        obj.insert(
                            "reasoning_effort".to_string(),
                            Value::String("medium".to_string()),
                        );
                        obj.remove("temperature");
                        needs_retry = true;
                    }
                } else if !needs_retry
                    && text.contains("reasoning_effort")
                    && (text.contains("Unsupported parameter")
                        || text.contains("Unsupported value")
                        || text.contains("Unrecognized request argument")
                        || text.contains("not supported with this model"))
                {
                    if let Some(obj) = healed_payload.as_object_mut() {
                        if obj.get("reasoning_effort").and_then(Value::as_str) == Some("xhigh") {
                            obj.insert(
                                "reasoning_effort".to_string(),
                                Value::String("high".to_string()),
                            );
                            needs_retry = true;
                        } else if obj.remove("reasoning_effort").is_some() {
                            needs_retry = true;
                        }
                    }
                }
                if !needs_retry
                    && text.contains("temperature")
                    && (text.contains("Unsupported parameter")
                        || text.contains("Unsupported value")
                        || text.contains("only the default (1) value is supported")
                        || text.contains("not supported with this model")
                        || text.contains("reasoning_effort"))
                {
                    if let Some(obj) = healed_payload.as_object_mut() {
                        if obj.remove("temperature").is_some() {
                            needs_retry = true;
                        }
                    }
                }
            }
            WireDialect::OpenAiResponses => {
                if xai_oauth.is_some()
                    && text.to_ascii_lowercase().contains("encrypted_content")
                {
                    if let Some(arr) = healed_payload.get_mut("input").and_then(Value::as_array_mut) {
                        let before = arr.len();
                        arr.retain(|item| {
                            !(item.get("type").and_then(Value::as_str) == Some("reasoning")
                                && item.get("encrypted_content").is_some())
                        });
                        if arr.len() < before {
                            needs_retry = true;
                        }
                    }
                }
                if !needs_retry
                    && text.contains("reasoning")
                    && (text.contains("does not support 'none'")
                        || text.contains("Unsupported parameter")
                        || text.contains("Unsupported value")
                        || text.contains("not supported"))
                {
                    if let Some(obj) = healed_payload.as_object_mut() {
                        if text.contains("does not support 'none'") {
                            let val = if xai_oauth.is_some() {
                                serde_json::json!({ "effort": "medium" })
                            } else {
                                serde_json::json!({ "effort": "medium", "summary": "auto" })
                            };
                            obj.insert("reasoning".to_string(), val);
                            obj.remove("temperature");
                            needs_retry = true;
                        } else if obj
                            .get("reasoning")
                            .and_then(|v| v.get("effort"))
                            .and_then(Value::as_str)
                            == Some("xhigh")
                        {
                            let val = if xai_oauth.is_some() {
                                serde_json::json!({ "effort": "high" })
                            } else {
                                serde_json::json!({ "effort": "high", "summary": "auto" })
                            };
                            obj.insert("reasoning".to_string(), val);
                            needs_retry = true;
                        } else if obj.remove("reasoning").is_some() {
                            needs_retry = true;
                        }
                    }
                }
                if text.contains("temperature")
                    && (text.contains("Unsupported parameter")
                        || text.contains("Unsupported value")
                        || text.contains("not supported"))
                {
                    if let Some(obj) = healed_payload.as_object_mut() {
                        if obj.remove("temperature").is_some() {
                            needs_retry = true;
                        }
                    }
                }
            }
            WireDialect::AnthropicMessages => {
                if (text.contains("thinking") || text.contains("output_config"))
                    && (text.contains("not supported")
                        || text.contains("Extra inputs are not permitted")
                        || text.contains("invalid"))
                {
                    if let Some(obj) = healed_payload.as_object_mut() {
                        if obj
                            .get("output_config")
                            .and_then(|v| v.get("effort"))
                            .and_then(Value::as_str)
                            == Some("max")
                        {
                            obj.insert(
                                "output_config".to_string(),
                                serde_json::json!({ "effort": "high" }),
                            );
                            needs_retry = true;
                        } else {
                            let removed = obj.remove("thinking").is_some()
                                | obj.remove("output_config").is_some();
                            if removed {
                                needs_retry = true;
                            }
                        }
                    }
                }
                if text.contains("cache_control")
                    && (text.contains("not supported")
                        || text.contains("Extra inputs")
                        || text.contains("maximum")
                        || text.contains("invalid"))
                    && strip_cache_control_recursive(&mut healed_payload) {
                        needs_retry = true;
                    }
            }
            WireDialect::GoogleGemini => {
                if text.contains("thinkingConfig")
                    || text.contains("thinkingLevel")
                    || text.contains("thinkingBudget")
                {
                    if let Some(gc) = healed_payload
                        .get_mut("generationConfig")
                        .and_then(Value::as_object_mut)
                    {
                        if gc.remove("thinkingConfig").is_some() {
                            needs_retry = true;
                        }
                    }
                }
            }
        }

        if !needs_retry {
            return None;
        }

        let retry_builder = if let Some((oauth_token, account_id)) = codex_oauth {
            build_codex_oauth_post(
                &self.client,
                &retry_url,
                oauth_token,
                account_id.as_deref(),
                effective_req.prompt_cache_key.as_deref(),
            )
        } else if let Some(xai_token) = xai_oauth {
            build_xai_oauth_post(
                &self.client,
                &retry_url,
                xai_token,
                &effective_req.model,
                effective_req.prompt_cache_key.as_deref(),
            )
        } else {
            self.apply_auth_headers(
                self.client
                    .post(&retry_url)
                    .header("content-type", "application/json"),
                retry_wire,
            )
        };
        if let Err(e) = crate::plumbing::egress_guard::enforce_local_only_egress(&retry_url)
            .and_then(|()| crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf_imds_only(&retry_url))
        {
            return Some(Err(ProviderError::Transport(e)));
        }
        let retry_sent_at = std::time::Instant::now();
        let retry_resp = match tokio::time::timeout(std::time::Duration::from_secs(45), retry_builder.json(&healed_payload).send()).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => return Some(Err(ProviderError::Transport(e.without_url().to_string()))),
            Err(_) => return Some(Err(ProviderError::Timeout)),
        };
        let retry_rtt_ms = retry_sent_at.elapsed().as_millis() as u64;
        let retry_status = retry_resp.status().as_u16();
        let retry_ra = parse_retry_after_header(retry_resp.headers());
        let retry_ct = retry_resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        if (200..300).contains(&retry_status) && is_event_stream_content_type(retry_ct.as_deref()) {
            return Some(
                stream_incremental_sse_response(
                    retry_resp,
                    &self.name,
                    MAX_HTTP_RESPONSE_BODY_BYTES,
                    on_progress,
                    retry_sent_at,
                    retry_rtt_ms,
                    35_000,
                )
                .await,
            );
        }
        let retry_text =
            match read_bounded_response_text_with_progress(retry_resp, MAX_HTTP_RESPONSE_BODY_BYTES, on_progress, None).await {
                Ok(t) => t,
                Err(e) => return Some(Err(e)),
            };
        if (200..300).contains(&retry_status) {
            let was_sse = looks_like_sse(&retry_text, retry_ct.as_deref());
            let parsed_res = if was_sse {
                parse_sse_stream(&retry_text, &self.name)
            } else {
                serde_json::from_str::<Value>(&retry_text)
                    .map_err(|e| {
                        ProviderError::Transport(format!("Invalid JSON from provider: {e}"))
                    })
                    .and_then(|json_body| match retry_wire {
                        WireDialect::OpenAiResponses => {
                            parse_responses_json(&json_body, &self.name)
                        }
                        _ => parse_openai_response(&json_body),
                    })
            };
            return Some(parsed_res.map(|mut parsed| {
                let total_ms = retry_sent_at.elapsed().as_millis() as u64;
                let bounded_rtt = retry_rtt_ms.min(total_ms);
                parsed.network_rtt_ms = Some(bounded_rtt);
                parsed.streaming = Some(was_sse);
                parsed.ttft_ms = Some(if was_sse { bounded_rtt } else { total_ms });
                parsed.provider_stream_ms = Some(if was_sse {
                    total_ms.saturating_sub(bounded_rtt)
                } else {
                    0
                });
                parsed
            }));
        }
        Some(Err(ProviderError::HttpStatus {
            status: retry_status,
            body: retry_text,
            retryable: is_retryable_http_status(retry_status),
            retry_after_ms: retry_ra,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn try_refresh_and_retry_codex_401(
        &self,
        canon_provider: &str,
        effective_wire: WireDialect,
        effective_req: &ProviderRequest,
        payload: &Value,
        codex_oauth: Option<&(String, Option<String>)>,
        has_explicit_sk: bool,
        on_progress: Option<&ProgressCallback>,
    ) -> Option<Result<ProviderResponse, ProviderError>> {
        if self.endpoint.trim_end_matches('/') != "https://api.openai.com/v1"
            || !matches!(canon_provider, "openai" | "openai-codex")
        {
            return None;
        }
        let retry_creds: Option<(String, Option<String>)> =
            if let Some((rejected_tok, _)) = codex_oauth {
                match CodexAccountStore::default_store()
                    .force_refresh_active(rejected_tok)
                    .await
                {
                    Ok(creds) => Some(creds),
                    Err(e) => {
                        return Some(Err(ProviderError::HttpStatus {
                            status: 401,
                            body: e,
                            retryable: false,
                            retry_after_ms: None,
                        }));
                    }
                }
            } else if !has_explicit_sk {
                CodexAccountStore::default_store()
                    .get_valid_active_credentials()
                    .await
                    .ok()
                    .flatten()
            } else {
                None
            };
        let (new_token, new_account_id) = retry_creds?;
        let url = format!("{}/responses", resolve_codex_base_url());
        if let Err(e) = crate::plumbing::egress_guard::enforce_local_only_egress(&url)
            .and_then(|()| crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf_imds_only(&url))
        {
            return Some(Err(ProviderError::Transport(e)));
        }
        let mut retry_payload = if effective_wire != WireDialect::OpenAiResponses
            || canon_provider != "openai-codex"
        {
            build_openai_responses_payload("openai-codex", effective_req)
        } else {
            payload.clone()
        };
        if let Some(obj) = retry_payload.as_object_mut() {
            obj.remove("temperature");
            obj.insert("stream".to_string(), Value::Bool(true));
        }
        let retry_b = build_codex_oauth_post(
            &self.client,
            &url,
            &new_token,
            new_account_id.as_deref(),
            effective_req.prompt_cache_key.as_deref(),
        );
        let oauth_sent_at = std::time::Instant::now();
        let retry_resp = match tokio::time::timeout(std::time::Duration::from_secs(45), retry_b.json(&retry_payload).send()).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => return Some(Err(ProviderError::Transport(e.without_url().to_string()))),
            Err(_) => return Some(Err(ProviderError::Timeout)),
        };
        let oauth_rtt_ms = oauth_sent_at.elapsed().as_millis() as u64;
        let retry_status = retry_resp.status().as_u16();
        let retry_ra = parse_retry_after_header(retry_resp.headers());
        let retry_ct = retry_resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        if (200..300).contains(&retry_status) && is_event_stream_content_type(retry_ct.as_deref()) {
            return Some(
                stream_incremental_sse_response(
                    retry_resp,
                    &self.name,
                    MAX_HTTP_RESPONSE_BODY_BYTES,
                    on_progress,
                    oauth_sent_at,
                    oauth_rtt_ms,
                    35_000,
                )
                .await,
            );
        }
        let retry_text =
            match read_bounded_response_text_with_progress(retry_resp, MAX_HTTP_RESPONSE_BODY_BYTES, on_progress, None).await {
                Ok(t) => t,
                Err(e) => return Some(Err(e)),
            };
        if (200..300).contains(&retry_status) {
            let was_sse = looks_like_sse(&retry_text, retry_ct.as_deref());
            let parsed_res = if was_sse {
                parse_sse_stream(&retry_text, "openai-codex")
            } else {
                serde_json::from_str::<Value>(&retry_text)
                    .map_err(|e| {
                        ProviderError::Transport(format!("Invalid JSON from provider: {e}"))
                    })
                    .and_then(|json_body| parse_responses_json(&json_body, "openai-codex"))
            };
            return Some(parsed_res.map(|mut parsed| {
                let total_ms = oauth_sent_at.elapsed().as_millis() as u64;
                let bounded_rtt = oauth_rtt_ms.min(total_ms);
                parsed.network_rtt_ms = Some(bounded_rtt);
                parsed.streaming = Some(was_sse);
                parsed.ttft_ms = Some(if was_sse { bounded_rtt } else { total_ms });
                parsed.provider_stream_ms = Some(if was_sse {
                    total_ms.saturating_sub(bounded_rtt)
                } else {
                    0
                });
                parsed
            }));
        }
        if retry_status == 429 {
            CodexAccountStore::default_store().record_rate_limit(retry_ra);
        }
        Some(Err(ProviderError::HttpStatus {
            status: retry_status,
            body: retry_text,
            retryable: is_retryable_http_status(retry_status),
            retry_after_ms: retry_ra,
        }))
    }

    /// Immediately retries once on a freshly rotated sibling ChatGPT/Codex OAuth account after HTTP 429.
    pub(crate) async fn try_retry_rotated_codex_429(
        &self,
        effective_wire: WireDialect,
        effective_req: &ProviderRequest,
        payload: &Value,
        on_progress: Option<&ProgressCallback>,
    ) -> Option<Result<ProviderResponse, ProviderError>> {
        let (new_token, new_account_id) = CodexAccountStore::default_store()
            .get_valid_active_credentials()
            .await
            .ok()
            .flatten()?;
        let url = format!("{}/responses", resolve_codex_base_url());
        if let Err(e) = crate::plumbing::egress_guard::enforce_local_only_egress(&url)
            .and_then(|()| crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf_imds_only(&url))
        {
            return Some(Err(ProviderError::Transport(e)));
        }
        let mut retry_payload = if effective_wire != WireDialect::OpenAiResponses {
            build_openai_responses_payload("openai-codex", effective_req)
        } else {
            payload.clone()
        };
        if let Some(obj) = retry_payload.as_object_mut() {
            obj.remove("temperature");
            obj.insert("stream".to_string(), Value::Bool(true));
        }
        let retry_b = build_codex_oauth_post(
            &self.client,
            &url,
            &new_token,
            new_account_id.as_deref(),
            effective_req.prompt_cache_key.as_deref(),
        );
        let sent_at = std::time::Instant::now();
        let retry_resp = match tokio::time::timeout(std::time::Duration::from_secs(45), retry_b.json(&retry_payload).send()).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => return Some(Err(ProviderError::Transport(e.without_url().to_string()))),
            Err(_) => return Some(Err(ProviderError::Timeout)),
        };
        let rtt_ms = sent_at.elapsed().as_millis() as u64;
        let retry_status = retry_resp.status().as_u16();
        let retry_ra = parse_retry_after_header(retry_resp.headers());
        let retry_ct = retry_resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        if (200..300).contains(&retry_status) && is_event_stream_content_type(retry_ct.as_deref()) {
            return Some(
                stream_incremental_sse_response(
                    retry_resp,
                    "openai-codex",
                    MAX_HTTP_RESPONSE_BODY_BYTES,
                    on_progress,
                    sent_at,
                    rtt_ms,
                    35_000,
                )
                .await,
            );
        }
        let retry_text =
            match read_bounded_response_text_with_progress(retry_resp, MAX_HTTP_RESPONSE_BODY_BYTES, on_progress, None).await {
                Ok(t) => t,
                Err(e) => return Some(Err(e)),
            };
        if (200..300).contains(&retry_status) {
            let was_sse = looks_like_sse(&retry_text, retry_ct.as_deref());
            let parsed_res = if was_sse {
                parse_sse_stream(&retry_text, "openai-codex")
            } else {
                serde_json::from_str::<Value>(&retry_text)
                    .map_err(|e| {
                        ProviderError::Transport(format!("Invalid JSON from provider: {e}"))
                    })
                    .and_then(|json_body| parse_responses_json(&json_body, "openai-codex"))
            };
            return Some(parsed_res.map(|mut parsed| {
                let total_ms = sent_at.elapsed().as_millis() as u64;
                let bounded_rtt = rtt_ms.min(total_ms);
                parsed.network_rtt_ms = Some(bounded_rtt);
                parsed.streaming = Some(was_sse);
                parsed.ttft_ms = Some(if was_sse { bounded_rtt } else { total_ms });
                parsed.provider_stream_ms = Some(if was_sse {
                    total_ms.saturating_sub(bounded_rtt)
                } else {
                    0
                });
                parsed
            }));
        }
        if retry_status == 429 {
            CodexAccountStore::default_store().record_rate_limit(retry_ra);
        }
        Some(Err(ProviderError::HttpStatus {
            status: retry_status,
            body: retry_text,
            retryable: is_retryable_http_status(retry_status),
            retry_after_ms: retry_ra,
        }))
    }

    pub(crate) async fn try_refresh_and_retry_xai_401(
        &self,
        effective_wire: WireDialect,
        effective_req: &ProviderRequest,
        payload: &Value,
        rejected_token: Option<&str>,
        on_progress: Option<&ProgressCallback>,
    ) -> Option<Result<ProviderResponse, ProviderError>> {
        let store = XaiAccountStore::default_store();
        let new_token = match rejected_token {
            Some(tok) => match store.force_refresh_active(tok).await {
                Ok(t) => t,
                Err(e) => {
                    return Some(Err(ProviderError::HttpStatus {
                        status: 401,
                        body: e,
                        retryable: false,
                        retry_after_ms: None,
                    }));
                }
            },
            None => store.get_valid_active_credentials().await.ok().flatten()?,
        };
        self.send_xai_oauth_retry(effective_wire, effective_req, payload, &new_token, on_progress)
            .await
    }

    pub(crate) async fn try_retry_rotated_xai_429(
        &self,
        effective_wire: WireDialect,
        effective_req: &ProviderRequest,
        payload: &Value,
        on_progress: Option<&ProgressCallback>,
    ) -> Option<Result<ProviderResponse, ProviderError>> {
        let new_token = XaiAccountStore::default_store()
            .get_valid_active_credentials()
            .await
            .ok()
            .flatten()?;
        self.send_xai_oauth_retry(effective_wire, effective_req, payload, &new_token, on_progress)
            .await
    }

    async fn send_xai_oauth_retry(
        &self,
        effective_wire: WireDialect,
        effective_req: &ProviderRequest,
        payload: &Value,
        token: &str,
        on_progress: Option<&ProgressCallback>,
    ) -> Option<Result<ProviderResponse, ProviderError>> {
        let url = format!("{}/responses", resolve_xai_cli_base_url());
        if let Err(e) = crate::plumbing::egress_guard::enforce_local_only_egress(&url)
            .and_then(|()| crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf_imds_only(&url))
        {
            return Some(Err(ProviderError::Transport(e)));
        }
        let mut retry_payload = if effective_wire != WireDialect::OpenAiResponses {
            build_openai_responses_payload("xai-auth", effective_req)
        } else {
            payload.clone()
        };
        if let Some(obj) = retry_payload.as_object_mut() {
            obj.insert("stream".to_string(), Value::Bool(true));
            obj.entry("store".to_string()).or_insert(Value::Bool(false));
        }
        let retry_b = build_xai_oauth_post(
            &self.client,
            &url,
            token,
            &effective_req.model,
            effective_req.prompt_cache_key.as_deref(),
        );
        let sent_at = std::time::Instant::now();
        let retry_resp = match tokio::time::timeout(std::time::Duration::from_secs(45), retry_b.json(&retry_payload).send()).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => return Some(Err(ProviderError::Transport(e.without_url().to_string()))),
            Err(_) => return Some(Err(ProviderError::Timeout)),
        };
        let rtt_ms = sent_at.elapsed().as_millis() as u64;
        let retry_status = retry_resp.status().as_u16();
        let retry_ra = parse_retry_after_header(retry_resp.headers());
        let retry_ct = retry_resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        if (200..300).contains(&retry_status) && is_event_stream_content_type(retry_ct.as_deref()) {
            return Some(
                stream_incremental_sse_response(
                    retry_resp,
                    "xai-auth",
                    MAX_HTTP_RESPONSE_BODY_BYTES,
                    on_progress,
                    sent_at,
                    rtt_ms,
                    35_000,
                )
                .await,
            );
        }
        let retry_text =
            match read_bounded_response_text_with_progress(retry_resp, MAX_HTTP_RESPONSE_BODY_BYTES, on_progress, None).await {
                Ok(t) => t,
                Err(e) => return Some(Err(e)),
            };
        if (200..300).contains(&retry_status) {
            let was_sse = looks_like_sse(&retry_text, retry_ct.as_deref());
            let parsed_res = if was_sse {
                parse_sse_stream(&retry_text, "xai-auth")
            } else {
                serde_json::from_str::<Value>(&retry_text)
                    .map_err(|e| ProviderError::Transport(format!("Invalid JSON from provider: {e}")))
                    .and_then(|json_body| parse_responses_json(&json_body, "xai-auth"))
            };
            return Some(parsed_res.map(|mut parsed| {
                let total_ms = sent_at.elapsed().as_millis() as u64;
                let bounded_rtt = rtt_ms.min(total_ms);
                parsed.network_rtt_ms = Some(bounded_rtt);
                parsed.streaming = Some(was_sse);
                parsed.ttft_ms = Some(if was_sse { bounded_rtt } else { total_ms });
                parsed.provider_stream_ms = Some(if was_sse {
                    total_ms.saturating_sub(bounded_rtt)
                } else {
                    0
                });
                parsed
            }));
        }
        if retry_status == 429 {
            XaiAccountStore::default_store().record_rate_limit(retry_ra);
        }
        Some(Err(ProviderError::HttpStatus {
            status: retry_status,
            body: retry_text,
            retryable: is_retryable_http_status(retry_status),
            retry_after_ms: retry_ra,
        }))
    }
}

fn strip_cache_control_recursive(val: &mut Value) -> bool {
    let mut removed = false;
    match val {
        Value::Object(map) => {
            if map.remove("cache_control").is_some() {
                removed = true;
            }
            for v in map.values_mut() {
                if strip_cache_control_recursive(v) {
                    removed = true;
                }
            }
        }
        Value::Array(arr) => {
            for v in arr.iter_mut() {
                if strip_cache_control_recursive(v) {
                    removed = true;
                }
            }
        }
        _ => {}
    }
    removed
}
