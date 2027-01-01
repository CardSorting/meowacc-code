// [LAYER: CORE]
//! Sovereign Arbiter Triangulation Engine (`G89`–`G96`) implementing bookend-only architectural
//! scaffolding (Opening) and Pressure-Cooker / Dogfood-QA / MEOW-JOY remediation (Closing)
//! alongside `MAJO (CEO)` and `Project Manager (PM)` under `arbiter.md`.
//! One-way DAG `impl AutopilotOrchestrator` (zero `SPI-201` cycles).

use crate::core::autopilot_orchestrator::{truncate_chars, AutopilotOrchestrator};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::arbiter_attestation_types::{
    ArbiterAttestationGap, ArbiterToolAttestation, ArbiterToolAttestationKind,
};
use crate::domain::types::arbiter_types::{
    ArbiterEvidenceItem, ArbiterGateRecord, ArbiterPhaseSlot, ArbiterTriangulationState,
    ArbiterVerdict, EvidenceClassification, MAX_ARBITER_EVIDENCE_ITEMS,
    MIN_CLOSING_VERIFICATION_LEVEL,
};
use crate::domain::types::autopilot_types::{
    AutopilotEscalation, AutopilotMissionStatus, EscalationGateKind, DEFAULT_ARBITER_BOT_ID,
    DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID,
};
use crate::domain::types::bot_types::{BotHierarchyTier, BotJobPayload};
use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};

/// Structured sign-off payload submitted by `arbiter` via `bot_coordinate(arbiter_signoff)` (`G92`).
#[derive(Debug, Clone)]
pub struct ArbiterSignoffRequest {
    pub mission_id: Option<String>,
    pub slot: ArbiterPhaseSlot,
    pub verdict: ArbiterVerdict,
    pub verification_level: u8,
    pub coverage_statement: String,
    pub coverage_gaps: Vec<String>,
    pub evidence: Vec<ArbiterEvidenceItem>,
    pub meow_joy_clean: bool,
    pub dogfood_qa_passed: bool,
    pub pressure_cooker_applied: bool,
    pub ceo_pm_aligned: bool,
    pub findings_remediated: u32,
    pub notes: Option<String>,
    /// Live `TitanFirewallEngine::workspace_epoch()` injected server-side by the runtime (`G99`).
    pub current_workspace_epoch: u64,
}

