// [LAYER: DOMAIN]
//! Kernel Complexity Intelligence & Quantitative Complexity Economics:
//! decomposes detection into focused, single-purpose analyzers for responsibility creep,
//! boundary/transitive/subsystem-cycle violations, behavioral duplicate subsystems,
//! obsolete compatibility layers, state/duplicate-cache bloat, dumping-ground classes,
//! and risk-weighted function complexity outliers.
//! Hard Invariant: 0% I/O.

use crate::domain::arch_baseline::BuiltInventory;
use crate::domain::arch_models::{
    ArchFinding, ArchFindingCategory, EvidenceItem, EvidenceLevel, FindingPriority,
    FunctionProfile, QuantitativeComplexityEconomics,
};
use crate::domain::arch_responsibility::{compute_distribution, detect_subsystem_cycles};
use crate::domain::graph_metrics::CsrGraph;
use crate::domain::joy_rules::{evaluate_zone_dependency, stable_finding_id};
use crate::domain::models::Zone;
use crate::plumbing::code_types::FileAnalysis;
use crate::plumbing::path_utils::is_test_file_path;
use rustc_hash::FxHashMap;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub fn detect_kernel_and_arch_findings(
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
) -> Vec<ArchFinding> {
    let mut path_to_idx: FxHashMap<&str, usize> = FxHashMap::default();
    for (i, a) in analyses.iter().enumerate() {
        path_to_idx.insert(a.relative_path.as_str(), i);
    }

    let mut findings = Vec::new();
    detect_responsibility_creep(analyses, inv, &path_to_idx, &mut findings);
    detect_boundary_and_transitive_creep(analyses, inv, &mut findings);
    detect_duplicate_subsystems(analyses, inv, &mut findings);
    detect_obsolete_compatibility(analyses, inv, &path_to_idx, &mut findings);
    detect_state_and_duplicate_caches(inv, &path_to_idx, &mut findings);
    detect_dumping_grounds_and_outliers(inv, &path_to_idx, &mut findings);

    findings.sort_by(|a, b| {
        b.priority_score
            .total_cmp(&a.priority_score)
            .then_with(|| a.finding_id.cmp(&b.finding_id))
    });
    findings
}

fn detect_responsibility_creep(
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
    path_to_idx: &FxHashMap<&str, usize>,
    findings: &mut Vec<ArchFinding>,
) {
    for f in &inv.functions {
        let idx = path_to_idx.get(f.file.as_str()).copied();
        let zone = idx.map(|i| inv.file_zones[i]).unwrap_or(Zone::Core);
        let is_creep = match zone {
            Zone::Domain => !f.io_ops.is_empty() || !f.persistence_ops.is_empty(),
            Zone::Core => {
                !f.io_ops.is_empty()
                    || f.responsibility_tags
                        .contains(&"presentation_formatting".to_string())
            }
            _ => false,
        };
        if !is_creep {
            continue;
        }
        let declared_pure = idx
            .and_then(|i| analyses[i].declared_zone.as_deref())
            .is_some_and(|z| {
                z.eq_ignore_ascii_case("domain") || z.eq_ignore_ascii_case("plumbing")
            });
        let confidence = if declared_pure {
            EvidenceLevel::Contradicted
        } else {
            EvidenceLevel::Observed
        };
        let msg = format!(
            "Responsibility creep in {} zone: `{}` performs {:?}",
            zone.as_str(),
            f.qualified_name,
            f.responsibility_tags
        );
        let mut ev = vec![EvidenceItem {
            level: EvidenceLevel::Observed,
            source_file: f.file.clone(),
            line: f.start_line,
            claim: format!(
                "Function `{}` contains io_ops={:?}, persistence_ops={:?}",
                f.qualified_name, f.io_ops, f.persistence_ops
            ),
            provenance: "ast_or_polyglot_function_extractor".to_string(),
        }];
        if declared_pure {
            ev.push(EvidenceItem {
                level: EvidenceLevel::Contradicted,
                source_file: f.file.clone(),
                line: 1,
                claim: format!(
                    "Explicit [LAYER: {}] header contradicts observed side effects in `{}`",
                    zone.as_str().to_uppercase(),
                    f.qualified_name
                ),
                provenance: "header_vs_behavior_cross_check".to_string(),
            });
        }
        findings.push(ArchFinding {
            finding_id: stable_finding_id("ARCH-CREEP", &f.file, f.start_line, &msg),
            category: ArchFindingCategory::ResponsibilityCreep,
            priority: FindingPriority::High,
            priority_score: 85.0,
            subsystem: f.subsystem.clone(),
            file: f.file.clone(),
            line: f.start_line,
            affected_components: vec![f.subsystem.clone(), f.function_id.clone()],
            responsible_functions: vec![f.function_id.clone()],
            dependency_path: vec![f.file.clone()],
            responsibility_explanation: msg,
            behavioral_risk:
                "Couples kernel/domain logic to I/O, persistence, or presentation side effects"
                    .to_string(),
            confidence,
            evidence: ev,
            recommended_action:
                "Extract side-effecting operations behind a Domain interface trait into Infrastructure or UI."
                    .to_string(),
            validation_requirements: f.test_contracts.clone(),
            remediation_status: "open".to_string(),
        });
    }
}

