// [LAYER: INFRASTRUCTURE]
//! 4-heap runtime index state (`ReadyEntry`, `DelayedEntry`, `LeaseEntry`, `TerminalEntry`),
//! lazy stale-entry compaction, priority-aging anti-starvation, and validation helpers for
//! `BroccoliJobQueue`.

use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::queue_lock_types::QueueResourceLock;
use crate::domain::types::queue_ops_types::QueueClaimedJob;
use crate::domain::types::queue_telemetry_types::QueueStateCounts;
use crate::domain::types::queue_types::{QueueJobOptions, QueueJobState, QueuePolicy};
use crate::infrastructure::broccoli_queue_wal::{
    CoalescingDeltaBuffer, LatencyWindow, PersistedQueueSnapshot, QueueMetaRecord, SCHEMA_VERSION,
};
use crate::infrastructure::codex_oauth_http::random_bytes_32;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::oauth_pkce::encode_hex_lower;
use sha2::{Digest, Sha256};
use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BinaryHeap, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::OnceLock;

const COMPACT_SLOP: usize = 1_000;

/// Compact 16-byte `Copy` ready-heap key backed by dense `u32` slot interning (`0` String allocs).
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) struct ReadyEntry {
    pub(crate) sequence: u64,
    pub(crate) priority: i32,
    pub(crate) slot: u32,
}

impl Ord for ReadyEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.priority
            .cmp(&other.priority)
            .then_with(|| other.sequence.cmp(&self.sequence))
            .then_with(|| other.slot.cmp(&self.slot))
    }
}

impl PartialOrd for ReadyEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Compact 24-byte `Copy` delayed-heap key backed by dense `u32` slot interning (`0` String allocs).
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) struct DelayedEntry {
    pub(crate) available_at_ms: u64,
    pub(crate) sequence: u64,
    pub(crate) priority: i32,
    pub(crate) slot: u32,
}

impl Ord for DelayedEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.available_at_ms
            .cmp(&other.available_at_ms)
            .then_with(|| other.priority.cmp(&self.priority))
            .then_with(|| self.sequence.cmp(&other.sequence))
            .then_with(|| self.slot.cmp(&other.slot))
    }
}

impl PartialOrd for DelayedEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(crate) struct LeaseEntry {
    pub(crate) expires_at_ms: u64,
    pub(crate) id: String,
    pub(crate) token: String,
}

impl Ord for LeaseEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.expires_at_ms
            .cmp(&other.expires_at_ms)
            .then_with(|| self.id.cmp(&other.id))
            .then_with(|| self.token.cmp(&other.token))
    }
}

impl PartialOrd for LeaseEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Compact 16-byte `Copy` terminal-heap key backed by dense `u32` slot interning (`0` String allocs).
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) struct TerminalEntry {
    pub(crate) finished_at_ms: u64,
    pub(crate) slot: u32,
}

impl Ord for TerminalEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.finished_at_ms
            .cmp(&other.finished_at_ms)
            .then_with(|| self.slot.cmp(&other.slot))
    }
}

impl PartialOrd for TerminalEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// Tier-4 compile-time proofs: hot queue heap entries stay cache-line dense & Copy.
const _: () = {
    assert!(std::mem::size_of::<ReadyEntry>() == 16);
    assert!(std::mem::size_of::<DelayedEntry>() == 24);
    assert!(std::mem::size_of::<TerminalEntry>() == 16);
};

