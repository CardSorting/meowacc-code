// [LAYER: CORE]
//! Cross-Workspace Test Suite Sweeper & Consolidator orchestrator (`SuiteSweeper`).
//! Supports Mode A (read-only analysis / dry-run default across 1..N workspaces) and
//! Mode B (explicitly authorized safe consolidation with atomic rollback snapshots,
//! post-consolidation verification, automatic rollback on failure, and persistent regression knowledge).
//! Hard Invariant: Zero direct I/O, zero `infrastructure` or `ui` imports.

use crate::domain::interfaces::{ISweepStore, IWorkspaceScanner};
use crate::domain::sweep_models::{
    AggregateSweepTotals, CrossWorkspaceSweepReport, ExtractedTestCase, SnapshotFileEntry,
    SweepApplyReport, SweepDecisionRecord, SweepKnowledgeBase, SweepRollbackReport,
    SweepRollbackSnapshot, SweepTelemetry, WorkspaceSweepReport,
};
use crate::domain::sweep_rules::{SweepAnalysisInput, analyze_workspace_tests};
use crate::plumbing::hash_utils::now_ms;
use crate::plumbing::oxc_analyzer::{analyze_js_ts_file, is_oxc_supported_extension};
use crate::plumbing::path_utils::{
    is_test_file_path, normalize_slashes, resolve_workspace_import_target,
};
use crate::plumbing::polyglot_scanner::analyze_polyglot_file;
use crate::plumbing::rot_healer::blake3_hex;
use crate::plumbing::test_extractor::{extract_tests_from_file, is_sweepable_test_file};
#[cfg(feature = "parallel")]
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

pub struct SuiteSweeper<'a, S: IWorkspaceScanner, K: ISweepStore> {
    scanner: &'a S,
    store: &'a K,
}

impl<'a, S: IWorkspaceScanner, K: ISweepStore> SuiteSweeper<'a, S, K> {
    pub fn new(scanner: &'a S, store: &'a K) -> Self {
        Self { scanner, store }
    }

    /// Mode A (Dry-Run / Analysis default): Sweeps one or more workspaces without modifying any files.
    pub fn sweep_workspaces(&self, roots: &[String]) -> Result<CrossWorkspaceSweepReport, String> {
        if roots.is_empty() {
            return Err("At least one target workspace directory is required.".to_string());
        }
        let total_start = Instant::now();
        let mut workspaces = Vec::with_capacity(roots.len());
        let mut aggregate = AggregateSweepTotals::default();

        for root in roots {
            let (report, _) = self.analyze_single_workspace(root, "dry_run")?;
            aggregate.workspace_count += 1;
            aggregate.total_test_files += report.inventory.total_test_files;
            aggregate.total_tests += report.inventory.total_tests;
            aggregate.total_findings += report.findings.len();
            aggregate.total_proposals += report.proposals.len();
            aggregate.safe_auto_apply_proposals += report
                .proposals
                .iter()
                .filter(|p| p.safe_to_auto_apply)
                .count();
            aggregate.estimated_safe_lines_removable +=
                report.savings.estimated_safe_lines_removable;
            aggregate.estimated_subprocesses_removable +=
                report.savings.estimated_subprocesses_removable;
            workspaces.push(report);
        }

        aggregate.total_ms = elapsed_ms(total_start);
        Ok(CrossWorkspaceSweepReport {
            engine: "meow-joy".to_string(),
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            mode: "dry_run".to_string(),
            aggregate,
            workspaces,
        })
    }