fn detect_boundary_and_transitive_creep(
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
    findings: &mut Vec<ArchFinding>,
) {
    for edge in &inv.resolved_edges {
        let src = &analyses[edge.from];
        let dst = &analyses[edge.to];
        if is_test_file_path(&src.relative_path) || is_test_file_path(&dst.relative_path) {
            continue;
        }
        let src_zone = inv.file_zones[edge.from];
        let dst_zone = inv.file_zones[edge.to];
        if let Some((code, reason)) = evaluate_zone_dependency(src_zone, dst_zone, false) {
            if is_composition_root(&src.relative_path) {
                continue;
            }
            let path = shortest_dependency_path(&inv.graph, edge.from, edge.to, analyses);
            let cat = if src_zone == Zone::Core && dst_zone == Zone::Infrastructure {
                ArchFindingCategory::DependencyCreep
            } else {
                ArchFindingCategory::BoundaryViolation
            };
            findings.push(ArchFinding {
                finding_id: stable_finding_id(code, &src.relative_path, 1, &dst.relative_path),
                category: cat,
                priority: FindingPriority::High,
                priority_score: 82.0,
                subsystem: inv.file_to_subsystem[edge.from].clone(),
                file: src.relative_path.clone(),
                line: 1,
                affected_components: vec![src.relative_path.clone(), dst.relative_path.clone()],
                responsible_functions: functions_in_file(&inv.functions, &src.relative_path, 3),
                dependency_path: path,
                responsibility_explanation: reason,
                behavioral_risk:
                    "Cross-boundary coupling increases blast radius and breaks layer substitutability"
                        .to_string(),
                confidence: EvidenceLevel::Observed,
                evidence: vec![EvidenceItem {
                    level: EvidenceLevel::Observed,
                    source_file: src.relative_path.clone(),
                    line: 1,
                    claim: format!("Imports `{}` via specifier `{}`", dst.relative_path, edge.specifier),
                    provenance: "import_resolution_graph".to_string(),
                }],
                recommended_action:
                    "Invert dependency through a Domain interface or route via allowed directional layer."
                        .to_string(),
                validation_requirements: vec!["Run cross-zone boundary and integration tests".to_string()],
                remediation_status: "open".to_string(),
            });
        }
    }

    // Transitive kernel dependency creep (depth 2..=4 via CsrGraph)
    for (start_idx, src) in analyses.iter().enumerate() {
        if is_test_file_path(&src.relative_path) || is_composition_root(&src.relative_path) {
            continue;
        }
        let src_zone = inv.file_zones[start_idx];
        if !matches!(src_zone, Zone::Domain | Zone::Core) {
            continue;
        }
        if let Some(path) =
            find_transitive_zone_creep(&inv.graph, start_idx, src_zone, &inv.file_zones, analyses)
        {
            let target_file = path.last().cloned().unwrap_or_default();
            let reason = format!(
                "Transitive dependency creep from {} (`{}`) into `{}` via {} hops",
                src_zone.as_str().to_uppercase(),
                src.relative_path,
                target_file,
                path.len() - 1
            );
            findings.push(ArchFinding {
                finding_id: stable_finding_id(
                    "ARCH-TRANS-CREEP",
                    &src.relative_path,
                    1,
                    &target_file,
                ),
                category: ArchFindingCategory::DependencyCreep,
                priority: FindingPriority::High,
                priority_score: 79.0,
                subsystem: inv.file_to_subsystem[start_idx].clone(),
                file: src.relative_path.clone(),
                line: 1,
                affected_components: path.clone(),
                responsible_functions: functions_in_file(&inv.functions, &src.relative_path, 3),
                dependency_path: path.clone(),
                responsibility_explanation: reason,
                behavioral_risk:
                    "Transitive dependency pulls forbidden outer-layer code into kernel paths"
                        .to_string(),
                confidence: EvidenceLevel::Corroborated,
                evidence: vec![EvidenceItem {
                    level: EvidenceLevel::Corroborated,
                    source_file: src.relative_path.clone(),
                    line: 1,
                    claim: format!("Transitive path: {}", path.join(" -> ")),
                    provenance: "csr_transitive_bfs_paths".to_string(),
                }],
                recommended_action:
                    "Break intermediate boundary leak with a Domain trait/interface.".to_string(),
                validation_requirements: vec![
                    "Run cross-zone boundary and integration tests".to_string(),
                ],
                remediation_status: "open".to_string(),
            });
        }
    }

    // Subsystem-level circular dependencies (even when no individual file-level cycle exists)
    for cyc in detect_subsystem_cycles(&inv.subsystems) {
        let lead = cyc.first().cloned().unwrap_or_default();
        let chain = cyc.join(" -> ");
        findings.push(ArchFinding {
            finding_id: stable_finding_id("ARCH-SUB-CYCLE", &lead, 1, &chain),
            category: ArchFindingCategory::BoundaryViolation,
            priority: FindingPriority::High,
            priority_score: 80.0,
            subsystem: lead.clone(),
            file: lead.clone(),
            line: 1,
            affected_components: cyc.clone(),
            responsible_functions: Vec::new(),
            dependency_path: cyc,
            responsibility_explanation: format!("Circular subsystem dependency cycle: {chain} -> {lead}"),
            behavioral_risk: "Bidirectional subsystem coupling prevents independent maintenance and testing".to_string(),
            confidence: EvidenceLevel::Observed,
            evidence: vec![EvidenceItem {
                level: EvidenceLevel::Observed,
                source_file: lead,
                line: 1,
                claim: format!("Subsystem cycle detected across {chain}"),
                provenance: "subsystem_csr_tarjan_scc".to_string(),
            }],
            recommended_action: "Invert one direction through a shared Domain interface or extract shared leaf module.".to_string(),
            validation_requirements: vec!["Run integration tests covering all subsystems in cycle".to_string()],
            remediation_status: "open".to_string(),
        });
    }
}

