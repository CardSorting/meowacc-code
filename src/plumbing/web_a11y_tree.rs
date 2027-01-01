// [LAYER: PLUMBING]
//! Pure stateless W3C WAI-ARIA / WCAG 2.2 / AccName 1.2 Accessibility Tree Engine &
//! CDP `Accessibility.getFullAXTree` normalizer with priority-stratified pruning,
//! multi-frame OOPIF stitching, CDP `relatedNodes` resolution, fail-closed sensitive-field
//! redaction, and Playwright-compatible compact ARIA YAML rendering (zero I/O, acyclic leaf).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Canonical normalized accessibility node fused from CDP `Accessibility.getFullAXTree`
/// (main frame + OOPIF child frames), macOS native AX, or offline HTML AccName 1.2 extraction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A11yNode {
    pub a11y_ref: String,
    pub node_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_dom_node_id: Option<i64>,
    pub role: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub landmark: String,
    pub depth: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    #[serde(default)]
    pub interactive: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub focused: bool,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub invalid: bool,
    #[serde(default)]
    pub readonly: bool,
    #[serde(default)]
    pub busy: bool,
    #[serde(default)]
    pub modal: bool,
    #[serde(default)]
    pub sensitive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressed: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub current: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub live: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub has_popup: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error_message: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub autocomplete: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub href: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub controls: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub owns: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub active_descendant: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key_shortcuts: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role_description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_max: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value_text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub frame_id: String,
}

impl A11yNode {
    pub fn structural(
        a11y_ref: String,
        node_id: String,
        role: String,
        name: String,
        landmark: String,
        depth: usize,
        level: Option<u8>,
    ) -> Self {
        Self {
            a11y_ref,
            node_id,
            backend_dom_node_id: None,
            role,
            name,
            description: String::new(),
            value: String::new(),
            landmark,
            depth,
            level,
            interactive: false,
            disabled: false,
            focused: false,
            required: false,
            invalid: false,
            readonly: false,
            busy: false,
            modal: false,
            sensitive: false,
            checked: None,
            expanded: None,
            selected: None,
            pressed: None,
            current: String::new(),
            live: String::new(),
            has_popup: String::new(),
            error_message: String::new(),
            autocomplete: String::new(),
            href: String::new(),
            controls: String::new(),
            owns: String::new(),
            active_descendant: String::new(),
            key_shortcuts: String::new(),
            role_description: String::new(),
            value_min: None,
            value_max: None,
            value_text: String::new(),
            frame_id: String::new(),
        }
    }
}

/// Semantic WCAG landmark summary for 1-shot structural navigation (VoiceOver Rotor / NVDA style).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A11yLandmarkSummary {
    pub a11y_ref: String,
    pub role: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_dom_node_id: Option<i64>,
    pub interactive_count: usize,
}

/// WCAG heading outline entry (`h1`..`h6` or `role="heading"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A11yHeadingSummary {
    pub a11y_ref: String,
    pub level: u8,
    pub text: String,
    pub landmark: String,
}

/// ARIA live region announcement (`aria-live`, `role="status"|"alert"|"log"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A11yLiveRegion {
    pub a11y_ref: String,
    pub role: String,
    pub politeness: String,
    pub text: String,
}

/// Scoped snapshot extraction options for token-optimal LLM perception.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A11ySnapshotOptions {
    pub max_nodes: usize,
    #[serde(default)]
    pub max_depth: Option<usize>,
    #[serde(default)]
    pub landmark_filter: Option<String>,
    #[serde(default)]
    pub interactive_only: bool,
    #[serde(default = "default_true")]
    pub include_yaml: bool,
}

fn default_true() -> bool {
    true
}

impl Default for A11ySnapshotOptions {
    fn default() -> Self {
        Self {
            max_nodes: 160,
            max_depth: None,
            landmark_filter: None,
            interactive_only: false,
            include_yaml: true,
        }
    }
}

