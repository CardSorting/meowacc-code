// [LAYER: UI]
//! Multi-format report formatters: Terminal Text, Compact, JSON, SARIF 2.1.0, GitHub Actions,
//! Repo Rot forensic report, StabilityDoctor report, Heal report, and Rule Explain.

use crate::domain::docs_rules::DocsCheckReport;
use crate::domain::joy_rules::explain_rule;
use crate::domain::models::{AuditReport, HealReport, Severity};
use crate::domain::sweep_models::{
    CrossWorkspaceSweepReport, SweepApplyReport, SweepRollbackReport,
};
use crate::domain::visual_docs::{
    ArchiveVerifyReport, VisualPlan, VisualRenderReport, VisualSweepReport,
};
use serde_json::json;

pub fn format_text_report(report: &AuditReport) -> String {
    let mut out = String::new();
    let s = &report.summary;
    let t = &report.telemetry;
    out.push_str(&format!(
        "MEOW-JOY v{} — Audit Report ({})\n",
        report.engine_version, report.root_dir
    ));
    out.push_str(&format!(
        "Status: {} | Theme: {} | Stability: {:.1}% | Rot Index: {:.1}% ({})\n",
        s.status, s.theme, s.stability_score, s.rot_index, report.rot.grade
    ));
    out.push_str(&format!(
        "Files: {} ({} lines) | Edges: {} | Violations: {} | Advisories: {} | Bypasses: {}\n",
        s.total_files,
        t.total_lines,
        s.total_edges,
        s.violation_count,
        s.advisory_count,
        s.bypassed_count
    ));
    out.push_str(&format!(
        "Perf: total {:.1}ms (scan {:.1}ms, analyze {:.1}ms, graph {:.1}ms) | Cache: {} hits / {} misses | Engines: {} oxc, {} polyglot\n",
        t.total_ms,
        t.scan_ms,
        t.analyze_ms,
        t.graph_ms,
        t.cache_hits,
        t.cache_misses,
        t.oxc_parsed_files,
        t.polyglot_parsed_files
    ));

    if !report.violations.is_empty() {
        out.push_str("\nBlocking Violations:\n");
        for d in report.violations.iter().take(50) {
            out.push_str(&format!(
                "  [ERROR] {} {}:{} — {}\n",
                d.code, d.file, d.line, d.message
            ));
        }
        if report.violations.len() > 50 {
            out.push_str(&format!(
                "  ... and {} more violation(s) (use --json for full list)\n",
                report.violations.len() - 50
            ));
        }
    }

    if !report.advisories.is_empty() {
        out.push_str("\nAdvisories:\n");
        for d in report.advisories.iter().take(25) {
            out.push_str(&format!(
                "  [{:?}] {} {}:{} — {}\n",
                d.severity, d.code, d.file, d.line, d.message
            ));
        }
        if report.advisories.len() > 25 {
            out.push_str(&format!(
                "  ... and {} more advisory(ies)\n",
                report.advisories.len() - 25
            ));
        }
    }

    out
}

