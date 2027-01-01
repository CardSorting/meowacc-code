// [LAYER: PLUMBING]
//! Shared pure architectural extraction helpers for AST and polyglot analyzers:
//! function complexity/side-effect profiling, call token extraction, responsibility tagging,
//! framework detection, and generated/vendored file detection.

use crate::plumbing::arch_types::{ExtractedFunction, VisibilityKind};
use crate::plumbing::rot_healer::compute_normalized_clone_hash;
use std::collections::BTreeSet;

#[cfg(feature = "oxc")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_function_record(
    name: String,
    owner_type: Option<String>,
    visibility: VisibilityKind,
    is_async: bool,
    is_method: bool,
    is_constructor: bool,
    start_line: usize,
    end_line: usize,
    param_count: usize,
    body: &str,
) -> ExtractedFunction {
    let qualified_name = match &owner_type {
        Some(owner) => format!("{owner}.{name}"),
        None => name.clone(),
    };
    let line_count = end_line.saturating_sub(start_line) + 1;

    let mut cyclomatic = 1usize;
    let mut cognitive = 0usize;
    let mut max_nesting = 0usize;
    let mut brace_depth = 0usize;
    let mut branch_count = 0usize;
    let mut error_path_count = 0usize;
    let mut return_count = 0usize;
    let mut local_var_count = 0usize;
    let mut allocation_signals = 0usize;

    let mut calls = BTreeSet::new();
    let mut mutable_state_accesses = BTreeSet::new();
    let mut global_state_accesses = BTreeSet::new();
    let mut io_ops = BTreeSet::new();
    let mut persistence_ops = BTreeSet::new();
    let mut concurrency_ops = BTreeSet::new();
    let mut blocking_ops = BTreeSet::new();
    let mut resource_ops = BTreeSet::new();
    let mut uncertainty_signals = BTreeSet::new();

    for raw_line in body.lines() {
        let clean = strip_literals_and_comments(raw_line);
        let t = clean.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("let ") || t.starts_with("const ") || t.starts_with("var ") {
            local_var_count += 1;
        }
        if t.starts_with("return ") || t == "return;" || t == "return" {
            return_count += 1;
        }
        if t.contains("throw ")
            || t.contains("catch ")
            || t.contains("catch(")
            || t.contains(".reject(")
        {
            error_path_count += 1;
        }
        if t.contains("new Map")
            || t.contains("new Set")
            || t.contains("new Array")
            || t.contains("Buffer.alloc")
            || t.contains(".map(")
            || t.contains(".slice(")
        {
            allocation_signals += 1;
        }

        let is_branch = t.starts_with("if ")
            || t.starts_with("if(")
            || t.starts_with("else if")
            || t.starts_with("for ")
            || t.starts_with("for(")
            || t.starts_with("while ")
            || t.starts_with("while(")
            || t.starts_with("switch ")
            || t.starts_with("case ")
            || t.contains(" ? ");
        if is_branch {
            branch_count += 1;
            cyclomatic += 1;
            cognitive += 1 + brace_depth.min(8);
        }
        if t.contains(" && ") || t.contains(" || ") || t.contains(" ?? ") {
            cyclomatic += 1;
            cognitive += 1;
        }

        extract_call_tokens(t, &mut calls);

        if t.contains("this.") && t.contains('=') && !t.contains("==") && !t.contains("===") {
            mutable_state_accesses.insert("this_field_mutation".to_string());
        }
        if t.contains("globalThis") || t.contains("window.") || t.contains("process.env") {
            global_state_accesses.insert("global_env_access".to_string());
        }
        for (pat, label) in [
            ("fs.", "filesystem"),
            ("node:fs", "filesystem"),
            ("fetch(", "network_http"),
            ("axios", "network_http"),
            ("http.", "network_http"),
            ("https.", "network_http"),
            ("child_process", "subprocess"),
            ("exec(", "subprocess"),
            ("spawn(", "subprocess"),
        ] {
            if t.contains(pat) {
                io_ops.insert(label.to_string());
            }
        }
        for (pat, label) in [
            ("localStorage", "storage"),
            ("indexedDB", "storage"),
            ("sqlite", "database"),
            ("prisma", "database"),
            ("sql", "database"),
            ("redis", "cache_store"),
            ("writeFile", "file_persistence"),
            ("readFile", "file_persistence"),
        ] {
            if t.contains(pat) {
                persistence_ops.insert(label.to_string());
            }
        }
        for (pat, label) in [
            ("Promise.all", "async_fanout"),
            ("Promise.race", "async_race"),
            ("Worker(", "worker_thread"),
            ("Atomics.", "atomics"),
            ("SharedArrayBuffer", "shared_memory"),
        ] {
            if t.contains(pat) {
                concurrency_ops.insert(label.to_string());
            }
        }
        for (pat, label) in [
            ("Sync(", "sync_io"),
            ("execSync", "sync_subprocess"),
            ("readFileSync", "sync_fs"),
            ("writeFileSync", "sync_fs"),
        ] {
            if t.contains(pat) {
                blocking_ops.insert(label.to_string());
            }
        }
        for (pat, label) in [
            (".close(", "resource_release"),
            (".dispose(", "resource_release"),
            ("open(", "resource_acquire"),
            ("connect(", "connection_acquire"),
        ] {
            if t.contains(pat) {
                resource_ops.insert(label.to_string());
            }
        }
        if t.contains("eval(")
            || t.contains("Reflect.")
            || t.contains("import(")
            || t.contains("new Proxy")
        {
            uncertainty_signals.insert("dynamic_runtime_construct".to_string());
        }

        let opens = t.bytes().filter(|&b| b == b'{').count();
        let closes = t.bytes().filter(|&b| b == b'}').count();
        brace_depth = brace_depth.saturating_add(opens).saturating_sub(closes);
        if brace_depth > max_nesting {
            max_nesting = brace_depth;
        }
    }

    let is_recursive = calls.contains(&name) || calls.contains(&qualified_name);
    let responsibility_tags = infer_responsibility_tags(
        &name,
        &io_ops,
        &persistence_ops,
        &concurrency_ops,
        &mutable_state_accesses,
        &calls,
        branch_count,
    );
    let normalized_behavior_hash = compute_normalized_clone_hash(body, 16).map(|(_, h)| h);

    ExtractedFunction {
        name,
        qualified_name,
        owner_type,
        visibility,
        is_async,
        is_method,
        is_constructor,
        start_line,
        end_line,
        line_count,
        param_count,
        local_var_count,
        cyclomatic_complexity: cyclomatic,
        cognitive_complexity: cognitive,
        max_nesting_depth: max_nesting,
        branch_count,
        error_path_count,
        return_count,
        is_recursive,
        calls: calls.into_iter().collect(),
        mutable_state_accesses: mutable_state_accesses.into_iter().collect(),
        global_state_accesses: global_state_accesses.into_iter().collect(),
        io_ops: io_ops.into_iter().collect(),
        persistence_ops: persistence_ops.into_iter().collect(),
        concurrency_ops: concurrency_ops.into_iter().collect(),
        blocking_ops: blocking_ops.into_iter().collect(),
        allocation_signals,
        resource_ops: resource_ops.into_iter().collect(),
        responsibility_tags,
        uncertainty_signals: uncertainty_signals.into_iter().collect(),
        normalized_behavior_hash,
    }
}

