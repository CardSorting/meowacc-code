// [LAYER: DOMAIN]
//! Pure Domain Impact Graphs, Evidence-Gated Remediation Proposals, Historical Diffing,
//! and Entity Explainability (subsystem, class, function, and module).
//! Hard Invariant: 0% I/O.

use crate::domain::arch_baseline::BuiltInventory;
use crate::domain::arch_models::{
    ArchFinding, ArchFindingCategory, ArchitecturalBaseline, BaselineDiff, ClassProfile,
    DimensionDelta, EntityExplainAnswer, EvidenceLevel, FunctionProfile, ImpactGraph,
    ImprovementClassification, RemediationCategory, RemediationProposal, SubsystemProfile,
};
use crate::domain::joy_rules::stable_finding_id;
use crate::plumbing::code_types::FileAnalysis;
use rustc_hash::FxHashSet;
use std::collections::{BTreeSet, VecDeque};

pub fn build_impact_graph(
    target: &str,
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
) -> ImpactGraph {
    let mut direct_callers = BTreeSet::new();
    let mut transitive_callers = BTreeSet::new();
    let mut interface_consumers = BTreeSet::new();
    let mut test_contracts = BTreeSet::new();
    let mut shared_state = BTreeSet::new();
    let mut persistence_paths = BTreeSet::new();
    let mut public_interfaces = BTreeSet::new();
    let mut uncertainty_reasons = BTreeSet::new();

    let mut matched_files: Vec<usize> = Vec::new();
    for (i, a) in analyses.iter().enumerate() {
        if a.relative_path == target
            || target.starts_with(&format!("{}:", a.relative_path))
            || inv.file_to_subsystem[i] == target
        {
            matched_files.push(i);
        }
    }

    // Collect trait/interface names defined in matched files or matching target
    let mut target_interfaces: BTreeSet<String> = BTreeSet::new();
    for c in &inv.classes {
        if (c.kind == "trait" || c.kind == "interface")
            && (c.file == target
                || c.class_id == target
                || c.name == target
                || c.subsystem == target)
        {
            target_interfaces.insert(c.name.clone());
        }
    }
    for c in &inv.classes {
        if c.implements
            .iter()
            .any(|imp| target_interfaces.contains(imp))
        {
            interface_consumers.insert(c.class_id.clone());
        }
    }

    for &fi in &matched_files {
        for &caller in inv.graph.in_neighbors(fi as u32) {
            direct_callers.insert(analyses[caller as usize].relative_path.clone());
            if !target_interfaces.is_empty() {
                interface_consumers.insert(analyses[caller as usize].relative_path.clone());
            }
        }
        let mut visited = FxHashSet::default();
        let mut q = VecDeque::new();
        visited.insert(fi);
        q.push_back(fi);
        while let Some(curr) = q.pop_front() {
            for &caller in inv.graph.in_neighbors(curr as u32) {
                let ci = caller as usize;
                if visited.insert(ci) {
                    transitive_callers.insert(analyses[ci].relative_path.clone());
                    q.push_back(ci);
                }
            }
        }
        for u in &analyses[fi].arch.uncertainties {
            uncertainty_reasons.insert(format!(
                "{}:{}: {}",
                analyses[fi].relative_path, u.line, u.detail
            ));
        }
        for exp in &analyses[fi].exports {
            public_interfaces.insert(format!("{}:{}", analyses[fi].relative_path, exp.name));
        }
    }
    for f in &inv.functions {
        if f.file == target || f.function_id == target || f.subsystem == target {
            for c in &f.direct_callers {
                direct_callers.insert(c.clone());
            }
            for tc in &f.test_contracts {
                test_contracts.insert(tc.clone());
            }
            for p in &f.persistence_ops {
                persistence_paths.insert(p.clone());
            }
        }
    }
    for s in &inv.states {
        if s.file == target || s.subsystem == target {
            shared_state.insert(s.state_id.clone());
        }
    }

    let has_uncertainty = !uncertainty_reasons.is_empty();
    let scope = if has_uncertainty || !public_interfaces.is_empty() || transitive_callers.len() >= 5
    {
        "expanded_full_workspace_and_contract_suite".to_string()
    } else if !test_contracts.is_empty() {
        "targeted_unit_and_integration_contracts".to_string()
    } else {
        "conservative_full_suite_no_mapped_contracts".to_string()
    };

    ImpactGraph {
        target: target.to_string(),
        direct_callers: direct_callers.into_iter().take(25).collect(),
        transitive_callers: transitive_callers.into_iter().take(40).collect(),
        interface_consumers: interface_consumers.into_iter().take(25).collect(),
        shared_state_touched: shared_state.into_iter().collect(),
        persistence_paths: persistence_paths.into_iter().collect(),
        public_interfaces: public_interfaces.into_iter().take(25).collect(),
        test_contracts: test_contracts.into_iter().take(25).collect(),
        has_uncertainty,
        uncertainty_reasons: uncertainty_reasons.into_iter().collect(),
        recommended_validation_scope: scope,
    }
}