fn detect_duplicate_subsystems(
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
    findings: &mut Vec<ArchFinding>,
) {
    let mut hash_clusters: BTreeMap<String, Vec<(&str, &str, &str)>> = BTreeMap::new();
    for (fi, a) in analyses.iter().enumerate() {
        if is_test_file_path(&a.relative_path) {
            continue;
        }
        let sub = inv.file_to_subsystem[fi].as_str();
        for f in &a.arch.functions {
            if let Some(h) = &f.normalized_behavior_hash {
                hash_clusters.entry(h.clone()).or_default().push((
                    sub,
                    a.relative_path.as_str(),
                    f.qualified_name.as_str(),
                ));
            }
        }
    }
    let mut sub_pair_overlaps: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for entries in hash_clusters.values() {
        let distinct_subs: BTreeSet<&str> = entries.iter().map(|e| e.0).collect();
        if distinct_subs.len() >= 2 {
            let subs: Vec<&str> = distinct_subs.into_iter().collect();
            let pair = (subs[0].to_string(), subs[1].to_string());
            let detail = format!(
                "{}:{} <-> {}:{}",
                entries[0].1, entries[0].2, entries[1].1, entries[1].2
            );
            sub_pair_overlaps.entry(pair).or_default().push(detail);
        }
    }
    for ((sub_a, sub_b), overlaps) in sub_pair_overlaps {
        if overlaps.len() >= 2 {
            let msg = format!(
                "Behavioral overlap across subsystems `{sub_a}` and `{sub_b}` ({} matching normalized function behaviors)",
                overlaps.len()
            );
            findings.push(ArchFinding {
                finding_id: stable_finding_id("ARCH-DUP-SUB", &sub_a, 1, &sub_b),
                category: ArchFindingCategory::DuplicateSubsystem,
                priority: FindingPriority::Medium,
                priority_score: 68.0,
                subsystem: sub_a.clone(),
                file: sub_a.clone(),
                line: 1,
                affected_components: vec![sub_a, sub_b],
                responsible_functions: overlaps.iter().take(5).cloned().collect(),
                dependency_path: overlaps,
                responsibility_explanation: msg,
                behavioral_risk: "Divergent bug fixes across behaviorally overlapping implementations".to_string(),
                confidence: EvidenceLevel::Corroborated,
                evidence: vec![EvidenceItem {
                    level: EvidenceLevel::Corroborated,
                    source_file: "<workspace>".to_string(),
                    line: 1,
                    claim: "Multiple normalized function behavior hashes match across distinct subsystems".to_string(),
                    provenance: "normalized_behavior_hash_clustering".to_string(),
                }],
                recommended_action: "Consolidate shared behavior into a single canonical module after verifying contract parity.".to_string(),
                validation_requirements: vec!["Verify unit and integration contracts for both subsystems".to_string()],
                remediation_status: "open".to_string(),
            });
        }
    }
}

