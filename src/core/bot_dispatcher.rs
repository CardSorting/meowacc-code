// [LAYER: CORE]
//! Shared-Computer Multi-Bot Job Dispatcher (`BotJobDispatcher` / `IBotJobDispatcher`) enforcing:
//! - `G4`: Per-bot headless queues (`bot.<id>.headless`) for fair `claim_fair` + dedicated `computer.gui` queue
//! - `G5`: Lock-First, Claim-Second `computer:gui` acquisition + live fencing token verification
//! - `G7`: Bounded `in_review_jobs` (`MAX = 128`) + continuous approval-wait lease renewal + voluntary GUI release
//! - `G9`: Monotonic Kanban revision counter + single-pass projection
//! - `G10`: Routine coalesced next-tick scheduling + consecutive-failure circuit breaker

use crate::core::adaptive_concurrency::AdaptiveConcurrencyGovernor;
use crate::core::bot_dag_wavefront::{
    compute_job_coalesce_fingerprint, find_coalesceable_live_job, JobDagWavefrontContext,
    WavefrontAdmission,
};
use crate::core::bot_kanban::{build_kanban_snapshot, KanbanSnapshotQuery};
use crate::core::equilibrium_controller::EquilibriumController;
use crate::core::orchestration_governor::OrchestrationGovernor;
use crate::core::tenant_stream_guard::TenantStreamGuard;
use crate::domain::interfaces::{IActionEventJournal, IBotJobDispatcher, IBotRosterStore, IJobQueue};
use crate::domain::types::bot_kanban_types::{
    BotKanbanColumn, BotKanbanSnapshot, PendingJobReviewMeta,
};
use crate::domain::types::bot_types::{
    bot_headless_queue_name, BotJobPayload, BotRoutineSpec, BOT_GUI_LOCK_RESOURCE,
    BOT_GUI_QUEUE_NAME,
};
use crate::domain::types::journal_types::ActionEventRecord;
use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::queue_lock_types::QueueResourceLock;
use crate::domain::types::queue_ops_types::QueueClaimedJob;
use crate::domain::types::queue_types::{QueueJobOptions, QueueJobState};
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::json;
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const MAX_IN_REVIEW_JOBS: usize = 128;
pub const DEFAULT_GUI_LEASE_MS: u64 = 120_000;

/// Claimed GUI job coupled with its live `computer:gui` fenced resource lock (`G5`).
#[derive(Debug, Clone)]
pub struct ClaimedGuiSlot {
    pub lock: QueueResourceLock,
    pub fencing_epoch: u64,
    pub job: QueueClaimedJob,
}

/// Core orchestrator mediating multi-bot fair job dispatch, shared Mac lock arbitration,
/// Human Override preemption, routine rescheduling, and Kanban projections.
pub struct BotJobDispatcher {
    queue: Arc<dyn IJobQueue>,
    roster: Arc<dyn IBotRosterStore>,
    journal: Arc<dyn IActionEventJournal>,
    revision: AtomicU64,
    fencing_epoch: AtomicU64,
    human_override: AtomicBool,
    in_review: Mutex<HashMap<String, PendingJobReviewMeta>>,
    active_cancels: Mutex<HashMap<String, CancellationToken>>,
    jobs_coalesced_saved: AtomicU64,
    dag_dependency_deferrals: AtomicU64,
    dag_conflict_deferrals: AtomicU64,
    last_emitted_revision: AtomicU64,
    last_emitted_blackboard_epoch: AtomicU64,
    governor: Arc<OrchestrationGovernor>,
    stream_guard: Arc<TenantStreamGuard>,
    headless_concurrency: Mutex<Arc<AdaptiveConcurrencyGovernor>>,
    work_coordinator: Mutex<Option<Arc<crate::core::work_dag_coordinator::WorkDagCoordinator>>>,
}

impl BotJobDispatcher {
    pub fn new(
        queue: Arc<dyn IJobQueue>,
        roster: Arc<dyn IBotRosterStore>,
        journal: Arc<dyn IActionEventJournal>,
    ) -> Self {
        Self::with_stream_store(queue, roster, journal, None)
    }

