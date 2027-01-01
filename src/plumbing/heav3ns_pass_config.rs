// [LAYER: PLUMBING]
//! Pure-Rust `.heav3ns.json` config parser, `DESIGN.md` token extractor (colors, fonts, radii,
//! font sizes), and comment-aware inline ignore directive engine (`heav3ns-disable*` /
//! `impeccable-disable*`) with unused-ignore and blanket-waiver tracking. Zero filesystem I/O.

use crate::plumbing::heav3ns_pass_color::parse_css_color;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignFinding {
    pub rule_id: String,
    pub category: String,
    pub severity: String,
    pub file: String,
    pub line: usize,
    pub message: String,
    pub fixable: bool,
    pub immediate: bool,
    pub snippet: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Heav3nsPassConfig {
    /// Per-rule overrides: `"off"`, `"error"`, `"warning"`, `"advisory"`.
    pub rules: BTreeMap<String, String>,
    /// Per-rule allowlisted values (e.g. `overused-font: ["inter"]`).
    pub allow_values: BTreeMap<String, Vec<String>>,
    /// Additional directory/path ignore patterns.
    pub ignore: Vec<String>,
    /// Optional minimum passing score threshold.
    pub min_score: Option<i32>,
    /// Optional explicit DESIGN.md relative path.
    pub design_doc: Option<String>,
}

impl Heav3nsPassConfig {
    pub fn parse_json(raw: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(raw).map_err(|e| format!("Invalid .heav3ns.json: {e}"))?;
        let mut cfg = Self::default();
        if let Some(obj) = v.get("rules").and_then(Value::as_object) {
            for (k, val) in obj {
                if let Some(s) = val.as_str() {
                    cfg.rules.insert(k.to_ascii_lowercase(), s.to_ascii_lowercase());
                } else if val.as_bool() == Some(false) {
                    cfg.rules.insert(k.to_ascii_lowercase(), "off".to_string());
                }
            }
        }
        if let Some(obj) = v.get("allowValues").and_then(Value::as_object) {
            for (k, val) in obj {
                if let Some(arr) = val.as_array() {
                    let vals: Vec<String> = arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty())
                        .collect();
                    cfg.allow_values.insert(k.to_ascii_lowercase(), vals);
                }
            }
        }
        if let Some(arr) = v.get("ignore").and_then(Value::as_array) {
            cfg.ignore = arr
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        cfg.min_score = v.get("minScore").and_then(Value::as_i64).map(|n| n as i32);
        cfg.design_doc = v.get("designDoc").and_then(Value::as_str).map(|s| s.trim().to_string());
        Ok(cfg)
    }

    pub fn is_rule_off(&self, rule_id: &str) -> bool {
        self.rules.get(rule_id).is_some_and(|v| v == "off" || v == "disabled")
    }

    pub fn severity_override(&self, rule_id: &str) -> Option<&str> {
        self.rules.get(rule_id).and_then(|v| match v.as_str() {
            "error" | "warning" | "advisory" => Some(v.as_str()),
            _ => None,
        })
    }

    pub fn allows_value(&self, rule_id: &str, value: &str) -> bool {
        let needle = value.trim().to_ascii_lowercase();
        self.allow_values
            .get(rule_id)
            .is_some_and(|list| list.iter().any(|v| v == &needle))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignTokens {
    pub colors: BTreeSet<String>,
    pub fonts: BTreeSet<String>,
    pub radii: BTreeSet<String>,
    pub font_sizes: BTreeSet<String>,
}

impl DesignTokens {
    pub fn has_tokens(&self) -> bool {
        !self.colors.is_empty()
            || !self.fonts.is_empty()
            || !self.radii.is_empty()
            || !self.font_sizes.is_empty()
    }

    /// Parses a `DESIGN.md` document to extract declared hex/oklch/rgb/hsl palette colors,
    /// font families, border-radii, and typographic scale steps.
    pub fn parse_design_md(text: &str) -> Self {
        let mut tokens = Self::default();

        // 1. Hex colors (`#rgb`, `#rrggbb`, `#rrggbbaa`)
        let bytes = text.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'#' {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let hex_len = i - start - 1;
                if matches!(hex_len, 3 | 4 | 6 | 8) {
                    if let Some(c) = parse_css_color(&text[start..i]) {
                        tokens.colors.insert(c.to_hex());
                    }
                }
            } else {
                i += 1;
            }
        }

        // 2. Functional colors (`oklch(...)`, `rgb(...)`, `rgba(...)`, `hsl(...)`, `hsla(...)`)
        let lower = text.to_ascii_lowercase();
        for fn_name in ["oklch(", "rgba(", "rgb(", "hsla(", "hsl("] {
            let mut pos = 0usize;
            while let Some(rel) = lower[pos..].find(fn_name) {
                let start = pos + rel;
                if let Some(close) = lower[start..].find(')') {
                    let end = start + close + 1;
                    if let Some(c) = parse_css_color(&text[start..end]) {
                        tokens.colors.insert(c.to_hex());
                    }
                    pos = end;
                } else {
                    break;
                }
            }
        }

        // 3. Fonts, radii, and font-size lines
        for line in text.lines() {
            let ll = line.to_ascii_lowercase();
            if let Some(idx) = ll.find("font-family:") {
                let val = &line[idx + 12..];
                let end = val.find([';', '\n']).unwrap_or(val.len());
                for part in val[..end].split(',') {
                    let clean = part.trim().trim_matches(|c| matches!(c, '\'' | '"' | '`')).to_ascii_lowercase();
                    if !clean.is_empty()
                        && !matches!(
                            clean.as_str(),
                            "sans-serif" | "serif" | "monospace" | "system-ui" | "inherit" | "ui-sans-serif" | "ui-monospace"
                        )
                    {
                        tokens.fonts.insert(clean);
                    }
                }
            }
            for kw in ["display font", "body font", "mono font", "heading font", "primary font", "secondary font", "display typeface", "body typeface"] {
                if let Some(idx) = ll.find(kw) {
                    let tail = line[idx + kw.len()..].trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '-' | '–' | '*' | '|'));
                    let raw = tail
                        .split([',', ';', '|', '('])
                        .next()
                        .unwrap_or("")
                        .trim()
                        .trim_matches(|c| matches!(c, '\'' | '"' | '`' | '*'))
                        .to_ascii_lowercase();
                    if raw.len() >= 2 && raw.len() <= 40 && raw.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                        tokens.fonts.insert(raw);
                    }
                }
            }
            if ll.contains("radius") || ll.contains("rounded") {
                for tok in line.split_whitespace() {
                    let clean = tok.trim_matches(|c| matches!(c, ',' | ';' | '`' | '(' | ')')).to_ascii_lowercase();
                    if (clean.ends_with("px") || clean.ends_with("rem") || clean.ends_with("em"))
                        && clean.chars().next().is_some_and(|c| c.is_ascii_digit())
                    {
                        tokens.radii.insert(clean);
                    }
                }
            }
            if ll.contains("font-size") || ll.contains("type scale") {
                for tok in line.split_whitespace() {
                    let clean = tok.trim_matches(|c| matches!(c, ',' | ';' | '`' | '(' | ')')).to_ascii_lowercase();
                    if (clean.ends_with("px") || clean.ends_with("rem"))
                        && clean.chars().next().is_some_and(|c| c.is_ascii_digit())
                    {
                        tokens.font_sizes.insert(clean);
                    }
                }
            }
        }

        tokens
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoreDirective {
    pub kind: String,
    pub line: usize,
    pub target_line: Option<usize>,
    /// `None` means wildcard/blanket waiver for all rules.
    pub rules: Option<BTreeSet<String>>,
    pub reason: String,
    pub used: bool,
}

fn extract_comment_slices(line: &str) -> Vec<&str> {
    let bytes = line.as_bytes();
    let mut slices = Vec::new();
    let mut in_quote: Option<u8> = None;
    let mut escaped = false;
    let mut i = 0usize;

    while i < bytes.len() {
        let ch = bytes[i];
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == b'\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if matches!(ch, b'\'' | b'"' | b'`') {
            in_quote = Some(ch);
            i += 1;
            continue;
        }
        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            slices.push(&line[i..]);
            break;
        }
        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            if let Some(rel) = line[i + 2..].find("*/") {
                let end = i + 2 + rel + 2;
                slices.push(&line[i..end]);
                i = end;
                continue;
            }
            slices.push(&line[i..]);
            break;
        }
        if ch == b'<' && line[i..].starts_with("<!--") {
            if let Some(rel) = line[i + 4..].find("-->") {
                let end = i + 4 + rel + 3;
                slices.push(&line[i..end]);
                i = end;
                continue;
            }
            slices.push(&line[i..]);
            break;
        }
        if ch == b'{' && line[i..].starts_with("{/*") {
            if let Some(rel) = line[i + 3..].find("*/}") {
                let end = i + 3 + rel + 3;
                slices.push(&line[i..end]);
                i = end;
                continue;
            }
            slices.push(&line[i..]);
            break;
        }
        i += 1;
    }
    slices
}

