// [LAYER: CORE]
//! Bounded v1 `spider_check` forensic orchestrator (`run_spider_check`).
//! Bridges `SpiderEngine` (OXC/polyglot AST, CSR dependency graph, Tarjan SCC, zone matrix,
//! and Repo Rot forensics) into a deterministic, schema-bounded report suitable for IDE
//! inspectors, JSON-RPC hosts, and agent tools. Zero direct I/O; relies strictly on Domain traits.

use crate::core::spider_engine::SpiderEngine;
use crate::domain::interfaces::{IAnalysisCache, IWorkspaceScanner};
use crate::domain::models::{
    AuditOptions, Diagnostic, Severity, SpiderCheckCoverage, SpiderCheckFile, SpiderCheckFinding,
    SpiderCheckReport,
};
use crate::plumbing::comment_styles::extract_header_tag;
use crate::plumbing::hash_utils::now_ms;
use crate::plumbing::hygiene_utils::is_sweep_trash_dir_name;
use crate::plumbing::oxc_analyzer::{analyze_js_ts_file, is_oxc_supported_extension};
use crate::plumbing::path_utils::{extension_of, normalize_slashes};
use crate::plumbing::polyglot_scanner::analyze_polyglot_file;
use crate::plumbing::rot_healer::blake3_hex;
use std::collections::HashSet;

const MAX_REQUESTED_FILES: usize = 48;
const MAX_FINDINGS: usize = 40;
const MAX_LIMITATIONS: usize = 16;
const MAX_COUNT_BOUND: usize = 100_000;
const MAX_MESSAGE_CHARS: usize = 680;
const MAX_REMEDIATION_CHARS: usize = 960;

const SCANNABLE_CODE_EXTENSIONS: &[&str] = &[
    ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs", ".rs", ".go", ".py", ".java",
    ".swift", ".c", ".cpp", ".cc", ".h", ".hpp", ".proto", ".sh", ".rb", ".sql", ".vue", ".svelte",
];

/// Validates that a relative path conforms to strict v1 spider-check confinement rules.
pub fn is_valid_spider_path(path: &str) -> bool {
    if path.is_empty()
        || path.len() > 2048
        || path.starts_with('/')
        || path.contains('\\')
        || path.contains('\0')
        || path.contains('\n')
        || path.contains('\r')
    {
        return false;
    }
    !path.split('/').any(|seg| {
        matches!(seg, ".." | ".git" | ".broccolidb" | "node_modules")
            || is_sweep_trash_dir_name(seg)
    })
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut iter = text.chars();
    let collected: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn is_local_import_specifier(spec: &str) -> bool {
    let s = spec.trim();
    s.starts_with("./")
        || s.starts_with("../")
        || s.starts_with("crate::")
        || s.starts_with("super::")
        || s.starts_with("self::")
        || s.starts_with("@/")
        || s.starts_with("~/")
}

fn push_limitation(limitations: &mut Vec<String>, msg: String) {
    if limitations.len() < MAX_LIMITATIONS && !limitations.contains(&msg) {
        limitations.push(truncate_chars(&msg, 240));
    }
}

fn diagnostic_to_finding(diag: &Diagnostic) -> Option<SpiderCheckFinding> {
    if !is_valid_spider_path(&diag.file) {
        return None;
    }
    let severity = match diag.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => return None,
    };
    let remediation = if diag.remediation.trim().is_empty() {
        format!(
            "Review {} and remediate the architectural finding.",
            diag.code
        )
    } else {
        diag.remediation.clone()
    };
    Some(SpiderCheckFinding {
        id: diag.finding_id.clone(),
        rule: diag.code.clone(),
        severity: severity.to_string(),
        path: diag.file.clone(),
        message: truncate_chars(&diag.message, MAX_MESSAGE_CHARS),
        remediation: truncate_chars(&remediation, MAX_REMEDIATION_CHARS),
        line: diag.line.max(1),
        column: 1,
    })
}

