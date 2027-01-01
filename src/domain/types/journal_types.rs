// [LAYER: DOMAIN]
//! Durable CRC32-framed append-only action event journal domain types (ported from `HEAV3NS-OVER` ADR-0023).

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum JournalWriteOutcome {
    Appended { seq: u64, offset: u64 },
    DuplicateIgnored { seq: u64 },
    Finalized { stream_id: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionEventRecord {
    pub stream_id: String,
    pub seq: u64,
    pub at_ms: u64,
    pub category: String,
    pub action: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalRecoveryReport {
    pub replayed_events: u64,
    pub replayed_finalized_markers: u64,
    pub replayed_duplicates_ignored: u64,
    pub truncated_torn_tail_bytes: u64,
    pub recovered_streams: usize,
    pub unfinalized_streams: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalAuditReport {
    pub valid_event_frames: u64,
    pub valid_finalized_frames: u64,
    pub corrupt_frame_offsets: Vec<u64>,
    pub torn_tail_bytes: u64,
    pub total_appended: u64,
    pub total_duplicates_ignored: u64,
    pub total_streams: usize,
    #[serde(default)]
    pub async_io_errors: u64,
    #[serde(default)]
    pub poisoned: bool,
    #[serde(default)]
    pub last_io_error: Option<String>,
    #[serde(default)]
    pub ram_evicted_events: u64,
}
