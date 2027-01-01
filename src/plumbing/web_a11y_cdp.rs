// [LAYER: PLUMBING]
//! Pure zero-I/O Chrome DevTools Protocol (`Accessibility.getFullAXTree`) normalizer with
//! priority-stratified pruning, multi-frame OOPIF child-frame stitching, CDP `relatedNodes`
//! extraction (`errormessage`, `describedby`, `controls`, `owns`, `activedescendant`), and
//! fail-closed sensitive-field redaction (one-way DAG edge to `web_a11y_tree`).

use crate::plumbing::web_a11y_tree::{is_interactive_aria_role, is_landmark_role, is_live_region_role, is_sensitive_a11y_field, is_skip_link_candidate, normalize_aria_role_cow, redact_a11y_value, render_aria_yaml_snapshot, A11yHeadingSummary, A11yLandmarkSummary, A11yLiveRegion, A11yNode, A11ySnapshotOptions, NormalizedA11ySnapshot};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) struct NormalizedAxCandidate {
    pub(crate) doc_order: usize,
    pub(crate) priority: u8,
    pub(crate) node: A11yNode,
    pub(crate) is_lm: bool,
    pub(crate) lm_key: String,
    pub(crate) is_heading: bool,
    pub(crate) is_live: bool,
}

/// Zero-allocation ASCII case-insensitive substring check (`needle` must already be ASCII lowercase).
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
fn cdp_ax_str_cow(v: Option<&Value>) -> Cow<'_, str> {
    match v.and_then(|obj| obj.get("value")) {
        Some(Value::String(s)) => Cow::Borrowed(s.trim()),
        Some(Value::Number(n)) => Cow::Owned(n.to_string()),
        Some(Value::Bool(b)) => Cow::Borrowed(if *b { "true" } else { "false" }),
        _ => Cow::Borrowed(""),
    }
}

#[inline]
fn raw_props(node: &Value) -> &[Value] {
    node.get("properties")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

#[inline]
fn find_prop_entry<'a>(props: &'a [Value], key: &str) -> Option<&'a Value> {
    props.iter().find(|p| {
        p.get("name")
            .and_then(Value::as_str)
            .is_some_and(|n| n.eq_ignore_ascii_case(key))
    })
}

/// Zero-allocation nested lookup for `entry["value"]["value"]` (avoids `serde_json::Value::pointer`
/// which allocates 2 `String`s per call to unescape RFC 6901 tokens!).
#[inline]
fn prop_scalar_value(entry: &Value) -> Option<&Value> {
    entry.get("value")?.get("value")
}

/// Zero-allocation boolean property lookup over Chrome CDP's `properties` array (0–12 entries).
#[inline]
fn find_prop_bool(props: &[Value], key: &str) -> Option<bool> {
    match prop_scalar_value(find_prop_entry(props, key)?)? {
        Value::Bool(b) => Some(*b),
        Value::String(s) if s.eq_ignore_ascii_case("true") => Some(true),
        Value::String(s) if s.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

#[inline]
fn find_prop_f64(props: &[Value], key: &str) -> Option<f64> {
    match prop_scalar_value(find_prop_entry(props, key)?)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

#[inline]
fn find_prop_u64(props: &[Value], key: &str) -> Option<u64> {
    prop_scalar_value(find_prop_entry(props, key)?)?.as_u64()
}

fn find_prop_related(entry: &Value) -> String {
    let Some(rel_nodes) = entry.get("value").and_then(|v| v.get("relatedNodes")).and_then(Value::as_array) else {
        return String::new();
    };
    let mut out = String::new();
    for rn in rel_nodes {
        if let Some(txt) = rn.get("text").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            if !out.is_empty() { out.push(' '); }
            out.push_str(txt);
        } else if let Some(idref) = rn.get("idref").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            if !out.is_empty() { out.push(' '); }
            out.push_str(idref);
        } else if let Some(bid) = rn.get("backendDOMNodeId").and_then(Value::as_i64) {
            if !out.is_empty() { out.push(' '); }
            use std::fmt::Write as _;
            let _ = write!(&mut out, "dom:{bid}");
        }
    }
    out
}

/// Extracts scalar `value.value` or CDP `value.relatedNodes` without allocating a per-node HashMap.
fn find_prop_str(props: &[Value], key: &str) -> String {
    let Some(entry) = find_prop_entry(props, key) else {
        return String::new();
    };
    match prop_scalar_value(entry) {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => find_prop_related(entry),
    }
}

/// Zero-allocation scalar borrow for hot predicates (`live`) before deciding whether to keep a node.
#[inline]
fn find_prop_str_borrowed<'a>(props: &'a [Value], key: &str) -> Option<&'a str> {
    match prop_scalar_value(find_prop_entry(props, key)?) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim()),
        _ => None,
    }
}

