// [LAYER: INFRASTRUCTURE]
//! Zenith Rust `BroccoliJobQueue` engine (`IJobQueue` / `IBroccoliJobQueue`) synthesizing
//! BroccoliQueue's 4-heap at-least-once architecture with BroccoliQ-main's hard-fought lessons:
//! O(1) double-buffered coalescing delta WAL, automatic `GLXB` v3 checkpoint rotation, batch
//! settlement (`complete_batch`/`fail_batch`), fenced distributed resource locks, lazy-sorted
//! `p50/p95/p99` latency windows, and autonomous `audit_and_heal()` self-healing.

use crate::domain::interfaces::{IBroccoliJobQueue, IJobQueue, IStorageDrManager};
use crate::domain::types::queue_job_types::{QueueJobRecord, QueueJobSummary};
use crate::domain::types::queue_lock_types::{QueueIntegrityReport, QueueResourceLock};
use crate::domain::types::queue_ops_types::{QueueAddItem, QueueClaimedJob, QueueJobQuery};
use crate::domain::types::queue_telemetry_types::{QueueOverview, QueueSummary};
use crate::domain::types::queue_types::{QueueJobOptions, QueueJobState, QueuePolicy};
use crate::infrastructure::broccoli_queue_ops::replay_persisted_queue_state;
use crate::infrastructure::broccoli_queue_state::{
    generate_fencing_token, idempotency_job_id, validate_job_options, validate_queue_name,
    QueueEngineState,
};
use crate::infrastructure::broccoli_queue_wal::{QueueDiskStore, CHECKPOINT_DELTA_THRESHOLD};
use crate::infrastructure::workspace_state_dir::{migrate_legacy_dir_if_missing, resolve_workspace_runtime_dir};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::Value;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const MAX_PAGE_SIZE: usize = 500;

/// Durable, 4-heap priority-FIFO BroccoliQueue engine backed by O(1) coalescing `GLXB` v3 deltas.
pub struct BroccoliJobQueue {
    policy: QueuePolicy,
    storage: Option<Arc<QueueDiskStore>>,
    state: Mutex<QueueEngineState>,
    started_at_ms: u64,
    auto_persist: bool,
}

impl BroccoliJobQueue {
    /// Opens a persistent `BroccoliJobQueue` in the external workspace runtime directory,
    /// honoring live `IStorageDrManager` containment switches (`safe_mode` / `disable_compression`).
    pub fn open_for_workspace(
        policy: QueuePolicy,
        workspace_root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Self {
        let runtime_dir = resolve_workspace_runtime_dir(workspace_root);
        let queue_dir = runtime_dir.join("broccoli_queue");
        migrate_legacy_dir_if_missing(workspace_root, &queue_dir, "broccoli_queue");
        let storage = Arc::new(QueueDiskStore::new(runtime_dir, dr));
        Self::open(policy, storage)
    }

    /// Opens a persistent `BroccoliJobQueue`, replaying `state.jsonb` + all sorted `delta_*.jsonb`
    /// frames and rebuilding all 4 scheduling heaps automatically.
    pub fn open(policy: QueuePolicy, storage: Arc<QueueDiskStore>) -> Self {
        let (mut engine_state, next_delta_seq) =
            replay_persisted_queue_state(storage.as_ref(), policy.max_recent_window);
        engine_state.wal.next_delta_seq = next_delta_seq;
        Self {
            policy,
            storage: Some(storage),
            state: Mutex::new(engine_state),
            started_at_ms: now_ms(),
            auto_persist: true,
        }
    }

    /// Creates an in-memory `BroccoliJobQueue` for isolated tests & throughput benchmarks.
    pub fn in_memory(policy: QueuePolicy) -> Self {
        Self {
            policy,
            storage: None,
            state: Mutex::new(QueueEngineState::with_wal(false)),
            started_at_ms: now_ms(),
            auto_persist: false,
        }
    }

    pub fn with_auto_persist(mut self, enabled: bool) -> Self {
        self.auto_persist = enabled;
        self
    }

    /// Persists only the coalesced O(1) delta batch, rotating to a full `GLXB` v3 checkpoint
    /// automatically once `CHECKPOINT_DELTA_THRESHOLD` delta frames accumulate.
    fn persist_delta_locked(&self, st: &mut QueueEngineState) -> Result<(), String> {
        let Some(ref storage) = self.storage else {
            return Ok(());
        };
        if st.wal.deltas_since_checkpoint >= CHECKPOINT_DELTA_THRESHOLD {
            return self.write_checkpoint_locked(st);
        }
        match st.wal.flush_delta(storage.as_ref()) {
            Ok(_) => {
                st.last_persistence_failure_at_ms = None;
                Ok(())
            }
            Err(e) => {
                st.last_persistence_failure_at_ms = Some(now_ms());
                Err(e)
            }
        }
    }

    fn write_checkpoint_locked(&self, st: &mut QueueEngineState) -> Result<(), String> {
        let Some(ref storage) = self.storage else {
            return Ok(());
        };
        let snap = st.to_persisted(&self.policy.namespace);
        match st.wal.write_checkpoint(storage.as_ref(), &snap) {
            Ok(()) => {
                st.last_persistence_failure_at_ms = None;
                Ok(())
            }
            Err(e) => {
                st.last_persistence_failure_at_ms = Some(now_ms());
                Err(e)
            }
        }
    }
}

impl IJobQueue for BroccoliJobQueue {
    fn create_queue(&self, name: &str, paused: bool) -> Result<QueueSummary, String> {
        validate_queue_name(name)?;
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let rec = st.ensure_queue(name, paused, now);
        if self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(QueueSummary {
            name: rec.name.clone(),
            paused: rec.paused,
            created_at_ms: rec.created_at_ms,
            counts: st.counts.get(&rec.name).copied().unwrap_or_default(),
        })
    }

