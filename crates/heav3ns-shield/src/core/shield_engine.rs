// [LAYER: CORE]
//! `Heav3nsShieldEngine` orchestrator coordinating `IRepoWalker` and `IBaselineStore` to deliver
//! AST-backed contagion scans, severity-gated CI checks, and tamper-evident baseline drift diffs
//! (0% direct I/O).

use crate::domain::interfaces::{IBaselineStore, IRepoWalker};
use crate::domain::models::{BaselineDriftReport, ScanOptions, Severity, ShieldScanReport};
use crate::domain::repo_invariants::{diff_against_baseline, synthesize_scan_report, to_baseline};
use std::path::Path;
use std::time::Instant;

pub struct Heav3nsShieldEngine<'a> {
    walker: &'a dyn IRepoWalker,
    store: &'a dyn IBaselineStore,
    version: &'static str,
}

impl<'a> Heav3nsShieldEngine<'a> {
    pub fn new(
        walker: &'a dyn IRepoWalker,
        store: &'a dyn IBaselineStore,
        version: &'static str,
    ) -> Self {
        Self {
            walker,
            store,
            version,
        }
    }

    pub fn scan(
        &self,
        target: &Path,
        options: &ScanOptions,
        save_baseline: bool,
    ) -> Result<(ShieldScanReport, Option<String>), String> {
        let started = Instant::now();
        let snap = self.walker.walk_and_scan(target, options)?;
        let elapsed_ms = started.elapsed().as_secs_f64() * 1_000.0;
        let report = synthesize_scan_report(&snap, options, self.version, elapsed_ms);
        let saved_path = if save_baseline {
            Some(self.store.save_baseline(&to_baseline(&report))?)
        } else {
            None
        };
        Ok((report, saved_path))
    }

    pub fn diff(
        &self,
        target: &Path,
        options: &ScanOptions,
    ) -> Result<(ShieldScanReport, Option<BaselineDriftReport>), String> {
        let (report, _) = self.scan(target, options, false)?;
        let prior = self.store.load_latest(&report.repo_root)?;
        let drift = prior.map(|b| diff_against_baseline(&b, &report));
        Ok((report, drift))
    }

    pub fn exceeds_threshold(report: &ShieldScanReport, fail_on: Severity) -> bool {
        report.findings.iter().any(|f| f.severity >= fail_on)
    }
}