#[inline]
fn find_prop_tristate(props: &[Value], key: &str) -> Option<String> {
    match prop_scalar_value(find_prop_entry(props, key)?)? {
        Value::Bool(b) => Some(if *b { "true".to_string() } else { "false".to_string() }),
        Value::String(s) if !s.is_empty() => Some(s.to_ascii_lowercase()),
        _ => None,
    }
}

fn collect_cdp_frame_candidates(
    raw_nodes: &[Value],
    frame_id: &str,
    opts: &A11ySnapshotOptions,
    candidates: &mut Vec<NormalizedAxCandidate>,
    landmark_interactive_totals: &mut BTreeMap<String, usize>,
) {
    let mut by_id: HashMap<&str, &Value> = HashMap::with_capacity(raw_nodes.len());
    for n in raw_nodes {
        if let Some(id) = n.get("nodeId").and_then(Value::as_str) {
            by_id.insert(id, n);
        }
    }
    let root_id = raw_nodes
        .first()
        .and_then(|n| n.get("nodeId").and_then(Value::as_str))
        .unwrap_or("");
    if root_id.is_empty() {
        return;
    }

    let lm_filter = opts
        .landmark_filter
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut visited: HashSet<&str> = HashSet::with_capacity(raw_nodes.len().min(4_500));
    let mut lm_pool: Vec<String> = vec![String::new()];
    let mut stack: Vec<(&str, usize, usize, bool)> = Vec::with_capacity(raw_nodes.len().min(512));
    stack.push((root_id, 0, 0, false));
    let mut walked = 0usize;

    while let Some((nid, depth, active_lm_idx, inside_modal)) = stack.pop() {
        if walked >= 4_500 || !visited.insert(nid) {
            continue;
        }
        walked += 1;
        let Some(&raw) = by_id.get(nid) else {
            continue;
        };
        let ignored = raw.get("ignored").and_then(Value::as_bool).unwrap_or(false);
        if ignored {
            if let Some(children) = raw.get("childIds").and_then(Value::as_array) {
                for cid in children.iter().rev() {
                    if let Some(s) = cid.as_str() {
                        stack.push((s, depth, active_lm_idx, inside_modal));
                    }
                }
            }
            continue;
        }

        let raw_role = cdp_ax_str_cow(raw.get("role"));
        let role_cow = normalize_aria_role_cow(&raw_role);
        let role: &str = &role_cow;
        let props = raw_props(raw);
        let is_lm = is_landmark_role(role);
        let modal = find_prop_bool(props, "modal").unwrap_or(false)
            || matches!(role, "dialog" | "alertdialog");
        let now_in_modal = inside_modal || modal;
        let interactive =
            is_interactive_aria_role(role) || find_prop_bool(props, "focusable").unwrap_or(false);
        let is_heading = role == "heading";
        let live_borrowed = find_prop_str_borrowed(props, "live");
        let is_live = live_borrowed.is_some_and(|l| l != "off") || is_live_region_role(role);

        let name_cow = cdp_ax_str_cow(raw.get("name"));
        let next_lm_idx = if is_lm {
            let lm_str = if name_cow.is_empty() {
                role.to_string()
            } else {
                format!("{role}:{name_cow}")
            };
            lm_pool.push(lm_str);
            lm_pool.len() - 1
        } else {
            active_lm_idx
        };

        let active_lm: &str = &lm_pool[active_lm_idx];
        let next_lm: &str = &lm_pool[next_lm_idx];
        let depth_ok = opts.max_depth.is_none_or(|md| depth <= md);
        let lm_ok = lm_filter.as_ref().is_none_or(|want| {
            contains_ascii_icase(active_lm, want.as_str())
                || contains_ascii_icase(next_lm, want.as_str())
                || role == want.as_str()
        });

        let structural_keep = !matches!(
            role,
            "none" | "presentation" | "generic" | "inlinetextbox" | "linebreak" | "document"
        ) && (interactive
            || is_lm
            || is_heading
            || is_live
            || (!name_cow.is_empty()
                && matches!(role, "img" | "table" | "list" | "article" | "tabpanel" | "tablist")));

        let keep = structural_keep
            && depth_ok
            && lm_ok
            && (!opts.interactive_only || interactive || is_lm || is_live || modal);
        let next_depth = if structural_keep { depth + 1 } else { depth };

        if keep {
            let name = name_cow.into_owned();
            let raw_desc = cdp_ax_str_cow(raw.get("description"));
            let description = if !raw_desc.is_empty() {
                raw_desc.into_owned()
            } else {
                find_prop_str(props, "describedby")
            };
            let raw_val = cdp_ax_str_cow(raw.get("value"));
            let backend_dom_node_id = raw.get("backendDOMNodeId").and_then(Value::as_i64);
            let live = live_borrowed
                .map(str::to_string)
                .unwrap_or_else(|| find_prop_str(props, "live"));

            let disabled = find_prop_bool(props, "disabled").unwrap_or(false);
            let focused = find_prop_bool(props, "focused").unwrap_or(false);
            let required = find_prop_bool(props, "required").unwrap_or(false);
            let invalid_raw = find_prop_str(props, "invalid");
            let invalid = !invalid_raw.is_empty()
                && !invalid_raw.eq_ignore_ascii_case("false")
                && !invalid_raw.eq_ignore_ascii_case("none");
            let readonly = find_prop_bool(props, "readonly").unwrap_or(false);
            let busy = find_prop_bool(props, "busy").unwrap_or(false);
            let autocomplete = find_prop_str(props, "autocomplete");
            let protected = find_prop_bool(props, "protected").unwrap_or(false);
            let sensitive = is_sensitive_a11y_field(&raw_role, &name, &autocomplete, protected);
            let value = redact_a11y_value(&raw_val, sensitive);
            let checked = find_prop_tristate(props, "checked");
            let expanded = find_prop_bool(props, "expanded");
            let selected = find_prop_bool(props, "selected");
            let pressed = find_prop_tristate(props, "pressed");
            let level = find_prop_u64(props, "level").map(|l| l.clamp(1, 6) as u8);
            let current = find_prop_str(props, "current");
            let has_popup = find_prop_str(props, "haspopup");
            let error_message = find_prop_str(props, "errormessage");
            let href = find_prop_str(props, "url");
            let controls = find_prop_str(props, "controls");
            let owns = find_prop_str(props, "owns");
            let active_descendant = find_prop_str(props, "activedescendant");
            let key_shortcuts = find_prop_str(props, "keyshortcuts");
            let role_description = find_prop_str(props, "roledescription");
            let value_min = find_prop_f64(props, "valuemin");
            let value_max = find_prop_f64(props, "valuemax");
            let value_text = if sensitive {
                String::new()
            } else {
                find_prop_str(props, "valuetext")
            };

            if interactive && !next_lm.is_empty() {
                if let Some(cnt) = landmark_interactive_totals.get_mut(next_lm) {
                    *cnt += 1;
                } else {
                    landmark_interactive_totals.insert(next_lm.to_string(), 1);
                }
            }

            let is_skip = is_skip_link_candidate(role, &name, &href);
            let in_primary_lm = active_lm.starts_with("main")
                || active_lm.starts_with("form")
                || active_lm.starts_with("dialog")
                || active_lm.starts_with("alertdialog")
                || active_lm.starts_with("search");
            let priority = if now_in_modal || focused || invalid || is_live || is_skip {
                0
            } else if is_lm || is_heading || (interactive && (in_primary_lm || active_lm.is_empty())) {
                1
            } else if interactive {
                2
            } else {
                3
            };

            let doc_order = candidates.len();
            candidates.push(NormalizedAxCandidate {
                doc_order,
                priority,
                is_lm,
                lm_key: next_lm.to_string(),
                is_heading,
                is_live,
                node: A11yNode {
                    a11y_ref: String::new(),
                    node_id: if frame_id.is_empty() { nid.to_string() } else { format!("{frame_id}:{nid}") },
                    backend_dom_node_id,
                    role: role_cow.into_owned(),
                    name,
                    description,
                    value,
                    landmark: active_lm.to_string(),
                    depth,
                    level,
                    interactive,
                    disabled,
                    focused,
                    required,
                    invalid,
                    readonly,
                    busy,
                    modal,
                    sensitive,
                    checked,
                    expanded,
                    selected,
                    pressed,
                    current,
                    live,
                    has_popup,
                    error_message,
                    autocomplete,
                    href,
                    controls,
                    owns,
                    active_descendant,
                    key_shortcuts,
                    role_description,
                    value_min,
                    value_max,
                    value_text,
                    frame_id: frame_id.to_string(),
                },
            });
        }

        if let Some(children) = raw.get("childIds").and_then(Value::as_array) {
            for cid in children.iter().rev() {
                if let Some(s) = cid.as_str() {
                    stack.push((s, next_depth, next_lm_idx, now_in_modal));
                }
            }
        }
    }
}

