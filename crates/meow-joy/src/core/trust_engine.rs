// [LAYER: CORE]
//! TRUST & INTEGRITY — Zenith Assurance Engine (`TrustEngine`).
//! Orchestrates universal system discovery, evidence-first security scanning,
//! tamper-evident ledger reconciliation, baseline drift & §42 reassessment triggers,
//! automated §43 Zenith Review closure gates, EBDRs, and Separation-of-Duties verification.
//! Hard Invariant: Zero direct I/O; zero `infrastructure` or `ui` imports.

use crate::domain::interfaces::{ITrustScanner, ITrustStore};
use crate::domain::trust_diff::{
    build_zenith_review, compute_trust_diff, extract_critical_asset_hashes, verify_ledger_integrity,
};
use crate::domain::trust_models::{
    EvidenceDecisionRecord, TrustDecisionRequest, TrustDiffReport, TrustLedger, TrustMode,
    TrustScanReport, TrustVerifyRequest, VerificationRecord, ZenithReviewReport,
};
use crate::domain::trust_rules::{
    apply_decision_record, apply_verification_record, build_trust_scan_report, merge_into_ledger,
};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub struct TrustEngine<'a, S: ITrustScanner, T: ITrustStore> {
    scanner: &'a S,
    store: &'a T,
}

impl<'a, S: ITrustScanner, T: ITrustStore> TrustEngine<'a, S, T> {
    pub fn new(scanner: &'a S, store: &'a T) -> Self {
        Self { scanner, store }
    }

    pub fn scan(
        &self,
        root_dir: &str,
        mode: TrustMode,
        scope_filter: &[String],
        save_ledger: bool,
        custom_engagement_id: Option<&str>,
    ) -> Result<TrustScanReport, String> {
        let started = Instant::now();
        let snapshot = self.scanner.scan_trust_workspace(root_dir)?;
        let existing_ledger = self.store.load_ledger(&snapshot.root_dir)?;
        let engagement_id = match custom_engagement_id {
            Some(id) if !id.trim().is_empty() => validate_engagement_id(id)?,
            _ => format!(
                "eng-{}-{}",
                snapshot.scanned_at_ms,
                &snapshot.merkle_root[..8.min(snapshot.merkle_root.len())]
            ),
        };
        let duration_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
        let report = build_trust_scan_report(
            &snapshot,
            mode,
            engagement_id,
            scope_filter,
            existing_ledger.as_ref(),
            env!("CARGO_PKG_VERSION"),
            duration_ms,
            save_ledger,
        );
        if save_ledger {
            let mut merged_report = report.clone();
            self.store
                .update_ledger(&snapshot.root_dir, &mut |latest| {
                    if let Some(ref l) = latest {
                        let li = verify_ledger_integrity(l);
                        if !li.verified {
                            return Err(format!(
                                "Refusing to overwrite tampered ledger: {}",
                                li.detail
                            ));
                        }
                    }
                    let updated = merge_into_ledger(latest, &merged_report, &snapshot);
                    merged_report.ledger_integrity = Some(verify_ledger_integrity(&updated));
                    Ok(updated)
                })?;
            return Ok(merged_report);
        }
        Ok(report)
    }

    pub fn diff(&self, root_dir: &str, mode: TrustMode) -> Result<TrustDiffReport, String> {
        let snapshot = self.scanner.scan_trust_workspace(root_dir)?;
        let ledger = self.store.load_ledger(&snapshot.root_dir)?.ok_or_else(|| {
            format!(
                "No persisted trust ledger for `{root_dir}`; run `meow-joy trust scan {root_dir} --save` first."
            )
        })?;
        let report = build_trust_scan_report(
            &snapshot,
            mode,
            format!("diff-{}", snapshot.scanned_at_ms),
            &[],
            Some(&ledger),
            env!("CARGO_PKG_VERSION"),
            0.0,
            false,
        );
        let cur_assets = extract_critical_asset_hashes(&snapshot);
        Ok(compute_trust_diff(&report, &cur_assets, &ledger))
    }

    pub fn zenith_review(&self, root_dir: &str) -> Result<ZenithReviewReport, String> {
        let snapshot = self.scanner.scan_trust_workspace(root_dir)?;
        let ledger = self.store.load_ledger(&snapshot.root_dir)?;
        let report = build_trust_scan_report(
            &snapshot,
            TrustMode::FullAudit,
            format!("zenith-review-{}", snapshot.scanned_at_ms),
            &[],
            ledger.as_ref(),
            env!("CARGO_PKG_VERSION"),
            0.0,
            false,
        );
        let cur_assets = extract_critical_asset_hashes(&snapshot);
        Ok(build_zenith_review(&report, &cur_assets, ledger.as_ref()))
    }

    pub fn load_ledger(&self, root_dir: &str) -> Result<Option<TrustLedger>, String> {
        self.store.load_ledger(root_dir)
    }

    pub fn verify_finding(
        &self,
        root_dir: &str,
        req: &TrustVerifyRequest,
    ) -> Result<VerificationRecord, String> {
        let mut recorded: Option<VerificationRecord> = None;
        self.store.update_ledger(root_dir, &mut |existing| {
            let mut ledger = existing.ok_or_else(|| {
                format!("No persisted trust ledger for `{root_dir}`; run `meow-joy trust scan {root_dir} --save` first.")
            })?;
            let integrity = verify_ledger_integrity(&ledger);
            if !integrity.verified {
                return Err(format!("Refusing to mutate tampered ledger: {}", integrity.detail));
            }
            let rec = apply_verification_record(&mut ledger, req, current_epoch_ms())?;
            recorded = Some(rec);
            Ok(ledger)
        })?;
        recorded.ok_or_else(|| "Verification failed to persist".to_string())
    }

    pub fn record_decision(
        &self,
        root_dir: &str,
        req: &TrustDecisionRequest,
    ) -> Result<EvidenceDecisionRecord, String> {
        let mut clean_req = req.clone();
        clean_req.decision_id = validate_engagement_id(&req.decision_id)?;
        let mut recorded: Option<EvidenceDecisionRecord> = None;
        self.store.update_ledger(root_dir, &mut |existing| {
            let mut ledger = existing.ok_or_else(|| {
                format!("No persisted trust ledger for `{root_dir}`; run `meow-joy trust scan {root_dir} --save` first.")
            })?;
            let integrity = verify_ledger_integrity(&ledger);
            if !integrity.verified {
                return Err(format!("Refusing to mutate tampered ledger: {}", integrity.detail));
            }
            let rec = apply_decision_record(&mut ledger, &clean_req, current_epoch_ms())?;
            recorded = Some(rec);
            Ok(ledger)
        })?;
        recorded.ok_or_else(|| "Decision failed to persist".to_string())
    }
}

fn validate_engagement_id(id: &str) -> Result<String, String> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "Invalid identifier `{id}` (allowed: ASCII alphanumeric, `-`, `_`)"
        ));
    }
    Ok(trimmed.to_string())
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