    pub fn with_stream_store(
        queue: Arc<dyn IJobQueue>,
        roster: Arc<dyn IBotRosterStore>,
        journal: Arc<dyn IActionEventJournal>,
        stream_store: Option<Arc<dyn crate::domain::interfaces::ITenantStreamStore>>,
    ) -> Self {
        let _ = queue.create_queue(BOT_GUI_QUEUE_NAME, false);
        for bot in roster.list_bots() {
            let _ = queue.create_queue(&bot_headless_queue_name(&bot.id), bot.paused);
        }
        Self {
            queue,
            roster,
            journal,
            revision: AtomicU64::new(1),
            fencing_epoch: AtomicU64::new(1),
            human_override: AtomicBool::new(false),
            in_review: Mutex::new(HashMap::new()),
            active_cancels: Mutex::new(HashMap::new()),
            jobs_coalesced_saved: AtomicU64::new(0),
            dag_dependency_deferrals: AtomicU64::new(0),
            dag_conflict_deferrals: AtomicU64::new(0),
            last_emitted_revision: AtomicU64::new(0),
            last_emitted_blackboard_epoch: AtomicU64::new(0),
            governor: Arc::new(OrchestrationGovernor::default()),
            stream_guard: Arc::new(TenantStreamGuard::with_store(stream_store)),
            headless_concurrency: Mutex::new(Arc::new(AdaptiveConcurrencyGovernor::adaptive(
                "studio-headless-bots",
                1,
                4,
                8,
                None,
            ))),
            work_coordinator: Mutex::new(None),
        }
    }

    pub fn attach_equilibrium_and_work_coordinator(
        &self,
        eq: Arc<EquilibriumController>,
        plane: Arc<crate::core::work_dag_coordinator::WorkDagCoordinator>,
    ) {
        *lock_unpoison(&self.headless_concurrency) = Arc::new(
            AdaptiveConcurrencyGovernor::adaptive("studio-headless-bots", 1, 4, 8, Some(eq)),
        );
        *lock_unpoison(&self.work_coordinator) = Some(plane);
    }

    pub fn work_coordinator(
        &self,
    ) -> Option<Arc<crate::core::work_dag_coordinator::WorkDagCoordinator>> {
        lock_unpoison(&self.work_coordinator).clone()
    }

    pub fn headless_concurrency(&self) -> Arc<AdaptiveConcurrencyGovernor> {
        Arc::clone(&lock_unpoison(&self.headless_concurrency))
    }

    pub fn governor(&self) -> &Arc<OrchestrationGovernor> {
        &self.governor
    }

    pub fn stream_guard(&self) -> &Arc<TenantStreamGuard> {
        &self.stream_guard
    }

    /// Returns count of currently live (`Waiting` | `Delayed` | `Active`) queue jobs for saturation checks.
    pub fn live_jobs_count(&self) -> usize {
        self.queue
            .overview()
            .queues
            .into_iter()
            .map(|q| q.counts.waiting + q.counts.delayed + q.counts.active)
            .sum()
    }

    /// Monotonic per-engine event-storm gate: returns `true` only if `rev` is strictly newer
    /// than the last broadcast Kanban revision (zero duplicate broadcasts, zero global state).
    pub fn should_emit_kanban_revision(&self, rev: u64) -> bool {
        self.last_emitted_revision
            .fetch_max(rev, Ordering::AcqRel)
            < rev
    }

    /// Monotonic per-engine event-storm gate for `blackboard.changed` epochs.
    pub fn should_emit_blackboard_epoch(&self, epoch: u64) -> bool {
        self.last_emitted_blackboard_epoch
            .fetch_max(epoch, Ordering::AcqRel)
            < epoch
    }

    /// Returns `(jobs_coalesced_saved, dag_dependency_deferrals, dag_conflict_deferrals)` (`G159`).
    pub fn coalescing_stats(&self) -> (u64, u64, u64) {
        (
            self.jobs_coalesced_saved.load(Ordering::Relaxed),
            self.dag_dependency_deferrals.load(Ordering::Relaxed),
            self.dag_conflict_deferrals.load(Ordering::Relaxed),
        )
    }

    pub fn queue(&self) -> &Arc<dyn IJobQueue> {
        &self.queue
    }

    pub fn roster(&self) -> &Arc<dyn IBotRosterStore> {
        &self.roster
    }