pub(crate) fn extract_call_tokens(line: &str, out: &mut BTreeSet<String>) {
    let bytes = line.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'(' && idx > 0 {
            let mut start = idx;
            while start > 0 {
                let c = bytes[start - 1];
                if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' {
                    start -= 1;
                } else {
                    break;
                }
            }
            if start < idx {
                let ident = &line[start..idx];
                if !matches!(
                    ident,
                    "if" | "for"
                        | "while"
                        | "switch"
                        | "catch"
                        | "return"
                        | "typeof"
                        | "sizeof"
                        | "match"
                ) && ident.len() >= 2
                {
                    out.insert(ident.to_string());
                }
            }
        }
    }
}

pub(crate) fn infer_responsibility_tags(
    name: &str,
    io_ops: &BTreeSet<String>,
    persistence_ops: &BTreeSet<String>,
    concurrency_ops: &BTreeSet<String>,
    mutable_state: &BTreeSet<String>,
    calls: &BTreeSet<String>,
    branch_count: usize,
) -> Vec<String> {
    let mut tags = BTreeSet::new();
    let lower = name.to_ascii_lowercase();
    if !io_ops.is_empty() {
        tags.insert("io_execution".to_string());
    }
    if !persistence_ops.is_empty()
        || ((!io_ops.is_empty() || !persistence_ops.is_empty())
            && (lower.contains("save") || lower.contains("load") || lower.contains("persist")))
    {
        tags.insert("persistence".to_string());
    }
    const CONTAINS_TAGS: &[(&[&str], &str)] = &[
        (
            &["seatbelt", "redact", "sanitize", "guard"],
            "security_sandbox",
        ),
        (
            &["tarjan", "blast_radius", "articulation", "csr"],
            "graph_topology",
        ),
        (
            &["heal", "remediat", "rollback", "patch"],
            "remediation_healing",
        ),
        (&["cache", "memo"], "caching"),
    ];
    for (needles, tag) in CONTAINS_TAGS {
        if needles.iter().any(|n| lower.contains(n)) {
            tags.insert((*tag).to_string());
        }
    }
    const PREFIX_TAGS: &[(&[&str], &str)] = &[
        (&["format", "render"], "presentation_formatting"),
        (&["validate", "check", "verify"], "validation"),
        (&["parse", "extract", "scan"], "parsing_extraction"),
    ];
    for (prefixes, tag) in PREFIX_TAGS {
        if prefixes.iter().any(|p| lower.starts_with(p)) {
            tags.insert((*tag).to_string());
        }
    }
    if lower.contains("display") {
        tags.insert("presentation_formatting".to_string());
    }
    if !concurrency_ops.is_empty() {
        tags.insert("concurrency".to_string());
    }
    if !mutable_state.is_empty() {
        tags.insert("state_mutation".to_string());
    }
    if calls.len() >= 6 && branch_count <= 2 {
        tags.insert("orchestration".to_string());
    } else if branch_count >= 4 {
        tags.insert("decision_logic".to_string());
    }
    if tags.is_empty() {
        tags.insert("computation".to_string());
    }
    tags.into_iter().collect()
}

