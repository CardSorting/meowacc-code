// [LAYER: CORE]
//! Single-pass bounded Kanban projection over `IJobQueue` records and live fenced resource locks,
//! plus `project.tasks.*` compatibility adapter (`G7`, `G9`).

use crate::domain::interfaces::{IBotRosterStore, IJobQueue};
use crate::domain::types::bot_kanban_types::{
    BotKanbanCard, BotKanbanColumn, BotKanbanSnapshot, PendingJobReviewMeta,
    MAX_KANBAN_CARDS_PER_SNAPSHOT, MAX_KANBAN_SUMMARY_CHARS, MAX_KANBAN_TITLE_CHARS,
};
use crate::domain::types::bot_types::{
    BotJobPayload, BOT_GUI_LOCK_RESOURCE, BOT_GUI_QUEUE_NAME,
};
use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::queue_ops_types::QueueJobQuery;
use crate::domain::types::queue_types::QueueJobState;
use serde_json::{json, Value};
use std::collections::HashMap;

fn clip_chars(raw: &str, max: usize) -> String {
    raw.trim().chars().take(max).collect()
}

/// Maps a durable `QueueJobRecord` + optional live review entry into a bounded Kanban card.
pub fn project_job_to_kanban_card(
    job: &QueueJobRecord,
    bot_names: &HashMap<String, String>,
    review_meta: Option<&PendingJobReviewMeta>,
) -> BotKanbanCard {
    let parsed_payload = serde_json::from_value::<BotJobPayload>(job.data.clone()).ok();
    let bot_id = parsed_payload
        .as_ref()
        .map(|p| p.bot_id.clone())
        .or_else(|| {
            job.group_key
                .as_deref()
                .and_then(|g| g.strip_prefix("bot:"))
                .map(str::to_string)
        })
        .unwrap_or_else(|| "general-operator".to_string());
    let bot_name = bot_names
        .get(&bot_id)
        .cloned()
        .unwrap_or_else(|| bot_id.clone());
    let title = parsed_payload
        .as_ref()
        .map(|p| clip_chars(&p.title, MAX_KANBAN_TITLE_CHARS))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            job.data
                .get("title")
                .and_then(Value::as_str)
                .map(|s| clip_chars(s, MAX_KANBAN_TITLE_CHARS))
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| format!("Job {}", &job.id[..job.id.len().min(12)]));

    let requires_gui = parsed_payload
        .as_ref()
        .map(|p| p.requires_gui)
        .unwrap_or_else(|| job.queue_name == BOT_GUI_QUEUE_NAME);

    let column = match job.state {
        QueueJobState::Waiting | QueueJobState::Delayed => BotKanbanColumn::Backlog,
        QueueJobState::Active => {
            if review_meta.is_some() {
                BotKanbanColumn::Review
            } else {
                BotKanbanColumn::InProgress
            }
        }
        QueueJobState::Failed => BotKanbanColumn::Review,
        QueueJobState::Completed | QueueJobState::Cancelled => BotKanbanColumn::Done,
    };

    let mut tags: Vec<String> = parsed_payload
        .as_ref()
        .map(|p| p.tags.iter().take(8).map(|t| clip_chars(t, 40)).collect())
        .unwrap_or_default();
    if requires_gui && !tags.iter().any(|t| t == "gui") {
        tags.push("gui".to_string());
    }
    if parsed_payload
        .as_ref()
        .and_then(|p| p.routine_id.as_ref())
        .is_some()
        && !tags.iter().any(|t| t == "routine")
    {
        tags.push("routine".to_string());
    }

    let summary = review_meta
        .map(|r| clip_chars(&r.summary, MAX_KANBAN_SUMMARY_CHARS))
        .or_else(|| {
            job.return_value.as_ref().and_then(|v| {
                v.get("summary")
                    .or_else(|| v.get("reply"))
                    .and_then(Value::as_str)
                    .map(|s| clip_chars(s, MAX_KANBAN_SUMMARY_CHARS))
                    .filter(|s| !s.is_empty())
            })
        });

    let last_error = job
        .last_error
        .as_ref()
        .map(|e| clip_chars(&e.message, MAX_KANBAN_SUMMARY_CHARS));

    BotKanbanCard {
        id: job.id.clone(),
        queue_name: job.queue_name.clone(),
        bot_id,
        bot_name,
        title,
        column,
        queue_state: job.state,
        priority: job.priority,
        requires_gui,
        workspace_path: parsed_payload.as_ref().and_then(|p| p.workspace_path.clone()),
        tags,
        attempts_made: job.attempts_made,
        max_attempts: job.max_attempts,
        created_at_ms: job.created_at_ms,
        updated_at_ms: job.updated_at_ms,
        available_at_ms: job.available_at_ms,
        lease_expires_at_ms: job.lease_expires_at_ms,
        pending_approval_id: review_meta.map(|r| r.approval_id.clone()),
        routine_id: parsed_payload.as_ref().and_then(|p| p.routine_id.clone()),
        repeat_interval_ms: parsed_payload.as_ref().and_then(|p| p.repeat_interval_ms),
        summary,
        last_error,
        mission_id: parsed_payload.as_ref().and_then(|p| p.mission_id.clone()),
        phase_id: parsed_payload.as_ref().and_then(|p| p.phase_id.clone()),
        milestone_id: parsed_payload.as_ref().and_then(|p| p.milestone_id.clone()),
        handed_off_from_bot_id: parsed_payload
            .as_ref()
            .and_then(|p| p.handed_off_from_bot_id.clone()),
        owned_files: parsed_payload
            .as_ref()
            .map(|p| p.owned_files.iter().take(8).cloned().collect())
            .unwrap_or_default(),
        is_arbiter_gate: parsed_payload.as_ref().is_some_and(|p| p.is_arbiter_gate),
        is_ceo_closeout: parsed_payload.as_ref().is_some_and(|p| p.is_ceo_closeout),
        depends_on_job_ids: parsed_payload
            .as_ref()
            .map(|p| p.depends_on_job_ids.iter().take(12).cloned().collect())
            .unwrap_or_default(),
        blocked_by_job_ids: Vec::new(),
    }
}

