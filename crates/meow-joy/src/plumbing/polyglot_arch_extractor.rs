// [LAYER: PLUMBING]
//! Polyglot architectural fact extractor for Rust, Python, Go, Java, Swift, C/C++,
//! and JS/TS fallback files. Extracts types, impl-associated methods, per-function complexity
//! & side-effect profiles, persistent-state/cache records, and uncertainty signals.

use crate::plumbing::arch_extract_helpers::{
    analyze_generic_fn_body, analyze_rust_fn_body, brace_delta, classify_go_state_record,
    classify_python_state_record, detect_js_frameworks, is_generated_or_vendored_file,
    parse_go_receiver_type, strip_literals_and_comments,
};
use crate::plumbing::arch_types::{
    ExtractedType, FileArchFacts, StateKind, StateRecord, TypeKind, UncertaintyKind,
    UncertaintySignal, VisibilityKind,
};
use std::collections::HashMap;

pub fn extract_polyglot_arch_facts(
    relative_path: &str,
    extension: &str,
    content: &str,
    is_parse_fallback: bool,
) -> FileArchFacts {
    let language = match extension {
        ".rs" => "rust",
        ".py" => "python",
        ".go" => "go",
        ".swift" => "swift",
        ".java" => "java",
        ".c" | ".h" => "c",
        ".cpp" | ".cc" | ".hpp" => "cpp",
        ".ts" | ".tsx" | ".mts" | ".cts" => "typescript",
        ".js" | ".jsx" | ".mjs" | ".cjs" => "javascript",
        ".sh" => "shell",
        _ => "other",
    }
    .to_string();

    let mut facts = FileArchFacts {
        language: language.clone(),
        is_generated_or_vendored: is_generated_or_vendored_file(relative_path, content),
        ..FileArchFacts::default()
    };

    if is_parse_fallback {
        facts.uncertainties.push(UncertaintySignal {
            line: 1,
            kind: UncertaintyKind::ParseFallback,
            detail:
                "Primary AST parser failed or panicked; degraded to polyglot heuristic extractor"
                    .to_string(),
        });
    }

    if language == "rust" {
        extract_rust_arch(content, &mut facts);
    } else if language == "python" {
        extract_python_arch(content, &mut facts);
    } else if language == "go" {
        extract_go_arch(content, &mut facts);
    } else {
        facts.framework_signals = detect_js_frameworks(content);
        extract_brace_lang_arch(content, &language, &mut facts);
    }

    facts
}