fn detect_obsolete_compatibility(
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
    path_to_idx: &FxHashMap<&str, usize>,
    findings: &mut Vec<ArchFinding>,
) {
    for a in analyses {
        if is_test_file_path(&a.relative_path) {
            continue;
        }
        let has_uncertainty = !a.arch.uncertainties.is_empty();
        for leg in &a.rot.legacy_sediment {
            if leg.kind != "DEPRECATED_DECLARATION" && leg.kind != "LEGACY_SHIM_NAME" {
                continue;
            }
            let conf = if has_uncertainty {
                EvidenceLevel::Inferred
            } else {
                EvidenceLevel::Observed
            };
            findings.push(ArchFinding {
                finding_id: stable_finding_id("ARCH-OBSOLETE", &a.relative_path, leg.line, &leg.name),
                category: ArchFindingCategory::ObsoleteCompatibility,
                priority: FindingPriority::Low,
                priority_score: 45.0,
                subsystem: path_to_idx
                    .get(a.relative_path.as_str())
                    .map(|&i| inv.file_to_subsystem[i].clone())
                    .unwrap_or_default(),
                file: a.relative_path.clone(),
                line: leg.line,
                affected_components: vec![leg.name.clone()],
                responsible_functions: vec![format!("{}:{}", a.relative_path, leg.name)],
                dependency_path: vec![a.relative_path.clone()],
                responsibility_explanation: leg.detail.clone(),
                behavioral_risk: if has_uncertainty {
                    "Dynamic dispatch/reflection/macros present; static non-usage is NOT proof of dead code".to_string()
                } else {
                    "Compatibility shim retains maintenance surface".to_string()
                },
                confidence: conf,
                evidence: vec![EvidenceItem {
                    level: conf,
                    source_file: a.relative_path.clone(),
                    line: leg.line,
                    claim: leg.detail.clone(),
                    provenance: "legacy_sediment_and_uncertainty_correlation".to_string(),
                }],
                recommended_action: if has_uncertainty {
                    "Verify runtime/dynamic consumers before retiring compatibility shim.".to_string()
                } else {
                    "Retire compatibility shim after confirming zero external consumers.".to_string()
                },
                validation_requirements: vec!["Check runtime/plugin registrations and public API consumers".to_string()],
                remediation_status: "open".to_string(),
            });
        }
    }
}