pub fn format_compact_report(report: &AuditReport) -> String {
    let mut lines = Vec::new();
    for d in report.violations.iter().chain(report.advisories.iter()) {
        let level = match d.severity {
            Severity::Error => "E",
            Severity::Warning => "W",
            Severity::Info => "I",
        };
        lines.push(format!(
            "{level} {} {}:{} {}",
            d.code, d.file, d.line, d.message
        ));
    }
    if lines.is_empty() {
        format!(
            "PASS {} ({} files, {:.1}ms, rot {:.1}%)\n",
            report.summary.status,
            report.summary.total_files,
            report.telemetry.total_ms,
            report.summary.rot_index
        )
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

pub fn format_rot_report(report: &AuditReport) -> String {
    let r = &report.rot;
    let mut out = String::new();
    out.push_str(&format!(
        "MEOW-JOY Repo Rot & Sediment Report — {} ({})\n",
        report.root_dir, r.grade
    ));
    out.push_str(&format!(
        "Repo Rot Index: {:.1}% | Total Rot Findings: {} (file-local: {}, graph-wide: {})\n",
        r.rot_index, r.total_rot_findings, r.file_local_rot_count, r.graph_rot_count
    ));
    out.push_str(&format!(
        "  SPI-112 Unused Imports:       {}\n  SPI-103 Zombie Exports:       {}\n  SPI-113 Dead Internals:       {}\n  SPI-114 Legacy/Dead Branches: {}\n  SPI-115 Dead Feature Islands: {}\n  SPI-116 Barrel/Proxy Rot:     {}\n  SPI-109 Cross-Module Clones:  {}\n",
        r.unused_import_count,
        r.zombie_export_count,
        r.dead_internal_count,
        r.legacy_sediment_count,
        r.dead_feature_island_count,
        r.barrel_rot_count,
        r.clone_cluster_count
    ));
    if !r.dead_feature_islands.is_empty() {
        out.push_str("\nDead Feature Islands:\n");
        for island in r.dead_feature_islands.iter().take(15) {
            out.push_str(&format!(
                "  - [{}] {} file(s): {}\n",
                island.kind,
                island.size,
                island
                    .files
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    out
}

pub fn format_doctor_report(report: &AuditReport) -> String {
    let d = &report.doctor;
    let mut out = String::new();
    out.push_str(&format!("MEOW-JOY StabilityDoctor — {}\n", report.root_dir));
    out.push_str(&format!(
        "Gini Hubbiness: {:.3} | Structural Entropy: {:.3} | Cycles: {} | Articulation Bridges: {}\n",
        d.gini_coefficient,
        d.structural_entropy,
        d.cycle_count,
        d.articulation_bridges.len()
    ));
    if !d.top_hotspots.is_empty() {
        out.push_str("\nTop Architectural Hotspots:\n");
        for h in &d.top_hotspots {
            out.push_str(&format!(
                "  - {} [{}] fanIn={} fanOut={} blast={} I={:.2} cog={} MI={:.1} ({} lines)\n",
                h.file,
                h.zone,
                h.fan_in,
                h.fan_out,
                h.blast_radius,
                h.instability,
                h.cognitive_complexity,
                h.maintainability_index,
                h.lines
            ));
        }
    }
    out
}

pub fn format_github_annotations(report: &AuditReport) -> String {
    let mut out = String::new();
    for d in report.violations.iter().chain(report.advisories.iter()) {
        let kind = match d.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "notice",
        };
        out.push_str(&format!(
            "::{kind} file={},line={},title={}::{}\n",
            d.file, d.line, d.code, d.message
        ));
    }
    out
}

pub fn format_sarif_report(report: &AuditReport) -> String {
    let results: Vec<serde_json::Value> = report
        .violations
        .iter()
        .chain(report.advisories.iter())
        .map(|d| {
            let level = match d.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
                Severity::Info => "note",
            };
            json!({
                "ruleId": d.code,
                "level": level,
                "message": { "text": d.message },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": d.file },
                        "region": { "startLine": d.line.max(1) }
                    }
                }]
            })
        })
        .collect();

    let sarif = json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "meow-joy",
                    "version": report.engine_version
                }
            },
            "results": results
        }]
    });
    serde_json::to_string_pretty(&sarif).unwrap_or_else(|_| "{}".to_string())
}

pub fn format_heal_report(report: &HealReport) -> String {
    let mode = if report.dry_run { "DRY-RUN" } else { "APPLIED" };
    let mut out = format!(
        "MEOW-JOY Heal ({mode}) — {} file(s), {} total change(s)\n",
        report.files_modified, report.total_changes
    );
    for a in &report.actions {
        out.push_str(&format!("  [{}] {} — {}\n", a.kind, a.file, a.detail));
    }
    out
}

