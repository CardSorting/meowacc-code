// [LAYER: PLUMBING]
//! Pure zero-I/O W3C AccName 1.2 + WCAG 2.2 Landmark + Depth-Tracked Inert/Hidden HTML DOM
//! Accessibility Snapshotter (extracted from `dom_and_cua.rs` to keep both modules Tier-1 Optimal).

use crate::plumbing::dom_and_cua::{redact_cdp_url, MAX_DOM_SNAPSHOT_BYTES};
use crate::plumbing::text_tokens::safe_utf8_prefix;
use crate::plumbing::web_a11y_query::normalize_dom_snapshot_to_a11y;
use crate::plumbing::web_a11y_tree::{is_sensitive_a11y_field, is_skip_link_candidate, redact_a11y_value};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Parses raw HTML into an accessibility-enriched Set-of-Marks + WCAG landmark/heading/live-region
/// and Playwright-style ARIA YAML snapshot with accurate depth-tracked `[inert]`/`aria-hidden`
/// exclusion, nested-tag AccName 1.2 resolution, wrapping `<label>` support, and secret redaction.
pub fn snapshot_html_dom(html: &str, url: &str, max_elements: usize) -> Value {
    let bounded_html = safe_utf8_prefix(html, MAX_DOM_SNAPSHOT_BYTES);
    let sanitized = strip_heavy_html_blocks(bounded_html);
    let title =
        extract_tag_inner(&sanitized, "title").unwrap_or_else(|| "Untitled Document".to_string());
    let (id_text_map, label_for_map) = build_html_label_maps(&sanitized);
    let mut interactive = Vec::new();
    let mut landmarks = Vec::new();
    let mut headings = Vec::new();
    let mut live_regions = Vec::new();
    let mut skip_links = Vec::new();

    // Depth-tracked stacks prevent nested same-tag elements (`<div role="main"><div>...</div>`)
    // or `<div hidden><div>...</div>` from prematurely popping the outer scope!
    let mut tag_depth: usize = 0;
    let mut landmark_stack: Vec<(String, String, usize)> = Vec::new();
    let mut hidden_stack: Vec<(String, usize)> = Vec::new();
    let mut wrapping_label_stack: Vec<(String, usize)> = Vec::new();
    let mut som_id = 1usize;
    let limit = max_elements.clamp(1, 250);

    let bytes = sanitized.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut quote: Option<u8> = None;
            let rel_end = bytes[i..].iter().position(|&b| match quote {
                Some(q) => {
                    if b == q {
                        quote = None;
                    }
                    false
                }
                None if b == b'"' || b == b'\'' => {
                    quote = Some(b);
                    false
                }
                None => b == b'>',
            });
            if let Some(rel_end) = rel_end {
                let tag_slice = &sanitized[i + 1..i + rel_end];
                let trimmed = tag_slice.trim();
                let is_self_closing = trimmed.ends_with('/');
                if let Some(close_rest) = trimmed.strip_prefix('/') {
                    let close_trim = close_rest.trim();
                    let close_len = close_trim
                        .bytes()
                        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
                        .count();
                    let close_tag = &close_trim[..close_len];
                    if hidden_stack
                        .last()
                        .is_some_and(|(t, d)| t.eq_ignore_ascii_case(close_tag) && *d == tag_depth)
                    {
                        hidden_stack.pop();
                    }
                    if landmark_stack
                        .last()
                        .is_some_and(|(t, _, d)| t.eq_ignore_ascii_case(close_tag) && *d == tag_depth)
                    {
                        landmark_stack.pop();
                    }
                    if wrapping_label_stack
                        .last()
                        .is_some_and(|(_, d)| *d == tag_depth)
                        && close_tag.eq_ignore_ascii_case("LABEL")
                    {
                        wrapping_label_stack.pop();
                    }
                    tag_depth = tag_depth.saturating_sub(1);
                    i += rel_end + 1;
                    continue;
                }
                if !trimmed.starts_with('!') && !trimmed.starts_with('?') {
                    // Stack-allocated uppercase tag name (`0` heap allocations per HTML tag!).
                    let raw_tag_len = trimmed
                        .bytes()
                        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
                        .count();
                    let mut tag_upper_buf = [0u8; 24];
                    let stack_len = raw_tag_len.min(tag_upper_buf.len());
                    for (dst, &src) in tag_upper_buf[..stack_len]
                        .iter_mut()
                        .zip(&trimmed.as_bytes()[..stack_len])
                    {
                        *dst = src.to_ascii_uppercase();
                    }
                    let tag_overflow: Option<String> = if raw_tag_len > tag_upper_buf.len() {
                        Some(trimmed[..raw_tag_len].to_ascii_uppercase())
                    } else {
                        None
                    };
                    let tag_name: &str = match tag_overflow.as_deref() {
                        Some(s) => s,
                        None => std::str::from_utf8(&tag_upper_buf[..stack_len]).unwrap_or(""),
                    };
                    let is_void = is_self_closing
                        || matches!(
                            tag_name,
                            "INPUT"
                                | "IMG"
                                | "BR"
                                | "HR"
                                | "META"
                                | "LINK"
                                | "AREA"
                                | "SOURCE"
                                | "COL"
                                | "EMBED"
                                | "PARAM"
                                | "TRACK"
                                | "WBR"
                        );
                    let open_depth = if is_void {
                        tag_depth
                    } else {
                        tag_depth += 1;
                        tag_depth
                    };

                    let aria_hidden = extract_html_attr(trimmed, "aria-hidden")
                        .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                    let is_hidden_or_inert = aria_hidden
                        || has_html_bool_attr(trimmed, "inert")
                        || has_html_bool_attr(trimmed, "hidden");
                    if is_hidden_or_inert {
                        if !is_void {
                            hidden_stack.push((tag_name.to_string(), open_depth));
                        }
                        i += rel_end + 1;
                        continue;
                    }
                    if !hidden_stack.is_empty() {
                        i += rel_end + 1;
                        continue;
                    }

                    let after_open = &sanitized[i + rel_end + 1..];
                    if tag_name == "LABEL" && !is_void {
                        let lbl_text = extract_element_inner_text(after_open, "LABEL", 120);
                        wrapping_label_stack.push((lbl_text, open_depth));
                    }

                    let role = extract_html_attr(trimmed, "role")
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let prev_lm_idx = landmark_stack.len().checked_sub(1);

                    let inferred_lm = match role.as_str() {
                        "banner" | "navigation" | "main" | "complementary" | "contentinfo"
                        | "search" | "form" | "region" | "dialog" | "alertdialog" => {
                            Some(role.as_str())
                        }
                        _ => match tag_name {
                            "HEADER" => Some("banner"),
                            "NAV" => Some("navigation"),
                            "MAIN" => Some("main"),
                            "ASIDE" => Some("complementary"),
                            "FOOTER" => Some("contentinfo"),
                            "FORM" => Some("form"),
                            "DIALOG" => Some("dialog"),
                            _ => None,
                        },
                    };
                    if let Some(lm_role) = inferred_lm {
                        let lm_label = resolve_html_acc_name(
                            trimmed,
                            "",
                            &id_text_map,
                            &label_for_map,
                            "",
                            "",
                        );
                        let lm_sig = if lm_label.is_empty() {
                            lm_role.to_string()
                        } else {
                            format!("{lm_role}:{lm_label}")
                        };
                        if landmarks.len() < 16 {
                            landmarks.push(json!({
                                "role": lm_role,
                                "label": lm_label
                            }));
                        }
                        if !is_void {
                            landmark_stack.push((tag_name.to_string(), lm_sig, open_depth));
                        }
                    }
                    let active_landmark: &str = prev_lm_idx
                        .and_then(|idx| landmark_stack.get(idx))
                        .map(|(_, lm, _)| lm.as_str())
                        .unwrap_or("");

                    if matches!(tag_name, "H1" | "H2" | "H3" | "H4" | "H5" | "H6")
                        || role == "heading"
                    {
                        let h_text = extract_element_inner_text(after_open, tag_name, 120);
                        if !h_text.is_empty() && headings.len() < 24 {
                            let lvl = extract_html_attr(trimmed, "aria-level")
                                .and_then(|s| s.parse::<u8>().ok())
                                .or_else(|| {
                                    tag_name
                                        .strip_prefix('H')
                                        .and_then(|s| s.parse::<u8>().ok())
                                })
                                .unwrap_or(2)
                                .clamp(1, 6);
                            headings.push(json!({
                                "level": lvl,
                                "text": h_text,
                                "landmark": active_landmark
                            }));
                        }
                    }

                    let aria_live = extract_html_attr(trimmed, "aria-live")
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    if ((!aria_live.is_empty() && aria_live != "off")
                        || matches!(role.as_str(), "status" | "alert" | "log"))
                        && live_regions.len() < 10
                    {
                        let lr_text = extract_element_inner_text(after_open, tag_name, 180);
                        if !lr_text.is_empty() {
                            live_regions.push(json!({
                                "role": if role.is_empty() { "status" } else { role.as_str() },
                                "politeness": if aria_live.is_empty() {
                                    if role == "alert" { "assertive" } else { "polite" }
                                } else {
                                    aria_live.as_str()
                                },
                                "text": lr_text
                            }));
                        }
                    }

                    let is_interactive = matches!(
                        tag_name,
                        "A" | "BUTTON"
                            | "INPUT"
                            | "SELECT"
                            | "TEXTAREA"
                            | "SUMMARY"
                            | "DETAILS"
                            | "OPTION"
                    ) || matches!(
                        role.as_str(),
                        "button"
                            | "link"
                            | "textbox"
                            | "searchbox"
                            | "checkbox"
                            | "radio"
                            | "menuitem"
                            | "menuitemcheckbox"
                            | "menuitemradio"
                            | "tab"
                            | "switch"
                            | "combobox"
                            | "listbox"
                            | "option"
                            | "slider"
                            | "spinbutton"
                            | "treeitem"
                    ) || extract_html_attr(trimmed, "onclick").is_some();

                    if is_interactive && interactive.len() < limit {
                        let elem_id = extract_html_attr(trimmed, "id").unwrap_or_default();
                        let href = extract_html_attr(trimmed, "href").unwrap_or_default();
                        let input_type = extract_html_attr(trimmed, "type")
                            .unwrap_or_default()
                            .to_ascii_lowercase();
                        let inner_text = if is_void {
                            String::new()
                        } else {
                            extract_element_inner_text(after_open, tag_name, 120)
                        };
                        let wrap_lbl = wrapping_label_stack
                            .last()
                            .map(|(s, _)| s.as_str())
                            .unwrap_or("");
                        let acc_name = resolve_html_acc_name(
                            trimmed,
                            &elem_id,
                            &id_text_map,
                            &label_for_map,
                            wrap_lbl,
                            &inner_text,
                        );
                        let label = if !acc_name.is_empty() {
                            acc_name
                        } else if !elem_id.is_empty() {
                            format!("#{elem_id}")
                        } else {
                            tag_name.to_ascii_lowercase()
                        };
                        let description = resolve_html_id_refs(
                            extract_html_attr(trimmed, "aria-describedby").as_deref(),
                            &id_text_map,
                        );
                        let error_message = resolve_html_id_refs(
                            extract_html_attr(trimmed, "aria-errormessage").as_deref(),
                            &id_text_map,
                        );
                        let disabled = has_html_bool_attr(trimmed, "disabled")
                            || extract_html_attr(trimmed, "aria-disabled")
                                .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                        let required = has_html_bool_attr(trimmed, "required")
                            || extract_html_attr(trimmed, "aria-required")
                                .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                        let readonly = has_html_bool_attr(trimmed, "readonly")
                            || extract_html_attr(trimmed, "aria-readonly")
                                .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                        let busy = extract_html_attr(trimmed, "aria-busy")
                            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                        let invalid = extract_html_attr(trimmed, "aria-invalid")
                            .is_some_and(|v| !v.eq_ignore_ascii_case("false") && !v.is_empty());
                        let expanded = extract_html_attr(trimmed, "aria-expanded").and_then(|v| {
                            if v.eq_ignore_ascii_case("true") {
                                Some(true)
                            } else if v.eq_ignore_ascii_case("false") {
                                Some(false)
                            } else {
                                None
                            }
                        });
                        let selected = extract_html_attr(trimmed, "aria-selected").and_then(|v| {
                            if v.eq_ignore_ascii_case("true") {
                                Some(true)
                            } else if v.eq_ignore_ascii_case("false") {
                                Some(false)
                            } else {
                                None
                            }
                        });
                        let pressed = extract_html_attr(trimmed, "aria-pressed");
                        let checked = extract_html_attr(trimmed, "aria-checked")
                            .map(|v| {
                                if v.eq_ignore_ascii_case("mixed") {
                                    json!("mixed")
                                } else {
                                    json!(v.eq_ignore_ascii_case("true"))
                                }
                            })
                            .unwrap_or_else(|| json!(has_html_bool_attr(trimmed, "checked")));
                        let eff_role = if !role.is_empty() {
                            role
                        } else if tag_name == "A" {
                            "link".to_string()
                        } else if tag_name == "BUTTON" {
                            "button".to_string()
                        } else if tag_name == "SELECT" {
                            "combobox".to_string()
                        } else if tag_name == "TEXTAREA" {
                            "textbox".to_string()
                        } else if tag_name == "INPUT" {
                            match input_type.as_str() {
                                "checkbox" => "checkbox".to_string(),
                                "radio" => "radio".to_string(),
                                "search" => "searchbox".to_string(),
                                "submit" | "button" | "reset" => "button".to_string(),
                                _ => "textbox".to_string(),
                            }
                        } else {
                            tag_name.to_ascii_lowercase()
                        };
                        let autocomplete = extract_html_attr(trimmed, "autocomplete").unwrap_or_default();
                        let sensitive = input_type == "password"
                            || is_sensitive_a11y_field(&eff_role, &label, &autocomplete, false);
                        let raw_value = extract_html_attr(trimmed, "value").unwrap_or_default();
                        let value = redact_a11y_value(&raw_value, sensitive);
                        let key_shortcuts = extract_html_attr(trimmed, "aria-keyshortcuts")
                            .or_else(|| extract_html_attr(trimmed, "accesskey"))
                            .unwrap_or_default();
                        if is_skip_link_candidate(&eff_role, &label, &href) && skip_links.len() < 6 {
                            skip_links.push(json!({
                                "somId": som_id,
                                "label": label,
                                "href": href
                            }));
                        }
                        interactive.push(json!({
                            "somId": som_id,
                            "tag": tag_name,
                            "id": elem_id,
                            "role": eff_role,
                            "label": label,
                            "description": description,
                            "errorMessage": error_message,
                            "value": value,
                            "href": href,
                            "inputType": input_type,
                            "landmark": active_landmark,
                            "disabled": disabled,
                            "enabled": !disabled,
                            "required": required,
                            "readonly": readonly,
                            "busy": busy,
                            "invalid": invalid,
                            "sensitive": sensitive,
                            "checked": checked,
                            "expanded": expanded,
                            "selected": selected,
                            "pressed": pressed,
                            "current": extract_html_attr(trimmed, "aria-current").unwrap_or_default(),
                            "hasPopup": extract_html_attr(trimmed, "aria-haspopup").unwrap_or_default(),
                            "autocomplete": autocomplete,
                            "controls": extract_html_attr(trimmed, "aria-controls").unwrap_or_default(),
                            "owns": extract_html_attr(trimmed, "aria-owns").unwrap_or_default(),
                            "activeDescendant": extract_html_attr(trimmed, "aria-activedescendant").unwrap_or_default(),
                            "keyShortcuts": key_shortcuts,
                            "valueText": extract_html_attr(trimmed, "aria-valuetext").unwrap_or_default(),
                            "selector": if !elem_id.is_empty() {
                                format!("#{elem_id}")
                            } else {
                                format!("{}[data-som='{}']", tag_name.to_ascii_lowercase(), som_id)
                            }
                        }));
                        som_id += 1;
                    }
                }
                i += rel_end + 1;
                continue;
            }
            break;
        }
        i += 1;
    }

    let plain_text = collapse_whitespace(&strip_all_tags(&sanitized));
    let truncated_text: String = plain_text.chars().take(4096).collect();
    let mut snap = json!({
        "url": redact_cdp_url(url),
        "title": title,
        "interactiveCount": interactive.len(),
        "interactiveElements": interactive,
        "landmarks": landmarks,
        "headings": headings,
        "skipLinks": skip_links,
        "liveRegions": live_regions,
        "textDigest": truncated_text,
        "rawByteLength": html.len(),
        "compressedByteLength": truncated_text.len()
    });
    let a11y_yaml = normalize_dom_snapshot_to_a11y(&snap).aria_yaml;
    if let Some(obj) = snap.as_object_mut() {
        obj.insert("ariaYaml".into(), json!(a11y_yaml));
    }
    snap
}