fn detect_state_and_duplicate_caches(
    inv: &BuiltInventory,
    path_to_idx: &FxHashMap<&str, usize>,
    findings: &mut Vec<ArchFinding>,
) {
    let mut cache_files: BTreeSet<String> = BTreeSet::new();
    let mut cache_ids: Vec<String> = Vec::new();
    for s in &inv.states {
        if s.kind == "cache" {
            cache_files.insert(s.file.clone());
            cache_ids.push(s.state_id.clone());
        }
        if s.is_unbounded
            || (s.kind == "cache" && !s.has_eviction_or_cleanup)
            || (s.is_mutable && s.kind == "global_mutable" && !s.has_sync_primitive)
        {
            let mut risk = Vec::new();
            if s.is_unbounded {
                risk.push("unbounded collection growth");
            }
            if s.kind == "cache" && !s.has_eviction_or_cleanup {
                risk.push("no static eviction/cleanup policy detected");
            }
            if s.is_mutable && !s.has_sync_primitive {
                risk.push("shared mutable state without synchronization primitive");
            }
            findings.push(ArchFinding {
                finding_id: stable_finding_id("ARCH-STATE", &s.file, s.line, &s.name),
                category: ArchFindingCategory::StateCacheBloat,
                priority: FindingPriority::Medium,
                priority_score: 70.0,
                subsystem: s.subsystem.clone(),
                file: s.file.clone(),
                line: s.line,
                affected_components: vec![s.state_id.clone()],
                responsible_functions: functions_in_file(&inv.functions, &s.file, 3),
                dependency_path: vec![s.file.clone()],
                responsibility_explanation: format!("State `{}` ({}): {} (runtime memory unmeasured)", s.name, s.kind, risk.join(", ")),
                behavioral_risk: "Potential unbounded memory growth, stale entries, or contention".to_string(),
                confidence: EvidenceLevel::Observed,
                evidence: vec![EvidenceItem {
                    level: EvidenceLevel::Observed,
                    source_file: s.file.clone(),
                    line: s.line,
                    claim: s.detail.clone(),
                    provenance: "state_inventory_extractor".to_string(),
                }],
                recommended_action: "Add bounded capacity/eviction or encapsulate state lifecycle behind explicit owner.".to_string(),
                validation_requirements: vec!["Verify cache invalidation and bounded memory invariants".to_string()],
                remediation_status: "open".to_string(),
            });
        }
    }
    if cache_files.len() >= 2 {
        let lead = cache_files.iter().next().cloned().unwrap_or_default();
        let files_vec: Vec<String> = cache_files.into_iter().collect();
        findings.push(ArchFinding {
            finding_id: stable_finding_id("ARCH-DUP-CACHE", &lead, 1, &files_vec.join(",")),
            category: ArchFindingCategory::StateCacheBloat,
            priority: FindingPriority::Medium,
            priority_score: 66.0,
            subsystem: path_to_idx
                .get(lead.as_str())
                .map(|&i| inv.file_to_subsystem[i].clone())
                .unwrap_or_default(),
            file: lead,
            line: 1,
            affected_components: cache_ids,
            responsible_functions: Vec::new(),
            dependency_path: files_vec.clone(),
            responsibility_explanation: format!(
                "Duplicate cache surfaces detected across {} distinct files ({})",
                files_vec.len(),
                files_vec.join(", ")
            ),
            behavioral_risk:
                "Fragmented cache invalidation can serve stale entries across subsystems"
                    .to_string(),
            confidence: EvidenceLevel::Inferred,
            evidence: vec![EvidenceItem {
                level: EvidenceLevel::Inferred,
                source_file: "<workspace>".to_string(),
                line: 1,
                claim: format!("{} independent cache state records found", files_vec.len()),
                provenance: "state_inventory_cross_correlation".to_string(),
            }],
            recommended_action:
                "Consolidate overlapping caches or coordinate explicit invalidation keys."
                    .to_string(),
            validation_requirements: vec![
                "Verify cache invalidation consistency across writers".to_string(),
            ],
            remediation_status: "open".to_string(),
        });
    }
}

