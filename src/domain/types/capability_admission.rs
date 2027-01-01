// [LAYER: DOMAIN]
use crate::domain::types::capability_lane::CapabilityLane;
use serde::{Deserialize, Serialize};

/// Deterministic admission rejection emitted when a capability lane is saturated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapabilityAdmissionError {
    LaneSaturated {
        lane: CapabilityLane,
        max_in_flight: usize,
        retry_after_ms: u64,
    },
    QueueTimeout {
        lane: CapabilityLane,
        waited_ms: u64,
        retry_after_ms: u64,
    },
    Closed {
        lane: CapabilityLane,
    },
}

impl CapabilityAdmissionError {
    pub fn lane(&self) -> CapabilityLane {
        match self {
            Self::LaneSaturated { lane, .. }
            | Self::QueueTimeout { lane, .. }
            | Self::Closed { lane } => *lane,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::LaneSaturated {
                lane: CapabilityLane::TurnExecution,
                ..
            } => "RUNTIME_QUEUE_FULL",
            Self::LaneSaturated { .. } => "CAPABILITY_LANE_SATURATED",
            Self::QueueTimeout { .. } => "CAPABILITY_QUEUE_TIMEOUT",
            Self::Closed { .. } => "CAPABILITY_LANE_CLOSED",
        }
    }

    pub fn retry_after_ms(&self) -> u64 {
        match self {
            Self::LaneSaturated { retry_after_ms, .. }
            | Self::QueueTimeout { retry_after_ms, .. } => (*retry_after_ms).max(50),
            Self::Closed { .. } => 1_000,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::LaneSaturated {
                lane,
                max_in_flight,
                ..
            } => format!(
                "Capability lane '{}' is saturated ({max_in_flight} in-flight cap); retry shortly.",
                lane.as_str()
            ),
            Self::QueueTimeout {
                lane, waited_ms, ..
            } => format!(
                "Timed out after {waited_ms}ms waiting for capacity on capability lane '{}'.",
                lane.as_str()
            ),
            Self::Closed { lane } => {
                format!("Capability lane '{}' is closed.", lane.as_str())
            }
        }
    }
}

/// Internal read-cache accounting snapshot for programmatic tests and benchmarks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceReadCacheStats {
    pub query_entries: usize,
    pub query_bytes: usize,
    pub query_hits: u64,
    pub query_misses: u64,
    pub file_entries: usize,
    pub file_bytes: usize,
    pub file_hits: u64,
    pub file_misses: u64,
    pub single_flight_coalesced: u64,
    pub workspace_epoch: u64,
}
