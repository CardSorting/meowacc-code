// [LAYER: DOMAIN]
pub use crate::domain::types::computer_use_types::{
    IUiElement, IVirtualWindow, UiElement, VirtualWindow,
};
use crate::plumbing::display_telemetry::{
    apply_annotation_mutation, compute_action_ledger_health, compute_preview_delta,
    extract_dom_ui_tuples, query_action_ledger_dsl, ActionLedgerHealthInput,
};
use crate::plumbing::vision_and_dom::{
    expression_targets_blocked_url, redact_cdp_url, snapshot_html_dom, validate_navigation_url,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

use crate::domain::computer_use::{el, VirtualDisplayState};

impl VirtualDisplayState {
    pub(crate) fn execute_drive_preview(&mut self, args: &Value) -> Result<Value, String> {
        let cmd = args
            .get("command")
            .or_else(|| args.get("sub_action"))
            .and_then(|v| v.as_str())
            .unwrap_or("elements")
            .to_ascii_lowercase();
        match cmd.as_str() {
            "elements" => {
                let full = args.get("full").and_then(|v| v.as_bool()).unwrap_or(false) || self.preview_inventory.is_empty();
                let win = self.windows.iter().find(|w| w.id == self.active_window_id).or_else(|| self.windows.first()).ok_or_else(|| "No window".to_string())?;
                let mut current = BTreeMap::new();
                for e in &win.elements {
                    current.insert(e.id.clone(), json!({"ref": e.id, "role": e.role, "label": e.label, "value": e.value, "focused": e.focused}));
                }
                Ok(compute_preview_delta(&current, &mut self.preview_inventory, full))
            }
            "click" => self.execute_action(&forward_cua_context(json!({"action": "click", "ref": args.get("ref").or_else(|| args.get("element_id"))}), args)),
            "fill" => self.execute_action(&forward_cua_context(json!({"action": "set_value", "ref": args.get("ref").or_else(|| args.get("element_id")), "value": args.get("value").or_else(|| args.get("text"))}), args)),
            _ => Ok(self.capture_frame()),
        }
    }

    pub(crate) fn execute_annotate_preview(&mut self, args: &Value) -> Result<Value, String> {
        self.assert_agent_may_act(args)?;
        let op = args
            .get("sub_action")
            .or_else(|| args.get("op"))
            .and_then(|v| v.as_str())
            .unwrap_or("add")
            .to_ascii_lowercase();
        let target_ref = args
            .get("ref")
            .or_else(|| args.get("element_id"))
            .and_then(|v| v.as_str())
            .unwrap_or("btn-run");
        let note = args
            .get("note")
            .or_else(|| args.get("text"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        Ok(apply_annotation_mutation(
            &mut self.annotations,
            &op,
            target_ref,
            note,
        ))
    }

    pub fn execute_browser_action(&mut self, args: &Value) -> Result<Value, String> {
        let action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("snapshot")
            .trim()
            .to_ascii_lowercase();
        match action.as_str() {
            "navigate" | "goto" | "open" => {
                self.assert_agent_may_act(args)?;
                let url = args.get("url").and_then(|v| v.as_str()).ok_or_else(|| "Missing 'url' for browser navigate".to_string())?;
                let validated = validate_navigation_url(url)?;
                self.save_undo_checkpoint();
                self.annotations.clear();
                self.preview_inventory.clear();
                let safe_u = redact_cdp_url(&validated);
                let escaped_u = safe_u.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;");
                let html = args.get("html").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or_else(|| {
                    format!("<html><head><title>Page: {escaped_u}</title></head><body><main><h1>Navigated to {escaped_u}</h1><button id=\"nav-cta\" role=\"button\" aria-label=\"Continue\">Continue</button><input id=\"search-box\" type=\"search\" placeholder=\"Search page...\"/></main></body></html>")
                });
                let dom_snap = snapshot_html_dom(&html, &validated, 64);
                let sync_dom = args.get("sync_elements").and_then(|v| v.as_bool()).unwrap_or(false);
                if let Some(win) = self.windows.iter_mut().find(|w| w.id == self.active_window_id) {
                    win.url = validated.clone();
                    win.html = html.clone();
                    if sync_dom || win.elements.is_empty() {
                        if let Some(t) = dom_snap.get("title").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                            win.title = t.to_string();
                        }
                        win.elements = extract_dom_ui_tuples(&dom_snap)
                            .into_iter()
                            .map(|(id, som_id, role, label, value, bounds)| el(&id, som_id, &role, &label, &value, bounds, false))
                            .collect();
                    }
                }
                self.frame_seq += 1;
                self.record_action("browser_navigate", "success", 4, json!({"url": safe_u}));
                Ok(dom_snap)
            }
            "snapshot" | "dom" => {
                let win = self.windows.iter().find(|w| w.id == self.active_window_id).or_else(|| self.windows.first());
                let url = args.get("url").and_then(|v| v.as_str()).or_else(|| win.map(|w| w.url.as_str())).unwrap_or("about:blank");
                let html = args.get("html").and_then(|v| v.as_str()).or_else(|| win.map(|w| w.html.as_str())).unwrap_or("<html></html>");
                let max_el = args.get("max_elements").and_then(|v| v.as_u64()).unwrap_or(64) as usize;
                Ok(snapshot_html_dom(html, url, max_el))
            }
            "a11y_tree" | "a11y_snapshot" | "accessibility_tree" | "a11y_diff" | "a11y_audit"
            | "landmarks" | "jump_landmark" | "a11y_query" | "find_by_role" => {
                let win = self.windows.iter().find(|w| w.id == self.active_window_id).or_else(|| self.windows.first());
                let url = args.get("url").and_then(|v| v.as_str()).or_else(|| win.map(|w| w.url.as_str())).unwrap_or("about:blank");
                let html = args.get("html").and_then(|v| v.as_str()).or_else(|| win.map(|w| w.html.as_str())).unwrap_or("<html></html>");
                let opts = crate::plumbing::web_a11y_tree::A11ySnapshotOptions {
                    max_nodes: args.get("max_elements").or_else(|| args.get("max_nodes")).and_then(|v| v.as_u64()).unwrap_or(160) as usize,
                    max_depth: args.get("max_depth").and_then(|v| v.as_u64()).map(|d| d as usize),
                    landmark_filter: args.get("landmark").and_then(|v| v.as_str()).map(str::to_string),
                    interactive_only: args.get("interactive_only").and_then(|v| v.as_bool()).unwrap_or(false),
                    include_yaml: args.get("format").and_then(|v| v.as_str()) != Some("nodes_only"),
                };
                let dom_snap = snapshot_html_dom(html, url, opts.max_nodes);
                let a11y = crate::plumbing::web_a11y_query::normalize_dom_snapshot_to_a11y_scoped(&dom_snap, &opts);
                if action == "a11y_audit" {
                    let audit = crate::plumbing::web_a11y_diff::audit_wcag_operability(&a11y);
                    return Ok(json!({ "backend": "virtual_dom_a11y", "action": "a11y_audit", "audit": audit }));
                }
                if action == "a11y_diff" {
                    let prev_html = args.get("previous_html").and_then(Value::as_str).or_else(|| win.map(|w| w.html.as_str())).unwrap_or("");
                    let prev_snap = snapshot_html_dom(prev_html, url, opts.max_nodes);
                    let prev_a11y = crate::plumbing::web_a11y_query::normalize_dom_snapshot_to_a11y_scoped(&prev_snap, &opts);
                    let diff = crate::plumbing::web_a11y_diff::diff_a11y_snapshots(&prev_a11y, &a11y);
                    return Ok(json!({ "backend": "virtual_dom_a11y", "action": "a11y_diff", "firstSnapshot": false, "diff": diff }));
                }
                if matches!(action.as_str(), "a11y_query" | "find_by_role") {
                    let filter = crate::plumbing::web_a11y_tree::A11yQueryFilter {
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
                        has_popup: args.get("has_popup").and_then(Value::as_str).map(str::to_string),
                        level: args.get("level").and_then(Value::as_u64).map(|l| l.clamp(1, 6) as u8),
                        frame_id: args.get("frame_id").and_then(Value::as_str).map(str::to_string),
                        interactive_only: args.get("interactive_only").and_then(Value::as_bool).unwrap_or(false),
                        nth: args.get("nth").and_then(Value::as_u64).map(|n| n as usize),
                        limit: args.get("limit").and_then(Value::as_u64).map(|n| n as usize),
                    };
                    let matches: Vec<Value> = crate::plumbing::web_a11y_query::query_a11y_nodes(&a11y.nodes, &filter)
                        .into_iter()
                        .map(|n| json!({ "node": n, "actionability": crate::plumbing::web_a11y_query::diagnose_a11y_actionability(n) }))
                        .collect();
                    let nearest = if matches.is_empty() {
                        crate::plumbing::web_a11y_query::suggest_nearest_a11y_candidates(&a11y.nodes, filter.role.as_deref(), filter.name.as_deref(), filter.landmark.as_deref(), 5)
                    } else {
                        Vec::new()
                    };
                    return Ok(json!({ "backend": "virtual_dom_a11y", "action": "a11y_query", "url": a11y.url, "matchCount": matches.len(), "matches": matches, "nearestCandidates": nearest }));
                }
                if matches!(action.as_str(), "landmarks" | "jump_landmark") {
                    return Ok(json!({ "backend": "virtual_dom_a11y", "action": action, "url": a11y.url, "title": a11y.title, "landmarks": a11y.landmarks, "headings": a11y.headings, "skipLinks": a11y.skip_links, "liveRegions": a11y.live_regions, "validationErrors": a11y.validation_errors, "discoveredShortcuts": a11y.discovered_shortcuts }));
                }
                Ok(serde_json::to_value(&a11y).unwrap_or_else(|_| json!({})))
            }
            "click" | "double_click" | "triple_click" | "right_click" | "middle_click" => {
                let modifiers = crate::plumbing::cua_input_primitives::parse_action_modifiers(args)?;
                let resolved_id = self.resolve_virtual_semantic_target(args);
                let mut out = self.execute_action(&forward_cua_context(json!({ "action": action, "element_id": resolved_id, "som_id": args.get("som_id"), "x": args.get("x"), "y": args.get("y") }), args))?;
                if let Some(o) = out.as_object_mut() {
                    o.insert("modifiers".into(), json!(modifiers));
                }
                Ok(out)
            }
            "drag" => {
                let modifiers = crate::plumbing::cua_input_primitives::parse_action_modifiers(args)?;
                let mut out = self.execute_action(&forward_cua_context(json!({ "action": "drag", "from": args.get("from"), "to": args.get("to") }), args))?;
                if let Some(o) = out.as_object_mut() {
                    o.insert("modifiers".into(), json!(modifiers));
                }
                Ok(out)
            }
            "press" | "key" => {
                let spec = args.get("keys").or_else(|| args.get("key")).or_else(|| args.get("text")).and_then(Value::as_str).unwrap_or("Enter");
                let compiled = crate::plumbing::cua_input_primitives::compile_key_chord_strict(spec)?;
                let mut out = self.execute_action(&forward_cua_context(json!({ "action": "key", "keys": compiled.raw_spec }), args))?;
                if let Some(o) = out.as_object_mut() {
                    o.insert("modifiers".into(), json!(compiled.cdp_modifiers));
                }
                Ok(out)
            }
            "scroll" => {
                let modifiers = crate::plumbing::cua_input_primitives::parse_action_modifiers(args)?;
                let mut out = self.execute_action(&forward_cua_context(json!({ "action": "scroll", "delta_x": args.get("delta_x").or_else(|| args.get("deltaX")).unwrap_or(&json!(0)), "delta_y": args.get("delta_y").or_else(|| args.get("deltaY")).unwrap_or(&json!(500)) }), args))?;
                if let Some(o) = out.as_object_mut() {
                    o.insert("modifiers".into(), json!(modifiers));
                }
                Ok(out)
            }
            "type" | "fill" => {
                let resolved_id = self.resolve_virtual_semantic_target(args);
                self.execute_action(&forward_cua_context(json!({ "action": "set_value", "element_id": resolved_id, "som_id": args.get("som_id"), "text": args.get("text").or_else(|| args.get("value")).and_then(|v| v.as_str()).unwrap_or("") }), args))
            }
            "dialog" => {
                self.assert_agent_may_act(args)?;
                let accept = args.get("accept").and_then(|v| v.as_bool()).unwrap_or(true);
                let prev = self.pending_dialog.take();
                self.record_action("browser_dialog", "success", 1, json!({"accepted": accept, "dialog": prev}));
                Ok(json!({ "handled": true, "accepted": accept, "previousDialog": prev }))
            }
            "eval" | "evaluate" => {
                self.assert_agent_may_act(args)?;
                let expr = args.get("expression").or_else(|| args.get("script")).and_then(|v| v.as_str()).unwrap_or("document.title");
                if let Some(blocked_reason) = expression_targets_blocked_url(expr) {
                    return Err(format!("Blocked unsafe URL literal in browser eval: {blocked_reason}"));
                }
                let win = self.windows.iter().find(|w| w.id == self.active_window_id);
                let result = match expr.trim() {
                    "document.title" => json!(win.map(|w| w.title.clone()).unwrap_or_default()),
                    "location.href" | "window.location.href" => json!(win.map(|w| redact_cdp_url(&w.url)).unwrap_or_default()),
                    _ => json!({"evaluated": expr, "status": "ok"}),
                };
                Ok(json!({ "expression": expr, "result": result }))
            }
            "validate_url" => {
                let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("");
                match validate_navigation_url(url) {
                    Ok(clean) => Ok(json!({ "valid": true, "url": redact_cdp_url(&clean) })),
                    Err(reason) => Ok(json!({ "valid": false, "reason": reason })),
                }
            }
            other => Err(format!("Unsupported browser_use action '{other}'.")),
        }
    }

    fn resolve_virtual_semantic_target(&self, args: &Value) -> String {
        if let Some(sel) = args.get("selector").or_else(|| args.get("element_id")).and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            return sel.trim_start_matches('#').to_string();
        }
        let want_role = args.get("role").and_then(Value::as_str).map(crate::plumbing::web_a11y_tree::normalize_aria_role).unwrap_or_default();
        let want_name = args.get("name").or_else(|| args.get("label")).and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
        let nth = args.get("nth").and_then(Value::as_u64).unwrap_or(0) as usize;
        if let Some(win) = self.windows.iter().find(|w| w.id == self.active_window_id).or_else(|| self.windows.first()) {
            if !want_role.is_empty() || !want_name.is_empty() {
                let matched: Vec<&UiElement> = win.elements.iter().filter(|e| {
                    let er = crate::plumbing::web_a11y_tree::normalize_aria_role(&e.role);
                    let el = e.label.trim().to_ascii_lowercase();
                    (want_role.is_empty() || er == want_role) && (want_name.is_empty() || el.contains(&want_name))
                }).collect();
                if let Some(hit) = matched.get(nth).or_else(|| matched.first()) {
                    return hit.id.clone();
                }
            }
            if let Some(aref) = args.get("a11y_ref").or_else(|| args.get("a11yRef")).and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                let norm = crate::plumbing::web_a11y_tree::normalize_a11y_ref(aref);
                let dom_snap = snapshot_html_dom(&win.html, &win.url, 160);
                let a11y = crate::plumbing::web_a11y_query::normalize_dom_snapshot_to_a11y(&dom_snap);
                if let Some(node) = a11y.nodes.iter().find(|n| n.a11y_ref == norm) {
                    if !node.node_id.is_empty() {
                        return node.node_id.clone();
                    }
                }
            }
        }
        String::new()
    }

    pub fn search_dsl(&self, query: &str) -> Value {
        query_action_ledger_dsl(&self.action_ledger, query)
    }

    pub extern "Rust" fn audit_health(&self) -> Value {
        compute_action_ledger_health(&ActionLedgerHealthInput {
            ledger: &self.action_ledger,
            undo_depth: self.undo_stack.len(),
            redo_depth: self.redo_stack.len(),
            active_window_id: &self.active_window_id,
            window_count: self.windows.len(),
            clipboard_len: self.clipboard.len(),
            mouse_pressed: self.mouse_pressed,
            lease_holder: &self.lease_holder,
            lease_epoch: self.lease_epoch,
        })
    }
}

pub(crate) fn forward_cua_context(mut base: Value, args: &Value) -> Value {
    if let Some(obj) = base.as_object_mut() {
        for key in ["actor", "expected_epoch", "delivery_mode"] {
            if let Some(v) = args.get(key) {
                obj.insert(key.to_string(), v.clone());
            }
        }
    }
    base
}