fn detect_dumping_grounds_and_outliers(
    inv: &BuiltInventory,
    path_to_idx: &FxHashMap<&str, usize>,
    findings: &mut Vec<ArchFinding>,
) {
    for c in &inv.classes {
        if c.is_dumping_ground {
            findings.push(ArchFinding {
                finding_id: stable_finding_id("ARCH-DUMP-CLS", &c.file, c.start_line, &c.name),
                category: ArchFindingCategory::DumpingGroundClass,
                priority: FindingPriority::High,
                priority_score: 78.0,
                subsystem: c.subsystem.clone(),
                file: c.file.clone(),
                line: c.start_line,
                affected_components: vec![c.class_id.clone()],
                responsible_functions: functions_in_file(&inv.functions, &c.file, 5),
                dependency_path: vec![c.file.clone()],
                responsibility_explanation: format!(
                    "Class `{}` accumulates {} unrelated responsibilities {:?} with cohesion={:.2}",
                    c.name, c.responsibility_count, c.responsibilities, c.cohesion_score
                ),
                behavioral_risk: "High change-impact blast radius and tangled state ownership"
                    .to_string(),
                confidence: EvidenceLevel::Observed,
                evidence: vec![EvidenceItem {
                    level: EvidenceLevel::Observed,
                    source_file: c.file.clone(),
                    line: c.start_line,
                    claim: format!(
                        "{} responsibilities, {} mutable fields, max method complexity {}",
                        c.responsibility_count,
                        c.mutable_fields.len(),
                        c.max_method_complexity
                    ),
                    provenance: "class_profile_analyzer".to_string(),
                }],
                recommended_action:
                    "Decompose unrelated responsibilities into cohesive collaborating types."
                        .to_string(),
                validation_requirements: vec![
                    "Preserve public interface contracts and state invariants".to_string(),
                ],
                remediation_status: "open".to_string(),
            });
        }
    }

    for f in &inv.functions {
        if !f.is_complexity_outlier {
            continue;
        }
        let blast = path_to_idx
            .get(f.file.as_str())
            .map(|&idx| inv.blast_radius_by_file[idx])
            .unwrap_or(0);
        let score = (45.0
            + f.cognitive_complexity as f64 * 0.5
            + f.cyclomatic_complexity as f64 * 0.5
            + blast as f64 * 2.0)
            .min(98.0);
        findings.push(ArchFinding {
            finding_id: stable_finding_id("ARCH-FN-OUTLIER", &f.file, f.start_line, &f.qualified_name),
            category: ArchFindingCategory::FunctionComplexityOutlier,
            priority: if score >= 80.0 || f.cyclomatic_complexity >= 30 || f.cognitive_complexity >= 55 {
                FindingPriority::High
            } else {
                FindingPriority::Medium
            },
            priority_score: score,
            subsystem: f.subsystem.clone(),
            file: f.file.clone(),
            line: f.start_line,
            affected_components: vec![f.function_id.clone()],
            responsible_functions: vec![f.function_id.clone()],
            dependency_path: vec![f.file.clone()],
            responsibility_explanation: format!(
                "Function `{}` is a complexity outlier (blast={}): {}",
                f.qualified_name,
                blast,
                f.outlier_reasons.join(", ")
            ),
            behavioral_risk: "Concentrated decision/branching logic increases defect probability and review cost".to_string(),
            confidence: EvidenceLevel::Observed,
            evidence: vec![EvidenceItem {
                level: EvidenceLevel::Observed,
                source_file: f.file.clone(),
                line: f.start_line,
                claim: format!("cyclomatic={}, cognitive={}, nesting={}, blast_radius={}", f.cyclomatic_complexity, f.cognitive_complexity, f.max_nesting_depth, blast),
                provenance: "function_complexity_profiler".to_string(),
            }],
            recommended_action: "Decompose inner decision branches into focused, pure helper functions.".to_string(),
            validation_requirements: f.test_contracts.clone(),
            remediation_status: "open".to_string(),
        });
    }
}

