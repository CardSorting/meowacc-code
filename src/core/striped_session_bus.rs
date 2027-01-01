// [LAYER: CORE]
//! 64-shard striped non-blocking per-session outbound event bus with zero-clone `Arc<Value>`
//! fanout, `conn_id` ABA ownership fencing, and panic-safe RAII `SessionBusGuard`
//! (ported from `HEAV3NS-OVER` ADR-0022/0023).

use crate::domain::interfaces::ISessionEventBus;
use crate::domain::types::bus_types::{BusDeliveryReport, BusSendOutcome, SessionBusSnapshot};
use crate::plumbing::hash_and_math::lock_unpoison;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};

pub const SESSION_BUS_SHARDS: usize = 64;
pub const MAX_SESSION_OUTBOX: usize = 64;

struct SubscriberSlot {
    conn_id: u64,
    tx: SyncSender<Arc<Value>>,
}

/// Panic-safe RAII registration guard releasing `(subscriber_id, conn_id)` with ABA fencing.
pub struct SessionBusGuard {
    bus: Arc<StripedSessionBus>,
    subscriber_id: u64,
    conn_id: u64,
    released: bool,
}

impl SessionBusGuard {
    pub fn subscriber_id(&self) -> u64 {
        self.subscriber_id
    }

    pub fn conn_id(&self) -> u64 {
        self.conn_id
    }

    pub fn release_now(&mut self) -> bool {
        if self.released {
            return false;
        }
        self.released = true;
        self.bus.unregister(self.subscriber_id, self.conn_id)
    }
}

impl Drop for SessionBusGuard {
    fn drop(&mut self) {
        if !self.released {
            self.released = true;
            let _ = self.bus.unregister(self.subscriber_id, self.conn_id);
        }
    }
}

/// 64-shard striped non-blocking multi-subscriber event bus implementing [`ISessionEventBus`].
/// Uses a 64-bit hardware `AtomicU64` occupancy bitmask so `broadcast_arc` locks ONLY non-empty
/// shards (`TZCNT`/`BLSR`) instead of polling all 64 mutexes on every broadcast.
pub struct StripedSessionBus {
    shards: Vec<Mutex<HashMap<u64, SubscriberSlot>>>,
    active_shard_mask: AtomicU64,
    max_outbox: usize,
    next_conn_id: AtomicU64,
    total_published: AtomicU64,
    total_delivered: AtomicU64,
    total_backpressured: AtomicU64,
    total_closed_pruned: AtomicU64,
    total_fenced_unregisters: AtomicU64,
}

impl Default for StripedSessionBus {
    fn default() -> Self {
        Self::new(MAX_SESSION_OUTBOX)
    }
}

impl StripedSessionBus {
    pub fn new(max_outbox: usize) -> Self {
        let shards = (0..SESSION_BUS_SHARDS)
            .map(|_| Mutex::new(HashMap::new()))
            .collect();
        Self {
            shards,
            active_shard_mask: AtomicU64::new(0),
            max_outbox: max_outbox.max(1),
            next_conn_id: AtomicU64::new(1),
            total_published: AtomicU64::new(0),
            total_delivered: AtomicU64::new(0),
            total_backpressured: AtomicU64::new(0),
            total_closed_pruned: AtomicU64::new(0),
            total_fenced_unregisters: AtomicU64::new(0),
        }
    }

    #[inline]
    fn shard_index(&self, subscriber_id: u64) -> usize {
        ((subscriber_id.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 58) as usize) % SESSION_BUS_SHARDS
    }

    pub fn register(&self, subscriber_id: u64) -> (u64, Receiver<Arc<Value>>) {
        let conn_id = self.next_conn_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(self.max_outbox);
        let idx = self.shard_index(subscriber_id);
        let mut map = lock_unpoison(&self.shards[idx]);
        map.insert(subscriber_id, SubscriberSlot { conn_id, tx });
        self.active_shard_mask.fetch_or(1u64 << idx, Ordering::Release);
        (conn_id, rx)
    }

    pub fn register_guarded(
        self: &Arc<Self>,
        subscriber_id: u64,
    ) -> (SessionBusGuard, Receiver<Arc<Value>>) {
        let (conn_id, rx) = self.register(subscriber_id);
        (
            SessionBusGuard {
                bus: Arc::clone(self),
                subscriber_id,
                conn_id,
                released: false,
            },
            rx,
        )
    }

