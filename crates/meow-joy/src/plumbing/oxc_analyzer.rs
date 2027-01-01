// [LAYER: PLUMBING]
//! Pure-Rust semantic AST analyzer for JS/TS/JSX/TSX powered by `oxc_parser` + `oxc_semantic`.
//! Provides compiler-exact unused import detection (`SPI-112`), dead internal declarations (`SPI-113`),
//! barrel class / hollow wrapper forensics (`SPI-116`), AST function clone digests (`SPI-109`),
//! and single-pass complexity metrics — with `catch_unwind` panic isolation.

use crate::plumbing::code_types::FileAnalysis;
#[cfg(feature = "oxc")]
use crate::plumbing::code_types::{
    BarrelClassFinding, BarrelReExportEntry, CodeMetrics, DeadInternalFinding, FileRotFacts,
    FunctionCloneDigest, LegacySedimentFinding, ParsedExport, ParsedImport, UnusedImportFinding,
};
#[cfg(feature = "oxc")]
use crate::plumbing::comment_styles::extract_header_tag;
#[cfg(feature = "oxc")]
use crate::plumbing::oxc_arch_extractor::extract_oxc_arch_facts;
#[cfg(feature = "oxc")]
use crate::plumbing::polyglot_scanner::extract_bypass_directives;
use crate::plumbing::polyglot_scanner::analyze_polyglot_file;
#[cfg(feature = "oxc")]
use crate::plumbing::rot_healer::{
    compute_normalized_clone_hash, detect_commented_out_code, detect_unreachable_branches_and_tails,
};
use crate::plumbing::rot_healer::blake3_hex;
#[cfg(feature = "oxc")]
use oxc_allocator::Allocator;
#[cfg(feature = "oxc")]
use oxc_ast::ast::{
    BindingPatternKind, ClassElement, Declaration, ExportDefaultDeclarationKind, Expression,
    ImportDeclarationSpecifier, MethodDefinitionKind, Statement, VariableDeclarationKind,
};
#[cfg(feature = "oxc")]
use oxc_parser::Parser;
#[cfg(feature = "oxc")]
use oxc_semantic::SemanticBuilder;
#[cfg(feature = "oxc")]
use oxc_span::{GetSpan, SourceType, Span};
#[cfg(feature = "oxc")]
use std::collections::HashSet;
#[cfg(feature = "oxc")]
use std::panic::{self, AssertUnwindSafe};
#[cfg(feature = "oxc")]
use std::path::Path;

pub fn is_oxc_supported_extension(ext: &str) -> bool {
    #[cfg(feature = "oxc")]
    {
        matches!(
            ext,
            ".ts" | ".tsx" | ".mts" | ".cts" | ".js" | ".jsx" | ".mjs" | ".cjs"
        )
    }
    #[cfg(not(feature = "oxc"))]
    {
        let _ = ext;
        false
    }
}

/// Analyzes a JS/TS file using `oxc_parser` + `oxc_semantic` (when the `oxc` feature is enabled),
/// falling back cleanly to `analyze_polyglot_file` in constrained builds or on parse errors.
pub fn analyze_js_ts_file(
    relative_path: &str,
    extension: &str,
    content: &str,
    content_hash: Option<String>,
) -> FileAnalysis {
    let hash = content_hash.unwrap_or_else(|| blake3_hex(content.as_bytes()));
    #[cfg(feature = "oxc")]
    {
        let attempt = panic::catch_unwind(AssertUnwindSafe(|| {
            analyze_js_ts_inner(relative_path, extension, content, hash.clone())
        }));
        if let Ok(Some(analysis)) = attempt {
            return analysis;
        }
    }
    analyze_polyglot_file(relative_path, extension, content, Some(hash))
}

#[cfg(feature = "oxc")]
mod oxc_impl {
    use super::*;

pub(super) fn analyze_js_ts_inner(
    relative_path: &str,
    extension: &str,
    content: &str,
    content_hash: String,
) -> Option<FileAnalysis> {
    let source_type = SourceType::from_path(Path::new(relative_path)).unwrap_or_else(|_| {
        if matches!(extension, ".ts" | ".mts" | ".cts") {
            SourceType::ts()
        } else if extension == ".tsx" {
            SourceType::tsx()
        } else if extension == ".jsx" {
            SourceType::jsx()
        } else {
            SourceType::mjs()
        }
    });

    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, content, source_type).parse();
    if parsed.panicked {
        return None;
    }