pub fn generate_remediation_proposals(
    findings: &[ArchFinding],
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
) -> Vec<RemediationProposal> {
    findings
        .iter()
        .take(30)
        .map(|f| {
            let category = match f.category {
                ArchFindingCategory::ResponsibilityCreep => RemediationCategory::ResponsibilityExtraction,
                ArchFindingCategory::DependencyCreep => RemediationCategory::CriticalPathDependencyReduction,
                ArchFindingCategory::DuplicateSubsystem => RemediationCategory::DuplicateConsolidation,
                ArchFindingCategory::ObsoleteCompatibility => RemediationCategory::CompatibilityLayerRetirement,
                ArchFindingCategory::StateCacheBloat => RemediationCategory::CacheLifecycleCorrection,
                ArchFindingCategory::BoundaryViolation => RemediationCategory::DependencyInversion,
                ArchFindingCategory::DumpingGroundClass => RemediationCategory::ClassDecomposition,
                ArchFindingCategory::FunctionComplexityOutlier => RemediationCategory::FunctionDecomposition,
                ArchFindingCategory::UnresolvedArchitecture => RemediationCategory::ModuleBoundaryRestoration,
            };
            let impact = build_impact_graph(&f.file, analyses, inv);
            let mut validation = f.validation_requirements.clone();
            if validation.is_empty() {
                validation.push(impact.recommended_validation_scope.clone());
            }
            let unresolved = if impact.has_uncertainty {
                impact.uncertainty_reasons.clone()
            } else {
                Vec::new()
            };
            RemediationProposal {
                proposal_id: stable_finding_id("PROP", &f.finding_id, f.line, &f.file),
                finding_id: f.finding_id.clone(),
                category,
                title: format!("{category:?} in {}", f.file),
                authorized: false,
                affected_components: f.affected_components.clone(),
                source_evidence: f.evidence.clone(),
                dependency_evidence: f.dependency_path.clone(),
                responsibility_evidence: f.responsibility_explanation.clone(),
                behavioral_guarantees: if impact.test_contracts.is_empty() {
                    vec!["No direct test contracts mapped; preserve public interfaces and run full suite".to_string()]
                } else {
                    impact.test_contracts.clone()
                },
                expected_improvement: f.recommended_action.clone(),
                improvement_classification: ImprovementClassification::Estimated,
                behavioral_consequences: vec![f.behavioral_risk.clone()],
                impact,
                required_validation: validation,
                rollback_strategy: "Restore pre-change baseline snapshot / git checkout on affected files".to_string(),
                confidence: f.confidence,
                unresolved_uncertainties: unresolved,
            }
        })
        .collect()
}

