// [LAYER: CORE]
//! Bounded, monotonic, secret-redacted multi-bot activity ledger surviving job completion & handoffs.
//! Powers incremental `sinceActivitySeq` (`tail -f`) cursors in MCP `heav3ns_wait_for_bots` and `heav3ns://activity`.

use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::secret_redactor::DeterministicSecretRedactor;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const MAX_BOT_ACTIVITY_LOG_ENTRIES: usize = 128;

/// Compacts raw multi-line text or embedded provider JSON errors (e.g. `HTTP 401: { "error": { "message": "..." } }`)
/// into a single-line, secret-redacted string bounded to `160` characters for crisp progress telemetry.
pub fn compact_activity_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let extracted = if let Some(idx) = trimmed.find('{') {
        let prefix = trimmed[..idx].trim();
        let json_slice = &trimmed[idx..];
        let parsed = serde_json::from_str::<serde_json::Value>(json_slice).ok().or_else(|| {
            json_slice.rfind('}').and_then(|end| serde_json::from_str::<serde_json::Value>(&json_slice[..=end]).ok())
        });
        if let Some(val) = parsed {
            let msg = val
                .pointer("/error/message")
                .or_else(|| val.get("message"))
                .or_else(|| val.get("error").filter(|v| v.is_string()))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            match (prefix.is_empty(), msg) {
                (false, Some(m)) => format!("{prefix} {m}"),
                (true, Some(m)) => m.to_string(),
                _ => trimmed.to_string(),
            }
        } else {
            trimmed.to_string()
        }
    } else {
        trimmed.to_string()
    };
    let single_line = extracted.split_whitespace().collect::<Vec<_>>().join(" ");
    DeterministicSecretRedactor::redact(&single_line)
        .chars()
        .take(160)
        .collect()
}

/// Single durable-in-memory causal activity milestone emitted by a bot or governor transition.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BotActivityRecord {
    pub seq: u64,
    pub at_ms: u64,
    pub job_id: String,
    pub bot_id: String,
    pub kind: String,
    pub phase: String,
    pub activity: String,
}

/// Thread-safe bounded ring buffer with monotonic sequence numbers for incremental tailing.
pub struct BotActivityLog {
    next_seq: AtomicU64,
    evicted_through_seq: AtomicU64,
    entries: Mutex<VecDeque<BotActivityRecord>>,
}

impl Default for BotActivityLog {
    fn default() -> Self {
        Self {
            next_seq: AtomicU64::new(0),
            evicted_through_seq: AtomicU64::new(0),
            entries: Mutex::new(VecDeque::with_capacity(MAX_BOT_ACTIVITY_LOG_ENTRIES)),
        }
    }
}

impl BotActivityLog {
    pub fn latest_seq(&self) -> u64 {
        self.next_seq.load(Ordering::Acquire)
    }

    /// Appends a secret-redacted, bounded activity milestone and returns its monotonic sequence number.
    /// Consecutive identical `(job_id, kind, phase, activity)` events update in place so noisy ticks
    /// never evict earlier meaningful milestones.
    pub fn record(&self, job_id: &str, bot_id: &str, kind: &str, phase: &str, activity: &str) -> u64 {
        let seq = self.next_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let at_ms = now_ms();
        let safe_phase: String = phase.trim().chars().take(32).collect();
        let safe_act = compact_activity_text(activity);
        let mut ring = lock_unpoison(&self.entries);
        if let Some(last) = ring.back_mut() {
            if last.job_id == job_id
                && last.kind == kind
                && last.phase == safe_phase
                && last.activity == safe_act
            {
                last.seq = seq;
                last.at_ms = at_ms;
                return seq;
            }
        }
        if ring.len() >= MAX_BOT_ACTIVITY_LOG_ENTRIES {
            if let Some(evicted) = ring.pop_front() {
                self.evicted_through_seq.fetch_max(evicted.seq, Ordering::Release);
            }
        }
        ring.push_back(BotActivityRecord {
            seq,
            at_ms,
            job_id: job_id.to_string(),
            bot_id: bot_id.to_string(),
            kind: kind.to_string(),
            phase: safe_phase,
            activity: safe_act,
        });
        seq
    }

    /// Returns strictly incremental records with `seq > since_seq` (capped to `limit`).
    pub fn since(&self, since_seq: u64, limit: usize) -> Vec<BotActivityRecord> {
        self.since_with_meta(since_seq, limit).0
    }

    /// Returns `(records, dropped_count)` for `seq > since_seq`, accurately reporting any
    /// milestones evicted by the bounded ring or omitted by `limit`.
    pub fn since_with_meta(&self, since_seq: u64, limit: usize) -> (Vec<BotActivityRecord>, usize) {
        let cap = limit.clamp(1, MAX_BOT_ACTIVITY_LOG_ENTRIES);
        let ring = lock_unpoison(&self.entries);
        let matching: Vec<BotActivityRecord> = ring
            .iter()
            .filter(|r| r.seq > since_seq)
            .cloned()
            .collect();
        let evicted_to = self.evicted_through_seq.load(Ordering::Acquire);
        let ring_evicted = evicted_to.saturating_sub(since_seq) as usize;
        if matching.len() > cap {
            let omitted = matching.len() - cap;
            (matching[omitted..].to_vec(), ring_evicted.saturating_add(omitted))
        } else {
            (matching, ring_evicted)
        }
    }

    /// Returns the most recent `limit` records in chronological order.
    pub fn recent(&self, limit: usize) -> Vec<BotActivityRecord> {
        self.since(0, limit)
    }
}
