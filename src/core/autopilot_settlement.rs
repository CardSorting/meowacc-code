// [LAYER: CORE]
//! Escalation gates, durable zero-spin pause parking (`G35`), mission settlement feedback,
//! and executive closeout logic for [`AutopilotOrchestrator`](crate::core::autopilot_orchestrator::AutopilotOrchestrator).

use crate::core::autopilot_orchestrator::{
    truncate_chars, AutopilotOrchestrator, MissionJobSettlement, MissionRunGate,
    MissionSettlementEffect,
};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::arbiter_types::{ArbiterPhaseSlot, ArbiterVerdict};
use crate::domain::types::autopilot_types::{
    AutopilotEscalation, AutopilotMission, AutopilotMissionStatus, EscalationGateKind,
    EscalationStatus, AUTOPILOT_FAILURE_ESCALATION_THRESHOLD, DEFAULT_CEO_BOT_ID,
    DEFAULT_PM_BOT_ID, MAX_AUTOPILOT_ESCALATIONS, MAX_AUTOPILOT_JOBS_PER_MISSION,
};
use crate::domain::types::bot_types::BotJobPayload;
use crate::domain::types::handoff_ledger_types::HandoffLedgerStatus;
use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::queue_types::QueueJobState;
use crate::plumbing::docs_grounder::classify_auto_escalation_error;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};

