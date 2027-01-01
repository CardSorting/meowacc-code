// [LAYER: CORE]
//! Refactor Healer orchestrator: stamps/aligns `[LAYER: <ZONE>]` headers (`--heal`)
//! and surgically prunes unused JS/TS import bindings (`--heal-rot`) with `--dry-run` preview.
//! Zero direct I/O; routes reads/writes through `IWorkspaceScanner`.

use crate::domain::interfaces::IWorkspaceScanner;
use crate::domain::joy_rules::{infer_zone_from_path, suggest_zone_from_metrics};
use crate::domain::models::{HealAction, HealReport};
use crate::plumbing::comment_styles::stamp_header_tag;
use crate::plumbing::oxc_analyzer::{analyze_js_ts_file, is_oxc_supported_extension};
use crate::plumbing::path_utils::is_example_or_doc_path;
use crate::plumbing::polyglot_scanner::analyze_polyglot_file;
use crate::plumbing::rot_healer::heal_unused_imports_in_source;

pub struct RefactorHealer<'a, S: IWorkspaceScanner> {
    scanner: &'a S,
}

impl<'a, S: IWorkspaceScanner> RefactorHealer<'a, S> {
    pub fn new(scanner: &'a S) -> Self {
        Self { scanner }
    }

    pub fn heal_headers(&self, root_dir: &str, dry_run: bool) -> Result<HealReport, String> {
        let config = self.scanner.load_config(root_dir)?;
        let scanned = self.scanner.scan_workspace(root_dir, &config)?;

        let mut actions = Vec::new();
        let mut files_modified = 0usize;

        for entry in &scanned.files {
            if is_example_or_doc_path(&entry.relative_path) {
                continue;
            }
            let target_zone =
                infer_zone_from_path(&entry.relative_path, &config).unwrap_or_else(|| {
                    let a = analyze_polyglot_file(
                        &entry.relative_path,
                        &entry.extension,
                        &entry.content,
                        Some(entry.content_hash.clone()),
                    );
                    suggest_zone_from_metrics(
                        a.metrics.io_entropy,
                        a.metrics.logic_density,
                        &entry.extension,
                    )
                });

            let (updated, changed) =
                stamp_header_tag(&entry.content, &entry.extension, target_zone.as_str());
            if changed {
                if !dry_run {
                    self.scanner
                        .write_file(root_dir, &entry.relative_path, &updated)?;
                }
                files_modified += 1;
                actions.push(HealAction {
                    file: entry.relative_path.clone(),
                    kind: "HEADER_ALIGN".to_string(),
                    detail: format!("Stamped [LAYER: {}]", target_zone.as_str().to_uppercase()),
                    applied: !dry_run,
                });
            }
        }

        let total_changes = actions.len();
        Ok(HealReport {
            dry_run,
            files_modified,
            total_changes,
            actions,
        })
    }

    pub fn heal_unused_imports(&self, root_dir: &str, dry_run: bool) -> Result<HealReport, String> {
        let config = self.scanner.load_config(root_dir)?;
        let scanned = self.scanner.scan_workspace(root_dir, &config)?;

        let mut actions = Vec::new();
        let mut files_modified = 0usize;
        let mut total_changes = 0usize;

        for entry in &scanned.files {
            if !is_oxc_supported_extension(&entry.extension)
                || is_example_or_doc_path(&entry.relative_path)
            {
                continue;
            }
            let analysis = analyze_js_ts_file(
                &entry.relative_path,
                &entry.extension,
                &entry.content,
                Some(entry.content_hash.clone()),
            );
            if analysis.rot.unused_imports.is_empty() {
                continue;
            }
            let (updated, pruned) =
                heal_unused_imports_in_source(&entry.content, &analysis.rot.unused_imports);
            if pruned > 0 {
                // Safety gate: never emit a healed JS/TS file that fails oxc parsing
                let verified =
                    analyze_js_ts_file(&entry.relative_path, &entry.extension, &updated, None);
                if verified.parser_engine != "oxc" {
                    continue;
                }
                if !dry_run {
                    self.scanner
                        .write_file(root_dir, &entry.relative_path, &updated)?;
                }
                files_modified += 1;
                total_changes += pruned;
                actions.push(HealAction {
                    file: entry.relative_path.clone(),
                    kind: "PRUNE_UNUSED_IMPORTS".to_string(),
                    detail: format!("Pruned {pruned} unused import binding(s)"),
                    applied: !dry_run,
                });
            }
        }

        Ok(HealReport {
            dry_run,
            files_modified,
            total_changes,
            actions,
        })
    }
}
