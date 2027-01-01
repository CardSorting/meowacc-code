// [LAYER: PLUMBING]
//! Polyglot `[LAYER: <ZONE>]` header extraction, zone name normalization, and header stamping.

const HEADER_SCAN_LIMIT: usize = 10_000;

pub fn normalize_zone_name(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "domain" => Some("domain"),
        "core" => Some("core"),
        "infrastructure" | "infra" | "adapters" | "adapter" => Some("infrastructure"),
        "plumbing" | "utils" | "util" | "shared" => Some("plumbing"),
        "ui" | "cli" | "view" | "views" | "frontend" => Some("ui"),
        _ => None,
    }
}

fn strip_comment_header_prefix(trimmed: &str) -> Option<&str> {
    if trimmed.starts_with("#!") {
        return None;
    }
    let rest = if let Some(s) = trimmed.strip_prefix("///") {
        s
    } else if let Some(s) = trimmed.strip_prefix("//!") {
        s
    } else if let Some(s) = trimmed.strip_prefix("//") {
        s
    } else if let Some(s) = trimmed.strip_prefix("/**") {
        s
    } else if let Some(s) = trimmed.strip_prefix("/*") {
        s
    } else if let Some(s) = trimmed.strip_prefix("<!--") {
        s
    } else if let Some(s) = trimmed.strip_prefix("--") {
        s
    } else if let Some(s) = trimmed.strip_prefix('*') {
        s
    } else if let Some(s) = trimmed.strip_prefix('#') {
        s
    } else {
        return None;
    };
    Some(rest.trim_start())
}

fn extract_anchored_layer_tag(trimmed: &str) -> Option<&str> {
    let body = strip_comment_header_prefix(trimmed)?;
    let after = body.strip_prefix("[LAYER:")?;
    let close_rel = after.find(']')?;
    Some(after[..close_rel].trim())
}

pub fn extract_header_tag(content: &str) -> (Option<String>, Option<String>) {
    let limit = content.len().min(HEADER_SCAN_LIMIT);
    let mut end = limit;
    while end > 0 && !content.is_char_boundary(end) {
        end -= 1;
    }
    let slice = &content[..end];
    for line in slice.lines() {
        let trimmed = line.trim();
        if let Some(raw_zone) = extract_anchored_layer_tag(trimmed) {
            let normalized = normalize_zone_name(raw_zone).map(|s| s.to_string());
            return (Some(raw_zone.to_string()), normalized);
        }
    }
    (None, None)
}

pub fn format_header_comment(extension: &str, zone: &str) -> String {
    let upper = zone.to_ascii_uppercase();
    match extension {
        ".ts" | ".tsx" | ".mts" | ".cts" | ".js" | ".jsx" | ".mjs" | ".cjs" | ".java" => {
            format!("/** [LAYER: {upper}] */")
        }
        ".rs" | ".go" | ".c" | ".cpp" | ".cc" | ".h" | ".hpp" | ".proto" | ".cs" | ".swift" => {
            format!("// [LAYER: {upper}]")
        }
        ".py" | ".sh" | ".bash" | ".zsh" | ".rb" | ".yaml" | ".yml" | ".toml" => {
            format!("# [LAYER: {upper}]")
        }
        ".sql" | ".lua" | ".hs" => format!("-- [LAYER: {upper}]"),
        ".md" | ".html" | ".htm" | ".vue" | ".svelte" | ".xml" => {
            format!("<!-- [LAYER: {upper}] -->")
        }
        _ => format!("// [LAYER: {upper}]"),
    }
}

/// Inserts or replaces the `[LAYER: <ZONE>]` header tag while preserving shebangs, YAML frontmatter, and line endings.
pub fn stamp_header_tag(content: &str, extension: &str, target_zone: &str) -> (String, bool) {
    let desired = format_header_comment(extension, target_zone);
    let (_, existing_norm) = extract_header_tag(content);
    if existing_norm.as_deref() == Some(target_zone) {
        return (content.to_string(), false);
    }

    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    // Replace an existing comment `[LAYER: ...]` line within the header scan limit (never executable code!)
    let mut replaced = false;
    let mut scanned_bytes = 0usize;
    let mut out_lines: Vec<String> = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if !replaced
            && scanned_bytes < HEADER_SCAN_LIMIT
            && extract_anchored_layer_tag(trimmed).is_some()
        {
            out_lines.push(desired.clone());
            replaced = true;
        } else {
            out_lines.push(line.to_string());
        }
        scanned_bytes += line.len() + eol.len();
    }
    if replaced {
        let mut joined = out_lines.join(eol);
        if content.ends_with('\n') {
            joined.push_str(eol);
        }
        return (joined, true);
    }

    // Otherwise prepend after shebang or YAML frontmatter
    if content.starts_with("#!") {
        if let Some(nl) = content.find('\n') {
            let shebang = &content[..=nl];
            let rest = &content[nl + 1..];
            return (format!("{shebang}{desired}{eol}{rest}"), true);
        }
        return (format!("{content}{eol}{desired}{eol}"), true);
    }
    if content.starts_with("---\n") || content.starts_with("---\r\n") {
        let first_nl = content.find('\n').unwrap_or(3) + 1;
        let rest = &content[first_nl..];
        if let Some(end_fm) = rest.find("\n---") {
            let after_marker = first_nl + end_fm + 4;
            if let Some(nl) = content[after_marker..].find('\n') {
                let split_at = after_marker + nl + 1;
                return (
                    format!(
                        "{}{desired}{eol}{}",
                        &content[..split_at],
                        &content[split_at..]
                    ),
                    true,
                );
            }
            return (format!("{content}{eol}{desired}{eol}"), true);
        }
    }

    (format!("{desired}{eol}{content}"), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_stamps_headers() {
        let src = "#!/usr/bin/env node\nconsole.log(1);\n";
        let (stamped, changed) = stamp_header_tag(src, ".mjs", "ui");
        assert!(changed);
        assert!(stamped.starts_with("#!/usr/bin/env node\n/** [LAYER: UI] */\n"));
        assert_eq!(extract_header_tag(&stamped).1.as_deref(), Some("ui"));
    }
}
