// [LAYER: DOMAIN]
//! Pure Domain Architectural Baseline Builder.
//! Constructs workspace, subsystem, class, function, responsibility, and state inventories
//! from `FileAnalysis`, `CsrGraph`, `ResolvedEdge`, and `ExtractedTestCase` with 0% I/O.

use crate::domain::arch_models::{
    ClassProfile, FunctionOutlierRef, FunctionProfile, ResponsibilityEntry, StateInventoryEntry,
    SubsystemProfile, WorkspaceBaselineMetrics,
};
use crate::domain::arch_responsibility::{
    build_responsibility_map, compute_distribution, derive_subsystem_name, detect_subsystem_cycles,
    index_tests_by_subject, stated_purpose_for_zone,
};
use crate::domain::graph_metrics::{CsrGraph, compute_blast_radius, detect_graph_cycles};
use crate::domain::joy_rules::{infer_zone_from_path, suggest_zone_from_metrics};
use crate::domain::models::{StabilityConfig, Zone};
use crate::domain::rot_rules::ResolvedEdge;
use crate::plumbing::arch_types::{ExtractedFunction, ExtractedType};
use crate::plumbing::code_types::FileAnalysis;
use crate::plumbing::path_utils::{
    is_test_file_path, normalize_slashes, resolve_workspace_import_target,
};
use crate::plumbing::test_extractor::ExtractedTestCase;
#[cfg(feature = "parallel")]
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, BTreeSet};

pub struct BuiltInventory {
    pub workspace: WorkspaceBaselineMetrics,
    pub subsystems: Vec<SubsystemProfile>,
    pub classes: Vec<ClassProfile>,
    pub functions: Vec<FunctionProfile>,
    pub responsibilities: Vec<ResponsibilityEntry>,
    pub states: Vec<StateInventoryEntry>,
    pub file_to_subsystem: Vec<String>,
    pub file_zones: Vec<Zone>,
    pub graph: CsrGraph,
    pub blast_radius_by_file: Vec<usize>,
    pub resolved_edges: Vec<ResolvedEdge>,
    pub critical_files: FxHashSet<usize>,
}