pub(crate) struct QueueEngineState {
    pub(crate) queues: BTreeMap<String, QueueMetaRecord>,
    pub(crate) jobs: HashMap<String, QueueJobRecord>,
    pub(crate) slot_ids: Vec<Option<String>>,
    pub(crate) id_to_slot: HashMap<String, u32>,
    pub(crate) free_slots: Vec<u32>,
    pub(crate) locks: BTreeMap<String, QueueResourceLock>,
    pub(crate) counts: HashMap<String, QueueStateCounts>,
    pub(crate) ready: HashMap<String, BinaryHeap<ReadyEntry>>,
    pub(crate) delayed: HashMap<String, BinaryHeap<Reverse<DelayedEntry>>>,
    pub(crate) leases: HashMap<String, BinaryHeap<Reverse<LeaseEntry>>>,
    pub(crate) terminal: BinaryHeap<Reverse<TerminalEntry>>,
    pub(crate) last_aging_check_ms: HashMap<String, u64>,
    pub(crate) recent_ids: VecDeque<String>,
    pub(crate) sequence: u64,
    pub(crate) terminal_count: usize,
    pub(crate) fair_cursor: usize,
    pub(crate) last_persistence_failure_at_ms: Option<u64>,
    pub(crate) total_enqueued: u64,
    pub(crate) total_completed: u64,
    pub(crate) total_failed: u64,
    pub(crate) total_retried: u64,
    pub(crate) total_leases_recovered: u64,
    pub(crate) total_pruned: u64,
    pub(crate) heap_compactions: u64,
    pub(crate) aging_promotions: u64,
    pub(crate) ewma_claim_us: u64,
    pub(crate) enqueue_latency: LatencyWindow,
    pub(crate) claim_latency: LatencyWindow,
    pub(crate) wal_enabled: bool,
    pub(crate) wal: CoalescingDeltaBuffer,
}

impl QueueEngineState {
    pub(crate) fn new() -> Self {
        Self::with_wal(true)
    }

    pub(crate) fn with_wal(wal_enabled: bool) -> Self {
        Self {
            queues: BTreeMap::new(),
            jobs: HashMap::new(),
            slot_ids: Vec::new(),
            id_to_slot: HashMap::new(),
            free_slots: Vec::new(),
            locks: BTreeMap::new(),
            counts: HashMap::new(),
            ready: HashMap::new(),
            delayed: HashMap::new(),
            leases: HashMap::new(),
            terminal: BinaryHeap::new(),
            last_aging_check_ms: HashMap::new(),
            recent_ids: VecDeque::new(),
            sequence: 0,
            terminal_count: 0,
            fair_cursor: 0,
            last_persistence_failure_at_ms: None,
            total_enqueued: 0,
            total_completed: 0,
            total_failed: 0,
            total_retried: 0,
            total_leases_recovered: 0,
            total_pruned: 0,
            heap_compactions: 0,
            aging_promotions: 0,
            ewma_claim_us: 0,
            enqueue_latency: LatencyWindow::new(),
            claim_latency: LatencyWindow::new(),
            wal_enabled,
            wal: CoalescingDeltaBuffer::new(),
        }
    }

    #[inline]
    pub(crate) fn intern_job_slot(&mut self, id: &str) -> u32 {
        if let Some(&slot) = self.id_to_slot.get(id) {
            return slot;
        }
        let slot = if let Some(reused) = self.free_slots.pop() {
            self.slot_ids[reused as usize] = Some(id.to_string());
            reused
        } else {
            let idx = self.slot_ids.len() as u32;
            self.slot_ids.push(Some(id.to_string()));
            idx
        };
        self.id_to_slot.insert(id.to_string(), slot);
        slot
    }

    #[inline]
    pub(crate) fn slot_job_id(&self, slot: u32) -> Option<&str> {
        self.slot_ids
            .get(slot as usize)
            .and_then(|opt| opt.as_deref())
    }

    #[inline]
    pub(crate) fn release_job_slot(&mut self, id: &str) {
        if let Some(slot) = self.id_to_slot.remove(id) {
            if let Some(cell) = self.slot_ids.get_mut(slot as usize) {
                *cell = None;
                self.free_slots.push(slot);
            }
        }
    }

    pub(crate) fn ensure_queue(&mut self, name: &str, paused: bool, now: u64) -> QueueMetaRecord {
        if let Some(existing) = self.queues.get(name) {
            return existing.clone();
        }
        let rec = QueueMetaRecord {
            name: name.to_string(),
            paused,
            created_at_ms: now,
            updated_at_ms: now,
        };
        self.queues.insert(name.to_string(), rec.clone());
        self.counts.entry(name.to_string()).or_default();
        if self.wal_enabled {
            self.wal.record_queue(rec.clone());
        }
        rec
    }

