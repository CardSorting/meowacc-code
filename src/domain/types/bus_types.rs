// [LAYER: DOMAIN]
//! 64-shard striped non-blocking session event bus domain types (ported from `HEAV3NS-OVER` ADR-0022/0023).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BusSendOutcome {
    Delivered,
    Backpressured,
    Closed,
    Missing,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BusDeliveryReport {
    pub attempted: usize,
    pub delivered: usize,
    pub backpressured: usize,
    pub closed: usize,
    pub missing: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionBusSnapshot {
    pub shard_count: usize,
    pub max_outbox_per_subscriber: usize,
    pub active_subscribers: usize,
    pub total_published: u64,
    pub total_delivered: u64,
    pub total_backpressured: u64,
    pub total_closed_pruned: u64,
    pub total_fenced_unregisters: u64,
}