    pub fn unregister(&self, subscriber_id: u64, expected_conn_id: u64) -> bool {
        let idx = self.shard_index(subscriber_id);
        let mut map = lock_unpoison(&self.shards[idx]);
        if let Some(slot) = map.get(&subscriber_id) {
            if slot.conn_id == expected_conn_id {
                map.remove(&subscriber_id);
                if map.is_empty() {
                    self.active_shard_mask
                        .fetch_and(!(1u64 << idx), Ordering::Release);
                }
                return true;
            }
            self.total_fenced_unregisters.fetch_add(1, Ordering::Relaxed);
        }
        false
    }

    pub fn publish_arc(&self, subscriber_id: u64, payload: Arc<Value>) -> BusSendOutcome {
        self.total_published.fetch_add(1, Ordering::Relaxed);
        let idx = self.shard_index(subscriber_id);
        if (self.active_shard_mask.load(Ordering::Acquire) & (1u64 << idx)) == 0 {
            return BusSendOutcome::Missing;
        }
        let mut map = lock_unpoison(&self.shards[idx]);
        let Some(slot) = map.get(&subscriber_id) else {
            return BusSendOutcome::Missing;
        };
        match slot.tx.try_send(payload) {
            Ok(()) => {
                self.total_delivered.fetch_add(1, Ordering::Relaxed);
                BusSendOutcome::Delivered
            }
            Err(TrySendError::Full(_)) => {
                self.total_backpressured.fetch_add(1, Ordering::Relaxed);
                BusSendOutcome::Backpressured
            }
            Err(TrySendError::Disconnected(_)) => {
                map.remove(&subscriber_id);
                if map.is_empty() {
                    self.active_shard_mask
                        .fetch_and(!(1u64 << idx), Ordering::Release);
                }
                self.total_closed_pruned.fetch_add(1, Ordering::Relaxed);
                BusSendOutcome::Closed
            }
        }
    }

    pub fn broadcast_arc(&self, shared: &Arc<Value>) -> BusDeliveryReport {
        let mut report = BusDeliveryReport::default();
        let mut mask = self.active_shard_mask.load(Ordering::Acquire);
        let mut closed_stack = [0u64; 16];
        while mask != 0 {
            let idx = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let mut map = lock_unpoison(&self.shards[idx]);
            if map.is_empty() {
                continue;
            }
            let mut closed_len = 0usize;
            let mut closed_overflow: Vec<u64> = Vec::new();
            for (&sub_id, slot) in map.iter() {
                report.attempted += 1;
                self.total_published.fetch_add(1, Ordering::Relaxed);
                match slot.tx.try_send(Arc::clone(shared)) {
                    Ok(()) => {
                        report.delivered += 1;
                        self.total_delivered.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(TrySendError::Full(_)) => {
                        report.backpressured += 1;
                        self.total_backpressured.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(TrySendError::Disconnected(_)) => {
                        report.closed += 1;
                        if closed_len < closed_stack.len() {
                            closed_stack[closed_len] = sub_id;
                            closed_len += 1;
                        } else {
                            closed_overflow.push(sub_id);
                        }
                    }
                }
            }
            for &cid in &closed_stack[..closed_len] {
                map.remove(&cid);
                self.total_closed_pruned.fetch_add(1, Ordering::Relaxed);
            }
            for cid in closed_overflow {
                map.remove(&cid);
                self.total_closed_pruned.fetch_add(1, Ordering::Relaxed);
            }
            if map.is_empty() {
                self.active_shard_mask
                    .fetch_and(!(1u64 << idx), Ordering::Release);
            }
        }
        report
    }

    pub fn active_subscriber_count(&self) -> usize {
        let mut mask = self.active_shard_mask.load(Ordering::Acquire);
        let mut total = 0usize;
        while mask != 0 {
            let idx = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            total += lock_unpoison(&self.shards[idx]).len();
        }
        total
    }
}

impl ISessionEventBus for StripedSessionBus {
    fn publish_to(&self, subscriber_id: u64, payload: Value) -> BusSendOutcome {
        self.publish_arc(subscriber_id, Arc::new(payload))
    }

    fn broadcast(&self, payload: &Value) -> BusDeliveryReport {
        let shared = Arc::new(payload.clone());
        self.broadcast_arc(&shared)
    }

    fn snapshot(&self) -> SessionBusSnapshot {
        SessionBusSnapshot {
            shard_count: SESSION_BUS_SHARDS,
            max_outbox_per_subscriber: self.max_outbox,
            active_subscribers: self.active_subscriber_count(),
            total_published: self.total_published.load(Ordering::Relaxed),
            total_delivered: self.total_delivered.load(Ordering::Relaxed),
            total_backpressured: self.total_backpressured.load(Ordering::Relaxed),
            total_closed_pruned: self.total_closed_pruned.load(Ordering::Relaxed),
            total_fenced_unregisters: self.total_fenced_unregisters.load(Ordering::Relaxed),
        }
    }
}
