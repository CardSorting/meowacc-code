// [LAYER: DOMAIN]
//! Producer batch item, leased claim token wrapper, and paginated job query types.

use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::queue_types::{QueueJobOptions, QueueJobState};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Single job entry submitted via `add_bulk()`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueAddItem {
    pub queue_name: String,
    pub data: Value,
    #[serde(default)]
    pub options: QueueJobOptions,
}

/// Leased claim handed to a worker along with its unpredictable fencing `token`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueClaimedJob {
    pub job: QueueJobRecord,
    pub token: String,
}

/// Bounded paginated inspection filter for `list_jobs()`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueJobQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub states: Option<Vec<QueueJobState>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_id: Option<String>,
}
