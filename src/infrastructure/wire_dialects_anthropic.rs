// [LAYER: INFRASTRUCTURE]
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::tick_result::ProviderRequest;
use crate::infrastructure::reasoning_shaper::is_claude_thinking_capable;
use crate::plumbing::schema_and_sse::sanitize_tool_schema;
use serde_json::{json, Value};
use std::borrow::Cow;

const SYNTHETIC_TOOL_INTERRUPT_NOTE: &str =
    "[interrupted: missing tool_result synthesized for protocol continuity]";

/// Zero-allocation fast-path continuity check: returns `false` when `raw` already obeys all
/// tool-call / tool-result protocol invariants (99%+ of healthy LLM rounds), enabling
/// `normalize_transcript_tool_continuity_cow` to return `Cow::Borrowed(raw)` with 0 clones!
#[inline]
pub fn transcript_needs_continuity_normalization(raw: &[SessionMessage]) -> bool {
    // Fixed stack array covers up to 32 parallel tool calls per round with 0 heap allocations.
    let mut pending: [&str; 32] = [""; 32];
    let mut pending_len: usize = 0;

    for msg in raw {
        match msg.role {
            Role::System => {
                if pending_len > 0 {
                    return true;
                }
            }
            Role::Tool => {
                if pending_len == 0 {
                    return true;
                }
                let Some(cid) = msg.tool_call_id.as_deref().filter(|s| !s.is_empty()) else {
                    return true;
                };
                if msg.name.as_deref().unwrap_or("").is_empty() {
                    return true;
                }
                if let Some(pos) = pending[..pending_len].iter().position(|&pid| pid == cid) {
                    pending[pos] = pending[pending_len - 1];
                    pending_len -= 1;
                } else {
                    return true;
                }
            }
            Role::User => {
                if pending_len > 0 {
                    return true;
                }
            }
            Role::Assistant => {
                if pending_len > 0 {
                    return true;
                }
                if let Some(calls) = msg.tool_calls.as_deref().filter(|c| !c.is_empty()) {
                    if calls.len() > pending.len() {
                        return true;
                    }
                    for tc in calls {
                        if tc.id.trim().is_empty() {
                            return true;
                        }
                        pending[pending_len] = tc.id.as_str();
                        pending_len += 1;
                    }
                }
            }
        }
    }
    pending_len > 0
}

/// Zero-allocation borrow-first bidirectional tool-call/result continuity normalizer.
/// Returns `Cow::Borrowed(raw)` (0 heap allocations!) on already-valid transcripts, and only
/// allocates repaired copies when dangling tool calls, orphan tool outputs, or mid-round system
/// notes are actually present.
pub fn normalize_transcript_tool_continuity_cow(raw: &[SessionMessage]) -> Cow<'_, [SessionMessage]> {
    if !transcript_needs_continuity_normalization(raw) {
        return Cow::Borrowed(raw);
    }
    Cow::Owned(normalize_transcript_tool_continuity(raw))
}

