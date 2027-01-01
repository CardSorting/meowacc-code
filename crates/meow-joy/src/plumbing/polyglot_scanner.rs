// [LAYER: PLUMBING]
//! Single-pass zero-copy polyglot analyzer for Rust, Go, Python, Java, C/C++, Shell, Markdown,
//! and graceful fallback for syntactically broken JS/TS files.

use crate::plumbing::code_types::{
    BarrelReExportEntry, BypassInfo, CodeMetrics, FileAnalysis, FileRotFacts, ParsedExport,
    ParsedImport,
};
use crate::plumbing::comment_styles::extract_header_tag;
use crate::plumbing::polyglot_arch_extractor::extract_polyglot_arch_facts;
use crate::plumbing::rot_healer::{
    blake3_hex, detect_commented_out_code, detect_unreachable_branches_and_tails,
};

pub fn extract_bypass_directives(content: &str) -> BypassInfo {
    let mut info = BypassInfo::default();
    if !content.contains("@joyzoning-") {
        return info;
    }
    let tag = "@joyzoning-bypass";
    let ignore_tag = "@joyzoning-ignore";
    for line in content.lines() {
        let t = line.trim();
        if !(t.starts_with("//")
            || t.starts_with("/*")
            || t.starts_with('*')
            || t.starts_with('#')
            || t.starts_with("<!--"))
        {
            continue;
        }
        if t.contains(tag) {
            info.has_file_bypass = true;
            if !info.ignored_rules.iter().any(|r| r == "ALL") {
                info.ignored_rules.push("ALL".to_string());
            }
        }
        if let Some(pos) = t.find(ignore_tag) {
            let rest = &t[pos + ignore_tag.len()..];
            for token in rest.split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
                if (token.starts_with("SPI-") || token.starts_with("RTG-"))
                    && !info.ignored_rules.iter().any(|r| r == token)
                {
                    info.ignored_rules.push(token.to_string());
                }
            }
        }
    }
    info
}