    let semantic_ret = SemanticBuilder::new().build(&parsed.program);
    let semantic = &semantic_ret.semantic;
    let scoping = semantic.scoping();

    let line_starts = build_line_starts(content);
    let offset_to_line = |offset: u32| -> usize {
        match line_starts.binary_search(&(offset as usize)) {
            Ok(i) => i + 1,
            Err(i) => i.max(1),
        }
    };

    let (raw_header_tag, declared_zone) = extract_header_tag(content);
    let bypass = extract_bypass_directives(content);

    let mut imports = Vec::new();
    let mut exports = Vec::new();
    let mut rot = FileRotFacts::default();
    let mut class_count = 0usize;
    let mut mutable_top_level = Vec::new();

    // Track exported local names so `export { foo }` counts as exporting `foo`
    let mut exported_local_names: HashSet<String> = HashSet::new();
    let mut has_non_reexport_statement = false;
    let mut reexport_stmt_count = 0usize;

    // First pass over top-level statements: collect explicit `export { local }` names
    for stmt in &parsed.program.body {
        if let Statement::ExportNamedDeclaration(decl) = stmt {
            if decl.source.is_none() {
                for spec in &decl.specifiers {
                    exported_local_names.insert(spec.local.name().as_str().to_string());
                }
            }
        }
    }