    pub fn current_revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }

    pub fn current_fencing_epoch(&self) -> u64 {
        self.fencing_epoch.load(Ordering::SeqCst)
    }

    pub fn is_human_override_active(&self) -> bool {
        self.human_override.load(Ordering::SeqCst)
    }

    fn bump_revision(&self) -> u64 {
        self.revision.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn record_audit(&self, action: &str, details: serde_json::Value, durable: bool) {
        let seq = self.journal.highest_seq().saturating_add(1);
        let rec = ActionEventRecord {
            stream_id: "bot-studio".to_string(),
            seq,
            at_ms: now_ms(),
            category: "bot_dispatcher".to_string(),
            action: action.to_string(),
            payload: details,
        };
        let _ = if durable {
            self.journal.append_event(rec)
        } else {
            self.journal.append_event_async(rec)
        };
    }

    /// Registers a cancellation token for an active bot job so manual Kanban cancellation or
    /// Human Override cancels it immediately.
    pub fn register_active_cancel(&self, job_id: &str, token: CancellationToken) {
        let mut map = lock_unpoison(&self.active_cancels);
        if map.len() >= 256 {
            map.retain(|_, tok| !tok.is_cancelled());
        }
        map.insert(job_id.to_string(), token);
    }

    pub fn clear_active_cancel(&self, job_id: &str) {
        lock_unpoison(&self.active_cancels).remove(job_id);
    }

    /// Immediately cancels an active or queued job (triggering its live `CancellationToken` if
    /// running and transitioning the `BroccoliJobQueue` record to `Cancelled`) (`G29`).
    pub fn cancel_job(&self, job_id: &str) -> bool {
        let mut cancelled = false;
        if self.governor.terminate_live_run(job_id) {
            cancelled = true;
        }
        if let Some(tok) = lock_unpoison(&self.active_cancels).remove(job_id) {
            tok.cancel();
            cancelled = true;
        }
        self.exit_review(job_id);
        if self.queue.cancel(job_id).unwrap_or(false) {
            cancelled = true;
        }
        if cancelled {
            self.bump_revision();
        }
        cancelled
    }

    /// Marks an active job as waiting in Kanban `Review` for human approval (`G7`).
    pub fn enter_review(&self, meta: PendingJobReviewMeta) {
        let mut rev = lock_unpoison(&self.in_review);
        if !rev.contains_key(&meta.job_id) && rev.len() >= MAX_IN_REVIEW_JOBS {
            if let Some(oldest_key) = rev
                .values()
                .min_by_key(|m| m.entered_review_at_ms)
                .map(|m| m.job_id.clone())
            {
                rev.remove(&oldest_key);
            }
        }
        let job_id = meta.job_id.clone();
        let approval_id = meta.approval_id.clone();
        rev.insert(job_id.clone(), meta);
        drop(rev);
        self.bump_revision();
        self.record_audit(
            "job_entered_review",
            json!({ "jobId": job_id, "approvalId": approval_id }),
            false,
        );
    }

    /// Clears a job's `Review` marker once approved, denied, or cancelled.
    pub fn exit_review(&self, job_id: &str) -> Option<PendingJobReviewMeta> {
        let removed = lock_unpoison(&self.in_review).remove(job_id);
        if removed.is_some() {
            self.bump_revision();
        }
        removed
    }

    pub fn pending_review_for(&self, job_id: &str) -> Option<PendingJobReviewMeta> {
        lock_unpoison(&self.in_review).get(job_id).cloned()
    }

    /// Prunes stale `in_review` Kanban markers whose backing queue job is missing or no longer
    /// `Active`, preventing ghost `Review` cards (`G149`).
    pub fn prune_stale_reviews(&self) -> usize {
        let mut rev = lock_unpoison(&self.in_review);
        let before = rev.len();
        rev.retain(|job_id, _| {
            self.queue
                .get_job(job_id)
                .is_some_and(|j| j.state == QueueJobState::Active)
        });
        let removed = before.saturating_sub(rev.len());
        drop(rev);
        if removed > 0 {
            self.bump_revision();
            self.record_audit(
                "stale_reviews_pruned",
                json!({ "pruned": removed }),
                false,
            );
        }
        removed
    }

    pub fn active_review_count(&self) -> usize {
        lock_unpoison(&self.in_review).len()
    }

    /// Lock-First, Claim-Second GUI slot acquisition (`G5`):
    /// 1. Refuses immediately when Human Override is active.
    /// 2. Acquires `computer:gui` lock BEFORE claiming from `computer.gui` (0 wasted retries!).
    /// 3. Releases the lock immediately if no GUI job is ready.
    pub fn try_claim_gui_slot(
        &self,
        worker_id: &str,
        lease_ms: u64,
    ) -> Result<Option<ClaimedGuiSlot>, String> {
        if self.human_override.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let _ = self.queue.promote_due(Some(BOT_GUI_QUEUE_NAME));
        let _ = self.queue.recover_expired(Some(BOT_GUI_QUEUE_NAME), 32);
        let Some(lock) = self
            .queue
            .acquire_lock(BOT_GUI_LOCK_RESOURCE, worker_id, lease_ms)?
        else {
            return Ok(None);
        };
        let mut claimed = self
            .queue
            .claim_ready(BOT_GUI_QUEUE_NAME, worker_id, 1, lease_ms)?;
        let Some(job) = claimed.pop() else {
            let _ = self
                .queue
                .release_lock(BOT_GUI_LOCK_RESOURCE, &lock.owner, &lock.token);
            return Ok(None);
        };
        let epoch = self.fencing_epoch.fetch_add(1, Ordering::SeqCst) + 1;
        self.bump_revision();
        self.record_audit(
            "gui_slot_claimed",
            json!({ "jobId": job.job.id, "owner": lock.owner, "epoch": epoch }),
            true,
        );
        Ok(Some(ClaimedGuiSlot {
            lock,
            fencing_epoch: epoch,
            job,
        }))
    }

    /// Fairly claims ready headless bot jobs across all non-paused `bot.<id>.headless` queues (`G4`).
    pub fn claim_fair_headless(
        &self,
        worker_id: &str,
        limit: usize,
        lease_ms: u64,
    ) -> Result<Vec<QueueClaimedJob>, String> {
        self.claim_fair_headless_dag_aware(worker_id, limit, lease_ms, &BTreeSet::new())
    }

    /// Cross-Bot MEOW Job-DAG Wavefront claimer (`G155`, `G156`):
    /// skips queues whose head job is blocked on upstream `depends_on_job_ids`, overlaps an
    /// active sibling bot's `owned_files` or file lock, or belongs to a `TITAN-FIREWALL`-frozen bot.
    pub fn claim_fair_headless_dag_aware(
        &self,
        worker_id: &str,
        limit: usize,
        lease_ms: u64,
        frozen_bots: &BTreeSet<String>,
    ) -> Result<Vec<QueueClaimedJob>, String> {
        let _ = self.queue.promote_due(None);
        let _ = self.queue.recover_expired(None, 32);
        let ov = self.queue.overview();
        let headless_queues: Vec<String> = ov
            .queues
            .into_iter()
            .filter(|q| !q.paused && q.name.starts_with("bot.") && q.name.ends_with(".headless"))
            .map(|q| q.name)
            .collect();
        if headless_queues.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let mut effective_frozen = frozen_bots.clone();
        for b in self.governor.tripped_bots() {
            effective_frozen.insert(b);
        }
        let mut wavefront = JobDagWavefrontContext::build(self.queue.as_ref());
        let mut out = Vec::with_capacity(limit.min(32));
        let start_cursor = (self.revision.load(Ordering::Relaxed) as usize) % headless_queues.len();
        let mut skipped_or_empty = 0usize;
        let mut idx = start_cursor;
        while out.len() < limit && skipped_or_empty < headless_queues.len() {
            let qname = &headless_queues[idx];
            idx = (idx + 1) % headless_queues.len();
            let target_offset = match wavefront.find_admissible_in_queue(qname, &effective_frozen, 16) {
                Ok(Some(off)) => off,
                Ok(None) => {
                    skipped_or_empty += 1;
                    continue;
                }
                Err(WavefrontAdmission::DeferUpstreamDependency) => {
                    self.dag_dependency_deferrals.fetch_add(1, Ordering::Relaxed);
                    skipped_or_empty += 1;
                    continue;
                }
                Err(WavefrontAdmission::DeferFileConflict) => {
                    self.dag_conflict_deferrals.fetch_add(1, Ordering::Relaxed);
                    skipped_or_empty += 1;
                    continue;
                }
                Err(WavefrontAdmission::DeferFrozenBot) | Err(WavefrontAdmission::Admit) => {
                    skipped_or_empty += 1;
                    continue;
                }
            };
            let batch_need = target_offset + 1;
            let mut claimed_batch = self.queue.claim_ready(qname, worker_id, batch_need, lease_ms)?;
            if claimed_batch.len() == batch_need {
                let chosen = claimed_batch.pop().expect("non-empty batch");
                if !claimed_batch.is_empty() {
                    let deferred: Vec<(String, String)> = claimed_batch
                        .into_iter()
                        .map(|c| (c.job.id, c.token))
                        .collect();
                    let _ = self.queue.release_claims(&deferred, true);
                }
                wavefront.record_claimed_at(qname, target_offset);
                out.push(chosen);
                skipped_or_empty = 0;
            } else {
                if !claimed_batch.is_empty() {
                    let rollback: Vec<(String, String)> = claimed_batch
                        .into_iter()
                        .map(|c| (c.job.id, c.token))
                        .collect();
                    let _ = self.queue.release_claims(&rollback, true);
                }
                skipped_or_empty += 1;
            }
        }
        if !out.is_empty() {
            self.bump_revision();
        }
        Ok(out)
    }

    /// Schedules a recurring routine with coalesced next-tick semantics (`next = now + interval`,
    /// never catch-up storming after sleep) and deterministic `idempotency_key` (`G10`).
    pub fn schedule_routine_next_tick(
        &self,
        routine: &BotRoutineSpec,
        immediate: bool,
    ) -> Result<Option<QueueJobRecord>, String> {
        if routine.paused {
            return Ok(None);
        }
        let delay_ms = if immediate { 0 } else { routine.interval_ms.max(5_000) };
        let idemp = format!("routine:{}:{}", routine.id, routine.run_sequence);
        let payload = BotJobPayload {
            bot_id: routine.bot_id.clone(),
            title: routine.title.clone(),
            prompt: routine.prompt.clone(),
            thread_id: format!("bot:{}", routine.bot_id),
            requires_gui: routine.requires_gui,
            workspace_path: self
                .roster
                .get_bot(&routine.bot_id)
                .and_then(|b| b.workspace_path),
            tags: vec!["routine".to_string()],
            routine_id: Some(routine.id.clone()),
            repeat_interval_ms: Some(routine.interval_ms),
            handed_off_from_bot_id: None,
            mission_id: None,
            delegation_depth: 0,
            is_ceo_closeout: false,
            ..Default::default()
        };
        let rec = self.enqueue_bot_job(payload, 0, delay_ms, 2, Some(idemp))?;
        Ok(Some(rec))
    }

    /// Settles a routine execution, updates circuit-breaker failure counts, and schedules the next
    /// coalesced tick unless tripped (`consecutive_failures >= max_consecutive_failures`) (`G10`).
    pub fn settle_routine_run(
        &self,
        bot_id: &str,
        routine_id: &str,
        succeeded: bool,
        error: Option<String>,
    ) -> Result<Option<BotRoutineSpec>, String> {
        let now = now_ms();
        let current = self
            .roster
            .get_bot(bot_id)
            .and_then(|b| b.routines.into_iter().find(|r| r.id == routine_id));
        let next_at = current
            .as_ref()
            .map(|r| now.saturating_add(r.interval_ms.max(5_000)));
        let updated = self
            .roster
            .record_routine_outcome(bot_id, routine_id, succeeded, next_at, error.clone())?;
        if let Some(ref r) = updated {
            let (containment_halted, containment) =
                crate::core::firebreak_governor_bridge::evaluate_routine_containment(
                    &self.governor,
                    bot_id,
                    r,
                    succeeded,
                    error.as_deref(),
                    now,
                );
            if !r.paused && !containment_halted {
                let _ = self.schedule_routine_next_tick(r, false);
            } else {
                self.record_audit(
                    if containment_halted { "routine_epistemic_containment_tripped" } else { "routine_circuit_breaker_tripped" },
                    json!({ "botId": bot_id, "routineId": routine_id, "consecutiveFailures": r.consecutive_failures, "containmentCategory": containment.category, "probableCause": containment.probable_cause }),
                    true,
                );
            }
            self.bump_revision();
        }
        Ok(updated)
    }
}

