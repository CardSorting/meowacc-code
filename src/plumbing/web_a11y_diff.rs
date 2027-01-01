// [LAYER: PLUMBING]
//! Pure zero-I/O Incremental Accessibility Diff (`diff_a11y_snapshots`) and WCAG 2.2
//! Operability & Agent-Readiness Audit (`audit_wcag_operability`) engine
//! (strictly acyclic one-way DAG edge to `web_a11y_tree`).

use crate::plumbing::web_a11y_tree::{A11yLiveRegion, A11yNode, NormalizedA11ySnapshot};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

/// Single property/state mutation detected between two consecutive accessibility snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A11yNodeChange {
    pub a11y_ref: String,
    pub role: String,
    pub name: String,
    pub landmark: String,
    pub changes: Vec<String>,
}

/// Incremental diff between previous and current [`NormalizedA11ySnapshot`]s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A11yDiffSummary {
    pub url_changed: bool,
    pub previous_url: String,
    pub current_url: String,
    pub has_changes: bool,
    pub modal_opened: Option<String>,
    pub modal_closed: Option<String>,
    pub focus_changed: bool,
    pub added_count: usize,
    pub removed_count: usize,
    pub changed_count: usize,
    pub added: Vec<Value>,
    pub removed: Vec<Value>,
    pub changed: Vec<A11yNodeChange>,
    pub new_live_regions: Vec<A11yLiveRegion>,
    pub new_validation_errors: Vec<Value>,
    pub delta_yaml: String,
}

/// Deterministic WCAG 2.2 Operability & Agent-Readiness Audit report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A11yAuditReport {
    pub url: String,
    pub title: String,
    pub operability_score: u8,
    pub recommended_strategy: String,
    pub interactive_count: usize,
    pub unlabeled_interactive_count: usize,
    pub disabled_count: usize,
    pub invalid_count: usize,
    pub busy_count: usize,
    pub landmark_count: usize,
    pub heading_count: usize,
    pub skip_link_count: usize,
    pub frame_count: usize,
    pub active_modal: Option<String>,
    pub focused_ref: Option<String>,
    pub blockers: Vec<Value>,
    pub heading_warnings: Vec<String>,
    pub discovered_shortcuts: Vec<Value>,
    pub skip_links: Vec<Value>,
    pub unlabeled_refs: Vec<String>,
}

/// Zero-allocation borrowed identity key for matching nodes across consecutive A11y snapshots.
#[derive(Copy, Clone, Debug)]
enum NodeIdentityKey<'a> {
    Dom(&'a str, i64),
    Semantic(&'a str, &'a str, &'a str, &'a str),
}

impl PartialEq for NodeIdentityKey<'_> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Dom(f1, id1), Self::Dom(f2, id2)) => id1 == id2 && f1 == f2,
            (Self::Semantic(f1, l1, r1, n1), Self::Semantic(f2, l2, r2, n2)) => {
                f1 == f2 && l1 == l2 && r1 == r2 && n1.eq_ignore_ascii_case(n2)
            }
            _ => false,
        }
    }
}

impl Eq for NodeIdentityKey<'_> {}

impl Hash for NodeIdentityKey<'_> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Self::Dom(f, id) => {
                0u8.hash(state);
                f.hash(state);
                id.hash(state);
            }
            Self::Semantic(f, l, r, n) => {
                1u8.hash(state);
                f.hash(state);
                l.hash(state);
                r.hash(state);
                n.len().hash(state);
                for b in n.as_bytes() {
                    state.write_u8(b.to_ascii_lowercase());
                }
            }
        }
    }
}

#[inline]
fn node_identity_key(n: &A11yNode) -> NodeIdentityKey<'_> {
    if let Some(bid) = n.backend_dom_node_id {
        return NodeIdentityKey::Dom(&n.frame_id, bid);
    }
    NodeIdentityKey::Semantic(&n.frame_id, &n.landmark, &n.role, &n.name)
}

