// [LAYER: DOMAIN]
//! Zero-dependency leaf domain enums (`Severity`, `Confidence`, `Pillar`, `ScanProfile`)
//! preventing intra-domain dependency cycles (`SPI-201` clean, 0% I/O, 0 structs).

use serde::{Deserialize, Serialize};

pub const SHIELD_SCHEMA_VERSION: &str = "heav3ns-shield/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    pub fn sarif_level(self) -> &'static str {
        match self {
            Self::Critical | Self::High => "error",
            Self::Medium => "warning",
            Self::Low | Self::Info => "note",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "info" => Some(Self::Info),
            "low" => Some(Self::Low),
            "medium" | "med" => Some(Self::Medium),
            "high" => Some(Self::High),
            "critical" | "crit" => Some(Self::Critical),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

/// The 6 security & epistemic safety pillars guarding `HEAV3NS-MICRO` against IC-001 Inference
/// Contagion, non-regression epistemic loops, and unsafe multi-agent project invitations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pillar {
    InviteAdmission,
    ContagionIsolation,
    EpistemicGrounding,
    MemoryImmortality,
    SilentLoopDefense,
    WorkspaceSurface,
}

impl Pillar {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InviteAdmission => "invite_admission",
            Self::ContagionIsolation => "contagion_isolation",
            Self::EpistemicGrounding => "epistemic_grounding",
            Self::MemoryImmortality => "memory_immortality",
            Self::SilentLoopDefense => "silent_loop_defense",
            Self::WorkspaceSurface => "workspace_surface",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "invite_admission" | "inv" | "invite" => Some(Self::InviteAdmission),
            "contagion_isolation" | "ctg" | "contagion" => Some(Self::ContagionIsolation),
            "epistemic_grounding" | "epi" | "epistemic" => Some(Self::EpistemicGrounding),
            "memory_immortality" | "mem" | "memory" => Some(Self::MemoryImmortality),
            "silent_loop_defense" | "sld" | "loops" => Some(Self::SilentLoopDefense),
            "workspace_surface" | "wsp" | "workspace" => Some(Self::WorkspaceSurface),
            _ => None,
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::InviteAdmission,
            Self::ContagionIsolation,
            Self::EpistemicGrounding,
            Self::MemoryImmortality,
            Self::SilentLoopDefense,
            Self::WorkspaceSurface,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanProfile {
    #[default]
    Full,
    Runtime,
    Workspace,
    Library,
    Minimal,
}

impl ScanProfile {
    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "full" | "heav3ns-full" => Some(Self::Full),
            "runtime" | "micro-runtime" => Some(Self::Runtime),
            "workspace" | "project" => Some(Self::Workspace),
            "library" => Some(Self::Library),
            "minimal" => Some(Self::Minimal),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Runtime => "runtime",
            Self::Workspace => "workspace",
            Self::Library => "library",
            Self::Minimal => "minimal",
        }
    }
}

/// EO-001 Stage progression operating mode for all `heav3ns-shield` runtime components.
/// Defaults strictly to `ObservationOnly` so diagnostic findings never interrupt normal
/// orchestration workflows until controlled validation and executive review succeed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShieldOperatingMode {
    #[default]
    ObservationOnly,
    Advisory,
    ControlledEnforcement,
}

impl ShieldOperatingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ObservationOnly => "observation_only",
            Self::Advisory => "advisory",
            Self::ControlledEnforcement => "controlled_enforcement",
        }
    }

    pub fn enforces_blocks(self) -> bool {
        matches!(self, Self::ControlledEnforcement)
    }
}
