// [LAYER: PLUMBING]
//! Pure surgical Repo Rot utilities: unused-import pruning, commented-code tomb detection,
//! unreachable branch/tail detection, and normalized AST clone hashing (`blake3`).

use crate::plumbing::code_types::{LegacySedimentFinding, UnusedImportFinding};
use std::collections::{HashMap, HashSet};

/// Computes a fast, collision-resistant `blake3` hex digest for arbitrary bytes.
pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

#[inline]
fn is_clone_norm_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "if" | "else"
            | "for"
            | "while"
            | "do"
            | "switch"
            | "case"
            | "default"
            | "return"
            | "throw"
            | "try"
            | "catch"
            | "finally"
            | "const"
            | "let"
            | "var"
            | "function"
            | "async"
            | "await"
            | "new"
            | "class"
            | "extends"
            | "super"
            | "this"
            | "typeof"
            | "instanceof"
            | "in"
            | "of"
            | "break"
            | "continue"
            | "fn"
            | "match"
            | "loop"
            | "pub"
            | "mut"
            | "struct"
            | "enum"
            | "impl"
            | "def"
            | "elif"
            | "except"
            | "pass"
            | "true"
            | "false"
            | "null"
            | "undefined"
            | "None"
            | "Some"
            | "Ok"
            | "Err"
    )
}

/// Computes a normalized clone hash from a sequence of raw source text representing a function body.
/// Streams normalized tokens directly into a stack-allocated `blake3::Hasher` with compile-time
/// keyword matching (zero intermediate `HashSet` or `String` heap allocations per function).
pub fn compute_normalized_clone_hash(body: &str, min_tokens: usize) -> Option<(usize, String)> {
    let bytes = body.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut hasher = blake3::Hasher::new();
    let mut token_count = 0usize;

    while i < len {
        let b = bytes[i];
        // Skip whitespace
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        // String / template literals -> $S
        if b == b'"' || b == b'\'' || b == b'`' {
            let quote = b;
            i += 1;
            while i < len && bytes[i] != quote {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            i = (i + 1).min(len);
            hasher.update(b"$S ");
            token_count += 1;
            continue;
        }
        // Numbers -> $N
        if b.is_ascii_digit() {
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            hasher.update(b"$N ");
            token_count += 1;
            continue;
        }
        // Identifiers / keywords
        if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
            let start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
            {
                i += 1;
            }
            let ident = &body[start..i];
            if is_clone_norm_keyword(ident) {
                hasher.update(ident.as_bytes());
            } else {
                hasher.update(b"$I");
            }
            hasher.update(b" ");
            token_count += 1;
            continue;
        }
        // Punctuation / operators
        hasher.update(&[b]);
        token_count += 1;
        i += 1;
    }

    if token_count < min_tokens {
        return None;
    }
    let hex = hasher.finalize().to_hex();
    Some((token_count, hex.as_str()[..16].to_string()))
}

/// Detects blocks of >= 4 consecutive lines of commented-out executable code (template-literal safe).
pub fn detect_commented_out_code(content: &str) -> Vec<LegacySedimentFinding> {
    let mut findings = Vec::new();
    let mut in_template = false;
    let mut run_start = 0usize;
    let mut run_code_lines = 0usize;

    for (idx, line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim();

        // Track backtick template literals (ignoring escaped backticks)
        let mut backticks = 0usize;
        let bytes = line.as_bytes();
        let mut bi = 0usize;
        while bi < bytes.len() {
            if bytes[bi] == b'\\' && bi + 1 < bytes.len() {
                bi += 2;
                continue;
            }
            if bytes[bi] == b'`' {
                backticks += 1;
            }
            bi += 1;
        }

        if in_template {
            if backticks % 2 == 1 {
                in_template = false;
            }
            run_code_lines = 0;
            continue;
        }
        if backticks % 2 == 1 {
            in_template = true;
            run_code_lines = 0;
            continue;
        }

        if let Some(comment_body) = trimmed.strip_prefix("//") {
            let body = comment_body.trim();
            if is_probable_commented_code(body) {
                if run_code_lines == 0 {
                    run_start = line_no;
                }
                run_code_lines += 1;
                continue;
            }
        }

        if run_code_lines >= 4 {
            findings.push(LegacySedimentFinding {
                kind: "COMMENTED_OUT_CODE".to_string(),
                name: format!("commented_block_L{run_start}"),
                line: run_start,
                detail: format!(
                    "{run_code_lines} consecutive lines of commented-out code starting at line {run_start} (delete dead code; git preserves history)"
                ),
            });
        }
        run_code_lines = 0;
    }

    if run_code_lines >= 4 {
        findings.push(LegacySedimentFinding {
            kind: "COMMENTED_OUT_CODE".to_string(),
            name: format!("commented_block_L{run_start}"),
            line: run_start,
            detail: format!(
                "{run_code_lines} consecutive lines of commented-out code starting at line {run_start} (delete dead code; git preserves history)"
            ),
        });
    }

    findings
}

