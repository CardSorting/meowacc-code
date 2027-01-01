// [LAYER: UI]
//! Presentation formatters for Architectural Intelligence baselines, historical diffs,
//! entity explainability answers, and evidence-gated remediation proposals.

use crate::domain::arch_models::{
    ArchitecturalBaseline, BaselineDiff, EntityExplainAnswer, RemediationProposal,
};
use std::fmt::Write;

pub fn format_arch_baseline_text(b: &ArchitecturalBaseline) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== SPIDER ARCHITECTURAL BASELINE ({}) ===",
        b.baseline_id
    );
    let _ = writeln!(
        out,
        "Workspace: {} files | {} lines ({} code) | {} subsystems | {} classes | {} functions | {} internal edges | {} external deps",
        b.workspace.total_files,
        b.workspace.total_lines,
        b.workspace.total_code_lines,
        b.workspace.total_subsystems,
        b.workspace.total_classes,
        b.workspace.total_functions,
        b.workspace.total_internal_edges,
        b.workspace.total_external_dependencies
    );
    let _ = writeln!(
        out,
        "Economics: cyc_p90={} | cog_p90={} | outliers={} | dumping_classes={} | boundary_violations={} | kernel_creep={} | unbounded_state={} | unresolved={}",
        b.economics.function_cyclomatic_p90,
        b.economics.function_cognitive_p90,
        b.economics.function_outlier_count,
        b.economics.class_dumping_ground_count,
        b.economics.architecture_boundary_violations,
        b.economics.kernel_responsibility_creep_count,
        b.economics.state_unbounded_caches,
        b.economics.confidence_unresolved_count
    );
    let _ = writeln!(
        out,
        "Scan: {:.2}ms | Merkle: {}",
        b.economics.performance_scan_ms,
        &b.merkle_root[..16]
    );

    let _ = writeln!(out, "\n-- Subsystems ({}) --", b.subsystems.len());
    for s in &b.subsystems {
        let _ = writeln!(
            out,
            "  [{}] {} | files={} cls={} fn={} | cov={:.0}% | cyc_p90={} max={} | exceed_boundary={}",
            s.zone.to_uppercase(),
            s.name,
            s.files.len(),
            s.class_count,
            s.function_count,
            s.test_coverage_ratio * 100.0,
            s.function_complexity.p90,
            s.function_complexity.max,
            s.exceeds_intended_boundary
        );
        for ef in s.expensive_functions.iter().take(2) {
            let _ = writeln!(
                out,
                "      -> {}:{} `{}` (cyc={}, cog={}, nest={})",
                ef.file, ef.line, ef.qualified_name, ef.cyclomatic, ef.cognitive, ef.nesting_depth
            );
        }
    }

    if !b.findings.is_empty() {
        let _ = writeln!(
            out,
            "\n-- Top Prioritized Architectural Findings ({} total) --",
            b.findings.len()
        );
        for f in b.findings.iter().take(12) {
            let _ = writeln!(
                out,
                "  [{:?} | {}] {}:{} ({:?}) — {}",
                f.priority,
                f.confidence.as_str(),
                f.file,
                f.line,
                f.category,
                f.responsibility_explanation
            );
            if !f.responsible_functions.is_empty() {
                let _ = writeln!(
                    out,
                    "      functions: {}",
                    f.responsible_functions.join(", ")
                );
            }
        }
    }
    out
}

pub fn format_arch_diff_text(d: &BaselineDiff) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== ARCHITECTURAL BASELINE DIFF ({} -> {}) ===",
        d.before_id, d.after_id
    );
    let _ = writeln!(
        out,
        "Trend: {} | Regression Detected: {}",
        d.trend, d.regression_detected
    );
    if !d.regressions.is_empty() {
        let _ = writeln!(out, "Regressions:");
        for r in &d.regressions {
            let _ = writeln!(out, "  - {r}");
        }
    }
    if !d.improvements.is_empty() {
        let _ = writeln!(out, "Improvements:");
        for imp in &d.improvements {
            let _ = writeln!(out, "  + {imp}");
        }
    }
    let _ = writeln!(
        out,
        "Findings: {} new | {} resolved | {} historical",
        d.new_findings.len(),
        d.resolved_findings.len(),
        d.historical_findings.len()
    );
    out
}

pub fn format_arch_explain_text(a: &EntityExplainAnswer) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== SPIDER EXPLAIN: {} ({}) ===",
        a.matched_name, a.entity_kind
    );
    let _ = writeln!(
        out,
        "File: {} | Evidence: {}",
        a.file,
        a.evidence_level.as_str()
    );
    let _ = writeln!(out, "Why it exists: {}", a.why_it_exists);
    let _ = writeln!(out, "What it owns: {:?}", a.what_it_owns);
    let _ = writeln!(out, "What depends on it: {:?}", a.what_depends_on_it);
    let _ = writeln!(out, "What it depends on: {:?}", a.what_it_depends_on);
    let _ = writeln!(out, "What it costs: {:?}", a.what_it_costs);
    let _ = writeln!(
        out,
        "If changed: {} direct callers, {} transitive callers, validation={}",
        a.what_happens_if_changed.direct_callers.len(),
        a.what_happens_if_changed.transitive_callers.len(),
        a.what_happens_if_changed.recommended_validation_scope
    );
    if !a.cannot_establish.is_empty() {
        let _ = writeln!(out, "Cannot establish (explicit uncertainty):");
        for u in &a.cannot_establish {
            let _ = writeln!(out, "  ? {u}");
        }
    }
    out
}

pub fn format_arch_proposals_text(proposals: &[RemediationProposal]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== EVIDENCE-GATED REMEDIATION PROPOSALS ({} | analysis-only) ===",
        proposals.len()
    );
    for p in proposals.iter().take(15) {
        let _ = writeln!(
            out,
            "[{}] {} (authorized={}, confidence={})",
            p.proposal_id,
            p.title,
            p.authorized,
            p.confidence.as_str()
        );
        let _ = writeln!(out, "  Problem: {}", p.responsibility_evidence);
        let _ = writeln!(out, "  Action: {}", p.expected_improvement);
        let _ = writeln!(out, "  Validation: {}", p.required_validation.join("; "));
        let _ = writeln!(out, "  Rollback: {}", p.rollback_strategy);
    }
    out
}

pub fn format_arch_history_table(baselines: &[ArchitecturalBaseline]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== ARCHITECTURAL BASELINE HISTORY ({} saved) ===",
        baselines.len()
    );
    if baselines.is_empty() {
        let _ = writeln!(
            out,
            "No saved baselines found. Run `meow-joy arch baseline <target> --save`."
        );
        return out;
    }
    let _ = writeln!(
        out,
        "{:<28} {:>6} {:>7} {:>8} {:>8} {:>9} {:>8}  MERKLE",
        "ID", "FILES", "FUNCS", "OUTLIERS", "BOUNDARY", "UNBOUNDED", "FINDINGS"
    );
    for b in baselines {
        let _ = writeln!(
            out,
            "{:<28} {:>6} {:>7} {:>8} {:>8} {:>9} {:>8}  {}",
            b.baseline_id,
            b.workspace.total_files,
            b.workspace.total_functions,
            b.economics.function_outlier_count,
            b.economics.architecture_boundary_violations,
            b.economics.state_unbounded_caches,
            b.findings.len(),
            &b.merkle_root[..12.min(b.merkle_root.len())]
        );
    }
    out
}