/// Semantic Playwright-style `getByRole` query filter.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A11yQueryFilter {
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub exact: bool,
    #[serde(default)]
    pub landmark: Option<String>,
    #[serde(default)]
    pub expanded: Option<bool>,
    #[serde(default)]
    pub checked: Option<bool>,
    #[serde(default)]
    pub disabled: Option<bool>,
    #[serde(default)]
    pub invalid: Option<bool>,
    #[serde(default)]
    pub required: Option<bool>,
    #[serde(default)]
    pub focused: Option<bool>,
    #[serde(default)]
    pub selected: Option<bool>,
    #[serde(default)]
    pub has_popup: Option<String>,
    #[serde(default)]
    pub level: Option<u8>,
    #[serde(default)]
    pub frame_id: Option<String>,
    #[serde(default)]
    pub interactive_only: bool,
    #[serde(default)]
    pub nth: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Complete normalized accessibility snapshot returned to agents and orchestrators.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedA11ySnapshot {
    pub url: String,
    pub title: String,
    pub total_raw_nodes: usize,
    pub retained_nodes: usize,
    pub interactive_count: usize,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub omitted_by_landmark: BTreeMap<String, usize>,
    #[serde(default)]
    pub frame_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_modal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discovered_shortcuts: Vec<Value>,
    pub landmarks: Vec<A11yLandmarkSummary>,
    pub headings: Vec<A11yHeadingSummary>,
    pub skip_links: Vec<Value>,
    pub live_regions: Vec<A11yLiveRegion>,
    pub validation_errors: Vec<Value>,
    pub nodes: Vec<A11yNode>,
    pub aria_yaml: String,
}

/// Normalizes user/LLM ref syntax (`"ax-12"`, `"@ax-12"`, `"e12"`, `"@e12"`) into canonical `"ax-12"`.
pub fn normalize_a11y_ref(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('@').to_ascii_lowercase();
    if let Some(num) = trimmed.strip_prefix("ax-") {
        if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
            return format!("ax-{num}");
        }
    }
    if let Some(num) = trimmed.strip_prefix('e') {
        if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
            return format!("ax-{num}");
        }
    }
    trimmed
}

/// Zero-allocation WAI-ARIA / HTML / macOS AX role normalizer returning `Cow<'_, str>`.
/// Uses a 32-byte stack buffer for ASCII case-folding so discarded CDP/HTML nodes pay 0 heap allocs.
pub fn normalize_aria_role_cow(raw: &str) -> Cow<'_, str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Cow::Borrowed("");
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() <= 32 && bytes.is_ascii() {
        let mut buf = [0u8; 32];
        let mut all_lower = true;
        for (i, &b) in bytes.iter().enumerate() {
            let lb = b.to_ascii_lowercase();
            if lb != b {
                all_lower = false;
            }
            buf[i] = lb;
        }
        // SAFETY: `bytes` is verified ASCII so every lowercased byte is valid UTF-8.
        let lower = std::str::from_utf8(&buf[..bytes.len()]).unwrap_or("");
        let mapped: Option<&'static str> = match lower {
            "a" | "hyperlink" | "axlink" | "link" => Some("link"),
            "btn" | "pushbutton" | "axbutton" | "axmenubutton" | "menubutton"
            | "disclosuretriangle" | "axdisclosuretriangle" | "summary" | "button" => Some("button"),
            "input" | "textfield" | "textarea" | "axtextfield" | "axtextarea"
            | "axsecuretextfield" | "securetextfield" | "text" | "email" | "tel" | "url"
            | "number" | "password" | "textbox" => Some("textbox"),
            "search" | "searchfield" | "axsearchfield" | "searchbox" => Some("searchbox"),
            "select" | "dropdown" | "popupbutton" | "axpopupbutton" | "axcombobox" | "combobox" => {
                Some("combobox")
            }
            "checkbox" | "axcheckbox" => Some("checkbox"),
            "radio" | "radiobutton" | "axradiobutton" => Some("radio"),
            "toggle" | "switch" | "axswitch" => Some("switch"),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "axheading" | "heading" => Some("heading"),
            "nav" | "axlandmarknavigation" | "navigation" => Some("navigation"),
            "header" | "axlandmarkbanner" | "banner" => Some("banner"),
            "footer" | "axlandmarkcontentinfo" | "contentinfo" => Some("contentinfo"),
            "aside" | "axlandmarkcomplementary" | "complementary" => Some("complementary"),
            "axlandmarkmain" | "main" => Some("main"),
            "axlandmarksearch" => Some("search"),
            "axlandmarkregion" | "region" => Some("region"),
            "dialog" | "modal" | "axdialog" | "axsheet" | "axapplicationdialog" => Some("dialog"),
            "axtab" | "tab" => Some("tab"),
            "axmenuitem" | "menuitem" => Some("menuitem"),
            "axslider" | "slider" => Some("slider"),
            "rootwebarea" | "webarea" | "axwebarea" | "document" => Some("document"),
            "generic" => Some("generic"),
            "none" => Some("none"),
            "presentation" => Some("presentation"),
            "statictext" => Some("statictext"),
            "inlinetextbox" => Some("inlinetextbox"),
            "linebreak" => Some("linebreak"),
            _ => None,
        };
        if let Some(canon) = mapped {
            return Cow::Borrowed(canon);
        }
        if all_lower {
            return Cow::Borrowed(trimmed);
        }
        return Cow::Owned(lower.to_string());
    }
    Cow::Owned(trimmed.to_ascii_lowercase())
}