fn is_probable_commented_code(body: &str) -> bool {
    if body.is_empty()
        || body.starts_with("[LAYER:")
        || body.starts_with('!')
        || body.starts_with('/')
        || body.starts_with('@')
        || body.starts_with("http://")
        || body.starts_with("https://")
    {
        return false;
    }
    let code_starters = [
        "const ",
        "let ",
        "var ",
        "function ",
        "return ",
        "import ",
        "export ",
        "if (",
        "for (",
        "while (",
        "switch (",
        "try {",
        "catch (",
        "class ",
        "await ",
        "throw ",
        "pub fn ",
        "fn ",
    ];
    if code_starters.iter().any(|p| body.starts_with(p)) {
        return true;
    }
    let prose_starters = [
        "Note:",
        "NOTE:",
        "TODO:",
        "FIXME:",
        "HACK:",
        "XXX:",
        "See ",
        "Example:",
        "Warning:",
        "Important:",
    ];
    if prose_starters.iter().any(|p| body.starts_with(p)) {
        return false;
    }
    if (body.ends_with(';') || body.ends_with('{') || body.ends_with("});"))
        && (body.contains('(') || body.contains('='))
    {
        let pivot = body.find(['(', '=']).unwrap_or(body.len());
        let head = body[..pivot].trim();
        // Executable statements have at most 2 tokens before `(` or `=` (e.g. `foo`, `this.x`, `await bar`)
        return !head.is_empty() && head.split_whitespace().count() <= 2;
    }
    false
}

/// Detects statically unreachable `if (false)` / `while (false)` branches and return/throw tails.
pub fn detect_unreachable_branches_and_tails(content: &str) -> Vec<LegacySedimentFinding> {
    let mut findings = Vec::new();
    let lines: Vec<&str> = content.lines().collect();

    for (idx, raw) in lines.iter().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw.trim();
        if trimmed.starts_with("//") || trimmed.starts_with('*') || trimmed.starts_with('#') {
            continue;
        }
        let code_only = strip_inline_string_literals(trimmed);
        if code_only.contains("if (false)")
            || code_only.contains("if(false)")
            || code_only.contains("while (false)")
            || code_only.contains("while(false)")
        {
            findings.push(LegacySedimentFinding {
                kind: "UNREACHABLE_BRANCH".to_string(),
                name: format!("dead_branch_L{line_no}"),
                line: line_no,
                detail: "Statically unreachable `if (false)` / `while (false)` dead branch"
                    .to_string(),
            });
        }

        // Detect unreachable statements immediately after an unconditional `return`/`throw` at the same indent
        let is_terminator = (trimmed.starts_with("return ")
            || trimmed == "return;"
            || trimmed.starts_with("throw "))
            && trimmed.ends_with(';');
        if is_terminator {
            // Skip if previous non-empty line was a braceless control statement (`if (...)` / `else`)
            let indent = raw.len() - raw.trim_start().len();
            let prev_braceless = lines[..idx]
                .iter()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|prev| {
                    let pt = prev.trim();
                    let p_indent = prev.len() - prev.trim_start().len();
                    p_indent < indent
                        && (pt.starts_with("if ")
                            || pt.starts_with("if(")
                            || pt.starts_with("else")
                            || pt.starts_with("for ")
                            || pt.starts_with("while "))
                        && !pt.ends_with('{')
                        && !pt.ends_with(';')
                })
                .unwrap_or(false);

            if !prev_braceless {
                if let Some((next_offset, next_line)) =
                    lines[idx + 1..].iter().enumerate().find(|(_, l)| {
                        let t = l.trim();
                        !t.is_empty()
                            && !t.starts_with("//")
                            && !t.starts_with("/*")
                            && !t.starts_with('*')
                    })
                {
                    let nt = next_line.trim();
                    let next_indent = next_line.len() - next_line.trim_start().len();
                    if next_indent == indent
                        && !nt.starts_with('}')
                        && !nt.starts_with("case ")
                        && !nt.starts_with("default:")
                        && !nt.starts_with("else")
                        && !nt.starts_with("catch")
                        && !nt.starts_with("finally")
                    {
                        findings.push(LegacySedimentFinding {
                            kind: "UNREACHABLE_TAIL".to_string(),
                            name: format!("unreachable_after_return_L{}", line_no + 1 + next_offset),
                            line: line_no + 1 + next_offset,
                            detail: format!(
                                "Unreachable statement after unconditional terminator on line {line_no}"
                            ),
                        });
                    }
                }
            }
        }
    }

    findings
}

