// [LAYER: INFRASTRUCTURE]
//! Maintenance, recovery, DLQ replay, retention pruning, and paginated inspection operations
//! on `QueueEngineState` for `BroccoliJobQueue`.

use crate::domain::types::queue_job_types::{
    QueueJobError, QueueJobRecord, QueueJobSummary, MAX_QUEUE_ERROR_HISTORY,
};
use crate::domain::types::queue_lock_types::{QueueIntegrityReport, QueueResourceLock};
use crate::domain::types::queue_ops_types::QueueJobQuery;
use crate::domain::types::queue_telemetry_types::{QueueOverview, QueueStateCounts, QueueSummary};
use crate::domain::types::queue_types::{QueueHealthStatus, QueueJobState, QueuePolicy};
use crate::infrastructure::broccoli_queue_state::{
    generate_fencing_token, validate_queue_name, QueueEngineState,
};
use crate::infrastructure::broccoli_queue_wal::{
    PersistedQueueSnapshot, QueueDeltaBatch, QueueDiskStore, QueueMetaRecord, QUEUE_DELTA_PREFIX,
    QUEUE_STATE_OBJECT_KEY, SCHEMA_VERSION,
};
use meow_joy::plumbing::jsonb::decode_jsonb_or_json;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::HashMap;

const MAX_PAGE_SIZE: usize = 500;
const MAX_PRUNE_BATCH: usize = 5_000;

