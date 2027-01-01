// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};

/// Five sovereign capability lanes isolating HEAV3NS-MICRO's multiplexed JSON-RPC runtime
/// so slow disk/git/network/automation operations never block control-plane cancellation or
/// starve primary agent turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityLane {
    /// Instant control plane: hello, ping, snapshot, task.cancel, approval.resolve, posture.*.
    Control,
    /// Primary agent turn runway: task.submit, swarm, flight, legacy tick/chat/slash.
    TurnExecution,
    /// Workspace disk/CAS/VFS/search/spider I/O: files.*, changes.*, spider.check, checkpoint.*, ci_gate.run.
    WorkspaceIo,
    /// Network & subprocess remotes: git.push/pull/fetch/sync/publishGitHub, models.*, side.query, signIn.
    ExternalNetwork,
    /// Spatial, CUA, browser, and skill forge RPCs.
    Automation,
}

impl CapabilityLane {
    pub const ALL: [CapabilityLane; 5] = [
        CapabilityLane::Control,
        CapabilityLane::TurnExecution,
        CapabilityLane::WorkspaceIo,
        CapabilityLane::ExternalNetwork,
        CapabilityLane::Automation,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CapabilityLane::Control => "control",
            CapabilityLane::TurnExecution => "turn_execution",
            CapabilityLane::WorkspaceIo => "workspace_io",
            CapabilityLane::ExternalNetwork => "external_network",
            CapabilityLane::Automation => "automation",
        }
    }
}

/// Admission control limits for one capability lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityLanePolicy {
    pub max_in_flight: usize,
    pub queue_wait_ms: u64,
    pub retry_after_ms: u64,
}

impl CapabilityLanePolicy {
    pub fn default_for(lane: CapabilityLane) -> Self {
        match lane {
            CapabilityLane::Control => Self {
                max_in_flight: 64,
                queue_wait_ms: 0,
                retry_after_ms: 50,
            },
            CapabilityLane::TurnExecution => Self {
                max_in_flight: 32,
                queue_wait_ms: 0,
                retry_after_ms: 500,
            },
            CapabilityLane::WorkspaceIo => Self {
                max_in_flight: 16,
                queue_wait_ms: 250,
                retry_after_ms: 200,
            },
            CapabilityLane::ExternalNetwork => Self {
                max_in_flight: 12,
                queue_wait_ms: 150,
                retry_after_ms: 500,
            },
            CapabilityLane::Automation => Self {
                max_in_flight: 8,
                queue_wait_ms: 200,
                retry_after_ms: 300,
            },
        }
    }
}

/// Point-in-time internal saturation snapshot for programmatic diagnostics and tests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityLaneSnapshot {
    pub lane: CapabilityLane,
    pub max_in_flight: usize,
    pub in_flight: usize,
    pub peak_in_flight: usize,
    pub admitted_total: u64,
    pub shed_total: u64,
    pub max_wait_ms: u64,
}
