// [LAYER: CORE]
//! Pure Acyclic 4-Stage Context Compaction Primitives, Atomic Tool-Pair Invariant Repair,
//! and Structured Working-State Extraction (`SPI-201` zero-cycle leaf in `CORE`).

use crate::domain::compaction::{CompactionPolicy, CompactionReport, CONTEXT_CHECKPOINT_PREFIX};
use crate::domain::types::messages::{estimate_messages_tokens, Role, SessionMessage};
use crate::plumbing::prompt_compressor::extract_critical_anchors;
use crate::plumbing::text_tokens::{safe_utf8_prefix, truncate_text_to_token_budget};
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const DEFAULT_MICRO_COMPACT_MAX_TOOL_CHARS: usize = 3_200;
pub const MAX_COMPACTIONS_PER_TURN: usize = 3;

#[inline]
fn is_checkpoint_msg(msg: &SessionMessage) -> bool {
    (msg.role == Role::User || msg.role == Role::Assistant)
        && msg.content.starts_with(CONTEXT_CHECKPOINT_PREFIX)
}

/// Helper invoked by `SessionCompactor::compact` for long single-turn multi-round tool loops.
/// Preserves the original `Role::User` objective, atomic `(Assistant + Tool*)` boundaries,
/// structured working-state checkpoints, and emergency tail-tool shrinking when forced.
#[allow(clippy::too_many_arguments)]
pub fn compact_single_turn_tool_rounds_impl<F>(
    build_checkpoint: F,
    default_max_turn_history: usize,
    default_summary_max_tokens: usize,
    messages: &[SessionMessage],
    system_messages: &[SessionMessage],
    prior_checkpoints: &[SessionMessage],
    conversation: &[SessionMessage],
    policy: &CompactionPolicy,
    input_tokens: usize,
) -> (Vec<SessionMessage>, CompactionReport)
where
    F: Fn(&[SessionMessage], usize) -> (SessionMessage, String),
{
    let noop = || {
        (
            messages.to_vec(),
            CompactionReport {
                compacted: false,
                input_message_count: messages.len(),
                output_message_count: messages.len(),
                input_tokens,
                output_tokens: input_tokens,
                summarized_message_count: 0,
                checkpoint_id: None,
                stage: None,
                pruned_tool_outputs: 0,
                anchors_reinjected: false,
            },
        )
    };
    let target_tokens = policy
        .target_input_tokens
        .or(policy.max_input_tokens)
        .unwrap_or(usize::MAX);
    let try_emergency_tail_shrink = || -> Option<(Vec<SessionMessage>, CompactionReport)> {
        if !policy.force {
            return None;
        }
        let mut shrunk = messages.to_vec();
        let pruned = emergency_shrink_oversized_tool_outputs(
            &mut shrunk,
            target_tokens.saturating_sub(policy.reserved_tokens),
        );
        let out_toks = policy.reserved_tokens + estimate_messages_tokens(&shrunk);
        if pruned > 0 && out_toks < input_tokens {
            let out_len = shrunk.len();
            return Some((
                shrunk,
                CompactionReport {
                    compacted: true,
                    input_message_count: messages.len(),
                    output_message_count: out_len,
                    input_tokens,
                    output_tokens: out_toks,
                    summarized_message_count: 0,
                    checkpoint_id: None,
                    stage: Some("emergency_tail_tool_shrink".to_string()),
                    pruned_tool_outputs: pruned,
                    anchors_reinjected: false,
                },
            ));
        }
        None
    };

    if conversation.len() < 7 || conversation.first().is_none_or(|m| m.role != Role::User) {
        return try_emergency_tail_shrink().unwrap_or_else(noop);
    }
    let mut units: Vec<Vec<SessionMessage>> = Vec::new();
    for msg in &conversation[1..] {
        if msg.role == Role::Assistant || units.is_empty() {
            units.push(vec![msg.clone()]);
        } else if let Some(last) = units.last_mut() {
            last.push(msg.clone());
        }
    }
    let preserve_units = if policy.force {
        policy.preserve_recent_turns.clamp(1, 6)
    } else {
        policy.preserve_recent_turns.clamp(2, 6)
    };
    if units.len() <= preserve_units {
        return try_emergency_tail_shrink().unwrap_or_else(noop);
    }
    let summary_max = if policy.summary_max_tokens > 0 {
        policy.summary_max_tokens
    } else {
        default_summary_max_tokens
    };
    let max_messages = policy.max_messages.unwrap_or(default_max_turn_history).max(4);
    let start_cutoff = units.len().saturating_sub(preserve_units).max(1);
    let mut selected = messages.to_vec();
    let mut selected_cutoff = start_cutoff;
    let mut selected_cid = None;
    for cutoff in start_cutoff..units.len() {
        let mut older: Vec<SessionMessage> = prior_checkpoints.to_vec();
        older.extend(units[..cutoff].iter().flatten().cloned());
        let (checkpoint, cid) = build_checkpoint(&older, summary_max);
        let mut candidate = system_messages.to_vec();
        candidate.push(conversation[0].clone());
        candidate.push(checkpoint);
        candidate.extend(units[cutoff..].iter().flatten().cloned());
        let cand_tokens = policy.reserved_tokens + estimate_messages_tokens(&candidate);
        selected = candidate;
        selected_cutoff = cutoff;
        selected_cid = Some(cid);
        if selected.len() <= max_messages && cand_tokens <= target_tokens {
            break;
        }
    }
    let mut pruned_tail = 0usize;
    if policy.force && policy.reserved_tokens + estimate_messages_tokens(&selected) > target_tokens {
        pruned_tail = emergency_shrink_oversized_tool_outputs(
            &mut selected,
            target_tokens.saturating_sub(policy.reserved_tokens),
        );
    }
    selected = repair_tool_pair_invariants(selected, conversation.first());
    let summarized_count: usize = units[..selected_cutoff].iter().map(Vec::len).sum();
    let output_tokens = policy.reserved_tokens + estimate_messages_tokens(&selected);
    let out_len = selected.len();
    (
        selected,
        CompactionReport {
            compacted: selected_cid.is_some() || pruned_tail > 0,
            input_message_count: messages.len(),
            output_message_count: out_len,
            input_tokens,
            output_tokens,
            summarized_message_count: summarized_count,
            checkpoint_id: selected_cid,
            stage: Some(if pruned_tail > 0 {
                "single_turn_checkpoint+tail_shrink".to_string()
            } else {
                "single_turn_checkpoint".to_string()
            }),
            pruned_tool_outputs: pruned_tail,
            anchors_reinjected: false,
        },
    )
}

