// [LAYER: DOMAIN]
//! Pure BroccoliQueue-aligned job scheduling, backoff, health, and policy types (0% I/O).

use serde::{Deserialize, Serialize};

/// Canonical job lifecycle state machine (matching BroccoliQueue's at-least-once semantics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueJobState {
    Waiting,
    Delayed,
    Active,
    Completed,
    Failed,
    Cancelled,
}

impl QueueJobState {
    pub const ALL: [Self; 6] = [
        Self::Waiting,
        Self::Delayed,
        Self::Active,
        Self::Completed,
        Self::Failed,
        Self::Cancelled,
    ];

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }

    pub fn is_pending(self) -> bool {
        matches!(self, Self::Waiting | Self::Delayed)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Delayed => "delayed",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "waiting" => Some(Self::Waiting),
            "delayed" => Some(Self::Delayed),
            "active" => Some(Self::Active),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" | "canceled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// Retry delay progression strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueBackoffKind {
    Fixed,
    Exponential,
}

/// Queue persistence & operational health status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueHealthStatus {
    Starting,
    Healthy,
    Degraded,
    Closing,
    Stopped,
}

/// Fixed or exponential backoff with optional deterministic jitter (0..=50%).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueBackoffOptions {
    #[serde(rename = "type")]
    pub kind: QueueBackoffKind,
    pub delay_ms: u64,
    #[serde(default = "default_max_backoff_delay_ms")]
    pub max_delay_ms: u64,
    #[serde(default)]
    pub jitter_pct: u8,
}

fn default_max_backoff_delay_ms() -> u64 {
    60_000
}

impl Default for QueueBackoffOptions {
    fn default() -> Self {
        Self {
            kind: QueueBackoffKind::Exponential,
            delay_ms: 1_000,
            max_delay_ms: 60_000,
            jitter_pct: 10,
        }
    }
}

impl QueueBackoffOptions {
    /// Computes deterministic retry delay for `attempts_made` (>= 1) using `seed` for jitter.
    pub fn compute_delay_ms(&self, attempts_made: u32, seed: u64) -> u64 {
        let exp = attempts_made.saturating_sub(1).min(30);
        let mult: u64 = match self.kind {
            QueueBackoffKind::Fixed => 1,
            QueueBackoffKind::Exponential => 1u64.checked_shl(exp).unwrap_or(u64::MAX),
        };
        let base = self.delay_ms.saturating_mul(mult).min(self.max_delay_ms);
        let jitter_pct = self.jitter_pct.min(50) as u64;
        if jitter_pct == 0 || base == 0 {
            return base;
        }
        let max_jitter = base.saturating_mul(jitter_pct) / 100;
        if max_jitter == 0 {
            return base;
        }
        let offset = seed % (max_jitter + 1);
        base.saturating_add(offset).min(self.max_delay_ms)
    }
}

/// Per-job scheduling, retry, deduplication, and fair-grouping options.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueJobOptions {
    /// Higher priority executes first; equal priorities keep strict FIFO sequence order.
    #[serde(default)]
    pub priority: i32,
    /// Delay execution by this many milliseconds.
    #[serde(default)]
    pub delay_ms: u64,
    /// Total attempts including the initial run (1..=1000).
    #[serde(default = "default_attempts")]
    pub attempts: u32,
    /// Retry backoff policy.
    #[serde(default)]
    pub backoff: QueueBackoffOptions,
    /// Stable deduplication key scoped to `(namespace, queue_name, idempotency_key)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    /// Optional logical tenant/lane group key for fair scheduling visibility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_key: Option<String>,
}

fn default_attempts() -> u32 {
    1
}

impl Default for QueueJobOptions {
    fn default() -> Self {
        Self {
            priority: 0,
            delay_ms: 0,
            attempts: 1,
            backoff: QueueBackoffOptions::default(),
            idempotency_key: None,
            group_key: None,
        }
    }
}

/// Bounds, retention, anti-starvation aging, and durability policy for `BroccoliJobQueue`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuePolicy {
    pub namespace: String,
    pub retention_ms: u64,
    pub max_job_data_bytes: usize,
    pub max_job_result_bytes: usize,
    pub max_bulk_items: usize,
    pub max_bulk_bytes: usize,
    pub max_recent_window: usize,
    pub maintenance_batch_size: usize,
    /// Waiting jobs older than this interval gain +1 effective priority per interval (0 = disabled).
    pub aging_boost_interval_ms: u64,
    /// Maximum priority boost granted by starvation-prevention aging.
    pub max_aging_boost: i32,
}

impl Default for QueuePolicy {
    fn default() -> Self {
        Self {
            namespace: "heav3ns_broccoli".to_string(),
            retention_ms: 7 * 24 * 60 * 60 * 1_000,
            max_job_data_bytes: 1_048_576,
            max_job_result_bytes: 1_048_576,
            max_bulk_items: 1_000,
            max_bulk_bytes: 16_777_216,
            max_recent_window: 12_000,
            maintenance_batch_size: 5_000,
            aging_boost_interval_ms: 30_000,
            max_aging_boost: 8,
        }
    }
}
