// [LAYER: INFRASTRUCTURE]
use crate::domain::types::messages::{ToolCall, ToolCallFunction};
use crate::domain::types::tick_result::{
    finalize_provider_response, ProviderError, ProviderResponse, ProviderTokenUsage,
};
use crate::plumbing::schema_and_sse::MAX_SSE_EVENT_DATA_BYTES;
use serde::de::IgnoredAny;
use serde_json::Value;
use std::collections::BTreeMap;

pub(crate) use crate::infrastructure::response_json_parsers::{
    classify_stream_or_response_error, extract_anthropic_cache_1h_tokens,
    extract_provider_reported_cost, parse_responses_json, ToolSlot,
};
use crate::infrastructure::response_json_parsers::{FastDelta, SseFastFrame};

/// Anthropic `/v1/messages`, and Google Gemini SSE streams without buffering the full HTTP body first.
/// Frames raw bytes on `0x0A` (`\n`) so multi-byte UTF-8 codepoints split across TCP chunks never corrupt.
pub(crate) struct IncrementalSseAggregator {
    pub(crate) provider_label: String,
    pub(crate) extract_openai_usage_fn: fn(&Value) -> Option<ProviderTokenUsage>,
    max_total_bytes: usize,
    total_bytes: usize,
    line_buf: Vec<u8>,
    current_event: Option<String>,
    data_buf: String,
    has_data: bool,
    overflowed: bool,
    pub(crate) text_acc: String,
    pub(crate) thought_fallback: String,
    pub(crate) finish_reason: Option<String>,
    pub(crate) tool_map: BTreeMap<usize, ToolSlot>,
    pub(crate) item_id_to_index: BTreeMap<String, usize>,
    pub(crate) latest_usage: Option<ProviderTokenUsage>,
    anthropic_uncached_in_tokens: usize,
    anthropic_in_tokens: usize,
    anthropic_cache_read: usize,
    anthropic_cache_create: usize,
    anthropic_cache_create_1h: usize,
    anthropic_out_tokens: usize,
    anthropic_reported_cost_usd: Option<f64>,
    saw_anthropic_usage: bool,
    pub(crate) completed_override: Option<ProviderResponse>,
    use_fast_delta: bool,
    saw_terminal_marker: bool,
    saw_truncated_json_frame: bool,
    ingested_frames: u64,
}

impl IncrementalSseAggregator {
    pub(crate) fn new(
        provider_label: &str,
        extract_openai_usage_fn: fn(&Value) -> Option<ProviderTokenUsage>,
        max_total_bytes: usize,
    ) -> Self {
        Self {
            provider_label: provider_label.to_string(),
            extract_openai_usage_fn,
            max_total_bytes,
            total_bytes: 0,
            line_buf: Vec::with_capacity(512),
            current_event: None,
            data_buf: String::with_capacity(1024),
            has_data: false,
            overflowed: false,
            text_acc: String::with_capacity(2048),
            thought_fallback: String::new(),
            finish_reason: None,
            tool_map: BTreeMap::new(),
            item_id_to_index: BTreeMap::new(),
            latest_usage: None,
            anthropic_uncached_in_tokens: 0,
            anthropic_in_tokens: 0,
            anthropic_cache_read: 0,
            anthropic_cache_create: 0,
            anthropic_cache_create_1h: 0,
            anthropic_out_tokens: 0,
            anthropic_reported_cost_usd: None,
            saw_anthropic_usage: false,
            completed_override: None,
            use_fast_delta: true,
            saw_terminal_marker: false,
            saw_truncated_json_frame: false,
            ingested_frames: 0,
        }
    }

    /// Untruncated byte-level semantic progress signature across text, reasoning, and ALL tool slots.
    /// Prevents false-positive idle timeouts when streaming responses exceed the 2,400-char UI preview cap.
    pub(crate) fn semantic_progress_signature(&self) -> (usize, usize, usize, usize) {
        let total_tool_bytes: usize = self.tool_map.values().map(|slot| slot.2.len()).sum();
        (
            self.text_acc.len(),
            self.thought_fallback.len(),
            total_tool_bytes,
            self.tool_map.len(),
        )
    }