/// Normalizes a raw CDP `Accessibility.getFullAXTree` response into a priority-stratified,
/// landmark-indexed, Playwright-style ARIA snapshot with stable `a11yRef` (`ax-1`, `ax-2`, ...).
pub fn normalize_cdp_ax_tree(
    raw_nodes: &[Value],
    url: &str,
    title: &str,
    max_nodes: usize,
) -> NormalizedA11ySnapshot {
    normalize_cdp_ax_tree_scoped(
        raw_nodes,
        &[],
        url,
        title,
        &A11ySnapshotOptions { max_nodes, ..Default::default() },
    )
}

/// Multi-frame OOPIF + scoped + priority-stratified CDP AXTree normalizer.
/// Guarantees that a 200-link navigation header NEVER starves `<main>`, active modals,
/// focused inputs, validation errors, or live region announcements when capping to `max_nodes`.
pub fn normalize_cdp_ax_tree_scoped(
    raw_nodes: &[Value],
    child_frames: &[(String, Vec<Value>)],
    url: &str,
    title: &str,
    opts: &A11ySnapshotOptions,
) -> NormalizedA11ySnapshot {
    let mut candidates: Vec<NormalizedAxCandidate> = Vec::new();
    let mut lm_totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_raw = raw_nodes.len();

    collect_cdp_frame_candidates(raw_nodes, "", opts, &mut candidates, &mut lm_totals);
    for (fid, fnodes) in child_frames {
        total_raw += fnodes.len();
        collect_cdp_frame_candidates(fnodes, fid, opts, &mut candidates, &mut lm_totals);
    }
    finalize_cdp_ax_candidates(candidates, &lm_totals, total_raw, 1 + child_frames.len(), url, title, opts)
}