    /// Mode B (Controlled Implementation): Safely consolidates explicitly authorized proposals
    /// with atomic pre-edit rollback snapshots and optional verification + automatic rollback on failure.
    pub fn apply_consolidation(
        &self,
        root_dir: &str,
        proposal_ids: &[String],
        apply_safe: bool,
        dry_run: bool,
        verify: bool,
    ) -> Result<SweepApplyReport, String> {
        if proposal_ids.is_empty() && !apply_safe {
            return Err(
                "Refusing to modify workspace without explicit authorization: pass `--proposal <ID>` or `--apply-safe`."
                    .to_string(),
            );
        }

        let (report, extracted_tests) = self.analyze_single_workspace(root_dir, "apply")?;
        let requested: HashSet<&str> = proposal_ids.iter().map(|s| s.as_str()).collect();
        let test_by_id: HashMap<&str, &ExtractedTestCase> = extracted_tests
            .iter()
            .map(|t| (t.test_id.as_str(), t))
            .collect();

        let mut selected = Vec::new();
        let mut skipped = Vec::new();

        for p in &report.proposals {
            let is_targeted = if !requested.is_empty() {
                requested.contains(p.proposal_id.as_str())
            } else {
                apply_safe && p.safe_to_auto_apply
            };
            if !is_targeted {
                continue;
            }
            if !p.safe_to_auto_apply {
                skipped.push((
                    p.proposal_id.clone(),
                    format!(
                        "Not provably safe for automatic consolidation: {}",
                        p.preservation_notes
                    ),
                ));
                continue;
            }
            selected.push(p);
        }

        for req_id in &requested {
            if !report.proposals.iter().any(|p| p.proposal_id == *req_id) {
                skipped.push((
                    (*req_id).to_string(),
                    "Proposal ID not found in current workspace scan.".to_string(),
                ));
            }
        }

        if selected.is_empty() {
            return Ok(SweepApplyReport {
                root_dir: root_dir.to_string(),
                dry_run,
                snapshot_id: None,
                applied_proposals: Vec::new(),
                skipped_proposals: skipped,
                files_modified: 0,
                measured_tests_removed: 0,
                measured_lines_removed: 0,
                verification_status: "SKIPPED".to_string(),
                verification_detail: "No safe authorized proposals matched.".to_string(),
                rolled_back: false,
            });
        }

        // Group surgical byte spans to remove by file (deduplicated by test_id)
        let mut spans_by_file: BTreeMap<String, Vec<(usize, usize, usize)>> = BTreeMap::new();
        let mut seen_test_ids: HashSet<&str> = HashSet::new();
        let mut applied_ids = Vec::new();
        let mut measured_tests_removed = 0usize;
        let mut measured_lines_removed = 0usize;

        for p in &selected {
            let mut added_any = false;
            for rid in &p.redundant_test_ids {
                if !seen_test_ids.insert(rid.as_str()) {
                    continue;
                }
                if let Some(tc) = test_by_id.get(rid.as_str()) {
                    if tc.end_byte > tc.start_byte {
                        spans_by_file.entry(tc.file.clone()).or_default().push((
                            tc.start_byte,
                            tc.end_byte,
                            tc.line_count,
                        ));
                        measured_tests_removed += 1;
                        measured_lines_removed += tc.line_count;
                        added_any = true;
                    }
                }
            }
            if added_any {
                applied_ids.push(p.proposal_id.clone());
            }
        }

        if dry_run {
            return Ok(SweepApplyReport {
                root_dir: root_dir.to_string(),
                dry_run: true,
                snapshot_id: None,
                applied_proposals: applied_ids,
                skipped_proposals: skipped,
                files_modified: spans_by_file.len(),
                measured_tests_removed,
                measured_lines_removed,
                verification_status: "DRY_RUN".to_string(),
                verification_detail: "Dry-run preview only; no files modified.".to_string(),
                rolled_back: false,
            });
        }

        // 1. Capture atomic pre-modification rollback snapshot BEFORE modifying any file
        let mut snapshot_files = Vec::new();
        let mut updated_contents: Vec<(String, String)> = Vec::new();

        for (rel_path, mut spans) in spans_by_file {
            let original = self.scanner.read_file(root_dir, &rel_path)?;
            let original_hash = blake3_hex(original.as_bytes());
            spans.sort_by(|a, b| b.0.cmp(&a.0)); // Reverse byte order so earlier spans stay valid

            let mut edited = original.clone();
            for (start, end, _) in spans {
                if end <= edited.len()
                    && start < end
                    && edited.is_char_boundary(start)
                    && edited.is_char_boundary(end)
                {
                    edited.replace_range(start..end, "");
                }
            }
            edited = collapse_excess_blank_lines(&edited);

            snapshot_files.push(SnapshotFileEntry {
                relative_path: rel_path.clone(),
                original_hash,
                original_content: original,
            });
            updated_contents.push((rel_path, edited));
        }

        let snap_seed = format!(
            "{}|{}|{}|{}",
            root_dir,
            now_ms(),
            applied_ids.join(","),
            snapshot_files
                .iter()
                .map(|f| f.original_hash.as_str())
                .collect::<Vec<_>>()
                .join(",")
        );
        let snapshot_id = format!("snap_{}", &blake3_hex(snap_seed.as_bytes())[..12]);
        let mut snapshot = SweepRollbackSnapshot {
            snapshot_id: snapshot_id.clone(),
            root_dir: root_dir.to_string(),
            applied_proposals: applied_ids.clone(),
            files: snapshot_files,
            status: "active".to_string(),
        };
        self.store.save_snapshot(&snapshot)?;

        // 2. Apply surgical edits with atomic partial-write rollback on any failure
        let files_modified = updated_contents.len();
        for (idx, (rel_path, new_content)) in updated_contents.iter().enumerate() {
            if let Err(write_err) = self.scanner.write_file(root_dir, rel_path, new_content) {
                for prev in snapshot.files.iter().take(idx) {
                    let _ = self.scanner.write_file(
                        root_dir,
                        &prev.relative_path,
                        &prev.original_content,
                    );
                }
                snapshot.status = "write_error_rolled_back".to_string();
                let _ = self.store.save_snapshot(&snapshot);
                return Err(format!(
                    "Aborted sweep apply while writing '{rel_path}' (restored {idx} prior file(s)): {write_err}"
                ));
            }
        }

        // 3. Verify & auto-rollback on failure
        let mut rolled_back = false;
        let (verification_status, verification_detail) = if verify {
            let (ok, detail) = self.store.run_verification(root_dir);
            if ok {
                ("PASSED".to_string(), detail)
            } else {
                // Automatic rollback on verification failure!
                for entry in &snapshot.files {
                    self.scanner.write_file(
                        root_dir,
                        &entry.relative_path,
                        &entry.original_content,
                    )?;
                }
                snapshot.status = "auto_rolled_back".to_string();
                let _ = self.store.save_snapshot(&snapshot);
                rolled_back = true;
                ("FAILED_ROLLED_BACK".to_string(), detail)
            }
        } else {
            (
                "NOT_RUN".to_string(),
                "Pass `--verify` to execute workspace test verification automatically after consolidation."
                    .to_string(),
            )
        };

        // 4. Persist outcome in workspace Regression Knowledge Corpus
        let mut kb = self.store.load_knowledge(root_dir)?;
        for p in &selected {
            if applied_ids.contains(&p.proposal_id) {
                kb.decisions.push(SweepDecisionRecord {
                    proposal_id: p.proposal_id.clone(),
                    decision: if rolled_back {
                        "FAILED_ROLLBACK".to_string()
                    } else {
                        "APPLIED".to_string()
                    },
                    reason: verification_detail.clone(),
                    file_hashes: p.involved_file_hashes.clone(),
                    measured_lines_saved: if rolled_back {
                        0
                    } else {
                        p.estimated_lines_saved
                    },
                });
            }
        }
        kb.snapshots.push(SweepRollbackSnapshot {
            files: Vec::new(), // Full file bodies live in snapshots/<id>.json to keep kb compact
            ..snapshot
        });
        self.store.save_knowledge(root_dir, &kb)?;

        Ok(SweepApplyReport {
            root_dir: root_dir.to_string(),
            dry_run: false,
            snapshot_id: Some(snapshot_id),
            applied_proposals: if rolled_back { Vec::new() } else { applied_ids },
            skipped_proposals: skipped,
            files_modified: if rolled_back { 0 } else { files_modified },
            measured_tests_removed: if rolled_back {
                0
            } else {
                measured_tests_removed
            },
            measured_lines_removed: if rolled_back {
                0
            } else {
                measured_lines_removed
            },
            verification_status,
            verification_detail,
            rolled_back,
        })
    }