/// Computes a compact incremental semantic diff between two consecutive accessibility snapshots
/// (ideal for verifying actions on dense enterprise SPAs at <10% of the token cost of a full tree).
pub fn diff_a11y_snapshots(
    prev: &NormalizedA11ySnapshot,
    curr: &NormalizedA11ySnapshot,
) -> A11yDiffSummary {
    let mut prev_map: HashMap<NodeIdentityKey<'_>, (&A11yNode, bool)> =
        HashMap::with_capacity(prev.nodes.len());
    for n in &prev.nodes {
        prev_map.entry(node_identity_key(n)).or_insert((n, false));
    }
    let mut added: Vec<Value> = Vec::new();
    let mut changed: Vec<A11yNodeChange> = Vec::new();
    let mut delta_lines: Vec<String> = Vec::new();

    for n in &curr.nodes {
        let key = node_identity_key(n);
        if let Some((old, seen)) = prev_map.get_mut(&key) {
            *seen = true;
            let old = *old;
            let mut diffs = Vec::new();
            if old.name != n.name {
                diffs.push(format!("name: \"{}\" -> \"{}\"", old.name, n.name));
            }
            if old.expanded != n.expanded {
                diffs.push(format!("expanded: {:?} -> {:?}", old.expanded, n.expanded));
            }
            if old.checked != n.checked {
                diffs.push(format!("checked: {:?} -> {:?}", old.checked, n.checked));
            }
            if old.selected != n.selected {
                diffs.push(format!("selected: {:?} -> {:?}", old.selected, n.selected));
            }
            if old.pressed != n.pressed {
                diffs.push(format!("pressed: {:?} -> {:?}", old.pressed, n.pressed));
            }
            if old.disabled != n.disabled {
                diffs.push(format!("disabled: {} -> {}", old.disabled, n.disabled));
            }
            if old.invalid != n.invalid {
                diffs.push(format!("invalid: {} -> {}", old.invalid, n.invalid));
            }
            if old.busy != n.busy {
                diffs.push(format!("busy: {} -> {}", old.busy, n.busy));
            }
            if old.focused != n.focused {
                diffs.push(format!("focused: {} -> {}", old.focused, n.focused));
            }
            if old.value != n.value && !n.sensitive {
                diffs.push(format!("value: \"{}\" -> \"{}\"", old.value, n.value));
            }
            if old.error_message != n.error_message && !n.error_message.is_empty() {
                diffs.push(format!("err: \"{}\"", n.error_message));
            }
            if !diffs.is_empty() {
                if delta_lines.len() < 80 {
                    delta_lines.push(format!(
                        "~ {} \"{}\" [ref={}]: {}",
                        n.role,
                        n.name,
                        n.a11y_ref,
                        diffs.join(", ")
                    ));
                }
                if changed.len() < 40 {
                    changed.push(A11yNodeChange {
                        a11y_ref: n.a11y_ref.clone(),
                        role: n.role.clone(),
                        name: n.name.clone(),
                        landmark: n.landmark.clone(),
                        changes: diffs,
                    });
                }
            }
        } else {
            if delta_lines.len() < 80 {
                delta_lines.push(format!("+ {} \"{}\" [ref={}]", n.role, n.name, n.a11y_ref));
            }
            if added.len() < 40 {
                added.push(json!({
                    "a11yRef": n.a11y_ref,
                    "role": n.role,
                    "name": n.name,
                    "landmark": n.landmark,
                    "interactive": n.interactive,
                    "invalid": n.invalid,
                    "modal": n.modal
                }));
            }
        }
    }

    let mut removed: Vec<Value> = Vec::new();
    for old in &prev.nodes {
        let key = node_identity_key(old);
        if !prev_map.get(&key).is_some_and(|(_, seen)| *seen) {
            if delta_lines.len() < 80 {
                delta_lines.push(format!("- {} \"{}\"", old.role, old.name));
            }
            if removed.len() < 40 {
                removed.push(json!({
                    "role": old.role,
                    "name": old.name,
                    "landmark": old.landmark
                }));
            }
        }
    }

    let new_live_regions: Vec<A11yLiveRegion> = if curr.live_regions.is_empty() {
        Vec::new()
    } else {
        let prev_live_texts: HashSet<&str> =
            prev.live_regions.iter().map(|l| l.text.as_str()).collect();
        curr.live_regions
            .iter()
            .filter(|l| !prev_live_texts.contains(l.text.as_str()))
            .cloned()
            .collect()
    };
    for lr in &new_live_regions {
        if delta_lines.len() < 90 {
            delta_lines.push(format!("! live[{}] \"{}\"", lr.politeness, lr.text));
        }
    }

    let new_validation_errors: Vec<Value> = if curr.validation_errors.is_empty() {
        Vec::new()
    } else {
        let prev_err_keys: HashSet<(&str, &str)> = prev
            .validation_errors
            .iter()
            .map(|e| {
                (
                    e["name"].as_str().unwrap_or(""),
                    e["errorMessage"].as_str().unwrap_or(""),
                )
            })
            .collect();
        curr.validation_errors
            .iter()
            .filter(|e| {
                let k = (
                    e["name"].as_str().unwrap_or(""),
                    e["errorMessage"].as_str().unwrap_or(""),
                );
                !prev_err_keys.contains(&k)
            })
            .cloned()
            .collect()
    };

    let modal_opened = if prev.active_modal != curr.active_modal { curr.active_modal.clone() } else { None };
    let modal_closed = if prev.active_modal != curr.active_modal { prev.active_modal.clone() } else { None };
    let url_changed = prev.url != curr.url;
    let focus_changed = prev.focused_ref != curr.focused_ref;
    let has_changes = url_changed
        || !added.is_empty()
        || !removed.is_empty()
        || !changed.is_empty()
        || !new_live_regions.is_empty()
        || !new_validation_errors.is_empty()
        || modal_opened.is_some()
        || modal_closed.is_some();

    A11yDiffSummary {
        url_changed,
        previous_url: prev.url.clone(),
        current_url: curr.url.clone(),
        has_changes,
        modal_opened,
        modal_closed,
        focus_changed,
        added_count: added.len(),
        removed_count: removed.len(),
        changed_count: changed.len(),
        added,
        removed,
        changed,
        new_live_regions,
        new_validation_errors,
        delta_yaml: delta_lines.join("\n"),
    }
}

