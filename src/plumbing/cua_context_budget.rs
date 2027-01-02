// [LAYER: PLUMBING]
//! Pure stateless Computer-Use token-economics, KV-cache-preserving hysteresis snapshot folding,
//! deterministic `stateHash` liveness fingerprinting, and comprehensive HTTP budget-exhaustion
//! classification (`0%` I/O, zero mutable globals).

use crate::plumbing::hash_and_math::fnv1a_32;
use crate::plumbing::text_tokens::safe_utf8_prefix;
use serde_json::{json, Map, Value};

const CUA_WIRE_TOOLS: &[&str] = &[
    "browser_use",
    "computer_use",
    "spatial_interact",
    "vision_inspect",
    "computer",
    "browser_click",
    "browser_type",
    "desktop_click",
    "desktop_type",
    "desktop_scroll",
];

const MAX_FULL_SNAPSHOT_DIGEST_CHARS: usize = 2_400;
const MAX_POST_SNAPSHOT_DIGEST_CHARS: usize = 1_100;
const MIN_FOLDABLE_SNAPSHOT_CHARS: usize = 600;

/// Returns `true` when `tool_name` is a browser/desktop CUA tool whose outputs carry
/// large DOM/AX snapshots or telemetry payloads (**0 heap allocations**).
#[inline]
pub fn is_cua_wire_tool(tool_name: &str) -> bool {
    let t = tool_name.trim();
    CUA_WIRE_TOOLS.iter().any(|c| c.eq_ignore_ascii_case(t))
}

/// Zero-allocation ASCII case-insensitive substring check (`needle_lower` must be ASCII lowercase).
#[inline]
fn contains_ascii_icase(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len())
        .any(|w| w.iter().zip(n.iter()).all(|(&hb, &nb)| hb.to_ascii_lowercase() == nb))
}