pub fn analyze_polyglot_file(
    relative_path: &str,
    extension: &str,
    content: &str,
    content_hash: Option<String>,
) -> FileAnalysis {
    let hash = content_hash.unwrap_or_else(|| blake3_hex(content.as_bytes()));
    let (raw_header_tag, declared_zone) = extract_header_tag(content);
    let bypass = extract_bypass_directives(content);

    let mut imports = Vec::new();
    let mut exports = Vec::new();
    let mut rot = FileRotFacts::default();
    let mut metrics = CodeMetrics::default();

    let mut brace_depth: usize = 0;
    let mut io_signals: usize = 0;
    let mut logic_signals: usize = 0;
    let mut cyclomatic: usize = 1;
    let mut cognitive: usize = 0;
    let mut code_lines: usize = 0;
    let mut class_count: usize = 0;

    let is_rust = extension == ".rs";
    let is_python = extension == ".py";
    let is_go = extension == ".go";
    let is_swift = extension == ".swift";
    let is_js_like = matches!(
        extension,
        ".ts" | ".tsx" | ".mts" | ".cts" | ".js" | ".jsx" | ".mjs" | ".cjs"
    );

    let mut in_block_comment = false;
    let mut in_go_import_block = false;
    let mut rust_cfg_test_pending = false;
    let mut rust_test_block_depth: usize = 0;
    let mut rust_use_buf: Option<(usize, bool, String)> = None;

    for (idx, line) in content.lines().enumerate() {
        let line_no = idx + 1;
        metrics.line_count = line_no;
        let trimmed = line.trim();

        if trimmed.is_empty() {
            continue;
        }
        if in_block_comment {
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("/*") {
            if !trimmed.contains("*/") {
                in_block_comment = true;
            }
            continue;
        }
        if trimmed.starts_with("//") || trimmed.starts_with('#') && !is_rust {
            continue;
        }

        if is_rust && rust_test_block_depth > 0 {
            let opens = trimmed.bytes().filter(|&b| b == b'{').count();
            let closes = trimmed.bytes().filter(|&b| b == b'}').count();
            rust_test_block_depth = rust_test_block_depth
                .saturating_add(opens)
                .saturating_sub(closes);
            continue;
        }
        if is_rust && trimmed.starts_with("#[cfg(test)]") {
            rust_cfg_test_pending = true;
            continue;
        }
        if is_rust && rust_cfg_test_pending {
            // Another attribute stacking on top of #[cfg(test)]
            if trimmed.starts_with("#[") {
                continue;
            }
            rust_cfg_test_pending = false;
            let opens = trimmed.bytes().filter(|&b| b == b'{').count();
            let closes = trimmed.bytes().filter(|&b| b == b'}').count();
            if opens > closes {
                rust_test_block_depth = opens - closes;
            }
            // Skip this single #[cfg(test)] item (`pub mod foo_tests;` or `mod tests { ... }`)
            continue;
        }

        code_lines += 1;

        // Track I/O and logic density signals in a single pass
        if contains_io_signal(trimmed) {
            io_signals += 1;
        }
        if contains_logic_signal(trimmed) {
            logic_signals += 1;
            cyclomatic += 1;
            cognitive += 1 + brace_depth.min(6);
        }

        // Language-specific single-pass import/export extraction
        if is_rust {
            extract_rust_line(
                trimmed,
                line_no,
                &mut rust_use_buf,
                &mut imports,
                &mut exports,
                &mut rot,
                &mut class_count,
            );
            if brace_depth == 0
                && (trimmed.starts_with("static mut ") || trimmed.starts_with("pub static mut "))
            {
                metrics
                    .mutable_top_level_bindings
                    .push((trimmed.to_string(), line_no));
            }
        } else if is_python {
            extract_python_line(
                trimmed,
                line_no,
                &mut imports,
                &mut exports,
                &mut class_count,
            );
        } else if is_go {
            extract_go_line(
                trimmed,
                line_no,
                &mut in_go_import_block,
                &mut imports,
                &mut exports,
                &mut class_count,
            );
        } else if is_swift {
            extract_swift_line(
                trimmed,
                line_no,
                &mut imports,
                &mut exports,
                &mut class_count,
            );
        } else if is_js_like {
            extract_js_fallback_line(
                trimmed,
                line_no,
                &mut imports,
                &mut exports,
                &mut class_count,
            );
        } else if matches!(extension, ".java" | ".c" | ".cpp" | ".h" | ".hpp") {
            if let Some(spec) = trimmed
                .strip_prefix("import ")
                .and_then(|s| s.strip_suffix(';'))
            {
                imports.push(ParsedImport {
                    specifier: spec.trim().to_string(),
                    line: line_no,
                    is_type_only: false,
                    is_reexport: false,
                    is_mod_decl: false,
                });
            } else if let Some(rest) = trimmed.strip_prefix("#include ") {
                let spec = rest
                    .trim()
                    .trim_matches(|c| c == '"' || c == '<' || c == '>');
                if !spec.is_empty() {
                    imports.push(ParsedImport {
                        specifier: spec.to_string(),
                        line: line_no,
                        is_type_only: false,
                        is_reexport: false,
                        is_mod_decl: false,
                    });
                }
            }
        }

        let opens = trimmed.bytes().filter(|&b| b == b'{').count();
        let closes = trimmed.bytes().filter(|&b| b == b'}').count();
        brace_depth = brace_depth.saturating_add(opens).saturating_sub(closes);
    }

    // Commented-out code & unreachable branch checks for code files
    if !matches!(extension, ".md" | ".json" | ".yaml" | ".yml" | ".toml") {
        rot.legacy_sediment
            .extend(detect_commented_out_code(content));
        rot.legacy_sediment
            .extend(detect_unreachable_branches_and_tails(content));
    }

    let denom = code_lines.max(1) as f64;
    let io_entropy = (io_signals as f64 / denom).min(1.0);
    let logic_density = (logic_signals as f64 / denom).min(1.0);
    let halstead_vol = (code_lines as f64 * 4.5).max(1.0) * (denom.ln() + 1.0);
    let mi = (171.0
        - 5.2 * halstead_vol.max(1.0).ln()
        - 0.23 * cyclomatic as f64
        - 16.2 * (code_lines.max(1) as f64).ln())
        * (100.0 / 171.0);

    metrics.code_lines = code_lines;
    metrics.io_signals = io_signals;
    metrics.logic_signals = logic_signals;
    metrics.io_entropy = io_entropy;
    metrics.logic_density = logic_density;
    metrics.cyclomatic_complexity = cyclomatic;
    metrics.cognitive_complexity = cognitive;
    metrics.halstead_volume = halstead_vol;
    metrics.maintainability_index = mi.clamp(0.0, 100.0);
    metrics.class_count = class_count;

    let arch = extract_polyglot_arch_facts(relative_path, extension, content, is_js_like);

    FileAnalysis {
        relative_path: relative_path.to_string(),
        extension: extension.to_string(),
        content_hash: hash,
        byte_len: content.len(),
        raw_header_tag,
        declared_zone,
        bypass,
        imports,
        exports,
        metrics,
        rot,
        arch,
        parser_engine: "polyglot".to_string(),
    }
}

fn extract_rust_line(
    trimmed: &str,
    line_no: usize,
    rust_use_buf: &mut Option<(usize, bool, String)>,
    imports: &mut Vec<ParsedImport>,
    exports: &mut Vec<ParsedExport>,
    rot: &mut FileRotFacts,
    class_count: &mut usize,
) {
    // Strip trailing `//` comment on the line before parsing use/mod items
    let code = trimmed.split("//").next().unwrap_or(trimmed).trim();
    if let Some((start_line, is_pub_use, mut acc)) = rust_use_buf.take() {
        acc.push(' ');
        acc.push_str(code);
        if code.contains(';') {
            let body = acc.split(';').next().unwrap_or(&acc).trim();
            emit_rust_use_tree(body, start_line, is_pub_use, imports, rot);
        } else if acc.len() < 4096 {
            *rust_use_buf = Some((start_line, is_pub_use, acc));
        }
        return;
    }

    let is_pub_use = code.starts_with("pub use ")
        || code.starts_with("pub(crate) use ")
        || code.starts_with("pub(super) use ");
    let use_rest = code
        .strip_prefix("pub use ")
        .or_else(|| code.strip_prefix("pub(crate) use "))
        .or_else(|| code.strip_prefix("pub(super) use "))
        .or_else(|| code.strip_prefix("use "));

    if let Some(rest) = use_rest {
        if rest.contains(';') {
            let body = rest.split(';').next().unwrap_or(rest).trim();
            emit_rust_use_tree(body, line_no, is_pub_use, imports, rot);
        } else {
            *rust_use_buf = Some((line_no, is_pub_use, rest.trim().to_string()));
        }
    } else if let Some(rest) = code
        .strip_prefix("pub(crate) mod ")
        .or_else(|| code.strip_prefix("pub(super) mod "))
        .or_else(|| code.strip_prefix("pub mod "))
        .or_else(|| code.strip_prefix("mod "))
    {
        let mod_name = rest.trim().trim_end_matches(';').trim();
        if !mod_name.is_empty() && !mod_name.contains('{') && !mod_name.contains(' ') {
            imports.push(ParsedImport {
                specifier: format!("self::{mod_name}"),
                line: line_no,
                is_type_only: false,
                is_reexport: code.starts_with("pub "),
                is_mod_decl: true,
            });
        }
    }

    for (prefix, kind, is_type) in [
        ("pub struct ", "struct", true),
        ("pub enum ", "enum", true),
        ("pub trait ", "trait", true),
        ("pub fn ", "function", false),
        ("pub async fn ", "function", false),
        ("pub const ", "const", false),
    ] {
        if let Some(rest) = code.strip_prefix(prefix) {
            let name = extract_ident(rest);
            if !name.is_empty() {
                exports.push(ParsedExport {
                    name: name.to_string(),
                    line: line_no,
                    kind: kind.to_string(),
                });
                if is_type {
                    *class_count += 1;
                }
            }
        }
    }
}

fn emit_rust_use_tree(
    body: &str,
    line_no: usize,
    is_pub_use: bool,
    imports: &mut Vec<ParsedImport>,
    rot: &mut FileRotFacts,
) {
    let mut specs = Vec::new();
    expand_rust_use_tree("", body.trim(), &mut specs);
    for spec in specs {
        let clean = spec.split(" as ").next().unwrap_or(&spec).trim();
        if clean.is_empty() {
            continue;
        }
        let is_star = clean.ends_with("::*");
        let normalized = clean.trim_end_matches("::*").trim_end_matches("::").trim();
        if normalized.is_empty() {
            continue;
        }
        imports.push(ParsedImport {
            specifier: normalized.to_string(),
            line: line_no,
            is_type_only: false,
            is_reexport: is_pub_use,
            is_mod_decl: false,
        });
        if is_pub_use {
            let sym = normalized.rsplit("::").next().unwrap_or(normalized);
            rot.re_exports.push(BarrelReExportEntry {
                local_name: sym.to_string(),
                exported_name: sym.to_string(),
                specifier: normalized.to_string(),
                line: line_no,
                is_star,
            });
        }
    }
}

fn expand_rust_use_tree(prefix: &str, expr: &str, out: &mut Vec<String>) {
    let t = expr.trim();
    if t.is_empty() {
        return;
    }
    if let Some(open) = t.find('{') {
        if let Some(close) = t.rfind('}') {
            let head = t[..open].trim().trim_end_matches("::").trim();
            let combined_prefix = match (prefix.is_empty(), head.is_empty()) {
                (true, _) => head.to_string(),
                (false, true) => prefix.to_string(),
                (false, false) => format!("{prefix}::{head}"),
            };
            let inner = &t[open + 1..close];
            for item in split_top_level_commas(inner) {
                expand_rust_use_tree(&combined_prefix, item, out);
            }
            return;
        }
    }
    let full = if t == "self" {
        prefix.to_string()
    } else if prefix.is_empty() {
        t.to_string()
    } else {
        format!("{prefix}::{t}")
    };
    if !full.is_empty() {
        out.push(full);
    }
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&s[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        parts.push(&s[start..]);
    }
    parts
}

fn extract_python_line(
    trimmed: &str,
    line_no: usize,
    imports: &mut Vec<ParsedImport>,
    exports: &mut Vec<ParsedExport>,
    class_count: &mut usize,
) {
    if let Some(rest) = trimmed.strip_prefix("from ") {
        if let Some(idx) = rest.find(" import ") {
            let spec = rest[..idx].trim();
            if !spec.is_empty() {
                imports.push(ParsedImport {
                    specifier: spec.to_string(),
                    line: line_no,
                    is_type_only: false,
                    is_reexport: false,
                    is_mod_decl: false,
                });
            }
        }
    } else if let Some(rest) = trimmed.strip_prefix("import ") {
        for part in rest.split(',') {
            let spec = part.split_whitespace().next().unwrap_or("");
            if !spec.is_empty() {
                imports.push(ParsedImport {
                    specifier: spec.to_string(),
                    line: line_no,
                    is_type_only: false,
                    is_reexport: false,
                    is_mod_decl: false,
                });
            }
        }
    } else if let Some(rest) = trimmed.strip_prefix("class ") {
        let name = extract_ident(rest);
        if !name.is_empty() {
            *class_count += 1;
            if !name.starts_with('_') {
                exports.push(ParsedExport {
                    name: name.to_string(),
                    line: line_no,
                    kind: "class".to_string(),
                });
            }
        }
    } else if let Some(rest) = trimmed
        .strip_prefix("def ")
        .or_else(|| trimmed.strip_prefix("async def "))
    {
        let name = extract_ident(rest);
        if !name.is_empty() && !name.starts_with('_') {
            exports.push(ParsedExport {
                name: name.to_string(),
                line: line_no,
                kind: "function".to_string(),
            });
        }
    }
}

fn extract_go_line(
    trimmed: &str,
    line_no: usize,
    in_block: &mut bool,
    imports: &mut Vec<ParsedImport>,
    exports: &mut Vec<ParsedExport>,
    class_count: &mut usize,
) {
    if trimmed == "import (" {
        *in_block = true;
        return;
    }
    if *in_block {
        if trimmed == ")" {
            *in_block = false;
            return;
        }
        if let Some(spec) = extract_quoted_string(trimmed) {
            imports.push(ParsedImport {
                specifier: spec,
                line: line_no,
                is_type_only: false,
                is_reexport: false,
                is_mod_decl: false,
            });
        }
        return;
    }
    if trimmed.starts_with("import ") {
        if let Some(spec) = extract_quoted_string(trimmed) {
            imports.push(ParsedImport {
                specifier: spec,
                line: line_no,
                is_type_only: false,
                is_reexport: false,
                is_mod_decl: false,
            });
        }
    } else if let Some(rest) = trimmed.strip_prefix("type ") {
        let name = extract_ident(rest);
        if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            *class_count += 1;
            exports.push(ParsedExport {
                name: name.to_string(),
                line: line_no,
                kind: "type".to_string(),
            });
        }
    } else if let Some(rest) = trimmed.strip_prefix("func ") {
        let name = extract_ident(rest);
        if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            exports.push(ParsedExport {
                name: name.to_string(),
                line: line_no,
                kind: "function".to_string(),
            });
        }
    }
}