/// Query parameters for building a bounded `BotKanbanSnapshot`.
pub struct KanbanSnapshotQuery<'a> {
    pub revision: u64,
    pub bot_filter: Option<&'a str>,
    pub offset: usize,
    pub limit: usize,
    pub human_override_active: bool,
}

/// Builds a bounded, single-pass `BotKanbanSnapshot` directly from `IJobQueue` + `IBotRosterStore`.
pub fn build_kanban_snapshot(
    queue: &dyn IJobQueue,
    roster: &dyn IBotRosterStore,
    in_review: &HashMap<String, PendingJobReviewMeta>,
    query: KanbanSnapshotQuery<'_>,
) -> BotKanbanSnapshot {
    let KanbanSnapshotQuery {
        revision,
        bot_filter,
        offset,
        limit,
        human_override_active,
    } = query;
    let cap = limit.clamp(1, MAX_KANBAN_CARDS_PER_SNAPSHOT);
    let bots = roster.list_bots();
    let bot_names: HashMap<String, String> = bots.into_iter().map(|b| (b.id, b.name)).collect();

    let records = queue
        .list_job_records(&QueueJobQuery {
            queue_name: None,
            states: None,
            limit: Some(MAX_KANBAN_CARDS_PER_SNAPSHOT),
            offset: Some(0),
            before_id: None,
        })
        .unwrap_or_default();

    let state_by_id: HashMap<&str, QueueJobState> = records
        .iter()
        .map(|r| (r.id.as_str(), r.state))
        .collect();
    let mut all_cards: Vec<BotKanbanCard> = records
        .iter()
        .map(|rec| {
            let mut card = project_job_to_kanban_card(rec, &bot_names, in_review.get(&rec.id));
            if !card.depends_on_job_ids.is_empty() && !card.queue_state.is_terminal() {
                card.blocked_by_job_ids = card
                    .depends_on_job_ids
                    .iter()
                    .filter(|dep| {
                        state_by_id
                            .get(dep.as_str())
                            .is_none_or(|st| *st != QueueJobState::Completed)
                    })
                    .cloned()
                    .collect();
            }
            card
        })
        .filter(|card| match bot_filter {
            Some(f) if !f.trim().is_empty() => card.bot_id == f.trim(),
            _ => true,
        })
        .collect();
    // Deterministic urgency ordering so Review & InProgress work is never buried by old Done cards.
    all_cards.sort_by(|a, b| {
        let rank = |col: BotKanbanColumn| -> u8 {
            match col {
                BotKanbanColumn::Review => 0,
                BotKanbanColumn::InProgress => 1,
                BotKanbanColumn::Backlog => 2,
                BotKanbanColumn::Done => 3,
            }
        };
        rank(a.column)
            .cmp(&rank(b.column))
            .then_with(|| b.priority.cmp(&a.priority))
            .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
    });

    let total = all_cards.len();
    let start = offset.min(total);
    let end = (start + cap).min(total);
    let page: Vec<BotKanbanCard> = all_cards.drain(start..end).collect();
    let next_offset = start + page.len();
    let limited = total > page.len();

    let locks = queue.list_locks();
    let gui_lock_holder = locks
        .iter()
        .find(|l| l.resource == BOT_GUI_LOCK_RESOURCE)
        .cloned();
    let ov = queue.overview();
    let gui_queue_paused = ov
        .queues
        .iter()
        .find(|q| q.name == BOT_GUI_QUEUE_NAME)
        .is_some_and(|q| q.paused);

    BotKanbanSnapshot {
        revision,
        total,
        offset: start,
        next_offset,
        limited,
        gui_queue_paused,
        human_override_active,
        gui_lock_holder,
        locks,
        cards: page,
    }
}

/// Projects `BotKanbanSnapshot` into the exact wire format consumed by `ProjectTaskBoard.swift`
/// (`project.tasks.list`), replacing the legacy empty stub in `stdio_worker_extended.rs` (`G9`).
pub fn kanban_snapshot_to_project_tasks_json(snap: &BotKanbanSnapshot) -> Value {
    let tasks: Vec<Value> = snap
        .cards
        .iter()
        .take(100)
        .map(|c| {
            let status = match c.column {
                BotKanbanColumn::Backlog => {
                    if c.queue_state == QueueJobState::Delayed {
                        "ready"
                    } else {
                        "backlog"
                    }
                }
                BotKanbanColumn::InProgress => "in_progress",
                BotKanbanColumn::Review => "review",
                BotKanbanColumn::Done => {
                    if c.queue_state == QueueJobState::Cancelled {
                        "canceled"
                    } else {
                        "done"
                    }
                }
            };
            json!({
                "board": c.queue_name,
                "boardTitle": if c.requires_gui { "Shared Mac GUI" } else { "Bot Queue" },
                "id": c.id,
                "title": c.title,
                "status": status,
                "owner": c.bot_name,
                "tags": c.tags.iter().take(12).cloned().collect::<Vec<_>>()
            })
        })
        .collect();
    let count = tasks.len();
    let next_offset = snap.offset + count;
    json!({
        "revision": snap.revision,
        "total": snap.total,
        "offset": snap.offset,
        "nextOffset": next_offset,
        "limited": snap.total > count,
        "tasks": tasks
    })
}