/// Audits a normalized accessibility snapshot for WCAG 2.2 agent-operability, blockers,
/// unlabeled interactive controls, heading hierarchy gaps, and recommended execution strategy.
pub fn audit_wcag_operability(snap: &NormalizedA11ySnapshot) -> A11yAuditReport {
    let mut blockers: Vec<Value> = Vec::new();
    let mut unlabeled_refs: Vec<String> = Vec::new();
    let mut disabled_count = 0usize;
    let mut invalid_count = 0usize;
    let mut busy_count = 0usize;

    if let Some(ref m) = snap.active_modal {
        blockers.push(json!({
            "kind": "active_modal",
            "severity": "high",
            "detail": format!("Modal dialog '{m}' is open; interact inside it or press Escape first.")
        }));
    }

    for n in &snap.nodes {
        if n.disabled {
            disabled_count += 1;
        }
        if n.invalid {
            invalid_count += 1;
            blockers.push(json!({
                "kind": "validation_error",
                "severity": "high",
                "a11yRef": n.a11y_ref,
                "role": n.role,
                "name": n.name,
                "errorMessage": n.error_message
            }));
        }
        if n.busy {
            busy_count += 1;
            blockers.push(json!({
                "kind": "aria_busy",
                "severity": "medium",
                "a11yRef": n.a11y_ref,
                "role": n.role,
                "name": n.name
            }));
        }
        if n.interactive && n.name.trim().is_empty() {
            unlabeled_refs.push(n.a11y_ref.clone());
        }
    }

    let mut heading_warnings: Vec<String> = Vec::new();
    let mut prev_lvl: Option<u8> = None;
    for h in &snap.headings {
        if let Some(pl) = prev_lvl {
            if h.level > pl + 1 {
                heading_warnings.push(format!("Skipped heading level h{pl} -> h{} at '{}'", h.level, h.text));
            }
        }
        prev_lvl = Some(h.level);
    }

    let unlabeled_count = unlabeled_refs.len();
    let mut score: i32 = 100;
    if snap.interactive_count == 0 {
        score -= 45;
    } else {
        let unlabeled_ratio = (unlabeled_count * 100) / snap.interactive_count.max(1);
        score -= (unlabeled_ratio as i32 / 2).min(45);
    }
    if snap.landmarks.is_empty() {
        score -= 15;
    }
    if snap.headings.is_empty() {
        score -= 10;
    }
    score -= (invalid_count as i32 * 5).min(15);
    score -= (busy_count as i32 * 5).min(10);
    let operability_score = score.clamp(0, 100) as u8;

    let recommended_strategy = if snap.active_modal.is_some() {
        "resolve_active_modal_via_a11y_ref"
    } else if busy_count > 0 {
        "wait_for_aria_not_busy"
    } else if operability_score >= 70 && snap.interactive_count > 0 {
        "a11y_ref_and_role_name"
    } else if snap.interactive_count > 0 {
        "hybrid_a11y_and_som_fallback"
    } else {
        "vision_or_som_fallback"
    };

    A11yAuditReport {
        url: snap.url.clone(),
        title: snap.title.clone(),
        operability_score,
        recommended_strategy: recommended_strategy.to_string(),
        interactive_count: snap.interactive_count,
        unlabeled_interactive_count: unlabeled_count,
        disabled_count,
        invalid_count,
        busy_count,
        landmark_count: snap.landmarks.len(),
        heading_count: snap.headings.len(),
        skip_link_count: snap.skip_links.len(),
        frame_count: snap.frame_count,
        active_modal: snap.active_modal.clone(),
        focused_ref: snap.focused_ref.clone(),
        blockers,
        heading_warnings,
        discovered_shortcuts: snap.discovered_shortcuts.clone(),
        skip_links: snap.skip_links.clone(),
        unlabeled_refs: unlabeled_refs.into_iter().take(24).collect(),
    }
}