fn extract_rust_arch(content: &str, facts: &mut FileArchFacts) {
    let lines: Vec<&str> = content.lines().collect();
    let mut cfg_test_pending = false;
    let mut test_block_depth = 0usize;
    let mut brace_depth = 0usize;
    let mut current_impl_type: Option<String> = None;
    let mut current_impl_is_trait = false;
    let mut impl_start_depth = 0usize;

    let mut type_index: HashMap<String, usize> = HashMap::new();
    let mut i = 0usize;
    while i < lines.len() {
        let line_no = i + 1;
        let trimmed = lines[i].trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            i += 1;
            continue;
        }
        if test_block_depth > 0 {
            let (o, c) = brace_delta(trimmed);
            test_block_depth = test_block_depth.saturating_add(o).saturating_sub(c);
            i += 1;
            continue;
        }
        if trimmed.starts_with("#[cfg(test)]") {
            cfg_test_pending = true;
            i += 1;
            continue;
        }
        if cfg_test_pending {
            if trimmed.starts_with("#[") {
                i += 1;
                continue;
            }
            cfg_test_pending = false;
            let (o, c) = brace_delta(trimmed);
            if o > c {
                test_block_depth = o - c;
            }
            i += 1;
            continue;
        }

        // Frameworks & uncertainty signals (stripped of string literals & comments)
        let clean_line = strip_literals_and_comments(trimmed);
        let clean_t = clean_line.trim();
        for (needle, fw) in [
            ("rayon::", "rayon"),
            ("tokio::", "tokio"),
            ("clap::", "clap"),
            ("serde::", "serde"),
            ("oxc_", "oxc"),
        ] {
            if clean_t.contains(needle) && !facts.framework_signals.contains(&fw.to_string()) {
                facts.framework_signals.push(fw.to_string());
            }
        }
        if clean_t.contains("dyn ") {
            facts.uncertainties.push(UncertaintySignal {
                line: line_no,
                kind: UncertaintyKind::DynamicDispatch,
                detail: "Trait object dynamic dispatch (`dyn`) obscures concrete call targets"
                    .to_string(),
            });
        } else if clean_t.starts_with("macro_rules!") {
            facts.uncertainties.push(UncertaintySignal {
                line: line_no,
                kind: UncertaintyKind::MacroOrCodegen,
                detail: "Declarative macro may generate functions or dependencies at compile time"
                    .to_string(),
            });
        } else if trimmed.contains("extern \"C\"") {
            facts.uncertainties.push(UncertaintySignal {
                line: line_no,
                kind: UncertaintyKind::ExternalConfigDriven,
                detail: "FFI `extern \"C\"` boundary crosses static workspace visibility"
                    .to_string(),
            });
        }

        // Static mutable / global state
        if brace_depth == 0
            && (clean_t.starts_with("static ")
                || clean_t.starts_with("pub static ")
                || clean_t.starts_with("static mut "))
        {
            let name = extract_ident_after_kw(
                clean_t,
                &["pub static mut ", "static mut ", "pub static ", "static "],
            );
            if !name.is_empty() {
                let kind = if name
                    .to_ascii_lowercase()
                    .split('_')
                    .any(|w| w == "cache" || w == "caches")
                {
                    StateKind::Cache
                } else if clean_t.contains("mut ")
                    || clean_t.contains("Mutex")
                    || clean_t.contains("OnceLock")
                    || clean_t.contains("LazyLock")
                {
                    StateKind::GlobalMutable
                } else {
                    StateKind::StaticCollection
                };
                let (is_unbounded, has_eviction) =
                    crate::plumbing::arch_extract_helpers::rust_static_is_unbounded(
                        clean_t, name, content,
                    );
                facts.states.push(StateRecord {
                    name: name.to_string(),
                    owner_type: None,
                    line: line_no,
                    kind,
                    is_mutable: clean_t.contains("mut ")
                        || clean_t.contains("Mutex")
                        || clean_t.contains("Atomic"),
                    is_unbounded,
                    has_eviction_or_cleanup: has_eviction,
                    has_sync_primitive: clean_t.contains("Mutex")
                        || clean_t.contains("RwLock")
                        || clean_t.contains("Atomic")
                        || clean_t.contains("OnceLock")
                        || clean_t.contains("LazyLock"),
                    detail: format!("Rust static `{name}`"),
                });
            }
        }

        // Struct / Enum / Trait declarations
        if let Some((kind, vis, name)) = parse_rust_type_decl(trimmed) {
            let end_line = find_brace_block_end(&lines, i);
            let block = lines[i..=end_line].join("\n");
            let mut fields = Vec::new();
            let mut mutable_fields = Vec::new();
            let mut composed = Vec::new();
            for (offset, fline) in lines[i..=end_line].iter().enumerate() {
                let ft = fline.trim();
                if offset > 0 && ft.contains(':') && !ft.starts_with("//") && !ft.starts_with('#') {
                    if let Some((fname, fty)) = ft.split_once(':') {
                        let clean_name = fname
                            .trim_start_matches("pub ")
                            .trim_start_matches("pub(crate) ")
                            .trim()
                            .to_string();
                        if !clean_name.is_empty() && !clean_name.contains('(') {
                            fields.push(clean_name.clone());
                            let ty_clean = fty.trim().trim_end_matches(',').to_string();
                            if ty_clean.contains("Mutex")
                                || ty_clean.contains("RefCell")
                                || ty_clean.contains("Atomic")
                                || ty_clean.contains("HashMap")
                            {
                                mutable_fields.push(clean_name.clone());
                            }
                            if let Some(sr) = classify_rust_field_state(
                                &clean_name,
                                &name,
                                i + offset + 1,
                                &ty_clean,
                                content,
                            ) {
                                facts.states.push(sr);
                            }
                            if ty_clean.chars().any(|c| c.is_ascii_uppercase()) {
                                composed.push(ty_clean);
                            }
                        }
                    }
                }
            }
            let idx = facts.types.len();
            type_index.insert(name.clone(), idx);
            facts.types.push(ExtractedType {
                name,
                kind,
                visibility: vis,
                start_line: line_no,
                end_line: end_line + 1,
                line_count: end_line - i + 1,
                composed_types: composed.into_iter().take(12).collect(),
                fields,
                mutable_fields,
                state_signals: if block.contains("Mutex") || block.contains("RefCell") {
                    vec!["interior_mutability".to_string()]
                } else {
                    Vec::new()
                },
                ..ExtractedType::default()
            });
            i = end_line + 1;
            continue;
        }

        // `impl ...` blocks
        if trimmed.starts_with("impl") && trimmed.contains('{') {
            let (trait_name, target_name) = parse_rust_impl_header(trimmed);
            if !target_name.is_empty() {
                current_impl_type = Some(target_name.clone());
                current_impl_is_trait = trait_name.is_some();
                impl_start_depth = brace_depth;
                if let Some(tr) = trait_name {
                    if let Some(&idx) = type_index.get(&target_name) {
                        if !facts.types[idx].implements.contains(&tr) {
                            facts.types[idx].implements.push(tr);
                        }
                    }
                }
            }
        }

        // Function / method declarations
        if let Some((parsed_vis, is_async, fn_name, param_str)) =
            parse_rust_fn_header(trimmed, &lines, i)
        {
            let end_line = find_brace_block_end(&lines, i);
            let body = lines[i..=end_line].join("\n");
            let owner = if brace_depth > impl_start_depth {
                current_impl_type.clone()
            } else {
                None
            };
            let vis = if owner.is_some() && current_impl_is_trait {
                VisibilityKind::Public
            } else {
                parsed_vis
            };
            let is_method = owner.is_some()
                && (param_str.contains("self")
                    || param_str.contains("&self")
                    || param_str.contains("&mut self"));
            let is_ctor = owner.is_some() && (fn_name == "new" || fn_name.starts_with("with_"));
            let param_count = count_param_list(param_str);
            let fn_rec = analyze_rust_fn_body(
                fn_name.clone(),
                owner.clone(),
                vis,
                is_async,
                is_method,
                is_ctor,
                line_no,
                end_line + 1,
                param_count,
                &body,
            );
            if let Some(own) = &owner {
                if let Some(&idx) = type_index.get(own) {
                    let t = &mut facts.types[idx];
                    t.method_names.push(fn_name);
                    if matches!(vis, VisibilityKind::Public) {
                        t.public_method_count += 1;
                    } else {
                        t.private_method_count += 1;
                    }
                    if is_ctor {
                        t.constructor_complexity = fn_rec.cyclomatic_complexity;
                    }
                    for tag in &fn_rec.responsibility_tags {
                        if !t.responsibility_tags.contains(tag) {
                            t.responsibility_tags.push(tag.clone());
                        }
                    }
                    for op in &fn_rec.persistence_ops {
                        if !t.persistence_signals.contains(op) {
                            t.persistence_signals.push(op.clone());
                        }
                    }
                    for op in &fn_rec.concurrency_ops {
                        if !t.concurrency_signals.contains(op) {
                            t.concurrency_signals.push(op.clone());
                        }
                    }
                }
            }
            facts.functions.push(fn_rec);
            i = end_line + 1;
            continue;
        }

        let (o, c) = brace_delta(trimmed);
        brace_depth = brace_depth.saturating_add(o).saturating_sub(c);
        if brace_depth <= impl_start_depth {
            current_impl_type = None;
            current_impl_is_trait = false;
        }
        i += 1;
    }
}

