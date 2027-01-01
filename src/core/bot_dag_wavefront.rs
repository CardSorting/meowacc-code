// [LAYER: CORE]
//! Cross-Bot MEOW Job-DAG Wavefront & Semantic Job Coalescing (`G154`–`G156`):
//! - Deterministic SHA-256 semantic fingerprinting to coalesce duplicate live jobs before
//!   burning duplicate LLM turns (`find_coalesceable_live_job`).
//! - Dependency-aware (`depends_on_job_ids`) and file-conflict-aware (`owned_files` overlap
//!   against active jobs + sibling `file:*`/`file#*` locks) wavefront gating so parallel
//!   headless bots execute maximally in parallel with ZERO `FILE_LOCK_BUSY` thrashing!

use crate::domain::interfaces::IJobQueue;
use crate::domain::types::bot_types::BotJobPayload;
use crate::domain::types::meow_schedule::paths_overlap;
use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::queue_ops_types::QueueJobQuery;
use crate::domain::types::queue_types::QueueJobState;
use crate::plumbing::hash_and_math::now_ms;
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, VecDeque};

/// Computes a deterministic SHA-256 semantic fingerprint for a non-routine bot job so duplicate
/// live submissions for the same `(bot_id, lane, prompt, owned_files, mission, phase, deps)`
/// coalesce onto the in-flight job instead of running double/triple work (`G154`).
pub fn compute_job_coalesce_fingerprint(payload: &BotJobPayload) -> String {
    let mut hasher = Sha256::new();
    hasher.update(payload.bot_id.trim().to_ascii_lowercase().as_bytes());
    hasher.update(b"|");
    hasher.update(if payload.requires_gui { &b"gui"[..] } else { &b"headless"[..] });
    hasher.update(b"|");
    let norm_title: String = payload
        .title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    hasher.update(norm_title.as_bytes());
    hasher.update(b"|");
    // Normalize whitespace so trivial spacing differences still coalesce.
    let norm_prompt: String = payload
        .prompt
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    hasher.update(norm_prompt.as_bytes());
    hasher.update(b"|");
    let mut files = payload.owned_files.clone();
    files.sort();
    files.dedup();
    for f in &files {
        hasher.update(f.trim().replace('\\', "/").as_bytes());
        hasher.update(b";");
    }
    hasher.update(b"|");
    if let Some(ref m) = payload.mission_id {
        hasher.update(m.as_bytes());
    }
    hasher.update(b"|");
    if let Some(ref p) = payload.phase_id {
        hasher.update(p.as_bytes());
    }
    hasher.update(b"|");
    let mut deps = payload.depends_on_job_ids.clone();
    deps.sort();
    deps.dedup();
    for d in &deps {
        hasher.update(d.as_bytes());
        hasher.update(b",");
    }
    let hex = format!("{:x}", hasher.finalize());
    hex[..24].to_string()
}

/// Searches live non-terminal jobs in `queue_name` for an identical semantic `fingerprint`.
/// Returns the existing `QueueJobRecord` if a duplicate is already `Waiting`, `Delayed`, or `Active`.
pub fn find_coalesceable_live_job(
    queue: &dyn IJobQueue,
    queue_name: &str,
    fingerprint: &str,
) -> Option<QueueJobRecord> {
    let live = queue
        .list_job_records(&QueueJobQuery {
            queue_name: Some(queue_name.to_string()),
            states: Some(vec![
                QueueJobState::Waiting,
                QueueJobState::Delayed,
                QueueJobState::Active,
            ]),
            limit: Some(64),
            offset: Some(0),
            before_id: None,
        })
        .ok()?;
    live.into_iter().find(|rec| {
        serde_json::from_value::<BotJobPayload>(rec.data.clone())
            .ok()
            .and_then(|p| p.coalesce_fingerprint)
            .is_some_and(|fp| fp == fingerprint)
    })
}