/// Extracts nested inner text of an element up to its matching `</TAG>` (bounded to 1,024 bytes),
/// so `<label for="email"><span>Work</span> Email</label>` and `<button><i>+</i> Save</button>`
/// compute full W3C AccName 1.2 accessible names instead of stopping at the first child `<`.
fn extract_element_inner_text(after_open_tag: &str, tag_upper: &str, max_chars: usize) -> String {
    let window = safe_utf8_prefix(after_open_tag, 1024);
    let close_pat = format!("</{}", tag_upper.to_ascii_lowercase());
    let lower = window.to_ascii_lowercase();
    let end = lower.find(&close_pat).unwrap_or(window.len());
    let text = collapse_whitespace(&strip_all_tags(&window[..end]));
    text.chars().take(max_chars).collect()
}

fn has_html_bool_attr(tag_body: &str, attr_name: &str) -> bool {
    let lower = tag_body.to_ascii_lowercase();
    let needle = attr_name.to_ascii_lowercase();
    for (pos, _) in lower.match_indices(&needle) {
        let before_ok = pos == 0 || lower.as_bytes()[pos - 1].is_ascii_whitespace();
        let after_pos = pos + needle.len();
        let after_ok = after_pos >= lower.len()
            || matches!(
                lower.as_bytes()[after_pos],
                b' ' | b'\t' | b'\n' | b'\r' | b'/' | b'='
            );
        if before_ok && after_ok {
            if after_pos < lower.len() && lower.as_bytes()[after_pos] == b'=' {
                if let Some(v) = extract_html_attr(tag_body, attr_name) {
                    return !v.eq_ignore_ascii_case("false");
                }
            }
            return true;
        }
    }
    false
}