fn extract_python_arch(content: &str, facts: &mut FileArchFacts) {
    let lines: Vec<&str> = content.lines().collect();
    let mut i = 0usize;
    let mut current_class: Option<(String, usize)> = None;
    let mut type_index: HashMap<String, usize> = HashMap::new();

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();
        let line_no = i + 1;
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if let Some((_, cls_indent)) = &current_class {
            if indent <= *cls_indent {
                current_class = None;
            }
        }
        if trimmed.contains("getattr(")
            || trimmed.contains("importlib")
            || trimmed.contains("eval(")
            || trimmed.contains("exec(")
        {
            facts.uncertainties.push(UncertaintySignal {
                line: line_no,
                kind: UncertaintyKind::Reflection,
                detail: "Dynamic Python reflection/import/eval reduces static call visibility"
                    .to_string(),
            });
        }
        if indent == 0
            && trimmed.contains('=')
            && !trimmed.starts_with("def ")
            && !trimmed.starts_with("class ")
        {
            if let Some(sr) = classify_python_state_record(trimmed, line_no, content) {
                facts.states.push(sr);
            }
        }
        if let Some(rest) = trimmed.strip_prefix("class ") {
            let name = extract_ident(rest).to_string();
            if !name.is_empty() {
                let end_line = find_indent_block_end(&lines, i, indent);
                let vis = if name.starts_with('_') {
                    VisibilityKind::Private
                } else {
                    VisibilityKind::Public
                };
                let idx = facts.types.len();
                type_index.insert(name.clone(), idx);
                facts.types.push(ExtractedType {
                    name: name.clone(),
                    kind: TypeKind::Class,
                    visibility: vis,
                    start_line: line_no,
                    end_line: end_line + 1,
                    line_count: end_line - i + 1,
                    ..ExtractedType::default()
                });
                current_class = Some((name, indent));
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("def ")
            .or_else(|| trimmed.strip_prefix("async def "))
        {
            let is_async = trimmed.starts_with("async ");
            let name = extract_ident(rest).to_string();
            if !name.is_empty() {
                let end_line = find_indent_block_end(&lines, i, indent);
                let body = lines[i..=end_line].join("\n");
                let owner = current_class.as_ref().map(|(c, _)| c.clone());
                let vis = if name.starts_with('_') && name != "__init__" {
                    VisibilityKind::Private
                } else {
                    VisibilityKind::Public
                };
                let is_ctor = name == "__init__";
                let params = rest
                    .find('(')
                    .and_then(|s| rest.find(')').map(|e| &rest[s + 1..e]))
                    .unwrap_or("");
                let fn_rec = analyze_generic_fn_body(
                    name.clone(),
                    owner.clone(),
                    vis,
                    is_async,
                    owner.is_some() && !is_ctor,
                    is_ctor,
                    line_no,
                    end_line + 1,
                    count_param_list(params),
                    &body,
                );
                if let Some(own) = &owner {
                    if let Some(&idx) = type_index.get(own) {
                        facts.types[idx].method_names.push(name);
                        if matches!(vis, VisibilityKind::Public) {
                            facts.types[idx].public_method_count += 1;
                        } else {
                            facts.types[idx].private_method_count += 1;
                        }
                    }
                }
                facts.functions.push(fn_rec);
                i = end_line + 1;
                continue;
            }
        }
        i += 1;
    }
}

fn extract_go_arch(content: &str, facts: &mut FileArchFacts) {
    let lines: Vec<&str> = content.lines().collect();
    let mut type_index: HashMap<String, usize> = HashMap::new();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        let line_no = i + 1;
        if trimmed.contains("reflect.") {
            facts.uncertainties.push(UncertaintySignal {
                line: line_no,
                kind: UncertaintyKind::Reflection,
                detail: "Go `reflect` package usage defeats static call resolution".to_string(),
            });
        }
        if let Some(rest) = trimmed.strip_prefix("var ") {
            if let Some((vname, vrhs)) = rest.split_once('=') {
                let vn = extract_ident(vname.trim());
                if let Some(sr) = classify_go_state_record(vn, None, line_no, vrhs, content) {
                    facts.states.push(sr);
                }
            }
        }
        if let Some(rest) = trimmed.strip_prefix("type ") {
            let name = extract_ident(rest).to_string();
            if !name.is_empty() {
                let end_line = find_brace_block_end(&lines, i);
                let kind = if trimmed.contains("interface") {
                    TypeKind::Interface
                } else {
                    TypeKind::Struct
                };
                let vis = if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    VisibilityKind::Public
                } else {
                    VisibilityKind::Private
                };
                if kind == TypeKind::Struct {
                    for (off, fline) in lines[i..=end_line].iter().enumerate().skip(1) {
                        let ft = fline.trim();
                        let mut parts = ft.split_whitespace();
                        if let (Some(fnm), Some(fty)) = (parts.next(), parts.next()) {
                            if let Some(sr) = classify_go_state_record(
                                fnm,
                                Some(name.clone()),
                                i + off + 1,
                                fty,
                                content,
                            ) {
                                facts.states.push(sr);
                            }
                        }
                    }
                }
                let idx = facts.types.len();
                type_index.insert(name.clone(), idx);
                facts.types.push(ExtractedType {
                    name,
                    kind,
                    visibility: vis,
                    start_line: line_no,
                    end_line: end_line + 1,
                    line_count: end_line - i + 1,
                    ..ExtractedType::default()
                });
                i = end_line + 1;
                continue;
            }
        } else if let Some(rest) = trimmed.strip_prefix("func ") {
            let end_line = find_brace_block_end(&lines, i);
            let body = lines[i..=end_line].join("\n");
            let (owner, after_recv) = if rest.starts_with('(') {
                if let Some(p) = rest.find(')') {
                    (parse_go_receiver_type(&rest[1..p]), rest[p + 1..].trim())
                } else {
                    (None, rest)
                }
            } else {
                (None, rest)
            };
            let name = extract_ident(after_recv).to_string();
            if !name.is_empty() {
                let vis = if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    VisibilityKind::Public
                } else {
                    VisibilityKind::Private
                };
                let param_slice = after_recv
                    .find('(')
                    .and_then(|s| after_recv.find(')').map(|e| &after_recv[s + 1..e]))
                    .unwrap_or("");
                let param_count = count_param_list(param_slice);
                let fn_rec = analyze_generic_fn_body(
                    name.clone(),
                    owner.clone(),
                    vis,
                    false,
                    owner.is_some(),
                    false,
                    line_no,
                    end_line + 1,
                    param_count,
                    &body,
                );
                if let Some(own) = &owner {
                    if let Some(&idx) = type_index.get(own) {
                        facts.types[idx].method_names.push(name);
                        if matches!(vis, VisibilityKind::Public) {
                            facts.types[idx].public_method_count += 1;
                        } else {
                            facts.types[idx].private_method_count += 1;
                        }
                    }
                }
                facts.functions.push(fn_rec);
                i = end_line + 1;
                continue;
            }
        }
        i += 1;
    }
}

