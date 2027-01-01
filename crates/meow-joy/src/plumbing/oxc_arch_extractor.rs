// [LAYER: PLUMBING]
//! Pure-Rust architectural fact extractor for JS/TS/JSX/TSX using the already-parsed `oxc` AST.
//! Extracts class/interface/enum inventory, per-function complexity & side-effect profiles,
//! persistent-state/cache records, framework signals, and dynamic-analysis uncertainty signals.
//! Zero double-parsing, 0% I/O.

use crate::plumbing::arch_extract_helpers::{
    build_function_record, detect_js_frameworks, is_generated_or_vendored_file,
    strip_literals_and_comments,
};
use crate::plumbing::arch_types::{
    ExtractedType, FileArchFacts, StateKind, StateRecord, TypeKind, UncertaintyKind,
    UncertaintySignal, VisibilityKind,
};
use oxc_ast::ast::{
    BindingPatternKind, Class, ClassElement, Declaration, ExportDefaultDeclarationKind, Expression,
    FormalParameters, Function, MethodDefinitionKind, Program, Statement, TSAccessibility,
    VariableDeclarationKind,
};
use oxc_span::{GetSpan, Span};
use std::collections::BTreeSet;

pub fn extract_oxc_arch_facts(
    relative_path: &str,
    extension: &str,
    content: &str,
    program: &Program<'_>,
    offset_to_line: &impl Fn(u32) -> usize,
) -> FileArchFacts {
    let language = match extension {
        ".ts" | ".tsx" | ".mts" | ".cts" => "typescript",
        _ => "javascript",
    }
    .to_string();

    let mut facts = FileArchFacts {
        language,
        framework_signals: detect_js_frameworks(content),
        is_generated_or_vendored: is_generated_or_vendored_file(relative_path, content),
        ..FileArchFacts::default()
    };

    for stmt in &program.body {
        match stmt {
            Statement::ExportNamedDeclaration(decl) => {
                if let Some(inner) = &decl.declaration {
                    visit_decl(
                        inner,
                        VisibilityKind::Public,
                        content,
                        offset_to_line,
                        &mut facts,
                    );
                }
            }
            Statement::ExportDefaultDeclaration(decl) => match &decl.declaration {
                ExportDefaultDeclarationKind::ClassDeclaration(cls) => {
                    visit_class(
                        cls,
                        VisibilityKind::Public,
                        content,
                        offset_to_line,
                        &mut facts,
                    );
                }
                ExportDefaultDeclarationKind::FunctionDeclaration(func) => {
                    visit_function(
                        func,
                        None,
                        VisibilityKind::Public,
                        false,
                        false,
                        content,
                        offset_to_line,
                        &mut facts,
                    );
                }
                _ => {}
            },
            _ => {
                if let Some(decl) = stmt.as_declaration() {
                    visit_decl(
                        decl,
                        VisibilityKind::Private,
                        content,
                        offset_to_line,
                        &mut facts,
                    );
                }
            }
        }
    }

    scan_js_uncertainties(content, &mut facts.uncertainties);
    facts
}