pub fn compare_baselines(
    before: &ArchitecturalBaseline,
    after: &ArchitecturalBaseline,
) -> BaselineDiff {
    let dims: Vec<(&str, f64, f64, Option<bool>)> = vec![
        (
            "structural_size_files",
            before.economics.structural_size_files as f64,
            after.economics.structural_size_files as f64,
            None,
        ),
        (
            "structural_size_functions",
            before.economics.structural_size_functions as f64,
            after.economics.structural_size_functions as f64,
            None,
        ),
        (
            "function_cyclomatic_p90",
            before.economics.function_cyclomatic_p90 as f64,
            after.economics.function_cyclomatic_p90 as f64,
            Some(true),
        ),
        (
            "function_cognitive_p90",
            before.economics.function_cognitive_p90 as f64,
            after.economics.function_cognitive_p90 as f64,
            Some(true),
        ),
        (
            "function_outlier_count",
            before.economics.function_outlier_count as f64,
            after.economics.function_outlier_count as f64,
            Some(true),
        ),
        (
            "class_mean_cohesion",
            before.economics.class_mean_cohesion,
            after.economics.class_mean_cohesion,
            Some(false),
        ),
        (
            "class_dumping_ground_count",
            before.economics.class_dumping_ground_count as f64,
            after.economics.class_dumping_ground_count as f64,
            Some(true),
        ),
        (
            "architecture_boundary_violations",
            before.economics.architecture_boundary_violations as f64,
            after.economics.architecture_boundary_violations as f64,
            Some(true),
        ),
        (
            "kernel_responsibility_creep_count",
            before.economics.kernel_responsibility_creep_count as f64,
            after.economics.kernel_responsibility_creep_count as f64,
            Some(true),
        ),
        (
            "kernel_dependency_surface",
            before.economics.kernel_dependency_surface as f64,
            after.economics.kernel_dependency_surface as f64,
            Some(true),
        ),
        (
            "state_unbounded_caches",
            before.economics.state_unbounded_caches as f64,
            after.economics.state_unbounded_caches as f64,
            Some(true),
        ),
        (
            "qa_subsystem_coverage_ratio",
            before.economics.qa_subsystem_coverage_ratio,
            after.economics.qa_subsystem_coverage_ratio,
            Some(false),
        ),
        (
            "confidence_unresolved_count",
            before.economics.confidence_unresolved_count as f64,
            after.economics.confidence_unresolved_count as f64,
            Some(true),
        ),
    ];

    let mut deltas = Vec::new();
    let mut regressions = Vec::new();
    let mut improvements = Vec::new();

    for (name, b, a, lower_is_better_opt) in dims {
        let delta = ((a - b) * 100.0).round() / 100.0;
        let dir = if delta.abs() < 1e-6 {
            "unchanged"
        } else if let Some(lower_is_better) = lower_is_better_opt {
            if (lower_is_better && delta < 0.0) || (!lower_is_better && delta > 0.0) {
                improvements.push(format!("{name}: {b} -> {a}"));
                "improved"
            } else {
                regressions.push(format!("{name}: {b} -> {a}"));
                "regressed"
            }
        } else if delta > 0.0 {
            "growing"
        } else {
            "shrinking"
        };
        deltas.push(DimensionDelta {
            dimension: name.to_string(),
            before: b,
            after: a,
            delta,
            direction: dir.to_string(),
            classification: ImprovementClassification::Measured,
        });
    }

    let before_ids: BTreeSet<&str> = before
        .findings
        .iter()
        .map(|f| f.finding_id.as_str())
        .collect();
    let after_ids: BTreeSet<&str> = after
        .findings
        .iter()
        .map(|f| f.finding_id.as_str())
        .collect();
    let new_findings: Vec<String> = after_ids
        .difference(&before_ids)
        .map(|s| (*s).to_string())
        .collect();
    let resolved_findings: Vec<String> = before_ids
        .difference(&after_ids)
        .map(|s| (*s).to_string())
        .collect();
    let historical_findings: Vec<String> = before_ids
        .intersection(&after_ids)
        .map(|s| (*s).to_string())
        .collect();

    if !new_findings.is_empty() {
        regressions.push(format!(
            "{} new architectural finding(s) introduced",
            new_findings.len()
        ));
    }

    let trend = if !regressions.is_empty() && !improvements.is_empty() {
        "mixed"
    } else if !regressions.is_empty() {
        "growing_complexity"
    } else if !improvements.is_empty() {
        "shrinking_complexity"
    } else {
        "stable"
    };

    BaselineDiff {
        before_id: before.baseline_id.clone(),
        after_id: after.baseline_id.clone(),
        before_merkle: before.merkle_root.clone(),
        after_merkle: after.merkle_root.clone(),
        analysis_version_mismatch: before.analysis_version != after.analysis_version,
        trend: trend.to_string(),
        regression_detected: !regressions.is_empty(),
        regressions,
        improvements,
        dimension_deltas: deltas,
        new_findings,
        resolved_findings,
        historical_findings,
    }
}