fn extract_brace_lang_arch(content: &str, _language: &str, facts: &mut FileArchFacts) {
    let lines: Vec<&str> = content.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        let line_no = i + 1;
        for kw in [
            "export class ",
            "class ",
            "public class ",
            "struct ",
            "interface ",
        ] {
            if let Some(rest) = trimmed.strip_prefix(kw) {
                let name = extract_ident(rest).to_string();
                if !name.is_empty() {
                    let end_line = find_brace_block_end(&lines, i);
                    facts.types.push(ExtractedType {
                        name,
                        kind: if kw.contains("interface") {
                            TypeKind::Interface
                        } else {
                            TypeKind::Class
                        },
                        visibility: VisibilityKind::Public,
                        start_line: line_no,
                        end_line: end_line + 1,
                        line_count: end_line - i + 1,
                        ..ExtractedType::default()
                    });
                    break;
                }
            }
        }
        for kw in [
            "export async function ",
            "export function ",
            "async function ",
            "function ",
        ] {
            if let Some(rest) = trimmed.strip_prefix(kw) {
                let name = extract_ident(rest).to_string();
                if !name.is_empty() {
                    let end_line = find_brace_block_end(&lines, i);
                    let body = lines[i..=end_line].join("\n");
                    let fn_rec = analyze_generic_fn_body(
                        name,
                        None,
                        if kw.starts_with("export") {
                            VisibilityKind::Public
                        } else {
                            VisibilityKind::Private
                        },
                        kw.contains("async"),
                        false,
                        false,
                        line_no,
                        end_line + 1,
                        0,
                        &body,
                    );
                    facts.functions.push(fn_rec);
                    i = end_line;
                    break;
                }
            }
        }
        i += 1;
    }
}