/// Repairs bidirectional tool-call / tool-result protocol continuity across all 4 wire dialects:
/// 1. Synthesizes missing `Role::Tool` outputs for dangling `Assistant.tool_calls` (after cancellation/failover).
/// 2. Converts orphaned `Role::Tool` outputs (after `/rewind` truncation or compaction) into `Role::User` context.
/// 3. Defers mid-round `Role::System` notes until pending `tool_calls` resolve so `tool` messages remain contiguous.
pub(crate) fn normalize_transcript_tool_continuity(raw: &[SessionMessage]) -> Vec<SessionMessage> {
    let mut out = Vec::with_capacity(raw.len() + 2);
    let mut pending_calls: Vec<(String, String)> = Vec::new();
    let mut deferred_system: Vec<SessionMessage> = Vec::new();

    let flush_dangling = |out: &mut Vec<SessionMessage>,
                          pending: &mut Vec<(String, String)>,
                          deferred_sys: &mut Vec<SessionMessage>| {
        for (id, name) in pending.drain(..) {
            out.push(SessionMessage::tool_result(
                id,
                name,
                SYNTHETIC_TOOL_INTERRUPT_NOTE,
            ));
        }
        out.append(deferred_sys);
    };

    for msg in raw {
        match msg.role {
            Role::System => {
                if !pending_calls.is_empty() {
                    deferred_system.push(msg.clone());
                } else {
                    out.push(msg.clone());
                }
            }
            Role::Tool => {
                let matched_pos =
                    if let Some(cid) = msg.tool_call_id.as_deref().filter(|s| !s.is_empty()) {
                        pending_calls.iter().position(|(pid, _)| pid == cid)
                    } else if !pending_calls.is_empty() {
                        Some(0)
                    } else {
                        None
                    };

                if let Some(pos) = matched_pos {
                    let (matched_id, matched_name) = pending_calls.remove(pos);
                    let mut normalized = msg.clone();
                    if normalized.tool_call_id.as_deref().unwrap_or("").is_empty() {
                        normalized.tool_call_id = Some(matched_id);
                    }
                    if normalized.name.as_deref().unwrap_or("").is_empty() {
                        normalized.name = Some(matched_name);
                    }
                    out.push(normalized);
                    if pending_calls.is_empty() && !deferred_system.is_empty() {
                        out.append(&mut deferred_system);
                    }
                } else {
                    if !pending_calls.is_empty() {
                        flush_dangling(&mut out, &mut pending_calls, &mut deferred_system);
                    }
                    let label = msg
                        .name
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("tool");
                    out.push(SessionMessage::new(
                        Role::User,
                        format!(
                            "<tool_output_context name=\"{label}\">\n{}\n</tool_output_context>",
                            msg.content
                        ),
                    ));
                }
            }
            Role::User => {
                if !pending_calls.is_empty() {
                    flush_dangling(&mut out, &mut pending_calls, &mut deferred_system);
                }
                out.push(msg.clone());
            }
            Role::Assistant => {
                if !pending_calls.is_empty() {
                    flush_dangling(&mut out, &mut pending_calls, &mut deferred_system);
                }
                let mut norm_msg = msg.clone();
                if let Some(calls) = norm_msg.tool_calls.as_mut().filter(|c| !c.is_empty()) {
                    for (idx, tc) in calls.iter_mut().enumerate() {
                        if tc.id.trim().is_empty() {
                            tc.id = format!("call_{}", idx + 1);
                        }
                        pending_calls.push((tc.id.clone(), tc.function.name.clone()));
                    }
                }
                out.push(norm_msg);
            }
        }
    }

    if !pending_calls.is_empty() {
        flush_dangling(&mut out, &mut pending_calls, &mut deferred_system);
    } else if !deferred_system.is_empty() {
        out.append(&mut deferred_system);
    }

    out
}