    pub(crate) fn stream_snapshot(&self) -> (Option<String>, Option<String>, usize) {
        let text_preview = if !self.text_acc.trim().is_empty() {
            Some(
                crate::plumbing::text_tokens::safe_utf8_prefix(self.text_acc.trim(), 2400)
                    .to_string(),
            )
        } else if !self.thought_fallback.trim().is_empty() {
            Some(
                crate::plumbing::text_tokens::safe_utf8_prefix(self.thought_fallback.trim(), 1200)
                    .to_string(),
            )
        } else {
            None
        };
        let (tool_name, tool_bytes) = self
            .tool_map
            .values()
            .last()
            .filter(|slot| !slot.1.trim().is_empty())
            .map(|slot| (Some(slot.1.clone()), slot.2.len()))
            .unwrap_or((None, 0));
        (text_preview, tool_name, tool_bytes)
    }

    pub(crate) fn stream_diff_preview(&self) -> Option<(Option<String>, String)> {
        let slot = self.tool_map.values().last()?;
        crate::plumbing::json_repair::synthesize_streaming_tool_diff(&slot.1, &slot.2)
    }

    pub(crate) fn push_bytes(&mut self, bytes: &[u8]) -> Result<(), ProviderError> {
        self.total_bytes = self.total_bytes.saturating_add(bytes.len());
        if self.total_bytes > self.max_total_bytes {
            return Err(ProviderError::Transport(format!(
                "HTTP response body exceeded {}-byte safety cap",
                self.max_total_bytes
            )));
        }

        let mut start = 0usize;
        while let Some(rel_idx) = bytes[start..].iter().position(|&b| b == b'\n') {
            let idx = start + rel_idx;
            let slice = &bytes[start..idx];
            if self.line_buf.is_empty() {
                if !self.has_data
                    && !self.overflowed
                    && self.current_event.is_none()
                    && slice.starts_with(b"data:")
                {
                    let next = &bytes[idx + 1..];
                    if next.starts_with(b"\n") || next.starts_with(b"\r\n") {
                        let skip = if next.starts_with(b"\r\n") { 2 } else { 1 };
                        let payload = slice[5..].strip_prefix(b" ").unwrap_or(&slice[5..]);
                        let payload = payload.strip_suffix(b"\r").unwrap_or(payload);
                        if payload.len() <= MAX_SSE_EVENT_DATA_BYTES {
                            if let Ok(s) = std::str::from_utf8(payload) {
                                let trimmed = s.trim();
                                if trimmed == "[DONE]" {
                                    self.saw_terminal_marker = true;
                                } else if !trimmed.is_empty() {
                                    self.ingest_frame(None, trimmed)?;
                                }
                                start = idx + 1 + skip;
                                continue;
                            }
                        }
                    }
                }
                self.process_raw_line(slice)?;
            } else {
                self.line_buf.extend_from_slice(slice);
                let mut taken = std::mem::take(&mut self.line_buf);
                let res = self.process_raw_line(&taken);
                taken.clear();
                self.line_buf = taken;
                res?;
            }
            start = idx + 1;
        }
        if start < bytes.len() {
            self.line_buf.extend_from_slice(&bytes[start..]);
        }
        Ok(())
    }

    fn process_raw_line(&mut self, raw: &[u8]) -> Result<(), ProviderError> {
        let trimmed_cr = raw.strip_suffix(b"\r").unwrap_or(raw);
        match std::str::from_utf8(trimmed_cr) {
            Ok(line) => self.process_line(line),
            Err(_) => {
                let lossy = String::from_utf8_lossy(trimmed_cr);
                self.process_line(&lossy)
            }
        }
    }