fn build_html_label_maps(sanitized: &str) -> (HashMap<String, String>, HashMap<String, String>) {
    let mut id_map = HashMap::new();
    let mut label_for = HashMap::new();
    let bytes = sanitized.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(rel_end) = bytes[i..].iter().position(|&b| b == b'>') {
                let tag_slice = sanitized[i + 1..i + rel_end].trim();
                if !tag_slice.starts_with('/') && !tag_slice.starts_with('!') {
                    let tag_name: String = tag_slice
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                        .collect::<String>()
                        .to_ascii_uppercase();
                    let text = extract_element_inner_text(&sanitized[i + rel_end + 1..], &tag_name, 140);
                    if !text.is_empty() {
                        if let Some(id) = extract_html_attr(tag_slice, "id") {
                            if !id.is_empty() {
                                id_map.entry(id).or_insert_with(|| text.clone());
                            }
                        }
                        if tag_name == "LABEL" {
                            if let Some(target_id) = extract_html_attr(tag_slice, "for") {
                                if !target_id.is_empty() {
                                    label_for.entry(target_id).or_insert(text);
                                }
                            }
                        }
                    }
                }
                i += rel_end + 1;
                continue;
            }
            break;
        }
        i += 1;
    }
    (id_map, label_for)
}

fn resolve_html_id_refs(raw_refs: Option<&str>, id_map: &HashMap<String, String>) -> String {
    let Some(refs) = raw_refs else {
        return String::new();
    };
    refs.split_whitespace()
        .filter_map(|id| id_map.get(id))
        .cloned()
        .collect::<Vec<_>>()
        .join(" ")
}

