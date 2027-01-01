// [LAYER: DOMAIN]
//! 5-phase live operational maintenance lifecycle & strict flush-before-mark domain types (ported from `HEAV3NS-OVER` ADR-0022).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeLifecycleMode {
    Active,
    Announcing,
    Draining,
    Maintenance,
    Canary,
}

impl RuntimeLifecycleMode {
    pub fn slug(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Announcing => "announcing",
            Self::Draining => "draining",
            Self::Maintenance => "maintenance",
            Self::Canary => "canary",
        }
    }

    pub fn parse_label(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "active" | "live" | "normal" => Some(Self::Active),
            "announcing" | "announce" => Some(Self::Announcing),
            "draining" | "drain" => Some(Self::Draining),
            "maintenance" | "maint" => Some(Self::Maintenance),
            "canary" | "verify" => Some(Self::Canary),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LifecycleTransitionRecord {
    pub seq: u64,
    pub at_ms: u64,
    pub from: RuntimeLifecycleMode,
    pub to: RuntimeLifecycleMode,
    pub actor: String,
    pub reason: String,
    pub flush_ok: bool,
    pub flushed_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LifecycleAdmissionVerdict {
    pub allowed: bool,
    pub mode: RuntimeLifecycleMode,
    pub bypassed: bool,
    pub retry_after_secs: Option<u64>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LifecycleSnapshot {
    pub mode: RuntimeLifecycleMode,
    pub updated_at_ms: u64,
    pub reason: String,
    pub canary_allowlist: Vec<String>,
    pub drain_deadline_ms: Option<u64>,
    pub active_in_flight: usize,
    pub total_rejected: u64,
    pub total_bypassed: u64,
    pub strict_flush_failures: u64,
    pub recent_transitions: Vec<LifecycleTransitionRecord>,
}
