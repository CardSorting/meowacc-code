// [LAYER: CORE]
//! PRESSURE-COOKER Engine (`PressureEngine`) — HEAV3NS Adversarial Engineering Orchestrator.
//! Coordinates live static reality probing (Stage 0–5), architectural enrichment via `SpiderEngine`,
//! tamper-evident BLAKE3 session persistence, Principle 4 mandatory dispositions, Principle 5
//! independent Stage 6 post-remediation assault, Stage 7 recursive reviewer scrutiny, Stage 8
//! quality ceiling determination, and Section VI termination gating.
//! Hard Invariant: Zero direct I/O; zero `infrastructure` or `ui` imports.

use crate::core::spider_engine::SpiderEngine;
use crate::domain::interfaces::{IAnalysisCache, IPressureProbe, IPressureStore, IWorkspaceScanner};
use crate::domain::models::{AuditOptions, Theme};
use crate::domain::pressure_models::{
    AdversarialScenario, PostRemediationCheck, PressureCeilingRequest, PressureDispositionRequest,
    PressureFinding, PressureFindingRequest, PressureLevel, PressureRecursiveRequest,
    PressureScenarioRequest, PressureSession, PressureTerminateRequest, PressureTribunalRequest,
    PressureVerifyRequest, PressureWorkspaceEvidence, QualityCeilingAnalysis, RecursiveAuditEntry,
    TerminationGateReport, TribunalChallenge,
};
use crate::domain::pressure_rules::{
    add_finding_to_session, add_scenario_to_session, add_tribunal_challenge, apply_ceiling_analysis,
    apply_finding_disposition, apply_post_remediation_check, apply_recursive_audit,
    apply_termination, evaluate_termination_gate, verify_pressure_ledger_integrity,
};
use crate::domain::pressure_synthesis::initialize_pressure_session;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct PressureEngine<
    'a,
    W: IWorkspaceScanner,
    C: IAnalysisCache,
    P: IPressureProbe,
    S: IPressureStore,
> {
    spider: SpiderEngine<'a, W, C>,
    probe: &'a P,
    store: &'a S,
}

impl<'a, W: IWorkspaceScanner, C: IAnalysisCache, P: IPressureProbe, S: IPressureStore> PressureEngine<'a, W, C, P, S> {
    pub fn new(ws_scanner: &'a W, cache: &'a C, probe: &'a P, store: &'a S) -> Self {
        Self {
            spider: SpiderEngine::new(ws_scanner, cache),
            probe,
            store,
        }
    }

    fn collect_enriched_evidence(
        &self,
        root_dir: &str,
        use_cache: bool,
    ) -> Result<PressureWorkspaceEvidence, String> {
        let mut ev = self.probe.probe_workspace(root_dir)?;
        let audit_opts = AuditOptions {
            theme: Some(Theme::Zenith),
            use_cache,
            ..AuditOptions::default()
        };
        match self.spider.audit_project(&ev.root_dir, &audit_opts) {
            Ok(rep) => {
                ev.total_files = rep.summary.total_files;
                ev.total_edges = rep.summary.total_edges;
                ev.stability_score = rep.summary.stability_score;
                ev.rot_index = rep.summary.rot_index;
                ev.arch_passed = rep.summary.passed;
                ev.arch_violation_count = rep.summary.violation_count;
                ev.arch_advisory_count = rep.summary.advisory_count;
                ev.zone_distribution = rep.summary.zone_counts;
                ev.arch_violations_sample = rep
                    .violations
                    .iter()
                    .take(15)
                    .map(|d| (d.code.clone(), d.file.clone(), d.line, d.message.clone()))
                    .collect();
            }
            Err(e) => {
                ev.probe_warnings
                    .push(format!("SpiderEngine static audit unavailable: {e}"));
            }
        }
        Ok(ev)
    }

    /// Activates `MAJO: DOWNWARD PRESSURE` (default Level 4) and persists a tamper-evident session.
    pub fn invoke(
        &self,
        root_dir: &str,
        level: PressureLevel,
        custom_id: Option<&str>,
        invocation: Option<String>,
        use_cache: bool,
    ) -> Result<(PressureSession, TerminationGateReport), String> {
        let ev = self.collect_enriched_evidence(root_dir, use_cache)?;
        let session_id = match custom_id {
            Some(id) if !id.trim().is_empty() => validate_id(id)?,
            _ => format!(
                "pc-{}-{}",
                ev.probed_at_ms,
                &ev.merkle_root[..8.min(ev.merkle_root.len())]
            ),
        };
        if self.store.load_session(&session_id)?.is_some() {
            return Err(format!(
                "Pressure-Cooker session `{session_id}` already exists; inspect it via `meow-joy pressure status {session_id}` or supply a new `--id`."
            ));
        }
        let session = initialize_pressure_session(
            session_id,
            invocation,
            level,
            &ev,
            env!("CARGO_PKG_VERSION"),
        );
        self.store.save_session(&session)?;
        let gate = evaluate_termination_gate(&session);
        Ok((session, gate))
    }

    pub fn status(&self, session_id: &str) -> Result<(PressureSession, TerminationGateReport), String> {
        let session = self.load_required(session_id)?;
        let gate = evaluate_termination_gate(&session);
        Ok((session, gate))
    }

    pub fn list(&self) -> Result<Vec<PressureSession>, String> {
        self.store.list_sessions()
    }

    pub fn add_scenario(
        &self,
        session_id: &str,
        req: &PressureScenarioRequest,
    ) -> Result<AdversarialScenario, String> {
        let mut created = None;
        self.mutate_verified(session_id, &mut |sess| {
            created = Some(add_scenario_to_session(sess, req, now_epoch_ms())?);
            Ok(())
        })?;
        created.ok_or_else(|| "Scenario failed to persist".to_string())
    }