/// Snapshot of currently active file scopes and live job states used to gate a MEOW Job-DAG wavefront.
pub struct JobDagWavefrontContext {
    /// `(job_id, owner_bot, path)` — `job_id` is `Some` for active/claimed queue jobs and `None`
    /// for external `file:*`/`file#*` resource locks.
    pub active_owned_files: Vec<(Option<String>, String, String)>,
    pub state_by_job_id: HashMap<String, QueueJobState>,
    /// Priority/sequence-ordered waiting jobs per queue (front == exact `claim_ready` head).
    pub waiting_by_queue: HashMap<String, VecDeque<(String, BotJobPayload)>>,
}

/// Verdict of evaluating whether a queue's next waiting job can safely join the current wavefront.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WavefrontAdmission {
    Admit,
    DeferUpstreamDependency,
    DeferFileConflict,
    DeferFrozenBot,
}

impl JobDagWavefrontContext {
    /// Builds a single-pass conflict & dependency context from live queue records and resource locks.
    pub fn build(queue: &dyn IJobQueue) -> Self {
        let now = now_ms();
        let mut active_owned_files: Vec<(Option<String>, String, String)> = Vec::new();
        for lock in queue.list_locks() {
            if lock.expires_at_ms <= now {
                continue;
            }
            if let Some(path) = lock
                .resource
                .strip_prefix("file:")
                .or_else(|| lock.resource.strip_prefix("file#"))
            {
                let norm_owner = lock
                    .owner
                    .strip_prefix("bot:")
                    .unwrap_or(&lock.owner)
                    .to_string();
                active_owned_files.push((None, norm_owner, path.to_string()));
            }
        }

        // Page through queue records up to 4,096 items so large multi-wave DAGs (>256 jobs)
        // never lose upstream dependency state.
        const PAGE_SIZE: usize = 500;
        const MAX_DAG_SCAN: usize = 4_096;
        let mut records = Vec::new();
        let mut offset = 0usize;
        while records.len() < MAX_DAG_SCAN {
            let page = queue
                .list_job_records(&QueueJobQuery {
                    queue_name: None,
                    states: None,
                    limit: Some(PAGE_SIZE),
                    offset: Some(offset),
                    before_id: None,
                })
                .unwrap_or_default();
            let count = page.len();
            records.extend(page);
            if count < PAGE_SIZE {
                break;
            }
            offset = offset.saturating_add(count);
        }

        let mut state_by_job_id = HashMap::with_capacity(records.len());
        let mut waiting_buckets: HashMap<String, Vec<(i32, u64, String, BotJobPayload)>> = HashMap::new();

        for rec in &records {
            state_by_job_id.insert(rec.id.clone(), rec.state);
            let Ok(payload) = serde_json::from_value::<BotJobPayload>(rec.data.clone()) else {
                continue;
            };
            match rec.state {
                QueueJobState::Active => {
                    for f in &payload.owned_files {
                        active_owned_files.push((Some(rec.id.clone()), payload.bot_id.clone(), f.clone()));
                    }
                }
                QueueJobState::Waiting => {
                    waiting_buckets
                        .entry(rec.queue_name.clone())
                        .or_default()
                        .push((rec.priority, rec.sequence, rec.id.clone(), payload));
                }
                _ => {}
            }
        }

        let waiting_by_queue = waiting_buckets
            .into_iter()
            .map(|(q, mut items)| {
                // Exact `claim_ready` ordering: highest priority first, earliest sequence on tie.
                items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                let deque = items.into_iter().map(|(_, _, jid, p)| (jid, p)).collect();
                (q, deque)
            })
            .collect();

        Self {
            active_owned_files,
            state_by_job_id,
            waiting_by_queue,
        }
    }