fn resolve_html_acc_name(
    tag_body: &str,
    elem_id: &str,
    id_map: &HashMap<String, String>,
    label_for: &HashMap<String, String>,
    wrapping_label: &str,
    inner_text: &str,
) -> String {
    let by_ref = resolve_html_id_refs(extract_html_attr(tag_body, "aria-labelledby").as_deref(), id_map);
    if !by_ref.is_empty() {
        return by_ref;
    }
    if let Some(al) = extract_html_attr(tag_body, "aria-label").filter(|s| !s.is_empty()) {
        return al;
    }
    if !elem_id.is_empty() {
        if let Some(lbl) = label_for.get(elem_id).filter(|s| !s.is_empty()) {
            return lbl.clone();
        }
    }
    if !wrapping_label.trim().is_empty() {
        return wrapping_label.trim().to_string();
    }
    if !inner_text.trim().is_empty() {
        return inner_text.trim().to_string();
    }
    extract_html_attr(tag_body, "placeholder")
        .or_else(|| extract_html_attr(tag_body, "title"))
        .or_else(|| extract_html_attr(tag_body, "alt"))
        .or_else(|| extract_html_attr(tag_body, "name"))
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
}

fn strip_heavy_html_blocks(html: &str) -> String {
    let mut current = html.to_string();
    for tag in ["script", "style", "svg", "noscript"] {
        let open_pat = format!("<{tag}");
        let close_pat = format!("</{tag}>");
        let lower = current.to_ascii_lowercase();
        let mut out = String::with_capacity(current.len());
        let mut cursor = 0usize;
        while let Some(rel_start) = lower[cursor..].find(&open_pat) {
            let start = cursor + rel_start;
            if let Some(rel_end) = lower[start..].find(&close_pat) {
                out.push_str(&current[cursor..start]);
                out.push(' ');
                cursor = start + rel_end + close_pat.len();
            } else {
                break;
            }
        }
        if cursor > 0 {
            out.push_str(&current[cursor..]);
            current = out;
        }
    }
    current
}

fn extract_tag_inner(html: &str, tag: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start_tag = lower.find(&open)?;
    let gt = lower[start_tag..].find('>')? + start_tag + 1;
    let end_tag = lower[gt..].find(&close)? + gt;
    Some(collapse_whitespace(&html[gt..end_tag]))
}

fn extract_html_attr(tag_body: &str, attr_name: &str) -> Option<String> {
    let lower = tag_body.to_ascii_lowercase();
    for quote in ['"', '\''] {
        let pat = format!("{}={}", attr_name.to_ascii_lowercase(), quote);
        if let Some((pos, _)) = lower
            .match_indices(&pat)
            .find(|(p, _)| *p == 0 || lower.as_bytes()[p - 1].is_ascii_whitespace())
        {
            let rest = &tag_body[pos + pat.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].trim().to_string());
            }
        }
    }
    None
}

fn strip_all_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len().min(8192));
    let mut in_tag = false;
    for ch in html.chars() {
        if ch == '<' {
            in_tag = true;
            out.push(' ');
        } else if ch == '>' {
            in_tag = false;
            out.push(' ');
        } else if !in_tag {
            out.push(ch);
        }
    }
    out
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