    fn add(
        &self,
        queue_name: &str,
        data: Value,
        options: QueueJobOptions,
    ) -> Result<QueueJobRecord, String> {
        let mut jobs = self.add_bulk(vec![QueueAddItem {
            queue_name: queue_name.to_string(),
            data,
            options,
        }])?;
        jobs.pop()
            .ok_or_else(|| "QUEUE_INTERNAL_ERROR: empty add_bulk result".to_string())
    }

    fn add_bulk(&self, items: Vec<QueueAddItem>) -> Result<Vec<QueueJobRecord>, String> {
        if items.is_empty() {
            return Ok(Vec::new());
        }
        if items.len() > self.policy.max_bulk_items {
            return Err(format!(
                "QUEUE_BULK_LIMIT_EXCEEDED: {} items exceeds max_bulk_items ({})",
                items.len(),
                self.policy.max_bulk_items
            ));
        }

        let started = Instant::now();
        let mut total_bytes = 0usize;
        for item in &items {
            validate_queue_name(&item.queue_name)?;
            validate_job_options(&item.options)?;
            let encoded = serde_json::to_vec(&item.data)
                .map_err(|e| format!("QUEUE_DATA_SERIALIZATION_FAILED: {e}"))?;
            if encoded.len() > self.policy.max_job_data_bytes {
                return Err(format!(
                    "QUEUE_JOB_TOO_LARGE: payload={}B exceeds max_job_data_bytes={}B",
                    encoded.len(),
                    self.policy.max_job_data_bytes
                ));
            }
            total_bytes = total_bytes.saturating_add(encoded.len());
            if total_bytes > self.policy.max_bulk_bytes {
                return Err(format!(
                    "QUEUE_BULK_BYTES_EXCEEDED: total={}B exceeds max_bulk_bytes={}B",
                    total_bytes, self.policy.max_bulk_bytes
                ));
            }
        }

        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let mut out = Vec::with_capacity(items.len());
        let mut mutated = false;

        for item in items {
            st.ensure_queue(&item.queue_name, false, now);
            let id = match item.options.idempotency_key.as_deref() {
                Some(key) => idempotency_job_id(&self.policy.namespace, &item.queue_name, key),
                None => format!("job_{}", generate_fencing_token()),
            };
            if let Some(existing) = st.jobs.get(&id) {
                out.push(existing.to_public());
                continue;
            }
            st.sequence = st.sequence.saturating_add(1);
            let seq = st.sequence;
            let state = if item.options.delay_ms > 0 {
                QueueJobState::Delayed
            } else {
                QueueJobState::Waiting
            };
            let job = QueueJobRecord {
                id,
                queue_name: item.queue_name,
                data: item.data,
                state,
                priority: item.options.priority,
                sequence: seq,
                created_at_ms: now,
                updated_at_ms: now,
                available_at_ms: now.saturating_add(item.options.delay_ms),
                processed_at_ms: None,
                finished_at_ms: None,
                attempts_made: 0,
                max_attempts: item.options.attempts,
                backoff: item.options.backoff,
                worker_id: None,
                lease_expires_at_ms: None,
                lock_token: None,
                return_value: None,
                last_error: None,
                error_history: Vec::new(),
                idempotency_key: item.options.idempotency_key,
                group_key: item.options.group_key,
            };
            let public = job.to_public();
            st.write_job(job, self.policy.max_recent_window);
            st.total_enqueued = st.total_enqueued.saturating_add(1);
            out.push(public);
            mutated = true;
        }

        if mutated && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        st.enqueue_latency.record(started.elapsed().as_micros() as u64);
        Ok(out)
    }