/// Groups non-system messages into atomic protocol units so truncation and compaction
/// NEVER split an `Assistant(tool_calls)` message from its matching `Role::Tool` replies.
pub fn group_atomic_message_units(non_system: &[SessionMessage]) -> Vec<Vec<SessionMessage>> {
    let mut units: Vec<Vec<SessionMessage>> = Vec::new();
    let mut i = 0;
    while i < non_system.len() {
        let msg = &non_system[i];
        let has_calls = msg.role == Role::Assistant
            && msg.tool_calls.as_ref().is_some_and(|c| !c.is_empty());
        if has_calls {
            let mut unit = vec![msg.clone()];
            i += 1;
            while i < non_system.len() && non_system[i].role == Role::Tool {
                unit.push(non_system[i].clone());
                i += 1;
            }
            units.push(unit);
        } else {
            units.push(vec![msg.clone()]);
            i += 1;
        }
    }
    units
}

/// Enforces strict OpenAI / Anthropic / Gemini message-sequence invariants post-compaction:
/// 1. Keeps all `Role::System` messages at the front.
/// 2. Drops any orphaned `Role::Tool` without a preceding `Assistant(tool_calls)` declaring its ID.
/// 3. Drops incomplete `Assistant(tool_calls)` groups missing matching `Role::Tool` replies.
/// 4. Ensures the non-system conversation starts on `Role::User`.
pub fn repair_tool_pair_invariants(
    messages: Vec<SessionMessage>,
    fallback_user: Option<&SessionMessage>,
) -> Vec<SessionMessage> {
    let mut system = Vec::new();
    let mut rest = Vec::new();
    for m in messages {
        if m.role == Role::System {
            system.push(m);
        } else {
            rest.push(m);
        }
    }

    let mut clean: Vec<SessionMessage> = Vec::with_capacity(rest.len());
    let mut i = 0;
    while i < rest.len() {
        let msg = &rest[i];
        if msg.role == Role::Tool {
            i += 1;
            continue;
        }
        let has_calls = msg.role == Role::Assistant
            && msg.tool_calls.as_ref().is_some_and(|c| !c.is_empty());
        if has_calls {
            let calls = msg.tool_calls.as_ref().unwrap();
            let expected_ids: BTreeSet<&str> = calls.iter().map(|c| c.id.as_str()).collect();
            let mut tool_replies = Vec::new();
            let mut matched_ids: BTreeSet<String> = BTreeSet::new();
            let mut j = i + 1;
            while j < rest.len() && rest[j].role == Role::Tool {
                if let Some(ref tid) = rest[j].tool_call_id {
                    if expected_ids.contains(tid.as_str()) && matched_ids.insert(tid.clone()) {
                        tool_replies.push(rest[j].clone());
                    }
                }
                j += 1;
            }
            if matched_ids.len() == expected_ids.len() {
                clean.push(msg.clone());
                clean.extend(tool_replies);
            } else if !msg.content.trim().is_empty() {
                let mut plain = msg.clone();
                plain.tool_calls = None;
                clean.push(plain);
            }
            i = j;
        } else {
            clean.push(msg.clone());
            i += 1;
        }
    }

    while clean.first().is_some_and(|m| m.role != Role::User) {
        if clean.iter().any(|m| m.role == Role::User) {
            clean.remove(0);
        } else if let Some(fb) = fallback_user {
            let mut clamped = fb.clone();
            clamped.tool_calls = None;
            clean.insert(0, clamped);
            break;
        } else {
            clean.remove(0);
        }
    }

    system.extend(clean);
    system
}