impl IBotJobDispatcher for BotJobDispatcher {
    fn enqueue_bot_job(
        &self,
        mut payload: BotJobPayload,
        priority: i32,
        delay_ms: u64,
        max_attempts: u32,
        idempotency_key: Option<String>,
    ) -> Result<QueueJobRecord, String> {
        let queue_name = if payload.requires_gui {
            BOT_GUI_QUEUE_NAME.to_string()
        } else {
            bot_headless_queue_name(&payload.bot_id)
        };
        // G167: Universal single-choke-point Anti-Tribunal enforcement across ALL enqueue paths
        // (handoff_job, pm_handoff, bots.enqueueJob, routines) — zero bypass vectors!
        if let Some(reason) =
            crate::plumbing::orchestration_governor_rules::detect_tribunal_or_direct_chat_violation(
                &payload.prompt,
            )
            .or_else(|| {
                crate::plumbing::orchestration_governor_rules::detect_tribunal_or_direct_chat_violation(
                    &payload.title,
                )
            })
        {
            return Err(format!("GOVERNOR_TRIBUNAL_CHAT_BLOCKED: {reason}"));
        }
        let _ = self.queue.create_queue(&queue_name, false);

        // G154 + Settlement Deduplication Bridge: coalesce against live OR already-settled
        // identical mission jobs so multiple bots/sessions never execute duplicate or triple work.
        if payload.routine_id.is_none() && !payload.is_ceo_closeout {
            let fp = payload
                .coalesce_fingerprint
                .clone()
                .unwrap_or_else(|| compute_job_coalesce_fingerprint(&payload));
            payload.coalesce_fingerprint = Some(fp.clone());
            let dup = if idempotency_key.is_none() {
                crate::core::session_settlement_bridge::find_settled_or_live_duplicate(
                    self.queue.as_ref(),
                    &queue_name,
                    &payload,
                    &fp,
                )
            } else {
                find_coalesceable_live_job(self.queue.as_ref(), &queue_name, &fp)
            };
            if let Some(existing) = dup {
                self.jobs_coalesced_saved.fetch_add(1, Ordering::Relaxed);
                self.record_audit(
                    "bot_job_coalesced",
                    json!({
                        "existingJobId": existing.id,
                        "botId": payload.bot_id,
                        "fingerprint": fp
                    }),
                    false,
                );
                return Ok(existing);
            }
        }

        let opts = QueueJobOptions {
            priority,
            delay_ms,
            attempts: max_attempts.clamp(1, 10),
            idempotency_key,
            group_key: Some(format!("bot:{}", payload.bot_id)),
            ..Default::default()
        };
        let data = serde_json::to_value(&payload)
            .map_err(|e| format!("BOT_JOB_SERIALIZE_FAILED: {e}"))?;
        let job = self.queue.add(&queue_name, data, opts)?;
        self.bump_revision();
        self.record_audit(
            "bot_job_enqueued",
            json!({
                "jobId": job.id,
                "botId": payload.bot_id,
                "queue": queue_name,
                "requiresGui": payload.requires_gui
            }),
            false,
        );
        Ok(job)
    }

