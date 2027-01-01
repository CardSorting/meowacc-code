// [LAYER: PLUMBING]
//! Pure, stateless Ephemeral Trace Pathway primitives:
//! - Classifies tool traces into `Ephemeral` (short-lived sensory/probe traces tossed fast),
//!   `Working` (active turn mutations), or `Durable` (verified settlements/errors/facts).
//! - Distills ephemeral traces into ultra-compact, zero-recall `EphemeralTraceDigest` records
//!   (capturing URL, `stateHash`, `focusTrap`, `activeFocus`, top controls, and file anchors)
//!   so agents digest context fast WITHOUT clogging RAM, `transcript`, or rapid re-reads.

use crate::plumbing::cua_context_budget::is_cua_wire_tool;
use crate::plumbing::cua_focus_trap::extract_focus_and_trap_from_snapshot;
use crate::plumbing::text_tokens::safe_utf8_prefix;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Retention tier governing how long a trace lives in RAM and prompt context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TraceRetentionClass {
    /// Short-lived sensory/probe trace: kept hot for 1-2 rounds in bounded nursery, NEVER cloned
    /// raw into `transcript`, and immediately replaced by its compact digest once superseded/expired.
    Ephemeral,
    /// Standard turn working memory (active code edits, file views, mutating clicks/fills).
    #[default]
    Working,
    /// Load-bearing facts, errors, settlements, finality seals, and user/skill directives.
    Durable,
}

impl TraceRetentionClass {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ephemeral => "ephemeral",
            Self::Working => "working",
            Self::Durable => "durable",
        }
    }
}

/// Ultra-compact (~180-360B) distilled representation of a tossed ephemeral trace that preserves
/// all actionable orientation signals so the agent NEVER needs rapid redundant recalls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EphemeralTraceDigest {
    pub tool: String,
    pub surface_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub state_hash: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub focus_trap: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub active_focus: String,
    #[serde(default)]
    pub controls_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub key_anchors: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    pub raw_bytes_tossed: usize,
    #[serde(default)]
    pub ingested_round: u64,
    #[serde(default)]
    pub ingested_at_ms: u64,
}

/// Shared deterministic surface key for read-only workspace probes so pre-execution short-circuit
/// and post-execution classification can never drift apart.
pub fn workspace_probe_surface_key(tool_lower: &str, args: Option<&Value>) -> String {
    let scope = args
        .and_then(|a| {
            a.get("path")
                .or_else(|| a.get("dir"))
                .or_else(|| a.get("query"))
                .or_else(|| a.get("pattern"))
        })
        .and_then(Value::as_str)
        .unwrap_or(".");
    let extra = args
        .and_then(|a| {
            if a.get("path").is_some() {
                a.get("query").or_else(|| a.get("pattern")).and_then(Value::as_str)
            } else {
                None
            }
        })
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match extra {
        Some(q) => format!(
            "fs:{tool_lower}:{}#{}",
            safe_utf8_prefix(scope.trim(), 32),
            safe_utf8_prefix(q, 24)
        ),
        None => format!("fs:{tool_lower}:{}", safe_utf8_prefix(scope.trim(), 48)),
    }
}