fn strip_inline_string_literals(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == '\\' {
                chars.next();
            } else if c == q {
                quote = None;
            }
        } else if c == '"' || c == '\'' || c == '`' {
            quote = Some(c);
            out.push(' ');
        } else if c == '/' && chars.peek() == Some(&'/') {
            break;
        } else {
            out.push(c);
        }
    }
    out
}

/// Surgically removes unused ES import bindings (`SPI-112`) from JS/TS source without corrupting comments or formatting.
/// Returns `(updated_source, removed_binding_count)`.
pub fn heal_unused_imports_in_source(
    source: &str,
    unused_imports: &[UnusedImportFinding],
) -> (String, usize) {
    if unused_imports.is_empty() {
        return (source.to_string(), 0);
    }

    // Group unused local names by their 1-based start line
    let mut by_line: HashMap<usize, HashSet<&str>> = HashMap::new();
    for item in unused_imports {
        by_line
            .entry(item.line)
            .or_default()
            .insert(item.local_name.as_str());
    }

    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let lines: Vec<&str> = source.lines().collect();
    let had_trailing_newline = source.ends_with('\n');
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut removed_count = 0usize;
    let mut i = 0usize;

    while i < lines.len() {
        let line_no = i + 1;
        if let Some(unused_set) = by_line.get(&line_no) {
            // Collect complete import statement (may span multiple lines until `from "..."` or `;`)
            let start = i;
            let mut end = i;
            while end < lines.len() {
                let code_part = strip_inline_line_comment(lines[end]).trim().to_string();
                if code_part.contains(" from ")
                    && (code_part.ends_with(';')
                        || code_part.ends_with('\'')
                        || code_part.ends_with('"'))
                {
                    break;
                }
                if end > start && code_part.ends_with(';') {
                    break;
                }
                if end - start > 40 {
                    break;
                }
                end += 1;
            }
            let stmt = lines[start..=end.min(lines.len() - 1)].join("\n");
            if let Some((rebuilt, pruned)) = prune_import_statement(&stmt, unused_set) {
                removed_count += pruned;
                if !rebuilt.is_empty() {
                    out.push(rebuilt);
                }
                i = end + 1;
                continue;
            }
        }
        out.push(lines[i].to_string());
        i += 1;
    }

    let mut result = out.join(eol);
    if had_trailing_newline && !result.is_empty() {
        result.push_str(eol);
    }
    (result, removed_count)
}

