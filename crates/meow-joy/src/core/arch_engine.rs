// [LAYER: CORE]
//! Architectural Intelligence & Evidence-Gated Remediation Engine (`ArchEngine`).
//! Coordinates workspace scanning, incremental cache, AST/polyglot fact extraction,
//! baseline construction, kernel bloat detection, historical diffing, and entity explainability.
//! Zero direct I/O; zero `infrastructure` or `ui` imports.

use crate::domain::arch_baseline::{BuiltInventory, build_inventory};
use crate::domain::arch_intelligence::{compute_economics, detect_kernel_and_arch_findings};
use crate::domain::arch_models::{
    ArchitecturalBaseline, BaselineDiff, EntityExplainAnswer, RemediationDecision,
    RemediationProposal,
};
use crate::domain::arch_remediation::{
    compare_baselines, explain_entity, generate_remediation_proposals,
};
use crate::domain::interfaces::{IAnalysisCache, IArchBaselineStore, IWorkspaceScanner};
use crate::plumbing::code_types::FileAnalysis;
use crate::plumbing::oxc_analyzer::{analyze_js_ts_file, is_oxc_supported_extension};
use crate::plumbing::polyglot_scanner::analyze_polyglot_file;
use crate::plumbing::rot_healer::blake3_hex;
use crate::plumbing::test_extractor::{
    ExtractedTestCase, extract_tests_from_file, is_sweepable_test_file,
};
#[cfg(feature = "parallel")]
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub struct ArchEngine<'a, S: IWorkspaceScanner, C: IAnalysisCache, B: IArchBaselineStore> {
    scanner: &'a S,
    cache: &'a C,
    store: &'a B,
}

impl<'a, S: IWorkspaceScanner, C: IAnalysisCache, B: IArchBaselineStore> ArchEngine<'a, S, C, B> {
    pub fn new(scanner: &'a S, cache: &'a C, store: &'a B) -> Self {
        Self {
            scanner,
            cache,
            store,
        }
    }

    pub fn build_baseline(
        &self,
        root_dir: &str,
        use_cache: bool,
        save: bool,
        custom_id: Option<&str>,
    ) -> Result<ArchitecturalBaseline, String> {
        let (baseline, _, _) =
            self.analyze_internal(root_dir, use_cache, save, custom_id, false)?;
        Ok(baseline)
    }

    pub fn diff_baselines(
        &self,
        root_dir: &str,
        before_id: Option<&str>,
        after_id: Option<&str>,
        use_cache: bool,
    ) -> Result<BaselineDiff, String> {
        let before = match before_id {
            Some(id) => self
                .store
                .load_baseline(root_dir, id)?
                .ok_or_else(|| format!("Baseline `{id}` not found for {root_dir}"))?,
            None => self.store.load_latest_baseline(root_dir)?.ok_or_else(|| {
                format!("No saved baseline found for {root_dir}; run `arch baseline --save` first")
            })?,
        };
        let after = match after_id {
            Some(id) => self
                .store
                .load_baseline(root_dir, id)?
                .ok_or_else(|| format!("Baseline `{id}` not found for {root_dir}"))?,
            None => self.build_baseline(root_dir, use_cache, false, None)?,
        };
        Ok(compare_baselines(&before, &after))
    }

    pub fn explain_entity(
        &self,
        root_dir: &str,
        query: &str,
        use_cache: bool,
    ) -> Result<EntityExplainAnswer, String> {
        let (baseline, analyses, inv) =
            self.analyze_internal(root_dir, use_cache, false, None, true)?;
        let inv = inv.expect("inventory retained when retain_inventory=true");
        explain_entity(&baseline, query, &analyses, &inv)
    }

    pub fn propose_remediations(
        &self,
        root_dir: &str,
        use_cache: bool,
    ) -> Result<Vec<RemediationProposal>, String> {
        let (mut baseline, _, _) =
            self.analyze_internal(root_dir, use_cache, false, None, false)?;
        let decisions = self.store.load_decisions(root_dir)?;
        for p in &mut baseline.proposals {
            if let Some(latest) = decisions
                .iter()
                .rev()
                .find(|d| d.proposal_id == p.proposal_id)
            {
                // Merkle-bound authorization: stale approvals on a changed workspace are automatically revoked!
                p.authorized =
                    latest.status == "approved" && latest.merkle_root == baseline.merkle_root;
            }
        }
        Ok(baseline.proposals)
    }

    pub fn record_decision(
        &self,
        root_dir: &str,
        proposal_id: &str,
        status: &str,
        rationale: &str,
        use_cache: bool,
    ) -> Result<RemediationDecision, String> {
        let clean_status = status.trim().to_ascii_lowercase();
        if !matches!(clean_status.as_str(), "approved" | "rejected" | "deferred") {
            return Err(format!(
                "Invalid decision status `{status}` (expected approved|rejected|deferred)"
            ));
        }
        let (baseline, _, _) = self.analyze_internal(root_dir, use_cache, false, None, false)?;
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let decision = RemediationDecision {
            proposal_id: proposal_id.to_string(),
            status: clean_status,
            rationale: rationale.to_string(),
            merkle_root: baseline.merkle_root,
            decided_epoch_ms: now_ms,
        };
        self.store.record_decision(root_dir, &decision)?;
        Ok(decision)
    }