    // Second pass over top-level statements
    for stmt in &parsed.program.body {
        match stmt {
            Statement::ImportDeclaration(decl) => {
                let spec_str = decl.source.value.as_str().to_string();
                let line = offset_to_line(decl.span.start);
                let is_type_stmt = decl.import_kind.is_type();
                imports.push(ParsedImport {
                    specifier: spec_str.clone(),
                    line,
                    is_type_only: is_type_stmt,
                    is_reexport: false,
                    is_mod_decl: false,
                });

                if let Some(specifiers) = &decl.specifiers {
                    if !specifiers.is_empty() {
                        rot.has_bindings_by_specifier.insert(spec_str.clone(), true);
                    }
                    let live_entry = rot
                        .live_symbols_by_specifier
                        .entry(spec_str.clone())
                        .or_default();

                    for spec in specifiers {
                        let (local_name, imported_name, sym_id_opt, is_ns, is_type) = match spec {
                            ImportDeclarationSpecifier::ImportSpecifier(s) => (
                                s.local.name.as_str().to_string(),
                                s.imported.name().as_str().to_string(),
                                s.local.symbol_id.get(),
                                false,
                                is_type_stmt || s.import_kind.is_type(),
                            ),
                            ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => (
                                s.local.name.as_str().to_string(),
                                "default".to_string(),
                                s.local.symbol_id.get(),
                                false,
                                is_type_stmt,
                            ),
                            ImportDeclarationSpecifier::ImportNamespaceSpecifier(s) => (
                                s.local.name.as_str().to_string(),
                                "*".to_string(),
                                s.local.symbol_id.get(),
                                true,
                                is_type_stmt,
                            ),
                        };

                        let ref_count = sym_id_opt
                            .map(|sid| scoping.get_resolved_references(sid).count())
                            .unwrap_or(1);

                        if ref_count == 0 && !exported_local_names.contains(&local_name) {
                            rot.unused_imports.push(UnusedImportFinding {
                                local_name,
                                specifier: spec_str.clone(),
                                line,
                                is_type_only: is_type,
                                is_namespace: is_ns,
                            });
                        } else if !live_entry.contains(&imported_name) {
                            live_entry.push(imported_name);
                        }
                    }
                }
            }

            Statement::ExportNamedDeclaration(decl) => {
                let line = offset_to_line(decl.span.start);
                if let Some(source) = &decl.source {
                    reexport_stmt_count += 1;
                    let spec_str = source.value.as_str().to_string();
                    imports.push(ParsedImport {
                        specifier: spec_str.clone(),
                        line,
                        is_type_only: decl.export_kind.is_type(),
                        is_reexport: true,
                        is_mod_decl: false,
                    });
                    for s in &decl.specifiers {
                        let local_name = s.local.name().as_str().to_string();
                        let exported_name = s.exported.name().as_str().to_string();
                        exports.push(ParsedExport {
                            name: exported_name.clone(),
                            line,
                            kind: "reexport".to_string(),
                        });
                        rot.re_exports.push(BarrelReExportEntry {
                            local_name,
                            exported_name,
                            specifier: spec_str.clone(),
                            line,
                            is_star: false,
                        });
                    }
                } else {
                    has_non_reexport_statement = true;
                    for s in &decl.specifiers {
                        exports.push(ParsedExport {
                            name: s.exported.name().as_str().to_string(),
                            line,
                            kind: "export".to_string(),
                        });
                    }
                    if let Some(inner_decl) = &decl.declaration {
                        inspect_declaration(
                            inner_decl,
                            true,
                            content,
                            &offset_to_line,
                            semantic,
                            &exported_local_names,
                            &mut exports,
                            &mut rot,
                            &mut class_count,
                            &mut mutable_top_level,
                        );
                    }
                }
            }

            Statement::ExportAllDeclaration(decl) => {
                reexport_stmt_count += 1;
                let line = offset_to_line(decl.span.start);
                let spec_str = decl.source.value.as_str().to_string();
                imports.push(ParsedImport {
                    specifier: spec_str.clone(),
                    line,
                    is_type_only: decl.export_kind.is_type(),
                    is_reexport: true,
                    is_mod_decl: false,
                });
                let exported_name = decl
                    .exported
                    .as_ref()
                    .map(|e| e.name().as_str().to_string())
                    .unwrap_or_else(|| "*".to_string());
                rot.re_exports.push(BarrelReExportEntry {
                    local_name: "*".to_string(),
                    exported_name,
                    specifier: spec_str,
                    line,
                    is_star: true,
                });
            }

            Statement::ExportDefaultDeclaration(decl) => {
                has_non_reexport_statement = true;
                let line = offset_to_line(decl.span.start);
                exports.push(ParsedExport {
                    name: "default".to_string(),
                    line,
                    kind: "default".to_string(),
                });
                if let ExportDefaultDeclarationKind::ClassDeclaration(cls) = &decl.declaration {
                    class_count += 1;
                    inspect_class_for_barrel_and_clones(cls, content, &offset_to_line, &mut rot);
                } else if let ExportDefaultDeclarationKind::FunctionDeclaration(func) =
                    &decl.declaration
                {
                    if let Some(body) = &func.body {
                        record_clone_digest(
                            func.id
                                .as_ref()
                                .map(|i| i.name.as_str())
                                .unwrap_or("default"),
                            offset_to_line(func.span.start),
                            body.span,
                            content,
                            &mut rot,
                        );
                    }
                }
            }

            _ => {
                has_non_reexport_statement = true;
                if let Some(decl) = stmt.as_declaration() {
                    inspect_declaration(
                        decl,
                        false,
                        content,
                        &offset_to_line,
                        semantic,
                        &exported_local_names,
                        &mut exports,
                        &mut rot,
                        &mut class_count,
                        &mut mutable_top_level,
                    );
                }
            }
        }
    }

    // Hollow wrapper module detection: non-barrel file consisting solely of 1 re-export statement
    if !has_non_reexport_statement && reexport_stmt_count > 0 && exports.len() <= 8 {
        rot.is_hollow_wrapper = true;
        rot.hollow_wrapper_detail = Some(format!(
            "Module contains only {reexport_stmt_count} pass-through re-export statement(s) and zero local logic"
        ));
    }