    fn claim_ready(
        &self,
        queue_name: &str,
        worker_id: &str,
        limit: usize,
        lease_duration_ms: u64,
    ) -> Result<Vec<QueueClaimedJob>, String> {
        validate_queue_name(queue_name)?;
        if worker_id.trim().is_empty() || worker_id.len() > 128 {
            return Err("QUEUE_WORKER_ID_INVALID: workerId must be 1..=128 chars".to_string());
        }
        let lease_ms = lease_duration_ms.clamp(100, 24 * 60 * 60 * 1_000);
        let cap = limit.min(MAX_PAGE_SIZE);
        let started = Instant::now();
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let claimed = st.claim_ready_locked(queue_name, worker_id, cap, lease_ms, now, &self.policy);
        if !claimed.is_empty() {
            if self.auto_persist {
                self.persist_delta_locked(&mut st)?;
            }
            let elapsed_us = started.elapsed().as_micros() as u64;
            st.claim_latency.record(elapsed_us);
            st.ewma_claim_us = if st.ewma_claim_us == 0 {
                elapsed_us
            } else {
                (st.ewma_claim_us.saturating_mul(7).saturating_add(elapsed_us)) / 8
            };
        }
        Ok(claimed)
    }

    fn claim_fair(
        &self,
        worker_id: &str,
        limit: usize,
        lease_duration_ms: u64,
    ) -> Result<Vec<QueueClaimedJob>, String> {
        if worker_id.trim().is_empty() || worker_id.len() > 128 {
            return Err("QUEUE_WORKER_ID_INVALID: workerId must be 1..=128 chars".to_string());
        }
        let lease_ms = lease_duration_ms.clamp(100, 24 * 60 * 60 * 1_000);
        let cap = limit.min(MAX_PAGE_SIZE);
        if cap == 0 {
            return Ok(Vec::new());
        }
        let started = Instant::now();
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let queue_names: Vec<String> = st
            .queues
            .values()
            .filter(|q| !q.paused)
            .map(|q| q.name.clone())
            .collect();
        if queue_names.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(cap.min(64));
        let mut empty_streak = 0usize;
        while out.len() < cap && empty_streak < queue_names.len() {
            let idx = st.fair_cursor % queue_names.len();
            st.fair_cursor = (idx + 1) % queue_names.len();
            let qname = &queue_names[idx];
            let mut one = st.claim_ready_locked(qname, worker_id, 1, lease_ms, now, &self.policy);
            if let Some(c) = one.pop() {
                out.push(c);
                empty_streak = 0;
            } else {
                empty_streak += 1;
            }
        }
        if !out.is_empty() {
            if self.auto_persist {
                self.persist_delta_locked(&mut st)?;
            }
            let elapsed_us = started.elapsed().as_micros() as u64;
            st.claim_latency.record(elapsed_us);
            st.ewma_claim_us = if st.ewma_claim_us == 0 {
                elapsed_us
            } else {
                (st.ewma_claim_us.saturating_mul(7).saturating_add(elapsed_us)) / 8
            };
        }
        Ok(out)
    }

    fn renew_lease(&self, id: &str, token: &str, lease_duration_ms: u64) -> Result<bool, String> {
        let lease_ms = lease_duration_ms.clamp(100, 24 * 60 * 60 * 1_000);
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let Some(mut job) = st.jobs.get(id).cloned() else {
            return Ok(false);
        };
        if job.state != QueueJobState::Active
            || job.lock_token.as_deref() != Some(token)
            || job.lease_expires_at_ms.unwrap_or(0) <= now
        {
            return Ok(false);
        }
        job.updated_at_ms = now;
        job.lease_expires_at_ms = Some(now.saturating_add(lease_ms));
        st.write_job(job, self.policy.max_recent_window);
        if self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(true)
    }

    fn complete_claim(
        &self,
        id: &str,
        token: &str,
        result: Option<Value>,
    ) -> Result<bool, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let settled = st.apply_complete_locked(id, token, result, now, &self.policy)?;
        if settled && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(settled)
    }

