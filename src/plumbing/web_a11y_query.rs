// [LAYER: PLUMBING]
//! Playwright-style `getByRole` semantic query engine, self-healing nearest-candidate matcher,
//! WCAG actionability pre-flight diagnostics, and hierarchical DOM/AX-to-A11y snapshot normalizer
//! (strictly acyclic one-way DAG edge to `web_a11y_tree`).

use crate::plumbing::hash_and_math::levenshtein;
use crate::plumbing::web_a11y_tree::{is_sensitive_a11y_field, is_skip_link_candidate, normalize_aria_role, redact_a11y_value, render_aria_yaml_snapshot, A11yHeadingSummary, A11yLandmarkSummary, A11yLiveRegion, A11yNode, A11yQueryFilter, A11ySnapshotOptions, NormalizedA11ySnapshot};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[inline]
fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle_lower.as_bytes();
    if nb.is_empty() {
        return true;
    }
    if hb.len() < nb.len() {
        return false;
    }
    let first = nb[0];
    let last = hb.len() - nb.len();
    let mut i = 0usize;
    while i <= last {
        if hb[i].to_ascii_lowercase() == first && hb[i..i + nb.len()].eq_ignore_ascii_case(nb) {
            return true;
        }
        i += 1;
    }
    false
}

#[inline]
fn starts_with_ascii_ci(haystack: &str, prefix_lower: &str) -> bool {
    let hb = haystack.as_bytes();
    let pb = prefix_lower.as_bytes();
    hb.len() >= pb.len() && hb[..pb.len()].eq_ignore_ascii_case(pb)
}

/// Playwright `getByRole` / VoiceOver Rotor semantic query engine over normalized [`A11yNode`]s
/// with **0 per-node `.to_ascii_lowercase()` heap allocations**.
pub fn query_a11y_nodes<'a>(nodes: &'a [A11yNode], filter: &A11yQueryFilter) -> Vec<&'a A11yNode> {
    let want_role = filter.role.as_deref().map(normalize_aria_role);
    let want_name = filter.name.as_deref().map(|s| s.trim().to_ascii_lowercase());
    let want_lm = filter.landmark.as_deref().map(|s| s.trim().to_ascii_lowercase());
    let want_popup = filter.has_popup.as_deref().map(str::trim);
    let want_frame = filter.frame_id.as_deref().map(str::trim);

    let mut matched: Vec<&'a A11yNode> = nodes
        .iter()
        .filter(|n| {
            if filter.interactive_only && !n.interactive {
                return false;
            }
            if let Some(ref wr) = want_role {
                if !wr.is_empty() && n.role != *wr {
                    return false;
                }
            }
            if let Some(ref wn) = want_name {
                if !wn.is_empty() {
                    let nt = n.name.trim();
                    if filter.exact {
                        if !nt.eq_ignore_ascii_case(wn.as_str()) {
                            return false;
                        }
                    } else if !contains_ascii_ci(nt, wn.as_str()) {
                        return false;
                    }
                }
            }
            if let Some(ref wlm) = want_lm {
                if !wlm.is_empty()
                    && !contains_ascii_ci(&n.landmark, wlm.as_str())
                        && !n.role.eq_ignore_ascii_case(wlm.as_str())
                    {
                        return false;
                    }
            }
            if let Some(exp) = filter.expanded {
                if n.expanded != Some(exp) {
                    return false;
                }
            }
            if let Some(chk) = filter.checked {
                if (n.checked.as_deref() == Some("true")) != chk {
                    return false;
                }
            }
            if let Some(dis) = filter.disabled {
                if n.disabled != dis {
                    return false;
                }
            }
            if let Some(inv) = filter.invalid {
                if n.invalid != inv {
                    return false;
                }
            }
            if let Some(req) = filter.required {
                if n.required != req {
                    return false;
                }
            }
            if let Some(foc) = filter.focused {
                if n.focused != foc {
                    return false;
                }
            }
            if let Some(sel) = filter.selected {
                if n.selected != Some(sel) {
                    return false;
                }
            }
            if let Some(hp) = want_popup {
                if !hp.is_empty() && !n.has_popup.eq_ignore_ascii_case(hp) {
                    return false;
                }
            }
            if let Some(lvl) = filter.level {
                if n.level != Some(lvl) {
                    return false;
                }
            }
            if let Some(fid) = want_frame {
                if !fid.is_empty() && n.frame_id != fid {
                    return false;
                }
            }
            true
        })
        .collect();

    if let Some(ref wn) = want_name {
        if !filter.exact && !wn.is_empty() {
            matched.sort_by_key(|n| {
                let nt = n.name.trim();
                if nt.eq_ignore_ascii_case(wn.as_str()) {
                    0u8
                } else if starts_with_ascii_ci(nt, wn.as_str()) {
                    1u8
                } else {
                    2u8
                }
            });
        }
    }

    if let Some(idx) = filter.nth {
        return matched.into_iter().nth(idx).into_iter().collect();
    }
    matched.truncate(filter.limit.unwrap_or(32).clamp(1, 128));
    matched
}

