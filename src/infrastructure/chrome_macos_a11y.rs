// [LAYER: INFRASTRUCTURE]
//! Zero-popup Tier-2 macOS Chrome Native AX Accessibility Engine (`a11y_tree`, `a11y_diff`,
//! `a11y_audit`, `a11y_query`, `landmarks`, `jump_landmark`).
//! One-way DAG dependency on `chrome_macos_fallback_helpers` (`SPI-201` cycle-free).

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_macos_fallback_helpers::{observe_enriched_web_area, register_macos_a11y_ref_map, store_cached_snapshot};
use crate::infrastructure::macos_ax_native::focus_cached_som_element_native;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::web_a11y_diff::{audit_wcag_operability, diff_a11y_snapshots};
use crate::plumbing::web_a11y_query::{diagnose_a11y_actionability, normalize_dom_snapshot_to_a11y_scoped, query_a11y_nodes, suggest_nearest_a11y_candidates};
use crate::plumbing::web_a11y_tree::{A11yQueryFilter, A11ySnapshotOptions, NormalizedA11ySnapshot};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn prev_macos_a11y_lock() -> &'static Mutex<Option<NormalizedA11ySnapshot>> {
    static PREV: OnceLock<Mutex<Option<NormalizedA11ySnapshot>>> = OnceLock::new();
    PREV.get_or_init(|| Mutex::new(None))
}

fn parse_macos_a11y_opts(args: &Value, default_max: usize) -> A11ySnapshotOptions {
    let format = args.get("format").and_then(Value::as_str).unwrap_or("both").trim().to_ascii_lowercase();
    A11ySnapshotOptions {
        max_nodes: args.get("max_elements").or_else(|| args.get("max_nodes")).and_then(Value::as_u64).unwrap_or(default_max as u64) as usize,
        max_depth: args.get("max_depth").or_else(|| args.get("maxDepth")).and_then(Value::as_u64).map(|d| d as usize),
        landmark_filter: args.get("landmark").and_then(Value::as_str).map(str::to_string),
        interactive_only: args.get("interactive_only").or_else(|| args.get("interactiveOnly")).and_then(Value::as_bool).unwrap_or(false),
        include_yaml: format != "nodes_only",
    }
}

/// Captures a normalized accessibility snapshot from the native macOS `AXWebArea` tree and
/// updates the `a11yRef -> somId` mapping table so subsequent `click(a11y_ref=...)` / `fill(a11y_ref=...)`
/// resolve directly in Tier-2 mode without any CDP popup!
fn capture_macos_a11y_snapshot(
    args: &Value,
    approval_pending: bool,
    cancel: Option<&CancellationToken>,
    default_max: usize,
) -> (NormalizedA11ySnapshot, Option<NormalizedA11ySnapshot>, HashMap<String, u64>) {
    let opts = parse_macos_a11y_opts(args, default_max);
    let max_el = opts.max_nodes.clamp(16, 160);
    let (ax, _fp, url, _title) = observe_enriched_web_area(max_el, approval_pending, cancel);
    let (_, _) = store_cached_snapshot(url, ax.clone());

    let mut id_to_som: HashMap<String, u64> = HashMap::new();
    if let Some(els) = ax.get("interactiveElements").and_then(Value::as_array) {
        for el in els {
            if let (Some(id), Some(sid)) = (el.get("id").and_then(Value::as_str), el.get("somId").and_then(Value::as_u64)) {
                id_to_som.insert(id.to_string(), sid);
            }
        }
    }

    let snap = normalize_dom_snapshot_to_a11y_scoped(&ax, &opts);
    let mut ref_to_som: HashMap<String, u64> = HashMap::new();
    for n in &snap.nodes {
        if let Some(&sid) = id_to_som.get(&n.node_id) {
            ref_to_som.insert(n.a11y_ref.clone(), sid);
        }
    }
    register_macos_a11y_ref_map(ref_to_som.clone());

    let prev = {
        let mut g = lock_unpoison(prev_macos_a11y_lock());
        g.replace(snap.clone())
    };
    (snap, prev, ref_to_som)
}