/// Normalizes a WAI-ARIA, HTML, or macOS AX role name to a canonical lowercase ARIA role token.
pub fn normalize_aria_role(raw: &str) -> String {
    normalize_aria_role_cow(raw).into_owned()
}

pub fn is_landmark_role(role: &str) -> bool {
    matches!(
        role,
        "banner"
            | "navigation"
            | "main"
            | "complementary"
            | "contentinfo"
            | "search"
            | "form"
            | "region"
            | "dialog"
            | "alertdialog"
    )
}

pub fn is_interactive_aria_role(role: &str) -> bool {
    matches!(
        role,
        "button"
            | "link"
            | "textbox"
            | "searchbox"
            | "combobox"
            | "listbox"
            | "option"
            | "checkbox"
            | "radio"
            | "switch"
            | "tab"
            | "menuitem"
            | "menuitemcheckbox"
            | "menuitemradio"
            | "slider"
            | "spinbutton"
            | "treeitem"
            | "gridcell"
            | "row"
    )
}

pub fn is_live_region_role(role: &str) -> bool {
    matches!(role, "status" | "alert" | "log" | "marquee" | "timer" | "alertdialog")
}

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
fn starts_with_ascii_icase(haystack: &str, prefix_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let p = prefix_lower.as_bytes();
    h.len() >= p.len()
        && h[..p.len()]
            .iter()
            .zip(p.iter())
            .all(|(&hb, &pb)| hb.to_ascii_lowercase() == pb)
}

pub fn is_skip_link_candidate(role: &str, name: &str, href: &str) -> bool {
    if role != "link" {
        return false;
    }
    let trimmed = name.trim();
    let has_skip_phrase = starts_with_ascii_icase(trimmed, "skip to ")
        || starts_with_ascii_icase(trimmed, "jump to ")
        || contains_ascii_icase(trimmed, "skip navigation")
        || contains_ascii_icase(trimmed, "skip main")
        || trimmed.eq_ignore_ascii_case("skip");
    has_skip_phrase || (href.starts_with('#') && contains_ascii_icase(trimmed, "content"))
}

/// Fail-closed sensitive-input classifier for accessibility nodes (WCAG 1.3.5 `autocomplete` +
/// AX `protected` / `password` / CVV / SSN / OTP / API-secret signals). Strictly 0 heap allocations.
pub fn is_sensitive_a11y_field(
    raw_role: &str,
    name: &str,
    autocomplete: &str,
    protected_prop: bool,
) -> bool {
    if protected_prop {
        return true;
    }
    let rl = raw_role.trim();
    if contains_ascii_icase(rl, "password") || contains_ascii_icase(rl, "secure") {
        return true;
    }
    if let Some(ac) = autocomplete.split_whitespace().last() {
        if ac.eq_ignore_ascii_case("current-password")
            || ac.eq_ignore_ascii_case("new-password")
            || ac.eq_ignore_ascii_case("one-time-code")
            || ac.eq_ignore_ascii_case("cc-number")
            || ac.eq_ignore_ascii_case("cc-csc")
            || ac.eq_ignore_ascii_case("cc-exp")
        {
            return true;
        }
    }
    let trimmed_name = name.trim();
    const PHRASES: [&str; 12] = [
        "password",
        "passcode",
        "passphrase",
        "secret",
        "api key",
        "private key",
        "access token",
        "security code",
        "card number",
        "social security",
        "one-time code",
        "verification code",
    ];
    if PHRASES.iter().any(|p| contains_ascii_icase(trimmed_name, p)) {
        return true;
    }
    trimmed_name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| {
            w.eq_ignore_ascii_case("cvv")
                || w.eq_ignore_ascii_case("cvc")
                || w.eq_ignore_ascii_case("ssn")
                || w.eq_ignore_ascii_case("otp")
                || w.eq_ignore_ascii_case("pin")
                || w.eq_ignore_ascii_case("totp")
                || w.eq_ignore_ascii_case("passwd")
        })
}