    // Also scan for `require("...")` and dynamic `import("...")` + single-pass complexity & sediment
    let arch = extract_oxc_arch_facts(
        relative_path,
        extension,
        content,
        &parsed.program,
        &offset_to_line,
    );
    extract_dynamic_imports_and_metrics(
        content,
        &mut imports,
        &mut rot,
        class_count,
        mutable_top_level,
        &mut CodeMetrics::default(),
    )
    .map(|metrics| FileAnalysis {
        relative_path: relative_path.to_string(),
        extension: extension.to_string(),
        content_hash,
        byte_len: content.len(),
        raw_header_tag,
        declared_zone,
        bypass,
        imports,
        exports,
        metrics,
        rot,
        arch,
        parser_engine: "oxc".to_string(),
    })
}

#[allow(clippy::too_many_arguments)]
fn inspect_declaration(
    decl: &Declaration<'_>,
    is_exported: bool,
    content: &str,
    offset_to_line: &impl Fn(u32) -> usize,
    semantic: &oxc_semantic::Semantic<'_>,
    exported_local_names: &HashSet<String>,
    exports: &mut Vec<ParsedExport>,
    rot: &mut FileRotFacts,
    class_count: &mut usize,
    mutable_top_level: &mut Vec<(String, usize)>,
) {
    match decl {
        Declaration::FunctionDeclaration(func) => {
            let line = offset_to_line(func.span.start);
            if let Some(id) = &func.id {
                let name = id.name.as_str().to_string();
                let actually_exported = is_exported || exported_local_names.contains(&name);
                if is_exported {
                    exports.push(ParsedExport {
                        name: name.clone(),
                        line,
                        kind: "function".to_string(),
                    });
                }
                check_deprecation_and_legacy(content, func.span.start, &name, line, rot);
                if !actually_exported {
                    if let Some(sid) = id.symbol_id.get() {
                        if count_external_refs(semantic, sid, func.span) == 0 {
                            rot.dead_internals.push(DeadInternalFinding {
                                name: name.clone(),
                                kind: "function".to_string(),
                                line,
                            });
                        }
                    }
                }
                if let Some(body) = &func.body {
                    record_clone_digest(&name, line, body.span, content, rot);
                }
            }
        }

        Declaration::ClassDeclaration(cls) => {
            *class_count += 1;
            let line = offset_to_line(cls.span.start);
            if let Some(id) = &cls.id {
                let name = id.name.as_str().to_string();
                let actually_exported = is_exported || exported_local_names.contains(&name);
                if is_exported {
                    exports.push(ParsedExport {
                        name: name.clone(),
                        line,
                        kind: "class".to_string(),
                    });
                }
                check_deprecation_and_legacy(content, cls.span.start, &name, line, rot);
                if !actually_exported {
                    if let Some(sid) = id.symbol_id.get() {
                        if count_external_refs(semantic, sid, cls.span) == 0 {
                            rot.dead_internals.push(DeadInternalFinding {
                                name: name.clone(),
                                kind: "class".to_string(),
                                line,
                            });
                        }
                    }
                }
            }
            inspect_class_for_barrel_and_clones(cls, content, offset_to_line, rot);
        }

        Declaration::VariableDeclaration(var_decl) => {
            let is_mutable = matches!(
                var_decl.kind,
                VariableDeclarationKind::Let | VariableDeclarationKind::Var
            );
            for declarator in &var_decl.declarations {
                let line = offset_to_line(declarator.span.start);
                if let BindingPatternKind::BindingIdentifier(id) = &declarator.id.kind {
                    let name = id.name.as_str().to_string();
                    let actually_exported = is_exported || exported_local_names.contains(&name);
                    if is_mutable {
                        mutable_top_level.push((name.clone(), line));
                    }
                    if is_exported {
                        exports.push(ParsedExport {
                            name: name.clone(),
                            line,
                            kind: "variable".to_string(),
                        });
                    }
                    check_deprecation_and_legacy(content, var_decl.span.start, &name, line, rot);

                    let is_fn_init = matches!(
                        declarator.init,
                        Some(
                            Expression::ArrowFunctionExpression(_)
                                | Expression::FunctionExpression(_)
                        )
                    );
                    if !actually_exported && is_fn_init {
                        if let Some(sid) = id.symbol_id.get() {
                            if count_external_refs(semantic, sid, declarator.span) == 0 {
                                rot.dead_internals.push(DeadInternalFinding {
                                    name: name.clone(),
                                    kind: "function".to_string(),
                                    line,
                                });
                            }
                        }
                    }

                    if let Some(init) = &declarator.init {
                        match init {
                            Expression::ArrowFunctionExpression(arrow) => {
                                record_clone_digest(&name, line, arrow.body.span, content, rot);
                            }
                            Expression::FunctionExpression(f) => {
                                if let Some(body) = &f.body {
                                    record_clone_digest(&name, line, body.span, content, rot);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        Declaration::TSTypeAliasDeclaration(ta) => {
            if is_exported {
                exports.push(ParsedExport {
                    name: ta.id.name.as_str().to_string(),
                    line: offset_to_line(ta.span.start),
                    kind: "type".to_string(),
                });
            }
        }

        Declaration::TSInterfaceDeclaration(iface) => {
            if is_exported {
                exports.push(ParsedExport {
                    name: iface.id.name.as_str().to_string(),
                    line: offset_to_line(iface.span.start),
                    kind: "interface".to_string(),
                });
            }
        }

        Declaration::TSEnumDeclaration(en) => {
            if is_exported {
                exports.push(ParsedExport {
                    name: en.id.name.as_str().to_string(),
                    line: offset_to_line(en.span.start),
                    kind: "enum".to_string(),
                });
            }
        }

        _ => {}
    }
}

/// Counts resolved references to `sid` that fall OUTSIDE `decl_span`
/// (so self-recursive dead functions still count as 0 external references!).
fn count_external_refs(
    semantic: &oxc_semantic::Semantic<'_>,
    sid: oxc_semantic::SymbolId,
    decl_span: Span,
) -> usize {
    let scoping = semantic.scoping();
    let nodes = semantic.nodes();
    let mut external = 0usize;
    for reference in scoping.get_resolved_references(sid) {
        let ref_span = nodes.get_node(reference.node_id()).span();
        if ref_span.start < decl_span.start || ref_span.end > decl_span.end {
            external += 1;
        }
    }
    external
}

fn inspect_class_for_barrel_and_clones(
    cls: &oxc_ast::ast::Class<'_>,
    content: &str,
    offset_to_line: &impl Fn(u32) -> usize,
    rot: &mut FileRotFacts,
) {
    let class_name = cls
        .id
        .as_ref()
        .map(|i| i.name.as_str())
        .unwrap_or("AnonymousClass");
    let line = offset_to_line(cls.span.start);

    let mut total_methods = 0usize;
    let mut static_methods = 0usize;
    let mut trivial_static_methods = 0usize;
    let mut forwarding_methods = 0usize;

    for element in &cls.body.body {
        if let ClassElement::MethodDefinition(method) = element {
            if method.kind == MethodDefinitionKind::Constructor {
                continue;
            }
            total_methods += 1;
            let method_name = method
                .key
                .static_name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "method".to_string());

            if let Some(body) = &method.value.body {
                let body_str = slice_span(content, body.span);
                record_clone_digest(
                    &format!("{class_name}.{method_name}"),
                    offset_to_line(method.span.start),
                    body.span,
                    content,
                    rot,
                );

                let stmt_count = body.statements.len();
                let has_control_flow = body_str.contains("if ")
                    || body_str.contains("if(")
                    || body_str.contains("for ")
                    || body_str.contains("while ")
                    || body_str.contains("switch ")
                    || body_str.contains("try ");

                if method.r#static {
                    static_methods += 1;
                    if stmt_count <= 1 && !has_control_flow {
                        trivial_static_methods += 1;
                    }
                }

                // Detect 1-statement pure delegation `return this.delegate.foo(...)`
                if stmt_count == 1 && !has_control_flow {
                    let trimmed = body_str
                        .trim()
                        .trim_matches(|c| c == '{' || c == '}')
                        .trim();
                    if (trimmed.starts_with("return this.") || trimmed.starts_with("this."))
                        && trimmed.contains('(')
                    {
                        forwarding_methods += 1;
                    }
                }
            }
        }
    }

    if total_methods >= 3
        && static_methods == total_methods
        && trivial_static_methods * 10 >= total_methods * 6
    {
        rot.barrel_classes.push(BarrelClassFinding {
            class_name: class_name.to_string(),
            kind: "STATIC_BARREL_CLASS".to_string(),
            line,
            detail: format!(
                "Class `{class_name}` has {static_methods} static-only trivial wrapper methods ({trivial_static_methods}/{total_methods}); replace with direct module exports"
            ),
        });
    } else if total_methods >= 3 && forwarding_methods * 10 >= total_methods * 8 {
        rot.barrel_classes.push(BarrelClassFinding {
            class_name: class_name.to_string(),
            kind: "FORWARDING_BARREL_CLASS".to_string(),
            line,
            detail: format!(
                "Class `{class_name}` forwards {forwarding_methods}/{total_methods} methods 1-to-1 to a delegate (hollow proxy barrel)"
            ),
        });
    }
}

fn has_leading_deprecated_comment(content: &str, start_offset: u32) -> bool {
    let end = (start_offset as usize).min(content.len());
    let mut prefix = &content[..end];
    // Strip same-line modifiers (`export`, `default`, `async`, `declare`) before `start_offset`
    if let Some(nl) = prefix.rfind('\n') {
        let same_line = prefix[nl + 1..].trim();
        let only_mods = same_line
            .split_whitespace()
            .all(|w| matches!(w, "export" | "default" | "async" | "declare"));
        if !same_line.is_empty() && !only_mods {
            return same_line.contains("@deprecated")
                && (same_line.starts_with("/*") || same_line.starts_with("//"));
        }
        prefix = &prefix[..nl];
    } else {
        return prefix.contains("@deprecated")
            && (prefix.trim_start().starts_with("/*") || prefix.trim_start().starts_with("//"));
    }
    let mut in_block = false;
    for raw in prefix.lines().rev() {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        if in_block {
            if t.contains("@deprecated") {
                return true;
            }
            if t.contains("/*") {
                in_block = false;
            }
            continue;
        }
        if t.ends_with("*/") {
            if t.contains("@deprecated") {
                return true;
            }
            if !t.contains("/*") {
                in_block = true;
            }
            continue;
        }
        if t.starts_with("//") || t.starts_with('*') || t.starts_with('@') {
            if t.contains("@deprecated") {
                return true;
            }
            continue;
        }
        break;
    }
    false
}

fn check_deprecation_and_legacy(
    content: &str,
    start_offset: u32,
    name: &str,
    line: usize,
    rot: &mut FileRotFacts,
) {
    if has_leading_deprecated_comment(content, start_offset) {
        rot.legacy_sediment.push(LegacySedimentFinding {
            kind: "DEPRECATED_DECLARATION".to_string(),
            name: name.to_string(),
            line,
            detail: format!("Declaration `{name}` is marked `@deprecated`"),
        });
    }
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("legacy")
        || lower.ends_with("compat")
        || lower.ends_with("shim")
        || lower.ends_with("v1")
    {
        rot.legacy_sediment.push(LegacySedimentFinding {
            kind: "LEGACY_SHIM_NAME".to_string(),
            name: name.to_string(),
            line,
            detail: format!("Declaration `{name}` matches legacy/compat shim naming pattern"),
        });
    }
}

fn record_clone_digest(name: &str, line: usize, span: Span, content: &str, rot: &mut FileRotFacts) {
    let body = slice_span(content, span);
    if let Some((token_count, hash)) = compute_normalized_clone_hash(body, 22) {
        rot.function_clones.push(FunctionCloneDigest {
            name: name.to_string(),
            line,
            token_count,
            hash,
        });
    }
}

fn slice_span(content: &str, span: Span) -> &str {
    let s = (span.start as usize).min(content.len());
    let e = (span.end as usize).min(content.len());
    if s <= e && content.is_char_boundary(s) && content.is_char_boundary(e) {
        &content[s..e]
    } else {
        ""
    }
}

fn build_line_starts(content: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (i, b) in content.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

fn extract_dynamic_imports_and_metrics(
    content: &str,
    imports: &mut Vec<ParsedImport>,
    rot: &mut FileRotFacts,
    class_count: usize,
    mutable_top_level: Vec<(String, usize)>,
    metrics: &mut CodeMetrics,
) -> Option<CodeMetrics> {
    let mut line_count = 0usize;
    let mut code_lines = 0usize;
    let mut io_signals = 0usize;
    let mut logic_signals = 0usize;
    let mut cyclomatic = 1usize;
    let mut cognitive = 0usize;
    let mut brace_depth = 0usize;

    for (idx, line) in content.lines().enumerate() {
        let line_no = idx + 1;
        line_count = line_no;
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with('*')
            || trimmed.starts_with("/*")
        {
            continue;
        }
        code_lines += 1;

        if trimmed.contains("require(") {
            if let Some(pos) = trimmed.find("require(") {
                let after = &trimmed[pos + 8..];
                if let Some(spec) = extract_quoted_arg(after) {
                    imports.push(ParsedImport {
                        specifier: spec,
                        line: line_no,
                        is_type_only: false,
                        is_reexport: false,
                        is_mod_decl: false,
                    });
                }
            }
        }
        if trimmed.contains("import(") {
            if let Some(pos) = trimmed.find("import(") {
                let after = &trimmed[pos + 7..];
                if let Some(spec) = extract_quoted_arg(after) {
                    imports.push(ParsedImport {
                        specifier: spec,
                        line: line_no,
                        is_type_only: false,
                        is_reexport: false,
                        is_mod_decl: false,
                    });
                }
            }
        }

        if trimmed.contains("fs.")
            || trimmed.contains("fetch(")
            || trimmed.contains("axios")
            || trimmed.contains("child_process")
            || trimmed.contains("http.")
            || trimmed.contains("https.")
            || trimmed.contains("node:fs")
        {
            io_signals += 1;
        }
        if trimmed.starts_with("if ")
            || trimmed.starts_with("if(")
            || trimmed.starts_with("else if")
            || trimmed.starts_with("for ")
            || trimmed.starts_with("for(")
            || trimmed.starts_with("while ")
            || trimmed.starts_with("while(")
            || trimmed.starts_with("switch ")
            || trimmed.starts_with("case ")
            || trimmed.contains(" && ")
            || trimmed.contains(" || ")
        {
            logic_signals += 1;
            cyclomatic += 1;
            cognitive += 1 + brace_depth.min(6);
        }

        let opens = trimmed.bytes().filter(|&b| b == b'{').count();
        let closes = trimmed.bytes().filter(|&b| b == b'}').count();
        brace_depth = brace_depth.saturating_add(opens).saturating_sub(closes);
    }

    rot.legacy_sediment
        .extend(detect_commented_out_code(content));
    rot.legacy_sediment
        .extend(detect_unreachable_branches_and_tails(content));

    let denom = code_lines.max(1) as f64;
    let halstead_vol = (code_lines as f64 * 4.5).max(1.0) * (denom.ln() + 1.0);
    let mi = (171.0
        - 5.2 * halstead_vol.max(1.0).ln()
        - 0.23 * cyclomatic as f64
        - 16.2 * (code_lines.max(1) as f64).ln())
        * (100.0 / 171.0);

    metrics.line_count = line_count;
    metrics.code_lines = code_lines;
    metrics.io_signals = io_signals;
    metrics.logic_signals = logic_signals;
    metrics.io_entropy = (io_signals as f64 / denom).min(1.0);
    metrics.logic_density = (logic_signals as f64 / denom).min(1.0);
    metrics.cyclomatic_complexity = cyclomatic;
    metrics.cognitive_complexity = cognitive;
    metrics.halstead_volume = halstead_vol;
    metrics.maintainability_index = mi.clamp(0.0, 100.0);
    metrics.class_count = class_count;
    metrics.mutable_top_level_bindings = mutable_top_level;

    Some(metrics.clone())
}

fn extract_quoted_arg(s: &str) -> Option<String> {
    let t = s.trim_start();
    let quote = t.as_bytes().first().copied()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let rest = &t[1..];
    let end = rest.find(quote as char)?;
    Some(rest[..end].to_string())
}
} // mod oxc_impl

#[cfg(feature = "oxc")]
use oxc_impl::analyze_js_ts_inner;