    /// Restores every file in a saved rollback snapshot byte-for-byte.
    pub fn rollback_snapshot(&self, snapshot_id: &str) -> Result<SweepRollbackReport, String> {
        let mut snapshot = self
            .store
            .load_snapshot(snapshot_id)?
            .ok_or_else(|| format!("Rollback snapshot `{snapshot_id}` not found."))?;

        let mut restored_paths = Vec::with_capacity(snapshot.files.len());
        for entry in &snapshot.files {
            self.scanner.write_file(
                &snapshot.root_dir,
                &entry.relative_path,
                &entry.original_content,
            )?;
            restored_paths.push(entry.relative_path.clone());
        }

        snapshot.status = "rolled_back".to_string();
        self.store.save_snapshot(&snapshot)?;

        if let Ok(mut kb) = self.store.load_knowledge(&snapshot.root_dir) {
            for pid in &snapshot.applied_proposals {
                kb.decisions.push(SweepDecisionRecord {
                    proposal_id: pid.clone(),
                    decision: "ROLLED_BACK".to_string(),
                    reason: format!("Rolled back via snapshot `{snapshot_id}`"),
                    file_hashes: BTreeMap::new(),
                    measured_lines_saved: 0,
                });
            }
            let _ = self.store.save_knowledge(&snapshot.root_dir, &kb);
        }

        Ok(SweepRollbackReport {
            snapshot_id: snapshot.snapshot_id,
            root_dir: snapshot.root_dir,
            files_restored: restored_paths.len(),
            restored_paths,
        })
    }