/// Stage 1 Micro-Compaction: compacts oversized historical `Role::Tool` payloads outside the
/// newest `keep_recent_tool_rounds` tool rounds while keeping `tool_call_id`, JSON structure,
/// and critical file/error anchors intact.
pub fn micro_compact_historical_tool_outputs(
    messages: &mut [SessionMessage],
    keep_recent_tool_rounds: usize,
    max_tool_chars: usize,
) -> usize {
    let mut tool_round_indices: Vec<Vec<usize>> = Vec::new();
    let mut in_tool_run = false;
    for (idx, m) in messages.iter().enumerate() {
        if m.role == Role::Tool {
            if !in_tool_run {
                tool_round_indices.push(Vec::new());
                in_tool_run = true;
            }
            if let Some(last) = tool_round_indices.last_mut() {
                last.push(idx);
            }
        } else {
            in_tool_run = false;
        }
    }
    if tool_round_indices.len() <= keep_recent_tool_rounds {
        return 0;
    }
    let compact_rounds = tool_round_indices.len().saturating_sub(keep_recent_tool_rounds);
    let mut compacted = 0usize;
    for round_idxs in tool_round_indices.iter().take(compact_rounds) {
        for &idx in round_idxs {
            if compact_single_tool_message(&mut messages[idx], max_tool_chars) {
                compacted += 1;
            }
        }
    }
    compacted
}

/// Stage 3 Emergency Tail-Tool Shrink: shrinks the largest `Role::Tool` outputs in-place when
/// even the newest 1–2 rounds exceed `target_tokens`, preserving valid JSON + `tool_call_id`.
pub fn emergency_shrink_oversized_tool_outputs(
    messages: &mut [SessionMessage],
    target_tokens: usize,
) -> usize {
    let mut shrunk = 0usize;
    let caps = [2_400usize, 1_200, 600];
    for cap in caps {
        if estimate_messages_tokens(messages) <= target_tokens {
            break;
        }
        let mut tool_idxs: Vec<(usize, usize)> = messages
            .iter()
            .enumerate()
            .filter(|(_, m)| m.role == Role::Tool && m.content.len() > cap + 128)
            .map(|(i, m)| (i, m.content.len()))
            .collect();
        tool_idxs.sort_by(|a, b| b.1.cmp(&a.1));
        for (idx, _) in tool_idxs {
            if estimate_messages_tokens(messages) <= target_tokens {
                break;
            }
            if compact_single_tool_message(&mut messages[idx], cap) {
                shrunk += 1;
            }
        }
    }
    shrunk
}