    fn process_line(&mut self, line: &str) -> Result<(), ProviderError> {
        if line.is_empty() {
            return self.flush_event();
        }
        if line.starts_with(':') {
            return Ok(());
        }
        let (field, raw_val) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => {
                if self.has_data || self.overflowed {
                    self.flush_event()?;
                }
                self.current_event = Some(raw_val.trim().to_string());
            }
            "data" => {
                if raw_val.trim() == "[DONE]" {
                    self.saw_terminal_marker = true;
                    return self.flush_event();
                }
                if self.has_data && !self.overflowed {
                    let trimmed_buf = self.data_buf.trim();
                    if (trimmed_buf.ends_with('}') || trimmed_buf.ends_with(']'))
                        && serde_json::from_str::<IgnoredAny>(trimmed_buf).is_ok()
                    {
                        self.flush_event()?;
                    }
                }
                if self.overflowed {
                    return Ok(());
                }
                let needed = raw_val.len() + usize::from(self.has_data);
                if self.data_buf.len() + needed > MAX_SSE_EVENT_DATA_BYTES {
                    self.overflowed = true;
                    self.data_buf.clear();
                    return Ok(());
                }
                if self.has_data {
                    self.data_buf.push('\n');
                }
                self.data_buf.push_str(raw_val);
                self.has_data = true;
            }
            _ => {}
        }
        Ok(())
    }

    fn flush_event(&mut self) -> Result<(), ProviderError> {
        let event = self.current_event.take();
        let had_data = self.has_data;
        let overflowed = self.overflowed;
        self.has_data = false;
        self.overflowed = false;

        if overflowed {
            self.data_buf.clear();
            return Err(ProviderError::Transport(format!(
                "SSE event exceeded {MAX_SSE_EVENT_DATA_BYTES} byte frame cap"
            )));
        }
        if !had_data {
            self.data_buf.clear();
            return Ok(());
        }
        let mut raw_data = std::mem::take(&mut self.data_buf);
        let trimmed = raw_data.trim();
        let res = if trimmed.is_empty() {
            Ok(())
        } else if trimmed == "[DONE]" {
            self.saw_terminal_marker = true;
            Ok(())
        } else {
            self.ingest_frame(event.as_deref(), trimmed)
        };
        raw_data.clear();
        self.data_buf = raw_data;
        res
    }

    fn try_ingest_fast_delta(&mut self, frame_event: Option<&str>, raw_data: &str) -> bool {
        let Ok(fast) = serde_json::from_str::<SseFastFrame<'_>>(raw_data) else {
            return false;
        };
        if fast.error.is_some()
            || fast.usage.is_some()
            || fast.usage_metadata.is_some()
            || fast.candidates.is_some()
        {
            return false;
        }
        let ev_type = fast.ev_type.as_deref().or(frame_event).unwrap_or("");
        match ev_type {
            "content_block_delta" => {
                let idx = fast.index.unwrap_or(0);
                if let Some(FastDelta::Anthropic {
                    kind: Some(k),
                    text,
                    partial_json,
                }) = fast.delta
                {
                    match k.as_ref() {
                        "text_delta" => {
                            if let Some(t) = text {
                                self.text_acc.push_str(&t);
                            }
                            return true;
                        }
                        "input_json_delta" => {
                            if let Some(pj) = partial_json {
                                let entry = self.tool_map.entry(idx).or_insert_with(|| {
                                    (
                                        format!("toolu_{}", idx + 1),
                                        String::new(),
                                        String::new(),
                                        None,
                                    )
                                });
                                entry.2.push_str(&pj);
                            }
                            return true;
                        }
                        _ => return false,
                    }
                }
                false
            }
            "response.output_text.delta" => {
                if let Some(FastDelta::Str(d)) = fast.delta {
                    self.text_acc.push_str(&d);
                    return true;
                }
                false
            }
            "response.function_call_arguments.delta" => {
                if let Some(FastDelta::Str(d)) = fast.delta {
                    let idx = fast
                        .output_index
                        .or_else(|| {
                            fast.item_id
                                .as_deref()
                                .and_then(|id| self.item_id_to_index.get(id).copied())
                        })
                        .unwrap_or(0);
                    let entry = self.tool_map.entry(idx).or_insert_with(|| {
                        (
                            format!("call_{}", idx + 1),
                            String::new(),
                            String::new(),
                            None,
                        )
                    });
                    entry.2.push_str(&d);
                    return true;
                }
                false
            }
            "" => {
                if let Some(Some(choice)) = fast.choices.map(|c| c.0) {
                    if choice.message.is_some() {
                        return false;
                    }
                    if let Some(fr) = choice.finish_reason.as_deref().filter(|s| !s.is_empty()) {
                        self.saw_terminal_marker = true;
                        self.finish_reason = Some(fr.to_string());
                    }
                    if let Some(delta) = choice.delta {
                        if delta.tool_calls.is_some() {
                            return false;
                        }
                        if let Some(txt) = delta.content {
                            self.text_acc.push_str(&txt);
                        }
                        if let Some(rc) = delta.reasoning_content.or(delta.reasoning) {
                            self.thought_fallback.push_str(&rc);
                        }
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn ingest_frame(
        &mut self,
        frame_event: Option<&str>,
        raw_data: &str,
    ) -> Result<(), ProviderError> {
        if self.completed_override.is_some() {
            return Ok(());
        }
        if self.use_fast_delta && self.try_ingest_fast_delta(frame_event, raw_data) {
            self.ingested_frames = self.ingested_frames.saturating_add(1);
            return Ok(());
        }
        let Ok(chunk) = serde_json::from_str::<Value>(raw_data) else {
            let trimmed = raw_data.trim_start();
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                self.saw_truncated_json_frame = true;
            }
            return Ok(());
        };
        self.ingested_frames = self.ingested_frames.saturating_add(1);
        let ev_type = chunk
            .get("type")
            .and_then(Value::as_str)
            .or(frame_event)
            .unwrap_or("");
        if let Some(fr) = chunk
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            .or_else(|| chunk.pointer("/candidates/0/finishReason").and_then(Value::as_str))
            .or_else(|| (ev_type == "message_delta").then(|| chunk.pointer("/delta/stop_reason").and_then(Value::as_str)).flatten())
            .or_else(|| (ev_type == "response.incomplete").then_some("length"))
            .filter(|s| !s.is_empty())
        {
            self.finish_reason = Some(fr.to_string());
        }
        if matches!(
            ev_type,
            "message_stop" | "response.completed" | "response.incomplete"
        ) || chunk
            .pointer("/choices/0/finish_reason")
            .is_some_and(|v| !v.is_null())
            || chunk
                .pointer("/candidates/0/finishReason")
                .is_some_and(|v| !v.is_null())
            || (ev_type == "message_delta"
                && chunk
                    .pointer("/delta/stop_reason")
                    .is_some_and(|v| !v.is_null()))
        {
            self.saw_terminal_marker = true;
        }

        if let Some(err) = classify_stream_or_response_error(&chunk, ev_type, raw_data) {
            return Err(err);
        }

        // 1. Anthropic Messages SSE
        if matches!(
            ev_type,
            "message_start" | "content_block_start" | "content_block_delta" | "message_delta"
        ) {
            match ev_type {
                "message_start" => {
                    if let Some(u) = chunk.get("message").and_then(|m| m.get("usage")) {
                        let uncached =
                            u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0) as usize;
                        let cr = u
                            .get("cache_read_input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as usize;
                        let cc = u
                            .get("cache_creation_input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as usize;
                        let cc_1h = extract_anthropic_cache_1h_tokens(u).min(cc);
                        self.anthropic_uncached_in_tokens = uncached;
                        self.anthropic_in_tokens = uncached
                            .saturating_add(cr)
                            .saturating_add(cc);
                        self.anthropic_cache_read = cr;
                        self.anthropic_cache_create = cc;
                        self.anthropic_cache_create_1h = cc_1h;
                        self.anthropic_out_tokens =
                            u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0) as usize;
                        if let Some(c) = extract_provider_reported_cost(u) {
                            self.anthropic_reported_cost_usd = Some(c);
                        }
                        self.saw_anthropic_usage = true;
                    }
                }
                "content_block_start" => {
                    let idx = chunk.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    if let Some(cb) = chunk.get("content_block") {
                        match cb.get("type").and_then(Value::as_str) {
                            Some("tool_use") => {
                                let id = cb
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let name = cb
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let entry = self.tool_map.entry(idx).or_insert_with(|| {
                                    (
                                        format!("toolu_{}", idx + 1),
                                        String::new(),
                                        String::new(),
                                        None,
                                    )
                                });
                                if !id.is_empty() {
                                    entry.0 = id;
                                }
                                if !name.is_empty() {
                                    entry.1 = name;
                                }
                            }
                            Some("text") => {
                                if let Some(t) = cb.get("text").and_then(Value::as_str) {
                                    self.text_acc.push_str(t);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "content_block_delta" => {
                    let idx = chunk.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    if let Some(delta) = chunk.get("delta") {
                        match delta.get("type").and_then(Value::as_str) {
                            Some("text_delta") => {
                                if let Some(t) = delta.get("text").and_then(Value::as_str) {
                                    self.text_acc.push_str(t);
                                }
                            }
                            Some("input_json_delta") => {
                                if let Some(pj) = delta.get("partial_json").and_then(Value::as_str)
                                {
                                    let entry = self.tool_map.entry(idx).or_insert_with(|| {
                                        (
                                            format!("toolu_{}", idx + 1),
                                            String::new(),
                                            String::new(),
                                            None,
                                        )
                                    });
                                    entry.2.push_str(pj);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "message_delta" => {
                    if let Some(u) = chunk.get("usage") {
                        if let Some(out) = u.get("output_tokens").and_then(Value::as_u64) {
                            self.anthropic_out_tokens = out as usize;
                            self.saw_anthropic_usage = true;
                        }
                        if let Some(c) = extract_provider_reported_cost(u) {
                            self.anthropic_reported_cost_usd = Some(c);
                            self.saw_anthropic_usage = true;
                        }
                        if u.get("input_tokens").is_some()
                            || u.get("cache_read_input_tokens").is_some()
                            || u.get("cache_creation_input_tokens").is_some()
                        {
                            let uncached = u
                                .get("input_tokens")
                                .and_then(Value::as_u64)
                                .map(|v| v as usize)
                                .unwrap_or(self.anthropic_uncached_in_tokens);
                            let cr = u
                                .get("cache_read_input_tokens")
                                .and_then(Value::as_u64)
                                .map(|v| v as usize)
                                .unwrap_or(self.anthropic_cache_read);
                            let cc = u
                                .get("cache_creation_input_tokens")
                                .and_then(Value::as_u64)
                                .map(|v| v as usize)
                                .unwrap_or(self.anthropic_cache_create);
                            let cc_1h = if u.get("cache_creation").is_some() {
                                extract_anthropic_cache_1h_tokens(u).min(cc)
                            } else {
                                self.anthropic_cache_create_1h.min(cc)
                            };
                            let total_in = uncached.saturating_add(cr).saturating_add(cc);
                            if total_in > 0 {
                                self.anthropic_uncached_in_tokens = uncached;
                                self.anthropic_in_tokens = total_in;
                                self.anthropic_cache_read = cr;
                                self.anthropic_cache_create = cc;
                                self.anthropic_cache_create_1h = cc_1h;
                                self.saw_anthropic_usage = true;
                            }
                        }
                    }
                }
                _ => {}
            }
            return Ok(());
        }

        // 2. OpenAI Responses API SSE (`response.*`)
        if ev_type.starts_with("response.") {
            return self.ingest_openai_responses_event(ev_type, &chunk);
        }

        // 3. Google Gemini SSE (`candidates[0]` and/or trailing `usageMetadata`-only chunks)
        let gemini_cand = chunk
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|a| a.first());
        let gemini_um = chunk.get("usageMetadata");
        if gemini_cand.is_some() || gemini_um.is_some() {
            return self.ingest_gemini_chunk(gemini_cand, gemini_um);
        }

        // 4. OpenAI Chat Completions SSE (`choices[0].delta`)
        self.ingest_openai_chat_chunk(&chunk);
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<ProviderResponse, ProviderError> {
        if !self.line_buf.is_empty() {
            let trailing = std::mem::take(&mut self.line_buf);
            self.process_raw_line(&trailing)?;
        }
        self.flush_event()?;

        if let Some(early) = self.completed_override {
            return Ok(early);
        }

        if self.saw_anthropic_usage {
            let clamped_cached = self.anthropic_cache_read.min(self.anthropic_in_tokens);
            let clamped_cc = self
                .anthropic_cache_create
                .min(self.anthropic_in_tokens.saturating_sub(clamped_cached));
            self.latest_usage = Some(ProviderTokenUsage {
                prompt_tokens: self.anthropic_in_tokens,
                completion_tokens: self.anthropic_out_tokens,
                cached_prompt_tokens: clamped_cached,
                reasoning_tokens: 0,
                cache_creation_tokens: clamped_cc,
                cache_creation_1h_tokens: self.anthropic_cache_create_1h.min(clamped_cc),
                provider_reported_cost_usd: self.anthropic_reported_cost_usd,
                accumulated_round_cost_usd: None,
                is_exact: true,
            });
        }

        let tool_calls: Vec<ToolCall> = self
            .tool_map
            .into_values()
            .filter(|(_, name, _, _)| !name.is_empty())
            .map(|(id, name, args, thought_signature)| ToolCall {
                id,
                r#type: "function".to_string(),
                function: ToolCallFunction {
                    name,
                    arguments: if args.is_empty() {
                        "{}".to_string()
                    } else {
                        args
                    },
                },
                thought_signature,
            })
            .collect();

        let captured_reasoning =
            (!self.thought_fallback.is_empty()).then(|| self.thought_fallback.clone());
        let reasoning_only_fallback =
            self.text_acc.is_empty() && tool_calls.is_empty() && !self.thought_fallback.is_empty();
        if reasoning_only_fallback {
            self.text_acc = self.thought_fallback;
        }

        // G181: Detect fragile-stream mid-connection drops & truncated JSON/tool-call frames
        // so `complete_round_with_backoff` retries cleanly instead of emitting broken replies!
        if self.ingested_frames == 0 && self.text_acc.is_empty() && tool_calls.is_empty() {
            return Err(ProviderError::Transport(
                "PREMATURE_STREAM_EOF: SSE stream closed with 0 valid frames before producing output"
                    .to_string(),
            ));
        }
        if self.saw_truncated_json_frame && !self.saw_terminal_marker {
            return Err(ProviderError::Transport(
                "PREMATURE_STREAM_EOF: SSE connection truncated mid-JSON frame before terminal marker"
                    .to_string(),
            ));
        }
        if !self.saw_terminal_marker
            && tool_calls.iter().any(|tc| {
                let raw = tc.function.arguments.trim();
                !raw.is_empty() && serde_json::from_str::<IgnoredAny>(raw).is_err()
            })
        {
            return Err(ProviderError::Transport(
                "PREMATURE_STREAM_EOF: SSE stream dropped mid-tool-call arguments before completion"
                    .to_string(),
            ));
        }

        let mut resp =
            finalize_provider_response(Some(self.text_acc), tool_calls, &self.provider_label);
        resp.reasoning_content = captured_reasoning;
        resp.finish_reason = self.finish_reason;
        resp.reasoning_only_fallback = reasoning_only_fallback;
        resp.usage = self.latest_usage;
        Ok(resp)
    }
}

/// Unified multi-dialect SSE stream parser supporting OpenAI Chat Completions,
/// OpenAI `/v1/responses`, Anthropic `/v1/messages`, and Google Gemini SSE streams.
pub(crate) fn parse_multidialect_sse_stream(
    raw_sse: &str,
    provider_label: &str,
    extract_openai_usage_fn: fn(&Value) -> Option<ProviderTokenUsage>,
) -> Result<ProviderResponse, ProviderError> {
    let mut agg =
        IncrementalSseAggregator::new(provider_label, extract_openai_usage_fn, usize::MAX);
    agg.push_bytes(raw_sse.as_bytes())?;
    agg.finish()
}

#[cfg(test)]
pub(crate) fn parse_multidialect_sse_stream_value_only(
    raw_sse: &str,
    provider_label: &str,
    extract_openai_usage_fn: fn(&Value) -> Option<ProviderTokenUsage>,
) -> Result<ProviderResponse, ProviderError> {
    let mut agg =
        IncrementalSseAggregator::new(provider_label, extract_openai_usage_fn, usize::MAX);
    agg.use_fast_delta = false;
    agg.push_bytes(raw_sse.as_bytes())?;
    agg.finish()
}

#[cfg(test)]
mod semantic_progress_tests {
    use super::*;

    #[test]
    fn semantic_progress_signature_keeps_advancing_past_preview_truncation_cap() {
        let mut agg = IncrementalSseAggregator::new("openai-codex", |_v| None, 1024 * 1024);
        let frame_a = format!("data: {{\"type\":\"response.output_text.delta\",\"delta\":\"{}\"}}\n\n", "x".repeat(2_600));
        agg.push_bytes(frame_a.as_bytes()).unwrap();
        let sig_a = agg.semantic_progress_signature();
        let frame_b = format!("data: {{\"type\":\"response.output_text.delta\",\"delta\":\"{}\"}}\n\n", "y".repeat(500));
        agg.push_bytes(frame_b.as_bytes()).unwrap();
        let sig_b = agg.semantic_progress_signature();
        assert_eq!((sig_a.0, sig_b.0), (2_600, 3_100));
        assert_ne!(sig_a, sig_b, "semantic signature must never freeze at 2,400-char preview cap");
    }
}