fn parse_rust_type_decl(trimmed: &str) -> Option<(TypeKind, VisibilityKind, String)> {
    let vis = if trimmed.starts_with("pub ") || trimmed.starts_with("pub(crate)") {
        VisibilityKind::Public
    } else {
        VisibilityKind::Private
    };
    let clean = trimmed
        .trim_start_matches("pub(crate) ")
        .trim_start_matches("pub(super) ")
        .trim_start_matches("pub ");
    for (prefix, kind) in [
        ("struct ", TypeKind::Struct),
        ("enum ", TypeKind::Enum),
        ("trait ", TypeKind::Trait),
    ] {
        if let Some(rest) = clean.strip_prefix(prefix) {
            let name = extract_ident(rest).to_string();
            if !name.is_empty() && trimmed.contains('{') {
                return Some((kind, vis, name));
            }
        }
    }
    None
}

fn parse_rust_impl_header(trimmed: &str) -> (Option<String>, String) {
    let after = trimmed.trim_start_matches("impl").trim();
    let without_generics = if after.starts_with('<') {
        after
            .find('>')
            .map(|p| after[p + 1..].trim())
            .unwrap_or(after)
    } else {
        after
    };
    let head = without_generics
        .split('{')
        .next()
        .unwrap_or(without_generics)
        .split(" where ")
        .next()
        .unwrap_or(without_generics)
        .trim();
    if let Some((tr, ty)) = head.split_once(" for ") {
        let tr_name = extract_ident(tr.trim()).to_string();
        let ty_name = extract_ident(ty.trim()).to_string();
        (Some(tr_name), ty_name)
    } else {
        (None, extract_ident(head).to_string())
    }
}

