// [LAYER: PLUMBING]
//! Pure zero-dependency parser for `.heav3ns-shield.toml` / `heav3ns-shield.json` project
//! configuration supporting scan profiles, custom exclusions, rule disables, and ground-truth
//! spec path globs (0% I/O, zero unsafe).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawShieldConfig {
    pub profile: Option<String>,
    pub include_tests: Option<bool>,
    pub check_architectural_invariants: Option<bool>,
    pub fail_on: Option<String>,
    pub max_file_bytes: Option<usize>,
    #[serde(default)]
    pub exclude_paths: Vec<String>,
    #[serde(default)]
    pub disabled_rules: Vec<String>,
    #[serde(default)]
    pub ground_truth_paths: Vec<String>,
}

pub const DEFAULT_TOML_TEMPLATE: &str = r#"# HEAV3NS-SHIELD v0.1.0 Project Configuration
# Supported profiles: "full" | "runtime" | "workspace" | "library" | "minimal"
profile = "full"
include_tests = false
check_architectural_invariants = true
fail_on = "high"
max_file_bytes = 2097152

exclude_paths = [
  "target",
  "node_modules",
  ".git",
  "dist",
  "build",
  "crates/heav3ns-shield",
  "crates/meow-joy",
]

# Rule IDs to skip only when structurally inapplicable:
disabled_rules = []

# Authoritative specification / job-sheet files used as ground-truth anchors:
ground_truth_paths = [
  "AGENTS.md",
  "spec/",
  "docs/CONSTITUTION.md",
]
"#;

/// Parses either JSON (`heav3ns-shield.json`) or a bounded TOML subset (`.heav3ns-shield.toml`).
pub fn parse_shield_config(raw: &str, is_json: bool) -> Result<RawShieldConfig, String> {
    if is_json || raw.trim_start().starts_with('{') {
        return serde_json::from_str(raw)
            .map_err(|e| format!("invalid JSON heav3ns-shield config: {e}"));
    }
    parse_toml_subset(raw)
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_quote = false;
    let mut escape = false;
    for (i, ch) in line.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        if ch == '\\' && in_quote {
            escape = true;
            continue;
        }
        if ch == '"' {
            in_quote = !in_quote;
        } else if ch == '#' && !in_quote {
            return &line[..i];
        }
    }
    line
}

fn unquote_str(v: &str) -> Result<String, String> {
    let t = v.trim();
    if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 {
        Ok(t[1..t.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\"))
    } else if t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2 {
        Ok(t[1..t.len() - 1].to_string())
    } else {
        Err(format!("expected quoted string, got '{t}'"))
    }
}

fn parse_str_array(raw: &str) -> Result<Vec<String>, String> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| format!("expected array [...], got '{trimmed}'"))?;
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    let mut escape = false;
    for ch in inner.chars() {
        if escape {
            cur.push(ch);
            escape = false;
            continue;
        }
        if let Some(q) = in_quote {
            if ch == '\\' && q == '"' {
                escape = true;
            }
            cur.push(ch);
            if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
            cur.push(ch);
        } else if ch == ',' {
            let item = cur.trim();
            if !item.is_empty() {
                out.push(unquote_str(item)?);
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    let tail = cur.trim();
    if !tail.is_empty() {
        out.push(unquote_str(tail)?);
    }
    Ok(out)
}

fn parse_toml_subset(raw: &str) -> Result<RawShieldConfig, String> {
    let mut cfg = RawShieldConfig::default();
    let lines: Vec<&str> = raw.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let cleaned = strip_toml_comment(lines[i]).trim();
        i += 1;
        if cleaned.is_empty() || cleaned.starts_with('[') {
            continue;
        }
        let Some((k_raw, v_start)) = cleaned.split_once('=') else {
            return Err(format!("invalid config line {i}: '{cleaned}'"));
        };
        let key = k_raw.trim();
        let mut val = v_start.trim().to_string();
        if val.starts_with('[') && !val.ends_with(']') {
            while i < lines.len() {
                let next_c = strip_toml_comment(lines[i]).trim();
                i += 1;
                val.push(' ');
                val.push_str(next_c);
                if next_c.ends_with(']') {
                    break;
                }
            }
        }
        match key {
            "profile" => cfg.profile = Some(unquote_str(&val)?),
            "include_tests" => {
                cfg.include_tests = Some(
                    val.parse::<bool>()
                        .map_err(|_| format!("invalid bool for include_tests: '{val}'"))?,
                );
            }
            "check_architectural_invariants" => {
                cfg.check_architectural_invariants = Some(val.parse::<bool>().map_err(|_| {
                    format!("invalid bool for check_architectural_invariants: '{val}'")
                })?);
            }
            "fail_on" => cfg.fail_on = Some(unquote_str(&val)?),
            "max_file_bytes" => {
                cfg.max_file_bytes = Some(
                    val.replace('_', "")
                        .parse::<usize>()
                        .map_err(|_| format!("invalid integer for max_file_bytes: '{val}'"))?,
                );
            }
            "exclude_paths" => cfg.exclude_paths = parse_str_array(&val)?,
            "disabled_rules" => {
                cfg.disabled_rules = parse_str_array(&val)?
                    .into_iter()
                    .map(|r| r.trim().to_ascii_uppercase())
                    .collect();
            }
            "ground_truth_paths" => cfg.ground_truth_paths = parse_str_array(&val)?,
            _ => {}
        }
    }
    Ok(cfg)
}