    pub fn add_tribunal(
        &self,
        session_id: &str,
        req: &PressureTribunalRequest,
    ) -> Result<TribunalChallenge, String> {
        let mut created = None;
        self.mutate_verified(session_id, &mut |sess| {
            created = Some(add_tribunal_challenge(sess, req, now_epoch_ms())?);
            Ok(())
        })?;
        created.ok_or_else(|| "Tribunal challenge failed to persist".to_string())
    }

    pub fn add_finding(
        &self,
        session_id: &str,
        req: &PressureFindingRequest,
    ) -> Result<PressureFinding, String> {
        let mut created = None;
        self.mutate_verified(session_id, &mut |sess| {
            created = Some(add_finding_to_session(sess, req, now_epoch_ms())?);
            Ok(())
        })?;
        created.ok_or_else(|| "Finding failed to persist".to_string())
    }

    pub fn dispose_finding(
        &self,
        session_id: &str,
        req: &PressureDispositionRequest,
    ) -> Result<PressureFinding, String> {
        let mut updated = None;
        self.mutate_verified(session_id, &mut |sess| {
            updated = Some(apply_finding_disposition(sess, req, now_epoch_ms())?);
            Ok(())
        })?;
        updated.ok_or_else(|| "Disposition failed to persist".to_string())
    }

    /// Stage 6 Post-Remediation Assault: re-probes target workspace for Merkle & regression delta and enforces verifier != implementer.
    pub fn verify_remediation(
        &self,
        session_id: &str,
        req: &PressureVerifyRequest,
        use_cache: bool,
    ) -> Result<PostRemediationCheck, String> {
        let existing = self.load_required(session_id)?;
        let (latest_merkle, delta_note) = match self.collect_enriched_evidence(&existing.target_dir, use_cache) {
            Ok(ev) => {
                let changed = if ev.merkle_root == existing.baseline_merkle_root {
                    "workspace unchanged from baseline Merkle root"
                } else {
                    "workspace modified since baseline Merkle root"
                };
                let note = format!(
                    "{changed} | arch_passed={} (stability {:.1}%, rot {:.1}%, {} violations) | sec_crit={} sec_high={}",
                    ev.arch_passed,
                    ev.stability_score,
                    ev.rot_index,
                    ev.arch_violation_count,
                    ev.security_critical_count,
                    ev.security_high_count
                );
                (ev.merkle_root, note)
            }
            Err(e) => (
                existing.latest_merkle_root.clone(),
                format!("Live re-probe unavailable during Stage 6 verification: {e}"),
            ),
        };

        let mut recorded = None;
        self.mutate_verified(session_id, &mut |sess| {
            recorded = Some(apply_post_remediation_check(
                sess,
                req,
                latest_merkle.clone(),
                delta_note.clone(),
                now_epoch_ms(),
            )?);
            Ok(())
        })?;
        recorded.ok_or_else(|| "Post-remediation check failed to persist".to_string())
    }

    pub fn recursive_audit(
        &self,
        session_id: &str,
        req: &PressureRecursiveRequest,
    ) -> Result<RecursiveAuditEntry, String> {
        let mut recorded = None;
        self.mutate_verified(session_id, &mut |sess| {
            recorded = Some(apply_recursive_audit(sess, req, now_epoch_ms())?);
            Ok(())
        })?;
        recorded.ok_or_else(|| "Recursive audit failed to persist".to_string())
    }

    pub fn set_ceiling(
        &self,
        session_id: &str,
        req: &PressureCeilingRequest,
    ) -> Result<QualityCeilingAnalysis, String> {
        let mut updated = None;
        self.mutate_verified(session_id, &mut |sess| {
            updated = Some(apply_ceiling_analysis(sess, req, now_epoch_ms())?);
            Ok(())
        })?;
        updated.ok_or_else(|| "Ceiling analysis failed to persist".to_string())
    }

    pub fn evaluate_gate(&self, session_id: &str) -> Result<TerminationGateReport, String> {
        let session = self.load_required(session_id)?;
        Ok(evaluate_termination_gate(&session))
    }

    pub fn terminate(
        &self,
        session_id: &str,
        req: &PressureTerminateRequest,
    ) -> Result<(PressureSession, TerminationGateReport), String> {
        let mut gate_out = None;
        let updated = self.mutate_verified(session_id, &mut |sess| {
            gate_out = Some(apply_termination(sess, req, now_epoch_ms())?);
            Ok(())
        })?;
        let gate = gate_out.unwrap_or_else(|| evaluate_termination_gate(&updated));
        Ok((updated, gate))
    }

    fn load_required(&self, session_id: &str) -> Result<PressureSession, String> {
        let clean = validate_id(session_id)?;
        self.store.load_session(&clean)?.ok_or_else(|| {
            format!("Pressure-Cooker session `{clean}` not found. Run `meow-joy pressure invoke <target>` first.")
        })
    }

    fn mutate_verified(
        &self,
        session_id: &str,
        f: &mut dyn FnMut(&mut PressureSession) -> Result<(), String>,
    ) -> Result<PressureSession, String> {
        let clean = validate_id(session_id)?;
        self.store.update_session(&clean, &mut |existing| {
            let mut session = existing.ok_or_else(|| {
                format!("Pressure-Cooker session `{clean}` not found. Run `meow-joy pressure invoke <target>` first.")
            })?;
            let integrity = verify_pressure_ledger_integrity(&session);
            if !integrity.verified {
                return Err(format!(
                    "Refusing to mutate tampered Pressure-Cooker ledger: {}",
                    integrity.detail
                ));
            }
            f(&mut session)?;
            Ok(session)
        })
    }
}

fn validate_id(id: &str) -> Result<String, String> {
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

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