/// Self-healing diagnostic matcher: when a strict `a11y_query` or `role+name` click finds 0 hits,
/// returns top-K closest accessible controls ranked by role match, token overlap, Levenshtein
/// similarity, and landmark match so the agent recovers in 1 step instead of re-snapshotting.
pub fn suggest_nearest_a11y_candidates(
    nodes: &[A11yNode],
    want_role: Option<&str>,
    want_name: Option<&str>,
    want_landmark: Option<&str>,
    limit: usize,
) -> Vec<Value> {
    let norm_role = want_role.map(normalize_aria_role).filter(|s| !s.is_empty());
    let norm_name = want_name.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let norm_lm = want_landmark.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let query_tokens: Vec<&str> = norm_name
        .as_deref()
        .map(|s| s.split_whitespace().filter(|w| w.len() >= 2).collect())
        .unwrap_or_default();

    let mut scored: Vec<(i32, &A11yNode)> = nodes
        .iter()
        .filter(|n| n.interactive || !n.name.is_empty())
        .filter_map(|n| {
            let mut score = 0i32;
            if let Some(ref wr) = norm_role {
                if n.role == *wr {
                    score += 40;
                }
            }
            if let Some(ref wlm) = norm_lm {
                if n.landmark.to_ascii_lowercase().contains(wlm.as_str()) {
                    score += 20;
                }
            }
            if let Some(ref wn) = norm_name {
                let nl = n.name.trim().to_ascii_lowercase();
                if !nl.is_empty() {
                    if nl == *wn {
                        score += 80;
                    } else if nl.contains(wn.as_str()) || wn.contains(nl.as_str()) {
                        score += 50;
                    } else {
                        let overlap = query_tokens.iter().filter(|&&t| nl.contains(t)).count() as i32;
                        score += overlap * 18;
                        let dist = levenshtein(&nl, wn);
                        let max_len = nl.len().max(wn.len()).max(1);
                        let sim = ((max_len.saturating_sub(dist)) * 40 / max_len) as i32;
                        if sim >= 18 {
                            score += sim;
                        }
                    }
                }
            }
            if n.interactive {
                score += 5;
            }
            if score >= 25 { Some((score, n)) } else { None }
        })
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.a11y_ref.cmp(&b.1.a11y_ref)));
    scored
        .into_iter()
        .take(limit.clamp(1, 8))
        .map(|(score, n)| {
            json!({
                "a11yRef": n.a11y_ref,
                "role": n.role,
                "name": n.name,
                "landmark": n.landmark,
                "disabled": n.disabled,
                "score": score,
                "backendDOMNodeId": n.backend_dom_node_id
            })
        })
        .collect()
}

/// Evaluates WCAG pre-flight actionability diagnostics for a target [`A11yNode`].
pub fn diagnose_a11y_actionability(node: &A11yNode) -> Value {
    let mut blockers: Vec<&'static str> = Vec::new();
    if node.disabled {
        blockers.push("disabled");
    }
    if node.busy {
        blockers.push("aria_busy");
    }
    if node.readonly && matches!(node.role.as_str(), "textbox" | "searchbox" | "combobox") {
        blockers.push("readonly");
    }
    let recommended = if node.busy {
        "wait_for_not_busy"
    } else if node.disabled {
        "resolve_prerequisite_inputs"
    } else if node.invalid {
        "fix_validation_error"
    } else if matches!(node.role.as_str(), "textbox" | "searchbox") {
        if node.sensitive { "fill_from_keychain" } else { "fill" }
    } else if node.role == "combobox" || node.role == "listbox" {
        "select_option"
    } else {
        "click"
    };
    json!({
        "actionable": blockers.is_empty(),
        "blockers": blockers,
        "recommendedAction": recommended,
        "invalid": node.invalid,
        "required": node.required,
        "sensitive": node.sensitive,
        "errorMessage": node.error_message,
        "expanded": node.expanded,
        "checked": node.checked,
        "controls": node.controls,
        "keyShortcuts": node.key_shortcuts,
        "landmark": node.landmark
    })
}