pub fn explain_entity(
    baseline: &ArchitecturalBaseline,
    query: &str,
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
) -> Result<EntityExplainAnswer, String> {
    let q = query.trim().to_ascii_lowercase();
    if let Some(sub) = baseline
        .subsystems
        .iter()
        .find(|s| s.name.to_ascii_lowercase() == q)
    {
        return Ok(explain_subsystem(sub, analyses, inv));
    }

    let cls_matches: Vec<&ClassProfile> = baseline
        .classes
        .iter()
        .filter(|c| {
            c.class_id.to_ascii_lowercase() == q
                || c.name.to_ascii_lowercase() == q
                || c.class_id.to_ascii_lowercase().ends_with(&q)
        })
        .collect();
    if !cls_matches.is_empty() {
        let exact = cls_matches
            .iter()
            .find(|c| c.class_id.to_ascii_lowercase() == q)
            .copied()
            .unwrap_or(cls_matches[0]);
        let mut ans = explain_class(exact, analyses, inv);
        if cls_matches.len() > 1 && exact.class_id.to_ascii_lowercase() != q {
            let alts: Vec<String> = cls_matches
                .iter()
                .skip(1)
                .take(5)
                .map(|c| c.class_id.clone())
                .collect();
            ans.evidence_level = EvidenceLevel::Inferred;
            ans.cannot_establish.push(format!(
                "Ambiguous query `{query}` matched {} classes (others: {}). Use qualified `file:Class` to disambiguate.",
                cls_matches.len(),
                alts.join(", ")
            ));
        }
        return Ok(ans);
    }

    let fn_matches: Vec<&FunctionProfile> = baseline
        .functions
        .iter()
        .filter(|f| {
            f.function_id.to_ascii_lowercase() == q
                || f.qualified_name.to_ascii_lowercase() == q
                || f.name.to_ascii_lowercase() == q
                || f.function_id.to_ascii_lowercase().ends_with(&q)
        })
        .collect();
    if !fn_matches.is_empty() {
        let exact = fn_matches
            .iter()
            .find(|f| {
                f.function_id.to_ascii_lowercase() == q
                    || f.qualified_name.to_ascii_lowercase() == q
            })
            .copied()
            .unwrap_or(fn_matches[0]);
        let mut ans = explain_function(exact, analyses, inv);
        if fn_matches.len() > 1
            && exact.function_id.to_ascii_lowercase() != q
            && exact.qualified_name.to_ascii_lowercase() != q
        {
            let alts: Vec<String> = fn_matches
                .iter()
                .skip(1)
                .take(5)
                .map(|f| f.function_id.clone())
                .collect();
            ans.evidence_level = EvidenceLevel::Inferred;
            ans.cannot_establish.push(format!(
                "Ambiguous query `{query}` matched {} functions (others: {}). Use qualified `file:Type::method` to disambiguate.",
                fn_matches.len(),
                alts.join(", ")
            ));
        }
        return Ok(ans);
    }

    if let Some((fi, a)) = analyses.iter().enumerate().find(|(_, a)| {
        a.relative_path.to_ascii_lowercase() == q
            || a.relative_path
                .to_ascii_lowercase()
                .ends_with(&format!("/{q}"))
    }) {
        return Ok(explain_module(fi, a, baseline, analyses, inv));
    }
    Err(format!(
        "No subsystem, class, function, or module matched `{query}` in workspace baseline"
    ))
}

