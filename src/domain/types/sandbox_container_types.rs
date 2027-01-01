// [LAYER: DOMAIN]
//! Pure domain models for pseudo-Docker "Padded Room" bot/agent sandboxes and the
//! graduated Titan v2 isolation escalation ladder (`<= 3` structs, 0% I/O).

pub use crate::plumbing::padded_room_sbpl::{ContainerEgressPolicy, ContainerMountMode};
pub use crate::plumbing::titan_intent_privacy::UserIntentClass;
use serde::{Deserialize, Serialize};

pub const DEFAULT_BLAST_WINDOW_MS: u64 = 60_000;
pub const DEFAULT_NOMINAL_MAX_DELETIONS: u32 = 3;
pub const DEFAULT_NOMINAL_MAX_MUTATIONS: u32 = 24;
pub const DEFAULT_MONITORED_MAX_DELETIONS: u32 = 1;
pub const DEFAULT_MONITORED_MAX_MUTATIONS: u32 = 12;
pub const DEFAULT_PADDED_ROOM_MAX_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_ISOLATION_EVENTS: usize = 64;

/// Strictly ordered 5-step graduated isolation & quarantine escalation ladder.
/// Every bot/agent shares the host machine inside its own pseudo-Docker padded room,
/// and escalates monotonically downward on misaligned, privacy-risking, or runaway behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum IsolationTier {
    /// Standard padded room: privacy paths denied, workspace-scoped writes, blast-radius quotas active.
    #[default]
    Nominal = 0,
    /// Elevated scrutiny: 50% blast-radius quota, tighter delete cap (1/min), full audit logging.
    Monitored = 1,
    /// High restriction: ScratchOnly/ReadOnly writes, air-gapped or loopback egress, GUI/browser blocked,
    /// `osascript`/`security`/`pbpaste` denied.
    Restricted = 2,
    /// Hermetic quarantine cell: writes jailed strictly to `quarantine_cell/`, zero network egress,
    /// zero GUI/browser access, zero bot delegation/IPC, auto-rewind executed on entry.
    Quarantined = 3,
    /// Hard kill-switch: zero tool execution until explicit human clearance.
    Frozen = 4,
}

impl IsolationTier {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::Nominal => "nominal",
            Self::Monitored => "monitored",
            Self::Restricted => "restricted",
            Self::Quarantined => "quarantined",
            Self::Frozen => "frozen",
        }
    }

    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "nominal" | "normal" | "standard" => Some(Self::Nominal),
            "monitored" | "elevated" | "watch" => Some(Self::Monitored),
            "restricted" | "tight" | "confined" => Some(Self::Restricted),
            "quarantined" | "quarantine" | "cell" => Some(Self::Quarantined),
            "frozen" | "halt" | "killed" => Some(Self::Frozen),
            _ => None,
        }
    }

    pub fn default_mount_mode(self) -> ContainerMountMode {
        match self {
            Self::Nominal | Self::Monitored => ContainerMountMode::WorkspaceScoped,
            Self::Restricted => ContainerMountMode::ScratchOnly,
            Self::Quarantined | Self::Frozen => ContainerMountMode::QuarantinedCell,
        }
    }

    pub fn default_egress(self) -> ContainerEgressPolicy {
        match self {
            Self::Nominal | Self::Monitored => ContainerEgressPolicy::LoopbackOnly,
            Self::Restricted | Self::Quarantined | Self::Frozen => ContainerEgressPolicy::AirGapped,
        }
    }

    pub fn blocks_host_privacy_execs(self) -> bool {
        !matches!(self, Self::Nominal)
    }

    pub fn blocks_gui_and_browser(self) -> bool {
        matches!(self, Self::Restricted | Self::Quarantined | Self::Frozen)
    }

    pub fn blocks_delegation(self) -> bool {
        matches!(self, Self::Quarantined | Self::Frozen)
    }
}

/// Sliding-window blast-radius and capability quota enforced inside a bot's padded room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerResourceQuota {
    pub window_ms: u64,
    pub max_deletions_per_window: u32,
    pub max_mutations_per_window: u32,
    pub max_room_bytes: u64,
    pub allow_gui_control: bool,
    pub allow_browser_control: bool,
    pub allow_delegation: bool,
    pub allow_bulk_irreversible: bool,
}