pub(crate) fn detect_js_frameworks(content: &str) -> Vec<String> {
    let mut f = Vec::new();
    for (needle, label) in [
        ("from 'react'", "react"),
        ("from \"react\"", "react"),
        ("from 'next", "nextjs"),
        ("from \"next", "nextjs"),
        ("express(", "express"),
        ("fastify(", "fastify"),
        ("@Injectable(", "nestjs"),
        ("Cloudflare", "cloudflare-workers"),
    ] {
        if content.contains(needle) && !f.contains(&label.to_string()) {
            f.push(label.to_string());
        }
    }
    f
}

pub(crate) fn is_generated_or_vendored_file(relative_path: &str, content: &str) -> bool {
    let lower = relative_path.to_ascii_lowercase();
    if lower.contains("/vendor/")
        || lower.starts_with("vendor/")
        || lower.contains("/generated/")
        || lower.ends_with(".pb.ts")
        || lower.ends_with(".pb.go")
        || lower.ends_with(".g.rs")
    {
        return true;
    }
    let head: String = content.lines().take(10).collect::<Vec<_>>().join("\n");
    head.contains("@generated")
        || head.contains("DO NOT EDIT")
        || head.contains("Code generated by")
}

/// Strips string/char literals and `//` or inline `/* ... */` comments so brace counting
/// and keyword scans never fire on literal patterns like `'{'`, `"fs::"`, or `// eval(`.
/// Preserves Rust lifetimes (`'a`, `'static`) by only treating `'x'` or `'\x'` as char literals.
pub(crate) fn strip_literals_and_comments(line: &str) -> String {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;
    while i < len {
        let b = bytes[i];
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            break;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            out.push(' ');
            continue;
        }
        if b == b'"' || b == b'`' {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push(' ');
            continue;
        }
        if b == b'\'' {
            if i + 2 < len && bytes[i + 1] != b'\\' && bytes[i + 2] == b'\'' {
                i += 3;
                out.push(' ');
                continue;
            }
            if i + 3 < len && bytes[i + 1] == b'\\' && bytes[i + 3] == b'\'' {
                i += 4;
                out.push(' ');
                continue;
            }
        }
        if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

pub(crate) fn brace_delta(s: &str) -> (usize, usize) {
    let clean = strip_literals_and_comments(s);
    let o = clean.bytes().filter(|&b| b == b'{').count();
    let c = clean.bytes().filter(|&b| b == b'}').count();
    (o, c)
}

fn is_rust_self_mutation(t: &str) -> bool {
    if let Some(pos) = t.find("self.") {
        // Direct field assignment: `self.field = ...`, `self.field += ...` (self. must be on LHS)
        for op in [" = ", " += ", " -= ", " *= "] {
            if let Some(eq_pos) = t.find(op) {
                if pos < eq_pos && !t[..eq_pos].trim_start().starts_with("let ") {
                    return true;
                }
            }
        }
        let after = &t[pos + 5..];
        for mut_call in [
            ".push(",
            ".push_str(",
            ".insert(",
            ".remove(",
            ".clear(",
            ".retain(",
            ".pop(",
            ".extend(",
        ] {
            if after.contains(mut_call) {
                return true;
            }
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn analyze_rust_fn_body(
    name: String,
    owner_type: Option<String>,
    visibility: VisibilityKind,
    is_async: bool,
    is_method: bool,
    is_constructor: bool,
    start_line: usize,
    end_line: usize,
    param_count: usize,
    body: &str,
) -> ExtractedFunction {
    let qualified_name = match &owner_type {
        Some(o) => format!("{o}::{name}"),
        None => name.clone(),
    };
    let mut cyclomatic = 1usize;
    let mut cognitive = 0usize;
    let mut max_nesting = 0usize;
    let mut depth = 0usize;
    let mut branch_count = 0usize;
    let mut error_path_count = 0usize;
    let mut return_count = 0usize;
    let mut local_var_count = 0usize;
    let mut allocation_signals = 0usize;
    let mut calls = BTreeSet::new();
    let mut mutable_state = BTreeSet::new();
    let mut global_state = BTreeSet::new();
    let mut io_ops = BTreeSet::new();
    let mut persistence_ops = BTreeSet::new();
    let mut concurrency_ops = BTreeSet::new();
    let mut blocking_ops = BTreeSet::new();
    let mut resource_ops = BTreeSet::new();
    let mut uncertainty_signals = BTreeSet::new();

    for (line_idx, raw) in body.lines().enumerate() {
        let clean = strip_literals_and_comments(raw);
        let t = clean.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("let ") {
            local_var_count += 1;
        }
        if t.starts_with("return ") || t == "return;" {
            return_count += 1;
        }
        if t.contains("Err(")
            || t.contains("?")
            || t.contains("panic!")
            || t.contains(".unwrap(")
            || t.contains(".expect(")
        {
            error_path_count += 1;
        }
        if t.contains("Vec::new")
            || t.contains("HashMap::")
            || t.contains(".to_string()")
            || t.contains(".clone()")
        {
            allocation_signals += 1;
        }
        if t.starts_with("if ")
            || t.starts_with("else if ")
            || t.starts_with("for ")
            || t.starts_with("while ")
            || t.starts_with("match ")
            || t.contains(" => ")
        {
            branch_count += 1;
            cyclomatic += 1;
            cognitive += 1 + depth.min(8);
        }
        if t.contains(" && ") || t.contains(" || ") {
            cyclomatic += 1;
            cognitive += 1;
        }
        if line_idx > 0 {
            extract_call_tokens(t, &mut calls);
        }
        if is_rust_self_mutation(t) {
            mutable_state.insert("self_mutation".to_string());
        }
        if t.contains("env::var") || t.contains("STATIC") {
            global_state.insert("env_or_static".to_string());
        }
        if t.contains("fs::")
            || t.contains("File::")
            || t.contains("Command::new")
            || t.contains("TcpStream")
        {
            io_ops.insert("system_io".to_string());
        }
        if t.contains("bincode::")
            || t.contains("serde_json::to_writer")
            || t.contains("serde_json::from_reader")
            || t.contains("fs::write")
            || t.contains("fs::read")
            || t.contains("File::create")
            || t.contains("File::open")
            || t.contains("sqlx::")
            || t.contains("rusqlite::")
        {
            persistence_ops.insert("disk_persistence".to_string());
        }
        if t.contains("par_iter")
            || t.contains("thread::")
            || t.contains("Atomic")
            || t.contains("Mutex")
            || t.contains("tokio::")
        {
            concurrency_ops.insert("parallel_or_sync".to_string());
        }
        if t.contains(".lock(")
            || t.contains("lock_exclusive")
            || t.contains("sleep(")
            || t.contains(".output()")
        {
            blocking_ops.insert("blocking_call".to_string());
        }
        if t.contains("File::open") || t.contains("File::create") || t.contains("unlock") {
            resource_ops.insert("file_or_lock_handle".to_string());
        }
        if t.contains("dyn ") {
            uncertainty_signals.insert("dynamic_dispatch".to_string());
        }
        let (o, c) = brace_delta(t);
        depth = depth.saturating_add(o).saturating_sub(c);
        max_nesting = max_nesting.max(depth);
    }

    let is_recursive = calls.contains(&name);
    let responsibility_tags = infer_responsibility_tags(
        &name,
        &io_ops,
        &persistence_ops,
        &concurrency_ops,
        &mutable_state,
        &calls,
        branch_count,
    );
    let normalized_behavior_hash = compute_normalized_clone_hash(body, 16).map(|(_, h)| h);

    ExtractedFunction {
        name,
        qualified_name,
        owner_type,
        visibility,
        is_async,
        is_method,
        is_constructor,
        start_line,
        end_line,
        line_count: end_line.saturating_sub(start_line) + 1,
        param_count,
        local_var_count,
        cyclomatic_complexity: cyclomatic,
        cognitive_complexity: cognitive,
        max_nesting_depth: max_nesting,
        branch_count,
        error_path_count,
        return_count,
        is_recursive,
        calls: calls.into_iter().collect(),
        mutable_state_accesses: mutable_state.into_iter().collect(),
        global_state_accesses: global_state.into_iter().collect(),
        io_ops: io_ops.into_iter().collect(),
        persistence_ops: persistence_ops.into_iter().collect(),
        concurrency_ops: concurrency_ops.into_iter().collect(),
        blocking_ops: blocking_ops.into_iter().collect(),
        allocation_signals,
        resource_ops: resource_ops.into_iter().collect(),
        responsibility_tags,
        uncertainty_signals: uncertainty_signals.into_iter().collect(),
        normalized_behavior_hash,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn analyze_generic_fn_body(
    name: String,
    owner_type: Option<String>,
    visibility: VisibilityKind,
    is_async: bool,
    is_method: bool,
    is_constructor: bool,
    start_line: usize,
    end_line: usize,
    param_count: usize,
    body: &str,
) -> ExtractedFunction {
    let qualified_name = match &owner_type {
        Some(o) => format!("{o}.{name}"),
        None => name.clone(),
    };
    let mut cyclomatic = 1usize;
    let mut cognitive = 0usize;
    let mut branch_count = 0usize;
    let mut error_path_count = 0usize;
    let mut calls = BTreeSet::new();
    let mut io_ops = BTreeSet::new();
    let mut persistence_ops = BTreeSet::new();

    for (line_idx, raw) in body.lines().enumerate() {
        let clean = strip_literals_and_comments(raw);
        let t = clean.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("if ")
            || t.starts_with("elif ")
            || t.starts_with("for ")
            || t.starts_with("while ")
        {
            branch_count += 1;
            cyclomatic += 1;
            cognitive += 1;
        }
        if t.contains("raise ")
            || t.contains("except")
            || t.contains("err != nil")
            || t.contains("throw ")
        {
            error_path_count += 1;
        }
        if t.contains("open(")
            || t.contains("os.")
            || t.contains("http.")
            || t.contains("requests.")
        {
            io_ops.insert("system_io".to_string());
        }
        if t.contains("sql") || t.contains("json.dump") || t.contains("write(") {
            persistence_ops.insert("persistence".to_string());
        }
        if line_idx > 0 {
            extract_call_tokens(t, &mut calls);
        }
    }

    let tags = infer_responsibility_tags(
        &name,
        &io_ops,
        &persistence_ops,
        &BTreeSet::new(),
        &BTreeSet::new(),
        &calls,
        branch_count,
    );
    ExtractedFunction {
        name: name.clone(),
        qualified_name,
        owner_type,
        visibility,
        is_async,
        is_method,
        is_constructor,
        start_line,
        end_line,
        line_count: end_line.saturating_sub(start_line) + 1,
        param_count,
        cyclomatic_complexity: cyclomatic,
        cognitive_complexity: cognitive,
        branch_count,
        error_path_count,
        is_recursive: calls.contains(&name),
        calls: calls.into_iter().collect(),
        io_ops: io_ops.into_iter().collect(),
        persistence_ops: persistence_ops.into_iter().collect(),
        responsibility_tags: tags,
        normalized_behavior_hash: compute_normalized_clone_hash(body, 16).map(|(_, h)| h),
        ..ExtractedFunction::default()
    }
}

pub(crate) fn parse_go_receiver_type(recv_inner: &str) -> Option<String> {
    let ty_part = recv_inner
        .split_whitespace()
        .last()?
        .trim_start_matches('*');
    let end = ty_part
        .bytes()
        .take_while(|&b| b.is_ascii_alphanumeric() || b == b'_')
        .count();
    if end > 0 {
        Some(ty_part[..end].to_string())
    } else {
        None
    }
}

pub(crate) fn classify_go_state_record(
    name: &str,
    owner: Option<String>,
    line: usize,
    ty_or_rhs: &str,
    whole_file: &str,
) -> Option<crate::plumbing::arch_types::StateRecord> {
    use crate::plumbing::arch_types::{StateKind, StateRecord};
    let is_map = ty_or_rhs.contains("map[") || ty_or_rhs.contains("sync.Map");
    let has_sync = ty_or_rhs.contains("sync.Mutex")
        || ty_or_rhs.contains("sync.RWMutex")
        || ty_or_rhs.contains("sync.Map");
    if !is_map && !has_sync {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    let kind = if lower.contains("cache") {
        StateKind::Cache
    } else if lower.contains("registry") {
        StateKind::Registry
    } else if lower.contains("store") {
        StateKind::PersistentStore
    } else {
        StateKind::SharedState
    };
    let has_eviction = whole_file.contains("delete(")
        || whole_file.contains("evict")
        || whole_file.contains("Clear");
    Some(StateRecord {
        name: name.to_string(),
        owner_type: owner,
        line,
        kind,
        is_mutable: true,
        is_unbounded: is_map && !has_eviction,
        has_eviction_or_cleanup: has_eviction,
        has_sync_primitive: has_sync,
        detail: format!("Go state `{name}` ({ty_or_rhs})"),
    })
}

pub(crate) fn classify_python_state_record(
    trimmed: &str,
    line: usize,
    whole_file: &str,
) -> Option<crate::plumbing::arch_types::StateRecord> {
    use crate::plumbing::arch_types::{StateKind, StateRecord};
    let (lhs, rhs) = trimmed.split_once('=')?;
    let name = lhs.trim();
    if name.is_empty()
        || name.contains('.')
        || name.contains('[')
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }
    let rhs_t = rhs.trim();
    let is_coll = rhs_t.starts_with('{')
        || rhs_t.starts_with('[')
        || rhs_t.starts_with("dict(")
        || rhs_t.starts_with("set(");
    if !is_coll {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    let kind = if lower.contains("cache") {
        StateKind::Cache
    } else if lower.contains("registry") {
        StateKind::Registry
    } else if lower.contains("store") {
        StateKind::PersistentStore
    } else {
        return None;
    };
    let has_eviction = whole_file.contains(".clear(")
        || whole_file.contains(".pop(")
        || whole_file.contains("del ")
        || whole_file.contains("evict");
    Some(StateRecord {
        name: name.to_string(),
        owner_type: None,
        line,
        kind,
        is_mutable: true,
        is_unbounded: !has_eviction,
        has_eviction_or_cleanup: has_eviction,
        has_sync_primitive: whole_file.contains("Lock(") || whole_file.contains("RLock("),
        detail: format!("Python module state `{name}`"),
    })
}

#[cfg(feature = "oxc")]
fn contains_sym_call(source: &str, symbol_name: &str, suffixes: &[&str]) -> bool {
    if symbol_name.is_empty() {
        return false;
    }
    for sfx in suffixes {
        let direct = format!("{symbol_name}{sfx}");
        let on_this = format!("this.{symbol_name}{sfx}");
        if source.contains(&direct) || source.contains(&on_this) {
            return true;
        }
    }
    false
}

#[cfg(feature = "oxc")]
fn contains_sym_bracket_assign(source: &str, symbol_name: &str) -> bool {
    for prefix in [format!("{symbol_name}["), format!("this.{symbol_name}[")] {
        let mut rest = source;
        while let Some(pos) = rest.find(&prefix) {
            let after = &rest[pos + prefix.len()..];
            if let Some(close) = after.find(']') {
                let tail = after[close + 1..].trim_start();
                if tail.starts_with('=') && !tail.starts_with("==") {
                    return true;
                }
            }
            rest = &rest[pos + prefix.len()..];
        }
    }
    false
}

/// Evaluates whether a JS/TS collection state variable is genuinely unbounded,
/// using symbol-scoped mutation and eviction checks (ignoring frozen/read-only
/// lookup tables and preventing unrelated `.delete(` calls from masking leaks).
#[cfg(feature = "oxc")]
pub(crate) fn js_collection_is_unbounded(
    symbol_name: &str,
    init_expr: &str,
    full_source: &str,
) -> (bool, bool) {
    if init_expr.contains("Object.freeze(")
        || init_expr.contains("as const")
        || init_expr.contains("new WeakMap")
        || init_expr.contains("new WeakSet")
    {
        return (false, true);
    }
    let sym_mutated = contains_sym_call(
        full_source,
        symbol_name,
        &[".set(", ".add(", ".push(", ".unshift(", ".splice("],
    ) || contains_sym_bracket_assign(full_source, symbol_name);
    if !sym_mutated {
        return (false, false);
    }

    let sym_evicted = contains_sym_call(
        full_source,
        symbol_name,
        &[".delete(", ".clear(", ".shift(", ".pop(", ".splice("],
    );
    let has_sym_size_cap = (full_source.contains(&format!("{symbol_name}.size"))
        || full_source.contains(&format!("{symbol_name}.length"))
        || full_source.contains(&format!("this.{symbol_name}.size"))
        || full_source.contains(&format!("this.{symbol_name}.length")))
        && (full_source.contains(">=")
            || full_source.contains(">")
            || full_source.contains("maxSize")
            || full_source.contains("MAX_")
            || full_source.contains("evict")
            || full_source.contains("prune")
            || full_source.contains("ttl"));
    let bounded_init = init_expr.contains("LruCache")
        || init_expr.contains("BoundedMap")
        || init_expr.contains("BoundedCache");
    let has_eviction = sym_evicted || has_sym_size_cap || bounded_init;
    (!has_eviction, has_eviction)
}

/// Evaluates whether a Rust `static` declaration is an unbounded mutable collection,
/// ignoring immutable `OnceLock`/`LazyLock` lookup tables and recognizing `.pop_front`/`.drain`.
pub(crate) fn rust_static_is_unbounded(
    decl_line: &str,
    _symbol_name: &str,
    full_source: &str,
) -> (bool, bool) {
    let has_interior_mut = decl_line.contains("static mut ")
        || decl_line.contains("Mutex")
        || decl_line.contains("RwLock")
        || decl_line.contains("RefCell")
        || decl_line.contains("DashMap")
        || decl_line.contains("Atomic");
    if !has_interior_mut {
        return (false, false);
    }
    let is_collection = decl_line.contains("HashMap")
        || decl_line.contains("BTreeMap")
        || decl_line.contains("HashSet")
        || decl_line.contains("BTreeSet")
        || decl_line.contains("Vec<")
        || decl_line.contains("VecDeque<");
    if !is_collection {
        return (false, false);
    }
    let has_eviction = full_source.contains(".clear(")
        || full_source.contains(".remove(")
        || full_source.contains(".retain(")
        || full_source.contains(".truncate(")
        || full_source.contains(".pop_front(")
        || full_source.contains(".pop_back(")
        || full_source.contains(".pop(")
        || full_source.contains(".drain(")
        || full_source.contains("LruCache")
        || full_source.contains("Bounded")
        || full_source.contains("evict");
    (!has_eviction, has_eviction)
}