fn strip_inline_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' || b == b'`' {
            quote = Some(b);
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn strip_js_comments(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            let ch = raw[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn find_from_clause_start(stmt: &str) -> Option<usize> {
    let last_line_start = stmt.rfind('\n').map(|p| p + 1).unwrap_or(0);
    let last_code = strip_inline_line_comment(&stmt[last_line_start..]);
    if let Some(rel) = last_code.rfind(" from ") {
        return Some(last_line_start + rel);
    }
    stmt.rfind(" from ")
}

fn prune_import_statement(stmt: &str, unused: &HashSet<&str>) -> Option<(String, usize)> {
    let indent_len = stmt.len() - stmt.trim_start().len();
    let indent = &stmt[..indent_len];
    let trimmed = stmt.trim();
    if !trimmed.starts_with("import ") {
        return None;
    }
    let from_pos = find_from_clause_start(stmt)?;
    let head = &stmt[..from_pos];
    let tail = &stmt[from_pos..];

    let after_import = head.trim_start().strip_prefix("import ")?.trim();
    let (is_type_stmt, clause) = if let Some(rest) = after_import.strip_prefix("type ") {
        (true, rest.trim())
    } else {
        (false, after_import)
    };
    let type_kw = if is_type_stmt { "type " } else { "" };

    // Case 1: Namespace import `import * as ns from "..."`
    if let Some(ns_rest) = clause.strip_prefix("* as ") {
        let ns_name = ns_rest.trim();
        if unused.contains(ns_name) {
            return Some((String::new(), 1));
        }
        return None;
    }

    // Case 1b: Default + namespace import `import Default, * as ns from "..."`
    if let Some(comma_pos) = clause.find(',') {
        let after_comma = clause[comma_pos + 1..].trim();
        if let Some(ns_rest) = after_comma.strip_prefix("* as ") {
            let default_name = clause[..comma_pos].trim();
            let ns_name = ns_rest.trim();
            let mut pruned = 0usize;
            let keep_default = if default_name.is_empty() || unused.contains(default_name) {
                if !default_name.is_empty() {
                    pruned += 1;
                }
                None
            } else {
                Some(default_name)
            };
            let keep_ns = if ns_name.is_empty() || unused.contains(ns_name) {
                if !ns_name.is_empty() {
                    pruned += 1;
                }
                None
            } else {
                Some(ns_name)
            };
            if pruned == 0 {
                return None;
            }
            let rebuilt = match (keep_default, keep_ns) {
                (None, None) => String::new(),
                (Some(def), None) => format!("{indent}import {type_kw}{def}{tail}"),
                (None, Some(ns)) => format!("{indent}import {type_kw}* as {ns}{tail}"),
                (Some(def), Some(ns)) => format!("{indent}import {type_kw}{def}, * as {ns}{tail}"),
            };
            return Some((rebuilt, pruned));
        }
    }

    // Case 2: Named imports `{ a, b as c }` (optionally with default import)
    if let Some(open_brace) = clause.find('{') {
        let close_brace = clause.rfind('}')?;
        let default_part = clause[..open_brace].trim().trim_end_matches(',').trim();
        let named_clean = strip_js_comments(&clause[open_brace + 1..close_brace]);

        let mut pruned = 0usize;
        let keep_default = if default_part.is_empty() {
            None
        } else if unused.contains(default_part) {
            pruned += 1;
            None
        } else {
            Some(default_part.to_string())
        };

        let mut kept_named: Vec<String> = Vec::new();
        for part in named_clean.split(',') {
            let p = part.trim();
            if p.is_empty() {
                continue;
            }
            let local = p
                .split(" as ")
                .last()
                .unwrap_or(p)
                .trim()
                .trim_start_matches("type ")
                .trim();
            if unused.contains(local) {
                pruned += 1;
            } else {
                kept_named.push(p.to_string());
            }
        }

        if pruned == 0 {
            return None;
        }

        let rebuilt = match (keep_default, kept_named.is_empty()) {
            (None, true) => String::new(),
            (Some(def), true) => format!("{indent}import {type_kw}{def}{tail}"),
            (None, false) => format!(
                "{indent}import {type_kw}{{ {} }}{tail}",
                kept_named.join(", ")
            ),
            (Some(def), false) => {
                format!(
                    "{indent}import {type_kw}{def}, {{ {} }}{tail}",
                    kept_named.join(", ")
                )
            }
        };
        return Some((rebuilt, pruned));
    }

    // Case 3: Pure default import `import Foo from "..."`
    if unused.contains(clause) {
        return Some((String::new(), 1));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prunes_unused_named_and_full_imports() {
        let src = "import { a, b, c as d } from \"./x.js\";\nimport Unused from \"./y.js\";\nconsole.log(a);\n";
        let findings = vec![
            UnusedImportFinding {
                local_name: "b".into(),
                specifier: "./x.js".into(),
                line: 1,
                is_type_only: false,
                is_namespace: false,
            },
            UnusedImportFinding {
                local_name: "d".into(),
                specifier: "./x.js".into(),
                line: 1,
                is_type_only: false,
                is_namespace: false,
            },
            UnusedImportFinding {
                local_name: "Unused".into(),
                specifier: "./y.js".into(),
                line: 2,
                is_type_only: false,
                is_namespace: false,
            },
        ];
        let (healed, count) = heal_unused_imports_in_source(src, &findings);
        assert_eq!(count, 3);
        assert_eq!(healed, "import { a } from \"./x.js\";\nconsole.log(a);\n");
    }
}