impl QueueEngineState {
    pub(crate) fn apply_complete_locked(
        &mut self,
        id: &str,
        token: &str,
        result: Option<Value>,
        now: u64,
        policy: &QueuePolicy,
    ) -> Result<bool, String> {
        if let Some(ref val) = result {
            let encoded = serde_json::to_vec(val)
                .map_err(|e| format!("QUEUE_RESULT_SERIALIZATION_FAILED: {e}"))?;
            if encoded.len() > policy.max_job_result_bytes {
                return Ok(self.apply_fail_locked(
                    id,
                    token,
                    "ResultTooLargeError",
                    &format!(
                        "Job result ({}B) exceeded max_job_result_bytes ({}B)",
                        encoded.len(),
                        policy.max_job_result_bytes
                    ),
                    Some("QUEUE_RESULT_TOO_LARGE".to_string()),
                    now,
                    policy,
                ));
            }
        }
        let Some(mut job) = self.jobs.get(id).cloned() else {
            return Ok(false);
        };
        if job.state != QueueJobState::Active
            || job.lock_token.as_deref() != Some(token)
            || job.lease_expires_at_ms.unwrap_or(0) <= now
        {
            return Ok(false);
        }
        job.state = QueueJobState::Completed;
        job.updated_at_ms = now;
        job.finished_at_ms = Some(now);
        job.return_value = result;
        job.last_error = None;
        job.worker_id = None;
        job.lease_expires_at_ms = None;
        job.lock_token = None;
        self.write_job(job, policy.max_recent_window);
        self.total_completed = self.total_completed.saturating_add(1);
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_fail_locked(
        &mut self,
        id: &str,
        token: &str,
        error_name: &str,
        error_message: &str,
        error_code: Option<String>,
        now: u64,
        policy: &QueuePolicy,
    ) -> bool {
        let Some(mut job) = self.jobs.get(id).cloned() else {
            return false;
        };
        if job.state != QueueJobState::Active
            || job.lock_token.as_deref() != Some(token)
            || job.lease_expires_at_ms.unwrap_or(0) <= now
        {
            return false;
        }
        let shutdown_cancelled = error_code.as_deref() == Some("WORKER_SHUTDOWN_CANCELLED");
        let non_retryable = shutdown_cancelled
            || error_code.as_deref().is_some_and(|c| {
                matches!(
                    c,
                    "AUTH_REJECTED" | "INVALID_BOT_PAYLOAD" | "BOT_NOT_FOUND" | "TENANT_IDENTITY_MISMATCH"
                )
            });
        let err =
            QueueJobError::bounded(error_name, error_message, error_code, now, job.attempts_made);
        job.error_history.push(err.clone());
        if job.error_history.len() > MAX_QUEUE_ERROR_HISTORY {
            let overflow = job.error_history.len() - MAX_QUEUE_ERROR_HISTORY;
            job.error_history.drain(0..overflow);
        }
        job.last_error = Some(err);
        if shutdown_cancelled {
            job.state = QueueJobState::Cancelled;
            job.finished_at_ms = Some(now);
        } else if non_retryable || job.attempts_made >= job.max_attempts {
            job.state = QueueJobState::Failed;
            job.finished_at_ms = Some(now);
            self.total_failed = self.total_failed.saturating_add(1);
        } else {
            let delay = job
                .backoff
                .compute_delay_ms(job.attempts_made, job.sequence ^ now);
            job.state = QueueJobState::Delayed;
            job.available_at_ms = now.saturating_add(delay);
        }
        job.updated_at_ms = now;
        job.worker_id = None;
        job.lease_expires_at_ms = None;
        job.lock_token = None;
        self.write_job(job, policy.max_recent_window);
        true
    }

    pub(crate) fn recover_expired_locked(
        &mut self,
        queue_name: Option<&str>,
        limit: usize,
        now: u64,
        max_recent: usize,
    ) -> Result<usize, String> {
        if let Some(q) = queue_name {
            validate_queue_name(q)?;
        }
        let cap = limit.min(MAX_PAGE_SIZE);
        if cap == 0 {
            return Ok(0);
        }
        let targets: Vec<String> = match queue_name {
            Some(q) => vec![q.to_string()],
            None => self.queues.keys().cloned().collect(),
        };
        let mut recovered = 0usize;
        let max_inspected = (cap * 8).max(64);
        let mut inspected = 0usize;

        for q in targets {
            while recovered < cap && inspected < max_inspected {
                let expired = {
                    let Some(heap) = self.leases.get_mut(&q) else {
                        break;
                    };
                    match heap.peek() {
                        Some(Reverse(top)) if top.expires_at_ms <= now => heap.pop().map(|r| r.0),
                        _ => None,
                    }
                };
                let Some(entry) = expired else {
                    break;
                };
                inspected += 1;
                let Some(mut job) = self.jobs.get(&entry.id).cloned() else {
                    continue;
                };
                if job.state != QueueJobState::Active
                    || job.lock_token.as_deref() != Some(entry.token.as_str())
                    || job.lease_expires_at_ms != Some(entry.expires_at_ms)
                {
                    continue;
                }
                let exhausted = job.attempts_made >= job.max_attempts;
                if exhausted {
                    let err = QueueJobError::bounded(
                        "LeaseExpiredError",
                        "Worker lease expired before the job was acknowledged",
                        Some("LEASE_EXPIRED".to_string()),
                        now,
                        job.attempts_made,
                    );
                    job.error_history.push(err.clone());
                    if job.error_history.len() > MAX_QUEUE_ERROR_HISTORY {
                        let overflow = job.error_history.len() - MAX_QUEUE_ERROR_HISTORY;
                        job.error_history.drain(0..overflow);
                    }
                    job.last_error = Some(err);
                    job.state = QueueJobState::Failed;
                    job.finished_at_ms = Some(now);
                    self.total_failed = self.total_failed.saturating_add(1);
                } else {
                    let delay = job
                        .backoff
                        .compute_delay_ms(job.attempts_made, job.sequence ^ now);
                    job.state = QueueJobState::Delayed;
                    job.available_at_ms = now.saturating_add(delay);
                }
                job.updated_at_ms = now;
                job.worker_id = None;
                job.lease_expires_at_ms = None;
                job.lock_token = None;
                self.write_job(job, max_recent);
                recovered += 1;
            }
        }
        if recovered > 0 {
            self.total_leases_recovered =
                self.total_leases_recovered.saturating_add(recovered as u64);
        }
        Ok(recovered)
    }

    pub(crate) fn retry_failed_batch_locked(
        &mut self,
        queue_name: Option<&str>,
        limit: usize,
        delay_ms: u64,
        now: u64,
        max_recent: usize,
    ) -> Result<usize, String> {
        if let Some(q) = queue_name {
            validate_queue_name(q)?;
        }
        let cap = limit.min(MAX_PAGE_SIZE);
        if cap == 0 {
            return Ok(0);
        }
        let mut failed_ids: Vec<(u64, String)> = self
            .jobs
            .values()
            .filter(|j| {
                j.state == QueueJobState::Failed && queue_name.is_none_or(|q| j.queue_name == q)
            })
            .map(|j| (j.sequence, j.id.clone()))
            .collect();
        failed_ids.sort_by_key(|(seq, _)| *seq);
        let mut retried = 0usize;
        for (_, id) in failed_ids.into_iter().take(cap) {
            if let Some(mut job) = self.jobs.get(&id).cloned() {
                job.state = if delay_ms > 0 {
                    QueueJobState::Delayed
                } else {
                    QueueJobState::Waiting
                };
                job.attempts_made = 0;
                job.available_at_ms = now.saturating_add(delay_ms);
                job.updated_at_ms = now;
                job.processed_at_ms = None;
                job.finished_at_ms = None;
                job.last_error = None;
                job.return_value = None;
                job.worker_id = None;
                job.lease_expires_at_ms = None;
                job.lock_token = None;
                self.write_job(job, max_recent);
                retried += 1;
            }
        }
        if retried > 0 {
            self.total_retried = self.total_retried.saturating_add(retried as u64);
        }
        Ok(retried)
    }

    pub(crate) fn prune_locked(
        &mut self,
        retention_ms: u64,
        batch_size: usize,
        now: u64,
    ) -> usize {
        let batch = batch_size.clamp(1, MAX_PRUNE_BATCH);
        let cutoff = now.saturating_sub(retention_ms);
        let mut removed = 0usize;
        let mut inspected = 0usize;
        let max_inspected = batch.saturating_mul(4);

        while removed < batch && inspected < max_inspected {
            let next_entry = match self.terminal.peek() {
                Some(Reverse(top)) if top.finished_at_ms <= cutoff => {
                    self.terminal.pop().map(|r| r.0)
                }
                _ => None,
            };
            let Some(entry) = next_entry else {
                break;
            };
            inspected += 1;
            let Some(entry_id) = self.slot_job_id(entry.slot).map(str::to_string) else {
                continue;
            };
            let matches = self.jobs.get(&entry_id).is_some_and(|j| {
                j.state.is_terminal()
                    && j.finished_at_ms == Some(entry.finished_at_ms)
                    && entry.finished_at_ms <= cutoff
            });
            if !matches {
                continue;
            }
            if let Some(job) = self.jobs.remove(&entry_id) {
                self.release_job_slot(&job.id);
                if self.wal_enabled {
                    self.wal.record_job_delete(&job.id);
                }
                if let Some(c) = self.counts.get_mut(&job.queue_name) {
                    c.adjust(job.state, -1);
                } else {
                    self.counts
                        .entry(job.queue_name.clone())
                        .or_default()
                        .adjust(job.state, -1);
                }
                self.terminal_count = self.terminal_count.saturating_sub(1);
                removed += 1;
            }
        }
        if removed > 0 {
            self.total_pruned = self.total_pruned.saturating_add(removed as u64);
        }
        removed
    }

    pub(crate) fn list_jobs_locked(
        &self,
        query: &QueueJobQuery,
    ) -> Result<Vec<QueueJobSummary>, String> {
        if let Some(ref q) = query.queue_name {
            validate_queue_name(q)?;
        }
        let limit = query.limit.unwrap_or(50).clamp(1, MAX_PAGE_SIZE);
        let offset = query.offset.unwrap_or(0);
        let end_idx = match query.before_id.as_deref() {
            Some(bid) => match self.recent_ids.iter().rposition(|id| id == bid) {
                Some(pos) => pos,
                None => return Ok(Vec::new()),
            },
            None => self.recent_ids.len(),
        };

        let mut out = Vec::with_capacity(limit.min(64));
        let mut matched = 0usize;
        for idx in (0..end_idx).rev() {
            if out.len() >= limit {
                break;
            }
            let Some(id) = self.recent_ids.get(idx) else {
                continue;
            };
            let Some(job) = self.jobs.get(id) else {
                continue;
            };
            if let Some(ref q) = query.queue_name {
                if &job.queue_name != q {
                    continue;
                }
            }
            if let Some(ref states) = query.states {
                if !states.is_empty() && !states.contains(&job.state) {
                    continue;
                }
            }
            if matched < offset {
                matched += 1;
                continue;
            }
            matched += 1;
            out.push(job.to_summary());
        }
        Ok(out)
    }

    /// Bounded single-pass full-record scan (with `lock_token` stripped via `to_public()`) used by
    /// the Kanban board projector to eliminate N+1 `get_job()` IPC round-trips (`G9`).
    pub(crate) fn list_job_records_locked(
        &self,
        query: &QueueJobQuery,
    ) -> Result<Vec<QueueJobRecord>, String> {
        if let Some(ref q) = query.queue_name {
            validate_queue_name(q)?;
        }
        let limit = query.limit.unwrap_or(100).clamp(1, MAX_PAGE_SIZE);
        let offset = query.offset.unwrap_or(0);
        let end_idx = match query.before_id.as_deref() {
            Some(bid) => match self.recent_ids.iter().rposition(|id| id == bid) {
                Some(pos) => pos,
                None => return Ok(Vec::new()),
            },
            None => self.recent_ids.len(),
        };

        let mut out = Vec::with_capacity(limit.min(64));
        let mut matched = 0usize;
        for idx in (0..end_idx).rev() {
            if out.len() >= limit {
                break;
            }
            let Some(id) = self.recent_ids.get(idx) else {
                continue;
            };
            let Some(job) = self.jobs.get(id) else {
                continue;
            };
            if let Some(ref q) = query.queue_name {
                if &job.queue_name != q {
                    continue;
                }
            }
            if let Some(ref states) = query.states {
                if !states.is_empty() && !states.contains(&job.state) {
                    continue;
                }
            }
            if matched < offset {
                matched += 1;
                continue;
            }
            matched += 1;
            out.push(job.to_public());
        }
        Ok(out)
    }

    /// Atomically revokes a fenced resource lock regardless of owner (used by Human Override `G5`).
    pub(crate) fn force_release_lock_locked(&mut self, resource: &str) -> bool {
        if self.locks.remove(resource).is_some() {
            self.wal.record_lock_delete(resource);
            true
        } else {
            false
        }
    }

    pub(crate) fn acquire_lock_locked(
        &mut self,
        resource: &str,
        owner: &str,
        ttl_ms: u64,
        now: u64,
    ) -> Result<Option<QueueResourceLock>, String> {
        if resource.trim().is_empty() || resource.len() > 256 {
            return Err("QUEUE_LOCK_RESOURCE_INVALID: resource must be 1..=256 chars".to_string());
        }
        if owner.trim().is_empty() || owner.len() > 128 {
            return Err("QUEUE_LOCK_OWNER_INVALID: owner must be 1..=128 chars".to_string());
        }
        let ttl = ttl_ms.clamp(100, 24 * 60 * 60 * 1_000);
        if let Some(existing) = self.locks.get(resource) {
            if existing.expires_at_ms > now {
                return Ok(None);
            }
            self.locks.remove(resource);
            self.wal.record_lock_delete(resource);
        }
        let lock = QueueResourceLock {
            resource: resource.to_string(),
            owner: owner.to_string(),
            token: generate_fencing_token(),
            acquired_at_ms: now,
            expires_at_ms: now.saturating_add(ttl),
        };
        self.locks.insert(resource.to_string(), lock.clone());
        self.wal.record_lock_upsert(lock.clone());
        Ok(Some(lock))
    }

    pub(crate) fn heartbeat_lock_locked(
        &mut self,
        resource: &str,
        owner: &str,
        token: &str,
        ttl_ms: u64,
        now: u64,
    ) -> bool {
        let ttl = ttl_ms.clamp(100, 24 * 60 * 60 * 1_000);
        let Some(existing) = self.locks.get_mut(resource) else {
            return false;
        };
        if existing.owner != owner || existing.token != token || existing.expires_at_ms <= now {
            return false;
        }
        existing.expires_at_ms = now.saturating_add(ttl);
        let updated = existing.clone();
        self.wal.record_lock_upsert(updated);
        true
    }

    pub(crate) fn release_lock_locked(
        &mut self,
        resource: &str,
        owner: &str,
        token: &str,
    ) -> bool {
        let matches = self
            .locks
            .get(resource)
            .is_some_and(|l| l.owner == owner && l.token == token);
        if !matches {
            return false;
        }
        self.locks.remove(resource);
        self.wal.record_lock_delete(resource);
        true
    }

    pub(crate) fn list_locks_locked(&self, now: u64) -> Vec<QueueResourceLock> {
        self.locks
            .values()
            .filter(|l| l.expires_at_ms > now)
            .cloned()
            .collect()
    }

    /// Autonomous integrity audit & self-healing (distilled from BroccoliQ-main `IntegrityWorker.ts`).
    pub(crate) fn audit_and_heal_locked(
        &mut self,
        now: u64,
        max_recent: usize,
    ) -> Result<QueueIntegrityReport, String> {
        // 1. Reclaim expired active job leases and expired resource locks.
        let mut report = QueueIntegrityReport {
            expired_leases_reclaimed: self.recover_expired_locked(
                None,
                MAX_PAGE_SIZE,
                now,
                max_recent,
            )?,
            ..Default::default()
        };
        let expired_locks: Vec<String> = self
            .locks
            .iter()
            .filter(|(_, l)| l.expires_at_ms <= now)
            .map(|(k, _)| k.clone())
            .collect();
        for res in expired_locks {
            self.locks.remove(&res);
            self.wal.record_lock_delete(&res);
            report.expired_locks_reclaimed += 1;
        }

        // 2. Repair orphaned queues & verify exact per-queue QueueStateCounts.
        let mut recomputed: HashMap<String, QueueStateCounts> = HashMap::new();
        for qname in self.queues.keys() {
            recomputed.insert(qname.clone(), QueueStateCounts::default());
        }
        let mut orphan_queues: Vec<(String, u64)> = Vec::new();
        let mut actual_terminal = 0usize;
        for job in self.jobs.values() {
            report.jobs_checked += 1;
            if !self.queues.contains_key(&job.queue_name) {
                orphan_queues.push((job.queue_name.clone(), job.created_at_ms));
            }
            recomputed
                .entry(job.queue_name.clone())
                .or_default()
                .adjust(job.state, 1);
            if job.state.is_terminal() {
                actual_terminal += 1;
            }
        }
        for (qname, created) in orphan_queues {
            if let std::collections::btree_map::Entry::Vacant(e) = self.queues.entry(qname) {
                let rec = QueueMetaRecord {
                    name: e.key().clone(),
                    paused: false,
                    created_at_ms: created,
                    updated_at_ms: now,
                };
                e.insert(rec.clone());
                self.wal.record_queue(rec);
                report.orphaned_queues_repaired += 1;
            }
        }
        for (qname, expected) in recomputed {
            let current = self.counts.get(&qname).copied().unwrap_or_default();
            if current != expected {
                self.counts.insert(qname, expected);
                report.count_drifts_repaired += 1;
            }
        }
        self.terminal_count = actual_terminal;
        report.queues_checked = self.queues.len();

        // 3. Compact fragmented heaps when stale ratio exceeds 30% above 100 entries.
        let before_compactions = self.heap_compactions;
        let qnames: Vec<String> = self.queues.keys().cloned().collect();
        for q in &qnames {
            self.maybe_compact_queue_heaps(q);
            self.maybe_compact_lease_heap(q);
        }
        self.maybe_compact_terminal_heap();
        report.heaps_compacted = self.heap_compactions.saturating_sub(before_compactions) as usize;
        report.healthy = self.last_persistence_failure_at_ms.is_none();
        Ok(report)
    }

    pub(crate) fn overview_locked(
        &mut self,
        policy: &QueuePolicy,
        started_at_ms: u64,
        now: u64,
    ) -> QueueOverview {
        let mut totals = QueueStateCounts::default();
        let mut queues = Vec::with_capacity(self.queues.len());
        for rec in self.queues.values() {
            let counts = self.counts.get(&rec.name).copied().unwrap_or_default();
            totals.add_assign(&counts);
            queues.push(QueueSummary {
                name: rec.name.clone(),
                paused: rec.paused,
                created_at_ms: rec.created_at_ms,
                counts,
            });
        }
        let status = if self.last_persistence_failure_at_ms.is_some() {
            QueueHealthStatus::Degraded
        } else {
            QueueHealthStatus::Healthy
        };
        let active_locks = self.locks.values().filter(|l| l.expires_at_ms > now).count();
        QueueOverview {
            namespace: policy.namespace.clone(),
            status,
            started_at_ms,
            last_persistence_failure_at_ms: self.last_persistence_failure_at_ms,
            queues,
            totals,
            total_enqueued: self.total_enqueued,
            total_completed: self.total_completed,
            total_failed: self.total_failed,
            total_retried: self.total_retried,
            total_leases_recovered: self.total_leases_recovered,
            total_pruned: self.total_pruned,
            heap_compactions: self.heap_compactions,
            aging_promotions: self.aging_promotions,
            ewma_claim_us: self.ewma_claim_us,
            enqueue_latency: self.enqueue_latency.snapshot_percentiles(),
            claim_latency: self.claim_latency.snapshot_percentiles(),
            active_locks,
            wal_pending_ops: self.wal.pending_ops(),
            wal_checkpoints: self.wal.checkpoints_total,
            coalesced_writes: self.wal.coalesced_writes,
        }
    }
}

/// Replays `broccoli_queue/state.jsonb` followed by all sorted `broccoli_queue/delta_*.jsonb`
/// frames, recovering exact post-crash state and advancing `next_delta_seq`.
pub(crate) fn replay_persisted_queue_state(
    storage: &QueueDiskStore,
    max_recent: usize,
) -> (QueueEngineState, u64) {
    let mut state = QueueEngineState::new();
    if let Ok(Some(bytes)) = storage.get_object(QUEUE_STATE_OBJECT_KEY) {
        if let Ok(snap) = decode_jsonb_or_json::<PersistedQueueSnapshot>(&bytes) {
            if snap.schema_version == SCHEMA_VERSION {
                state = QueueEngineState::rebuild_from_snapshot(snap, max_recent);
            }
        }
    }
    let mut delta_keys = storage.list_objects(QUEUE_DELTA_PREFIX);
    delta_keys.sort();
    let mut max_delta_seq = 0u64;
    for key in delta_keys {
        let Ok(Some(bytes)) = storage.get_object(&key) else {
            continue;
        };
        let Ok(delta) = decode_jsonb_or_json::<QueueDeltaBatch>(&bytes) else {
            continue;
        };
        max_delta_seq = max_delta_seq.max(delta.delta_seq);
        state.sequence = state.sequence.max(delta.max_job_sequence);
        for (name, rec) in delta.upsert_queues {
            state.counts.entry(name.clone()).or_default();
            state.queues.insert(name, rec);
        }
        for id in delta.delete_jobs {
            if let Some(removed) = state.jobs.remove(&id) {
                state
                    .counts
                    .entry(removed.queue_name.clone())
                    .or_default()
                    .adjust(removed.state, -1);
                if removed.state.is_terminal() {
                    state.terminal_count = state.terminal_count.saturating_sub(1);
                }
            }
            state.recent_ids.retain(|r| r != &id);
        }
        let mut jobs: Vec<QueueJobRecord> = delta.upsert_jobs.into_values().collect();
        jobs.sort_by_key(|j| j.sequence);
        for job in jobs {
            state.sequence = state.sequence.max(job.sequence);
            state.ensure_queue(&job.queue_name, false, job.created_at_ms);
            state.write_job(job, max_recent);
        }
        for res in delta.delete_locks {
            state.locks.remove(&res);
        }
        for (res, lock) in delta.upsert_locks {
            state.locks.insert(res, lock);
        }
    }
    state.wal.active = Default::default();
    state.wal.coalesced_writes = 0;
    (state, max_delta_seq.saturating_add(1))
}