/// Builds an Anthropic `/v1/messages` payload with:
/// 1. Leading `Role::System` in top-level `system` (`cache_control: ephemeral`); mid-transcript `System` projected in-place onto `user`!
/// 2. Consecutive `Role::Tool` coalescing into a single `user` `tool_result` array!
/// 3. Automatic dangling `tool_use` repair (preventing HTTP 400 after cancelled/compacted turns)!
/// 4. Adaptive/budget `thinking` + `output_config.effort` when `reasoning_effort` is configured!
pub(crate) fn build_anthropic_messages_payload(
    provider_name: &str,
    endpoint: &str,
    req: &ProviderRequest,
) -> Value {
    let normalized_messages = normalize_transcript_tool_continuity_cow(&req.messages);
    let mut system_parts = Vec::new();
    let mut messages: Vec<Value> = Vec::new();
    let mut conversation_started = false;

    for m in normalized_messages.iter() {
        match m.role {
            Role::System if !m.content.trim().is_empty() => {
                if !conversation_started {
                    system_parts.push(m.content.clone());
                } else {
                    let note_block = json!({ "type": "text", "text": format!("<system_note>\n{}\n</system_note>", m.content) });
                    push_or_coalesce_anthropic_user_block(&mut messages, note_block);
                }
            }
            Role::User => {
                conversation_started = true;
                if !m.content.trim().is_empty() {
                    let text_block = json!({ "type": "text", "text": m.content });
                    push_or_coalesce_anthropic_user_block(&mut messages, text_block);
                }
            }
            Role::Assistant => {
                conversation_started = true;
                let mut blocks = Vec::new();
                if !m.content.trim().is_empty() {
                    blocks.push(json!({ "type": "text", "text": m.content }));
                }
                if let Some(calls) = &m.tool_calls {
                    for tc in calls {
                        let parsed = serde_json::from_str::<Value>(&tc.function.arguments)
                            .unwrap_or_else(|_| json!({}));
                        let input = if parsed.is_object() {
                            parsed
                        } else {
                            json!({})
                        };
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": tc.id,
                            "name": tc.function.name,
                            "input": input
                        }));
                    }
                }
                if !blocks.is_empty() {
                    if messages.is_empty() {
                        messages.push(json!({ "role": "user", "content": [{ "type": "text", "text": "[resumed session context]" }] }));
                    }
                    push_or_coalesce_anthropic_assistant_blocks(&mut messages, blocks);
                }
            }
            Role::Tool => {
                conversation_started = true;
                let mut tr_block = json!({
                    "type": "tool_result",
                    "tool_use_id": m.tool_call_id.clone().unwrap_or_else(|| "tool-call".to_string()),
                    "content": m.content
                });
                if m.content == SYNTHETIC_TOOL_INTERRUPT_NOTE {
                    tr_block["is_error"] = Value::Bool(true);
                }
                push_or_coalesce_anthropic_user_block(&mut messages, tr_block);
            }
            _ => {}
        }
    }

    repair_dangling_anthropic_tool_uses(&mut messages);

    let mut tools: Vec<Value> = req
        .tools
        .iter()
        .filter_map(|t| {
            let f = t.get("function")?;
            let mut schema = f
                .get("parameters")
                .cloned()
                .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
            sanitize_tool_schema(&mut schema);
            Some(json!({
                "name": f.get("name")?.as_str()?,
                "description": f.get("description").and_then(|d| d.as_str()).unwrap_or(""),
                "input_schema": schema,
            }))
        })
        .collect();
    let mut used_cache_breakpoints = 0usize;
    if let Some(last_tool) = tools.last_mut() {
        last_tool["cache_control"] = json!({ "type": "ephemeral" });
        used_cache_breakpoints += 1;
    }
    if !system_parts.is_empty() {
        used_cache_breakpoints += 1;
    }
    // Rolling message-level Anthropic prompt caching (uses remaining 1-2 of Anthropic's 4
    // `cache_control` breakpoints) so multi-round CUA/coding histories read at 90% cache discount
    // instead of paying O(N^2) uncached input cost on every round!
    let msg_breakpoint_budget = 4usize.saturating_sub(used_cache_breakpoints);
    apply_anthropic_rolling_message_cache_control(&mut messages, msg_breakpoint_budget);

    let mut payload = json!({
        "model": req.model,
        "max_tokens": req.max_tokens,
        "temperature": req.temperature,
        "messages": messages
    });
    if !system_parts.is_empty() {
        payload["system"] = json!([{
            "type": "text",
            "text": system_parts.join("\n\n"),
            "cache_control": { "type": "ephemeral" }
        }]);
    }
    if !tools.is_empty() {
        payload["tools"] = Value::Array(tools);
    }

    apply_anthropic_reasoning_shaping(&mut payload, provider_name, endpoint, req);
    payload
}