/// Pure pre-execution ephemeral recall classifier.
/// Returns `Some((canonical_tool_lower, surface_key, max_age_ms))` ONLY for strictly read-only,
/// deterministic-surface ephemeral recalls that may be served from a fresh unmutated fast-digest
/// in 0ms without invoking CDP/OS-AX/disk I/O. Always returns `None` if `forceRefresh`/`force` is set.
pub fn preflight_ephemeral_recall_key(
    tool_name: &str,
    args: &Value,
) -> Option<(String, String, u64)> {
    let force_refresh = args
        .get("forceRefresh")
        .or_else(|| args.get("force_refresh"))
        .or_else(|| args.get("force"))
        .and_then(Value::as_bool)
        == Some(true);
    if force_refresh {
        return None;
    }
    let tool = tool_name.trim().to_ascii_lowercase();
    if is_cua_wire_tool(&tool) {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let is_pure_observe = action.is_empty()
            || matches!(
                action.as_str(),
                "snapshot"
                    | "dom"
                    | "observe"
                    | "env_observe"
                    | "capture"
                    | "capture_frame"
                    | "list_elements"
                    | "elements"
                    | "som"
                    | "a11y_tree"
                    | "a11y_snapshot"
                    | "accessibility_tree"
                    | "landmarks"
                    | "list_windows"
                    | "windows"
                    | "list_tabs"
                    | "tabs"
            );
        if !is_pure_observe {
            return None;
        }
        let url = args
            .get("url")
            .or_else(|| args.get("domain"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let app = args
            .get("app")
            .or_else(|| args.get("targetApp"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let surf = if !url.is_empty() {
            format!("cua:url:{}", safe_utf8_prefix(url.split('?').next().unwrap_or(url), 64))
        } else if !app.is_empty() {
            format!("cua:app:{}", safe_utf8_prefix(app, 40))
        } else {
            format!("cua:{tool}:{}", if action.is_empty() { "observe" } else { &action })
        };
        // Short 5s wall-clock ceiling for live UI surfaces so async web/OS updates are never masked.
        return Some((tool, surf, 5_000));
    }
    if matches!(
        tool.as_str(),
        "list_dir" | "find_files" | "grep_search" | "directory_tree" | "file_info" | "search_symbols"
    ) {
        let surf = workspace_probe_surface_key(&tool, Some(args));
        return Some((tool, surf, 25_000));
    }
    None
}

/// Classifies a tool execution result into `(TraceRetentionClass, surface_key, ttl_rounds)`.
pub fn classify_tool_trace_retention(
    tool_name: &str,
    args: Option<&Value>,
    output: &Value,
    succeeded: bool,
) -> (TraceRetentionClass, String, u8) {
    let tool = tool_name.trim().to_ascii_lowercase();
    if !succeeded
        || output.get("ok").and_then(Value::as_bool) == Some(false)
        || output.get("success").and_then(Value::as_bool) == Some(false)
    {
        return (TraceRetentionClass::Durable, format!("err:{tool}"), 0);
    }

    let action = args
        .and_then(|a| a.get("action"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    if matches!(
        tool.as_str(),
        "use_skill" | "bot_coordinate" | "engage_swarm"
    ) || matches!(
        action.as_str(),
        "finalize_session"
            | "settle_finality"
            | "reconcile_session"
            | "reconcile_knowledge"
            | "resolve_ambiguous"
            | "remember_fact"
            | "store_form_fact"
            | "request_field"
            | "lease_acquire"
            | "lease_handoff"
            | "lease_revoke"
    ) {
        return (TraceRetentionClass::Durable, format!("durable:{tool}:{action}"), 0);
    }

    // 1. Short-lived sensory CUA/browser/vision traces: immediately obsolete once superseded!
    if is_cua_wire_tool(&tool) {
        let is_redundant = output
            .get("unchangedRedundantSnapshot")
            .and_then(Value::as_bool)
            == Some(true);
        let is_ephemeral_act = is_redundant
            || action.is_empty()
            || matches!(
                action.as_str(),
                "snapshot"
                    | "dom"
                    | "observe"
                    | "env_observe"
                    | "capture"
                    | "capture_frame"
                    | "screenshot"
                    | "list_elements"
                    | "elements"
                    | "som"
                    | "a11y_tree"
                    | "a11y_snapshot"
                    | "accessibility_tree"
                    | "a11y_diff"
                    | "a11y_query"
                    | "find_by_role"
                    | "a11y_audit"
                    | "landmarks"
                    | "ax_query"
                    | "find_elements"
                    | "list_windows"
                    | "windows"
                    | "list_apps"
                    | "apps"
                    | "tabs"
                    | "list_tabs"
                    | "status"
                    | "probe"
                    | "hover"
                    | "move"
                    | "scroll"
                    | "wait_for"
                    | "get_text"
                    | "parse_visual_regions"
                    | "plan_cursor_motion"
            );
        if is_ephemeral_act {
            let url = output
                .get("url")
                .or_else(|| output.pointer("/postSnapshot/url"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let app = output
                .get("app")
                .or_else(|| output.get("targetApp"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let surface = if !url.is_empty() {
                format!("cua:url:{}", safe_utf8_prefix(url.split('?').next().unwrap_or(url), 64))
            } else if !app.is_empty() {
                format!("cua:app:{}", safe_utf8_prefix(app, 40))
            } else {
                format!("cua:{tool}:{}", if action.is_empty() { "observe" } else { &action })
            };
            let ttl = if is_redundant || matches!(action.as_str(), "hover" | "move" | "wait_for" | "status" | "probe") {
                1
            } else {
                2
            };
            return (TraceRetentionClass::Ephemeral, surface, ttl);
        }
    }

    // 2. High-volume read-only filesystem/search probes that clog memory if retained verbatim.
    if matches!(
        tool.as_str(),
        "list_dir" | "find_files" | "grep_search" | "directory_tree" | "file_info" | "search_symbols"
    ) {
        let surface = workspace_probe_surface_key(&tool, args);
        return (TraceRetentionClass::Ephemeral, surface, 2);
    }

    (TraceRetentionClass::Working, format!("work:{tool}"), 0)
}

/// Distills a raw ephemeral tool output into a dense, zero-recall `EphemeralTraceDigest`.
pub fn distill_ephemeral_trace_digest(
    tool_name: &str,
    surface_key: &str,
    output: &Value,
    raw_bytes: usize,
) -> EphemeralTraceDigest {
    let snap = output
        .get("postSnapshot")
        .filter(|v| v.is_object())
        .unwrap_or(output);
    let url = snap
        .get("url")
        .or_else(|| output.get("url"))
        .and_then(Value::as_str)
        .map(|s| safe_utf8_prefix(s.trim(), 96).to_string())
        .unwrap_or_default();
    let state_hash = snap
        .get("stateHash")
        .or_else(|| output.get("stateHash"))
        .and_then(Value::as_str)
        .map(|s| safe_utf8_prefix(s.trim(), 24).to_string())
        .unwrap_or_default();

    let (focus_ring, trap_state) = extract_focus_and_trap_from_snapshot(snap, true);
    let focus_trap = trap_state
        .filter(|t| t.active)
        .map(|t| format!("{}({})", t.kind.as_str(), safe_utf8_prefix(&t.label, 36)))
        .unwrap_or_default();
    let active_focus = focus_ring
        .map(|f| {
            let lbl = if f.label.is_empty() { f.element_id } else { f.label };
            format!("{}:{}", f.role, safe_utf8_prefix(&lbl, 32))
        })
        .unwrap_or_default();

    let mut key_anchors = Vec::new();
    let mut controls_count = 0usize;
    if let Some(arr) = snap
        .get("interactiveElements")
        .or_else(|| snap.get("elements"))
        .or_else(|| snap.get("setOfMarks"))
        .and_then(Value::as_array)
    {
        controls_count = arr.len();
        for el in arr.iter() {
            if key_anchors.len() >= 5 {
                break;
            }
            let sid = el.get("somId").and_then(Value::as_u64);
            let lbl = el
                .get("label")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let Some(l) = lbl {
                let tag = match sid {
                    Some(n) if n > 0 => format!("#{n}:{}", safe_utf8_prefix(l, 24)),
                    _ => safe_utf8_prefix(l, 26).to_string(),
                };
                if !key_anchors.contains(&tag) {
                    key_anchors.push(tag);
                }
            }
        }
    } else if let Some(arr) = output
        .get("files")
        .or_else(|| output.get("entries"))
        .or_else(|| output.get("matches"))
        .or_else(|| output.get("results"))
        .and_then(Value::as_array)
    {
        controls_count = arr.len();
        for item in arr.iter().take(6) {
            let label = item
                .as_str()
                .or_else(|| {
                    item.get("relativePath")
                        .or_else(|| item.get("path"))
                        .or_else(|| item.get("file"))
                        .or_else(|| item.get("name"))
                        .and_then(Value::as_str)
                })
                .map(|s| safe_utf8_prefix(s.trim(), 40).to_string());
            if let Some(l) = label.filter(|s| !s.is_empty()) {
                if !key_anchors.contains(&l) {
                    key_anchors.push(l);
                }
            }
        }
    }

    let summary = snap
        .get("title")
        .or_else(|| output.get("hint"))
        .or_else(|| output.pointer("/transitionVerdict/reason"))
        .and_then(Value::as_str)
        .map(|s| safe_utf8_prefix(s.trim(), 72).to_string())
        .unwrap_or_else(|| format!("{tool_name} ({controls_count} items)"));

    EphemeralTraceDigest {
        tool: tool_name.to_string(),
        surface_key: surface_key.to_string(),
        url,
        state_hash,
        focus_trap,
        active_focus,
        controls_count,
        key_anchors,
        summary,
        raw_bytes_tossed: raw_bytes,
        ingested_round: 0,
        ingested_at_ms: 0,
    }
}

/// Renders a minimal valid JSON `Role::Tool` envelope replacing a tossed ephemeral raw payload
/// while keeping `tool_call_id` protocol pairing and actionable digest anchors intact.
pub fn render_tossed_tool_envelope(digest: &EphemeralTraceDigest) -> String {
    json!({
        "success": true,
        "ephemeralTossed": true,
        "digest": digest
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_cua_observations_and_fs_probes_as_ephemeral_and_errors_as_durable() {
        let (cls, surf, ttl) = classify_tool_trace_retention(
            "browser_use",
            Some(&json!({"action": "snapshot"})),
            &json!({"ok": true, "url": "https://play.google.com/console?tab=1"}),
            true,
        );
        assert_eq!(cls, TraceRetentionClass::Ephemeral);
        assert_eq!(ttl, 2);
        assert!(surf.starts_with("cua:url:https://play.google.com/console"));

        let (cls_err, _, _) = classify_tool_trace_retention(
            "browser_use",
            Some(&json!({"action": "snapshot"})),
            &json!({"ok": false, "error": "timeout"}),
            false,
        );
        assert_eq!(cls_err, TraceRetentionClass::Durable);

        let (cls_fs, surf_fs, _) = classify_tool_trace_retention(
            "grep_search",
            Some(&json!({"query": "focusTrap"})),
            &json!({"matches": [{"file": "src/a.rs"}]}),
            true,
        );
        assert_eq!(cls_fs, TraceRetentionClass::Ephemeral);
        assert_eq!(surf_fs, "fs:grep_search:focusTrap");
    }

    #[test]
    fn distills_large_cua_snapshot_into_compact_zero_recall_digest() {
        let big = json!({
            "ok": true,
            "url": "https://console.example/release",
            "title": "Release Setup",
            "stateHash": "abc12345",
            "focusTrap": { "active": true, "kind": "aria_modal", "label": "Confirm Save", "bounds": [100,100,400,200] },
            "activeFocus": { "id": "ok-btn", "role": "button", "label": "Save", "bounds": [200,240,80,32] },
            "interactiveElements": [
                { "somId": 1, "label": "Save", "role": "button" },
                { "somId": 2, "label": "Cancel", "role": "button" }
            ],
            "textDigest": "X".repeat(8_000)
        });
        let raw_len = big.to_string().len();
        let digest = distill_ephemeral_trace_digest("browser_use", "cua:url:https://console.example/release", &big, raw_len);
        let env = render_tossed_tool_envelope(&digest);
        assert!(env.len() < 600, "tossed envelope must stay tiny; got {}B", env.len());
        assert_eq!(digest.state_hash, "abc12345");
        assert!(digest.focus_trap.contains("aria_modal"));
        assert!(digest.active_focus.contains("Save"));
        assert!(digest.key_anchors.iter().any(|a| a == "#1:Save"));
    }
}