fn visit_decl(
    decl: &Declaration<'_>,
    vis: VisibilityKind,
    content: &str,
    offset_to_line: &impl Fn(u32) -> usize,
    facts: &mut FileArchFacts,
) {
    match decl {
        Declaration::ClassDeclaration(cls) => {
            visit_class(cls, vis, content, offset_to_line, facts);
        }
        Declaration::FunctionDeclaration(func) => {
            visit_function(
                func,
                None,
                vis,
                false,
                false,
                content,
                offset_to_line,
                facts,
            );
        }
        Declaration::TSInterfaceDeclaration(iface) => {
            let start_line = offset_to_line(iface.span.start);
            let end_line = offset_to_line(iface.span.end);
            let name = iface.id.name.as_str().to_string();
            let extends = iface
                .extends
                .iter()
                .map(|e| slice_span(content, e.span).trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            facts.types.push(ExtractedType {
                name,
                kind: TypeKind::Interface,
                visibility: vis,
                start_line,
                end_line,
                line_count: end_line.saturating_sub(start_line) + 1,
                extends,
                responsibility_tags: vec!["contract_interface".to_string()],
                ..ExtractedType::default()
            });
        }
        Declaration::TSEnumDeclaration(en) => {
            let start_line = offset_to_line(en.span.start);
            let end_line = offset_to_line(en.span.end);
            facts.types.push(ExtractedType {
                name: en.id.name.as_str().to_string(),
                kind: TypeKind::Enum,
                visibility: vis,
                start_line,
                end_line,
                line_count: end_line.saturating_sub(start_line) + 1,
                responsibility_tags: vec!["domain_model".to_string()],
                ..ExtractedType::default()
            });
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
                    if let Some(init) = &declarator.init {
                        match init {
                            Expression::ArrowFunctionExpression(arrow) => {
                                let body_str = slice_span(content, arrow.body.span);
                                let start_line = offset_to_line(declarator.span.start);
                                let end_line = offset_to_line(arrow.span.end);
                                let fn_rec = build_function_record(
                                    name,
                                    None,
                                    vis,
                                    arrow.r#async,
                                    false,
                                    false,
                                    start_line,
                                    end_line,
                                    count_params(&arrow.params),
                                    body_str,
                                );
                                facts.functions.push(fn_rec);
                            }
                            Expression::FunctionExpression(f) => {
                                visit_function(
                                    f,
                                    Some((&name, None)),
                                    vis,
                                    false,
                                    false,
                                    content,
                                    offset_to_line,
                                    facts,
                                );
                            }
                            _ => {
                                let init_str = slice_span(content, init.span());
                                maybe_record_state(
                                    &name,
                                    None,
                                    line,
                                    is_mutable,
                                    init_str,
                                    content,
                                    &mut facts.states,
                                );
                            }
                        }
                    } else if is_mutable {
                        maybe_record_state(&name, None, line, true, "", content, &mut facts.states);
                    }
                }
            }
        }
        _ => {}
    }
}