impl AutopilotOrchestrator {
    /// Records an immutable runtime-attested tool execution onto the active mission's Arbiter ledger (`G98`).
    pub fn record_tool_attestation(
        &self,
        mission_id: Option<&str>,
        att: ArbiterToolAttestation,
    ) {
        let mut st = lock_unpoison(&self.state);
        let target_id = mission_id
            .map(str::to_string)
            .or_else(|| st.active_mission_id.clone());
        let Some(mid) = target_id else {
            return;
        };
        if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
            m.arbiter_state.attestation_ledger.record(att);
            m.arbiter_state.updated_at_ms = now_ms();
            m.updated_at_ms = m.arbiter_state.updated_at_ms;
            st.epoch = st.epoch.saturating_add(1);
            let _ = self.store.save_snapshot(&st);
        }
    }

    /// Returns live Arbiter Triangulation state for the requested or active mission (`G95`).
    pub fn arbiter_snapshot(
        &self,
        mission_id: Option<&str>,
    ) -> Option<(String, ArbiterTriangulationState)> {
        let st = lock_unpoison(&self.state);
        let target_id = mission_id
            .map(str::to_string)
            .or_else(|| st.active_mission_id.clone())?;
        st.missions
            .iter()
            .find(|m| m.id == target_id)
            .map(|m| (m.id.clone(), m.arbiter_state.clone()))
    }

    /// Enforces Bookend-Only Arbiter presence and Opening Scaffolding fail-closed gating (`G90`, `G91`):
    /// - Rejects specialist dispatch if Arbiter explicitly blocked Opening Scaffolding.
    /// - Allows handoffs to `arbiter` ONLY in `phase-1` (Opening) or `phase-3`/`phase-4` (Closing);
    ///   hard-rejects mid-execution `phase-2` handoffs (`PM_ARBITER_BOOKEND_ONLY`).
    pub(crate) fn validate_arbiter_bookend_handoff(
        &self,
        mission_id: Option<&str>,
        target_tier: BotHierarchyTier,
        requested_phase_id: Option<&str>,
    ) -> Result<Option<ArbiterPhaseSlot>, String> {
        let Some(mid) = mission_id else {
            return Ok(if target_tier.is_arbiter() {
                Some(ArbiterPhaseSlot::OpeningScaffolding)
            } else {
                None
            });
        };
        let st = lock_unpoison(&self.state);
        let Some(m) = st.missions.iter().find(|m| m.id == mid) else {
            return Ok(None);
        };
        if target_tier == BotHierarchyTier::Specialist
            && matches!(
                m.arbiter_state.opening_status,
                ArbiterVerdict::Blocked | ArbiterVerdict::Remediating
            )
        {
            return Err(format!(
                "PM_ARBITER_OPENING_BLOCKED: Arbiter opening scaffolding gate for mission '{mid}' is {:?}. Remediate scaffolding/architecture findings and obtain Arbiter approval before dispatching specialists.",
                m.arbiter_state.opening_status
            ));
        }
        if !target_tier.is_arbiter() {
            return Ok(None);
        }
        let active_phase = requested_phase_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                m.phase_plan
                    .as_ref()
                    .and_then(|pl| pl.active_phase())
                    .map(|p| p.id.clone())
            })
            .unwrap_or_else(|| "phase-1".to_string());
        match active_phase.as_str() {
            "phase-1" => Ok(Some(ArbiterPhaseSlot::OpeningScaffolding)),
            "phase-3" | "phase-4" => Ok(Some(ArbiterPhaseSlot::ClosingVerification)),
            other => Err(format!(
                "PM_ARBITER_BOOKEND_ONLY: Arbiter only participates at Opening Scaffolding (phase-1) and Closing Verification/QA/MEOW-JOY (phase-3/phase-4); refusing mid-execution handoff during '{other}'."
            )),
        }
    }

    /// Auto-spawns the Opening Scaffolding & Architecture Gate alongside PM at project start (`G90`).
    /// Idempotent per mission; never runs twice or interrupts mid-execution.
    pub(crate) fn maybe_enqueue_arbiter_opening_gate(
        &self,
        mission_id: &str,
        pm_context_title: &str,
    ) -> Option<QueueJobRecord> {
        self.roster.get_bot(DEFAULT_ARBITER_BOT_ID)?;
        let (objective, arbiter_bot_id) = {
            let mut st = lock_unpoison(&self.state);
            let m = st.missions.iter_mut().find(|m| m.id == mission_id)?;
            if m.status != AutopilotMissionStatus::Running
                || m.arbiter_state.opening_enqueued
                || m.arbiter_state.opening_status == ArbiterVerdict::Approved
            {
                return None;
            }
            m.arbiter_state.opening_enqueued = true;
            m.arbiter_state.updated_at_ms = now_ms();
            let out = (m.objective.clone(), m.arbiter_bot_id.clone());
            let _ = self.store.save_snapshot(&st);
            out
        };

        let brief = self.docs_grounder.build_brief(
            "Arbiter Opening Scaffolding & Architecture Auditor",
            &[
                "trust-integrity".to_string(),
                "joyzoning".to_string(),
                "architecture-scaffolding".to_string(),
            ],
            &[],
        );
        let prompt = format!(
            "[ARBITER OPENING SCAFFOLDING GATE — Mission `{mission_id}`]\n\
             Doctrine: `arbiter.md` (`TRUST & INTEGRITY — ZENITH EDITION`)\n\
             Triangulation: `MAJO ({DEFAULT_CEO_BOT_ID})` ↔ `Project Manager ({DEFAULT_PM_BOT_ID})` ↔ `Arbiter ({arbiter_bot_id})`\n\
             Objective: {objective}\n\
             PM Kickoff Context: {pm_context_title}\n\n\
             Opening Bookend Mandate (Phase 1 ONLY — you will step back during Phase 2 execution and return for Closing QA/MEOW-JOY):\n\
             1. Call `bot_coordinate(action=\"arbiter_triangulation_brief\", missionId=\"{mission_id}\")` to inspect CEO strategy, PM phase/ledger, Blackboard, and TITAN-FIREWALL telemetry.\n\
             2. Call `bot_coordinate(action=\"arbiter_run_preflight\", missionId=\"{mission_id}\")` (native in-process MEOW-JOY check/docs-check/doctor) and `spider_check` to verify 5-zone Joyzoning scaffolding and baseline health.\n\
             3. If scaffolding/headers need remediation, use `meow_joy(action=\"heal\", dryRun=false)` or surgical file edits, then re-run `arbiter_run_preflight`.\n\
             4. Record empirical sign-off via `bot_coordinate(action=\"arbiter_signoff\", missionId=\"{mission_id}\", slot=\"opening_scaffolding\", verdict=\"approved\", verificationLevel=3, ceoPmAligned=true, coverageStatement=..., evidenceItems=[...])` OR raise blocking architectural flaws via `bot_coordinate(action=\"arbiter_request_remediation\", ...)`. Keep ALL arbiter/coordination/QA records inside `bot_coordinate` — NEVER write internal coordination or harness `.md` files into the target repo.\n\n\
             {}",
            brief.rendered_markdown
        );

        let payload = BotJobPayload {
            bot_id: arbiter_bot_id.clone(),
            title: format!("Arbiter Opening Scaffolding ({mission_id})"),
            prompt,
            thread_id: format!("bot:{arbiter_bot_id}"),
            requires_gui: false,
            workspace_path: None,
            tags: vec![
                "autopilot".to_string(),
                "arbiter".to_string(),
                "opening-scaffolding".to_string(),
                mission_id.to_string(),
            ],
            routine_id: None,
            repeat_interval_ms: None,
            handed_off_from_bot_id: Some(DEFAULT_CEO_BOT_ID.to_string()),
            mission_id: Some(mission_id.to_string()),
            delegation_depth: 1,
            is_ceo_closeout: false,
            is_arbiter_gate: true,
            arbiter_slot: Some(ArbiterPhaseSlot::OpeningScaffolding.as_slug().to_string()),
            phase_id: Some("phase-1".to_string()),
            ..Default::default()
        };
        let idemp = format!("mission:{mission_id}:arbiter-opening");
        match self.dispatcher.enqueue_bot_job(payload, 9, 0, 2, Some(idemp)) {
            Ok(job) => {
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) {
                    m.arbiter_state.opening_job_id = Some(job.id.clone());
                    m.arbiter_state.updated_at_ms = now_ms();
                    if !m.active_job_ids.contains(&job.id) {
                        m.active_job_ids.push(job.id.clone());
                    }
                    m.total_jobs_enqueued = m.total_jobs_enqueued.saturating_add(1);
                    st.epoch = st.epoch.saturating_add(1);
                    let _ = self.store.save_snapshot(&st);
                }
                drop(st);
                self.sync_project_roadmap_artifact(mission_id);
                Some(job)
            }
            Err(_) => {
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) {
                    m.arbiter_state.opening_enqueued = false;
                    let _ = self.store.save_snapshot(&st);
                }
                None
            }
        }
    }

    /// Auto-enqueues the mandatory Closing Verification Gate (Pressure-Cooker + Dogfood-QA +
    /// MEOW-JOY Remediation) BEFORE MAJO Executive Closeout (`G93`).
    pub(crate) fn enqueue_arbiter_closing_gate(&self, mission_id: &str) -> Option<QueueJobRecord> {
        let (objective, arbiter_bot_id, cycle, opening_status) = {
            let mut st = lock_unpoison(&self.state);
            let m = st.missions.iter_mut().find(|m| m.id == mission_id)?;
            if m.status != AutopilotMissionStatus::Running
                || m.arbiter_state.closing_status == ArbiterVerdict::Approved
                || m.arbiter_state.closing_enqueued
                || m.completed_job_ids.is_empty()
            {
                return None;
            }
            m.arbiter_state.closing_enqueued = true;
            m.arbiter_state.updated_at_ms = now_ms();
            let out = (
                m.objective.clone(),
                m.arbiter_bot_id.clone(),
                m.arbiter_state.remediation_cycles,
                m.arbiter_state.opening_status,
            );
            let _ = self.store.save_snapshot(&st);
            out
        };

        let bb = self.blackboard.snapshot();
        let drift_note = if bb.code_mutations_since_doc_sync > 0 {
            format!(
                "ACTIVE DOC DRIFT: {} unsynced code mutation(s) ({}). Remediate docs and run `mark_docs_synced` before closing approval!",
                bb.code_mutations_since_doc_sync,
                bb.dirty_code_paths.join(", ")
            )
        } else {
            "Blackboard reports 0 unsynced code mutations.".to_string()
        };
        let brief = self.docs_grounder.build_brief(
            "Arbiter Closing Pressure-Cooker, Dogfood-QA & MEOW-JOY Remediation",
            &[
                "trust-integrity".to_string(),
                "pressure-cooker".to_string(),
                "dogfood-qa".to_string(),
                "meow-joy".to_string(),
            ],
            &[],
        );
        let prompt = format!(
            "[ARBITER CLOSING VERIFICATION GATE — Mission `{mission_id}` · Cycle #{cycle}]\n\
             Doctrine: `arbiter.md` (`TRUST & INTEGRITY — ZENITH EDITION`) · Opening Gate: `{opening_status:?}`\n\
             Objective: {objective}\n\
             Drift Status: {drift_note}\n\n\
             Mandatory Closing Bookend Mandate (MUST pass runtime-attested checks before MAJO Executive Closeout unlocks):\n\
             1. Inspect live triangulation state via `bot_coordinate(action=\"arbiter_triangulation_brief\", missionId=\"{mission_id}\")` and `get_workspace_diff`.\n\
             2. Execute native `pressure-cooker` via `use_skill(name=\"pressure-cooker\")` or `meow_joy(action=\"pressure_invoke\")` (`MAJO: DOWNWARD PRESSURE`): attack assumptions, test validity, and failure modes.\n\
             3. Execute native `dogfood-qa` via `use_skill(name=\"dogfood-qa\")` and real risk-based test commands matching the repo ecosystem (see Mandatory Verification Gates below).\n\
             4. Execute native `bot_coordinate(action=\"arbiter_run_preflight\", missionId=\"{mission_id}\")` (or `meow_joy(action=\"check\", theme=\"zenith\", rot=true)` + `meow_joy(action=\"docs_check\")`); remediate EVERY blocking finding via `meow_joy(action=\"heal\")` or surgical edits, then RE-RUN preflight & tests so attestations match the final `workspaceEpoch`.\n\
             5. Once `attestationReadiness.readyForClosingSignoff == true`, call `bot_coordinate(action=\"arbiter_signoff\", missionId=\"{mission_id}\", slot=\"closing_verification\", verdict=\"approved\", verificationLevel=4, meowJoyClean=true, dogfoodQaPassed=true, pressureCookerApplied=true, ceoPmAligned=true, coverageStatement=..., evidenceItems=[...])`.\n\
             6. If unresolved blocking defects remain, call `bot_coordinate(action=\"arbiter_request_remediation\", missionId=\"{mission_id}\", slot=\"closing_verification\", findings=[...], requiredActions=[...])` to route bounded remediation back to `{DEFAULT_PM_BOT_ID}`. Keep ALL pressure-cooker/arbiter/coordination dossiers inside `bot_coordinate` — NEVER dump internal coordination or harness `.md` files into the target repo.\n\n\
             {}",
            brief.rendered_markdown
        );

        let payload = BotJobPayload {
            bot_id: arbiter_bot_id.clone(),
            title: format!("Arbiter Closing QA & MEOW-JOY Gate ({mission_id})"),
            prompt,
            thread_id: format!("bot:{arbiter_bot_id}"),
            requires_gui: false,
            workspace_path: None,
            tags: vec![
                "autopilot".to_string(),
                "arbiter".to_string(),
                "closing-verification".to_string(),
                mission_id.to_string(),
            ],
            routine_id: None,
            repeat_interval_ms: None,
            handed_off_from_bot_id: Some(DEFAULT_PM_BOT_ID.to_string()),
            mission_id: Some(mission_id.to_string()),
            delegation_depth: 1,
            is_ceo_closeout: false,
            is_arbiter_gate: true,
            arbiter_slot: Some(ArbiterPhaseSlot::ClosingVerification.as_slug().to_string()),
            phase_id: Some("phase-3".to_string()),
            ..Default::default()
        };
        let idemp = format!("mission:{mission_id}:arbiter-closing-c{cycle}");
        match self.dispatcher.enqueue_bot_job(payload, 10, 0, 2, Some(idemp)) {
            Ok(job) => {
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) {
                    m.arbiter_state.closing_job_id = Some(job.id.clone());
                    m.arbiter_state.updated_at_ms = now_ms();
                    if !m.active_job_ids.contains(&job.id) {
                        m.active_job_ids.push(job.id.clone());
                    }
                    m.total_jobs_enqueued = m.total_jobs_enqueued.saturating_add(1);
                    st.epoch = st.epoch.saturating_add(1);
                    let _ = self.store.save_snapshot(&st);
                }
                drop(st);
                self.sync_project_roadmap_artifact(mission_id);
                Some(job)
            }
            Err(_) => {
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) {
                    m.arbiter_state.closing_enqueued = false;
                    let _ = self.store.save_snapshot(&st);
                }
                None
            }
        }
    }

    /// Records an epistemically verified Arbiter bookend sign-off (`G92`).
    /// Enforces `arbiter.md` Part II & Part VII: zero self-certification, empirical evidence
    /// requirement, and mandatory MEOW-JOY + Dogfood-QA + Pressure-Cooker proof on Closing.
    pub fn record_arbiter_signoff(
        &self,
        requester_bot_id: &str,
        req: ArbiterSignoffRequest,
    ) -> Result<ArbiterGateRecord, String> {
        if requester_bot_id != DEFAULT_ARBITER_BOT_ID && requester_bot_id != "studio-main" {
            return Err(format!(
                "ARBITER_SIGN_OFF_DENIED_ROLE: Bot '{requester_bot_id}' cannot issue an Arbiter sign-off (zero self-certification law in arbiter.md). Only '{DEFAULT_ARBITER_BOT_ID}' or human operator may certify."
            ));
        }
        let coverage = req.coverage_statement.trim();
        if req.verdict == ArbiterVerdict::Approved {
            if coverage.is_empty() {
                return Err(
                    "ARBITER_MISSING_COVERAGE_STATEMENT: Approved sign-off requires an explicit coverage statement (what was inspected and executed)."
                        .to_string(),
                );
            }
            if req
                .evidence
                .iter()
                .any(|e| e.classification == EvidenceClassification::Contradicted)
            {
                return Err(
                    "ARBITER_CONTRADICTED_EVIDENCE_BLOCKS_APPROVAL: Cannot approve while Contradicted evidence items remain unresolved."
                        .to_string(),
                );
            }
            if !req.evidence.iter().any(|e| e.classification.is_empirical()) {
                return Err(
                    "ARBITER_INSUFFICIENT_EMPIRICAL_EVIDENCE: Approved sign-off requires at least one empirically backed evidence item (Observed, Verified, or Demonstrated); speculative Hypothesis/Assumption/Unknown claims are rejected."
                        .to_string(),
                );
            }
            if req.slot == ArbiterPhaseSlot::ClosingVerification {
                if !req.meow_joy_clean
                    || !req.dogfood_qa_passed
                    || !req.pressure_cooker_applied
                    || req.verification_level < MIN_CLOSING_VERIFICATION_LEVEL
                {
                    return Err(format!(
                        "ARBITER_CLOSING_PROOF_INCOMPLETE: Closing approval requires meowJoyClean=true, dogfoodQaPassed=true, pressureCookerApplied=true, and verificationLevel>={MIN_CLOSING_VERIFICATION_LEVEL} (got meowJoyClean={}, dogfoodQaPassed={}, pressureCookerApplied={}, L{}).",
                        req.meow_joy_clean,
                        req.dogfood_qa_passed,
                        req.pressure_cooker_applied,
                        req.verification_level
                    ));
                }
                let bb = self.blackboard.snapshot();
                if bb.code_mutations_since_doc_sync > 0 {
                    return Err(format!(
                        "ARBITER_CLOSING_DOCS_DRIFT: Cannot certify closing gate while {} code mutation(s) remain unsynced with /docs. Run docs-check and bot_coordinate(mark_docs_synced) first.",
                        bb.code_mutations_since_doc_sync
                    ));
                }
            }
        }

        let now = now_ms();
        let record = ArbiterGateRecord {
            slot: req.slot,
            verdict: req.verdict,
            verification_level: req.verification_level.min(5),
            coverage_statement: truncate_chars(coverage, 400),
            coverage_gaps: req
                .coverage_gaps
                .into_iter()
                .map(|g| truncate_chars(g.trim(), 160))
                .filter(|g| !g.is_empty())
                .take(8)
                .collect(),
            evidence: req
                .evidence
                .into_iter()
                .take(MAX_ARBITER_EVIDENCE_ITEMS)
                .collect(),
            meow_joy_clean: req.meow_joy_clean,
            dogfood_qa_passed: req.dogfood_qa_passed,
            pressure_cooker_applied: req.pressure_cooker_applied,
            ceo_pm_aligned: req.ceo_pm_aligned,
            findings_remediated: req.findings_remediated,
            notes: req.notes.map(|n| truncate_chars(n.trim(), 300)),
            signed_by_bot_id: requester_bot_id.to_string(),
            recorded_at_ms: now,
        };

        let target_id = {
            let mut st = lock_unpoison(&self.state);
            let target_id = req
                .mission_id
                .or_else(|| st.active_mission_id.clone())
                .ok_or_else(|| "No active mission for arbiter_signoff".to_string())?;
            let Some(m) = st.missions.iter_mut().find(|m| m.id == target_id) else {
                return Err(format!("Unknown mission '{target_id}'"));
            };
            // G98 + G99: Autonomous `arbiter` CANNOT self-report closing approval without real
            // runtime-attested tool execution fresh at `req.current_workspace_epoch`!
            if requester_bot_id == DEFAULT_ARBITER_BOT_ID
                && req.verdict == ArbiterVerdict::Approved
                && req.slot == ArbiterPhaseSlot::ClosingVerification
            {
                let ledger = &m.arbiter_state.attestation_ledger;
                let checks = [
                    (ArbiterToolAttestationKind::MeowJoyCheck, true, "ARBITER_UNATTESTED_MEOW_JOY_CHECK"),
                    (ArbiterToolAttestationKind::DocsCheck, true, "ARBITER_UNATTESTED_DOCS_CHECK"),
                    (ArbiterToolAttestationKind::PressureCooker, false, "ARBITER_UNATTESTED_PRESSURE_COOKER"),
                    (ArbiterToolAttestationKind::DogfoodQa, true, "ARBITER_UNATTESTED_DOGFOOD_QA"),
                ];
                for (kind, fresh_epoch, code) in checks {
                    match ledger.verify_gate(kind, req.current_workspace_epoch, fresh_epoch) {
                        Ok(_) => {}
                        Err(ArbiterAttestationGap::StaleAfterMutation) => {
                            return Err(format!(
                                "ARBITER_ATTESTATION_STALE_AFTER_MUTATION: '{}' attestation is older than current workspace_epoch={}. Re-run native verification on the post-mutation workspace before signing off.",
                                kind.as_slug(),
                                req.current_workspace_epoch
                            ));
                        }
                        Err(ArbiterAttestationGap::Failed) => {
                            return Err(format!(
                                "{code}: Latest runtime execution of '{}' FAILED or reported blocking findings. Remediate and re-verify before signing off.",
                                kind.as_slug()
                            ));
                        }
                        Err(ArbiterAttestationGap::Missing) => {
                            return Err(format!(
                                "{code}: Autonomous Arbiter has not executed '{}' via native internal tools (run arbiter_run_preflight / meow_joy / use_skill / run_command first; self-reported booleans are rejected under arbiter.md).",
                                kind.as_slug()
                            ));
                        }
                    }
                }
            }
            match req.slot {
                ArbiterPhaseSlot::OpeningScaffolding => {
                    m.arbiter_state.opening_status = record.verdict;
                    m.arbiter_state.opening_record = Some(record.clone());
                }
                ArbiterPhaseSlot::ClosingVerification => {
                    m.arbiter_state.closing_status = record.verdict;
                    m.arbiter_state.closing_record = Some(record.clone());
                }
            }
            m.arbiter_state.updated_at_ms = now;
            m.updated_at_ms = now;
            st.epoch = st.epoch.saturating_add(1);
            self.store.save_snapshot(&st)?;
            target_id
        };

        let _ = self.blackboard.post_contract(
            requester_bot_id,
            if record.verdict == ArbiterVerdict::Approved {
                "architecture"
            } else {
                "blocker"
            },
            &format!("Arbiter {} -> {:?}", record.slot.as_slug(), record.verdict),
            &format!(
                "L{} | MEOW-JOY={} | Dogfood-QA={} | Pressure-Cooker={} | {}",
                record.verification_level,
                record.meow_joy_clean,
                record.dogfood_qa_passed,
                record.pressure_cooker_applied,
                record.coverage_statement
            ),
            Vec::new(),
        );
        self.sync_project_roadmap_artifact(&target_id);
        Ok(record)
    }

    /// Routes bounded remediation back to `project-manager` when Arbiter finds blocking defects,
    /// or escalates to the human user once `max_remediation_cycles` is exhausted (`G93`).
    pub fn request_arbiter_remediation(
        &self,
        requester_bot_id: &str,
        mission_id: Option<&str>,
        slot: ArbiterPhaseSlot,
        findings: Vec<String>,
        required_actions: Vec<String>,
    ) -> Result<
        (
            ArbiterTriangulationState,
            Option<QueueJobRecord>,
            Option<AutopilotEscalation>,
        ),
        String,
    > {
        if requester_bot_id != DEFAULT_ARBITER_BOT_ID && requester_bot_id != "studio-main" {
            return Err(format!(
                "ARBITER_REMEDIATION_DENIED_ROLE: Only '{DEFAULT_ARBITER_BOT_ID}' or human operator may issue remediation mandates."
            ));
        }
        let clean_findings: Vec<String> = findings
            .into_iter()
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty())
            .take(12)
            .collect();
        if clean_findings.is_empty() {
            return Err("arbiter_request_remediation requires at least one concrete finding".to_string());
        }
        let preview_objective = {
            let st = lock_unpoison(&self.state);
            let tid = mission_id
                .map(str::to_string)
                .or_else(|| st.active_mission_id.clone());
            tid.and_then(|id| st.missions.iter().find(|m| m.id == id).map(|m| m.objective.clone()))
                .unwrap_or_default()
        };
        let guard_dec = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_remediation(
            crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
            requester_bot_id,
            &preview_objective,
            &clean_findings,
            &required_actions,
        );
        if guard_dec.verdict.is_blocked() {
            return Err(format!("{}: {}", guard_dec.code, guard_dec.reason));
        }
        let now = now_ms();
        let (target_id, mission_objective, exhausted, cycle, max_cycles, snap_state) = {
            let mut st = lock_unpoison(&self.state);
            let target_id = mission_id
                .map(str::to_string)
                .or_else(|| st.active_mission_id.clone())
                .ok_or_else(|| "No active mission for arbiter_request_remediation".to_string())?;
            let Some(m) = st.missions.iter_mut().find(|m| m.id == target_id) else {
                return Err(format!("Unknown mission '{target_id}'"));
            };
            let mission_obj = m.objective.clone();
            m.arbiter_state.remediation_cycles = m.arbiter_state.remediation_cycles.saturating_add(1);
            let cycle = m.arbiter_state.remediation_cycles;
            let max_c = m.arbiter_state.max_remediation_cycles;
            let exhausted = cycle > max_c;
            let new_verdict = if exhausted {
                ArbiterVerdict::Blocked
            } else {
                ArbiterVerdict::Remediating
            };
            match slot {
                ArbiterPhaseSlot::OpeningScaffolding => {
                    m.arbiter_state.opening_status = new_verdict;
                    if !exhausted {
                        m.arbiter_state.opening_enqueued = false;
                    }
                }
                ArbiterPhaseSlot::ClosingVerification => {
                    m.arbiter_state.closing_status = new_verdict;
                    if !exhausted {
                        m.arbiter_state.closing_enqueued = false;
                    }
                }
            }
            m.arbiter_state.updated_at_ms = now;
            m.updated_at_ms = now;
            let cloned = m.arbiter_state.clone();
            st.epoch = st.epoch.saturating_add(1);
            self.store.save_snapshot(&st)?;
            (target_id, mission_obj, exhausted, cycle, max_c, cloned)
        };

        let summary = clean_findings.join("; ");
        let _ = self.blackboard.post_contract(
            requester_bot_id,
            "blocker",
            &format!("Arbiter Remediation Mandate ({}, cycle {cycle}/{max_cycles})", slot.as_slug()),
            &truncate_chars(&summary, 200),
            Vec::new(),
        );

        if exhausted {
            let esc = self.raise_escalation(
                &target_id,
                requester_bot_id,
                EscalationGateKind::RepeatedFailure,
                &format!("Arbiter {} exhausted {max_cycles} remediation cycles", slot.as_slug()),
                &summary,
                Some("Inspect Arbiter findings, resolve architectural or QA blockers, and resume Auto-Pilot.".to_string()),
            )?;
            self.sync_project_roadmap_artifact(&target_id);
            return Ok((snap_state, None, Some(esc)));
        }

        let actions_block = if required_actions.is_empty() {
            "- Resolve every Arbiter finding above, re-verify tests/clippy/meow-joy, and settle.".to_string()
        } else {
            required_actions
                .iter()
                .map(|a| format!("- {a}"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let findings_block = clean_findings
            .iter()
            .map(|f| format!("- {f}"))
            .collect::<Vec<_>>()
            .join("\n");
        let goal_anchor = crate::plumbing::pragmatism_lexicon::format_immutable_goal_anchor(&target_id, &mission_objective);
        let payload = BotJobPayload {
            bot_id: DEFAULT_PM_BOT_ID.to_string(),
            title: format!("PM Arbiter Remediation #{cycle} ({target_id})"),
            prompt: format!(
                "{goal_anchor}\n\n\
                 [ARBITER REMEDIATION MANDATE — Mission `{target_id}` · Slot `{}` · Cycle {cycle}/{max_cycles}]\n\
                 Arbiter rejected gate clearance due to substantiated findings:\n{findings_block}\n\n\
                 Required Actions:\n{actions_block}\n\n\
                 Dispatch minimal targeted specialist fixes with strict file scopes WITHOUT undoing the primary mission objective/optimization. Once settled, Arbiter will automatically re-verify.",
                slot.as_slug()
            ),
            thread_id: format!("bot:{DEFAULT_PM_BOT_ID}"),
            requires_gui: false,
            workspace_path: None,
            tags: vec![
                "autopilot".to_string(),
                "arbiter-remediation".to_string(),
                target_id.clone(),
            ],
            routine_id: None,
            repeat_interval_ms: None,
            handed_off_from_bot_id: Some(requester_bot_id.to_string()),
            mission_id: Some(target_id.clone()),
            delegation_depth: 1,
            is_ceo_closeout: false,
            is_arbiter_gate: false,
            arbiter_slot: None,
            ..Default::default()
        };
        let job = self.dispatcher.enqueue_bot_job(payload, 10, 0, 2, None)?;
        {
            let mut st = lock_unpoison(&self.state);
            if let Some(m) = st.missions.iter_mut().find(|m| m.id == target_id) {
                m.active_job_ids.push(job.id.clone());
                m.total_jobs_enqueued = m.total_jobs_enqueued.saturating_add(1);
                m.updated_at_ms = now_ms();
                let _ = self.store.save_snapshot(&st);
            }
        }
        self.sync_project_roadmap_artifact(&target_id);
        Ok((snap_state, Some(job), None))
    }
}