/// Redacts sensitive field values before they can enter `A11yNode`, `ariaYaml`, or LLM context.
pub fn redact_a11y_value(raw_value: &str, sensitive: bool) -> String {
    if !sensitive {
        return raw_value.trim().to_string();
    }
    if raw_value.trim().is_empty() {
        String::new()
    } else {
        "[REDACTED_SECRET]".to_string()
    }
}

#[inline]
fn push_yaml_escaped(dst: &mut String, s: &str, max_chars: usize) {
    for ch in s.chars().take(max_chars) {
        if ch == '"' {
            dst.push_str("\\\"");
        } else {
            dst.push(ch);
        }
    }
}

/// Renders a compact Playwright-style indented ARIA YAML outline for high-signal, low-token LLM perception.
/// Never emits raw values for `sensitive` nodes; annotates active modal, errors, and keyboard shortcuts.
/// Uses a single pre-sized output buffer + reusable line buffer (O(1) heap allocations).
pub fn render_aria_yaml_snapshot(nodes: &[A11yNode], max_lines: usize, max_chars: usize) -> String {
    const INDENTS: [&str; 9] = [
        "",
        "  ",
        "    ",
        "      ",
        "        ",
        "          ",
        "            ",
        "              ",
        "                ",
    ];
    let take_count = nodes.len().min(max_lines);
    let mut out = String::with_capacity(max_chars.min(take_count.saturating_mul(64)));
    let mut line = String::with_capacity(160);

    for node in nodes.iter().take(max_lines) {
        line.clear();
        line.push_str(INDENTS[node.depth.min(8)]);
        line.push_str("- ");
        line.push_str(&node.role);
        if !node.name.is_empty() {
            line.push_str(" \"");
            push_yaml_escaped(&mut line, &node.name, usize::MAX);
            line.push('"');
        }
        line.push_str(" [ref=");
        line.push_str(&node.a11y_ref);
        line.push(']');
        if let Some(lvl) = node.level {
            let _ = write!(&mut line, " [level={lvl}]");
        }
        if !node.value.is_empty() {
            line.push_str(" [value=\"");
            if node.sensitive {
                line.push_str("[REDACTED_SECRET]");
            } else {
                push_yaml_escaped(&mut line, &node.value, 48);
            }
            line.push_str("\"]");
        } else if !node.value_text.is_empty() && !node.sensitive {
            line.push_str(" [valuetext=\"");
            push_yaml_escaped(&mut line, &node.value_text, 40);
            line.push_str("\"]");
        }
        if let Some(ref c) = node.checked {
            line.push_str(" [checked=");
            line.push_str(c);
            line.push(']');
        }
        if let Some(exp) = node.expanded {
            line.push_str(if exp { " [expanded=true]" } else { " [expanded=false]" });
        }
        if node.selected == Some(true) {
            line.push_str(" [selected]");
        }
        if let Some(ref pr) = node.pressed {
            line.push_str(" [pressed=");
            line.push_str(pr);
            line.push(']');
        }
        if node.disabled {
            line.push_str(" [disabled]");
        }
        if node.focused {
            line.push_str(" [focused]");
        }
        if node.required {
            line.push_str(" [required]");
        }
        if node.invalid {
            line.push_str(" [invalid]");
        }
        if node.readonly {
            line.push_str(" [readonly]");
        }
        if node.busy {
            line.push_str(" [busy]");
        }
        if node.modal {
            line.push_str(" [modal]");
        }
        if node.sensitive {
            line.push_str(" [sensitive]");
        }
        if !node.current.is_empty() && node.current != "false" {
            line.push_str(" [current=");
            line.push_str(&node.current);
            line.push(']');
        }
        if !node.has_popup.is_empty() && node.has_popup != "false" {
            line.push_str(" [haspopup=");
            line.push_str(&node.has_popup);
            line.push(']');
        }
        if !node.key_shortcuts.is_empty() {
            line.push_str(" [key=\"");
            push_yaml_escaped(&mut line, &node.key_shortcuts, usize::MAX);
            line.push_str("\"]");
        }
        if !node.error_message.is_empty() {
            line.push_str(" [err=\"");
            push_yaml_escaped(&mut line, &node.error_message, 60);
            line.push_str("\"]");
        }
        if !node.frame_id.is_empty() {
            line.push_str(" [frame=");
            line.push_str(&node.frame_id);
            line.push(']');
        }
        if out.len() + line.len() + 1 > max_chars {
            out.push_str("...\n");
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}
