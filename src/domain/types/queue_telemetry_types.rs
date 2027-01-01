// [LAYER: DOMAIN]
//! O(1) queue counters, per-queue summaries, and holistic runtime overview telemetry.

use crate::domain::types::queue_lock_types::QueueLatencyPercentiles;
use crate::domain::types::queue_types::{QueueHealthStatus, QueueJobState};
use serde::{Deserialize, Serialize};

/// Exact per-state job counts maintained in O(1) on every state transition.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueStateCounts {
    pub waiting: usize,
    pub delayed: usize,
    pub active: usize,
    pub completed: usize,
    pub failed: usize,
    pub cancelled: usize,
}

impl QueueStateCounts {
    pub fn adjust(&mut self, state: QueueJobState, delta: isize) {
        let slot = match state {
            QueueJobState::Waiting => &mut self.waiting,
            QueueJobState::Delayed => &mut self.delayed,
            QueueJobState::Active => &mut self.active,
            QueueJobState::Completed => &mut self.completed,
            QueueJobState::Failed => &mut self.failed,
            QueueJobState::Cancelled => &mut self.cancelled,
        };
        if delta >= 0 {
            *slot = slot.saturating_add(delta as usize);
        } else {
            *slot = slot.saturating_sub(delta.unsigned_abs());
        }
    }

    pub fn add_assign(&mut self, other: &Self) {
        self.waiting = self.waiting.saturating_add(other.waiting);
        self.delayed = self.delayed.saturating_add(other.delayed);
        self.active = self.active.saturating_add(other.active);
        self.completed = self.completed.saturating_add(other.completed);
        self.failed = self.failed.saturating_add(other.failed);
        self.cancelled = self.cancelled.saturating_add(other.cancelled);
    }

    pub fn total(&self) -> usize {
        self.waiting
            + self.delayed
            + self.active
            + self.completed
            + self.failed
            + self.cancelled
    }
}

/// Summary descriptor for one named queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSummary {
    pub name: String,
    pub paused: bool,
    pub created_at_ms: u64,
    pub counts: QueueStateCounts,
}

/// Holistic BroccoliQueue overview snapshot served to HUD, CLI, and `queue.overview` RPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueOverview {
    pub namespace: String,
    pub status: QueueHealthStatus,
    pub started_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_persistence_failure_at_ms: Option<u64>,
    pub queues: Vec<QueueSummary>,
    pub totals: QueueStateCounts,
    pub total_enqueued: u64,
    pub total_completed: u64,
    pub total_failed: u64,
    pub total_retried: u64,
    pub total_leases_recovered: u64,
    pub total_pruned: u64,
    pub heap_compactions: u64,
    pub aging_promotions: u64,
    pub ewma_claim_us: u64,
    pub enqueue_latency: QueueLatencyPercentiles,
    pub claim_latency: QueueLatencyPercentiles,
    pub active_locks: usize,
    pub wal_pending_ops: u64,
    pub wal_checkpoints: u64,
    pub coalesced_writes: u64,
}