/// Executes `a11y_tree`, `a11y_diff`, `a11y_audit`, `a11y_query`, `landmarks`, and `jump_landmark`
/// natively over macOS Chrome's `AXWebArea` (zero-popup Tier-2 parity).
pub(crate) fn execute_macos_a11y_action(
    action: &str,
    args: &Value,
    approval_pending: bool,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    match action {
        "a11y_tree" | "a11y_snapshot" | "accessibility_tree" => {
            let (snap, _, _) = capture_macos_a11y_snapshot(args, approval_pending, cancel, 120);
            let format = args.get("format").and_then(Value::as_str).unwrap_or("both").trim().to_ascii_lowercase();
            let include_nodes = format != "aria_yaml" && format != "yaml";
            let mut out = json!({
                "backend": "macos_chrome_applescript+ax",
                "action": "a11y_tree",
                "cdpApprovalPending": approval_pending,
                "url": snap.url,
                "title": snap.title,
                "totalRawNodes": snap.total_raw_nodes,
                "retainedNodes": snap.retained_nodes,
                "interactiveCount": snap.interactive_count,
                "activeModal": snap.active_modal,
                "focusedRef": snap.focused_ref,
                "landmarks": snap.landmarks,
                "headings": snap.headings,
                "skipLinks": snap.skip_links,
                "liveRegions": snap.live_regions,
                "validationErrors": snap.validation_errors,
                "ariaYaml": snap.aria_yaml,
            });
            if include_nodes {
                if let Some(o) = out.as_object_mut() {
                    o.insert("nodes".into(), serde_json::to_value(&snap.nodes).unwrap_or_else(|_| json!([])));
                }
            }
            Ok(out)
        }
        "a11y_diff" => {
            let (curr, prev_opt, _) = capture_macos_a11y_snapshot(args, approval_pending, cancel, 140);
            let Some(prev) = prev_opt else {
                return Ok(json!({
                    "backend": "macos_chrome_applescript+ax",
                    "action": "a11y_diff",
                    "firstSnapshot": true,
                    "url": curr.url,
                    "title": curr.title,
                    "retainedNodes": curr.retained_nodes,
                    "ariaYaml": curr.aria_yaml
                }));
            };
            let diff = diff_a11y_snapshots(&prev, &curr);
            Ok(json!({
                "backend": "macos_chrome_applescript+ax",
                "action": "a11y_diff",
                "firstSnapshot": false,
                "diff": diff
            }))
        }
        "a11y_audit" => {
            let (snap, _, _) = capture_macos_a11y_snapshot(args, approval_pending, cancel, 160);
            let audit = audit_wcag_operability(&snap);
            Ok(json!({
                "backend": "macos_chrome_applescript+ax",
                "action": "a11y_audit",
                "audit": audit
            }))
        }
        "a11y_query" | "find_by_role" => {
            let (snap, _, _) = capture_macos_a11y_snapshot(args, approval_pending, cancel, 160);
            let filter = A11yQueryFilter {
                role: args.get("role").and_then(Value::as_str).map(str::to_string),
                name: args.get("name").or_else(|| args.get("label")).and_then(Value::as_str).map(str::to_string),
                exact: args.get("exact").and_then(Value::as_bool).unwrap_or(false),
                landmark: args.get("landmark").and_then(Value::as_str).map(str::to_string),
                expanded: args.get("expanded").and_then(Value::as_bool),
                checked: args.get("checked").and_then(Value::as_bool),
                disabled: args.get("disabled").and_then(Value::as_bool),
                invalid: args.get("invalid").and_then(Value::as_bool),
                required: args.get("required").and_then(Value::as_bool),
                focused: args.get("focused").and_then(Value::as_bool),
                selected: args.get("selected").and_then(Value::as_bool),
                has_popup: args.get("has_popup").or_else(|| args.get("hasPopup")).and_then(Value::as_str).map(str::to_string),
                level: args.get("level").and_then(Value::as_u64).map(|l| l.clamp(1, 6) as u8),
                frame_id: None,
                interactive_only: args.get("interactive_only").or_else(|| args.get("interactiveOnly")).and_then(Value::as_bool).unwrap_or(false),
                nth: args.get("nth").and_then(Value::as_u64).map(|n| n as usize),
                limit: args.get("limit").and_then(Value::as_u64).map(|n| n as usize),
            };
            let matches: Vec<Value> = query_a11y_nodes(&snap.nodes, &filter)
                .into_iter()
                .map(|n| json!({ "node": n, "actionability": diagnose_a11y_actionability(n) }))
                .collect();
            let nearest = if matches.is_empty() {
                suggest_nearest_a11y_candidates(&snap.nodes, filter.role.as_deref(), filter.name.as_deref(), filter.landmark.as_deref(), 5)
            } else {
                Vec::new()
            };
            Ok(json!({
                "backend": "macos_chrome_applescript+ax",
                "action": "a11y_query",
                "url": snap.url,
                "matchCount": matches.len(),
                "matches": matches,
                "nearestCandidates": nearest
            }))
        }
        "landmarks" => {
            let (snap, _, _) = capture_macos_a11y_snapshot(args, approval_pending, cancel, 160);
            Ok(json!({
                "backend": "macos_chrome_applescript+ax",
                "action": "landmarks",
                "url": snap.url,
                "title": snap.title,
                "landmarks": snap.landmarks,
                "headings": snap.headings,
                "skipLinks": snap.skip_links,
                "liveRegions": snap.live_regions,
                "validationErrors": snap.validation_errors
            }))
        }
        "jump_landmark" => {
            let (snap, _, ref_to_som) = capture_macos_a11y_snapshot(args, approval_pending, cancel, 160);
            let want_lm = args.get("landmark").or_else(|| args.get("role")).and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
            let want_hd = args.get("heading").or_else(|| args.get("name")).or_else(|| args.get("label")).and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
            let hit = snap.nodes.iter().find(|n| {
                if !want_hd.is_empty() && n.name.to_ascii_lowercase().contains(&want_hd) {
                    return true;
                }
                !want_lm.is_empty() && (n.role == want_lm || n.landmark.to_ascii_lowercase().contains(&want_lm))
            });
            if let Some(node) = hit {
                let focused = ref_to_som.get(&node.a11y_ref).copied().is_some_and(focus_cached_som_element_native);
                Ok(json!({
                    "backend": "macos_chrome_applescript+ax",
                    "action": "jump_landmark",
                    "jumped": true,
                    "focused": focused,
                    "a11yRef": node.a11y_ref,
                    "role": node.role,
                    "label": node.name
                }))
            } else {
                Ok(json!({
                    "backend": "macos_chrome_applescript+ax",
                    "action": "jump_landmark",
                    "jumped": false,
                    "error": "Matching WCAG landmark or heading not found in active Chrome AXWebArea"
                }))
            }
        }
        other => Err(format!("Unsupported macOS A11y action '{other}'")),
    }
}