    fn complete_batch(
        &self,
        items: &[(String, String, Option<Value>)],
    ) -> Result<usize, String> {
        if items.is_empty() {
            return Ok(0);
        }
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let mut count = 0usize;
        for (id, token, res) in items {
            if st.apply_complete_locked(id, token, res.clone(), now, &self.policy)? {
                count += 1;
            }
        }
        if count > 0 && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(count)
    }

    fn fail_claim(
        &self,
        id: &str,
        token: &str,
        error_name: &str,
        error_message: &str,
        error_code: Option<String>,
    ) -> Result<bool, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let settled = st.apply_fail_locked(
            id,
            token,
            error_name,
            error_message,
            error_code,
            now,
            &self.policy,
        );
        if settled && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(settled)
    }

    fn fail_batch(
        &self,
        items: &[(String, String, String, String, Option<String>)],
    ) -> Result<usize, String> {
        if items.is_empty() {
            return Ok(0);
        }
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let mut count = 0usize;
        for (id, token, name, msg, code) in items {
            if st.apply_fail_locked(id, token, name, msg, code.clone(), now, &self.policy) {
                count += 1;
            }
        }
        if count > 0 && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(count)
    }

    fn release_claims(
        &self,
        claims: &[(String, String)],
        restore_attempts: bool,
    ) -> Result<usize, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let mut released = 0usize;
        for (id, token) in claims {
            let Some(mut job) = st.jobs.get(id).cloned() else {
                continue;
            };
            if job.state != QueueJobState::Active
                || job.lock_token.as_deref() != Some(token.as_str())
            {
                continue;
            }
            job.state = if job.available_at_ms > now {
                QueueJobState::Delayed
            } else {
                QueueJobState::Waiting
            };
            if restore_attempts {
                job.attempts_made = job.attempts_made.saturating_sub(1);
            }
            job.updated_at_ms = now;
            job.worker_id = None;
            job.lease_expires_at_ms = None;
            job.lock_token = None;
            st.write_job(job, self.policy.max_recent_window);
            released += 1;
        }
        if released > 0 && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(released)
    }

    fn promote_due(&self, queue_name: Option<&str>) -> Result<usize, String> {
        if let Some(q) = queue_name {
            validate_queue_name(q)?;
        }
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let targets: Vec<String> = match queue_name {
            Some(q) => vec![q.to_string()],
            None => st.queues.keys().cloned().collect(),
        };
        let mut promoted = 0usize;
        for q in targets {
            promoted += st.promote_due_in_queue(&q, now, self.policy.max_recent_window);
        }
        if promoted > 0 && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(promoted)
    }

    fn recover_expired(&self, queue_name: Option<&str>, limit: usize) -> Result<usize, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let recovered =
            st.recover_expired_locked(queue_name, limit, now, self.policy.max_recent_window)?;
        if recovered > 0 && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(recovered)
    }

    fn pause(&self, queue_name: &str) -> Result<bool, String> {
        validate_queue_name(queue_name)?;
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let rec = st.ensure_queue(queue_name, false, now);
        if rec.paused {
            return Ok(false);
        }
        if let Some(q) = st.queues.get_mut(queue_name) {
            q.paused = true;
            q.updated_at_ms = now;
            let updated = q.clone();
            st.wal.record_queue(updated);
        }
        if self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(true)
    }

    fn resume(&self, queue_name: &str) -> Result<bool, String> {
        validate_queue_name(queue_name)?;
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let rec = st.ensure_queue(queue_name, false, now);
        if !rec.paused {
            return Ok(false);
        }
        if let Some(q) = st.queues.get_mut(queue_name) {
            q.paused = false;
            q.updated_at_ms = now;
            let updated = q.clone();
            st.wal.record_queue(updated);
        }
        if self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(true)
    }

    fn retry(&self, id: &str, delay_ms: u64) -> Result<(bool, Option<QueueJobRecord>), String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let Some(mut job) = st.jobs.get(id).cloned() else {
            return Ok((false, None));
        };
        if !job.state.is_terminal() {
            return Ok((false, Some(job.to_public())));
        }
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
        let public = job.to_public();
        st.write_job(job, self.policy.max_recent_window);
        st.total_retried = st.total_retried.saturating_add(1);
        if self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok((true, Some(public)))
    }

    fn retry_failed_batch(
        &self,
        queue_name: Option<&str>,
        limit: usize,
        delay_ms: u64,
    ) -> Result<usize, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let retried = st.retry_failed_batch_locked(
            queue_name,
            limit,
            delay_ms,
            now,
            self.policy.max_recent_window,
        )?;
        if retried > 0 && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(retried)
    }

    fn cancel(&self, id: &str) -> Result<bool, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let Some(mut job) = st.jobs.get(id).cloned() else {
            return Ok(false);
        };
        if !matches!(
            job.state,
            QueueJobState::Waiting | QueueJobState::Delayed | QueueJobState::Active
        ) {
            return Ok(false);
        }
        job.state = QueueJobState::Cancelled;
        job.updated_at_ms = now;
        job.finished_at_ms = Some(now);
        job.worker_id = None;
        job.lease_expires_at_ms = None;
        job.lock_token = None;
        st.write_job(job, self.policy.max_recent_window);
        if self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(true)
    }

    fn delete(&self, id: &str) -> Result<bool, String> {
        let mut st = lock_unpoison(&self.state);
        let Some(existing) = st.jobs.get(id) else {
            return Ok(false);
        };
        if existing.state == QueueJobState::Active {
            return Ok(false);
        }
        let job = st.jobs.remove(id).unwrap();
        st.wal.record_job_delete(&job.id);
        st.counts
            .entry(job.queue_name.clone())
            .or_default()
            .adjust(job.state, -1);
        if job.state.is_terminal() {
            st.terminal_count = st.terminal_count.saturating_sub(1);
            st.maybe_compact_terminal_heap();
        }
        if job.state.is_pending() {
            st.maybe_compact_queue_heaps(&job.queue_name);
        }
        st.recent_ids.retain(|rid| rid != &job.id);
        if self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(true)
    }

    fn prune(&self, retention_ms: Option<u64>, batch_size: usize) -> Result<usize, String> {
        let retention = retention_ms.unwrap_or(self.policy.retention_ms);
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let removed = st.prune_locked(retention, batch_size, now);
        if removed > 0 && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(removed)
    }

    fn get_job(&self, id: &str) -> Option<QueueJobRecord> {
        let st = lock_unpoison(&self.state);
        st.jobs.get(id).map(QueueJobRecord::to_public)
    }

    fn list_jobs(&self, query: &QueueJobQuery) -> Result<Vec<QueueJobSummary>, String> {
        let st = lock_unpoison(&self.state);
        st.list_jobs_locked(query)
    }

    fn list_job_records(&self, query: &QueueJobQuery) -> Result<Vec<QueueJobRecord>, String> {
        let st = lock_unpoison(&self.state);
        st.list_job_records_locked(query)
    }

    fn acquire_lock(
        &self,
        resource: &str,
        owner: &str,
        ttl_ms: u64,
    ) -> Result<Option<QueueResourceLock>, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let acquired = st.acquire_lock_locked(resource, owner, ttl_ms, now)?;
        if acquired.is_some() && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(acquired)
    }

    fn heartbeat_lock(
        &self,
        resource: &str,
        owner: &str,
        token: &str,
        ttl_ms: u64,
    ) -> Result<bool, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let ok = st.heartbeat_lock_locked(resource, owner, token, ttl_ms, now);
        if ok && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(ok)
    }

    fn release_lock(&self, resource: &str, owner: &str, token: &str) -> Result<bool, String> {
        let mut st = lock_unpoison(&self.state);
        let ok = st.release_lock_locked(resource, owner, token);
        if ok && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(ok)
    }

    fn force_release_lock(&self, resource: &str) -> Result<bool, String> {
        let mut st = lock_unpoison(&self.state);
        let ok = st.force_release_lock_locked(resource);
        if ok && self.auto_persist {
            self.persist_delta_locked(&mut st)?;
        }
        Ok(ok)
    }

    fn list_locks(&self) -> Vec<QueueResourceLock> {
        let st = lock_unpoison(&self.state);
        st.list_locks_locked(now_ms())
    }

    fn audit_and_heal(&self) -> Result<QueueIntegrityReport, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.state);
        let mut report = st.audit_and_heal_locked(now, self.policy.max_recent_window)?;
        if self.storage.is_some() {
            self.write_checkpoint_locked(&mut st)?;
            report.wal_compacted = true;
            report.healthy = st.last_persistence_failure_at_ms.is_none();
        }
        Ok(report)
    }

    fn overview(&self) -> QueueOverview {
        let mut st = lock_unpoison(&self.state);
        st.overview_locked(&self.policy, self.started_at_ms, now_ms())
    }

    fn flush(&self) -> Result<(), String> {
        let mut st = lock_unpoison(&self.state);
        self.write_checkpoint_locked(&mut st)
    }
}

impl IBroccoliJobQueue for BroccoliJobQueue {}