    pub(crate) fn write_job(&mut self, next: QueueJobRecord, max_recent: usize) {
        if self.wal_enabled {
            self.wal.record_job_upsert(next.clone());
        }
        let slot = self.intern_job_slot(&next.id);
        let next_state = next.state;
        let next_priority = next.priority;
        let next_sequence = next.sequence;
        let next_avail = next.available_at_ms;
        let next_finished = next.finished_at_ms;
        let next_lease_exp = next.lease_expires_at_ms;
        let next_lock_token = next.lock_token.clone();
        let next_queue = next.queue_name.clone();
        let next_id = next.id.clone();

        let prev = self.jobs.insert(next_id.clone(), next);
        match &prev {
            None => {
                if let Some(c) = self.counts.get_mut(&next_queue) {
                    c.adjust(next_state, 1);
                } else {
                    self.counts.entry(next_queue.clone()).or_default().adjust(next_state, 1);
                }
                if next_state.is_terminal() {
                    self.terminal_count = self.terminal_count.saturating_add(1);
                }
                self.recent_ids.push_back(next_id.clone());
                while self.recent_ids.len() > max_recent {
                    self.recent_ids.pop_front();
                }
            }
            Some(old) if old.state != next_state => {
                if let Some(c) = self.counts.get_mut(&old.queue_name) {
                    c.adjust(old.state, -1);
                } else {
                    self.counts.entry(old.queue_name.clone()).or_default().adjust(old.state, -1);
                }
                if let Some(c) = self.counts.get_mut(&next_queue) {
                    c.adjust(next_state, 1);
                } else {
                    self.counts.entry(next_queue.clone()).or_default().adjust(next_state, 1);
                }
                if old.state.is_terminal() {
                    self.terminal_count = self.terminal_count.saturating_sub(1);
                }
                if next_state.is_terminal() {
                    self.terminal_count = self.terminal_count.saturating_add(1);
                }
            }
            Some(_) => {}
        }

        match next_state {
            QueueJobState::Waiting => {
                let entry = ReadyEntry {
                    priority: next_priority,
                    sequence: next_sequence,
                    slot,
                };
                if let Some(h) = self.ready.get_mut(&next_queue) {
                    h.push(entry);
                } else {
                    let mut h = BinaryHeap::new();
                    h.push(entry);
                    self.ready.insert(next_queue.clone(), h);
                }
            }
            QueueJobState::Delayed => {
                let entry = Reverse(DelayedEntry {
                    available_at_ms: next_avail,
                    priority: next_priority,
                    sequence: next_sequence,
                    slot,
                });
                if let Some(h) = self.delayed.get_mut(&next_queue) {
                    h.push(entry);
                } else {
                    let mut h = BinaryHeap::new();
                    h.push(entry);
                    self.delayed.insert(next_queue.clone(), h);
                }
            }
            QueueJobState::Active => {
                if let (Some(tok), Some(exp)) = (next_lock_token, next_lease_exp) {
                    let changed = prev.as_ref().is_none_or(|old| {
                        old.state != QueueJobState::Active
                            || old.lock_token.as_deref() != Some(tok.as_str())
                            || old.lease_expires_at_ms != Some(exp)
                    });
                    if changed {
                        let entry = Reverse(LeaseEntry {
                            expires_at_ms: exp,
                            id: next_id,
                            token: tok,
                        });
                        if let Some(h) = self.leases.get_mut(&next_queue) {
                            h.push(entry);
                        } else {
                            let mut h = BinaryHeap::new();
                            h.push(entry);
                            self.leases.insert(next_queue.clone(), h);
                        }
                    }
                }
            }
            s if s.is_terminal() => {
                if let Some(fin) = next_finished {
                    if prev.as_ref().map(|p| p.state) != Some(next_state) {
                        self.terminal.push(Reverse(TerminalEntry {
                            finished_at_ms: fin,
                            slot,
                        }));
                    }
                }
            }
            _ => {}
        }

        if let Some(old) = prev {
            if old.state.is_pending() && !next_state.is_pending() {
                self.maybe_compact_queue_heaps(&old.queue_name);
            }
            if old.state.is_terminal() && !next_state.is_terminal() {
                self.maybe_compact_terminal_heap();
            }
            if old.state == QueueJobState::Active
                && (next_state != QueueJobState::Active
                    || old.lock_token != self.jobs.get(&old.id).and_then(|j| j.lock_token.clone())
                    || old.lease_expires_at_ms != next_lease_exp)
            {
                self.maybe_compact_lease_heap(&old.queue_name);
            }
        }
    }