pub fn format_explain_output(code: &str) -> Option<String> {
    if let Some(info) = explain_rule(code) {
        return Some(format!(
            "{} — {}\n  SOP:         {}\n  Rationale:   {}\n  Remediation: {}\n",
            info.code, info.title, info.sop, info.rationale, info.remediation
        ));
    }
    if let Some(pressure) = crate::domain::pressure_rules::explain_pressure_doctrine(code) {
        return Some(pressure);
    }
    let sec = crate::domain::trust_rules::explain_security_rule(code)?;
    Some(format!(
        "{} — {}\n  Category:    {}\n  Doctrine:    {}\n  Remediation: {}\n",
        sec.code, sec.title, sec.category, sec.doctrine, sec.remediation
    ))
}

pub fn format_sweep_report(report: &CrossWorkspaceSweepReport) -> String {
    let a = &report.aggregate;
    let mut out = String::new();
    out.push_str(&format!(
        "MEOW-JOY v{} — Cross-Workspace Test Suite Sweeper (mode: {})\n",
        report.engine_version, report.mode
    ));
    out.push_str(&format!(
        "Workspaces: {} | Test Files: {} | Tests: {} | Findings: {} | Proposals: {} (safe auto-apply: {})\n",
        a.workspace_count,
        a.total_test_files,
        a.total_tests,
        a.total_findings,
        a.total_proposals,
        a.safe_auto_apply_proposals
    ));
    out.push_str(&format!(
        "Estimated Safe Savings (non-overlapping): {} line(s), {} subprocess(es) | Sweeper Overhead: {:.1}ms\n",
        a.estimated_safe_lines_removable, a.estimated_subprocesses_removable, a.total_ms
    ));

    for ws in &report.workspaces {
        out.push_str(&format!(
            "\n--- Workspace: {} ({}) ---\n",
            ws.workspace_name, ws.root_dir
        ));
        out.push_str(&format!(
            "Languages: [{}] | Frameworks: [{}] | CI: [{}]\n",
            ws.detected_languages.join(", "),
            ws.detected_frameworks.join(", "),
            ws.detected_ci_files.join(", ")
        ));
        out.push_str(&format!(
            "Inventory: {} files, {} tests, {} lines, {} assertions, {} subprocess-spawning | Overhead: {:.1}ms (scan {:.1}ms, extract {:.1}ms, analyze {:.1}ms)\n",
            ws.inventory.total_test_files,
            ws.inventory.total_tests,
            ws.inventory.total_test_lines,
            ws.inventory.total_assertions,
            ws.inventory.subprocess_test_count,
            ws.telemetry.total_ms,
            ws.telemetry.scan_ms,
            ws.telemetry.extract_ms,
            ws.telemetry.analyze_ms
        ));
        out.push_str(&format!(
            "Savings: measured={} lines ({} tests) | estimated_safe={} lines ({} tests, {} subprocesses) | potential_investigate={} lines\n",
            ws.savings.measured_lines_removed,
            ws.savings.measured_tests_removed,
            ws.savings.estimated_safe_lines_removable,
            ws.savings.estimated_safe_tests_removable,
            ws.savings.estimated_subprocesses_removable,
            ws.savings.potential_investigate_lines
        ));

        if !ws.proposals.is_empty() {
            out.push_str("Consolidation Proposals:\n");
            for p in ws.proposals.iter().take(20) {
                out.push_str(&format!(
                    "  [{}] {} ({:?}, conf={}, safe={}, status={}) primary={} <- redundant={} | {}\n",
                    p.proposal_id,
                    p.savings_basis,
                    p.action,
                    p.confidence,
                    p.safe_to_auto_apply,
                    p.status,
                    p.primary_location,
                    p.redundant_locations.join(", "),
                    p.preservation_notes
                ));
            }
        }
        if !ws.findings.is_empty() {
            let non_prop: Vec<_> = ws
                .findings
                .iter()
                .filter(|f| {
                    matches!(
                        f.kind,
                        crate::domain::sweep_models::SweepFindingKind::FlakyHazard
                            | crate::domain::sweep_models::SweepFindingKind::LowValueNoAssertions
                            | crate::domain::sweep_models::SweepFindingKind::ExcessiveInfrastructure
                    )
                })
                .collect();
            if !non_prop.is_empty() {
                out.push_str("Quality & Infrastructure Findings:\n");
                for f in non_prop.iter().take(15) {
                    out.push_str(&format!(
                        "  [{}] {:?} {}:{} — {}\n",
                        f.severity, f.kind, f.file, f.line, f.summary
                    ));
                }
            }
        }
    }

    out
}