fn compact_single_tool_message(msg: &mut SessionMessage, max_chars: usize) -> bool {
    if msg.role != Role::Tool || msg.content.len() <= max_chars {
        return false;
    }
    if msg.content.contains("\"microCompacted\":true") && msg.content.len() <= max_chars + 256 {
        return false;
    }
    let orig_bytes = msg.content.len();
    let anchors = extract_critical_anchors(&msg.content, 8);
    let (success, error_note, spill_id) = serde_json::from_str::<Value>(&msg.content)
        .ok()
        .map(|v| {
            let ok = v.get("success").and_then(Value::as_bool).unwrap_or(true);
            let err = v
                .get("error")
                .and_then(Value::as_str)
                .map(|s| safe_utf8_prefix(s, 220).to_string());
            let spill = v
                .get("spillId")
                .and_then(Value::as_str)
                .map(str::to_string);
            (ok, err, spill)
        })
        .unwrap_or((true, None, None));

    let excerpt_budget_tokens = (max_chars / 5).clamp(64, 520);
    let head = truncate_text_to_token_budget(&msg.content, excerpt_budget_tokens);
    let tail_slice_chars = (max_chars / 6).clamp(120, 480);
    let tail_start = msg
        .content
        .char_indices()
        .rev()
        .nth(tail_slice_chars.min(msg.content.chars().count().saturating_sub(1)))
        .map(|(i, _)| i)
        .unwrap_or(0);
    let tail = &msg.content[tail_start..];

    let mut payload = json!({
        "success": success,
        "microCompacted": true,
        "tool": msg.name.as_deref().unwrap_or("tool"),
        "originalBytes": orig_bytes,
        "anchors": anchors,
        "headExcerpt": head,
        "tailExcerpt": tail,
    });
    if let Some(err) = error_note {
        payload["error"] = json!(err);
    }
    if let Some(sid) = spill_id {
        payload["spillId"] = json!(sid);
    }
    let compacted_str = payload.to_string();
    if compacted_str.len() < msg.content.len() {
        msg.content = compacted_str;
        true
    } else {
        false
    }
}

/// Extracts structured working state (`active_files`, `unresolved_errors`, `completed_tools`)
/// from messages being rolled into a `LUMI-CONTEXT/1` checkpoint so reasoning continuity survives
/// arbitrary compaction depth without amnesia.
pub fn extract_structured_working_state(messages: &[SessionMessage]) -> Value {
    let mut active_files: Vec<String> = Vec::new();
    let mut unresolved_errors: Vec<String> = Vec::new();
    let mut completed_tools: Vec<String> = Vec::new();

    for m in messages {
        if is_checkpoint_msg(m) {
            if let Some((_, json_part)) = m.content.split_once('\n') {
                if let Ok(prev) = serde_json::from_str::<Value>(json_part) {
                    if let Some(ws) = prev.get("working_state") {
                        if let Some(arr) = ws.get("active_files").and_then(Value::as_array) {
                            for f in arr.iter().filter_map(Value::as_str) {
                                push_bounded_unique(&mut active_files, f, 16);
                            }
                        }
                        if let Some(arr) = ws.get("unresolved_errors").and_then(Value::as_array) {
                            for e in arr.iter().filter_map(Value::as_str) {
                                push_bounded_unique(&mut unresolved_errors, e, 6);
                            }
                        }
                    }
                }
            }
            continue;
        }
        if let Some(calls) = m.tool_calls.as_ref() {
            for tc in calls {
                if let Ok(args) = serde_json::from_str::<Value>(&tc.function.arguments) {
                    for key in ["path", "filePath", "file_path", "targetFile", "target"] {
                        if let Some(p) = args.get(key).and_then(Value::as_str) {
                            let clean = p.trim();
                            if !clean.is_empty() && clean.len() <= 160 {
                                push_bounded_unique(&mut active_files, clean, 16);
                            }
                        }
                    }
                }
            }
        }
        if m.role == Role::Tool {
            let tname = m.name.as_deref().unwrap_or("tool");
            if let Ok(val) = serde_json::from_str::<Value>(&m.content) {
                let ok = val.get("success").and_then(Value::as_bool).unwrap_or(true);
                push_bounded_unique(
                    &mut completed_tools,
                    &format!("{tname}:{}", if ok { "ok" } else { "err" }),
                    12,
                );
                if let Some(rel) = val
                    .pointer("/output/relativePath")
                    .or_else(|| val.pointer("/output/path"))
                    .and_then(Value::as_str)
                {
                    push_bounded_unique(&mut active_files, rel, 16);
                }
                if !ok {
                    if let Some(err) = val.get("error").and_then(Value::as_str) {
                        push_bounded_unique(&mut unresolved_errors, safe_utf8_prefix(err, 140), 6);
                    }
                }
            }
        }
    }

    json!({
        "active_files": active_files,
        "unresolved_errors": unresolved_errors,
        "completed_tools": completed_tools,
    })
}

fn push_bounded_unique(list: &mut Vec<String>, item: &str, max_len: usize) {
    let clean = item.trim();
    if clean.is_empty() || list.iter().any(|x| x == clean) {
        return;
    }
    if list.len() >= max_len {
        list.remove(0);
    }
    list.push(clean.to_string());
}