/// Builds a [`NormalizedA11ySnapshot`] directly from an enriched DOM/SoM/macOS-AX snapshot JSON payload.
pub fn normalize_dom_snapshot_to_a11y(snap: &Value) -> NormalizedA11ySnapshot {
    normalize_dom_snapshot_to_a11y_scoped(snap, &A11ySnapshotOptions::default())
}

struct DomA11yBuilder {
    cap: usize,
    ref_seq: usize,
    nodes: Vec<A11yNode>,
    headings: Vec<A11yHeadingSummary>,
    skip_links: Vec<Value>,
    validation_errors: Vec<Value>,
    discovered_shortcuts: Vec<Value>,
    active_modal: Option<String>,
    focused_ref: Option<String>,
}

impl DomA11yBuilder {
    fn push_child(&mut self, mut n: A11yNode) {
        if self.nodes.len() >= self.cap {
            return;
        }
        self.ref_seq += 1;
        if n.a11y_ref.is_empty() {
            n.a11y_ref = format!("ax-{}", self.ref_seq);
        }
        if n.focused && self.focused_ref.is_none() {
            self.focused_ref = Some(n.a11y_ref.clone());
        }
        if n.modal && self.active_modal.is_none() {
            self.active_modal = Some(if n.name.is_empty() { n.role.clone() } else { n.name.clone() });
        }
        if n.role == "heading" && !n.name.is_empty() {
            self.headings.push(A11yHeadingSummary {
                a11y_ref: n.a11y_ref.clone(),
                level: n.level.unwrap_or(2),
                text: n.name.clone(),
                landmark: n.landmark.clone(),
            });
        }
        if is_skip_link_candidate(&n.role, &n.name, &n.href) && self.skip_links.len() < 8 {
            self.skip_links.push(json!({ "a11yRef": n.a11y_ref, "name": n.name, "href": n.href }));
        }
        if n.invalid && self.validation_errors.len() < 16 {
            self.validation_errors.push(json!({
                "a11yRef": n.a11y_ref,
                "role": n.role,
                "name": n.name,
                "errorMessage": n.error_message
            }));
        }
        if !n.key_shortcuts.is_empty() && self.discovered_shortcuts.len() < 16 {
            self.discovered_shortcuts.push(json!({
                "a11yRef": n.a11y_ref,
                "role": n.role,
                "name": n.name,
                "shortcut": n.key_shortcuts
            }));
        }
        self.nodes.push(n);
    }
}