    fn kanban_snapshot(
        &self,
        bot_filter: Option<&str>,
        offset: usize,
        limit: usize,
        human_override_active: bool,
    ) -> BotKanbanSnapshot {
        let rev_map = lock_unpoison(&self.in_review);
        let ov_active = human_override_active || self.human_override.load(Ordering::SeqCst);
        build_kanban_snapshot(
            self.queue.as_ref(),
            self.roster.as_ref(),
            &rev_map,
            KanbanSnapshotQuery {
                revision: self.current_revision(),
                bot_filter,
                offset,
                limit,
                human_override_active: ov_active,
            },
        )
    }

    fn move_kanban_card(&self, job_id: &str, target: BotKanbanColumn) -> Result<bool, String> {
        let Some(job) = self.queue.get_job(job_id) else {
            return Ok(false);
        };
        let changed = match target {
            BotKanbanColumn::Backlog => {
                self.exit_review(job_id);
                match job.state {
                    QueueJobState::Failed | QueueJobState::Cancelled | QueueJobState::Completed => {
                        self.queue.retry(job_id, 0)?.0
                    }
                    QueueJobState::Delayed => self.queue.promote_due(Some(&job.queue_name))? > 0,
                    QueueJobState::Active => {
                        if let Some(tok) = lock_unpoison(&self.active_cancels).remove(job_id) {
                            tok.cancel();
                        }
                        self.queue.cancel(job_id)?;
                        self.queue.retry(job_id, 0)?.0
                    }
                    QueueJobState::Waiting => false,
                }
            }
            BotKanbanColumn::InProgress => {
                self.exit_review(job_id);
                match job.state {
                    QueueJobState::Failed | QueueJobState::Cancelled | QueueJobState::Completed => {
                        self.queue.retry(job_id, 0)?.0
                    }
                    QueueJobState::Delayed => self.queue.promote_due(Some(&job.queue_name))? > 0,
                    QueueJobState::Waiting | QueueJobState::Active => true,
                }
            }
            BotKanbanColumn::Review => {
                if job.state == QueueJobState::Active {
                    self.enter_review(PendingJobReviewMeta {
                        job_id: job.id.clone(),
                        bot_id: job
                            .group_key
                            .as_deref()
                            .and_then(|g| g.strip_prefix("bot:"))
                            .unwrap_or("general-operator")
                            .to_string(),
                        approval_id: format!("manual-review-{}", job.id),
                        summary: "Moved to Review for manual inspection".to_string(),
                        requires_gui: job.queue_name == BOT_GUI_QUEUE_NAME,
                        entered_review_at_ms: now_ms(),
                    });
                    true
                } else {
                    false
                }
            }
            BotKanbanColumn::Done => {
                self.exit_review(job_id);
                if let Some(tok) = lock_unpoison(&self.active_cancels).remove(job_id) {
                    tok.cancel();
                }
                if !job.state.is_terminal() {
                    self.queue.cancel(job_id)?
                } else {
                    false
                }
            }
        };
        if changed {
            self.bump_revision();
            self.record_audit(
                "kanban_card_moved",
                json!({ "jobId": job_id, "targetColumn": target.as_str() }),
                false,
            );
        }
        Ok(changed)
    }