fn extract_swift_line(
    trimmed: &str,
    line_no: usize,
    imports: &mut Vec<ParsedImport>,
    exports: &mut Vec<ParsedExport>,
    class_count: &mut usize,
) {
    if let Some(rest) = trimmed.strip_prefix("import ") {
        let spec = rest.split_whitespace().next().unwrap_or("");
        if !spec.is_empty() {
            imports.push(ParsedImport {
                specifier: spec.to_string(),
                line: line_no,
                is_type_only: false,
                is_reexport: false,
                is_mod_decl: false,
            });
        }
    }
    for kw in [
        "final class ",
        "public class ",
        "class ",
        "public struct ",
        "struct ",
        "public enum ",
        "enum ",
        "protocol ",
    ] {
        if let Some(rest) = trimmed.strip_prefix(kw) {
            let name = extract_ident(rest);
            if !name.is_empty() {
                *class_count += 1;
                exports.push(ParsedExport {
                    name: name.to_string(),
                    line: line_no,
                    kind: "type".to_string(),
                });
            }
            break;
        }
    }
}

fn extract_js_fallback_line(
    trimmed: &str,
    line_no: usize,
    imports: &mut Vec<ParsedImport>,
    exports: &mut Vec<ParsedExport>,
    class_count: &mut usize,
) {
    if (trimmed.starts_with("import ") || trimmed.starts_with("export "))
        && trimmed.contains(" from ")
    {
        if let Some(spec) = extract_quoted_string(trimmed.rsplit(" from ").next().unwrap_or("")) {
            imports.push(ParsedImport {
                specifier: spec,
                line: line_no,
                is_type_only: trimmed.starts_with("import type "),
                is_reexport: trimmed.starts_with("export "),
                is_mod_decl: false,
            });
        }
    }
    if trimmed.starts_with("export class ") || trimmed.starts_with("class ") {
        *class_count += 1;
    }
    if let Some(rest) = trimmed
        .strip_prefix("export function ")
        .or_else(|| trimmed.strip_prefix("export async function "))
        .or_else(|| trimmed.strip_prefix("export class "))
        .or_else(|| trimmed.strip_prefix("export const "))
    {
        let name = extract_ident(rest);
        if !name.is_empty() {
            exports.push(ParsedExport {
                name: name.to_string(),
                line: line_no,
                kind: "export".to_string(),
            });
        }
    }
}