/// Shared priority-stratified quota pruning & summary assembly for both typed and `Value` CDP paths.
pub(crate) fn finalize_cdp_ax_candidates(
    candidates: Vec<NormalizedAxCandidate>,
    lm_totals: &BTreeMap<String, usize>,
    total_raw: usize,
    frame_count: usize,
    url: &str,
    title: &str,
    opts: &A11ySnapshotOptions,
) -> NormalizedA11ySnapshot {
    let cap = opts.max_nodes.clamp(16, 400);
    let truncated = candidates.len() > cap;
    let mut omitted_by_landmark: BTreeMap<String, usize> = BTreeMap::new();
    let kept_indices: Vec<usize> = if !truncated {
        (0..candidates.len()).collect()
    } else {
        let mut order: Vec<usize> = (0..candidates.len()).collect();
        order.sort_by_key(|&i| (candidates[i].priority, candidates[i].doc_order));
        let mut chosen: Vec<usize> = Vec::with_capacity(cap);
        let mut deferred: Vec<usize> = Vec::new();
        let mut sec_lm_counts: HashMap<&str, usize> = HashMap::new();
        let sec_lm_quota = (cap / 3).max(16);

        for idx in order {
            if chosen.len() >= cap {
                let lm = if candidates[idx].node.landmark.is_empty() {
                    "document"
                } else {
                    candidates[idx].node.landmark.as_str()
                };
                if let Some(cnt) = omitted_by_landmark.get_mut(lm) {
                    *cnt += 1;
                } else {
                    omitted_by_landmark.insert(lm.to_string(), 1);
                }
                continue;
            }
            let c = &candidates[idx];
            if c.priority >= 2 && !c.node.landmark.is_empty() {
                let cnt = sec_lm_counts.entry(c.node.landmark.as_str()).or_insert(0);
                if *cnt >= sec_lm_quota {
                    deferred.push(idx);
                    continue;
                }
                *cnt += 1;
            }
            chosen.push(idx);
        }
        for idx in deferred {
            if chosen.len() < cap {
                chosen.push(idx);
            } else {
                let lm = if candidates[idx].node.landmark.is_empty() {
                    "document"
                } else {
                    candidates[idx].node.landmark.as_str()
                };
                if let Some(cnt) = omitted_by_landmark.get_mut(lm) {
                    *cnt += 1;
                } else {
                    omitted_by_landmark.insert(lm.to_string(), 1);
                }
            }
        }
        chosen.sort_unstable();
        chosen
    };

    let mut candidates_opt: Vec<Option<NormalizedAxCandidate>> = candidates.into_iter().map(Some).collect();
    let mut nodes: Vec<A11yNode> = Vec::with_capacity(kept_indices.len());
    let mut landmarks: Vec<A11yLandmarkSummary> = Vec::new();
    let mut headings: Vec<A11yHeadingSummary> = Vec::new();
    let mut skip_links: Vec<Value> = Vec::new();
    let mut live_regions: Vec<A11yLiveRegion> = Vec::new();
    let mut validation_errors: Vec<Value> = Vec::new();
    let mut discovered_shortcuts: Vec<Value> = Vec::new();
    let mut active_modal: Option<String> = None;
    let mut focused_ref: Option<String> = None;

    for (seq, idx) in kept_indices.into_iter().enumerate() {
        let Some(c) = candidates_opt[idx].take() else {
            continue;
        };
        let a11y_ref = format!("ax-{}", seq + 1);
        let mut n = c.node;
        n.a11y_ref = a11y_ref.clone();

        if n.modal && active_modal.is_none() {
            active_modal = Some(if n.name.is_empty() { n.role.clone() } else { n.name.clone() });
        }
        if n.focused && focused_ref.is_none() {
            focused_ref = Some(a11y_ref.clone());
        }
        if !n.key_shortcuts.is_empty() && discovered_shortcuts.len() < 16 {
            discovered_shortcuts.push(json!({
                "a11yRef": a11y_ref,
                "role": n.role,
                "name": n.name,
                "shortcut": n.key_shortcuts
            }));
        }
        if c.is_lm {
            landmarks.push(A11yLandmarkSummary {
                a11y_ref: a11y_ref.clone(),
                role: n.role.clone(),
                name: n.name.clone(),
                backend_dom_node_id: n.backend_dom_node_id,
                interactive_count: lm_totals.get(&c.lm_key).copied().unwrap_or(0),
            });
        }
        if c.is_heading && !n.name.is_empty() {
            headings.push(A11yHeadingSummary {
                a11y_ref: a11y_ref.clone(),
                level: n.level.unwrap_or(2),
                text: n.name.clone(),
                landmark: n.landmark.clone(),
            });
        }
        if is_skip_link_candidate(&n.role, &n.name, &n.href) && skip_links.len() < 8 {
            skip_links.push(json!({
                "a11yRef": a11y_ref,
                "name": n.name,
                "href": n.href,
                "backendDOMNodeId": n.backend_dom_node_id
            }));
        }
        if c.is_live && (!n.name.is_empty() || !n.description.is_empty()) && live_regions.len() < 12 {
            live_regions.push(A11yLiveRegion {
                a11y_ref: a11y_ref.clone(),
                role: n.role.clone(),
                politeness: if n.live.is_empty() {
                    if n.role == "alert" { "assertive".into() } else { "polite".into() }
                } else {
                    n.live.clone()
                },
                text: if !n.name.is_empty() { n.name.clone() } else { n.description.clone() },
            });
        }
        if n.invalid && validation_errors.len() < 16 {
            validation_errors.push(json!({
                "a11yRef": a11y_ref,
                "role": n.role,
                "name": n.name,
                "errorMessage": if !n.error_message.is_empty() { n.error_message.clone() } else { n.description.clone() },
                "backendDOMNodeId": n.backend_dom_node_id
            }));
        }
        nodes.push(n);
    }

    let interactive_count = nodes.iter().filter(|n| n.interactive).count();
    let aria_yaml = if opts.include_yaml {
        render_aria_yaml_snapshot(&nodes, cap.min(200), 10_000)
    } else {
        String::new()
    };

    NormalizedA11ySnapshot {
        url: url.to_string(),
        title: title.to_string(),
        total_raw_nodes: total_raw,
        retained_nodes: nodes.len(),
        interactive_count,
        truncated,
        omitted_by_landmark,
        frame_count,
        active_modal,
        focused_ref,
        discovered_shortcuts,
        landmarks,
        headings,
        skip_links,
        live_regions,
        validation_errors,
        nodes,
        aria_yaml,
    }
}