/// Applies up to `max_breakpoints` rolling `cache_control: {"type": "ephemeral"}` markers
/// onto the newest cacheable message content blocks (`text`, `tool_result`, `tool_use`),
/// guaranteeing total request breakpoints never exceed Anthropic's hard cap of 4.
fn apply_anthropic_rolling_message_cache_control(messages: &mut [Value], max_breakpoints: usize) {
    if max_breakpoints == 0 || messages.is_empty() {
        return;
    }
    let len = messages.len();
    let mut targets: Vec<usize> = Vec::with_capacity(max_breakpoints);
    // Primary breakpoint: newest message (caches full history for the immediately following round).
    targets.push(len - 1);
    // Secondary anchor: earlier stable boundary (2 messages back, or user boundary) so adding a
    // volatile tail message still achieves a high prefix cache hit.
    if max_breakpoints >= 2 && len >= 3 {
        targets.push(len - 3);
    }
    for idx in targets {
        if let Some(arr) = messages
            .get_mut(idx)
            .and_then(|m| m.get_mut("content"))
            .and_then(Value::as_array_mut)
        {
            if let Some(block) = arr.iter_mut().rev().find(|b| {
                let kind = b.get("type").and_then(Value::as_str).unwrap_or("");
                match kind {
                    "text" => b
                        .get("text")
                        .and_then(Value::as_str)
                        .is_some_and(|t| !t.trim().is_empty()),
                    "tool_result" | "tool_use" | "image" => true,
                    _ => false,
                }
            }) {
                block["cache_control"] = json!({ "type": "ephemeral" });
            }
        }
    }
}

fn push_or_coalesce_anthropic_user_block(messages: &mut Vec<Value>, block: Value) {
    let is_tool_result = block.get("type").and_then(Value::as_str) == Some("tool_result");
    if let Some(last) = messages
        .last_mut()
        .filter(|v| v.get("role") == Some(&Value::String("user".into())))
    {
        if let Some(arr) = last.get_mut("content").and_then(Value::as_array_mut) {
            if is_tool_result {
                let insert_pos = arr
                    .iter()
                    .position(|b| b.get("type").and_then(Value::as_str) != Some("tool_result"))
                    .unwrap_or(arr.len());
                arr.insert(insert_pos, block);
            } else {
                arr.push(block);
            }
            return;
        }
    }
    messages.push(json!({ "role": "user", "content": [block] }));
}

fn push_or_coalesce_anthropic_assistant_blocks(messages: &mut Vec<Value>, mut blocks: Vec<Value>) {
    if let Some(last) = messages
        .last_mut()
        .filter(|v| v.get("role") == Some(&Value::String("assistant".into())))
    {
        if let Some(arr) = last.get_mut("content").and_then(Value::as_array_mut) {
            arr.append(&mut blocks);
            return;
        }
    }
    messages.push(json!({ "role": "assistant", "content": blocks }));
}