fn explain_module(
    fi: usize,
    a: &FileAnalysis,
    baseline: &ArchitecturalBaseline,
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
) -> EntityExplainAnswer {
    let impact = build_impact_graph(&a.relative_path, analyses, inv);
    let sub = &inv.file_to_subsystem[fi];
    let mod_classes: Vec<String> = baseline
        .classes
        .iter()
        .filter(|c| c.file == a.relative_path)
        .map(|c| c.name.clone())
        .collect();
    let mod_funcs: Vec<String> = baseline
        .functions
        .iter()
        .filter(|f| f.file == a.relative_path)
        .map(|f| f.qualified_name.clone())
        .collect();
    let deps_out: Vec<String> = inv
        .graph
        .out_neighbors(fi as u32)
        .iter()
        .map(|&t| analyses[t as usize].relative_path.clone())
        .collect();
    let mut cannot = Vec::new();
    if impact.has_uncertainty {
        cannot.push("Dynamic/uncertain constructs present in module".to_string());
    }
    EntityExplainAnswer {
        query: a.relative_path.clone(),
        entity_kind: "module".to_string(),
        matched_name: a.relative_path.clone(),
        file: a.relative_path.clone(),
        why_it_exists: format!(
            "Module in subsystem `{sub}` ({} classes, {} functions)",
            mod_classes.len(),
            mod_funcs.len()
        ),
        what_it_owns: mod_classes
            .into_iter()
            .chain(impact.shared_state_touched.iter().cloned())
            .collect(),
        what_depends_on_it: impact.direct_callers.clone(),
        what_it_depends_on: deps_out,
        what_it_costs: vec![
            format!(
                "lines={}, code_lines={}, cognitive={}, MI={:.1}",
                a.metrics.line_count,
                a.metrics.code_lines,
                a.metrics.cognitive_complexity,
                a.metrics.maintainability_index
            ),
            format!(
                "functions={}, blast_radius={}",
                mod_funcs.len(),
                impact.transitive_callers.len()
            ),
        ],
        what_happens_if_changed: impact,
        evidence_level: if a.arch.uncertainties.is_empty() {
            EvidenceLevel::Observed
        } else {
            EvidenceLevel::Inferred
        },
        cannot_establish: cannot,
    }
}

fn explain_subsystem(
    sub: &SubsystemProfile,
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
) -> EntityExplainAnswer {
    let impact = build_impact_graph(&sub.name, analyses, inv);
    let mut cannot = Vec::new();
    if sub.test_coverage_ratio == 0.0 {
        cannot.push("No automated test contracts mapped to this subsystem".to_string());
    }
    if impact.has_uncertainty {
        cannot.push(
            "Dynamic dispatch/reflection/macros limit complete call-graph certainty".to_string(),
        );
    }
    EntityExplainAnswer {
        query: sub.name.clone(),
        entity_kind: "subsystem".to_string(),
        matched_name: sub.name.clone(),
        file: sub.files.first().cloned().unwrap_or_default(),
        why_it_exists: sub.stated_purpose.clone(),
        what_it_owns: sub.observed_responsibilities.clone(),
        what_depends_on_it: impact.direct_callers.clone(),
        what_it_depends_on: sub.cross_subsystem_coupling.keys().cloned().collect(),
        what_it_costs: vec![
            format!(
                "{} files, {} classes, {} functions",
                sub.files.len(),
                sub.class_count,
                sub.function_count
            ),
            format!(
                "cyclomatic p90={}, max={}, outliers={}",
                sub.function_complexity.p90,
                sub.function_complexity.max,
                sub.function_complexity.outlier_count
            ),
            format!(
                "blast_potential={}, cycles={}",
                sub.change_propagation_potential, sub.cycle_count
            ),
        ],
        what_happens_if_changed: impact,
        evidence_level: EvidenceLevel::Observed,
        cannot_establish: cannot,
    }
}