pub fn compute_economics(
    inv: &BuiltInventory,
    findings: &[ArchFinding],
    scan_ms: f64,
    test_case_count: usize,
) -> QuantitativeComplexityEconomics {
    let cyc_vals: Vec<usize> = inv
        .functions
        .iter()
        .map(|f| f.cyclomatic_complexity)
        .collect();
    let cog_vals: Vec<usize> = inv
        .functions
        .iter()
        .map(|f| f.cognitive_complexity)
        .collect();
    let cyc_dist = compute_distribution(&cyc_vals, 0);
    let cog_dist = compute_distribution(&cog_vals, 0);

    let mean_cohesion = if inv.classes.is_empty() {
        1.0
    } else {
        (inv.classes.iter().map(|c| c.cohesion_score).sum::<f64>() / inv.classes.len() as f64
            * 100.0)
            .round()
            / 100.0
    };
    let mean_blast = if inv.classes.is_empty() {
        0.0
    } else {
        (inv.classes
            .iter()
            .map(|c| c.blast_radius as f64)
            .sum::<f64>()
            / inv.classes.len() as f64
            * 100.0)
            .round()
            / 100.0
    };
    let cov_sub_ratio = if inv.subsystems.is_empty() {
        0.0
    } else {
        (inv.subsystems
            .iter()
            .map(|s| s.test_coverage_ratio)
            .sum::<f64>()
            / inv.subsystems.len() as f64
            * 100.0)
            .round()
            / 100.0
    };
    let obs_count = findings
        .iter()
        .filter(|f| {
            matches!(
                f.confidence,
                EvidenceLevel::Observed | EvidenceLevel::Corroborated
            )
        })
        .count();
    let obs_ratio = if findings.is_empty() {
        1.0
    } else {
        (obs_count as f64 / findings.len() as f64 * 100.0).round() / 100.0
    };

    QuantitativeComplexityEconomics {
        structural_size_files: inv.workspace.total_files,
        structural_size_subsystems: inv.workspace.total_subsystems,
        structural_size_classes: inv.workspace.total_classes,
        structural_size_functions: inv.workspace.total_functions,
        function_cyclomatic_p90: cyc_dist.p90,
        function_cognitive_p90: cog_dist.p90,
        function_outlier_count: inv
            .functions
            .iter()
            .filter(|f| f.is_complexity_outlier)
            .count(),
        class_mean_cohesion: mean_cohesion,
        class_dumping_ground_count: inv.classes.iter().filter(|c| c.is_dumping_ground).count(),
        dependency_total_edges: inv.workspace.total_internal_edges,
        dependency_external_count: inv.workspace.total_external_dependencies,
        architecture_boundary_violations: findings
            .iter()
            .filter(|f| {
                matches!(
                    f.category,
                    ArchFindingCategory::BoundaryViolation | ArchFindingCategory::DependencyCreep
                )
            })
            .count(),
        architecture_cycles: inv.subsystems.iter().map(|s| s.cycle_count).sum(),
        kernel_responsibility_creep_count: findings
            .iter()
            .filter(|f| matches!(f.category, ArchFindingCategory::ResponsibilityCreep))
            .count(),
        kernel_dependency_surface: inv.critical_files.len(),
        state_total_records: inv.states.len(),
        state_unbounded_caches: inv.states.iter().filter(|s| s.is_unbounded).count(),
        execution_critical_path_files: inv.workspace.critical_execution_paths.len(),
        maintainability_mean_blast_radius: mean_blast,
        qa_test_cases: test_case_count,
        qa_subsystem_coverage_ratio: cov_sub_ratio,
        performance_scan_ms: scan_ms,
        confidence_observed_ratio: obs_ratio,
        confidence_unresolved_count: inv.workspace.unresolved_relationships,
    }
}

