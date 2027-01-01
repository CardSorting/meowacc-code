// [LAYER: CORE]
//! Sovereign Multi-Tenant Bot Stream Guard (`G175`–`G180`):
//! - Maintains bounded per-`(bot_id, lane)` SHA-256 hash-chained `TenantStreamEnvelope` ledgers
//! - Enforces fail-closed tenant identity verification before every job & interactive turn
//! - Enforces cross-tenant Kanban card ownership boundaries (preventing specialist hijacking)
//! - Tracks active hermetic ephemeral job lanes separately from interactive user chat lanes

use crate::domain::interfaces::ITenantStreamStore;
use crate::domain::types::autopilot_types::{DEFAULT_ARBITER_BOT_ID, DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::tenant_stream_seal::{canonical_tenant_stream_id, compute_stream_entry_hash, sha256_str_hex, verify_tenant_stream_chain, PersistedTenantStreamEntry, PersistedTenantStreamSnapshot, TenantStreamEnvelope, TenantStreamLane, TENANT_STREAM_GENESIS_HASH};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const MAX_ENVELOPES_PER_STREAM: usize = 128;
const MAX_TRACKED_STREAMS: usize = 128;

#[derive(Debug, Clone)]
struct TenantStreamLedger {
    last_seq: u64,
    last_hash: String,
    envelopes: VecDeque<TenantStreamEnvelope>,
}

impl Default for TenantStreamLedger {
    fn default() -> Self {
        Self {
            last_seq: 0,
            last_hash: TENANT_STREAM_GENESIS_HASH.to_string(),
            envelopes: VecDeque::new(),
        }
    }
}

/// Process-scoped cryptographic stream integrity guard & tenant containment controller (`G179`).
pub struct TenantStreamGuard {
    store: Option<Arc<dyn ITenantStreamStore>>,
    streams: Mutex<BTreeMap<(String, TenantStreamLane), TenantStreamLedger>>,
    persist_lock: Mutex<u64>,
    persist_epoch: AtomicU64,
    persist_flushes: AtomicU64,
    persist_coalesced: AtomicU64,
    active_ephemeral_lanes: Mutex<BTreeSet<String>>,
    total_envelopes_sealed: AtomicU64,
    cross_stream_denials: AtomicU64,
    identity_violations: AtomicU64,
    corrupt_checkpoints_quarantined: AtomicU64,
}

impl Default for TenantStreamGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl TenantStreamGuard {
    pub fn new() -> Self {
        Self::with_store(None)
    }

    /// Opens a `TenantStreamGuard` backed by an optional durable `ITenantStreamStore` (`G182`).
    /// Restores persisted hash chains across restarts and verifies every restored chain on load.
    pub fn with_store(store: Option<Arc<dyn ITenantStreamStore>>) -> Self {
        let mut restored: BTreeMap<(String, TenantStreamLane), TenantStreamLedger> = BTreeMap::new();
        let mut quarantined_count = 0u64;
        let mut restored_envelopes = 0u64;
        if let Some(ref st) = store {
            let (snap, was_quarantined) = st.load_snapshot();
            if was_quarantined {
                quarantined_count = quarantined_count.saturating_add(1);
            }
            for entry in snap.streams.into_iter().take(MAX_TRACKED_STREAMS) {
                if verify_tenant_stream_chain(
                    &entry.tenant_bot_id,
                    entry.stream_lane,
                    &entry.envelopes,
                )
                .is_ok()
                {
                    let trimmed: VecDeque<TenantStreamEnvelope> = if entry.envelopes.len() > MAX_ENVELOPES_PER_STREAM {
                        entry.envelopes[entry.envelopes.len() - MAX_ENVELOPES_PER_STREAM..].iter().cloned().collect()
                    } else {
                        entry.envelopes.into_iter().collect()
                    };
                    let last_seq = trimmed.back().map(|e| e.stream_seq).unwrap_or(entry.last_seq);
                    let last_hash = trimmed.back().map(|e| e.entry_hash.clone()).unwrap_or(entry.last_hash);
                    restored_envelopes = restored_envelopes.saturating_add(last_seq);
                    restored.insert(
                        (entry.tenant_bot_id, entry.stream_lane),
                        TenantStreamLedger { last_seq, last_hash, envelopes: trimmed },
                    );
                } else {
                    quarantined_count = quarantined_count.saturating_add(1);
                }
            }
        }
        Self {
            store,
            streams: Mutex::new(restored),
            persist_lock: Mutex::new(0),
            persist_epoch: AtomicU64::new(0),
            persist_flushes: AtomicU64::new(0),
            persist_coalesced: AtomicU64::new(0),
            active_ephemeral_lanes: Mutex::new(BTreeSet::new()),
            total_envelopes_sealed: AtomicU64::new(restored_envelopes),
            cross_stream_denials: AtomicU64::new(0),
            identity_violations: AtomicU64::new(0),
            corrupt_checkpoints_quarantined: AtomicU64::new(quarantined_count),
        }
    }

    fn build_persisted_snapshot(
        streams: &BTreeMap<(String, TenantStreamLane), TenantStreamLedger>,
    ) -> PersistedTenantStreamSnapshot {
        let entries: Vec<PersistedTenantStreamEntry> = streams
            .iter()
            .map(|((bot_id, lane), ledger)| PersistedTenantStreamEntry {
                tenant_bot_id: bot_id.clone(),
                stream_lane: *lane,
                last_seq: ledger.last_seq,
                last_hash: ledger.last_hash.clone(),
                envelopes: ledger.envelopes.iter().cloned().collect(),
            })
            .collect();
        PersistedTenantStreamSnapshot {
            version: 1,
            streams: entries,
        }
    }

    /// Monotonic, lock-free-during-fsync checkpoint persistence (`G189`):
    /// Releases `self.streams` BEFORE disk I/O and coalesces superseded epochs under `persist_lock`
    /// so concurrent bots never stall on each other's `fsync` or overwrite newer checkpoints.
    fn persist_snapshot_monotonic(&self, epoch: u64, snap: PersistedTenantStreamSnapshot) {
        let Some(ref st) = self.store else {
            return;
        };
        let mut flushed = lock_unpoison(&self.persist_lock);
        if epoch <= *flushed {
            self.persist_coalesced.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if st.save_snapshot(&snap).is_ok() {
            *flushed = epoch;
            self.persist_flushes.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Seals an event into the `(bot_id, lane)` cryptographic hash chain and returns its envelope.
    pub fn seal_event(
        &self,
        bot_id: &str,
        lane: TenantStreamLane,
        job_id: Option<&str>,
        event_kind: &str,
        payload_text: &str,
    ) -> TenantStreamEnvelope {
        let mut streams = lock_unpoison(&self.streams);
        let key = (bot_id.to_string(), lane);
        if !streams.contains_key(&key) && streams.len() >= MAX_TRACKED_STREAMS {
            if let Some(oldest_key) = streams.keys().next().cloned() {
                streams.remove(&oldest_key);
            }
        }
        let ledger = streams.entry(key).or_default();
        let next_seq = ledger.last_seq.saturating_add(1);
        let stream_id = canonical_tenant_stream_id(bot_id, lane, job_id);
        let payload_sha256 = sha256_str_hex(payload_text);
        let prev_hash = ledger.last_hash.clone();
        let entry_hash = compute_stream_entry_hash(
            &prev_hash,
            bot_id,
            lane,
            &stream_id,
            job_id,
            event_kind,
            next_seq,
            &payload_sha256,
        );
        let env = TenantStreamEnvelope {
            tenant_bot_id: bot_id.to_string(),
            stream_lane: lane,
            stream_id,
            job_id: job_id.map(str::to_string),
            event_kind: event_kind.to_string(),
            stream_seq: next_seq,
            payload_sha256,
            prev_hash,
            entry_hash: entry_hash.clone(),
            timestamp_ms: now_ms(),
        };
        ledger.last_seq = next_seq;
        ledger.last_hash = entry_hash;
        if ledger.envelopes.len() >= MAX_ENVELOPES_PER_STREAM {
            ledger.envelopes.pop_front();
        }
        ledger.envelopes.push_back(env.clone());
        self.total_envelopes_sealed.fetch_add(1, Ordering::Relaxed);
        let to_persist = if self.store.is_some() {
            let epoch = self.persist_epoch.fetch_add(1, Ordering::SeqCst) + 1;
            Some((epoch, Self::build_persisted_snapshot(&streams)))
        } else {
            None
        };
        drop(streams);
        if let Some((epoch, snap)) = to_persist {
            self.persist_snapshot_monotonic(epoch, snap);
        }
        env
    }

    /// Resumable stream replay cursor (`G183`): returns all retained sealed envelopes strictly
    /// after `after_seq`, reports whether a ring-eviction gap occurred, and verifies the slice.
    pub fn replay_since(&self, bot_id: &str, lane: TenantStreamLane, after_seq: u64) -> Value {
        let streams = lock_unpoison(&self.streams);
        let Some(ledger) = streams.get(&(bot_id.to_string(), lane)) else {
            return json!({
                "botId": bot_id,
                "lane": lane.as_str(),
                "afterSeq": after_seq,
                "latestSeq": 0,
                "latestHash": TENANT_STREAM_GENESIS_HASH,
                "gapDetected": after_seq > 0,
                "chainValid": true,
                "count": 0,
                "envelopes": [],
            });
        };
        let earliest_retained = ledger.envelopes.front().map(|e| e.stream_seq).unwrap_or(0);
        let gap_detected = (after_seq > ledger.last_seq)
            || (earliest_retained > 1 && after_seq.saturating_add(1) < earliest_retained);
        let matched: Vec<TenantStreamEnvelope> = ledger
            .envelopes
            .iter()
            .filter(|e| e.stream_seq > after_seq)
            .cloned()
            .collect();
        let chain_valid = verify_tenant_stream_chain(bot_id, lane, &matched).is_ok();
        json!({
            "botId": bot_id,
            "lane": lane.as_str(),
            "afterSeq": after_seq,
            "latestSeq": ledger.last_seq,
            "latestHash": ledger.last_hash,
            "gapDetected": gap_detected,
            "chainValid": chain_valid,
            "count": matched.len(),
            "envelopes": matched,
        })
    }

    /// Fail-closed check guaranteeing an engine instance and its `ToolRegistry` are bound to the
    /// exact expected tenant bot before executing any turn (`G175`, `G179`).
    pub fn assert_engine_tenant_identity(
        &self,
        expected_bot_id: &str,
        engine_bot_id: &str,
        tools_owner_id: &str,
    ) -> Result<(), String> {
        if engine_bot_id != expected_bot_id || tools_owner_id != expected_bot_id {
            self.identity_violations.fetch_add(1, Ordering::Relaxed);
            return Err(format!(
                "TENANT_IDENTITY_MISMATCH: expected tenant '{expected_bot_id}', engine='{engine_bot_id}', tools='{tools_owner_id}'."
            ));
        }
        Ok(())
    }

    /// Enforces cross-tenant Kanban card ownership: specialists may move only their own cards;
    /// governance roles (`ceo-parent`, `project-manager`, `arbiter`, `studio-main`) retain authority (`G180`).
    pub fn assert_card_ownership(
        &self,
        caller_bot_id: &str,
        card_owner_bot_id: &str,
    ) -> Result<(), String> {
        if caller_bot_id == card_owner_bot_id
            || matches!(
                caller_bot_id,
                DEFAULT_CEO_BOT_ID | DEFAULT_PM_BOT_ID | DEFAULT_ARBITER_BOT_ID | "studio-main"
            )
        {
            return Ok(());
        }
        self.cross_stream_denials.fetch_add(1, Ordering::Relaxed);
        Err(format!(
            "TENANT_CARD_OWNERSHIP_DENIED: Specialist '{caller_bot_id}' cannot mutate Kanban card owned by '{card_owner_bot_id}'. Post a Blackboard contract or let PM/CEO/Arbiter re-assign."
        ))
    }

    pub fn record_ephemeral_lane_started(&self, bot_id: &str, job_id: &str) {
        let mut active = lock_unpoison(&self.active_ephemeral_lanes);
        active.insert(format!("{bot_id}:{job_id}"));
    }

    pub fn record_ephemeral_lane_finished(&self, bot_id: &str, job_id: &str) {
        let mut active = lock_unpoison(&self.active_ephemeral_lanes);
        active.remove(&format!("{bot_id}:{job_id}"));
    }

    pub fn active_ephemeral_lanes_count(&self) -> usize {
        lock_unpoison(&self.active_ephemeral_lanes).len()
    }

    /// Returns a recent copy of envelopes for a specific `(bot_id, lane)` stream.
    pub fn envelopes_for(&self, bot_id: &str, lane: TenantStreamLane) -> Vec<TenantStreamEnvelope> {
        let streams = lock_unpoison(&self.streams);
        streams
            .get(&(bot_id.to_string(), lane))
            .map(|l| l.envelopes.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Cryptographically verifies EVERY tracked tenant stream chain and returns a diagnostic summary (`G179`).
    pub fn verify_all_streams(&self) -> Value {
        let streams = lock_unpoison(&self.streams);
        let mut tampered: Vec<Value> = Vec::new();
        let mut per_stream: Vec<Value> = Vec::new();
        for ((bot_id, lane), ledger) in streams.iter() {
            let slice: Vec<TenantStreamEnvelope> = ledger.envelopes.iter().cloned().collect();
            let valid = match verify_tenant_stream_chain(bot_id, *lane, &slice) {
                Ok(()) => true,
                Err(reason) => {
                    tampered.push(json!({
                        "botId": bot_id,
                        "lane": lane.as_str(),
                        "reason": reason,
                    }));
                    false
                }
            };
            per_stream.push(json!({
                "botId": bot_id,
                "lane": lane.as_str(),
                "lastSeq": ledger.last_seq,
                "retainedEnvelopes": slice.len(),
                "lastHashPrefix": &ledger.last_hash[..16.min(ledger.last_hash.len())],
                "valid": valid,
            }));
        }
        let active_lanes = lock_unpoison(&self.active_ephemeral_lanes).len();
        json!({
            "allChainsValid": tampered.is_empty(),
            "trackedStreams": streams.len(),
            "totalEnvelopesSealed": self.total_envelopes_sealed.load(Ordering::Relaxed),
            "activeEphemeralJobLanes": active_lanes,
            "crossStreamDenials": self.cross_stream_denials.load(Ordering::Relaxed),
            "identityViolations": self.identity_violations.load(Ordering::Relaxed),
            "corruptCheckpointsQuarantined": self.corrupt_checkpoints_quarantined.load(Ordering::Relaxed),
            "durableCheckpointsEnabled": self.store.is_some(),
            "persistFlushes": self.persist_flushes.load(Ordering::Relaxed),
            "persistCoalesced": self.persist_coalesced.load(Ordering::Relaxed),
            "tamperedStreams": tampered,
            "streams": per_stream,
        })
    }
}