impl AutopilotOrchestrator {
    /// Reconciles `active_job_ids` of all `Running` missions against live `BroccoliJobQueue` state
    /// on startup and periodically in `bot_worker_loop` (`G40`, `G42`):
    /// - Removes jobs that are already `Completed`, `Cancelled`, `Failed`, or missing from the queue
    ///   (e.g. after a crash or manual Kanban drag to `Done`).
    /// - Auto-queues MAJO's executive closeout if reconciliation empties `active_job_ids` cleanly.
    pub fn reconcile_active_jobs(&self) -> usize {
        let mut reconciled = 0usize;
        let mut arbiter_closing_candidates: Vec<String> = Vec::new();
        let mut closeout_candidates: Vec<String> = Vec::new();
        let mut stalled_failed_candidates: Vec<(String, String, usize)> = Vec::new();
        let mut aborted_mission_ids: Vec<String> = Vec::new();
        {
            let mut st = lock_unpoison(&self.state);
            let open_esc_missions: std::collections::HashSet<String> = st
                .escalations
                .iter()
                .filter(|e| e.status == EscalationStatus::Open)
                .map(|e| e.mission_id.clone())
                .collect();
            for m in st
                .missions
                .iter_mut()
                .filter(|m| m.status == AutopilotMissionStatus::Running)
            {
                let mut still_active = Vec::with_capacity(m.active_job_ids.len());
                for jid in &m.active_job_ids {
                    match self.dispatcher.queue().get_job(jid).map(|j| j.state) {
                        Some(
                            QueueJobState::Waiting
                            | QueueJobState::Delayed
                            | QueueJobState::Active,
                        ) => still_active.push(jid.clone()),
                        Some(QueueJobState::Completed) => {
                            if !m.completed_job_ids.contains(jid) {
                                m.completed_job_ids.push(jid.clone());
                            }
                            if let Some(e) = m.handoff_ledger.iter_mut().find(|e| e.job_id == *jid) {
                                e.status = HandoffLedgerStatus::Completed;
                            }
                            reconciled += 1;
                        }
                        Some(QueueJobState::Failed) => {
                            if !m.failed_job_ids.contains(jid) {
                                m.failed_job_ids.push(jid.clone());
                            }
                            if let Some(e) = m.handoff_ledger.iter_mut().find(|e| e.job_id == *jid) {
                                e.status = HandoffLedgerStatus::Failed;
                            }
                            reconciled += 1;
                        }
                        Some(QueueJobState::Cancelled) | None => {
                            if let Some(e) = m.handoff_ledger.iter_mut().find(|e| e.job_id == *jid) {
                                if e.status == HandoffLedgerStatus::Active {
                                    e.status = HandoffLedgerStatus::Cancelled;
                                }
                            }
                            reconciled += 1;
                        }
                    }
                }
                if still_active.len() != m.active_job_ids.len() {
                    m.active_job_ids = still_active;
                    if let Some(plan) = m.phase_plan.as_mut() {
                        for p in &mut plan.phases {
                            p.allocated_context_tokens = m
                                .handoff_ledger
                                .iter()
                                .filter(|e| {
                                    e.status == HandoffLedgerStatus::Active
                                        && e.scope.enforce_strict_write_scope
                                        && e.phase_id.as_deref() == Some(p.id.as_str())
                                })
                                .map(|e| e.scope.max_context_tokens)
                                .sum();
                        }
                    }
                    m.updated_at_ms = now_ms();
                }
                if m.active_job_ids.is_empty()
                    && m.parked_jobs.is_empty()
                    && !open_esc_missions.contains(&m.id)
                {
                    if m.completed_job_ids.is_empty() && !m.failed_job_ids.is_empty() {
                        stalled_failed_candidates.push((
                            m.id.clone(),
                            m.arbiter_bot_id.clone(),
                            m.failed_job_ids.len(),
                        ));
                    } else if m.completed_job_ids.is_empty() {
                        // All active jobs were cancelled/zombie-swept with ZERO completed work:
                        // abort the dead mission cleanly instead of spawning an uninvited Arbiter Closing Gate!
                        m.status = AutopilotMissionStatus::Aborted;
                        m.updated_at_ms = now_ms();
                        aborted_mission_ids.push(m.id.clone());
                        reconciled += 1;
                    } else if m.arbiter_state.closing_status != ArbiterVerdict::Approved {
                        if !m.arbiter_state.closing_enqueued {
                            arbiter_closing_candidates.push(m.id.clone());
                        }
                    } else if !m.closeout_enqueued {
                        m.closeout_enqueued = true;
                        closeout_candidates.push(m.id.clone());
                    }
                }
            }
            if st
                .active_mission_id
                .as_deref()
                .is_some_and(|aid| aborted_mission_ids.iter().any(|id| id == aid))
            {
                st.active_mission_id = None;
            }
            if reconciled > 0 || !closeout_candidates.is_empty() {
                st.epoch = st.epoch.saturating_add(1);
                let _ = self.store.save_snapshot(&st);
            }
        }
        for (mid, bot_id, fail_count) in stalled_failed_candidates {
            let _ = self.raise_escalation(
                &mid,
                &bot_id,
                EscalationGateKind::RepeatedFailure,
                &format!("Mission '{mid}' stalled with {fail_count} failed job(s) and no completed work"),
                "All active jobs terminated without completing any work; refusing to enqueue Arbiter closing gate.",
                Some("Inspect failed jobs/auth health (e.g. `heav3ns-micro config sweep-keys`), fix the root cause, and retry.".to_string()),
            );
        }
        for mid in arbiter_closing_candidates {
            let _ = self.enqueue_arbiter_closing_gate(&mid);
        }
        for mid in closeout_candidates {
            let closeout_note = self.build_closeout_executive_note(&mid);
            let payload = BotJobPayload {
                bot_id: DEFAULT_CEO_BOT_ID.to_string(),
                title: format!("MAJO Executive Closeout ({mid})"),
                prompt: format!(
                    "[MAJO EXECUTIVE CLOSEOUT for Mission `{mid}`]\nAll delegated jobs have settled (reconciled).\n{closeout_note}\nDeliver a concise executive summary of outcomes, mandate evaluation, and verification status for the user."
                ),
                thread_id: format!("bot:{DEFAULT_CEO_BOT_ID}"),
                requires_gui: false,
                workspace_path: None,
                tags: vec!["autopilot".to_string(), "ceo-closeout".to_string(), mid.clone()],
                routine_id: None,
                repeat_interval_ms: None,
                handed_off_from_bot_id: Some(DEFAULT_PM_BOT_ID.to_string()),
                mission_id: Some(mid.clone()),
                delegation_depth: 0,
                is_ceo_closeout: true,
                ..Default::default()
            };
            let idemp = format!("mission:{mid}:ceo-closeout");
            if let Ok(job) = self.dispatcher.enqueue_bot_job(payload, 10, 0, 2, Some(idemp)) {
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                    m.active_job_ids.push(job.id);
                    m.total_jobs_enqueued = m.total_jobs_enqueued.saturating_add(1);
                    let _ = self.store.save_snapshot(&st);
                }
            }
        }
        reconciled
    }

    /// Durably parks a paused/gated mission job into `.heav3ns/bots/autopilot.jsonb` so
    /// `bot_worker_loop` can cancel the queue claim with 0% CPU spin & 0 WAL thrash (`G35`).
    pub fn park_paused_job(&self, mission_id: &str, job_id: &str, payload: &BotJobPayload) {
        let Ok(val) = serde_json::to_value(payload) else {
            return;
        };
        let mut st = lock_unpoison(&self.state);
        if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) {
            m.active_job_ids.retain(|id| id != job_id);
            if m.parked_jobs.len() < MAX_AUTOPILOT_JOBS_PER_MISSION {
                m.parked_jobs.push(val);
            }
            m.updated_at_ms = now_ms();
            st.epoch = st.epoch.saturating_add(1);
            let _ = self.store.save_snapshot(&st);
        }
    }

    /// Re-enqueues all durably parked jobs for `mission_id` when resuming from Pause or User Gate (`G35`).
    pub fn unpark_mission_jobs(&self, mission_id: &str) -> usize {
        let parked: Vec<serde_json::Value> = {
            let mut st = lock_unpoison(&self.state);
            let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) else {
                return 0;
            };
            let drained = std::mem::take(&mut m.parked_jobs);
            if !drained.is_empty() {
                m.updated_at_ms = now_ms();
                st.epoch = st.epoch.saturating_add(1);
                let _ = self.store.save_snapshot(&st);
            }
            drained
        };
        let mut restored = 0usize;
        for raw in parked {
            if let Ok(payload) = serde_json::from_value::<BotJobPayload>(raw) {
                if let Ok(job) = self.dispatcher.enqueue_bot_job(payload, 6, 0, 2, None) {
                    let mut st = lock_unpoison(&self.state);
                    if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) {
                        m.active_job_ids.push(job.id);
                        m.updated_at_ms = now_ms();
                        let _ = self.store.save_snapshot(&st);
                    }
                    restored += 1;
                }
            }
        }
        restored
    }

    /// Raises an explicit CEO-to-User escalation gate and transitions the mission to `AwaitingUserGate` (`G23`, `G30`).
    pub fn raise_escalation(
        &self,
        mission_id: &str,
        raised_by_bot_id: &str,
        gate_kind: EscalationGateKind,
        title: &str,
        detail: &str,
        suggested_action: Option<String>,
    ) -> Result<AutopilotEscalation, String> {
        let now = now_ms();
        let clean_title = truncate_chars(title.trim(), 120);
        let mut st = lock_unpoison(&self.state);
        if let Some(existing) = st.escalations.iter().find(|e| {
            e.mission_id == mission_id
                && e.status == EscalationStatus::Open
                && e.gate_kind == gate_kind
                && e.title == clean_title
        }) {
            return Ok(existing.clone());
        }
        st.epoch = st.epoch.saturating_add(1);
        let esc_id = format!("esc-{}-{}", st.epoch, now % 10_000);
        let esc = AutopilotEscalation {
            id: esc_id.clone(),
            mission_id: mission_id.to_string(),
            raised_by_bot_id: raised_by_bot_id.to_string(),
            gate_kind,
            title: clean_title,
            detail: truncate_chars(detail.trim(), 600),
            suggested_action,
            status: EscalationStatus::Open,
            resolution_note: None,
            created_at_ms: now,
            resolved_at_ms: None,
        };
        st.escalations.push(esc.clone());
        if st.escalations.len() > MAX_AUTOPILOT_ESCALATIONS {
            let excess = st.escalations.len() - MAX_AUTOPILOT_ESCALATIONS;
            st.escalations.drain(0..excess);
        }
        if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) {
            m.status = AutopilotMissionStatus::AwaitingUserGate;
            m.escalation_ids.push(esc_id);
            m.updated_at_ms = now;
        }
        self.store.save_snapshot(&st)?;
        drop(st);

        let _ = self.blackboard.post_contract(
            raised_by_bot_id,
            "blocker",
            &format!("User Gate: {}", esc.title),
            &esc.detail,
            vec![],
        );
        Ok(esc)
    }

    /// Resolves an open escalation, unparks any paused jobs, and resumes the mission autonomously (`G23`, `G35`, `G37`).
    pub fn resolve_escalation(
        &self,
        escalation_id: &str,
        resolution_note: &str,
    ) -> Result<(AutopilotEscalation, Option<QueueJobRecord>), String> {
        let now = now_ms();
        let (resolved_esc, resume_mission_id) = {
            let mut st = lock_unpoison(&self.state);
            let Some(esc) = st.escalations.iter_mut().find(|e| e.id == escalation_id) else {
                return Err(format!("Unknown escalation '{escalation_id}'"));
            };
            esc.status = EscalationStatus::Resolved;
            esc.resolution_note = Some(resolution_note.trim().to_string());
            esc.resolved_at_ms = Some(now);
            let mid = esc.mission_id.clone();
            let esc_clone = esc.clone();
            let remaining_open = st
                .escalations
                .iter()
                .any(|e| e.mission_id == mid && e.status == EscalationStatus::Open);
            let resumed = if !remaining_open {
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                    if m.status == AutopilotMissionStatus::AwaitingUserGate {
                        m.status = AutopilotMissionStatus::Running;
                        m.closeout_enqueued = false;
                        m.updated_at_ms = now;
                    }
                }
                Some(mid)
            } else {
                None
            };
            st.epoch = st.epoch.saturating_add(1);
            self.store.save_snapshot(&st)?;
            (esc_clone, resumed)
        };

        let _ = self.blackboard.post_contract(
            "user",
            "architecture",
            &format!("Resolved Gate: {}", resolved_esc.title),
            resolution_note.trim(),
            vec![],
        );

        let resumed_job = if let Some(mid) = resume_mission_id {
            let _ = self.unpark_mission_jobs(&mid);
            let payload = BotJobPayload {
                bot_id: DEFAULT_CEO_BOT_ID.to_string(),
                title: format!("Resume MAJO Auto-Pilot: {}", truncate_chars(&resolved_esc.title, 44)),
                prompt: format!(
                    "[USER RESOLVED ESCALATION `{}` for Mission `{mid}`]\nGate: {}\nUser Resolution: {}\n\nResume autonomous execution and delegate any remaining work to `{DEFAULT_PM_BOT_ID}`.",
                    resolved_esc.id,
                    resolved_esc.title,
                    resolution_note.trim()
                ),
                thread_id: format!("bot:{DEFAULT_CEO_BOT_ID}"),
                requires_gui: false,
                workspace_path: None,
                tags: vec!["autopilot".to_string(), "gate-resolved".to_string(), mid.clone()],
                routine_id: None,
                repeat_interval_ms: None,
                handed_off_from_bot_id: Some("user".to_string()),
                mission_id: Some(mid.clone()),
                delegation_depth: 0,
                is_ceo_closeout: false,
                ..Default::default()
            };
            let job = self.dispatcher.enqueue_bot_job(payload, 10, 0, 2, None)?;
            let mut st = lock_unpoison(&self.state);
            if let Some(m) = st.missions.iter_mut().find(|m| m.id == mid) {
                m.active_job_ids.push(job.id.clone());
                m.total_jobs_enqueued = m.total_jobs_enqueued.saturating_add(1);
                m.updated_at_ms = now_ms();
                let _ = self.store.save_snapshot(&st);
            }
            Some(job)
        } else {
            None
        };
        Ok((resolved_esc, resumed_job))
    }

    /// Autonomous settlement feedback hook called by `bot_worker_loop` when any mission job finishes (`G25`, `G93`).
    pub fn on_mission_job_settled(&self, s: MissionJobSettlement<'_>) -> MissionSettlementEffect {
        let MissionJobSettlement {
            mission_id,
            job_id,
            bot_id,
            is_ceo_closeout,
            is_arbiter_gate,
            arbiter_slot,
            succeeded,
            err,
            reply,
        } = s;
        let now = now_ms();
        let mut auto_esc: Option<(EscalationGateKind, String, String)> = None;
        let mut should_queue_arbiter_closing = false;
        let mut should_queue_closeout = false;
        let mut completed_mission: Option<AutopilotMission> = None;
        let is_arbiter_closing = is_arbiter_gate
            && arbiter_slot
                .and_then(ArbiterPhaseSlot::from_slug)
                .is_some_and(|slot| slot == ArbiterPhaseSlot::ClosingVerification);

        {
            let mut st = lock_unpoison(&self.state);
            let open_escalations = st
                .escalations
                .iter()
                .any(|e| e.mission_id == mission_id && e.status == EscalationStatus::Open);
            if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) {
                m.active_job_ids.retain(|id| id != job_id);
                if let Some(le) = m.handoff_ledger.iter_mut().find(|e| e.job_id == job_id) {
                    le.status = if succeeded {
                        HandoffLedgerStatus::Completed
                    } else {
                        HandoffLedgerStatus::Failed
                    };
                    le.updated_at_ms = now;
                }
                if succeeded {
                    if !m.completed_job_ids.contains(&job_id.to_string()) {
                        m.completed_job_ids.push(job_id.to_string());
                    }
                    if is_ceo_closeout {
                        let exec_enforcement = m.executive_state.enforcement_active;
                        let active_mandate_id = m.executive_state.active_mandate_id.clone();
                        let rec_weight = m.executive_state.recommended_weight;
                        let verified_assessment = self
                            .executive_governance()
                            .and_then(|ex| {
                                ex.closing_assessment_for_mission(
                                    mission_id,
                                    active_mandate_id.as_deref(),
                                )
                            });
                        if exec_enforcement && verified_assessment.is_none() {
                            // Fail closed: governed mission CANNOT close without an evidence-backed CEO ExecutiveAssessment!
                            m.closeout_enqueued = false;
                            auto_esc = Some((
                                EscalationGateKind::ApprovalGate,
                                "CEO closeout settled without ExecutiveAssessment".to_string(),
                                "Governed mission requires `bot_coordinate(action=\"submit_executive_assessment\", disposition=\"close\", ...)` evaluating every mandatory criterion with evidenceRef before completion.".to_string(),
                            ));
                        } else {
                            if let Some(ref ass) = verified_assessment {
                                m.executive_state.latest_assessment_id = Some(ass.id.clone());
                                m.executive_state.latest_disposition = Some(ass.disposition);
                            } else if rec_weight.is_substantive() && active_mandate_id.is_none() {
                                m.executive_state.unmandated_closeout_warning = Some(format!(
                                    "UNMANDATED_{}_MISSION: Closed without an ExecutiveMandate or ExecutiveAssessment.",
                                    rec_weight.as_slug().to_ascii_uppercase()
                                ));
                            }
                            m.status = AutopilotMissionStatus::Completed;
                            m.executive_summary = Some(truncate_chars(reply.trim(), 1200));
                            completed_mission = Some(m.clone());
                        }
                    } else if is_arbiter_closing {
                        match m.arbiter_state.closing_status {
                            ArbiterVerdict::Approved => {
                                if m.status == AutopilotMissionStatus::Running
                                    && m.active_job_ids.is_empty()
                                    && m.parked_jobs.is_empty()
                                    && !open_escalations
                                    && !m.closeout_enqueued
                                {
                                    m.closeout_enqueued = true;
                                    should_queue_closeout = true;
                                }
                            }
                            ArbiterVerdict::Remediating => {
                                // Remediation job already queued for PM; wait for it to settle.
                            }
                            ArbiterVerdict::Pending | ArbiterVerdict::Blocked => {
                                m.arbiter_state.closing_enqueued = false;
                                auto_esc = Some((
                                    EscalationGateKind::ApprovalGate,
                                    "Arbiter closing gate settled without structured arbiter_signoff".to_string(),
                                    "Arbiter completed its closing verification turn without submitting an empirically backed `bot_coordinate(arbiter_signoff)` or `arbiter_request_remediation`. MAJO Executive Closeout remains locked.".to_string(),
                                ));
                            }
                        }
                    } else if m.status == AutopilotMissionStatus::Running
                        && m.active_job_ids.is_empty()
                        && m.parked_jobs.is_empty()
                        && !open_escalations
                    {
                        if m.arbiter_state.closing_status != ArbiterVerdict::Approved {
                            if !m.arbiter_state.closing_enqueued {
                                should_queue_arbiter_closing = true;
                            }
                        } else if !m.closeout_enqueued {
                            m.closeout_enqueued = true;
                            should_queue_closeout = true;
                        }
                    }
                } else {
                    if !m.failed_job_ids.contains(&job_id.to_string()) {
                        m.failed_job_ids.push(job_id.to_string());
                    }
                    if is_arbiter_closing {
                        m.arbiter_state.closing_status = ArbiterVerdict::Blocked;
                        m.arbiter_state.closing_enqueued = false;
                    }
                    if let Some(err_str) = err {
                        if let Some(slug) = classify_auto_escalation_error(err_str) {
                            auto_esc = Some((
                                EscalationGateKind::from_slug(slug),
                                format!("Blocked on {slug} in bot '{bot_id}'"),
                                err_str.to_string(),
                            ));
                        }
                    }
                    if auto_esc.is_none()
                        && (m.failed_job_ids.len() >= AUTOPILOT_FAILURE_ESCALATION_THRESHOLD
                            || (m.active_job_ids.is_empty() && m.parked_jobs.is_empty()))
                    {
                        auto_esc = Some((
                            EscalationGateKind::RepeatedFailure,
                            format!("Mission '{mission_id}' hit {} job failure(s) with no remaining active work", m.failed_job_ids.len()),
                            err.unwrap_or("Job failure prevented autonomous completion").to_string(),
                        ));
                    }
                }
                m.updated_at_ms = now;
                st.epoch = st.epoch.saturating_add(1);
                let _ = self.store.save_snapshot(&st);
            }
        }

        // G51 + G52: Release phase context tokens, update bound milestone, and auto-roll if ready.
        self.settle_phase_on_job_completion(
            mission_id,
            job_id,
            succeeded,
            if succeeded { reply } else { err.unwrap_or("Job failed") },
        );

        if let Some((kind, title, detail)) = auto_esc {
            if let Ok(esc) = self.raise_escalation(
                mission_id,
                bot_id,
                kind,
                &title,
                &detail,
                Some("Resolve the gate (sign in, grant permission, or adjust scope) and resume Auto-Pilot.".to_string()),
            ) {
                return MissionSettlementEffect::EscalationRaised(esc);
            }
        }
        if let Some(done) = completed_mission {
            return MissionSettlementEffect::MissionCompleted(Box::new(done));
        }
        if should_queue_arbiter_closing {
            if let Some(job) = self.enqueue_arbiter_closing_gate(mission_id) {
                return MissionSettlementEffect::ArbiterClosingGateQueued(job.id);
            }
        }
        if should_queue_closeout {
            let bb = self.blackboard.snapshot();
            let drift_note = if bb.code_mutations_since_doc_sync > 0 {
                format!(
                    "Doc-drift warning: {} code edits pending doc sync ({}).",
                    bb.code_mutations_since_doc_sync,
                    bb.dirty_code_paths.join(", ")
                )
            } else {
                "Docs are synchronized.".to_string()
            };
            let closeout_exec_note = self.build_closeout_executive_note(mission_id);
            let payload = BotJobPayload {
                bot_id: DEFAULT_CEO_BOT_ID.to_string(),
                title: format!("MAJO Executive Closeout ({mission_id})"),
                prompt: format!(
                    "[MAJO EXECUTIVE CLOSEOUT for Mission `{mission_id}`]\nAll delegated jobs have completed. {drift_note}\n{closeout_exec_note}\nDeliver a concise executive summary of outcomes, mandate evaluation, contracts, and verification status for the user."
                ),
                thread_id: format!("bot:{DEFAULT_CEO_BOT_ID}"),
                requires_gui: false,
                workspace_path: None,
                tags: vec!["autopilot".to_string(), "ceo-closeout".to_string(), mission_id.to_string()],
                routine_id: None,
                repeat_interval_ms: None,
                handed_off_from_bot_id: Some(DEFAULT_PM_BOT_ID.to_string()),
                mission_id: Some(mission_id.to_string()),
                delegation_depth: 0,
                is_ceo_closeout: true,
                ..Default::default()
            };
            let idemp = format!("mission:{mission_id}:ceo-closeout");
            if let Ok(job) = self.dispatcher.enqueue_bot_job(payload, 10, 0, 2, Some(idemp)) {
                let mut st = lock_unpoison(&self.state);
                if let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) {
                    m.active_job_ids.push(job.id.clone());
                    m.total_jobs_enqueued = m.total_jobs_enqueued.saturating_add(1);
                    let _ = self.store.save_snapshot(&st);
                }
                return MissionSettlementEffect::CeoCloseoutQueued(job.id);
            }
        }
        MissionSettlementEffect::None
    }

    /// Checks whether a job belonging to `mission_id` may execute right now (`G29`).
    pub fn check_mission_run_gate(&self, mission_id: Option<&str>) -> MissionRunGate {
        let Some(mid) = mission_id else {
            return MissionRunGate::Proceed;
        };
        let st = lock_unpoison(&self.state);
        match st.missions.iter().find(|m| m.id == mid).map(|m| m.status) {
            Some(AutopilotMissionStatus::Paused | AutopilotMissionStatus::AwaitingUserGate) => {
                MissionRunGate::PauseRelease
            }
            Some(AutopilotMissionStatus::Aborted) => MissionRunGate::AbortCancel,
            _ => MissionRunGate::Proceed,
        }
    }

    /// Transitions a mission's status (`Paused`, `Running`, `Aborted`).
    /// - On `Aborted`: immediately cancels all active & queued jobs and clears parked jobs (`G29`).
    /// - On `Running`: resets `closeout_enqueued` and unparks durably parked jobs (`G35`, `G37`).
    pub fn set_mission_status(
        &self,
        mission_id: &str,
        status: AutopilotMissionStatus,
    ) -> Result<AutopilotMission, String> {
        let (out, jobs_to_cancel) = {
            let mut st = lock_unpoison(&self.state);
            let Some(m) = st.missions.iter_mut().find(|m| m.id == mission_id) else {
                return Err(format!("Unknown mission '{mission_id}'"));
            };
            m.status = status;
            if status == AutopilotMissionStatus::Running {
                m.closeout_enqueued = false;
            }
            m.updated_at_ms = now_ms();
            let cancel_list = if status == AutopilotMissionStatus::Aborted {
                m.parked_jobs.clear();
                std::mem::take(&mut m.active_job_ids)
            } else {
                Vec::new()
            };
            let out = m.clone();
            st.epoch = st.epoch.saturating_add(1);
            self.store.save_snapshot(&st)?;
            (out, cancel_list)
        };
        for jid in jobs_to_cancel {
            let _ = self.dispatcher.cancel_job(&jid);
        }
        if status == AutopilotMissionStatus::Running {
            let _ = self.reconcile_executive_state();
            let _ = self.unpark_mission_jobs(mission_id);
        }
        Ok(out)
    }

    /// Returns `true` when routine internal team chatter during an active self-driving mission
    /// should stay silent on the user's CEO notification channel (`G23`).
    pub fn should_suppress_user_notification(
        &self,
        mission_id: Option<&str>,
        is_ceo_closeout: bool,
    ) -> bool {
        let Some(mid) = mission_id else {
            return false;
        };
        if is_ceo_closeout {
            return false;
        }
        let st = lock_unpoison(&self.state);
        st.missions
            .iter()
            .find(|m| m.id == mid)
            .is_some_and(|m| m.status == AutopilotMissionStatus::Running)
    }

    fn build_closeout_executive_note(&self, mission_id: &str) -> String {
        let st = lock_unpoison(&self.state);
        let Some(m) = st.missions.iter().find(|m| m.id == mission_id) else {
            return String::new();
        };
        if !m.executive_state.enforcement_active {
            return String::new();
        }
        let Some(mid_ref) = m.executive_state.active_mandate_id.as_deref() else {
            return "MANDATORY: Governed mission has no active Mandate; escalate or issue mandate before closing.".to_string();
        };
        let md = m.executive_state.active_mandate_digest.as_deref().unwrap_or("-");
        format!(
            "MANDATORY: Before concluding, evaluate EVERY mandatory criterion with evidenceRef via `bot_coordinate(action=\"submit_executive_assessment\", missionId=\"{mission_id}\", mandateId=\"{mid_ref}\", mandateDigest=\"{md}\", disposition=\"close\"|\"remediate\"|\"amend_direction\", criterionEvaluations=[...], summary=...)`."
        )
    }
}