/// Scoped hierarchical DOM/AX-to-A11y snapshot normalizer that nests headings and interactive
/// elements underneath their parent WCAG landmarks for authentic Playwright-style YAML trees.
pub fn normalize_dom_snapshot_to_a11y_scoped(
    snap: &Value,
    opts: &A11ySnapshotOptions,
) -> NormalizedA11ySnapshot {
    let url = snap.get("url").and_then(Value::as_str).unwrap_or("");
    let title = snap.get("title").and_then(Value::as_str).unwrap_or("");
    let lm_filter = opts
        .landmark_filter
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut lm_keys: Vec<(String, String, String, usize)> = Vec::new();
    if let Some(lms) = snap.get("landmarks").and_then(Value::as_array) {
        for lm in lms {
            let role = normalize_aria_role(lm.get("role").and_then(Value::as_str).unwrap_or("region"));
            let name = lm.get("label").or_else(|| lm.get("name")).and_then(Value::as_str).unwrap_or("").to_string();
            let cnt = lm.get("interactiveCount").and_then(Value::as_u64).unwrap_or(0) as usize;
            let sig = if name.is_empty() { role.clone() } else { format!("{role}:{name}") };
            if lm_filter.as_ref().is_none_or(|w| sig.to_ascii_lowercase().contains(w.as_str()) || role == *w) {
                lm_keys.push((sig, role, name, cnt));
            }
        }
    }

    let mut grouped_children: BTreeMap<String, Vec<A11yNode>> = BTreeMap::new();
    let mut ungrouped_children: Vec<A11yNode> = Vec::new();
    let mut h_idx = 0usize;

    if let Some(hds) = snap.get("headings").and_then(Value::as_array) {
        for h in hds {
            if opts.interactive_only {
                continue;
            }
            let level = h.get("level").and_then(Value::as_u64).unwrap_or(2).clamp(1, 6) as u8;
            let text = h.get("text").and_then(Value::as_str).unwrap_or("").to_string();
            let lm = h.get("landmark").and_then(Value::as_str).unwrap_or("").to_string();
            if lm_filter.as_ref().is_some_and(|w| !lm.to_ascii_lowercase().contains(w.as_str())) {
                continue;
            }
            h_idx += 1;
            let node = A11yNode::structural(String::new(), format!("dom-h-{h_idx}"), "heading".into(), text, lm.clone(), 1, Some(level));
            if let Some((k, _, _, _)) = lm_keys.iter().find(|(k, r, _, _)| k == &lm || r == &lm) {
                grouped_children.entry(k.clone()).or_default().push(node);
            } else {
                ungrouped_children.push(node);
            }
        }
    }

    if let Some(els) = snap.get("interactiveElements").and_then(Value::as_array) {
        for el in els {
            let lm = el.get("landmark").and_then(Value::as_str).unwrap_or("").to_string();
            if lm_filter.as_ref().is_some_and(|w| !lm.to_ascii_lowercase().contains(w.as_str())) {
                continue;
            }
            let raw_role = el.get("role").and_then(Value::as_str).unwrap_or("button");
            let role = normalize_aria_role(raw_role);
            let name = el.get("label").and_then(Value::as_str).unwrap_or("").to_string();
            let href = el.get("href").and_then(Value::as_str).unwrap_or("").to_string();
            let autocomplete = el.get("autocomplete").and_then(Value::as_str).unwrap_or("").to_string();
            let input_type = el.get("inputType").and_then(Value::as_str).unwrap_or("");
            let sensitive = el.get("sensitive").and_then(Value::as_bool).unwrap_or(false)
                || input_type.eq_ignore_ascii_case("password")
                || is_sensitive_a11y_field(raw_role, &name, &autocomplete, false);
            let value = redact_a11y_value(el.get("value").and_then(Value::as_str).unwrap_or(""), sensitive);
            let checked = match el.get("checked") {
                Some(Value::Bool(b)) => Some(b.to_string()),
                Some(Value::String(s)) if !s.is_empty() => Some(s.to_ascii_lowercase()),
                _ => None,
            };
            let node = A11yNode {
                a11y_ref: el.get("a11yRef").and_then(Value::as_str).unwrap_or("").to_string(),
                node_id: el.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                backend_dom_node_id: el.get("backendDOMNodeId").and_then(Value::as_i64),
                role,
                name,
                description: el.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
                value,
                landmark: lm.clone(),
                depth: if lm.is_empty() { 0 } else { 1 },
                level: None,
                interactive: true,
                disabled: el.get("disabled").and_then(Value::as_bool).unwrap_or_else(|| {
                    el.get("enabled").and_then(Value::as_bool) == Some(false)
                }),
                focused: el.get("focused").and_then(Value::as_bool).unwrap_or(false),
                required: el.get("required").and_then(Value::as_bool).unwrap_or(false),
                invalid: el.get("invalid").and_then(Value::as_bool).unwrap_or(false),
                readonly: el.get("readonly").and_then(Value::as_bool).unwrap_or(false),
                busy: el.get("busy").and_then(Value::as_bool).unwrap_or(false),
                modal: el.get("modal").and_then(Value::as_bool).unwrap_or(false),
                sensitive,
                checked,
                expanded: el.get("expanded").and_then(Value::as_bool),
                selected: el.get("selected").and_then(Value::as_bool),
                pressed: el.get("pressed").and_then(|v| match v {
                    Value::Bool(b) => Some(b.to_string()),
                    Value::String(s) => Some(s.to_ascii_lowercase()),
                    _ => None,
                }),
                current: el.get("current").and_then(Value::as_str).unwrap_or("").to_string(),
                live: String::new(),
                has_popup: el.get("hasPopup").and_then(Value::as_str).unwrap_or("").to_string(),
                error_message: el.get("errorMessage").and_then(Value::as_str).unwrap_or("").to_string(),
                autocomplete,
                href,
                controls: el.get("controls").and_then(Value::as_str).unwrap_or("").to_string(),
                owns: el.get("owns").and_then(Value::as_str).unwrap_or("").to_string(),
                active_descendant: el.get("activeDescendant").and_then(Value::as_str).unwrap_or("").to_string(),
                key_shortcuts: el.get("keyShortcuts").and_then(Value::as_str).unwrap_or("").to_string(),
                role_description: el.get("roleDescription").and_then(Value::as_str).unwrap_or("").to_string(),
                value_min: el.get("valueMin").and_then(Value::as_f64),
                value_max: el.get("valueMax").and_then(Value::as_f64),
                value_text: el.get("valueText").and_then(Value::as_str).unwrap_or("").to_string(),
                frame_id: el.get("frameId").and_then(Value::as_str).unwrap_or("").to_string(),
            };
            if let Some((k, _, _, _)) = lm_keys.iter().find(|(k, r, _, _)| k == &lm || r == &lm) {
                grouped_children.entry(k.clone()).or_default().push(node);
            } else {
                ungrouped_children.push(node);
            }
        }
    }

    let cap = opts.max_nodes.clamp(16, 400);
    let mut b = DomA11yBuilder {
        cap,
        ref_seq: 0,
        nodes: Vec::new(),
        headings: Vec::new(),
        skip_links: Vec::new(),
        validation_errors: Vec::new(),
        discovered_shortcuts: Vec::new(),
        active_modal: snap
            .pointer("/focusTrap/label")
            .and_then(Value::as_str)
            .filter(|_| snap.pointer("/focusTrap/active").and_then(Value::as_bool) == Some(true))
            .map(str::to_string),
        focused_ref: None,
    };
    let mut landmarks: Vec<A11yLandmarkSummary> = Vec::new();
    let mut live_regions: Vec<A11yLiveRegion> = Vec::new();

    for (sig, role, name, cnt) in lm_keys {
        let children = grouped_children.remove(&sig).unwrap_or_default();
        let eff_cnt = if cnt > 0 { cnt } else { children.iter().filter(|c| c.interactive).count() };
        b.ref_seq += 1;
        let lm_ref = format!("ax-{}", b.ref_seq);
        landmarks.push(A11yLandmarkSummary {
            a11y_ref: lm_ref.clone(),
            role: role.clone(),
            name: name.clone(),
            backend_dom_node_id: None,
            interactive_count: eff_cnt,
        });
        let mut lm_node = A11yNode::structural(lm_ref, format!("dom-lm-{}", b.ref_seq), role.clone(), name, String::new(), 0, None);
        if matches!(role.as_str(), "dialog" | "alertdialog") {
            lm_node.modal = true;
            if b.active_modal.is_none() {
                b.active_modal = Some(if lm_node.name.is_empty() { role } else { lm_node.name.clone() });
            }
        }
        if b.nodes.len() < b.cap {
            b.nodes.push(lm_node);
        }
        for mut ch in children {
            ch.depth = 1;
            b.push_child(ch);
        }
    }
    for ch in ungrouped_children {
        b.push_child(ch);
    }
    if let Some(lrs) = snap.get("liveRegions").and_then(Value::as_array) {
        for lr in lrs {
            b.ref_seq += 1;
            live_regions.push(A11yLiveRegion {
                a11y_ref: format!("ax-{}", b.ref_seq),
                role: lr.get("role").and_then(Value::as_str).unwrap_or("status").to_string(),
                politeness: lr.get("politeness").and_then(Value::as_str).unwrap_or("polite").to_string(),
                text: lr.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            });
        }
    }

    let interactive_count = b.nodes.iter().filter(|n| n.interactive).count();
    let aria_yaml = if opts.include_yaml {
        render_aria_yaml_snapshot(&b.nodes, cap.min(200), 10_000)
    } else {
        String::new()
    };
    NormalizedA11ySnapshot {
        url: url.to_string(),
        title: title.to_string(),
        total_raw_nodes: b.nodes.len(),
        retained_nodes: b.nodes.len(),
        interactive_count,
        truncated: false,
        omitted_by_landmark: BTreeMap::new(),
        frame_count: 1,
        active_modal: b.active_modal,
        focused_ref: b.focused_ref,
        discovered_shortcuts: b.discovered_shortcuts,
        landmarks,
        headings: b.headings,
        skip_links: b.skip_links,
        live_regions,
        validation_errors: b.validation_errors,
        nodes: b.nodes,
        aria_yaml,
    }
}
