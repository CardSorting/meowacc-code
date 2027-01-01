// [LAYER: CORE]
//! Parallel two-pass Spider Forensic Engine (`SpiderEngine`).
//! Coordinates incremental cache lookups, Rayon multi-core AST/polyglot analysis, indexed CSR
//! dependency graphs, Repo Rot forensics, and StabilityDoctor hotspot telemetry.
//! Zero direct I/O, zero `ui` or `infrastructure` imports.

use crate::domain::graph_metrics::{
    CsrGraph, compute_blast_radius, compute_gini_coefficient, compute_instability,
    compute_neighborhood, compute_structural_entropy, detect_graph_cycles,
    find_articulation_points,
};
use crate::domain::interfaces::{IAnalysisCache, IWorkspaceScanner};
use crate::domain::joy_rules::{
    evaluate_zone_dependency, explain_rule, infer_zone_from_path, is_forbidden_domain_io_specifier,
    stable_finding_id, suggest_zone_from_metrics,
};
use crate::domain::models::{
    AuditOptions, AuditReport, AuditSummary, Diagnostic, DoctorSummary, HotspotEntry, Severity,
    TelemetryStats, Theme, Zone,
};
use crate::domain::rot_rules::{ResolvedEdge, analyze_workspace_rot, is_file_local_rot_code};
use crate::plumbing::code_types::FileAnalysis;
use crate::plumbing::oxc_analyzer::{analyze_js_ts_file, is_oxc_supported_extension};
use crate::plumbing::path_utils::{
    count_parent_traversals, is_example_or_doc_path, is_test_file_path, normalize_slashes,
    resolve_workspace_import_target,
};
use crate::plumbing::polyglot_scanner::analyze_polyglot_file;
use crate::plumbing::rot_healer::blake3_hex;
#[cfg(feature = "parallel")]
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

pub struct SpiderEngine<'a, S: IWorkspaceScanner, C: IAnalysisCache> {
    scanner: &'a S,
    cache: &'a C,
}

impl<'a, S: IWorkspaceScanner, C: IAnalysisCache> SpiderEngine<'a, S, C> {
    pub fn new(scanner: &'a S, cache: &'a C) -> Self {
        Self { scanner, cache }
    }