pub fn build_inventory(
    analyses: &[FileAnalysis],
    package_entry_points: &[String],
    tests: &[ExtractedTestCase],
    config: &StabilityConfig,
) -> BuiltInventory {
    let n = analyses.len();
    let mut known_files: FxHashSet<&str> = FxHashSet::default();
    let mut path_to_idx: FxHashMap<&str, usize> = FxHashMap::default();
    for (i, a) in analyses.iter().enumerate() {
        known_files.insert(a.relative_path.as_str());
        path_to_idx.insert(a.relative_path.as_str(), i);
    }

    let known_owned: std::collections::HashSet<String> =
        analyses.iter().map(|a| a.relative_path.clone()).collect();

    let mut raw_edges: Vec<(u32, u32)> = Vec::new();
    let mut resolved_edges: Vec<ResolvedEdge> = Vec::new();
    let mut external_deps: BTreeSet<String> = BTreeSet::new();
    let mut file_external_deps: Vec<Vec<String>> = vec![Vec::new(); n];

    let mut file_zones: Vec<Zone> = Vec::with_capacity(n);
    let mut file_to_subsystem: Vec<String> = Vec::with_capacity(n);
    let mut lang_dist: BTreeMap<String, usize> = BTreeMap::new();
    let mut fw_dist: BTreeMap<String, usize> = BTreeMap::new();
    let mut zone_dist: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_lines = 0usize;
    let mut total_code_lines = 0usize;
    let mut unresolved_relationships = 0usize;
    let mut generated_or_vendored_files = 0usize;

    for (i, a) in analyses.iter().enumerate() {
        total_lines += a.metrics.line_count;
        total_code_lines += a.metrics.code_lines;
        if a.arch.is_generated_or_vendored {
            generated_or_vendored_files += 1;
        }
        *lang_dist.entry(a.arch.language.clone()).or_insert(0) += 1;
        for fw in &a.arch.framework_signals {
            *fw_dist.entry(fw.clone()).or_insert(0) += 1;
        }
        unresolved_relationships += a.arch.uncertainties.len();

        let declared_zone = a.declared_zone.as_deref().and_then(Zone::from_name);
        let expected_zone = infer_zone_from_path(&a.relative_path, config);
        let zone = declared_zone.or(expected_zone).unwrap_or_else(|| {
            suggest_zone_from_metrics(a.metrics.io_entropy, a.metrics.logic_density, &a.extension)
        });
        file_zones.push(zone);
        *zone_dist.entry(zone.as_str().to_string()).or_insert(0) += 1;
        file_to_subsystem.push(derive_subsystem_name(&a.relative_path, zone));

        let mut seen_targets: FxHashSet<usize> = FxHashSet::default();
        for imp in &a.imports {
            let resolved =
                resolve_workspace_import_target(&a.relative_path, &imp.specifier, &known_owned)
                    .or_else(|| {
                        if a.relative_path == "src/main.rs"
                            && imp.specifier.contains("::")
                            && !imp.specifier.starts_with("std::")
                        {
                            let rest = imp
                                .specifier
                                .split_once("::")
                                .map(|(_, r)| format!("crate::{r}"))?;
                            resolve_workspace_import_target(&a.relative_path, &rest, &known_owned)
                        } else {
                            None
                        }
                    });
            if let Some(target_path) = resolved {
                if let Some(&target_idx) = path_to_idx.get(target_path.as_str()) {
                    if target_idx != i {
                        if !imp.is_type_only && !imp.is_mod_decl && seen_targets.insert(target_idx)
                        {
                            raw_edges.push((i as u32, target_idx as u32));
                        }
                        resolved_edges.push(ResolvedEdge {
                            from: i,
                            to: target_idx,
                            specifier: imp.specifier.clone(),
                            is_reexport: imp.is_reexport,
                            is_live: true,
                        });
                    }
                }
            } else if imp.specifier.starts_with('.') {
                unresolved_relationships += 1;
            } else if !imp.is_mod_decl {
                let pkg = normalize_external_pkg(&imp.specifier);
                if !pkg.is_empty() {
                    external_deps.insert(pkg.clone());
                    file_external_deps[i].push(pkg);
                }
            }
        }
    }

    let graph = CsrGraph::from_edge_list(n, &raw_edges);
    let comp_roots: FxHashSet<String> = config
        .composition_roots
        .iter()
        .chain(package_entry_points.iter())
        .map(|s| normalize_slashes(s).trim_start_matches("./").to_string())
        .collect();

    let mut critical_files: FxHashSet<usize> = FxHashSet::default();
    let mut critical_paths: Vec<String> = Vec::new();
    for (i, a) in analyses.iter().enumerate() {
        let fi = graph.fan_in(i as u32);
        let is_entry = comp_roots.contains(&a.relative_path)
            || a.relative_path.ends_with("/main.rs")
            || a.relative_path.ends_with("/lib.rs")
            || a.relative_path.ends_with("/index.ts");
        if is_entry || fi >= 4 || file_zones[i] == Zone::Core {
            critical_files.insert(i);
            if is_entry || fi >= 6 {
                critical_paths.push(a.relative_path.clone());
            }
        }
    }
    critical_paths.sort();
    critical_paths.truncate(20);

    #[cfg(feature = "parallel")]
    let blast_radius_by_file: Vec<usize> = (0..n)
        .into_par_iter()
        .map(|i| compute_blast_radius(&graph, i as u32))
        .collect();
    #[cfg(not(feature = "parallel"))]
    let blast_radius_by_file: Vec<usize> = (0..n)
        .map(|i| compute_blast_radius(&graph, i as u32))
        .collect();
    let tests_by_file = index_tests_by_subject(analyses, tests);
    let functions = build_function_profiles(
        analyses,
        &file_to_subsystem,
        &path_to_idx,
        &graph,
        &tests_by_file,
    );
    let classes = build_class_profiles(
        analyses,
        &file_to_subsystem,
        &graph,
        &blast_radius_by_file,
        &functions,
    );
    let states = build_state_inventory(analyses, &file_to_subsystem);
    let mut subsystems = build_subsystem_profiles(
        analyses,
        &file_to_subsystem,
        &file_zones,
        &graph,
        &blast_radius_by_file,
        &file_external_deps,
        &classes,
        &functions,
        &states,
        &critical_files,
        tests,
    );
    let sub_cycles = detect_subsystem_cycles(&subsystems);
    for cyc in &sub_cycles {
        for s in &mut subsystems {
            if cyc.contains(&s.name) {
                s.cycle_count += 1;
            }
        }
    }
    let responsibilities = build_responsibility_map(&subsystems, &classes, &functions, &states);

    let workspace = WorkspaceBaselineMetrics {
        total_files: n,
        total_lines,
        total_code_lines,
        total_subsystems: subsystems.len(),
        total_classes: classes.len(),
        total_functions: functions.len(),
        total_internal_edges: graph.edge_count(),
        total_external_dependencies: external_deps.len(),
        language_distribution: lang_dist,
        framework_distribution: fw_dist,
        zone_distribution: zone_dist,
        critical_execution_paths: critical_paths,
        unresolved_relationships,
        generated_or_vendored_files,
    };

    BuiltInventory {
        workspace,
        subsystems,
        classes,
        functions,
        responsibilities,
        states,
        file_to_subsystem,
        file_zones,
        graph,
        blast_radius_by_file,
        resolved_edges,
        critical_files,
    }
}