    pub(crate) fn maybe_compact_queue_heaps(&mut self, queue_name: &str) {
        let counts = self.counts.get(queue_name).copied().unwrap_or_default();
        let live_pending = counts.waiting + counts.delayed;
        let heap_len = self.ready.get(queue_name).map(|h| h.len()).unwrap_or(0)
            + self.delayed.get(queue_name).map(|h| h.len()).unwrap_or(0);
        if heap_len <= live_pending.saturating_mul(2).saturating_add(COMPACT_SLOP) {
            return;
        }
        let mut new_ready = BinaryHeap::new();
        let mut new_delayed = BinaryHeap::new();
        for job in self.jobs.values() {
            if job.queue_name != queue_name {
                continue;
            }
            let Some(&slot) = self.id_to_slot.get(&job.id) else {
                continue;
            };
            if job.state == QueueJobState::Waiting {
                new_ready.push(ReadyEntry {
                    priority: job.priority,
                    sequence: job.sequence,
                    slot,
                });
            } else if job.state == QueueJobState::Delayed {
                new_delayed.push(Reverse(DelayedEntry {
                    available_at_ms: job.available_at_ms,
                    priority: job.priority,
                    sequence: job.sequence,
                    slot,
                }));
            }
        }
        self.ready.insert(queue_name.to_string(), new_ready);
        self.delayed.insert(queue_name.to_string(), new_delayed);
        self.heap_compactions = self.heap_compactions.saturating_add(1);
    }

    pub(crate) fn maybe_compact_lease_heap(&mut self, queue_name: &str) {
        let active = self.counts.get(queue_name).map(|c| c.active).unwrap_or(0);
        let heap_len = self.leases.get(queue_name).map(|h| h.len()).unwrap_or(0);
        if heap_len <= active.saturating_mul(2).saturating_add(COMPACT_SLOP) {
            return;
        }
        let mut new_leases = BinaryHeap::new();
        for job in self.jobs.values() {
            if job.queue_name == queue_name && job.state == QueueJobState::Active {
                if let (Some(tok), Some(exp)) = (&job.lock_token, job.lease_expires_at_ms) {
                    new_leases.push(Reverse(LeaseEntry {
                        expires_at_ms: exp,
                        id: job.id.clone(),
                        token: tok.clone(),
                    }));
                }
            }
        }
        self.leases.insert(queue_name.to_string(), new_leases);
        self.heap_compactions = self.heap_compactions.saturating_add(1);
    }

    pub(crate) fn maybe_compact_terminal_heap(&mut self) {
        if self.terminal.len() <= self.terminal_count.saturating_mul(2).saturating_add(COMPACT_SLOP)
        {
            return;
        }
        let mut new_term = BinaryHeap::new();
        for job in self.jobs.values() {
            if job.state.is_terminal() {
                if let (Some(fin), Some(&slot)) = (job.finished_at_ms, self.id_to_slot.get(&job.id)) {
                    new_term.push(Reverse(TerminalEntry {
                        finished_at_ms: fin,
                        slot,
                    }));
                }
            }
        }
        self.terminal = new_term;
        self.heap_compactions = self.heap_compactions.saturating_add(1);
    }

