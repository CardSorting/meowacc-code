// [LAYER: DOMAIN]
//! Job record, bounded error history, and lightweight summary representations for `BroccoliJobQueue`.

use crate::domain::types::queue_types::{QueueBackoffOptions, QueueJobState};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_QUEUE_ERROR_MESSAGE_BYTES: usize = 8_192;
pub const MAX_QUEUE_ERROR_HISTORY: usize = 5;

/// Structured, bounded failure diagnostic retained per attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueJobError {
    pub name: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub at_ms: u64,
    pub attempt: u32,
}

impl QueueJobError {
    pub fn bounded(name: &str, message: &str, code: Option<String>, at_ms: u64, attempt: u32) -> Self {
        let clean_name: String = name.chars().take(256).collect();
        let clean_msg: String = message.chars().take(MAX_QUEUE_ERROR_MESSAGE_BYTES).collect();
        let clean_code = code.map(|c| c.chars().take(256).collect());
        Self {
            name: if clean_name.is_empty() {
                "Error".to_string()
            } else {
                clean_name
            },
            message: if clean_msg.is_empty() {
                "Job handler failed".to_string()
            } else {
                clean_msg
            },
            code: clean_code,
            at_ms,
            attempt,
        }
    }
}

/// Complete job record persisted in binary JSONB state. Public views strip `lock_token` so
/// external observers can never forge worker fencing acknowledgements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueJobRecord {
    pub id: String,
    pub queue_name: String,
    pub data: Value,
    pub state: QueueJobState,
    pub priority: i32,
    pub sequence: u64,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub available_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub processed_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at_ms: Option<u64>,
    pub attempts_made: u32,
    pub max_attempts: u32,
    pub backoff: QueueBackoffOptions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease_expires_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<QueueJobError>,
    #[serde(default)]
    pub error_history: Vec<QueueJobError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_key: Option<String>,
}

impl QueueJobRecord {
    /// Returns a safe copy with internal fencing token stripped.
    pub fn to_public(&self) -> Self {
        let mut copy = self.clone();
        copy.lock_token = None;
        copy
    }

    /// Returns a compact list-view summary omitting potentially large `data`/`return_value` payloads
    /// (matching BroccoliQueue's hardening fix #3).
    pub fn to_summary(&self) -> QueueJobSummary {
        QueueJobSummary {
            id: self.id.clone(),
            queue_name: self.queue_name.clone(),
            state: self.state,
            priority: self.priority,
            sequence: self.sequence,
            created_at_ms: self.created_at_ms,
            updated_at_ms: self.updated_at_ms,
            available_at_ms: self.available_at_ms,
            finished_at_ms: self.finished_at_ms,
            attempts_made: self.attempts_made,
            max_attempts: self.max_attempts,
            worker_id: self.worker_id.clone(),
            lease_expires_at_ms: self.lease_expires_at_ms,
            idempotency_key: self.idempotency_key.clone(),
            group_key: self.group_key.clone(),
            has_error: self.last_error.is_some(),
        }
    }
}

/// Lightweight summary projection returned by paginated `list_jobs()` queries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueJobSummary {
    pub id: String,
    pub queue_name: String,
    pub state: QueueJobState,
    pub priority: i32,
    pub sequence: u64,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub available_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at_ms: Option<u64>,
    pub attempts_made: u32,
    pub max_attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease_expires_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_key: Option<String>,
    pub has_error: bool,
}