fn extract_ident(s: &str) -> &str {
    let end = s
        .bytes()
        .take_while(|&b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
        .count();
    &s[..end]
}

fn extract_quoted_string(s: &str) -> Option<String> {
    let quote = if s.contains('"') {
        '"'
    } else if s.contains('\'') {
        '\''
    } else {
        return None;
    };
    let start = s.find(quote)? + 1;
    let end = s[start..].find(quote)?;
    Some(s[start..start + end].to_string())
}

fn contains_io_signal(line: &str) -> bool {
    const NEEDLES: &[&str] = &[
        "std::fs",
        "std::net",
        "std::process",
        "fs.read",
        "fs.write",
        "fsPromises",
        "fetch(",
        "axios.",
        "http.",
        "https.",
        "child_process",
        "File::open",
        "File::create",
        "TcpStream",
        "Command::new",
    ];
    NEEDLES.iter().any(|n| line.contains(n))
}

fn contains_logic_signal(line: &str) -> bool {
    line.starts_with("if ")
        || line.starts_with("if(")
        || line.starts_with("else if")
        || line.starts_with("for ")
        || line.starts_with("for(")
        || line.starts_with("while ")
        || line.starts_with("while(")
        || line.starts_with("match ")
        || line.starts_with("switch ")
        || line.starts_with("case ")
        || line.contains(" && ")
        || line.contains(" || ")
}