    pub(crate) fn promote_due_in_queue(
        &mut self,
        queue_name: &str,
        now: u64,
        max_recent: usize,
    ) -> usize {
        let mut due_ids = Vec::new();
        if let Some(delayed) = self.delayed.get_mut(queue_name) {
            while let Some(Reverse(top)) = delayed.peek() {
                if top.available_at_ms > now {
                    break;
                }
                if let Some(Reverse(entry)) = delayed.pop() {
                    due_ids.push(entry);
                }
            }
        }
        let mut promoted = 0usize;
        for entry in due_ids {
            let Some(id_str) = self.slot_job_id(entry.slot) else {
                continue;
            };
            let Some(current) = self.jobs.get(id_str).cloned() else {
                continue;
            };
            if current.state != QueueJobState::Delayed
                || current.sequence != entry.sequence
                || current.available_at_ms != entry.available_at_ms
            {
                continue;
            }
            let mut next = current;
            next.state = QueueJobState::Waiting;
            next.updated_at_ms = now;
            self.write_job(next, max_recent);
            promoted += 1;
        }
        promoted
    }

    /// Prevents starvation of older low-priority waiting jobs by applying bounded effective
    /// priority aging when waiting age exceeds `aging_boost_interval_ms`.
    /// Throttled in `O(1)` so rapid claim batches never rescan all jobs inside the same interval.
    pub(crate) fn promote_aging_in_queue(
        &mut self,
        queue_name: &str,
        now: u64,
        policy: &QueuePolicy,
    ) -> usize {
        if policy.aging_boost_interval_ms == 0 || policy.max_aging_boost <= 0 {
            return 0;
        }
        if self.counts.get(queue_name).is_none_or(|c| c.waiting == 0) {
            return 0;
        }
        let min_scan_gap = (policy.aging_boost_interval_ms / 4).max(1);
        if let Some(&last_ms) = self.last_aging_check_ms.get(queue_name) {
            if now.saturating_sub(last_ms) < min_scan_gap {
                return 0;
            }
        }
        if let Some(slot_ms) = self.last_aging_check_ms.get_mut(queue_name) {
            *slot_ms = now;
        } else {
            self.last_aging_check_ms.insert(queue_name.to_string(), now);
        }
        let mut boosted_jobs = Vec::new();
        for job in self.jobs.values() {
            if job.queue_name != queue_name || job.state != QueueJobState::Waiting {
                continue;
            }
            let waited = now.saturating_sub(job.available_at_ms);
            let steps = (waited / policy.aging_boost_interval_ms) as i32;
            if steps > 0 {
                let capped = steps.min(policy.max_aging_boost);
                let target = job.priority.saturating_add(capped);
                if target > job.priority {
                    boosted_jobs.push((job.id.clone(), target));
                }
            }
        }
        let mut count = 0usize;
        for (id, new_prio) in boosted_jobs {
            if let Some(mut job) = self.jobs.get(&id).cloned() {
                if job.state == QueueJobState::Waiting && new_prio > job.priority {
                    job.priority = new_prio;
                    job.updated_at_ms = now;
                    self.write_job(job, policy.max_recent_window);
                    count += 1;
                }
            }
        }
        self.aging_promotions = self.aging_promotions.saturating_add(count as u64);
        count
    }

    pub(crate) fn claim_ready_locked(
        &mut self,
        queue_name: &str,
        worker_id: &str,
        limit: usize,
        lease_duration_ms: u64,
        now: u64,
        policy: &QueuePolicy,
    ) -> Vec<QueueClaimedJob> {
        if limit == 0 {
            return Vec::new();
        }
        self.promote_due_in_queue(queue_name, now, policy.max_recent_window);
        if self.queues.get(queue_name).is_some_and(|q| q.paused) {
            return Vec::new();
        }
        self.promote_aging_in_queue(queue_name, now, policy);

        let mut claimed = Vec::with_capacity(limit.min(64));
        while claimed.len() < limit {
            let entry = match self.ready.get_mut(queue_name).and_then(|h| h.pop()) {
                Some(e) => e,
                None => break,
            };
            let Some(id_str) = self.slot_job_id(entry.slot) else {
                continue;
            };
            let Some(current) = self.jobs.get(id_str).cloned() else {
                continue;
            };
            if current.sequence != entry.sequence
                || current.priority != entry.priority
                || !current.state.is_pending()
                || current.available_at_ms > now
            {
                continue;
            }
            let token = generate_fencing_token();
            let mut next = current;
            next.state = QueueJobState::Active;
            next.attempts_made = next.attempts_made.saturating_add(1);
            if next.processed_at_ms.is_none() {
                next.processed_at_ms = Some(now);
            }
            next.updated_at_ms = now;
            next.worker_id = Some(worker_id.to_string());
            next.lease_expires_at_ms = Some(now.saturating_add(lease_duration_ms));
            next.lock_token = Some(token.clone());
            let public_job = next.to_public();
            self.write_job(next, policy.max_recent_window);
            claimed.push(QueueClaimedJob {
                job: public_job,
                token,
            });
        }
        claimed
    }

