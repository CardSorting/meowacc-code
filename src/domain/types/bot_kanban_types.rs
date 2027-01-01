// [LAYER: DOMAIN]
//! Bounded single-pass Kanban projection types over `BroccoliJobQueue` jobs and fenced resource
//! locks (`<= 3` structs per file, 0% I/O).

use crate::domain::types::queue_lock_types::QueueResourceLock;
use crate::domain::types::queue_types::QueueJobState;
use serde::{Deserialize, Serialize};

pub const MAX_KANBAN_CARDS_PER_SNAPSHOT: usize = 200;
pub const MAX_KANBAN_TITLE_CHARS: usize = 200;
pub const MAX_KANBAN_SUMMARY_CHARS: usize = 240;

/// Canonical 4-column Kanban board lanes matching both Studio Home and `ProjectTaskBoard`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotKanbanColumn {
    Backlog,
    InProgress,
    Review,
    Done,
}

impl BotKanbanColumn {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Backlog => "backlog",
            Self::InProgress => "in_progress",
            Self::Review => "review",
            Self::Done => "done",
        }
    }

    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "backlog" | "queued" | "todo" | "ready" | "triage" | "scheduled" => Some(Self::Backlog),
            "in_progress" | "active" | "running" => Some(Self::InProgress),
            "review" | "approval" | "blocked" | "needs_review" => Some(Self::Review),
            "done" | "completed" | "canceled" | "cancelled" | "archived" => Some(Self::Done),
            _ => None,
        }
    }
}

/// Bounded Kanban card projected in a single pass from a `QueueJobRecord` (no raw tool blobs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotKanbanCard {
    pub id: String,
    pub queue_name: String,
    pub bot_id: String,
    pub bot_name: String,
    pub title: String,
    pub column: BotKanbanColumn,
    pub queue_state: QueueJobState,
    pub priority: i32,
    pub requires_gui: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub attempts_made: u32,
    pub max_attempts: u32,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub available_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease_expires_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_approval_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_interval_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handed_off_from_bot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owned_files: Vec<String>,
    #[serde(default)]
    pub is_arbiter_gate: bool,
    #[serde(default)]
    pub is_ceo_closeout: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on_job_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_by_job_ids: Vec<String>,
}

/// Pending human approval metadata tracked for active jobs currently sitting in `Review` (`G7`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingJobReviewMeta {
    pub job_id: String,
    pub bot_id: String,
    pub approval_id: String,
    pub summary: String,
    pub requires_gui: bool,
    pub entered_review_at_ms: u64,
}

/// Authoritative single-RPC snapshot of the Kanban board and live shared-computer locks (`G9`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotKanbanSnapshot {
    pub revision: u64,
    pub total: usize,
    pub offset: usize,
    pub next_offset: usize,
    pub limited: bool,
    pub gui_queue_paused: bool,
    pub human_override_active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gui_lock_holder: Option<QueueResourceLock>,
    pub locks: Vec<QueueResourceLock>,
    pub cards: Vec<BotKanbanCard>,
}