fn visit_class(
    cls: &Class<'_>,
    vis: VisibilityKind,
    content: &str,
    offset_to_line: &impl Fn(u32) -> usize,
    facts: &mut FileArchFacts,
) {
    let class_name = cls
        .id
        .as_ref()
        .map(|i| i.name.as_str().to_string())
        .unwrap_or_else(|| "AnonymousClass".to_string());
    let start_line = offset_to_line(cls.span.start);
    let end_line = offset_to_line(cls.span.end);

    let mut extends = Vec::new();
    if let Some(sup) = &cls.super_class {
        let s = slice_span(content, sup.span()).trim().to_string();
        if !s.is_empty() {
            extends.push(s);
        }
    }
    let implements: Vec<String> = cls
        .implements
        .iter()
        .map(|i| slice_span(content, i.span).trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let mut fields = Vec::new();
    let mut mutable_fields = Vec::new();
    let mut injected_deps = Vec::new();
    let mut composed_types = Vec::new();
    let mut method_names = Vec::new();
    let mut public_method_count = 0usize;
    let mut private_method_count = 0usize;
    let mut constructor_complexity = 0usize;
    let mut state_signals = BTreeSet::new();
    let mut cache_signals = BTreeSet::new();
    let mut persistence_signals = BTreeSet::new();
    let mut concurrency_signals = BTreeSet::new();
    let mut error_signals = BTreeSet::new();
    let mut resource_signals = BTreeSet::new();
    let mut resp_tags = BTreeSet::new();

    for element in &cls.body.body {
        match element {
            ClassElement::PropertyDefinition(prop) => {
                let prop_name = prop
                    .key
                    .static_name()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "field".to_string());
                fields.push(prop_name.clone());
                if !prop.readonly {
                    mutable_fields.push(prop_name.clone());
                }
                let prop_line = offset_to_line(prop.span.start);
                let prop_text = slice_span(content, prop.span);
                if let Some(ta) = &prop.type_annotation {
                    let ty = slice_span(content, ta.span)
                        .trim_start_matches(':')
                        .trim()
                        .to_string();
                    if !ty.is_empty() && ty.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                        composed_types.push(ty);
                    }
                }
                if let Some(sr) = classify_state_expr(
                    &prop_name,
                    Some(class_name.clone()),
                    prop_line,
                    !prop.readonly,
                    prop_text,
                    content,
                ) {
                    match sr.kind {
                        StateKind::Cache => {
                            cache_signals.insert(prop_name.clone());
                        }
                        StateKind::PersistentStore => {
                            persistence_signals.insert(prop_name.clone());
                        }
                        _ => {
                            state_signals.insert(prop_name.clone());
                        }
                    }
                    facts.states.push(sr);
                }
            }
            ClassElement::MethodDefinition(method) => {
                let m_name = method
                    .key
                    .static_name()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "method".to_string());
                let is_ctor = method.kind == MethodDefinitionKind::Constructor;
                let m_vis = match method.accessibility {
                    Some(TSAccessibility::Private) => VisibilityKind::Private,
                    Some(TSAccessibility::Protected) => VisibilityKind::Internal,
                    _ => {
                        if m_name.starts_with('_') || m_name.starts_with('#') {
                            VisibilityKind::Private
                        } else {
                            VisibilityKind::Public
                        }
                    }
                };
                if is_ctor {
                    for param in &method.value.params.items {
                        let p_text = slice_span(content, param.span);
                        if let Some(colon) = p_text.find(':') {
                            let ty = p_text[colon + 1..].trim().to_string();
                            if !ty.is_empty() {
                                injected_deps.push(ty);
                            }
                        }
                    }
                } else {
                    method_names.push(m_name.clone());
                    if matches!(m_vis, VisibilityKind::Public) {
                        public_method_count += 1;
                    } else {
                        private_method_count += 1;
                    }
                }

                let m_start = offset_to_line(method.span.start);
                let m_end = offset_to_line(method.span.end);
                let body_str = method
                    .value
                    .body
                    .as_ref()
                    .map(|b| slice_span(content, b.span))
                    .unwrap_or("");
                let fn_rec = build_function_record(
                    m_name,
                    Some(class_name.clone()),
                    m_vis,
                    method.value.r#async,
                    !is_ctor,
                    is_ctor,
                    m_start,
                    m_end,
                    count_params(&method.value.params),
                    body_str,
                );
                if is_ctor {
                    constructor_complexity = fn_rec.cyclomatic_complexity;
                }
                for op in &fn_rec.persistence_ops {
                    persistence_signals.insert(op.clone());
                }
                for op in &fn_rec.concurrency_ops {
                    concurrency_signals.insert(op.clone());
                }
                if fn_rec.error_path_count > 0 {
                    error_signals
                        .insert(format!("{}:{}paths", fn_rec.name, fn_rec.error_path_count));
                }
                for op in &fn_rec.resource_ops {
                    resource_signals.insert(op.clone());
                }
                for tag in &fn_rec.responsibility_tags {
                    resp_tags.insert(tag.clone());
                }
                facts.functions.push(fn_rec);
            }
            _ => {}
        }
    }

    if !mutable_fields.is_empty() {
        state_signals.insert(format!("mutable_fields:{}", mutable_fields.len()));
    }
    let kind = if class_name.ends_with("Service")
        || class_name.ends_with("Manager")
        || class_name.ends_with("Controller")
    {
        TypeKind::Service
    } else {
        TypeKind::Class
    };

    facts.types.push(ExtractedType {
        name: class_name,
        kind,
        visibility: vis,
        start_line,
        end_line,
        line_count: end_line.saturating_sub(start_line) + 1,
        extends,
        implements,
        composed_types: dedup_vec(composed_types),
        injected_deps: dedup_vec(injected_deps),
        fields,
        mutable_fields,
        public_method_count,
        private_method_count,
        constructor_complexity,
        method_names,
        state_signals: state_signals.into_iter().collect(),
        cache_signals: cache_signals.into_iter().collect(),
        persistence_signals: persistence_signals.into_iter().collect(),
        concurrency_signals: concurrency_signals.into_iter().collect(),
        error_handling_signals: error_signals.into_iter().collect(),
        resource_signals: resource_signals.into_iter().collect(),
        responsibility_tags: resp_tags.into_iter().collect(),
    });
}

#[allow(clippy::too_many_arguments)]
fn visit_function(
    func: &Function<'_>,
    override_name: Option<(&str, Option<String>)>,
    vis: VisibilityKind,
    is_method: bool,
    is_constructor: bool,
    content: &str,
    offset_to_line: &impl Fn(u32) -> usize,
    facts: &mut FileArchFacts,
) {
    let (name, owner) = match override_name {
        Some((n, o)) => (n.to_string(), o),
        None => (
            func.id
                .as_ref()
                .map(|i| i.name.as_str().to_string())
                .unwrap_or_else(|| "default".to_string()),
            None,
        ),
    };
    let start_line = offset_to_line(func.span.start);
    let end_line = offset_to_line(func.span.end);
    let body_str = func
        .body
        .as_ref()
        .map(|b| slice_span(content, b.span))
        .unwrap_or("");
    let fn_rec = build_function_record(
        name,
        owner,
        vis,
        func.r#async,
        is_method,
        is_constructor,
        start_line,
        end_line,
        count_params(&func.params),
        body_str,
    );
    facts.functions.push(fn_rec);
}