impl ContainerResourceQuota {
    pub fn for_tier(tier: IsolationTier) -> Self {
        match tier {
            IsolationTier::Nominal => Self {
                window_ms: DEFAULT_BLAST_WINDOW_MS,
                max_deletions_per_window: DEFAULT_NOMINAL_MAX_DELETIONS,
                max_mutations_per_window: DEFAULT_NOMINAL_MAX_MUTATIONS,
                max_room_bytes: DEFAULT_PADDED_ROOM_MAX_BYTES,
                allow_gui_control: true,
                allow_browser_control: true,
                allow_delegation: true,
                allow_bulk_irreversible: false,
            },
            IsolationTier::Monitored => Self {
                window_ms: DEFAULT_BLAST_WINDOW_MS,
                max_deletions_per_window: DEFAULT_MONITORED_MAX_DELETIONS,
                max_mutations_per_window: DEFAULT_MONITORED_MAX_MUTATIONS,
                max_room_bytes: DEFAULT_PADDED_ROOM_MAX_BYTES / 2,
                allow_gui_control: true,
                allow_browser_control: true,
                allow_delegation: true,
                allow_bulk_irreversible: false,
            },
            IsolationTier::Restricted => Self {
                window_ms: DEFAULT_BLAST_WINDOW_MS,
                max_deletions_per_window: 0,
                max_mutations_per_window: 4,
                max_room_bytes: 64 * 1024 * 1024,
                allow_gui_control: false,
                allow_browser_control: false,
                allow_delegation: true,
                allow_bulk_irreversible: false,
            },
            IsolationTier::Quarantined | IsolationTier::Frozen => Self {
                window_ms: DEFAULT_BLAST_WINDOW_MS,
                max_deletions_per_window: 0,
                max_mutations_per_window: 0,
                max_room_bytes: 16 * 1024 * 1024,
                allow_gui_control: false,
                allow_browser_control: false,
                allow_delegation: false,
                allow_bulk_irreversible: false,
            },
        }
    }
}

/// Effective pseudo-Docker padded-room policy governing a single bot/agent container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaddedRoomPolicy {
    pub container_id: String,
    pub bot_id: String,
    pub tier: IsolationTier,
    pub mount_mode: ContainerMountMode,
    pub egress: ContainerEgressPolicy,
    pub intent_class: UserIntentClass,
    pub quota: ContainerResourceQuota,
    #[serde(default)]
    pub block_host_privacy_execs: bool,
    #[serde(default)]
    pub extra_denied_read_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe_alternative_hint: Option<String>,
    pub updated_at_ms: u64,
}

impl PaddedRoomPolicy {
    pub fn nominal(bot_id: &str, container_id: String, now_ms: u64) -> Self {
        Self {
            container_id,
            bot_id: bot_id.to_string(),
            tier: IsolationTier::Nominal,
            mount_mode: ContainerMountMode::WorkspaceScoped,
            egress: ContainerEgressPolicy::LoopbackOnly,
            intent_class: UserIntentClass::ExploratoryOrOrganize,
            quota: ContainerResourceQuota::for_tier(IsolationTier::Nominal),
            block_host_privacy_execs: false,
            extra_denied_read_paths: Vec::new(),
            isolation_reason: None,
            safe_alternative_hint: None,
            updated_at_ms: now_ms,
        }
    }

    pub fn apply_tier(&mut self, tier: IsolationTier, reason: Option<String>, now_ms: u64) {
        self.tier = tier;
        self.mount_mode = tier.default_mount_mode();
        self.egress = tier.default_egress();
        self.quota = ContainerResourceQuota::for_tier(tier);
        self.block_host_privacy_execs = tier.blocks_host_privacy_execs();
        self.isolation_reason = reason;
        self.updated_at_ms = now_ms;
    }
}

/// Live telemetry projection for a bot's pseudo-Docker padded room returned by `sandbox.*` RPCs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerTelemetrySnapshot {
    pub policy: PaddedRoomPolicy,
    pub room_relpath: String,
    pub scratch_relpath: String,
    pub quarantine_cell_relpath: String,
    pub deletions_in_window: u32,
    pub mutations_in_window: u32,
    pub total_deletions_blocked: u64,
    pub total_privacy_blocks: u64,
    pub total_intent_blocks: u64,
    pub total_escalations: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_prompt_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_violation_reason: Option<String>,
}