fn repair_dangling_anthropic_tool_uses(messages: &mut Vec<Value>) {
    let mut idx = 0usize;
    while idx < messages.len() {
        let required_ids: Vec<String> =
            if messages[idx].get("role").and_then(Value::as_str) == Some("assistant") {
                messages[idx]
                    .get("content")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
                            .filter_map(|b| b.get("id").and_then(Value::as_str).map(String::from))
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };

        if !required_ids.is_empty() {
            let next_is_user = messages
                .get(idx + 1)
                .and_then(|m| m.get("role"))
                .and_then(Value::as_str)
                == Some("user");
            if next_is_user {
                if let Some(arr) = messages[idx + 1]
                    .get_mut("content")
                    .and_then(Value::as_array_mut)
                {
                    let mut missing_blocks = Vec::new();
                    for req_id in &required_ids {
                        let found = arr.iter().any(|b| {
                            b.get("type").and_then(Value::as_str) == Some("tool_result")
                                && b.get("tool_use_id").and_then(Value::as_str)
                                    == Some(req_id.as_str())
                        });
                        if !found {
                            missing_blocks.push(json!({
                                "type": "tool_result",
                                "tool_use_id": req_id,
                                "is_error": true,
                                "content": "[interrupted: missing tool_result synthesized for protocol continuity]"
                            }));
                        }
                    }
                    if !missing_blocks.is_empty() {
                        let insert_pos = arr
                            .iter()
                            .position(|b| {
                                b.get("type").and_then(Value::as_str) != Some("tool_result")
                            })
                            .unwrap_or(arr.len());
                        arr.splice(insert_pos..insert_pos, missing_blocks);
                    }
                }
            } else {
                let synthetic: Vec<Value> = required_ids
                    .iter()
                    .map(|req_id| {
                        json!({
                            "type": "tool_result",
                            "tool_use_id": req_id,
                            "is_error": true,
                            "content": "[interrupted: missing tool_result synthesized for protocol continuity]"
                        })
                    })
                    .collect();
                messages.insert(idx + 1, json!({ "role": "user", "content": synthetic }));
            }
        }
        idx += 1;
    }
}

fn apply_anthropic_reasoning_shaping(
    payload: &mut Value,
    provider_name: &str,
    endpoint: &str,
    req: &ProviderRequest,
) {
    let Some(raw) = req
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return;
    };
    let eff = raw.to_ascii_lowercase();
    let model_low = req.model.to_ascii_lowercase();
    let prov_low = provider_name.to_ascii_lowercase();
    let ep_low = endpoint.to_ascii_lowercase();

    if matches!(eff.as_str(), "off" | "none" | "disabled") {
        if prov_low.contains("deepseek")
            || prov_low.contains("minimax")
            || prov_low.contains("qwen")
        {
            payload["thinking"] = json!({ "type": "disabled" });
        }
        return;
    }

    if !is_claude_thinking_capable(&model_low) {
        return;
    }
    let is_adaptive_claude = (ep_low.contains("api.anthropic.com")
        || prov_low == "anthropic"
        || prov_low.contains("claude"))
        && (model_low.contains("4.6")
            || model_low.contains("4-6")
            || model_low.contains("4.7")
            || model_low.contains("4-7")
            || model_low.contains("4.8")
            || model_low.contains("4-8")
            || model_low.contains("claude-5")
            || model_low.contains("opus-5")
            || model_low.contains("sonnet-5")
            || model_low.contains("haiku-5")
            || model_low.contains("fable"));
    if is_adaptive_claude {
        let mapped = match eff.as_str() {
            "low" | "minimal" => "low",
            "medium" | "med" => "medium",
            "xhigh" | "max" => "max",
            _ => "high",
        };
        payload["thinking"] = json!({ "type": "adaptive" });
        payload["output_config"] = json!({ "effort": mapped });
        if let Some(obj) = payload.as_object_mut() {
            obj.remove("temperature");
        }
    } else if req.max_tokens >= 2048 {
        let desired: usize = match eff.as_str() {
            "low" | "minimal" => 1024,
            "medium" | "med" => 4096,
            "xhigh" | "max" => 16_384,
            _ => 8192,
        };
        // Guarantee sufficient non-thinking output headroom (`>= 1024` tokens, or >= 35% of
        // max_tokens when max_tokens <= 8192) so structured tool-call JSON is never truncated!
        let min_output_reserve = if req.max_tokens >= 4096 {
            (req.max_tokens * 35 / 100).clamp(1024, 4096)
        } else {
            1024
        };
        let max_thinking_cap = req.max_tokens.saturating_sub(min_output_reserve).max(1024);
        let budget = desired.min(max_thinking_cap).max(1024);
        payload["thinking"] = json!({ "type": "enabled", "budget_tokens": budget });
        if let Some(obj) = payload.as_object_mut() {
            obj.remove("temperature");
        }
    }
}