pub fn format_sweep_compact(report: &CrossWorkspaceSweepReport) -> String {
    let mut lines = Vec::new();
    for ws in &report.workspaces {
        for p in &ws.proposals {
            lines.push(format!(
                "{} {} safe={} status={} primary={} redundant={}",
                ws.workspace_name,
                p.proposal_id,
                p.safe_to_auto_apply,
                p.status,
                p.primary_location,
                p.redundant_locations.join(",")
            ));
        }
    }
    if lines.is_empty() {
        format!(
            "CLEAN_SWEEP workspaces={} tests={} overhead={:.1}ms\n",
            report.aggregate.workspace_count,
            report.aggregate.total_tests,
            report.aggregate.total_ms
        )
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

pub fn format_sweep_apply_report(r: &SweepApplyReport) -> String {
    let mode = if r.dry_run { "DRY-RUN" } else { "APPLIED" };
    let mut out = format!(
        "MEOW-JOY Sweep Apply ({mode}) — {}\n  Snapshot: {} | Files Modified: {} | Removed: {} test(s), {} line(s)\n  Verification: {} ({}) | Rolled Back: {}\n",
        r.root_dir,
        r.snapshot_id.as_deref().unwrap_or("none"),
        r.files_modified,
        r.measured_tests_removed,
        r.measured_lines_removed,
        r.verification_status,
        r.verification_detail,
        r.rolled_back
    );
    for (id, reason) in &r.skipped_proposals {
        out.push_str(&format!("  [SKIPPED] {id} — {reason}\n"));
    }
    out
}

pub fn format_sweep_rollback_report(r: &SweepRollbackReport) -> String {
    format!(
        "MEOW-JOY Sweep Rollback — snapshot {} restored {} file(s) in {}: {}\n",
        r.snapshot_id,
        r.files_restored,
        r.root_dir,
        r.restored_paths.join(", ")
    )
}

pub fn format_docs_check_report(r: &DocsCheckReport) -> String {
    if r.passed {
        let tax: Vec<String> = r
            .taxonomy_counts
            .iter()
            .map(|(k, v)| format!("{v} {k}"))
            .collect();
        let tax_str = if tax.is_empty() {
            String::new()
        } else {
            format!(" ({})", tax.join(", "))
        };
        let mut ok_line = format!(
            "MEOW-JOY docs-check OK — {} required docs{}, {} markdown files (100% [LAYER] tagged), {} relative links verified ({:.1}ms)\n",
            r.required_docs_checked,
            tax_str,
            r.markdown_files_scanned,
            r.links_checked,
            r.duration_ms
        );
        let vr = &r.visual_readiness;
        if vr.visual_trigger_ready {
            ok_line.push_str(&format!(
                "  [VISUAL-DOCS TRIGGER] Ready ({} visuals, {} mermaid, {} versioned docs, {} prose-heavy doc(s)) -> invoke skill `{}` or run `meow-joy visual plan`\n",
                vr.visual_assets_found,
                vr.mermaid_blocks_found,
                vr.versioned_docs_found,
                vr.docs_needing_visuals.len(),
                vr.recommended_skill
            ));
        }
        if vr.archive_sweep_recommended {
            ok_line.push_str(&format!(
                "  [VISUAL-SWEEP READY]  {} superseded doc/visual version(s) detected -> run `meow-joy visual sweep --apply` to archive & seal\n",
                vr.superseded_candidates_count
            ));
        }
        return ok_line;
    }
    let mut out = format!(
        "MEOW-JOY docs-check FAILED — {} ({:.1}ms)\n",
        r.root_dir, r.duration_ms
    );
    for m in &r.missing_docs {
        out.push_str(&format!("  [MISSING DOC]     {m}\n"));
    }
    for h in &r.missing_headers {
        out.push_str(&format!(
            "  [MISSING HEADER]  {h} (expected <!-- [LAYER: <ZONE>] -->)\n"
        ));
    }
    for s in &r.missing_sections {
        out.push_str(&format!("  [SECTION/LINK]    {s}\n"));
    }
    for b in &r.broken_links {
        out.push_str(&format!(
            "  [BROKEN LINK]     {} -> {} (resolved: {})\n",
            b.file, b.target, b.resolved
        ));
    }
    out
}

pub fn format_visual_plan_text(plan: &VisualPlan) -> String {
    let mut out = format!(
        "MEOW-JOY visual-plan — {} (docs_passed={}, trigger_ready={}, plates={})\n",
        plan.root_dir,
        plan.docs_passed,
        plan.trigger_ready,
        plan.plates.len()
    );
    out.push_str(&format!(
        "  Coverage: {} image(s), {} mermaid block(s), {} prose-heavy doc(s), {} missing alt-text\n",
        plan.readiness.visual_assets_found,
        plan.readiness.mermaid_blocks_found,
        plan.readiness.docs_needing_visuals.len(),
        plan.readiness.missing_alt_text.len()
    ));
    for (idx, p) in plan.plates.iter().enumerate() {
        out.push_str(&format!(
            "  [PLATE {}] {} -> {} ({})\n",
            idx + 1,
            p.spec.id,
            p.spec.filename,
            p.spec.title
        ));
    }
    out
}

pub fn format_visual_render_text(rep: &VisualRenderReport) -> String {
    let mut out = format!(
        "MEOW-JOY visual-render OK — {} SVG plate(s) written to {} (theme={:?})\n",
        rep.plates_rendered, rep.out_dir, rep.theme
    );
    for f in &rep.files_written {
        out.push_str(&format!("  [SVG]   {f}\n"));
    }
    if let Some(g) = &rep.guide_written {
        out.push_str(&format!("  [GUIDE] {g}\n"));
    }
    out
}

pub fn format_visual_sweep_text(rep: &VisualSweepReport) -> String {
    let mode = if rep.dry_run { "DRY-RUN" } else { "SEALED" };
    let mut out = format!(
        "MEOW-JOY visual-sweep [{mode}] — {} candidate(s), {} archived, {} active latest preserved (archive: {})\n",
        rep.candidates_found, rep.archived_count, rep.preserved_active_count, rep.archive_dir
    );
    for c in &rep.candidates {
        let ver = c.version.as_deref().unwrap_or("-");
        let sup = c.superseded_by.as_deref().unwrap_or("orphan");
        out.push_str(&format!("  [{:?}] {} ({ver}) -> {sup}\n", c.reason, c.path));
    }
    if let Some(seal) = &rep.seal {
        out.push_str(&format!(
            "  [SEAL]  id={} entries={} bytes={} merkle={}\n",
            seal.seal_id, seal.entry_count, seal.total_bytes, seal.merkle_root
        ));
    }
    out
}

pub fn format_archive_verify_text(rep: &ArchiveVerifyReport) -> String {
    let status = if rep.passed { "OK" } else { "FAILED" };
    let mut out = format!(
        "MEOW-JOY visual-archive verify {status} — {}/{} sealed bundle(s) verified in {}\n",
        rep.bundles_verified, rep.bundles_checked, rep.archive_dir
    );
    for b in &rep.bundles {
        let tag = if b.verified { "SEALED_OK" } else { "TAMPERED" };
        out.push_str(&format!(
            "  [{tag}] {} ({} entries, merkle={})\n",
            b.seal_id, b.entry_count, b.merkle_root
        ));
        for iss in &b.issues {
            out.push_str(&format!("    ! {iss}\n"));
        }
    }
    out
}