    /// Evaluates a specific candidate job against frozen bots, upstream DAG dependencies, and active file scopes.
    fn evaluate_candidate(
        &self,
        cand_job_id: &str,
        cand: &BotJobPayload,
        frozen_bots: &BTreeSet<String>,
    ) -> WavefrontAdmission {
        if frozen_bots.contains(&cand.bot_id) {
            return WavefrontAdmission::DeferFrozenBot;
        }
        // 1. Upstream MEOW Job-DAG dependency gate (`G155`).
        for dep_id in &cand.depends_on_job_ids {
            match self.state_by_job_id.get(dep_id) {
                Some(QueueJobState::Completed) => {}
                _ => return WavefrontAdmission::DeferUpstreamDependency,
            }
        }
        // 2. Disjoint file-scope conflict avoidance (`G156`).
        if !cand.owned_files.is_empty() {
            let cand_paths: Vec<std::path::PathBuf> = cand
                .owned_files
                .iter()
                .map(std::path::PathBuf::from)
                .collect();
            for (owner_job_id, owner_bot, active_path) in &self.active_owned_files {
                let is_self = match owner_job_id.as_deref() {
                    Some(oid) => oid == cand_job_id,
                    None => owner_bot == &cand.bot_id,
                };
                if is_self {
                    continue;
                }
                let active_slice = [std::path::PathBuf::from(active_path)];
                if paths_overlap(&cand_paths, &active_slice) {
                    return WavefrontAdmission::DeferFileConflict;
                }
            }
        }
        WavefrontAdmission::Admit
    }

    /// Evaluates whether the head waiting job of `queue_name` can safely enter the parallel wavefront.
    pub fn evaluate_queue(
        &self,
        queue_name: &str,
        frozen_bots: &BTreeSet<String>,
    ) -> WavefrontAdmission {
        let Some((head_job_id, head)) = self.waiting_by_queue.get(queue_name).and_then(VecDeque::front) else {
            return WavefrontAdmission::Admit;
        };
        self.evaluate_candidate(head_job_id, head, frozen_bots)
    }

    /// Non-HOL-blocking wavefront selector: scans up to `max_scan` waiting jobs in `queue_name`
    /// so a blocked head job never stalls independent ready jobs queued behind it.
    pub fn find_admissible_in_queue(
        &self,
        queue_name: &str,
        frozen_bots: &BTreeSet<String>,
        max_scan: usize,
    ) -> Result<Option<usize>, WavefrontAdmission> {
        let Some(deque) = self.waiting_by_queue.get(queue_name) else {
            return Ok(None);
        };
        if deque.is_empty() {
            return Ok(None);
        }
        let mut first_defer = WavefrontAdmission::Admit;
        for (idx, (jid, payload)) in deque.iter().take(max_scan.max(1)).enumerate() {
            match self.evaluate_candidate(jid, payload, frozen_bots) {
                WavefrontAdmission::Admit => return Ok(Some(idx)),
                defer => {
                    if idx == 0 {
                        first_defer = defer;
                    }
                    if defer == WavefrontAdmission::DeferFrozenBot {
                        return Err(defer);
                    }
                }
            }
        }
        Err(first_defer)
    }

    /// Pops the freshly claimed job at `index` and records its `owned_files` into the wavefront.
    pub fn record_claimed_at(&mut self, queue_name: &str, index: usize) {
        if let Some(deque) = self.waiting_by_queue.get_mut(queue_name) {
            if let Some((job_id, payload)) = deque.remove(index) {
                for f in payload.owned_files {
                    self.active_owned_files.push((Some(job_id.clone()), payload.bot_id.clone(), f));
                }
            }
        }
    }

    /// Pops the freshly claimed head job and records its `owned_files` into the wavefront so
    /// the VERY NEXT waiting job in the SAME queue immediately avoids overlapping scopes.
    pub fn record_claimed(&mut self, queue_name: &str) {
        self.record_claimed_at(queue_name, 0);
    }
}

/// Releases all `file:*` / `file#*` locks owned by `bot:{bot_id}` once that bot has no other
/// active live job run in `active_live_bots`, preventing 120s lingering orphan locks after completion,
/// failure, or graceful shutdown.
pub fn release_idle_bot_file_locks(
    queue: &dyn IJobQueue,
    active_live_bots: &BTreeSet<String>,
    bot_id: &str,
) -> usize {
    if active_live_bots.contains(bot_id) {
        return 0;
    }
    let owner = format!("bot:{bot_id}");
    let mut released = 0usize;
    for lock in queue.list_locks() {
        if lock.owner != owner
            || !(lock.resource.starts_with("file:") || lock.resource.starts_with("file#"))
        {
            continue;
        }
        if queue.release_lock(&lock.resource, &owner, &lock.token).unwrap_or(false) {
            released += 1;
        }
    }
    released
}