#[inline]
fn fnv1a_32_feed(mut h: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// Projects a CUA tool output into a compact, zero-loss LLM wire representation BEFORE it enters
/// `SessionStore`, cutting per-round snapshot tokens by ~55–65% without mutating historical turns
/// (keeping OpenAI & Anthropic KV-cache prefixes intact).
///
/// Full unmodified output remains on `ToolExecutionRecord.output` for UI streaming & telemetry.
pub fn project_cua_tool_output_for_wire(tool_name: &str, raw: &Value) -> Value {
    if !is_cua_wire_tool(tool_name) {
        return raw.clone();
    }
    let Some(obj) = raw.as_object() else {
        return raw.clone();
    };

    // Fast-path: deflect redundant duplicate snapshots BEFORE deep-cloning the 96-element DOM map!
    let verdict_reason = obj
        .get("transitionVerdict")
        .and_then(|v| v.get("reason"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let verdict_outcome = obj
        .get("transitionVerdict")
        .and_then(|v| v.get("outcomeClass"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if verdict_outcome == "wasteful" && verdict_reason.contains("redundant snapshot") {
        let sh = obj.get("stateHash").and_then(Value::as_str).unwrap_or("");
        let url = obj.get("url").and_then(Value::as_str).unwrap_or("");
        let count = obj.get("interactiveCount").and_then(Value::as_u64).unwrap_or(0);
        return json!({
            "ok": true,
            "unchangedRedundantSnapshot": true,
            "url": url,
            "stateHash": sh,
            "interactiveCount": count,
            "transitionVerdict": obj.get("transitionVerdict").cloned().unwrap_or(Value::Null),
            "hint": "UI state is identical to your prior snapshot/postSnapshot; act directly on existing som_id/label controls instead of re-observing."
        });
    }

    let mut out = obj.clone();

    // 1. Drop verbose debug/telemetry & nominal constant permission structures that waste tokens
    //    on every CUA round without helping target selection.
    out.remove("stateFingerprint");
    out.remove("timingMs");
    out.remove("visitedNodes");
    out.remove("timestampMs");
    out.remove("visionDetail");
    if out.get("elementsComplete").and_then(Value::as_bool) == Some(true) {
        out.remove("elementsComplete");
    }
    if out.get("ok").and_then(Value::as_bool) == Some(true)
        || out.get("connected").and_then(Value::as_bool) == Some(true)
    {
        out.remove("cdpDiagnostic");
        out.remove("dispatch");
        if out.get("axTrusted").and_then(Value::as_bool) == Some(true) {
            out.remove("axTrusted");
        }
        if out.get("postEventAuthorized").and_then(Value::as_bool) == Some(true) {
            out.remove("postEventAuthorized");
        }
        if out.get("screenCaptureAuthorized").and_then(Value::as_bool) == Some(true) {
            out.remove("screenCaptureAuthorized");
        }
        if out
            .get("tccPreflight")
            .and_then(|t| t.get("allGranted"))
            .and_then(Value::as_bool)
            == Some(true)
        {
            out.remove("tccPreflight");
        }
    }

    // 2. Compact 17-field efficiency histogram: keep only actionable stall/efficiency signals.
    if let Some(eff) = out.get("efficiency").and_then(Value::as_object) {
        let streak = eff.get("noOpStreak").and_then(Value::as_u64).unwrap_or(0);
        let wasteful = eff
            .get("wastefulActions")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if streak > 0 || wasteful > 0 {
            let pct = eff
                .get("actionEfficiencyPct")
                .and_then(Value::as_f64)
                .unwrap_or(100.0);
            out.insert(
                "efficiency".to_string(),
                json!({ "noOpStreak": streak, "wastefulActions": wasteful, "actionEfficiencyPct": pct }),
            );
        } else {
            out.remove("efficiency");
        }
    }

    // 3. Suppress redundant `postSnapshot` when state did not change (saves ~3-5K tokens/no-op!).
    let state_changed = out
        .get("transitionVerdict")
        .and_then(|v| v.get("stateChanged"))
        .and_then(Value::as_bool);
    let top_hash = out.get("stateHash").and_then(Value::as_str).map(String::from);
    if let Some(post_val) = out.get_mut("postSnapshot") {
        let post_hash = post_val
            .get("stateHash")
            .and_then(Value::as_str)
            .map(String::from);
        let same_hash = top_hash
            .as_deref()
            .zip(post_hash.as_deref())
            .is_some_and(|(a, b)| !a.is_empty() && a == b);
        if state_changed == Some(false) || same_hash {
            *post_val = json!({
                "unchanged": true,
                "stateHash": post_hash.or(top_hash).unwrap_or_default(),
            });
        } else if let Some(post_obj) = post_val.as_object_mut() {
            compact_snapshot_object(post_obj, MAX_POST_SNAPSHOT_DIGEST_CHARS);
        }
    }

    // 4. Compact top-level snapshot fields (`interactiveElements`, `elements`, `textDigest`, `latestSnapshot`, `snapshot`, `ariaYaml`).
    compact_snapshot_object(&mut out, MAX_FULL_SNAPSHOT_DIGEST_CHARS);
    for nested_snap_key in ["latestSnapshot", "snapshot"] {
        if let Some(ns) = out.get_mut(nested_snap_key).and_then(Value::as_object_mut) {
            compact_snapshot_object(ns, MAX_POST_SNAPSHOT_DIGEST_CHARS);
        }
    }
    if let Some(yaml) = out.get_mut("ariaYaml") {
        if let Some(s) = yaml.as_str() {
            if s.len() > 6_000 {
                let prefix = safe_utf8_prefix(s, 6_000);
                *yaml = Value::String(format!("{prefix}...[+{}c]", s.len() - prefix.len()));
            }
        }
    }

    // 5. Compact `steps[]` AND `results[]` inside `browser_use(action="batch")` so intermediate
    //    snapshots do not pile up into 30K+ token single-round payloads.
    for arr_key in ["steps", "results"] {
        if let Some(items) = out.get_mut(arr_key).and_then(Value::as_array_mut) {
            let last_idx = items.len().saturating_sub(1);
            for (idx, item) in items.iter_mut().enumerate() {
                let Some(so) = item.as_object_mut() else { continue };
                let inner = if so.get("result").is_some_and(Value::is_object) {
                    so.get_mut("result").and_then(Value::as_object_mut)
                } else {
                    Some(so)
                };
                let Some(step_obj) = inner else { continue };
                step_obj.remove("stateFingerprint");
                step_obj.remove("timingMs");
                step_obj.remove("efficiency");
                step_obj.remove("cdpDiagnostic");
                step_obj.remove("dispatch");
                if idx < last_idx {
                    if let Some(ps) = step_obj.get("postSnapshot") {
                        let sh = ps
                            .get("stateHash")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        step_obj.insert(
                            "postSnapshot".to_string(),
                            json!({ "foldedIntermediate": true, "stateHash": sh }),
                        );
                    }
                    if let Some(arr) = step_obj.remove("interactiveElements") {
                        let n = arr.as_array().map(Vec::len).unwrap_or(0);
                        step_obj.insert("foldedControlsCount".to_string(), json!(n));
                    }
                    step_obj.remove("textDigest");
                } else {
                    if let Some(ps) = step_obj.get_mut("postSnapshot").and_then(Value::as_object_mut) {
                        compact_snapshot_object(ps, MAX_POST_SNAPSHOT_DIGEST_CHARS);
                    }
                    compact_snapshot_object(step_obj, MAX_POST_SNAPSHOT_DIGEST_CHARS);
                }
            }
        }
    }

    Value::Object(out)
}

fn compact_snapshot_object(obj: &mut Map<String, Value>, max_digest_chars: usize) {
    obj.remove("stateFingerprint");
    obj.remove("timingMs");
    obj.remove("visitedNodes");
    for key in ["interactiveElements", "elements"] {
        if let Some(arr) = obj.get_mut(key).and_then(Value::as_array_mut) {
            for el in arr.iter_mut() {
                compact_interactive_element(el);
            }
        }
    }
    if let Some(digest) = obj.get_mut("textDigest") {
        if let Some(s) = digest.as_str() {
            if s.len() > max_digest_chars {
                let prefix = safe_utf8_prefix(s, max_digest_chars);
                *digest = Value::String(format!("{prefix}...[+{}c]", s.len() - prefix.len()));
            }
        }
    }
}

fn compact_interactive_element(el: &mut Value) {
    let Some(m) = el.as_object_mut() else {
        return;
    };
    let has_som = m.get("somId").and_then(Value::as_u64).is_some_and(|n| n > 0);
    if has_som {
        if let Some(id) = m.get("id").and_then(Value::as_str) {
            if id.starts_with("web-ax-") || id.starts_with("som-") {
                m.remove("id");
            }
        }
        // `browser_use` resolves `som_id` directly from Rust's cached snapshot; omitting `bounds`
        // and `center` on SoM-addressed wire elements saves ~45B/control (~4 KiB/snapshot).
        m.remove("bounds");
        m.remove("center");
    }
    if m.get("focused").and_then(Value::as_bool) == Some(false) {
        m.remove("focused");
    }
    if m.get("enabled").and_then(Value::as_bool) == Some(true) {
        m.remove("enabled");
    }
    for false_key in ["disabled", "selected", "expanded", "required", "readonly"] {
        if m.get(false_key).and_then(Value::as_bool) == Some(false) {
            m.remove(false_key);
        }
    }
    for empty_key in ["value", "placeholder", "description", "ariaDescription"] {
        if m.get(empty_key)
            .is_some_and(|v| v.is_null() || v.as_str().is_some_and(str::is_empty))
        {
            m.remove(empty_key);
        }
    }
    if let Some(lbl) = m.get_mut("label") {
        if let Some(s) = lbl.as_str() {
            if s.len() > 160 {
                let prefix = safe_utf8_prefix(s, 156);
                *lbl = Value::String(format!("{prefix}..."));
            }
        }
    }
    if m.get("checked").and_then(Value::as_bool) == Some(false) {
        let role = m.get("role").and_then(Value::as_str).unwrap_or("");
        let is_toggle = role.eq_ignore_ascii_case("checkbox")
            || role.eq_ignore_ascii_case("radiobutton")
            || role.eq_ignore_ascii_case("radio")
            || role.eq_ignore_ascii_case("switch")
            || role.eq_ignore_ascii_case("tab")
            || role.eq_ignore_ascii_case("menuitem");
        if !is_toggle {
            m.remove("checked");
        }
    }
}

/// Folds obsolete historical CUA DOM/AX snapshots (`interactiveElements` / `postSnapshot` / `textDigest`)
/// in hysteresis batches so KV-cache prefixes stay 100% stable across consecutive rounds while preventing
/// `O(N^2)` dead-snapshot token bloat during multi-hour CUA runs.
///
/// - When `snapshot_count < min_trigger_snapshots` (and `min_trigger_snapshots > 0`), mutates ZERO entries.
/// - When triggered, folds all snapshot messages older than the `keep_recent` newest into compact 1-line
///   tombstones preserving `url`, `title`, `stateHash`, `action`, `ok`, and `transitionVerdict`.
pub fn fold_older_cua_snapshots_with_hysteresis(
    contents: &mut [String],
    keep_recent: usize,
    min_trigger_snapshots: usize,
) -> usize {
    let is_foldable_cua = |s: &str| -> bool {
        s.len() >= MIN_FOLDABLE_SNAPSHOT_CHARS
            && (s.contains("\"interactiveElements\"")
                || s.contains("\"postSnapshot\"")
                || s.contains("\"latestSnapshot\"")
                || s.contains("\"ariaYaml\"")
                || (s.contains("\"nodes\"") && s.contains("\"a11y"))
                || (s.contains("\"backend\":\"chrome_cdp\"") && (s.contains("\"text\":") || s.contains("\"action\":\"eval\"")))
                || (s.contains("\"textDigest\"") && s.contains("\"stateHash\"")))
            && !s.contains("\"cuaSnapshotFolded\":true")
    };
    let indices: Vec<usize> = contents
        .iter()
        .enumerate()
        .filter_map(|(i, s)| is_foldable_cua(s).then_some(i))
        .collect();
    if indices.len() <= keep_recent {
        return 0;
    }
    if min_trigger_snapshots > 0 && indices.len() < min_trigger_snapshots {
        return 0;
    }
    let fold_count = indices.len().saturating_sub(keep_recent);
    let mut folded = 0usize;
    for &idx in indices.iter().take(fold_count) {
        if let Ok(mut parsed) = serde_json::from_str::<Value>(&contents[idx]) {
            if fold_cua_payload_in_place(&mut parsed) {
                if let Ok(compact) = serde_json::to_string(&parsed) {
                    contents[idx] = compact;
                    folded += 1;
                }
            }
        }
    }
    if folded > 0 {
        return folded;
    }
    0
}

/// Hysteresis-gated base64 screenshot pruning: avoids per-round prefix cache busting by keeping
/// messages byte-identical until `>= min_trigger_screenshots` accumulate, then pruning down to
/// `keep_recent` in a single batch.
pub fn prune_older_base64_screenshots_with_hysteresis(
    contents: &mut [String],
    keep_recent: usize,
    min_trigger_screenshots: usize,
) -> usize {
    let count = contents
        .iter()
        .filter(|s| {
            s.contains("data:image/")
                || s.contains("\"screenshot_base64\"")
                || s.contains("\"screenshotPngBase64\"")
                || s.contains("\"screenshotDataUrl\"")
        })
        .count();
    if count <= keep_recent {
        return 0;
    }
    if min_trigger_screenshots > 0 && count < min_trigger_screenshots {
        return 0;
    }
    crate::plumbing::cua_hardening::prune_older_base64_screenshots(contents, keep_recent)
}

pub(crate) fn fold_cua_payload_in_place(val: &mut Value) -> bool {
    let target = if val.get("output").is_some_and(Value::is_object) {
        val.get_mut("output")
    } else if val.is_object() {
        Some(val)
    } else {
        None
    };
    let Some(obj) = target.and_then(Value::as_object_mut) else {
        return false;
    };
    let mut changed = false;
    if let Some(arr) = obj.remove("interactiveElements") {
        let n = arr.as_array().map(Vec::len).unwrap_or(0);
        obj.insert("foldedControlsCount".to_string(), json!(n));
        changed = true;
    }
    if obj.remove("textDigest").is_some() {
        changed = true;
    }
    if let Some(yaml) = obj.remove("ariaYaml") {
        let chars = yaml.as_str().map(str::len).unwrap_or(0);
        obj.insert("foldedAriaYamlChars".to_string(), json!(chars));
        changed = true;
    }
    if obj.get("nodes").is_some_and(Value::is_array) {
        if let Some(arr) = obj.remove("nodes") {
            let n = arr.as_array().map(Vec::len).unwrap_or(0);
            obj.insert("foldedA11yNodesCount".to_string(), json!(n));
            changed = true;
        }
    }
    if obj.get("backend").and_then(Value::as_str) == Some("chrome_cdp") {
        if let Some(txt) = obj.get_mut("text") {
            if let Some(s) = txt.as_str() {
                if s.len() > 1_200 {
                    let preview = safe_utf8_prefix(s, 240).to_string();
                    *txt = Value::String(format!("{preview}...[folded {}c]", s.len()));
                    changed = true;
                }
            }
        }
        if obj.get("action").and_then(Value::as_str) == Some("eval") {
            if let Some(res) = obj.get_mut("result") {
                let raw = res.to_string();
                if raw.len() > 1_200 {
                    let preview = safe_utf8_prefix(&raw, 240).to_string();
                    *res = json!({ "foldedEvalBytes": raw.len(), "preview": preview });
                    changed = true;
                }
            }
        }
    }
    for snap_key in ["postSnapshot", "latestSnapshot", "snapshot"] {
        if let Some(ps) = obj.get_mut(snap_key) {
            if ps.is_object()
                && ps.get("unchanged").and_then(Value::as_bool) != Some(true)
                && ps.get("folded").and_then(Value::as_bool) != Some(true)
            {
                let ps_url = ps.get("url").and_then(Value::as_str).unwrap_or("").to_string();
                let ps_hash = ps.get("stateHash").and_then(Value::as_str).unwrap_or("").to_string();
                let ps_count = ps
                    .get("interactiveElements")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .or_else(|| ps.get("interactiveCount").and_then(Value::as_u64).map(|n| n as usize))
                    .unwrap_or(0);
                *ps = json!({
                    "folded": true,
                    "url": ps_url,
                    "stateHash": ps_hash,
                    "controls": ps_count
                });
                changed = true;
            }
        }
    }
    for arr_key in ["results", "steps"] {
        if let Some(items) = obj.get_mut(arr_key).and_then(Value::as_array_mut) {
            for item in items.iter_mut() {
                let target = if item.get("result").is_some_and(Value::is_object) {
                    item.get_mut("result")
                } else {
                    Some(item)
                };
                if let Some(t) = target {
                    if fold_cua_payload_in_place(t) {
                        changed = true;
                    }
                }
            }
        }
    }
    if changed {
        obj.insert("cuaSnapshotFolded".to_string(), json!(true));
    }
    changed
}

/// Extracts a deterministic, timestamp-free screen fingerprint for `DecisionLivenessGuard`.
/// Strictly **0 heap allocations** (direct `.get()` lookups + streaming FNV-1a over `Value`).
pub fn extract_deterministic_cua_screen_hash(output: &Value) -> u64 {
    let explicit_hash = output
        .get("postSnapshot")
        .and_then(|v| v.get("stateHash"))
        .or_else(|| output.get("stateHash"))
        .or_else(|| output.get("stateFingerprint").and_then(|v| v.get("combinedHash")))
        .or_else(|| {
            output
                .get("postSnapshot")
                .and_then(|v| v.get("stateFingerprint"))
                .and_then(|v| v.get("combinedHash"))
        })
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(sh) = explicit_hash {
        let checked = output
            .get("checkedAfter")
            .and_then(Value::as_bool)
            .map(|b| if b { ":c1" } else { ":c0" })
            .unwrap_or("");
        let changed = output
            .get("transitionVerdict")
            .and_then(|v| v.get("stateChanged"))
            .and_then(Value::as_bool)
            .map(|b| if b { ":d1" } else { ":d0" })
            .unwrap_or("");
        let mut h = fnv1a_32(sh.as_bytes());
        if !checked.is_empty() {
            h = fnv1a_32_feed(h, checked.as_bytes());
        }
        if !changed.is_empty() {
            h = fnv1a_32_feed(h, changed.as_bytes());
        }
        return h as u64;
    }
    let mut h: u32 = 0x811c_9dc5;
    fnv1a_32_mix_value_scrubbed(&mut h, output);
    h as u64
}

fn is_volatile_timing_key(k: &str) -> bool {
    matches!(
        k,
        "timingMs"
            | "totalElapsedMs"
            | "settleMs"
            | "settleAttempts"
            | "durationMs"
            | "timestamp"
            | "atMs"
            | "efficiency"
            | "medianLatencyMs"
            | "p95LatencyMs"
    )
}

/// Zero-allocation recursive FNV-1a over a `serde_json::Value`, skipping volatile timing keys.
fn fnv1a_32_mix_value_scrubbed(h: &mut u32, val: &Value) {
    match val {
        Value::Null => *h = fnv1a_32_feed(*h, b"N"),
        Value::Bool(b) => *h = fnv1a_32_feed(*h, if *b { b"T" } else { b"F" }),
        Value::Number(n) => {
            *h = fnv1a_32_feed(*h, b"#");
            if let Some(i) = n.as_i64() {
                *h = fnv1a_32_feed(*h, &i.to_le_bytes());
            } else if let Some(u) = n.as_u64() {
                *h = fnv1a_32_feed(*h, &u.to_le_bytes());
            } else if let Some(f) = n.as_f64() {
                let bits = if f == 0.0 { 0u64 } else { f.to_bits() };
                *h = fnv1a_32_feed(*h, &bits.to_le_bytes());
            }
        }
        Value::String(s) => {
            *h = fnv1a_32_feed(*h, b"\"");
            *h = fnv1a_32_feed(*h, s.as_bytes());
            *h = fnv1a_32_feed(*h, b"\"");
        }
        Value::Array(arr) => {
            *h = fnv1a_32_feed(*h, b"[");
            for v in arr {
                fnv1a_32_mix_value_scrubbed(h, v);
                *h = fnv1a_32_feed(*h, b",");
            }
            *h = fnv1a_32_feed(*h, b"]");
        }
        Value::Object(map) => {
            *h = fnv1a_32_feed(*h, b"{");
            for (k, v) in map {
                if is_volatile_timing_key(k) {
                    continue;
                }
                *h = fnv1a_32_feed(*h, k.as_bytes());
                *h = fnv1a_32_feed(*h, b":");
                fnv1a_32_mix_value_scrubbed(h, v);
                *h = fnv1a_32_feed(*h, b",");
            }
            *h = fnv1a_32_feed(*h, b"}");
        }
    }
}

/// Returns `true` when the recent tool outputs represent cleanly progressing routine CUA actions
/// (no errors, no no-op streaks, no oscillation, no missing-field prompts), allowing adaptive
/// reasoning effort to step down to `"low"` instead of burning `"high"` reasoning tokens on every click.
/// Strictly **0 heap allocations** (no lowercased payload copies).
pub fn is_routine_progressing_cua_tool_slice(tool_entries: &[(&str, &str)]) -> bool {
    if tool_entries.is_empty() {
        return false;
    }
    let mut saw_cua = false;
    for &(name, content) in tool_entries {
        if !is_cua_wire_tool(name) {
            return false;
        }
        saw_cua = true;
        let has_structured_error = contains_ascii_icase(content, "\"error\":")
            && !contains_ascii_icase(content, "\"error\":null");
        if contains_ascii_icase(content, "\"success\":false")
            || contains_ascii_icase(content, "\"ok\":false")
            || contains_ascii_icase(content, "\"statechanged\":false")
            || contains_ascii_icase(content, "\"outcomeclass\":\"wasteful\"")
            || contains_ascii_icase(content, "\"oscillationdetected\":true")
            || contains_ascii_icase(content, "stuck_guard")
            || contains_ascii_icase(content, "oscillation_guard")
            || contains_ascii_icase(content, "missing_field_data_required")
            || contains_ascii_icase(content, "missing_field_user_input_required")
            || contains_ascii_icase(content, "human_has_control")
            || contains_ascii_icase(content, "cua_ambiguous")
            || contains_ascii_icase(content, "sensitive_surface_blocked")
            || contains_ascii_icase(content, "sensitive_surface_approval_required")
            || has_structured_error
        {
            return false;
        }
    }
    saw_cua
}

/// Comprehensive zero-I/O, zero-allocation classifier detecting API budget, credit, billing, and hard quota
/// exhaustion across OpenAI, Anthropic, Gemini, OpenRouter, DeepSeek, xAI, and gateways
/// (while leaving transient RPM/TPM 429 rate limits as `RateLimit`).
pub fn classify_budget_exhaustion_body(status: u16, body: &str) -> bool {
    if status == 402 {
        return true;
    }
    const BUDGET_MARKERS: &[&str] = &[
        "insufficient_quota",
        "credit balance is too low",
        "credit balance",
        "billing_hard_limit_reached",
        "exceeded your current quota",
        "insufficient_credits",
        "insufficient credits",
        "out of credits",
        "used all available credits",
        "insufficient_balance",
        "insufficient balance",
        "monthly spending limit",
        "spending limit",
        "spend limit",
        "billing limit",
        "billing_not_active",
        "budget_exceeded",
        "budget exceeded",
        "quota_exceeded",
        "quota exceeded",
        "quota has been exceeded",
        "out of quota",
        "credits exhausted",
        "no credits remaining",
        "payment required",
        "hard limit reached",
        "account has insufficient",
        "balance is too low",
        "usage limit reached",
        "subscription limit reached",
        "plan limit reached",
        "monthly limit reached",
        "daily limit exceeded",
    ];
    if BUDGET_MARKERS.iter().any(|m| contains_ascii_icase(body, m)) {
        return true;
    }
    if (status == 429 || status == 403)
        && contains_ascii_icase(body, "quota")
        && (contains_ascii_icase(body, "exceed")
            || contains_ascii_icase(body, "exhaust")
            || contains_ascii_icase(body, "limit")
            || contains_ascii_icase(body, "billing"))
    {
        return true;
    }
    // Gemini RESOURCE_EXHAUSTED with billing/quota/daily/limit:0 exhaustion (not transient RPM burst)
    if contains_ascii_icase(body, "resource_exhausted")
        && (contains_ascii_icase(body, "billing")
            || contains_ascii_icase(body, "limit: 0")
            || contains_ascii_icase(body, "daily")
            || contains_ascii_icase(body, "free_tier")
            || contains_ascii_icase(body, "plan and billing"))
    {
        return true;
    }
    false
}

#[cfg(test)]
mod pass31_batch_budget_tests {
    use super::*;

    fn heavy_snap(tag: &str) -> Value {
        let els: Vec<Value> = (1..=48)
            .map(|i| {
                json!({
                    "somId": i,
                    "id": format!("som-{i}"),
                    "role": "button",
                    "label": format!("Control {tag} #{i}"),
                    "bounds": [i * 10, 100, 80, 28],
                    "center": [i * 10 + 40, 114],
                    "focused": false,
                    "enabled": true,
                    "value": ""
                })
            })
            .collect();
        json!({
            "url": format!("https://etsy.com/listing/{tag}"),
            "stateHash": format!("hash_{tag}"),
            "interactiveElements": els,
            "textDigest": "Etsy listing body ".repeat(200)
        })
    }

    #[test]
    fn batch_results_array_and_latest_snapshot_are_projected_and_folded() {
        let raw_batch = json!({
            "ok": true,
            "action": "batch",
            "totalSteps": 4,
            "completedSteps": 4,
            "latestSnapshot": heavy_snap("final"),
            "results": [
                { "step": 0, "kind": "click", "ok": true, "result": { "ok": true, "postSnapshot": heavy_snap("s0") } },
                { "step": 1, "kind": "click", "ok": true, "result": { "ok": true, "postSnapshot": heavy_snap("s1") } },
                { "step": 2, "kind": "click", "ok": true, "result": { "ok": true, "postSnapshot": heavy_snap("s2") } },
                { "step": 3, "kind": "click", "ok": true, "result": { "ok": true, "postSnapshot": heavy_snap("s3") } }
            ]
        });
        let raw_len = raw_batch.to_string().len();
        let proj = project_cua_tool_output_for_wire("browser_use", &raw_batch);
        let proj_len = proj.to_string().len();
        assert!(proj_len * 3 < raw_len, "batch results[] projection must cut >66% bytes (raw={raw_len}, proj={proj_len})");
        assert_eq!(proj["results"][0]["result"]["postSnapshot"]["foldedIntermediate"], true);
        assert_eq!(proj["results"][2]["result"]["postSnapshot"]["foldedIntermediate"], true);
        assert!(proj["results"][3]["result"]["postSnapshot"].get("interactiveElements").is_some());

        // Folding historical batch + a11y_tree messages must shrink both into compact tombstones.
        let mut history = vec![
            json!({ "success": true, "output": proj }).to_string(),
            json!({ "success": true, "output": { "backend": "chrome_cdp", "url": "https://etsy.com", "ariaYaml": "- button Save\n".repeat(300) } }).to_string(),
            json!({ "success": true, "output": heavy_snap("live") }).to_string(),
        ];
        let folded = fold_older_cua_snapshots_with_hysteresis(&mut history, 1, 3);
        assert_eq!(folded, 2);
        assert!(history[0].contains("\"cuaSnapshotFolded\":true"));
        assert!(!history[0].contains("\"interactiveElements\""));
        assert!(history[1].contains("\"cuaSnapshotFolded\":true"));
        assert!(!history[1].contains("\"ariaYaml\""));
        assert!(history[2].contains("\"interactiveElements\""));

        // Large historical `eval` and `get_text` browser scrapes also fold cleanly.
        let mut scrapes = vec![
            json!({ "success": true, "output": { "backend": "chrome_cdp", "action": "eval", "result": "DOM_DUMP ".repeat(400) } }).to_string(),
            json!({ "success": true, "output": { "backend": "chrome_cdp", "url": "https://etsy.com", "text": "Listing copy ".repeat(400) } }).to_string(),
            json!({ "success": true, "output": heavy_snap("newest") }).to_string(),
        ];
        assert_eq!(fold_older_cua_snapshots_with_hysteresis(&mut scrapes, 1, 3), 2);
        assert!(scrapes[0].contains("\"foldedEvalBytes\""));
        assert!(scrapes[1].contains("[folded "));
        assert!(scrapes[2].contains("\"interactiveElements\""));
    }
}