fn explain_class(
    cls: &ClassProfile,
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
) -> EntityExplainAnswer {
    let impact = build_impact_graph(&cls.file, analyses, inv);
    let mut cannot = Vec::new();
    if impact.has_uncertainty {
        cannot.push("Dynamic/uncertain constructs present in owning file".to_string());
    }
    cannot.push("Runtime heap footprint is not measured statically".to_string());
    EntityExplainAnswer {
        query: cls.name.clone(),
        entity_kind: cls.kind.clone(),
        matched_name: cls.class_id.clone(),
        file: cls.file.clone(),
        why_it_exists: if cls.is_legitimate_orchestrator {
            format!(
                "Orchestrates {:?} in subsystem `{}`",
                cls.orchestrated_subsystems, cls.subsystem
            )
        } else {
            format!(
                "Implements {:?} in subsystem `{}`",
                cls.responsibilities, cls.subsystem
            )
        },
        what_it_owns: cls
            .mutable_fields
            .iter()
            .map(|f| format!("mutable_field:{f}"))
            .chain(cls.state_signals.iter().cloned())
            .collect(),
        what_depends_on_it: impact.direct_callers.clone(),
        what_it_depends_on: cls
            .injected_deps
            .iter()
            .chain(cls.orchestrated_subsystems.iter())
            .cloned()
            .collect(),
        what_it_costs: vec![
            format!(
                "methods: {} public, {} private, mean_complexity={:.2}, max={}",
                cls.public_method_count,
                cls.private_method_count,
                cls.mean_method_complexity,
                cls.max_method_complexity
            ),
            format!(
                "cohesion={:.2}, fan_in={}, fan_out={}, blast_radius={}",
                cls.cohesion_score, cls.fan_in, cls.fan_out, cls.blast_radius
            ),
        ],
        what_happens_if_changed: impact,
        evidence_level: EvidenceLevel::Observed,
        cannot_establish: cannot,
    }
}

fn explain_function(
    func: &FunctionProfile,
    analyses: &[FileAnalysis],
    inv: &BuiltInventory,
) -> EntityExplainAnswer {
    let impact = build_impact_graph(&func.function_id, analyses, inv);
    let mut cannot = Vec::new();
    if !func.uncertainty_signals.is_empty() {
        cannot.push(format!(
            "Function contains uncertain dynamic constructs: {:?}",
            func.uncertainty_signals
        ));
    }
    if func.direct_callers.is_empty() {
        cannot.push(
            "No static callers resolved (may be entrypoint, trait impl, or dynamically invoked)"
                .to_string(),
        );
    }
    EntityExplainAnswer {
        query: func.qualified_name.clone(),
        entity_kind: "function".to_string(),
        matched_name: func.function_id.clone(),
        file: func.file.clone(),
        why_it_exists: format!(
            "Performs {:?} in subsystem `{}`",
            func.responsibility_tags, func.subsystem
        ),
        what_it_owns: func
            .mutable_state_accesses
            .iter()
            .chain(func.persistence_ops.iter())
            .cloned()
            .collect(),
        what_depends_on_it: func.direct_callers.clone(),
        what_it_depends_on: func.direct_callees.iter().take(15).cloned().collect(),
        what_it_costs: vec![
            format!(
                "cyclomatic={}, cognitive={}, nesting={}, lines={}",
                func.cyclomatic_complexity,
                func.cognitive_complexity,
                func.max_nesting_depth,
                func.line_count
            ),
            format!(
                "io_ops={:?}, concurrency={:?}, blocking={:?}",
                func.io_ops, func.concurrency_ops, func.blocking_ops
            ),
        ],
        what_happens_if_changed: impact,
        evidence_level: if func.uncertainty_signals.is_empty() {
            EvidenceLevel::Observed
        } else {
            EvidenceLevel::Inferred
        },
        cannot_establish: cannot,
    }
}