/// Parses real comment ignore directives (`heav3ns-disable*`, `impeccable-disable*`) as well as
/// `<meta name="sauce-allow" content="...">` and `data-sauce-allow="..."` style declarations
/// while ignoring string literals and doc templates.
pub fn parse_ignores(content: &str) -> Vec<IgnoreDirective> {
    let mut out = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let l_low = line.to_ascii_lowercase();
        // Support `<meta name="sauce-allow" content="rule-a, rule-b">` (file-wide) & `data-sauce-allow="rule"` (same-line)
        if l_low.contains("sauce-allow") {
            let is_meta = l_low.contains("<meta");
            let attr_key = if is_meta { "content=" } else { "data-sauce-allow=" };
            if let Some(pos) = l_low.find(attr_key) {
                let after = line[pos + attr_key.len()..].trim_start();
                if let Some(q) = after.chars().next().filter(|&c| c == '"' || c == '\'') {
                    if let Some(end) = after[1..].find(q) {
                        let raw_rules = &after[1..1 + end];
                        let parsed: BTreeSet<String> = raw_rules
                            .split(|c: char| c == ',' || c.is_whitespace())
                            .map(|s| s.trim().to_ascii_lowercase())
                            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/')))
                            .collect();
                        if !parsed.is_empty() {
                            let line_num = idx + 1;
                            out.push(IgnoreDirective {
                                kind: if is_meta { "file".to_string() } else { "line".to_string() },
                                line: line_num,
                                target_line: if is_meta { None } else { Some(line_num) },
                                rules: Some(parsed),
                                reason: "sauce-allow".to_string(),
                                used: false,
                            });
                        }
                    }
                }
            }
        }
        if !l_low.contains("disable") {
            continue;
        }
        for slice in extract_comment_slices(line) {
            if slice.contains("${") || slice.contains("<reason>") || slice.to_ascii_lowercase().contains("rule-a") {
                continue;
            }
            let inner = slice
                .trim()
                .trim_start_matches("<!--")
                .trim_start_matches("{/*")
                .trim_start_matches("/*")
                .trim_start_matches("//")
                .trim_end_matches("-->")
                .trim_end_matches("*/}")
                .trim_end_matches("*/")
                .trim();
            let lower = inner.to_ascii_lowercase();
            let rest = if let Some(r) = lower.strip_prefix("heav3ns-disable") {
                &inner[inner.len() - r.len()..]
            } else if let Some(r) = lower.strip_prefix("impeccable-disable") {
                &inner[inner.len() - r.len()..]
            } else {
                continue;
            };
            let rest_lower = rest.to_ascii_lowercase();
            let (kind, after_kind) = if let Some(r) = rest_lower.strip_prefix("-next-line") {
                ("next-line", &rest[rest.len() - r.len()..])
            } else if let Some(r) = rest_lower.strip_prefix("-line") {
                ("line", &rest[rest.len() - r.len()..])
            } else if rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || c == ':') {
                ("file", rest)
            } else {
                continue;
            };
            let after_kind = after_kind.trim();
            let (rules_part, reason) = match after_kind.split_once(':') {
                Some((rp, rsn)) => (rp.trim(), rsn.trim().to_string()),
                None => (after_kind, String::new()),
            };
            let rules = if rules_part.is_empty() || rules_part == "*" {
                None
            } else {
                let parsed: BTreeSet<String> = rules_part
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/')))
                    .collect();
                if parsed.is_empty() { None } else { Some(parsed) }
            };
            let line_num = idx + 1;
            let target_line = match kind {
                "line" => Some(line_num),
                "next-line" => Some(line_num + 1),
                _ => None,
            };
            out.push(IgnoreDirective {
                kind: kind.to_string(),
                line: line_num,
                target_line,
                rules,
                reason,
                used: false,
            });
        }
    }
    out
}