    pub(crate) fn to_persisted(&self, namespace: &str) -> PersistedQueueSnapshot {
        PersistedQueueSnapshot {
            schema_version: SCHEMA_VERSION,
            namespace: namespace.to_string(),
            sequence: self.sequence,
            queues: self.queues.values().cloned().collect(),
            jobs: self.jobs.values().cloned().collect(),
            locks: self.locks.values().cloned().collect(),
        }
    }

    pub(crate) fn rebuild_from_snapshot(snap: PersistedQueueSnapshot, max_recent: usize) -> Self {
        let mut st = Self::new();
        st.sequence = snap.sequence;
        for q in snap.queues {
            st.counts.entry(q.name.clone()).or_default();
            st.queues.insert(q.name.clone(), q);
        }
        for lock in snap.locks {
            st.locks.insert(lock.resource.clone(), lock);
        }
        let mut jobs = snap.jobs;
        jobs.sort_by_key(|j| j.sequence);
        for job in jobs {
            st.sequence = st.sequence.max(job.sequence);
            st.counts.entry(job.queue_name.clone()).or_default();
            if !st.queues.contains_key(&job.queue_name) {
                st.queues.insert(
                    job.queue_name.clone(),
                    QueueMetaRecord {
                        name: job.queue_name.clone(),
                        paused: false,
                        created_at_ms: job.created_at_ms,
                        updated_at_ms: job.updated_at_ms,
                    },
                );
            }
            st.write_job(job, max_recent);
        }
        // Clear synthetic WAL entries generated during cold rebuild.
        st.wal.active = Default::default();
        st.wal.coalesced_writes = 0;
        st
    }
}

pub(crate) fn validate_queue_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 128
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b':' | b'-'))
    {
        return Err(
            "QUEUE_NAME_INVALID: queue name must be 1..=128 chars using [A-Za-z0-9_./:-]"
                .to_string(),
        );
    }
    Ok(())
}

pub(crate) fn validate_job_options(opts: &QueueJobOptions) -> Result<(), String> {
    if opts.attempts == 0 || opts.attempts > 1_000 {
        return Err("QUEUE_ATTEMPTS_INVALID: attempts must be between 1 and 1000".to_string());
    }
    if let Some(ref key) = opts.idempotency_key {
        if key.is_empty() || key.len() > 256 {
            return Err(
                "QUEUE_IDEMPOTENCY_KEY_INVALID: idempotencyKey must be 1..=256 characters"
                    .to_string(),
            );
        }
    }
    Ok(())
}

pub(crate) fn idempotency_job_id(namespace: &str, queue_name: &str, key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(namespace.as_bytes());
    hasher.update(b"\0");
    hasher.update(queue_name.as_bytes());
    hasher.update(b"\0");
    hasher.update(key.as_bytes());
    let digest = hasher.finalize();
    format!("idem_{}", encode_hex_lower(&digest))
}

pub(crate) fn generate_fencing_token() -> String {
    static ROOT_SECRET: OnceLock<[u8; 32]> = OnceLock::new();
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let root = ROOT_SECRET.get_or_init(|| {
        random_bytes_32().unwrap_or_else(|_| {
            let mut h = Sha256::new();
            h.update(std::process::id().to_le_bytes());
            h.update(now_ms().to_le_bytes());
            h.finalize().into()
        })
    });
    let seq = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    let mut hasher = Sha256::new();
    hasher.update(root);
    hasher.update(seq.to_le_bytes());
    let digest = hasher.finalize();
    encode_hex_lower(&digest[..16])
}
