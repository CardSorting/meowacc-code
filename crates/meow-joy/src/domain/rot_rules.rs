// [LAYER: DOMAIN]
//! Pure Domain Repo Rot & Sediment Forensic Engine (`rot_rules`).
//! Performs dead-import-transparent reachability (`SPI-115`), barrel-transparent symbol liveness
//! (`SPI-103`, `SPI-116`), cross-module silent clone clustering (`SPI-109`), and Repo Rot Index scoring.
//! Hard Invariant: 0% I/O.

use crate::domain::joy_rules::{explain_rule, stable_finding_id};
use crate::domain::models::{DeadFeatureIsland, Diagnostic, RotSummary, Severity, StabilityConfig};
use crate::plumbing::code_types::FileAnalysis;
use crate::plumbing::path_utils::{
    is_barrel_file_name, is_entrypoint_script_path, is_example_or_doc_path, is_test_file_path,
    normalize_slashes,
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct ResolvedEdge {
    pub from: usize,
    pub to: usize,
    pub specifier: String,
    pub is_reexport: bool,
    pub is_live: bool,
}

#[derive(Debug, Clone)]
pub struct WorkspaceRotOutcome {
    pub summary: RotSummary,
    pub diagnostics: Vec<Diagnostic>,
}

const CODE_EXTENSIONS: &[&str] = &[
    ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs", ".py", ".go", ".rs",
];

pub fn is_code_file(ext: &str) -> bool {
    CODE_EXTENSIONS.contains(&ext)
}

pub fn is_file_local_rot_code(code: &str) -> bool {
    matches!(code, "SPI-112" | "SPI-113" | "SPI-114" | "SPI-116")
}

pub fn is_rot_code(code: &str) -> bool {
    matches!(
        code,
        "SPI-103" | "SPI-109" | "SPI-112" | "SPI-113" | "SPI-114" | "SPI-115" | "SPI-116"
    )
}

pub fn analyze_workspace_rot(
    analyses: &[FileAnalysis],
    edges: &[ResolvedEdge],
    package_entry_points: &[String],
    config: &StabilityConfig,
    is_zenith: bool,
    rot_local_only: bool,
) -> WorkspaceRotOutcome {
    let n = analyses.len();
    let severity = if is_zenith {
        Severity::Error
    } else {
        Severity::Warning
    };
    let local_severity = if is_zenith || rot_local_only {
        Severity::Error
    } else {
        Severity::Warning
    };

    let mut path_to_idx: FxHashMap<&str, usize> = FxHashMap::default();
    for (i, a) in analyses.iter().enumerate() {
        path_to_idx.insert(a.relative_path.as_str(), i);
    }

    // Build live outgoing & incoming adjacency lists
    let mut live_out: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut live_in: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut all_edges_from: Vec<Vec<&ResolvedEdge>> = vec![Vec::new(); n];
    let mut live_imported_symbols: Vec<FxHashSet<String>> = vec![FxHashSet::default(); n];
    let mut wildcard_consumed: Vec<bool> = vec![false; n];

    for edge in edges {
        all_edges_from[edge.from].push(edge);
        if edge.is_live {
            live_out[edge.from].push(edge.to);
            live_in[edge.to].push(edge.from);

            let src_rot = &analyses[edge.from].rot;
            if let Some(syms) = src_rot.live_symbols_by_specifier.get(&edge.specifier) {
                for s in syms {
                    if s == "*" {
                        wildcard_consumed[edge.to] = true;
                    } else {
                        live_imported_symbols[edge.to].insert(s.clone());
                    }
                }
            } else if !edge.is_reexport {
                // Polyglot or dynamic import without per-symbol table conservatively marks wildcard consumed
                wildcard_consumed[edge.to] = true;
            }
        }
    }

    // Identify production & test entrypoints
    let mut prod_seeds: Vec<usize> = Vec::new();
    let mut test_seeds: Vec<usize> = Vec::new();

    let comp_roots: FxHashSet<String> = config
        .composition_roots
        .iter()
        .map(|s| normalize_slashes(s).trim_start_matches("./").to_string())
        .collect();
    let pkg_roots: FxHashSet<String> = package_entry_points
        .iter()
        .map(|s| normalize_slashes(s).trim_start_matches("./").to_string())
        .collect();

    for (i, a) in analyses.iter().enumerate() {
        if !is_code_file(&a.extension) {
            continue;
        }
        let rel = &a.relative_path;
        if is_test_file_path(rel) {
            test_seeds.push(i);
            continue;
        }
        if is_example_or_doc_path(rel) {
            continue;
        }
        let is_root = comp_roots.contains(rel)
            || pkg_roots.contains(rel)
            || is_entrypoint_script_path(rel)
            || is_top_level_entrypoint(rel);
        if is_root {
            prod_seeds.push(i);
        }
    }

    // Barrel-transparent symbol liveness propagation:
    // If a consumer imports `foo` from a barrel that re-exports `bar as foo` from target, mark `bar` live in target!
    // Repeat up to 4 hops to cover nested barrel chains cleanly.
    for _ in 0..4 {
        let mut changed = false;
        for (i, a) in analyses.iter().enumerate() {
            if a.rot.re_exports.is_empty() {
                continue;
            }
            let barrel_is_entry = prod_seeds.contains(&i);
            let barrel_wildcard = wildcard_consumed[i] || barrel_is_entry;
            let barrel_live = live_imported_symbols[i].clone();

            for re in &a.rot.re_exports {
                // Find target edge matching specifier
                for edge in &all_edges_from[i] {
                    if edge.specifier == re.specifier {
                        if re.is_star {
                            let ns_consumed = re.exported_name != "*"
                                && (barrel_wildcard || barrel_live.contains(&re.exported_name));
                            if (barrel_wildcard || ns_consumed) && !wildcard_consumed[edge.to] {
                                wildcard_consumed[edge.to] = true;
                                changed = true;
                            } else if re.exported_name == "*" {
                                for sym in &barrel_live {
                                    if live_imported_symbols[edge.to].insert(sym.clone()) {
                                        changed = true;
                                    }
                                }
                            }
                        } else if (barrel_wildcard || barrel_live.contains(&re.exported_name))
                            && live_imported_symbols[edge.to].insert(re.local_name.clone())
                        {
                            changed = true;
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }

    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut summary = RotSummary::default();

    // 1. Emit file-local rot findings (SPI-112, SPI-113, SPI-114, SPI-116)
    for (i, a) in analyses.iter().enumerate() {
        if !is_code_file(&a.extension) || is_example_or_doc_path(&a.relative_path) {
            continue;
        }
        let is_test = is_test_file_path(&a.relative_path);

        for u in &a.rot.unused_imports {
            summary.unused_import_count += 1;
            summary.file_local_rot_count += 1;
            let kind = if u.is_type_only {
                "type import"
            } else if u.is_namespace {
                "namespace import"
            } else {
                "import"
            };
            push_diag(
                &mut diagnostics,
                "SPI-112",
                local_severity,
                &a.relative_path,
                u.line,
                format!(
                    "Dead {kind} `{}` from `{}` is never referenced",
                    u.local_name, u.specifier
                ),
            );
        }

        if !is_test {
            for d in &a.rot.dead_internals {
                summary.dead_internal_count += 1;
                summary.file_local_rot_count += 1;
                push_diag(
                    &mut diagnostics,
                    "SPI-113",
                    local_severity,
                    &a.relative_path,
                    d.line,
                    format!(
                        "Dead internal {} `{}` is never referenced in this file",
                        d.kind, d.name
                    ),
                );
            }

            for s in &a.rot.legacy_sediment {
                // For @deprecated or Legacy* exported symbols, only flag if zero external consumers
                let is_exported_and_used = (s.kind == "DEPRECATED_DECLARATION"
                    || s.kind == "LEGACY_SHIM_NAME")
                    && (wildcard_consumed[i] || live_imported_symbols[i].contains(&s.name));
                if !is_exported_and_used {
                    summary.legacy_sediment_count += 1;
                    summary.file_local_rot_count += 1;
                    push_diag(
                        &mut diagnostics,
                        "SPI-114",
                        local_severity,
                        &a.relative_path,
                        s.line,
                        format!("[{}] {}", s.kind, s.detail),
                    );
                }
            }

            for bc in &a.rot.barrel_classes {
                summary.barrel_rot_count += 1;
                summary.file_local_rot_count += 1;
                push_diag(
                    &mut diagnostics,
                    "SPI-116",
                    local_severity,
                    &a.relative_path,
                    bc.line,
                    format!("[{}] {}", bc.kind, bc.detail),
                );
            }

            if a.rot.is_hollow_wrapper
                && !is_barrel_file_name(&a.relative_path)
                && !prod_seeds.contains(&i)
            {
                summary.barrel_rot_count += 1;
                summary.file_local_rot_count += 1;
                push_diag(
                    &mut diagnostics,
                    "SPI-116",
                    local_severity,
                    &a.relative_path,
                    1,
                    format!(
                        "[HOLLOW_WRAPPER_MODULE] {}",
                        a.rot
                            .hollow_wrapper_detail
                            .as_deref()
                            .unwrap_or("Hollow pass-through wrapper module")
                    ),
                );
            }
        }
    }

    // 2. Graph-wide dead barrel re-exports (SPI-116) & zombie exports (SPI-103)
    let has_prod_seeds = !prod_seeds.is_empty();
    for (i, a) in analyses.iter().enumerate() {
        if !is_code_file(&a.extension)
            || is_test_file_path(&a.relative_path)
            || is_example_or_doc_path(&a.relative_path)
            || prod_seeds.contains(&i)
        {
            continue;
        }
        // Only run zombie-export checks on JS/TS (where oxc gives exact per-symbol live usage)
        if a.parser_engine != "oxc" {
            continue;
        }

        // Dead re-exports inside internal barrels
        if is_barrel_file_name(&a.relative_path) && !wildcard_consumed[i] {
            for re in &a.rot.re_exports {
                if !re.is_star && !live_imported_symbols[i].contains(&re.exported_name) {
                    summary.barrel_rot_count += 1;
                    summary.graph_rot_count += 1;
                    push_diag(
                        &mut diagnostics,
                        "SPI-116",
                        severity,
                        &a.relative_path,
                        re.line,
                        format!(
                            "Dead barrel re-export `{}` from `{}` has zero live consumers",
                            re.exported_name, re.specifier
                        ),
                    );
                }
            }
        } else if !wildcard_consumed[i] {
            // Zombie exports on non-entrypoint, non-barrel modules
            for exp in &a.exports {
                if exp.kind == "reexport" || exp.name == "default" {
                    continue;
                }
                if !live_imported_symbols[i].contains(&exp.name) {
                    summary.zombie_export_count += 1;
                    summary.graph_rot_count += 1;
                    push_diag(
                        &mut diagnostics,
                        "SPI-103",
                        severity,
                        &a.relative_path,
                        exp.line,
                        format!(
                            "Zombie export `{}` ({}) has zero live consumers in workspace",
                            exp.name, exp.kind
                        ),
                    );
                }
            }
        }
    }

    // 3. Dead Feature Islands & Test-Only Dead Features (SPI-115)
    if has_prod_seeds {
        let prod_reachable = bfs_reachable(n, &prod_seeds, &live_out);
        let test_reachable = bfs_reachable(n, &test_seeds, &live_out);

        let mut unreachable_nodes: Vec<usize> = Vec::new();
        for (i, a) in analyses.iter().enumerate() {
            if !is_code_file(&a.extension)
                || is_test_file_path(&a.relative_path)
                || is_example_or_doc_path(&a.relative_path)
            {
                continue;
            }
            if !prod_reachable[i] {
                unreachable_nodes.push(i);
            }
        }

        // Group unreachable nodes into connected components (feature islands)
        let unreach_set: FxHashSet<usize> = unreachable_nodes.iter().copied().collect();
        let mut seen: FxHashSet<usize> = FxHashSet::default();

        for &start in &unreachable_nodes {
            if !seen.insert(start) {
                continue;
            }
            let mut comp = Vec::new();
            let mut q = VecDeque::new();
            q.push_back(start);
            while let Some(curr) = q.pop_front() {
                comp.push(curr);
                for &nxt in live_out[curr].iter().chain(live_in[curr].iter()) {
                    if unreach_set.contains(&nxt) && seen.insert(nxt) {
                        q.push_back(nxt);
                    }
                }
            }

            let touched_by_tests = comp.iter().any(|&idx| test_reachable[idx]);
            let kind = if touched_by_tests {
                "TEST_ONLY_DEAD_FEATURE"
            } else {
                "DEAD_FEATURE_ISLAND"
            };
            let mut comp_files: Vec<String> = comp
                .iter()
                .map(|&idx| analyses[idx].relative_path.clone())
                .collect();
            comp_files.sort();

            let lead = comp_files[0].clone();
            let size = comp_files.len();
            summary.dead_feature_island_count += 1;
            summary.graph_rot_count += 1;
            push_diag(
                &mut diagnostics,
                "SPI-115",
                severity,
                &lead,
                1,
                format!(
                    "[{kind}] Unreachable feature island of {size} module(s) (lead: `{lead}`) has zero path from any production entrypoint"
                ),
            );
            summary.dead_feature_islands.push(DeadFeatureIsland {
                files: comp_files,
                kind: kind.to_string(),
                size,
            });
        }
    }

    // 4. Cross-Module Silent AST Clones (SPI-109)
    let mut clone_buckets: FxHashMap<&str, Vec<(&str, &str, usize, usize)>> = FxHashMap::default();
    for a in analyses {
        if !is_code_file(&a.extension)
            || is_test_file_path(&a.relative_path)
            || is_example_or_doc_path(&a.relative_path)
        {
            continue;
        }
        for c in &a.rot.function_clones {
            clone_buckets.entry(c.hash.as_str()).or_default().push((
                a.relative_path.as_str(),
                c.name.as_str(),
                c.line,
                c.token_count,
            ));
        }
    }
    for (hash, entries) in clone_buckets {
        let distinct_files: FxHashSet<&str> = entries.iter().map(|e| e.0).collect();
        if distinct_files.len() >= 2 {
            summary.clone_cluster_count += 1;
            summary.graph_rot_count += 1;
            let first = entries[0];
            let second = entries
                .iter()
                .find(|e| e.0 != first.0)
                .unwrap_or(&entries[1]);
            push_diag(
                &mut diagnostics,
                "SPI-109",
                severity,
                first.0,
                first.2,
                format!(
                    "Silent AST function clone `{}` ({} tokens, hash {}) duplicates `{}` in `{}`:{}",
                    first.1, first.3, hash, second.1, second.0, second.2
                ),
            );
        }
    }

    summary.total_rot_findings = summary.file_local_rot_count + summary.graph_rot_count;
    let code_file_count = analyses
        .iter()
        .filter(|a| is_code_file(&a.extension))
        .count()
        .max(1);
    let penalty = (summary.total_rot_findings as f64 / code_file_count as f64) * 35.0
        + (summary.dead_feature_island_count as f64 * 8.0);
    summary.rot_index = (100.0 - penalty).clamp(0.0, 100.0);
    summary.grade = if summary.total_rot_findings == 0 {
        "SPOTLESS".to_string()
    } else if summary.rot_index >= 90.0 {
        "CLEAN".to_string()
    } else if summary.rot_index >= 70.0 {
        "SEDIMENT".to_string()
    } else {
        "ROTTING".to_string()
    };

    WorkspaceRotOutcome {
        summary,
        diagnostics,
    }
}

fn is_top_level_entrypoint(rel: &str) -> bool {
    let clean = normalize_slashes(rel);
    let parts: Vec<&str> = clean.split('/').collect();
    let (dir_ok, fname) = match parts.as_slice() {
        [f] => (true, *f),
        ["src", f] => (true, *f),
        _ => (false, ""),
    };
    if !dir_ok {
        return false;
    }
    let stem = fname.split('.').next().unwrap_or("");
    matches!(
        stem,
        "index" | "main" | "lib" | "app" | "cli" | "server" | "portable"
    )
}

fn bfs_reachable(n: usize, seeds: &[usize], adj: &[Vec<usize>]) -> Vec<bool> {
    let mut visited = vec![false; n];
    let mut q = VecDeque::new();
    for &s in seeds {
        if s < n && !visited[s] {
            visited[s] = true;
            q.push_back(s);
        }
    }
    while let Some(curr) = q.pop_front() {
        for &nxt in &adj[curr] {
            if !visited[nxt] {
                visited[nxt] = true;
                q.push_back(nxt);
            }
        }
    }
    visited
}

fn push_diag(
    out: &mut Vec<Diagnostic>,
    code: &str,
    severity: Severity,
    file: &str,
    line: usize,
    message: String,
) {
    let info = explain_rule(code);
    let finding_id = stable_finding_id(code, file, line, &message);
    out.push(Diagnostic {
        finding_id,
        code: code.to_string(),
        severity,
        file: file.to_string(),
        line,
        message,
        sop: info
            .as_ref()
            .map(|i| i.sop)
            .unwrap_or("SOP: PRUNE_ROT")
            .to_string(),
        remediation: info
            .as_ref()
            .map(|i| i.remediation)
            .unwrap_or("Remove dead code or sediment.")
            .to_string(),
    });
}
