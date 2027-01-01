// [LAYER: INFRASTRUCTURE]
use crate::domain::types::tick_result::{ProviderError, ProviderTokenUsage};
use crate::infrastructure::response_json_parsers::{
    extract_provider_reported_cost, extract_responses_usage, parse_responses_json,
};
use crate::infrastructure::sse_and_response_parsers::IncrementalSseAggregator;
use crate::plumbing::json_repair::{
    accumulate_streaming_tool_name, compute_streaming_arguments_delta,
};
use serde_json::Value;

impl IncrementalSseAggregator {
    pub(crate) fn ingest_openai_responses_event(
        &mut self,
        ev_type: &str,
        chunk: &Value,
    ) -> Result<(), ProviderError> {
        match ev_type {
            "response.output_text.delta" => {
                if let Some(d) = chunk.get("delta").and_then(Value::as_str) {
                    self.text_acc.push_str(d);
                }
            }
            "response.output_item.added" | "response.output_item.done" => {
                let idx = chunk
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                if let Some(item) = chunk.get("item") {
                    if item.get("type").and_then(Value::as_str) == Some("function_call") {
                        let call_id = item
                            .get("call_id")
                            .or_else(|| item.get("id"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if let Some(item_id) = item.get("id").and_then(Value::as_str) {
                            self.item_id_to_index.insert(item_id.to_string(), idx);
                        }
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let entry = self.tool_map.entry(idx).or_insert_with(|| {
                            (
                                format!("call_{}", idx + 1),
                                String::new(),
                                String::new(),
                                None,
                            )
                        });
                        if !call_id.is_empty() {
                            entry.0 = call_id;
                        }
                        if !name.is_empty() {
                            entry.1 = name;
                        }
                        match item.get("arguments") {
                            Some(Value::String(s)) if !s.is_empty() => entry.2 = s.clone(),
                            Some(other) if !other.is_string() && !other.is_null() => {
                                entry.2 = other.to_string()
                            }
                            _ => {}
                        }
                    }
                }
            }
            "response.function_call_arguments.delta" => {
                let idx = chunk
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .map(|v| v as usize)
                    .or_else(|| {
                        chunk
                            .get("item_id")
                            .and_then(Value::as_str)
                            .and_then(|id| self.item_id_to_index.get(id).copied())
                    })
                    .unwrap_or(0);
                if let Some(d) = chunk.get("delta").and_then(Value::as_str) {
                    let entry = self.tool_map.entry(idx).or_insert_with(|| {
                        (
                            format!("call_{}", idx + 1),
                            String::new(),
                            String::new(),
                            None,
                        )
                    });
                    entry.2.push_str(d);
                }
            }
            "response.function_call_arguments.done" => {
                let idx = chunk
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .map(|v| v as usize)
                    .or_else(|| {
                        chunk
                            .get("item_id")
                            .and_then(Value::as_str)
                            .and_then(|id| self.item_id_to_index.get(id).copied())
                    })
                    .unwrap_or(0);
                if let Some(args) = chunk
                    .get("arguments")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    let entry = self.tool_map.entry(idx).or_insert_with(|| {
                        (
                            format!("call_{}", idx + 1),
                            String::new(),
                            String::new(),
                            None,
                        )
                    });
                    if entry.2.is_empty() {
                        entry.2 = args.to_string();
                    }
                }
            }
            "response.completed" | "response.done" | "response.incomplete" => {
                if let Some(resp_obj) = chunk.get("response") {
                    if let Some(u) = extract_responses_usage(resp_obj) {
                        self.latest_usage = Some(u);
                    }
                    if self.text_acc.is_empty() && self.tool_map.is_empty() {
                        self.completed_override =
                            Some(parse_responses_json(resp_obj, &self.provider_label)?);
                        return Ok(());
                    }
                    if self.tool_map.is_empty() {
                        if let Some(output) = resp_obj.get("output").and_then(Value::as_array) {
                            for (idx, item) in output.iter().enumerate() {
                                if item.get("type").and_then(Value::as_str) == Some("function_call")
                                {
                                    let cid = item
                                        .get("call_id")
                                        .or_else(|| item.get("id"))
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_string();
                                    let name = item
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_string();
                                    let args = match item.get("arguments") {
                                        Some(Value::String(s)) => s.clone(),
                                        Some(other) if !other.is_null() => other.to_string(),
                                        _ => "{}".to_string(),
                                    };
                                    if !name.is_empty() {
                                        self.tool_map.insert(
                                            idx,
                                            (
                                                if cid.is_empty() {
                                                    format!("call_{}", idx + 1)
                                                } else {
                                                    cid
                                                },
                                                name,
                                                args,
                                                None,
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn ingest_gemini_chunk(
        &mut self,
        gemini_cand: Option<&Value>,
        gemini_um: Option<&Value>,
    ) -> Result<(), ProviderError> {
        if let Some(cand) = gemini_cand {
            if let Some(parts) = cand.pointer("/content/parts").and_then(Value::as_array) {
                for part in parts {
                    let is_thought = part.get("thought").and_then(Value::as_bool) == Some(true);
                    if let Some(t) = part.get("text").and_then(Value::as_str) {
                        if is_thought {
                            self.thought_fallback.push_str(t);
                        } else {
                            self.text_acc.push_str(t);
                        }
                    }
                    if let Some(fc) = part.get("functionCall") {
                        let name = fc
                            .get("name")
                            .and_then(Value::as_str)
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
                            let next_idx = self.tool_map.len();
                            self.tool_map.insert(
                                next_idx,
                                (format!("gemini_call_{}", next_idx + 1), name, args, sig),
                            );
                        }
                    }
                }
            }
            if let Some(reason) = cand.get("finishReason").and_then(Value::as_str) {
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
        if let Some(um) = gemini_um {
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
            self.latest_usage = Some(ProviderTokenUsage {
                prompt_tokens,
                completion_tokens: candidates_tokens.saturating_add(thoughts_tokens),
                cached_prompt_tokens: cached_tokens.min(prompt_tokens),
                reasoning_tokens: thoughts_tokens,
                cache_creation_tokens: 0,
                cache_creation_1h_tokens: 0,
                provider_reported_cost_usd: extract_provider_reported_cost(um),
                accumulated_round_cost_usd: None,
                is_exact: true,
            });
        }
        Ok(())
    }

    pub(crate) fn ingest_openai_chat_chunk(&mut self, chunk: &Value) {
        if let Some(u) = (self.extract_openai_usage_fn)(chunk) {
            self.latest_usage = Some(u);
        }
        if let Some(choice) = chunk
            .get("choices")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
        {
            let delta = choice
                .get("delta")
                .or_else(|| choice.get("message"))
                .unwrap_or(choice);
            if let Some(txt) = delta.get("content").and_then(|v| v.as_str()) {
                self.text_acc.push_str(txt);
            }
            if let Some(rc) = delta
                .get("reasoning_content")
                .or_else(|| delta.get("reasoning"))
                .and_then(|v| v.as_str())
            {
                self.thought_fallback.push_str(rc);
            }
            if let Some(tcs) = delta.get("tool_calls").and_then(|v| v.as_array()) {
                for (i, tc) in tcs.iter().enumerate() {
                    let idx = tc
                        .get("index")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize)
                        .unwrap_or(i);
                    let entry = self.tool_map.entry(idx).or_insert_with(|| {
                        (
                            format!("call_{}", idx + 1),
                            String::new(),
                            String::new(),
                            None,
                        )
                    });
                    if let Some(id) = tc
                        .get("id")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        entry.0 = id.to_string();
                    }
                    if let Some(sig) = tc
                        .pointer("/extra_content/google/thought_signature")
                        .or_else(|| tc.pointer("/extra_content/google/thoughtSignature"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        entry.3 = Some(sig.to_string());
                    }
                    if let Some(func) = tc.get("function") {
                        if let Some(name_chunk) = func.get("name").and_then(|v| v.as_str()) {
                            entry.1 = accumulate_streaming_tool_name(&entry.1, name_chunk);
                        }
                        match func.get("arguments") {
                            Some(Value::String(arg_chunk)) => {
                                let (_, next_acc) =
                                    compute_streaming_arguments_delta(&entry.2, arg_chunk);
                                entry.2 = next_acc;
                            }
                            Some(other) if !other.is_string() && !other.is_null() => {
                                let (_, next_acc) =
                                    compute_streaming_arguments_delta(&entry.2, &other.to_string());
                                entry.2 = next_acc;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}