    /// Records a hash-validated rejection/exception for a proposal in the Regression Knowledge Corpus.
    pub fn reject_proposal(
        &self,
        root_dir: &str,
        proposal_id: &str,
        reason: &str,
    ) -> Result<SweepDecisionRecord, String> {
        let (report, _) = self.analyze_single_workspace(root_dir, "dry_run")?;
        let proposal = report
            .proposals
            .iter()
            .find(|p| p.proposal_id == proposal_id)
            .ok_or_else(|| {
                format!("Proposal `{proposal_id}` not found in workspace `{root_dir}`.")
            })?;

        let record = SweepDecisionRecord {
            proposal_id: proposal.proposal_id.clone(),
            decision: "REJECTED".to_string(),
            reason: reason.to_string(),
            file_hashes: proposal.involved_file_hashes.clone(),
            measured_lines_saved: 0,
        };
        let mut kb = self.store.load_knowledge(root_dir)?;
        kb.decisions.push(record.clone());
        self.store.save_knowledge(root_dir, &kb)?;
        Ok(record)
    }

    /// Returns the persisted Regression Knowledge Corpus & rollback history for a workspace.
    pub fn history(&self, root_dir: &str) -> Result<SweepKnowledgeBase, String> {
        self.store.load_knowledge(root_dir)
    }