fn count_params(params: &FormalParameters<'_>) -> usize {
    params.items.len() + usize::from(params.rest.is_some())
}

fn maybe_record_state(
    name: &str,
    owner: Option<String>,
    line: usize,
    is_mutable: bool,
    init_str: &str,
    whole_file: &str,
    out: &mut Vec<StateRecord>,
) {
    if let Some(rec) = classify_state_expr(name, owner, line, is_mutable, init_str, whole_file) {
        out.push(rec);
    }
}

fn classify_state_expr(
    name: &str,
    owner_type: Option<String>,
    line: usize,
    is_mutable: bool,
    expr_str: &str,
    whole_file: &str,
) -> Option<StateRecord> {
    let lower = name.to_ascii_lowercase();
    let is_collection = expr_str.contains("new Map")
        || expr_str.contains("new Set")
        || expr_str.contains("new WeakMap")
        || expr_str.contains("[]")
        || expr_str.contains("{}");
    let is_store_init = expr_str.contains("localStorage")
        || expr_str.contains("indexedDB")
        || expr_str.contains("redis");
    let is_primitive_init = expr_str.trim().is_empty()
        || expr_str.trim() == "true"
        || expr_str.trim() == "false"
        || expr_str
            .trim()
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.');
    let kind = if lower.contains("cache") && (is_collection || is_store_init) {
        StateKind::Cache
    } else if (lower.contains("registry")
        || lower.contains("handlers")
        || lower.contains("plugins"))
        && is_collection
    {
        StateKind::Registry
    } else if (lower.contains("store") || lower.contains("db") || lower.contains("ledger"))
        && (is_collection || is_store_init)
    {
        StateKind::PersistentStore
    } else if is_collection && owner_type.is_none() {
        StateKind::StaticCollection
    } else if is_mutable && owner_type.is_none() && !is_primitive_init {
        StateKind::GlobalMutable
    } else {
        return None;
    };

    let (is_unbounded, has_eviction) = if is_collection {
        crate::plumbing::arch_extract_helpers::js_collection_is_unbounded(
            name, expr_str, whole_file,
        )
    } else {
        (false, false)
    };

    Some(StateRecord {
        name: name.to_string(),
        owner_type,
        line,
        kind,
        is_mutable,
        is_unbounded,
        has_eviction_or_cleanup: has_eviction,
        has_sync_primitive: whole_file.contains("Mutex") || whole_file.contains("Atomics"),
        detail: format!("State `{name}` detected in module/class scope"),
    })
}

fn scan_js_uncertainties(content: &str, out: &mut Vec<UncertaintySignal>) {
    for (idx, line) in content.lines().enumerate() {
        let raw_t = line.trim();
        let line_no = idx + 1;
        if raw_t.starts_with("//") || raw_t.starts_with('*') || raw_t.starts_with("/*") {
            continue;
        }
        let clean = strip_literals_and_comments(raw_t);
        let t = clean.trim();
        if t.contains("eval(") || t.contains("new Function(") {
            out.push(UncertaintySignal {
                line: line_no,
                kind: UncertaintyKind::EvalOrExec,
                detail: "Dynamic code evaluation (`eval`/`new Function`) defeats static call graph"
                    .to_string(),
            });
        } else if t.contains("Reflect.")
            || t.contains("new Proxy(")
            || t.contains("Object.defineProperty")
        {
            out.push(UncertaintySignal {
                line: line_no,
                kind: UncertaintyKind::Reflection,
                detail: "Reflection/Proxy metaprogramming introduces unresolved dispatch"
                    .to_string(),
            });
        } else if (raw_t.contains("import(") || raw_t.contains("require("))
            && !raw_t.contains("import(\"")
            && !raw_t.contains("import('")
            && !raw_t.contains("require(\"")
            && !raw_t.contains("require('")
        {
            out.push(UncertaintySignal {
                line: line_no,
                kind: UncertaintyKind::DynamicImport,
                detail: "Non-literal dynamic import/require target cannot be statically resolved"
                    .to_string(),
            });
        }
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

fn dedup_vec(v: Vec<String>) -> Vec<String> {
    let set: BTreeSet<String> = v.into_iter().collect();
    set.into_iter().collect()
}
