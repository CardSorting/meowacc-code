// [LAYER: CORE]
//! Pre-Execution Zero-Compute Ephemeral Recall Short-Circuit Gate:
//! Intercepts strictly read-only, deterministic-surface ephemeral recalls (`browser_use(snapshot)`,
//! `computer_use(capture|observe)`, `list_dir`, `grep_search`, etc.) BEFORE burning CDP IPC,
//! macOS Accessibility crawls, screenshots, or disk I/O when a fresh unmutated
//! `EphemeralTraceDigest` already exists in the session's `EphemeralTraceNursery`.
//!
//! Safety Invariant (Read-After-Write Causality):
//! - Never short-circuits if `forceRefresh` / `force` is set.
//! - Never short-circuits if ANY non-ephemeral / potentially mutating call precedes this call in
//!   the same tool batch (ensures strict sequential read-after-write visibility).
//! - Never short-circuits past the surface's wall-clock freshness ceiling (`5s` for live CUA UI,
//!   `25s` for local workspace probes) or after `last_mutating_round` advances.

use crate::core::session_store::SessionStore;
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::ephemeral_trace::preflight_ephemeral_recall_key;
use serde_json::json;

/// Partition result from the Pre-Execution Ephemeral Recall Short-Circuit Gate.
pub struct PreflightBatchPartition {
    /// Pre-filled `ToolExecutionRecord` slots for 0ms short-circuited recalls (`None` = execute live).
    pub slots: Vec<Option<ToolExecutionRecord>>,
    /// Remaining calls that MUST execute live, paired with their original batch index.
    pub live_calls: Vec<(usize, ScheduledToolCall)>,
    /// Number of calls served in 0ms from `EphemeralTraceNursery` (zero IPC/OS/disk compute).
    pub short_circuited: usize,
}

impl PreflightBatchPartition {
    /// Merges live-executed `ToolExecutionRecord`s back into original batch order alongside
    /// 0ms preflight short-circuited slots.
    pub fn merge_live_results(mut self, live_recs: Vec<ToolExecutionRecord>) -> Vec<ToolExecutionRecord> {
        for ((idx, _), rec) in self.live_calls.into_iter().zip(live_recs.into_iter()) {
            if idx < self.slots.len() {
                self.slots[idx] = Some(rec);
            }
        }
        self.slots.into_iter().flatten().collect()
    }
}

/// Evaluates `scheduled_calls` against `sess.ephemeral_nursery()` BEFORE tool execution.
pub fn preflight_short_circuit_calls(
    sess: &mut SessionStore,
    scheduled_calls: &[ScheduledToolCall],
    now_ms: u64,
) -> PreflightBatchPartition {
    let mut slots: Vec<Option<ToolExecutionRecord>> = vec![None; scheduled_calls.len()];
    let mut live_calls: Vec<(usize, ScheduledToolCall)> = Vec::with_capacity(scheduled_calls.len());
    let mut short_circuited = 0usize;
    let mut saw_non_ephemeral = false;

    for (idx, call) in scheduled_calls.iter().enumerate() {
        if saw_non_ephemeral {
            live_calls.push((idx, call.clone()));
            continue;
        }
        let Some((canon_tool, surface_key, max_age_ms)) =
            preflight_ephemeral_recall_key(&call.name, &call.args)
        else {
            // Sequential causality barrier: once a potentially mutating or non-ephemeral tool
            // appears in this batch, all subsequent calls execute live!
            saw_non_ephemeral = true;
            live_calls.push((idx, call.clone()));
            continue;
        };
        if let Some(digest) = sess
            .ephemeral_nursery()
            .lookup_fresh_unmutated_digest(&canon_tool, &surface_key, now_ms, max_age_ms)
        {
            sess.ephemeral_nursery_mut()
                .record_zero_compute_short_circuit();
            short_circuited = short_circuited.saturating_add(1);
            let payload = json!({
                "ok": true,
                "ephemeralFastDigestHit": true,
                "zeroComputeShortCircuit": true,
                "unchangedRedundantSnapshot": true,
                "surfaceKey": digest.surface_key,
                "url": digest.url,
                "stateHash": digest.state_hash,
                "focusTrap": digest.focus_trap,
                "activeFocus": digest.active_focus,
                "controlsCount": digest.controls_count,
                "keyAnchors": digest.key_anchors,
                "summary": digest.summary,
                "ingestedRound": digest.ingested_round,
                "note": "Unchanged since last observation (zero world mutations). Served in 0ms from Ephemeral Fast-Digest without re-probing; pass forceRefresh:true to force a live scan."
            });
            slots[idx] = Some(ToolExecutionRecord {
                name: call.name.clone(),
                call_id: Some(call.id.clone()),
                args: Some(call.args.clone()),
                output: payload,
                success: true,
                denied: Some(false),
                output_limited: None,
                error: None,
                duration_ms: 0,
            });
        } else {
            live_calls.push((idx, call.clone()));
        }
    }

    PreflightBatchPartition {
        slots,
        live_calls,
        short_circuited,
    }
}