/// Extracts `--custom-property: value;` declarations from CSS/style text into a normalized map
/// (`--name` -> trimmed value), enabling zero-Chrome static `var(--*)` cascade resolution.
pub fn extract_css_custom_properties(content: &str, out: &mut BTreeMap<String, String>) {
    for line in content.lines() {
        let mut rest = line;
        while let Some(idx) = rest.find("--") {
            let after = &rest[idx..];
            let Some(colon) = after.find(':') else { break };
            let name = after[..colon].trim();
            if name.starts_with("--")
                && name.len() >= 3
                && name.len() <= 64
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                let val_tail = &after[colon + 1..];
                let end = val_tail.find([';', '}']).unwrap_or(val_tail.len());
                let val = val_tail[..end].trim();
                if !val.is_empty() && val.len() <= 96 && out.len() < 512 {
                    out.insert(name.to_ascii_lowercase(), val.to_string());
                }
                rest = &val_tail[end..];
            } else {
                rest = &after[2..];
            }
        }
    }
}

/// Statically resolves a CSS color token or `var(--name[, fallback])` expression (up to depth 4,
/// cycle-safe) into a concrete `RgbColor` without needing a browser/CDP runtime.
pub fn resolve_css_color_value(
    raw: &str,
    vars: &BTreeMap<String, String>,
) -> Option<(crate::plumbing::heav3ns_pass_color::RgbColor, String)> {
    let mut current = raw.trim().trim_end_matches(';').trim().to_string();
    for _ in 0..4 {
        if let Some(c) = parse_css_color(&current) {
            return Some((c, current));
        }
        let lower = current.to_ascii_lowercase();
        let inner = lower.strip_prefix("var(").and_then(|s| s.strip_suffix(')'))?;
        let (var_name, fallback) = match inner.split_once(',') {
            Some((n, fb)) => (n.trim(), Some(fb.trim())),
            None => (inner.trim(), None),
        };
        if let Some(resolved) = vars.get(var_name) {
            current = resolved.clone();
        } else if let Some(fb) = fallback {
            current = fb.to_string();
        } else {
            return None;
        }
    }
    parse_css_color(&current).map(|c| (c, current))
}