fn normalize_external_pkg(spec: &str) -> String {
    let clean = spec.trim();
    if clean.starts_with("crate::") || clean.starts_with("self::") || clean.starts_with("super::") {
        return String::new();
    }
    if let Some(head) = clean.split("::").next() {
        if clean.contains("::") {
            return head.to_string();
        }
    }
    if clean.starts_with('@') {
        let mut it = clean.split('/');
        if let (Some(a), Some(b)) = (it.next(), it.next()) {
            return format!("{a}/{b}");
        }
    }
    clean.split('/').next().unwrap_or("").to_string()
}

fn can_reach_within_2_hops(graph: &CsrGraph, from: usize, to: usize) -> bool {
    if from == to {
        return true;
    }
    let out = graph.out_neighbors(from as u32);
    out.contains(&(to as u32))
        || out
            .iter()
            .any(|&mid| graph.out_neighbors(mid).contains(&(to as u32)))
}

fn build_function_profiles(
    analyses: &[FileAnalysis],
    file_to_subsystem: &[String],
    path_to_idx: &FxHashMap<&str, usize>,
    graph: &CsrGraph,
    tests_by_subject: &FxHashMap<String, Vec<String>>,
) -> Vec<FunctionProfile> {
    let mut profiles = Vec::new();
    let mut prof_file_idx = Vec::new();
    let mut name_to_qual: FxHashMap<String, Vec<(usize, usize, String)>> = FxHashMap::default();

    for (fi, a) in analyses.iter().enumerate() {
        if is_test_file_path(&a.relative_path) {
            continue;
        }
        for f in &a.arch.functions {
            let pidx = profiles.len();
            let qname = format!("{}:{}", a.relative_path, f.qualified_name);
            name_to_qual
                .entry(f.name.clone())
                .or_default()
                .push((pidx, fi, qname));
            prof_file_idx.push(fi);
            profiles.push(to_function_profile(
                f,
                &a.relative_path,
                &file_to_subsystem[fi],
                tests_by_subject,
            ));
        }
    }

    // Graph-constrained caller->callee correlation (caller module must reach callee module within 2 hops)
    let mut callers_map: Vec<BTreeSet<String>> = vec![BTreeSet::new(); profiles.len()];
    let mut callee_indices: Vec<Vec<usize>> = vec![Vec::new(); profiles.len()];
    for (pi, p) in profiles.iter().enumerate() {
        let caller_fi = prof_file_idx[pi];
        for callee in &p.direct_callees {
            if let Some(targets) = name_to_qual.get(callee) {
                let reachable: Vec<(usize, &String)> = targets
                    .iter()
                    .filter(|(t_pi, t_fi, _)| {
                        *t_pi != pi && can_reach_within_2_hops(graph, caller_fi, *t_fi)
                    })
                    .map(|(t_pi, _, tid)| (*t_pi, tid))
                    .collect();
                if reachable.len() <= 4 {
                    for (t_pi, _) in reachable {
                        callers_map[t_pi].insert(p.function_id.clone());
                        callee_indices[pi].push(t_pi);
                    }
                }
            }
        }
    }
    for (pi, p) in profiles.iter_mut().enumerate() {
        p.direct_callers = callers_map[pi].iter().take(20).cloned().collect();
    }

    // Transitive test-contract propagation (2 hops along resolved call edges)
    for _ in 0..2 {
        let snapshot: Vec<Vec<String>> =
            profiles.iter().map(|p| p.test_contracts.clone()).collect();
        for (pi, callees) in callee_indices.iter().enumerate() {
            if snapshot[pi].is_empty() {
                continue;
            }
            for &t_pi in callees {
                for tc in snapshot[pi].iter().take(4) {
                    if profiles[t_pi].test_contracts.len() < 8
                        && !profiles[t_pi].test_contracts.contains(tc)
                    {
                        profiles[t_pi].test_contracts.push(tc.clone());
                    }
                }
            }
        }
    }
    let _ = path_to_idx;

    // Pass 2: distribution-relative complexity outlier classification (p95 + floor)
    let cyc_vals: Vec<usize> = profiles.iter().map(|p| p.cyclomatic_complexity).collect();
    let cog_vals: Vec<usize> = profiles.iter().map(|p| p.cognitive_complexity).collect();
    let cyc_p95 = percentile(&cyc_vals, 95).max(20);
    let cog_p95 = percentile(&cog_vals, 95).max(45);
    for p in &mut profiles {
        let mut reasons = Vec::new();
        if p.cyclomatic_complexity >= cyc_p95 {
            reasons.push(format!(
                "cyclomatic={} (>=p95:{})",
                p.cyclomatic_complexity, cyc_p95
            ));
        }
        if p.cognitive_complexity >= cog_p95 {
            reasons.push(format!(
                "cognitive={} (>=p95:{})",
                p.cognitive_complexity, cog_p95
            ));
        }
        if p.max_nesting_depth >= 6 && p.cyclomatic_complexity >= 12 {
            reasons.push(format!(
                "nesting={} (>=6) & cyc={}",
                p.max_nesting_depth, p.cyclomatic_complexity
            ));
        }
        if p.param_count >= 8 {
            reasons.push(format!("params={} (>=8)", p.param_count));
        }
        if p.responsibility_tags.len() >= 5 {
            reasons.push(format!(
                "mixed_responsibilities={}",
                p.responsibility_tags.len()
            ));
        }
        p.is_complexity_outlier = !reasons.is_empty();
        p.outlier_reasons = reasons;
    }

    profiles
}

