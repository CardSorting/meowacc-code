// [LAYER: DOMAIN]
//! Structured ring-buffer `ObservabilityHub` domain types (ported from `HEAV3NS-OVER` ADR-0023).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObsSeverity {
    Info,
    Warn,
    Error,
    Critical,
}

impl ObsSeverity {
    pub fn slug(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
            Self::Critical => "critical",
        }
    }

    pub fn parse_label(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "info" => Some(Self::Info),
            "warn" | "warning" => Some(Self::Warn),
            "error" | "err" => Some(Self::Error),
            "critical" | "crit" => Some(Self::Critical),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsEvent {
    pub seq: u64,
    pub at_ms: u64,
    pub severity: ObsSeverity,
    pub subsystem: String,
    pub category: String,
    pub event: String,
    pub outcome: String,
    pub attrs: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsSummary {
    pub capacity: usize,
    pub buffered: usize,
    pub total_emitted: u64,
    pub dropped_oldest: u64,
    pub info_count: u64,
    pub warn_count: u64,
    pub error_count: u64,
    pub critical_count: u64,
}