    pub fn audit_project(
        &self,
        root_dir: &str,
        options: &AuditOptions,
    ) -> Result<AuditReport, String> {
        let total_start = Instant::now();
        let config = self.scanner.load_config(root_dir)?;
        let theme = options
            .theme
            .or_else(|| Theme::from_str_name(&config.theme))
            .unwrap_or(Theme::Strict);
        let is_strict_or_zenith = matches!(theme, Theme::Strict | Theme::Zenith);
        let is_zenith = matches!(theme, Theme::Zenith);

        // Phase 1: Scan filesystem in parallel & load incremental cache
        let scan_start = Instant::now();
        let scanned = self.scanner.scan_workspace(root_dir, &config)?;
        let cached_map = if options.use_cache {
            self.cache.load(root_dir)
        } else {
            HashMap::new()
        };
        let scan_ms = elapsed_ms(scan_start);

        // Phase 2: Parallel analysis with per-file cache hit/miss tracking
        let analyze_start = Instant::now();
        let cache_hits = AtomicUsize::new(0);
        let cache_misses = AtomicUsize::new(0);
        let oxc_count = AtomicUsize::new(0);
        let polyglot_count = AtomicUsize::new(0);

        let analyze_entry = |entry: &crate::domain::interfaces::ScannedFileEntry| {
            if let Some(prev) = cached_map.get(&entry.relative_path) {
                if prev.content_hash == entry.content_hash {
                    cache_hits.fetch_add(1, Ordering::Relaxed);
                    if prev.parser_engine == "oxc" {
                        oxc_count.fetch_add(1, Ordering::Relaxed);
                    } else {
                        polyglot_count.fetch_add(1, Ordering::Relaxed);
                    }
                    return prev.clone();
                }
            }
            cache_misses.fetch_add(1, Ordering::Relaxed);
            let result = if is_oxc_supported_extension(&entry.extension) {
                analyze_js_ts_file(
                    &entry.relative_path,
                    &entry.extension,
                    &entry.content,
                    Some(entry.content_hash.clone()),
                )
            } else {
                analyze_polyglot_file(
                    &entry.relative_path,
                    &entry.extension,
                    &entry.content,
                    Some(entry.content_hash.clone()),
                )
            };
            if result.parser_engine == "oxc" {
                oxc_count.fetch_add(1, Ordering::Relaxed);
            } else {
                polyglot_count.fetch_add(1, Ordering::Relaxed);
            }
            result
        };
        #[cfg(feature = "parallel")]
        let analyses: Vec<FileAnalysis> = scanned.files.par_iter().map(analyze_entry).collect();
        #[cfg(not(feature = "parallel"))]
        let analyses: Vec<FileAnalysis> = scanned.files.iter().map(analyze_entry).collect();

        // Persist updated cache if any misses occurred or file set shrank
        let hits = cache_hits.load(Ordering::Relaxed);
        let misses = cache_misses.load(Ordering::Relaxed);
        if options.use_cache && (misses > 0 || cached_map.len() != analyses.len()) {
            let mut updated_cache = HashMap::with_capacity(analyses.len());
            for a in &analyses {
                updated_cache.insert(a.relative_path.clone(), a.clone());
            }
            let _ = self.cache.save(root_dir, &updated_cache);
        }
        let analyze_ms = elapsed_ms(analyze_start);

        // Phase 3: Indexed graph build, invariant evaluation, Repo Rot forensics, and Doctor telemetry
        let graph_start = Instant::now();
        let n = analyses.len();
        let mut known_files: HashSet<String> = HashSet::with_capacity(n);
        let mut path_to_idx: FxHashMap<&str, usize> =
            FxHashMap::with_capacity_and_hasher(n, Default::default());
        for (i, a) in analyses.iter().enumerate() {
            known_files.insert(a.relative_path.clone());
            path_to_idx.insert(a.relative_path.as_str(), i);
        }

        let mut comp_roots: HashSet<String> = config
            .composition_roots
            .iter()
            .map(|p| normalize_slashes(p).trim_start_matches("./").to_string())
            .collect();
        for ep in &scanned.package_entry_points {
            comp_roots.insert(normalize_slashes(ep).trim_start_matches("./").to_string());
        }

        let mut zones: Vec<Zone> = Vec::with_capacity(n);
        let mut zone_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut is_comp_root_flags: Vec<bool> = Vec::with_capacity(n);
        let mut violations: Vec<Diagnostic> = Vec::new();
        let mut advisories: Vec<Diagnostic> = Vec::new();
        let mut bypassed_count = 0usize;
        let mut total_lines = 0usize;

        let max_rel_depth = config.global.max_relative_import_depth;
        let fat_warn = config.global.file_size_tiers.fat_module_warning;
        let tier2_max = config.global.file_size_tiers.tier2_max;

        let mut raw_edges: Vec<(u32, u32)> = Vec::with_capacity(n.saturating_mul(2));
        let mut resolved_edges: Vec<ResolvedEdge> = Vec::with_capacity(n.saturating_mul(2));
        let mut seen_targets: FxHashSet<usize> = FxHashSet::default();

        for (i, a) in analyses.iter().enumerate() {
            total_lines += a.metrics.line_count;
            let rel = &a.relative_path;
            let is_test = is_test_file_path(rel);
            let is_doc_or_ex = is_example_or_doc_path(rel);

            let declared_zone = a.declared_zone.as_deref().and_then(Zone::from_name);
            let expected_zone = infer_zone_from_path(rel, &config);
            let effective_zone = declared_zone.or(expected_zone).unwrap_or_else(|| {
                suggest_zone_from_metrics(
                    a.metrics.io_entropy,
                    a.metrics.logic_density,
                    &a.extension,
                )
            });
            zones.push(effective_zone);
            *zone_counts
                .entry(effective_zone.as_str().to_string())
                .or_insert(0) += 1;

            let is_comp = comp_roots.contains(rel)
                || is_root_composition_file(rel)
                || rel.starts_with("bin/");
            is_comp_root_flags.push(is_comp);

            let mut record = |code: &str, sev: Severity, line: usize, msg: String| {
                if a.bypass.has_file_bypass
                    || a.bypass
                        .ignored_rules
                        .iter()
                        .any(|r| r == code || r == "ALL")
                {
                    bypassed_count += 1;
                    return;
                }
                let info = explain_rule(code);
                let diag = Diagnostic {
                    finding_id: stable_finding_id(code, rel, line, &msg),
                    code: code.to_string(),
                    severity: sev,
                    file: rel.clone(),
                    line,
                    message: msg,
                    sop: info
                        .as_ref()
                        .map(|x| x.sop)
                        .unwrap_or("SOP: ALIGN_ARCHITECTURE")
                        .to_string(),
                    remediation: info
                        .as_ref()
                        .map(|x| x.remediation)
                        .unwrap_or("")
                        .to_string(),
                };
                if sev == Severity::Error {
                    violations.push(diag);
                } else {
                    advisories.push(diag);
                }
            };

            // SPI-100: Missing [LAYER: <ZONE>] header tag
            if declared_zone.is_none() && !is_doc_or_ex {
                let sev = if is_strict_or_zenith {
                    Severity::Error
                } else {
                    Severity::Warning
                };
                record(
                    "SPI-100",
                    sev,
                    1,
                    format!(
                        "Missing `[LAYER: {}]` header tag in first 10KB",
                        effective_zone.as_str().to_uppercase()
                    ),
                );
            }

            // SPI-101: Principle of Geographic Alignment (PGA)
            if let (Some(dec), Some(exp)) = (declared_zone, expected_zone) {
                if dec != exp && !is_test && !is_doc_or_ex {
                    let sev = if is_strict_or_zenith {
                        Severity::Error
                    } else {
                        Severity::Warning
                    };
                    record(
                        "SPI-101",
                        sev,
                        1,
                        format!(
                            "Geographic misalignment: declared `[LAYER: {}]` but path belongs to `{}`",
                            dec.as_str().to_uppercase(),
                            exp.as_str().to_uppercase()
                        ),
                    );
                }
            }

            // SPI-106: Stateful PLUMBING
            if effective_zone == Zone::Plumbing && !is_test {
                for (binding, line) in &a.metrics.mutable_top_level_bindings {
                    let sev = if is_strict_or_zenith {
                        Severity::Error
                    } else {
                        Severity::Warning
                    };
                    record(
                        "SPI-106",
                        sev,
                        *line,
                        format!("Mutable top-level state `{binding}` forbidden in PLUMBING zone"),
                    );
                }
            }

            // SPI-203: Module size cap (Tier 1 <= 800, Tier 3 > 1500)
            if a.metrics.line_count > tier2_max {
                record(
                    "SPI-203",
                    if is_zenith {
                        Severity::Error
                    } else {
                        Severity::Warning
                    },
                    1,
                    format!(
                        "Monolith module ({} lines > {} Tier-2 cap); decompose into cohesive submodules",
                        a.metrics.line_count, tier2_max
                    ),
                );
            } else if a.metrics.line_count > fat_warn {
                record(
                    "SPI-203",
                    Severity::Warning,
                    1,
                    format!(
                        "Fat module warning ({} lines > {} optimal Tier-1 cap)",
                        a.metrics.line_count, fat_warn
                    ),
                );
            }

            // SPI-303: Extreme complexity / maintainability alert
            if !is_test
                && a.metrics.maintainability_index < 25.0
                && a.metrics.cognitive_complexity > 60
                && a.metrics.line_count > 120
            {
                record(
                    "SPI-303",
                    Severity::Warning,
                    1,
                    format!(
                        "High complexity hotspot (MI={:.1}, cognitive={}, lines={})",
                        a.metrics.maintainability_index,
                        a.metrics.cognitive_complexity,
                        a.metrics.line_count
                    ),
                );
            }

            // Import checks: depth (SPI-102), Domain I/O purity (SPI-105), and edge resolution
            seen_targets.clear();
            for imp in &a.imports {
                let hops = count_parent_traversals(&imp.specifier);
                if hops > max_rel_depth {
                    let sev = if is_strict_or_zenith {
                        Severity::Error
                    } else {
                        Severity::Warning
                    };
                    record(
                        "SPI-102",
                        sev,
                        imp.line,
                        format!(
                            "Relative import `{}` traverses {hops} parent directories (max allowed: {max_rel_depth})",
                            imp.specifier
                        ),
                    );
                }

                if effective_zone == Zone::Domain
                    && !is_test
                    && !imp.is_type_only
                    && is_forbidden_domain_io_specifier(&imp.specifier)
                {
                    record(
                        "SPI-105",
                        Severity::Error,
                        imp.line,
                        format!(
                            "Domain purity violation: forbidden I/O import `{}` in DOMAIN module",
                            imp.specifier
                        ),
                    );
                }

                if let Some(target_path) =
                    resolve_workspace_import_target(rel, &imp.specifier, &known_files)
                {
                    if let Some(&target_idx) = path_to_idx.get(target_path.as_str()) {
                        if target_idx != i {
                            // Runtime edge for cycle/topology (skip pure `import type` and Rust structural `mod` mounts)
                            if !imp.is_type_only
                                && !imp.is_mod_decl
                                && seen_targets.insert(target_idx)
                            {
                                raw_edges.push((i as u32, target_idx as u32));
                            }

                            let is_live = imp.is_reexport
                                || !a
                                    .rot
                                    .has_bindings_by_specifier
                                    .get(&imp.specifier)
                                    .copied()
                                    .unwrap_or(false)
                                || a.rot
                                    .live_symbols_by_specifier
                                    .get(&imp.specifier)
                                    .is_some_and(|syms| !syms.is_empty());

                            resolved_edges.push(ResolvedEdge {
                                from: i,
                                to: target_idx,
                                specifier: imp.specifier.clone(),
                                is_reexport: imp.is_reexport,
                                is_live,
                            });
                        }
                    }
                }
            }
        }

        // Cross-zone dependency boundary checks (SPI-205, SPI-206)
        for edge in &resolved_edges {
            let src_file = &analyses[edge.from];
            if is_test_file_path(&src_file.relative_path)
                || is_example_or_doc_path(&src_file.relative_path)
            {
                continue;
            }
            if let Some((code, reason)) = evaluate_zone_dependency(
                zones[edge.from],
                zones[edge.to],
                is_comp_root_flags[edge.from],
            ) {
                if src_file.bypass.has_file_bypass
                    || src_file
                        .bypass
                        .ignored_rules
                        .iter()
                        .any(|r| r == code || r == "ALL")
                {
                    bypassed_count += 1;
                    continue;
                }
                let sev = if (code == "SPI-206" && is_strict_or_zenith)
                    || (code == "SPI-205" && is_zenith)
                {
                    Severity::Error
                } else {
                    Severity::Warning
                };
                let info = explain_rule(code);
                let msg = format!("{reason} (imports `{}`)", analyses[edge.to].relative_path);
                let diag = Diagnostic {
                    finding_id: stable_finding_id(code, &src_file.relative_path, 1, &msg),
                    code: code.to_string(),
                    severity: sev,
                    file: src_file.relative_path.clone(),
                    line: 1,
                    message: msg,
                    sop: info
                        .as_ref()
                        .map(|x| x.sop)
                        .unwrap_or("SOP: ENFORCE_ZONE_BOUNDARY")
                        .to_string(),
                    remediation: info
                        .as_ref()
                        .map(|x| x.remediation)
                        .unwrap_or("")
                        .to_string(),
                };
                if sev == Severity::Error {
                    violations.push(diag);
                } else {
                    advisories.push(diag);
                }
            }
        }

        // Build indexed CSR graph and compute cycles, Gini, entropy, bridges, hotspots
        let graph = CsrGraph::from_edge_list(n, &raw_edges);
        let cycle_nodes = detect_graph_cycles(&graph);
        let mut cycle_paths: Vec<Vec<String>> = Vec::with_capacity(cycle_nodes.len());

        for cycle in &cycle_nodes {
            let paths: Vec<String> = cycle
                .iter()
                .map(|&idx| analyses[idx as usize].relative_path.clone())
                .collect();
            let lead = paths[0].clone();
            let chain = paths.join(" -> ");
            let info = explain_rule("SPI-201");
            let msg = format!("Circular runtime dependency cycle detected: {chain} -> {lead}");
            violations.push(Diagnostic {
                finding_id: stable_finding_id("SPI-201", &lead, 1, &msg),
                code: "SPI-201".to_string(),
                severity: Severity::Error,
                file: lead,
                line: 1,
                message: msg,
                sop: info
                    .as_ref()
                    .map(|x| x.sop)
                    .unwrap_or("SOP: BREAK_CYCLE")
                    .to_string(),
                remediation: info
                    .as_ref()
                    .map(|x| x.remediation)
                    .unwrap_or("")
                    .to_string(),
            });
            cycle_paths.push(paths);
        }

        let fan_ins: Vec<usize> = (0..n).map(|i| graph.fan_in(i as u32)).collect();
        let gini = compute_gini_coefficient(&fan_ins);
        let entropy = compute_structural_entropy(&graph);

        if gini > 0.72 && n >= 10 {
            let info = explain_rule("SPI-207");
            let msg = format!(
                "Topological hubbiness Gini={gini:.3} exceeds 0.72 threshold (informational telemetry)"
            );
            advisories.push(Diagnostic {
                finding_id: stable_finding_id("SPI-207", "<workspace>", 1, &msg),
                code: "SPI-207".to_string(),
                severity: Severity::Info,
                file: "<workspace>".to_string(),
                line: 1,
                message: msg,
                sop: info
                    .as_ref()
                    .map(|x| x.sop)
                    .unwrap_or("SOP: OBSERVE_TELEMETRY")
                    .to_string(),
                remediation: info
                    .as_ref()
                    .map(|x| x.remediation)
                    .unwrap_or("")
                    .to_string(),
            });
        }

        // Articulation bridges & Top-15 hotspots (parallel blast-radius on top fan-in nodes)
        let ap_nodes = find_articulation_points(&graph);
        let articulation_bridges: Vec<String> = ap_nodes
            .into_iter()
            .take(25)
            .map(|idx| analyses[idx as usize].relative_path.clone())
            .collect();

        let mut hotspot_candidates: Vec<usize> = (0..n).collect();
        hotspot_candidates.sort_by(|&a, &b| {
            let score_a = graph.fan_in(a as u32) * 3 + analyses[a].metrics.cognitive_complexity;
            let score_b = graph.fan_in(b as u32) * 3 + analyses[b].metrics.cognitive_complexity;
            score_b.cmp(&score_a)
        });
        let top_hotspots: Vec<HotspotEntry> = hotspot_candidates
            .into_iter()
            .take(15)
            .map(|idx| {
                let fi = graph.fan_in(idx as u32);
                let fo = graph.fan_out(idx as u32);
                HotspotEntry {
                    file: analyses[idx].relative_path.clone(),
                    zone: zones[idx].as_str().to_string(),
                    fan_in: fi,
                    fan_out: fo,
                    instability: (compute_instability(fi, fo) * 1000.0).round() / 1000.0,
                    blast_radius: compute_blast_radius(&graph, idx as u32),
                    cognitive_complexity: analyses[idx].metrics.cognitive_complexity,
                    maintainability_index: (analyses[idx].metrics.maintainability_index * 10.0)
                        .round()
                        / 10.0,
                    lines: analyses[idx].metrics.line_count,
                }
            })
            .collect();

        // Repo Rot & Sediment Forensic Analysis
        let rot_outcome = analyze_workspace_rot(
            &analyses,
            &resolved_edges,
            &scanned.package_entry_points,
            &config,
            is_zenith,
            options.rot_local_only,
        );
        for d in rot_outcome.diagnostics {
            if let Some(&idx) = path_to_idx.get(d.file.as_str()) {
                let b = &analyses[idx].bypass;
                if b.has_file_bypass || b.ignored_rules.iter().any(|r| r == &d.code || r == "ALL") {
                    bypassed_count += 1;
                    continue;
                }
            }
            if options.rot_local_only && !is_file_local_rot_code(&d.code) {
                advisories.push(Diagnostic {
                    severity: Severity::Warning,
                    ..d
                });
            } else if d.severity == Severity::Error {
                violations.push(d);
            } else {
                advisories.push(d);
            }
        }

        // Optional neighborhood scoping (`--scope` / `--neighborhood`)
        if !options.scope_files.is_empty() {
            let seeds: Vec<u32> = options
                .scope_files
                .iter()
                .filter_map(|p| {
                    let clean = normalize_slashes(p).trim_start_matches("./").to_string();
                    path_to_idx.get(clean.as_str()).map(|&idx| idx as u32)
                })
                .collect();
            if seeds.is_empty() {
                return Err(format!(
                    "None of the --scope paths matched workspace files: {}",
                    options.scope_files.join(", ")
                ));
            }
            let scoped_indices = compute_neighborhood(&graph, &seeds, options.neighborhood_depth);
            let scoped_paths: HashSet<&str> = scoped_indices
                .iter()
                .map(|&idx| analyses[idx as usize].relative_path.as_str())
                .collect();
            violations.retain(|d| scoped_paths.contains(d.file.as_str()));
            advisories.retain(|d| scoped_paths.contains(d.file.as_str()));
        }

        // Deterministic workspace Merkle root
        let mut merkle_input = String::with_capacity(n * 80);
        for a in &analyses {
            merkle_input.push_str(&a.relative_path);
            merkle_input.push(':');
            merkle_input.push_str(&a.content_hash);
            merkle_input.push('\n');
        }
        let merkle_root = blake3_hex(merkle_input.as_bytes());

        // Stability score (0-100)
        let denom = n.max(1) as f64;
        let penalty =
            (violations.len() as f64 * 12.0 + advisories.len() as f64 * 1.5) / denom * 5.0;
        let stability_score = ((100.0 - penalty).clamp(0.0, 100.0) * 100.0).round() / 100.0;
        let passed = violations.is_empty();
        let status = if passed && rot_outcome.summary.total_rot_findings == 0 {
            "SOVEREIGN"
        } else if passed {
            "CONFORMING_WITH_WARNINGS"
        } else {
            "VIOLATION"
        };

        let graph_ms = elapsed_ms(graph_start);
        let total_ms = elapsed_ms(total_start);

        Ok(AuditReport {
            engine: "meow-joy".to_string(),
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            root_dir: root_dir.to_string(),
            summary: AuditSummary {
                passed,
                theme: theme.as_str().to_string(),
                status: status.to_string(),
                stability_score,
                rot_index: (rot_outcome.summary.rot_index * 100.0).round() / 100.0,
                total_files: n,
                total_edges: graph.edge_count(),
                violation_count: violations.len(),
                advisory_count: advisories.len(),
                bypassed_count,
                merkle_root,
                zone_counts,
            },
            violations,
            advisories,
            rot: rot_outcome.summary,
            doctor: DoctorSummary {
                gini_coefficient: (gini * 1000.0).round() / 1000.0,
                structural_entropy: (entropy * 1000.0).round() / 1000.0,
                cycle_count: cycle_paths.len(),
                cycles: cycle_paths,
                articulation_bridges,
                top_hotspots,
            },
            telemetry: TelemetryStats {
                scan_ms,
                analyze_ms,
                graph_ms,
                total_ms,
                cache_hits: hits,
                cache_misses: misses,
                oxc_parsed_files: oxc_count.load(Ordering::Relaxed),
                polyglot_parsed_files: polyglot_count.load(Ordering::Relaxed),
                skipped_binary_files: scanned.skipped_binary_files,
                total_lines,
            },
        })
    }
}

fn is_root_composition_file(rel: &str) -> bool {
    let clean = normalize_slashes(rel);
    let parts: Vec<&str> = clean.split('/').collect();
    let fname = match parts.as_slice() {
        [f] => *f,
        ["src", f] => *f,
        _ => return false,
    };
    let stem = fname.split('.').next().unwrap_or("");
    matches!(stem, "index" | "main" | "lib" | "app" | "cli")
}

fn elapsed_ms(start: Instant) -> f64 {
    (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0
}