    fn analyze_single_workspace(
        &self,
        root_dir: &str,
        mode: &str,
    ) -> Result<(WorkspaceSweepReport, Vec<ExtractedTestCase>), String> {
        let total_start = Instant::now();
        let config = self.scanner.load_config(root_dir)?;

        let scan_start = Instant::now();
        let scanned = self.scanner.scan_workspace(root_dir, &config)?;
        let ci_workflows = self.store.discover_ci_workflows(root_dir);
        let knowledge = self.store.load_knowledge(root_dir)?;
        let scan_ms = elapsed_ms(scan_start);

        // Extract test cases in parallel using Rayon
        let extract_start = Instant::now();
        let test_entries: Vec<_> = scanned
            .files
            .iter()
            .filter(|f| is_sweepable_test_file(&f.relative_path, &f.extension, &f.content))
            .collect();

        let extract_one = |entry: &&crate::domain::interfaces::ScannedFileEntry| {
            let tests = extract_tests_from_file(
                &entry.relative_path,
                &entry.extension,
                &entry.content,
                &entry.content_hash,
            );
            (entry.relative_path.clone(), tests)
        };
        #[cfg(feature = "parallel")]
        let extracted_per_file: Vec<(String, Vec<ExtractedTestCase>)> =
            test_entries.par_iter().map(extract_one).collect();
        #[cfg(not(feature = "parallel"))]
        let extracted_per_file: Vec<(String, Vec<ExtractedTestCase>)> =
            test_entries.iter().map(extract_one).collect();

        let mut all_tests = Vec::new();
        let mut files_with_tests: HashSet<String> = HashSet::new();
        for (rel, tests) in extracted_per_file {
            if !tests.is_empty() {
                files_with_tests.insert(rel);
                all_tests.extend(tests);
            }
        }
        let extract_ms = elapsed_ms(extract_start);

        // Workspace-aware blast-radius & unused test helper detection (parallelized with Rayon)
        let analyze_start = Instant::now();
        let known_files: HashSet<String> = scanned
            .files
            .iter()
            .map(|f| f.relative_path.clone())
            .collect();
        let collect_edges = |entry: &&crate::domain::interfaces::ScannedFileEntry| {
            let analysis = if is_oxc_supported_extension(&entry.extension) {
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
            let mut local_edges = Vec::new();
            for imp in &analysis.imports {
                if let Some(target) = resolve_workspace_import_target(
                    &entry.relative_path,
                    &imp.specifier,
                    &known_files,
                ) {
                    if target != entry.relative_path {
                        local_edges.push((target, entry.relative_path.clone()));
                    }
                }
            }
            local_edges
        };
        #[cfg(feature = "parallel")]
        let edges_per_file: Vec<Vec<(String, String)>> =
            test_entries.par_iter().map(collect_edges).collect();
        #[cfg(not(feature = "parallel"))]
        let edges_per_file: Vec<Vec<(String, String)>> =
            test_entries.iter().map(collect_edges).collect();
        let mut test_file_blast_radius: HashMap<String, Vec<String>> = HashMap::new();
        for local_edges in edges_per_file {
            for (target, caller) in local_edges {
                test_file_blast_radius
                    .entry(target)
                    .or_default()
                    .push(caller);
            }
        }
        for callers in test_file_blast_radius.values_mut() {
            callers.sort();
            callers.dedup();
        }

        // Detect unused test helper files (inside tests/__tests__ with 0 tests and 0 importers)
        let mut unused_test_helper_files = Vec::new();
        for entry in &test_entries {
            if is_test_file_path(&entry.relative_path)
                && !files_with_tests.contains(&entry.relative_path)
                && !test_file_blast_radius.contains_key(&entry.relative_path)
            {
                unused_test_helper_files.push(entry.relative_path.clone());
            }
        }

        // Detect CI-referenced test files/scripts
        let mut ci_referenced_paths = HashSet::new();
        let ci_files: Vec<String> = ci_workflows.iter().map(|(p, _)| p.clone()).collect();
        for (_, ci_body) in &ci_workflows {
            for entry in &test_entries {
                let stem = entry
                    .relative_path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&entry.relative_path)
                    .split('.')
                    .next()
                    .unwrap_or("");
                if ci_body.contains(&entry.relative_path)
                    || (!stem.is_empty() && stem.len() >= 5 && ci_body.contains(stem))
                {
                    ci_referenced_paths.insert(entry.relative_path.clone());
                }
            }
        }

        let workspace_name = normalize_slashes(root_dir)
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty() && *s != ".")
            .unwrap_or(root_dir)
            .to_string();

        let analyze_ms = elapsed_ms(analyze_start);
        let telemetry = SweepTelemetry {
            scan_ms,
            extract_ms,
            analyze_ms,
            total_ms: elapsed_ms(total_start),
            files_scanned: scanned.files.len(),
            test_files_analyzed: test_entries.len(),
        };

        let report = analyze_workspace_tests(SweepAnalysisInput {
            workspace_name,
            root_dir: root_dir.to_string(),
            mode: mode.to_string(),
            tests: &all_tests,
            unused_test_helper_files: &unused_test_helper_files,
            ci_files: &ci_files,
            ci_referenced_paths: &ci_referenced_paths,
            test_file_blast_radius: &test_file_blast_radius,
            knowledge: &knowledge,
            telemetry,
        });

        Ok((report, all_tests))
    }
}

fn collapse_excess_blank_lines(src: &str) -> String {
    let eol = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = Vec::new();
    let mut blank_run = 0usize;
    for line in src.lines() {
        if line.trim().is_empty() {
            blank_run += 1;
            if blank_run <= 2 {
                out.push(line);
            }
        } else {
            blank_run = 0;
            out.push(line);
        }
    }
    let mut joined = out.join(eol);
    if src.ends_with('\n') && !joined.is_empty() {
        joined.push_str(eol);
    }
    joined
}

fn elapsed_ms(start: Instant) -> f64 {
    (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0
}