fn percentile(values: &[usize], pct: usize) -> usize {
    if values.is_empty() {
        return 0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted[((sorted.len() - 1) * pct) / 100]
}

fn to_function_profile(
    f: &ExtractedFunction,
    file: &str,
    subsystem: &str,
    tests_by_subject: &FxHashMap<String, Vec<String>>,
) -> FunctionProfile {
    let function_id = format!("{file}:{}", f.qualified_name);

    let mut test_contracts = BTreeSet::new();
    if let Some(hits) = tests_by_subject.get(&f.name.to_ascii_lowercase()) {
        for h in hits.iter().take(8) {
            test_contracts.insert(h.clone());
        }
    }
    if let Some(stem) = file.rsplit('/').next().and_then(|s| s.split('.').next()) {
        if let Some(hits) = tests_by_subject.get(&stem.to_ascii_lowercase()) {
            for h in hits.iter().take(5) {
                test_contracts.insert(h.clone());
            }
        }
    }

    FunctionProfile {
        function_id,
        name: f.name.clone(),
        qualified_name: f.qualified_name.clone(),
        owner_class: f.owner_type.clone(),
        subsystem: subsystem.to_string(),
        file: file.to_string(),
        start_line: f.start_line,
        end_line: f.end_line,
        line_count: f.line_count,
        visibility: f.visibility.as_str().to_string(),
        is_async: f.is_async,
        param_count: f.param_count,
        local_var_count: f.local_var_count,
        cyclomatic_complexity: f.cyclomatic_complexity,
        cognitive_complexity: f.cognitive_complexity,
        max_nesting_depth: f.max_nesting_depth,
        branch_count: f.branch_count,
        error_path_count: f.error_path_count,
        return_count: f.return_count,
        is_recursive: f.is_recursive,
        direct_callers: Vec::new(),
        direct_callees: f.calls.clone(),
        mutable_state_accesses: f.mutable_state_accesses.clone(),
        global_state_accesses: f.global_state_accesses.clone(),
        io_ops: f.io_ops.clone(),
        persistence_ops: f.persistence_ops.clone(),
        concurrency_ops: f.concurrency_ops.clone(),
        blocking_ops: f.blocking_ops.clone(),
        allocation_signals: f.allocation_signals,
        resource_ops: f.resource_ops.clone(),
        responsibility_tags: f.responsibility_tags.clone(),
        test_contracts: test_contracts.into_iter().collect(),
        uncertainty_signals: f.uncertainty_signals.clone(),
        is_complexity_outlier: false,
        outlier_reasons: Vec::new(),
    }
}

fn build_class_profiles(
    analyses: &[FileAnalysis],
    file_to_subsystem: &[String],
    graph: &CsrGraph,
    blast_radius_by_file: &[usize],
    functions: &[FunctionProfile],
) -> Vec<ClassProfile> {
    let mut fn_by_owner: FxHashMap<(&str, &str), Vec<&FunctionProfile>> = FxHashMap::default();
    for f in functions {
        if let Some(owner) = &f.owner_class {
            fn_by_owner
                .entry((f.file.as_str(), owner.as_str()))
                .or_default()
                .push(f);
        }
    }

    let mut out = Vec::new();
    for (fi, a) in analyses.iter().enumerate() {
        if is_test_file_path(&a.relative_path) {
            continue;
        }
        let fan_in = graph.fan_in(fi as u32);
        let fan_out = graph.fan_out(fi as u32);
        let blast_radius = blast_radius_by_file[fi];

        let mut orchestrated_subsystems: BTreeSet<String> = BTreeSet::new();
        for &target in graph.out_neighbors(fi as u32) {
            let sub = &file_to_subsystem[target as usize];
            if sub != &file_to_subsystem[fi] {
                orchestrated_subsystems.insert(sub.clone());
            }
        }

        for t in &a.arch.types {
            out.push(to_class_profile(
                t,
                &a.relative_path,
                &file_to_subsystem[fi],
                fan_in,
                fan_out,
                blast_radius,
                &orchestrated_subsystems,
                fn_by_owner
                    .get(&(a.relative_path.as_str(), t.name.as_str()))
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]),
            ));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn to_class_profile(
    t: &ExtractedType,
    file: &str,
    subsystem: &str,
    fan_in: usize,
    fan_out: usize,
    blast_radius: usize,
    orchestrated_subsystems: &BTreeSet<String>,
    methods: &[&FunctionProfile],
) -> ClassProfile {
    let mut resps: BTreeSet<String> = t.responsibility_tags.iter().cloned().collect();
    let mut sum_cyc = 0usize;
    let mut max_cyc = 0usize;
    let mut mutating_methods = 0usize;
    for m in methods {
        sum_cyc += m.cyclomatic_complexity;
        max_cyc = max_cyc.max(m.cyclomatic_complexity);
        if !m.mutable_state_accesses.is_empty() {
            mutating_methods += 1;
        }
        for r in &m.responsibility_tags {
            resps.insert(r.clone());
        }
    }
    let mean_cyc = if methods.is_empty() {
        0.0
    } else {
        (sum_cyc as f64 / methods.len() as f64 * 100.0).round() / 100.0
    };
    let resp_vec: Vec<String> = resps.into_iter().collect();
    let resp_count = resp_vec.len();
    let families = orthogonal_responsibility_families(&resp_vec);
    let family_count = families.len();

    // Cohesion: based on orthogonal responsibility families and mutable field sprawl
    let cohesion = if methods.is_empty() {
        1.0
    } else {
        let mut_ratio = mutating_methods as f64 / methods.len() as f64;
        let sprawl = (family_count as f64 - 1.0).max(0.0) * 0.18 + mut_ratio * 0.25;
        (1.0 - sprawl).clamp(0.1, 1.0)
    };

    let has_orchestration_role = t.name.ends_with("Engine")
        || t.name.ends_with("Orchestrator")
        || t.name.ends_with("Coordinator")
        || t.name.ends_with("Ledger")
        || t.name.ends_with("Sweeper")
        || resps_contains_only_coordination(&resp_vec);
    let is_cohesive_adapter = (t.name.ends_with("Store")
        || t.name.ends_with("Cache")
        || t.name.ends_with("Scanner")
        || t.name.ends_with("Adapter")
        || t.name.ends_with("Repository")
        || t.name.ends_with("Client"))
        && families
            .iter()
            .all(|f| matches!(f.as_str(), "storage_io" | "logic_control"));
    let is_legitimate_orchestrator =
        has_orchestration_role && t.mutable_fields.len() <= 2 && max_cyc < 60 && family_count <= 4;
    let is_dumping_ground = !is_legitimate_orchestrator
        && !is_cohesive_adapter
        && (family_count >= 4
            || (family_count >= 3
                && !t.mutable_fields.is_empty()
                && !t.persistence_signals.is_empty()
                && max_cyc >= 18));

    ClassProfile {
        class_id: format!("{file}:{}", t.name),
        name: t.name.clone(),
        kind: t.kind.as_str().to_string(),
        subsystem: subsystem.to_string(),
        file: file.to_string(),
        start_line: t.start_line,
        end_line: t.end_line,
        visibility: t.visibility.as_str().to_string(),
        responsibility_count: resp_count,
        responsibilities: resp_vec,
        orchestrated_subsystems: orchestrated_subsystems.iter().cloned().collect(),
        is_legitimate_orchestrator,
        is_dumping_ground,
        public_method_count: t.public_method_count,
        private_method_count: t.private_method_count,
        constructor_complexity: t.constructor_complexity,
        mean_method_complexity: mean_cyc,
        max_method_complexity: max_cyc,
        extends: t.extends.clone(),
        implements: t.implements.clone(),
        injected_deps: t.injected_deps.clone(),
        mutable_fields: t.mutable_fields.clone(),
        state_signals: t.state_signals.clone(),
        cache_signals: t.cache_signals.clone(),
        persistence_signals: t.persistence_signals.clone(),
        concurrency_signals: t.concurrency_signals.clone(),
        error_handling_signals: t.error_handling_signals.clone(),
        resource_signals: t.resource_signals.clone(),
        fan_in,
        fan_out,
        cohesion_score: (cohesion * 100.0).round() / 100.0,
        blast_radius,
    }
}

fn orthogonal_responsibility_families(resps: &[String]) -> BTreeSet<String> {
    let mut fams = BTreeSet::new();
    for r in resps {
        let fam = match r.as_str() {
            "io_execution" | "persistence" | "caching" => "storage_io",
            "presentation_formatting" => "presentation",
            "concurrency" => "concurrency",
            "state_mutation" => "mutation",
            "parsing_extraction" => "parsing",
            _ => "logic_control",
        };
        fams.insert(fam.to_string());
    }
    fams
}

fn resps_contains_only_coordination(resps: &[String]) -> bool {
    resps
        .iter()
        .all(|r| matches!(r.as_str(), "orchestration" | "validation" | "computation"))
}

fn build_state_inventory(
    analyses: &[FileAnalysis],
    file_to_subsystem: &[String],
) -> Vec<StateInventoryEntry> {
    let mut out = Vec::new();
    for (fi, a) in analyses.iter().enumerate() {
        if is_test_file_path(&a.relative_path) {
            continue;
        }
        for s in &a.arch.states {
            out.push(StateInventoryEntry {
                state_id: format!("{}:{}:{}", a.relative_path, s.line, s.name),
                name: s.name.clone(),
                subsystem: file_to_subsystem[fi].clone(),
                file: a.relative_path.clone(),
                line: s.line,
                owner_type: s.owner_type.clone(),
                kind: s.kind.as_str().to_string(),
                is_mutable: s.is_mutable,
                is_unbounded: s.is_unbounded,
                has_eviction_or_cleanup: s.has_eviction_or_cleanup,
                has_sync_primitive: s.has_sync_primitive,
                detail: s.detail.clone(),
                runtime_memory_measured: false,
            });
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build_subsystem_profiles(
    analyses: &[FileAnalysis],
    file_to_subsystem: &[String],
    file_zones: &[Zone],
    graph: &CsrGraph,
    blast_radius_by_file: &[usize],
    file_external_deps: &[Vec<String>],
    classes: &[ClassProfile],
    functions: &[FunctionProfile],
    states: &[StateInventoryEntry],
    critical_files: &FxHashSet<usize>,
    tests: &[ExtractedTestCase],
) -> Vec<SubsystemProfile> {
    let mut sub_files: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, sub) in file_to_subsystem.iter().enumerate() {
        sub_files.entry(sub.clone()).or_default().push(i);
    }

    let cycles = detect_graph_cycles(graph);
    let mut cycle_nodes: FxHashSet<usize> = FxHashSet::default();
    for c in &cycles {
        for &node in c {
            cycle_nodes.insert(node as usize);
        }
    }

    let mut profiles = Vec::new();
    for (sub_name, indices) in &sub_files {
        let mut files = Vec::new();
        let mut ext_deps = BTreeSet::new();
        let mut cross_coupling: BTreeMap<String, usize> = BTreeMap::new();
        let mut internal_edges = 0usize;
        let mut inbound_edges = 0usize;
        let mut outbound_edges = 0usize;
        let mut has_cycle = 0usize;
        let mut is_crit = false;
        let mut test_file_count = 0usize;
        let mut max_blast = 0usize;
        let mut zone_votes: BTreeMap<Zone, usize> = BTreeMap::new();
        let mut doc_gaps = Vec::new();

        for &idx in indices {
            let a = &analyses[idx];
            files.push(a.relative_path.clone());
            *zone_votes.entry(file_zones[idx]).or_insert(0) += 1;
            if a.declared_zone.is_none() && !is_test_file_path(&a.relative_path) {
                doc_gaps.push(format!("Missing [LAYER] header in {}", a.relative_path));
            }
            if is_test_file_path(&a.relative_path) {
                test_file_count += 1;
            }
            if critical_files.contains(&idx) {
                is_crit = true;
            }
            if cycle_nodes.contains(&idx) {
                has_cycle += 1;
            }
            max_blast = max_blast.max(blast_radius_by_file[idx]);
            for dep in &file_external_deps[idx] {
                ext_deps.insert(dep.clone());
            }
            for &to in graph.out_neighbors(idx as u32) {
                let target_sub = &file_to_subsystem[to as usize];
                if target_sub == sub_name {
                    internal_edges += 1;
                } else {
                    outbound_edges += 1;
                    *cross_coupling.entry(target_sub.clone()).or_insert(0) += 1;
                }
            }
            for &from in graph.in_neighbors(idx as u32) {
                if &file_to_subsystem[from as usize] != sub_name {
                    inbound_edges += 1;
                }
            }
        }

        let dominant_zone = zone_votes
            .into_iter()
            .max_by_key(|(_, c)| *c)
            .map(|(z, _)| z)
            .unwrap_or(Zone::Core);
        let stated_purpose = stated_purpose_for_zone(dominant_zone, sub_name);

        let sub_classes: Vec<&ClassProfile> = classes
            .iter()
            .filter(|c| &c.subsystem == sub_name)
            .collect();
        let sub_funcs: Vec<&FunctionProfile> = functions
            .iter()
            .filter(|f| &f.subsystem == sub_name)
            .collect();
        let sub_states: Vec<&StateInventoryEntry> =
            states.iter().filter(|s| &s.subsystem == sub_name).collect();

        let mut observed_resps = BTreeSet::new();
        for f in &sub_funcs {
            for r in &f.responsibility_tags {
                observed_resps.insert(r.clone());
            }
        }
        let exceeds_intended_boundary =
            zone_boundary_exceeded(dominant_zone, &observed_resps, &sub_states);

        let cyc_vals: Vec<usize> = sub_funcs.iter().map(|f| f.cyclomatic_complexity).collect();
        let outlier_count = sub_funcs.iter().filter(|f| f.is_complexity_outlier).count();
        let func_dist = compute_distribution(&cyc_vals, outlier_count);

        let mut expensive: Vec<FunctionOutlierRef> = sub_funcs
            .iter()
            .map(|f| FunctionOutlierRef {
                function_id: f.function_id.clone(),
                qualified_name: f.qualified_name.clone(),
                file: f.file.clone(),
                line: f.start_line,
                cyclomatic: f.cyclomatic_complexity,
                cognitive: f.cognitive_complexity,
                nesting_depth: f.max_nesting_depth,
                line_count: f.line_count,
                reason: if f.outlier_reasons.is_empty() {
                    format!(
                        "cyclomatic={}, cognitive={}",
                        f.cyclomatic_complexity, f.cognitive_complexity
                    )
                } else {
                    f.outlier_reasons.join("; ")
                },
            })
            .collect();
        expensive.sort_by(|a, b| (b.cognitive + b.cyclomatic).cmp(&(a.cognitive + a.cyclomatic)));
        expensive.truncate(8);

        let sub_test_cases = tests
            .iter()
            .filter(|t| {
                files.iter().any(|f| f == &t.file)
                    || sub_funcs
                        .iter()
                        .any(|fn_p| fn_p.test_contracts.iter().any(|tc| tc.starts_with(&t.file)))
            })
            .count();
        let public_funcs: Vec<_> = sub_funcs
            .iter()
            .filter(|f| f.visibility == "public")
            .collect();
        let cov_basis: Vec<_> = if public_funcs.is_empty() {
            sub_funcs.iter().collect()
        } else {
            public_funcs
        };
        let covered_funcs = cov_basis
            .iter()
            .filter(|f| !f.test_contracts.is_empty())
            .count();
        let cov_ratio = if cov_basis.is_empty() {
            if test_file_count > 0 { 1.0 } else { 0.0 }
        } else {
            (covered_funcs as f64 / cov_basis.len() as f64 * 100.0).round() / 100.0
        };

        let persist_cache_count = sub_states
            .iter()
            .filter(|s| matches!(s.kind.as_str(), "cache" | "persistent_store"))
            .count();

        profiles.push(SubsystemProfile {
            name: sub_name.clone(),
            zone: dominant_zone.as_str().to_string(),
            stated_purpose,
            observed_responsibilities: observed_resps.into_iter().collect(),
            exceeds_intended_boundary,
            files,
            class_count: sub_classes.len(),
            function_count: sub_funcs.len(),
            internal_edges,
            inbound_edges,
            outbound_edges,
            external_dependencies: ext_deps.into_iter().collect(),
            cross_subsystem_coupling: cross_coupling,
            cycle_count: has_cycle,
            shared_state_count: sub_states.len(),
            persistence_and_cache_count: persist_cache_count,
            test_file_count,
            test_case_count: sub_test_cases,
            test_coverage_ratio: cov_ratio,
            is_critical_path: is_crit,
            change_propagation_potential: max_blast,
            function_complexity: func_dist,
            expensive_functions: expensive,
            documentation_and_ownership_gaps: doc_gaps.into_iter().take(10).collect(),
        });
    }
    profiles
}

fn zone_boundary_exceeded(
    zone: Zone,
    observed: &BTreeSet<String>,
    states: &[&StateInventoryEntry],
) -> bool {
    match zone {
        Zone::Domain => observed.contains("io_execution") || observed.contains("persistence"),
        Zone::Plumbing => states.iter().any(|s| s.is_mutable) || observed.contains("io_execution"),
        Zone::Core => observed.contains("presentation_formatting"),
        _ => false,
    }
}