    fn acquire_gui_lease(&self, owner: &str, ttl_ms: u64) -> Result<Option<QueueResourceLock>, String> {
        if self.human_override.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let res = self
            .queue
            .acquire_lock(BOT_GUI_LOCK_RESOURCE, owner, ttl_ms)?;
        if res.is_some() {
            self.fencing_epoch.fetch_add(1, Ordering::SeqCst);
            self.bump_revision();
        }
        Ok(res)
    }

    fn verify_gui_lock_token(&self, token: &str) -> bool {
        if self.human_override.load(Ordering::SeqCst) || token.trim().is_empty() {
            return false;
        }
        let now = now_ms();
        self.queue.list_locks().iter().any(|l| {
            l.resource == BOT_GUI_LOCK_RESOURCE && l.token == token && l.expires_at_ms > now
        })
    }

    fn verify_gui_lock_token_and_epoch(&self, token: &str, fencing_epoch: Option<u64>) -> bool {
        if !self.verify_gui_lock_token(token) {
            return false;
        }
        if let Some(ep) = fencing_epoch {
            if ep < self.current_fencing_epoch() {
                return false;
            }
        }
        true
    }

    fn active_gui_lock_owner(&self) -> Option<(String, u64)> {
        let now = now_ms();
        self.queue
            .list_locks()
            .into_iter()
            .find(|l| l.resource == BOT_GUI_LOCK_RESOURCE && l.expires_at_ms > now)
            .map(|l| (l.owner, self.current_fencing_epoch()))
    }

    fn human_take_over_gui(&self, reason: &str) -> Result<bool, String> {
        self.human_override.store(true, Ordering::SeqCst);
        self.fencing_epoch.fetch_add(1, Ordering::SeqCst);
        let _ = self.queue.pause(BOT_GUI_QUEUE_NAME);
        let released = self.queue.force_release_lock(BOT_GUI_LOCK_RESOURCE)?;
        self.bump_revision();
        self.record_audit(
            "human_take_over_gui",
            json!({ "reason": reason, "lockReleased": released }),
            true,
        );
        Ok(true)
    }

    fn resume_gui_lane(&self) -> Result<bool, String> {
        self.human_override.store(false, Ordering::SeqCst);
        let resumed = self.queue.resume(BOT_GUI_QUEUE_NAME)?;
        self.bump_revision();
        self.record_audit("gui_lane_resumed", json!({ "resumed": resumed }), true);
        Ok(resumed)
    }
}