/// Runs a bounded, incremental-cached `MEOW-JOY` forensic check on `requested_paths`
/// (plus their N-hop dependency neighborhood) and returns a v1 `SpiderCheckReport`.
pub fn run_spider_check<S: IWorkspaceScanner, C: IAnalysisCache>(
    scanner: &S,
    cache: &C,
    root_dir: &str,
    requested_paths: &[String],
    options: &AuditOptions,
) -> Result<SpiderCheckReport, String> {
    let generated_at = now_ms() as f64;
    let raw_paths: Vec<String> = if requested_paths.is_empty() {
        vec!["src/main.rs".to_string()]
    } else {
        requested_paths
            .iter()
            .take(MAX_REQUESTED_FILES)
            .map(|p| {
                normalize_slashes(p.trim())
                    .trim_start_matches("./")
                    .to_string()
            })
            .collect()
    };

    let mut files_meta: Vec<SpiderCheckFile> = Vec::new();
    let mut scannable_targets: Vec<String> = Vec::new();
    let mut markdown_targets: Vec<(String, String)> = Vec::new();
    let mut findings: Vec<SpiderCheckFinding> = Vec::new();
    let mut coverage = SpiderCheckCoverage::default();
    let mut seed_concat = String::new();
    let mut incomplete = false;

    if requested_paths.len() > MAX_REQUESTED_FILES {
        let extra = requested_paths.len() - MAX_REQUESTED_FILES;
        coverage.skipped = coverage.skipped.saturating_add(extra).min(MAX_COUNT_BOUND);
        incomplete = true;
        push_limitation(
            &mut coverage.limitations,
            format!(
                "Requested {extra} more path(s) than the {MAX_REQUESTED_FILES}-file check cap."
            ),
        );
    }

    for rel in &raw_paths {
        if !is_valid_spider_path(rel) {
            coverage.skipped = coverage.skipped.saturating_add(1).min(MAX_COUNT_BOUND);
            incomplete = true;
            push_limitation(
                &mut coverage.limitations,
                format!("Skipped invalid or confined path: {rel}"),
            );
            continue;
        }
        let Ok(content) = scanner.read_file(root_dir, rel) else {
            coverage.skipped = coverage.skipped.saturating_add(1).min(MAX_COUNT_BOUND);
            incomplete = true;
            push_limitation(
                &mut coverage.limitations,
                format!("Unable to read workspace file: {rel}"),
            );
            continue;
        };
        if content.len() > 2 * 1024 * 1024 {
            coverage.skipped = coverage.skipped.saturating_add(1).min(MAX_COUNT_BOUND);
            incomplete = true;
            push_limitation(
                &mut coverage.limitations,
                format!("Skipped file exceeding 2 MiB spider-check limit: {rel}"),
            );
            continue;
        }
        let hash_64 = blake3_hex(content.as_bytes());
        seed_concat.push_str(rel);
        seed_concat.push(':');
        seed_concat.push_str(&hash_64);
        seed_concat.push('\n');
        files_meta.push(SpiderCheckFile {
            path: rel.clone(),
            hash: hash_64.clone(),
        });

        let ext = extension_of(rel);
        if SCANNABLE_CODE_EXTENSIONS.contains(&ext.as_str()) {
            let analysis = if is_oxc_supported_extension(&ext) {
                analyze_js_ts_file(rel, &ext, &content, Some(hash_64))
            } else {
                analyze_polyglot_file(rel, &ext, &content, Some(hash_64))
            };
            for imp in &analysis.imports {
                if is_local_import_specifier(&imp.specifier) {
                    coverage.relative_imports = coverage
                        .relative_imports
                        .saturating_add(1)
                        .min(MAX_COUNT_BOUND);
                } else {
                    coverage.external_imports = coverage
                        .external_imports
                        .saturating_add(1)
                        .min(MAX_COUNT_BOUND);
                }
            }
            scannable_targets.push(rel.clone());
        } else if ext == ".md" {
            markdown_targets.push((rel.clone(), content));
        } else {
            incomplete = true;
            push_limitation(
                &mut coverage.limitations,
                format!("No structural AST analyzer registered for `{rel}`."),
            );
        }
    }

    let mut audit_engine_label = "MEOW-JOY native AST & dependency graph".to_string();
    let requested_set: HashSet<&str> = raw_paths.iter().map(String::as_str).collect();

    if !scannable_targets.is_empty() {
        let scoped_opts = AuditOptions {
            theme: options.theme,
            rot_local_only: options.rot_local_only,
            use_cache: options.use_cache,
            scope_files: scannable_targets.clone(),
            neighborhood_depth: options.neighborhood_depth,
        };
        let engine = SpiderEngine::new(scanner, cache);
        match engine.audit_project(root_dir, &scoped_opts) {
            Ok(report) => {
                audit_engine_label = format!(
                    "MEOW-JOY v{} (theme={}, {}-hop neighborhood, {} files indexed, {:.1}ms)",
                    report.engine_version,
                    report.summary.theme,
                    scoped_opts.neighborhood_depth,
                    report.summary.total_files,
                    report.telemetry.total_ms
                );
                // Prioritize errors then warnings on directly requested files first, then neighborhood.
                let mut mapped: Vec<(bool, u8, SpiderCheckFinding)> = Vec::new();
                for diag in report.violations.iter().chain(report.advisories.iter()) {
                    if let Some(f) = diagnostic_to_finding(diag) {
                        let is_direct = requested_set.contains(f.path.as_str());
                        let sev_rank = if f.severity == "error" { 0 } else { 1 };
                        mapped.push((!is_direct, sev_rank, f));
                    }
                }
                mapped.sort_by(|a, b| {
                    a.0.cmp(&b.0)
                        .then_with(|| a.1.cmp(&b.1))
                        .then_with(|| a.2.path.cmp(&b.2.path))
                        .then_with(|| a.2.line.cmp(&b.2.line))
                        .then_with(|| a.2.rule.cmp(&b.2.rule))
                });
                for (_, _, f) in mapped {
                    if findings.len() < MAX_FINDINGS {
                        findings.push(f);
                    } else {
                        coverage.omitted_findings = coverage
                            .omitted_findings
                            .saturating_add(1)
                            .min(MAX_COUNT_BOUND);
                    }
                }
            }
            Err(err) => {
                // Target file may be excluded by stability.config.json or .gitignore; fall back cleanly.
                incomplete = true;
                push_limitation(
                    &mut coverage.limitations,
                    format!("Workspace graph audit could not scope target(s): {err}"),
                );
                for rel in &scannable_targets {
                    if let Ok(content) = scanner.read_file(root_dir, rel) {
                        let (_, norm_zone) = extract_header_tag(&content);
                        if !content.trim().is_empty() && norm_zone.is_none() {
                            if findings.len() < MAX_FINDINGS {
                                findings.push(SpiderCheckFinding {
                                    id: format!(
                                        "SPI-100-{}",
                                        &blake3_hex(format!("SPI-100:{rel}").as_bytes())[..12]
                                    ),
                                    rule: "SPI-100".to_string(),
                                    severity: "warning".to_string(),
                                    path: rel.clone(),
                                    message: "Missing `[LAYER: <ZONE>]` header tag in first 10KB."
                                        .to_string(),
                                    remediation:
                                        "Add a language-comment `[LAYER: <ZONE>]` tag on line 1 matching the file's directory zone."
                                            .to_string(),
                                    line: 1,
                                    column: 1,
                                });
                            } else {
                                coverage.omitted_findings = coverage
                                    .omitted_findings
                                    .saturating_add(1)
                                    .min(MAX_COUNT_BOUND);
                            }
                        }
                    }
                }
            }
        }
    }

    // Markdown documentation header check (aligned with MEOW-JOY Documentation Sovereignty)
    for (rel, content) in &markdown_targets {
        if content.trim().is_empty() {
            continue;
        }
        let (_, norm_zone) = extract_header_tag(content);
        if norm_zone.is_none() {
            if findings.len() < MAX_FINDINGS {
                findings.push(SpiderCheckFinding {
                    id: format!(
                        "SPI-100-{}",
                        &blake3_hex(format!("SPI-100:md:{rel}").as_bytes())[..12]
                    ),
                    rule: "SPI-100".to_string(),
                    severity: "warning".to_string(),
                    path: rel.clone(),
                    message: "Markdown document is missing a `<!-- [LAYER: <ZONE>] -->` header tag."
                        .to_string(),
                    remediation:
                        "Add `<!-- [LAYER: UI] -->` (or the appropriate zone) on line 1 for Documentation Sovereignty."
                            .to_string(),
                    line: 1,
                    column: 1,
                });
            } else {
                coverage.omitted_findings = coverage
                    .omitted_findings
                    .saturating_add(1)
                    .min(MAX_COUNT_BOUND);
            }
        }
    }

    let id_hash = blake3_hex(seed_concat.as_bytes());
    let outcome = if !findings.is_empty() {
        "findings"
    } else if incomplete {
        "incomplete"
    } else {
        "no-findings"
    };

    let error_count = findings.iter().filter(|f| f.severity == "error").count();
    let warn_count = findings.len().saturating_sub(error_count);
    let summary = match outcome {
        "no-findings" => format!(
            "100% MEOW-JOY architectural compliance across {} checked file(s).",
            files_meta.len()
        ),
        "incomplete" => format!(
            "Partial MEOW-JOY check across {} file(s); {} skipped or outside AST coverage.",
            files_meta.len(),
            coverage.skipped.max(coverage.limitations.len())
        ),
        _ => format!(
            "MEOW-JOY reported {} finding(s) ({} error, {} warning) across {} checked file(s).",
            findings.len(),
            error_count,
            warn_count,
            files_meta.len()
        ),
    };
    let next_action = match outcome {
        "no-findings" => "Proceed with operational workflow.".to_string(),
        "incomplete" => {
            "Review coverage limitations and ensure target paths exist within the workspace."
                .to_string()
        }
        _ => "Review and remediate reported Joyzoning, dependency, or Repo Rot findings, then recheck."
            .to_string(),
    };

    Ok(SpiderCheckReport {
        version: 1,
        id: format!("spider-{}", &id_hash[..12]),
        generated_at,
        requested_paths: raw_paths,
        outcome: outcome.to_string(),
        summary,
        scope: audit_engine_label,
        next_action,
        files: files_meta,
        findings,
        coverage,
    })
}