    pub fn verify_remediation(
        &self,
        root_dir: &str,
        before_id: Option<&str>,
        use_cache: bool,
    ) -> Result<BaselineDiff, String> {
        self.diff_baselines(root_dir, before_id, None, use_cache)
    }

    pub fn list_baselines(&self, root_dir: &str) -> Result<Vec<String>, String> {
        self.store.list_baselines(root_dir)
    }

    pub fn load_history(&self, root_dir: &str) -> Result<Vec<ArchitecturalBaseline>, String> {
        let ids = self.store.list_baselines(root_dir)?;
        let mut out = Vec::with_capacity(ids.len());
        for id in &ids {
            if let Ok(Some(b)) = self.store.load_baseline(root_dir, id) {
                out.push(b);
            }
        }
        Ok(out)
    }

    fn analyze_internal(
        &self,
        root_dir: &str,
        use_cache: bool,
        save: bool,
        custom_id: Option<&str>,
        retain_inventory: bool,
    ) -> Result<(ArchitecturalBaseline, Vec<FileAnalysis>, Option<BuiltInventory>), String> {
        let start = Instant::now();
        let config = self.scanner.load_config(root_dir)?;
        let scanned = self.scanner.scan_workspace(root_dir, &config)?;
        let cached_map = if use_cache {
            self.cache.load(root_dir)
        } else {
            HashMap::new()
        };

        let cache_misses = AtomicUsize::new(0);
        let analyze_entry = |entry: &crate::domain::interfaces::ScannedFileEntry| {
            if let Some(prev) = cached_map.get(&entry.relative_path) {
                if prev.content_hash == entry.content_hash {
                    return prev.clone();
                }
            }
            cache_misses.fetch_add(1, Ordering::Relaxed);
            if is_oxc_supported_extension(&entry.extension) {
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
            }
        };
        #[cfg(feature = "parallel")]
        let analyses: Vec<FileAnalysis> = scanned.files.par_iter().map(analyze_entry).collect();
        #[cfg(not(feature = "parallel"))]
        let analyses: Vec<FileAnalysis> = scanned.files.iter().map(analyze_entry).collect();

        let misses = cache_misses.load(Ordering::Relaxed);
        if use_cache && (misses > 0 || cached_map.len() != analyses.len()) {
            let mut updated_cache = HashMap::with_capacity(analyses.len());
            for a in &analyses {
                updated_cache.insert(a.relative_path.clone(), a.clone());
            }
            let _ = self.cache.save(root_dir, &updated_cache);
        }

        #[cfg(feature = "parallel")]
        let tests: Vec<ExtractedTestCase> = scanned
            .files
            .par_iter()
            .filter(|e| is_sweepable_test_file(&e.relative_path, &e.extension, &e.content))
            .flat_map(|e| {
                extract_tests_from_file(&e.relative_path, &e.extension, &e.content, &e.content_hash)
            })
            .collect();
        #[cfg(not(feature = "parallel"))]
        let tests: Vec<ExtractedTestCase> = scanned
            .files
            .iter()
            .filter(|e| is_sweepable_test_file(&e.relative_path, &e.extension, &e.content))
            .flat_map(|e| {
                extract_tests_from_file(&e.relative_path, &e.extension, &e.content, &e.content_hash)
            })
            .collect();

        let inv = build_inventory(&analyses, &scanned.package_entry_points, &tests, &config);
        let findings = detect_kernel_and_arch_findings(&analyses, &inv);
        let proposals = generate_remediation_proposals(&findings, &analyses, &inv);
        let scan_ms = (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
        let economics = compute_economics(&inv, &findings, scan_ms, tests.len());

        let mut merkle_input = String::with_capacity(analyses.len() * 80);
        for a in &analyses {
            merkle_input.push_str(&a.relative_path);
            merkle_input.push(':');
            merkle_input.push_str(&a.content_hash);
            merkle_input.push('\n');
        }
        let merkle_root = blake3_hex(merkle_input.as_bytes());
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let baseline_id = match custom_id {
            Some(id) => id.to_string(),
            None => format!("base_{}_{}", now_ms, &merkle_root[..8]),
        };

        let (workspace, subsystems, classes, functions, responsibilities, states, kept_inv) =
            if retain_inventory {
                (
                    inv.workspace.clone(),
                    inv.subsystems.clone(),
                    inv.classes.clone(),
                    inv.functions.clone(),
                    inv.responsibilities.clone(),
                    inv.states.clone(),
                    Some(inv),
                )
            } else {
                (
                    inv.workspace,
                    inv.subsystems,
                    inv.classes,
                    inv.functions,
                    inv.responsibilities,
                    inv.states,
                    None,
                )
            };

        let baseline = ArchitecturalBaseline {
            baseline_id,
            analysis_version: format!("arch-v{}", env!("CARGO_PKG_VERSION")),
            root_dir: root_dir.to_string(),
            merkle_root,
            created_epoch_ms: now_ms,
            workspace,
            subsystems,
            classes,
            functions,
            responsibilities,
            states,
            findings,
            proposals,
            economics,
        };

        if save {
            self.store.save_baseline(&baseline)?;
        }

        Ok((baseline, analyses, kept_inv))
    }
}