fn parse_rust_fn_header<'a>(
    trimmed: &'a str,
    lines: &[&'a str],
    idx: usize,
) -> Option<(VisibilityKind, bool, String, &'a str)> {
    let vis = if trimmed.starts_with("pub ") || trimmed.starts_with("pub(crate)") {
        VisibilityKind::Public
    } else {
        VisibilityKind::Private
    };
    let clean = trimmed
        .trim_start_matches("pub(crate) ")
        .trim_start_matches("pub(super) ")
        .trim_start_matches("pub ");
    let (is_async, rest) = if let Some(r) = clean.strip_prefix("async fn ") {
        (true, r)
    } else if let Some(r) = clean.strip_prefix("fn ") {
        (false, r)
    } else {
        return None;
    };
    let name = extract_ident(rest).to_string();
    if name.is_empty() {
        return None;
    }
    // Confirm this fn has a body `{` within next few lines (not a trait signature `;`)
    let mut has_brace = false;
    for l in lines.iter().skip(idx).take(12) {
        if l.contains('{') {
            has_brace = true;
            break;
        }
        if l.trim_end().ends_with(';') {
            return None;
        }
    }
    if !has_brace {
        return None;
    }
    let param_slice = rest
        .find('(')
        .and_then(|s| rest.rfind(')').map(|e| &rest[s + 1..e]))
        .unwrap_or("");
    Some((vis, is_async, name, param_slice))
}