fn is_composition_root(rel: &str) -> bool {
    rel.ends_with("lib.rs") || rel.ends_with("main.rs") || rel.ends_with("index.ts")
}

fn find_transitive_zone_creep(
    graph: &CsrGraph,
    start: usize,
    src_zone: Zone,
    file_zones: &[Zone],
    analyses: &[FileAnalysis],
) -> Option<Vec<String>> {
    let mut visited = vec![false; graph.node_count];
    let mut parent = vec![usize::MAX; graph.node_count];
    let mut depth = vec![0usize; graph.node_count];
    let mut q = VecDeque::new();
    visited[start] = true;
    q.push_back(start);

    while let Some(curr) = q.pop_front() {
        let d = depth[curr];
        if d >= 2 {
            let tz = file_zones[curr];
            let forbidden = match src_zone {
                Zone::Domain => matches!(tz, Zone::Infrastructure | Zone::Ui),
                Zone::Core => tz == Zone::Ui,
                _ => false,
            };
            if forbidden {
                let mut path = Vec::new();
                let mut cur = curr;
                while cur != usize::MAX {
                    path.push(analyses[cur].relative_path.clone());
                    if cur == start {
                        break;
                    }
                    cur = parent[cur];
                }
                path.reverse();
                return Some(path);
            }
        }
        if d >= 4 {
            continue;
        }
        for &nxt in graph.out_neighbors(curr as u32) {
            let ni = nxt as usize;
            if !visited[ni] {
                visited[ni] = true;
                parent[ni] = curr;
                depth[ni] = d + 1;
                q.push_back(ni);
            }
        }
    }
    None
}

fn shortest_dependency_path(
    graph: &CsrGraph,
    start: usize,
    target: usize,
    analyses: &[FileAnalysis],
) -> Vec<String> {
    let mut visited = vec![false; graph.node_count];
    let mut parent = vec![usize::MAX; graph.node_count];
    let mut q = VecDeque::new();
    visited[start] = true;
    q.push_back(start);

    while let Some(curr) = q.pop_front() {
        if curr == target {
            break;
        }
        for &nxt in graph.out_neighbors(curr as u32) {
            let ni = nxt as usize;
            if !visited[ni] {
                visited[ni] = true;
                parent[ni] = curr;
                q.push_back(ni);
            }
        }
    }
    if !visited[target] {
        return vec![
            analyses[start].relative_path.clone(),
            analyses[target].relative_path.clone(),
        ];
    }
    let mut path = Vec::new();
    let mut cur = target;
    while cur != usize::MAX {
        path.push(analyses[cur].relative_path.clone());
        if cur == start {
            break;
        }
        cur = parent[cur];
    }
    path.reverse();
    path
}

fn functions_in_file(functions: &[FunctionProfile], file: &str, limit: usize) -> Vec<String> {
    functions
        .iter()
        .filter(|f| f.file == file)
        .take(limit)
        .map(|f| f.function_id.clone())
        .collect()
}