fn classify_rust_field_state(
    field_name: &str,
    owner: &str,
    line: usize,
    ty: &str,
    whole_file: &str,
) -> Option<StateRecord> {
    let ty_trim = ty.trim();
    // Reject borrowed references (&'a C) and scalar/path/config fields
    if ty_trim.starts_with('&')
        || matches!(
            ty_trim,
            "bool"
                | "usize"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "f32"
                | "f64"
                | "String"
                | "PathBuf"
                | "Option<PathBuf>"
                | "Option<String>"
                | "Option<usize>"
                | "Option<u64>"
        )
    {
        return None;
    }

    let has_sync = ty_trim.contains("Mutex")
        || ty_trim.contains("RwLock")
        || ty_trim.contains("Atomic")
        || ty_trim.contains("OnceLock")
        || ty_trim.contains("LazyLock");
    let has_interior_mut = has_sync || ty_trim.contains("RefCell") || ty_trim.contains("DashMap");
    let is_map_or_set = ty_trim.contains("HashMap")
        || ty_trim.contains("BTreeMap")
        || ty_trim.contains("FxHashMap")
        || ty_trim.contains("HashSet")
        || ty_trim.contains("BTreeSet")
        || ty_trim.contains("FxHashSet")
        || ty_trim.contains("DashMap")
        || ty_trim.contains("VecDeque");
    let is_vec = ty_trim.contains("Vec<");

    if !is_map_or_set && !has_interior_mut && !is_vec {
        return None;
    }

    let lower = field_name.to_ascii_lowercase();
    let tokens: Vec<&str> = lower.split('_').collect();
    let last_tok = tokens.last().copied().unwrap_or("");
    let is_cache_name = matches!(last_tok, "cache" | "caches")
        || (is_map_or_set && tokens.iter().any(|&w| w == "cache" || w == "caches"));
    let is_registry_name = matches!(last_tok, "registry" | "registries")
        || (is_map_or_set && tokens.iter().any(|&w| w == "registry" || w == "registries"));
    let is_store_name = matches!(last_tok, "store" | "stores" | "ledger")
        || (is_map_or_set
            && tokens
                .iter()
                .any(|&w| w == "store" || w == "stores" || w == "ledger"));
    let is_state_vec_name = matches!(
        last_tok,
        "cache"
            | "caches"
            | "registry"
            | "registries"
            | "store"
            | "stores"
            | "ledger"
            | "buffer"
            | "queue"
            | "pool"
            | "state"
    );

    if is_vec && !is_map_or_set && !has_interior_mut && !is_state_vec_name {
        return None;
    }

    let kind = if is_cache_name {
        StateKind::Cache
    } else if is_registry_name {
        StateKind::Registry
    } else if is_store_name {
        StateKind::PersistentStore
    } else if has_interior_mut {
        StateKind::SharedState
    } else {
        return None;
    };

    let has_eviction = whole_file.contains(".remove(")
        || whole_file.contains(".clear(")
        || whole_file.contains(".retain(")
        || whole_file.contains(".truncate(")
        || whole_file.contains(".pop_front(")
        || whole_file.contains(".pop_back(")
        || whole_file.contains(".drain(")
        || whole_file.contains("evict");
    Some(StateRecord {
        name: field_name.to_string(),
        owner_type: Some(owner.to_string()),
        line,
        kind,
        is_mutable: true,
        is_unbounded: (is_map_or_set || is_vec) && !has_eviction,
        has_eviction_or_cleanup: has_eviction,
        has_sync_primitive: has_sync,
        detail: format!("Field `{owner}.{field_name}` of type `{ty_trim}`"),
    })
}

fn find_brace_block_end(lines: &[&str], start: usize) -> usize {
    let mut depth = 0usize;
    let mut saw_open = false;
    for (offset, l) in lines.iter().enumerate().skip(start) {
        let (o, c) = brace_delta(l);
        if o > 0 {
            saw_open = true;
        }
        depth = depth.saturating_add(o).saturating_sub(c);
        if saw_open && depth == 0 {
            return offset;
        }
    }
    lines.len().saturating_sub(1)
}

fn find_indent_block_end(lines: &[&str], start: usize, base_indent: usize) -> usize {
    let mut last = start;
    for (offset, l) in lines.iter().enumerate().skip(start + 1) {
        let t = l.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let indent = l.len() - l.trim_start().len();
        if indent <= base_indent {
            return last;
        }
        last = offset;
    }
    last
}

fn count_param_list(s: &str) -> usize {
    let t = s.trim();
    if t.is_empty() {
        0
    } else {
        t.split(',').filter(|p| !p.trim().is_empty()).count()
    }
}

fn extract_ident(s: &str) -> &str {
    let end = s
        .bytes()
        .take_while(|&b| b.is_ascii_alphanumeric() || b == b'_')
        .count();
    &s[..end]
}

fn extract_ident_after_kw<'a>(s: &'a str, kws: &[&str]) -> &'a str {
    for kw in kws {
        if let Some(rest) = s.strip_prefix(kw) {
            return extract_ident(rest.trim());
        }
    }
    ""
}
