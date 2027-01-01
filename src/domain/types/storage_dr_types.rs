// [LAYER: DOMAIN]
//! Tiered SHA-256 Disaster Recovery, forensic quarantine scrubbing, and live containment switches
//! (ported from `HEAV3NS-OVER` ADR-0022).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrSnapshotTier {
    PreMigration,
    Hourly,
    Daily,
    Manual,
}

impl DrSnapshotTier {
    pub fn slug(self) -> &'static str {
        match self {
            Self::PreMigration => "pre_migration",
            Self::Hourly => "hourly",
            Self::Daily => "daily",
            Self::Manual => "manual",
        }
    }

    pub fn parse_label(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pre_migration" | "premigration" => Some(Self::PreMigration),
            "hourly" => Some(Self::Hourly),
            "daily" => Some(Self::Daily),
            "manual" | "adhoc" => Some(Self::Manual),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrSnapshotRecord {
    pub snapshot_key: String,
    pub source_key: String,
    pub tier: DrSnapshotTier,
    pub created_at_ms: u64,
    pub byte_len: usize,
    pub sha256_hex: String,
    pub format: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageScrubReport {
    pub scanned_files: usize,
    pub healthy_files: usize,
    pub quarantined_files: usize,
    pub swept_tmp_files: usize,
    pub findings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageContainmentPosture {
    pub safe_mode_active: bool,
    pub compression_disabled: bool,
    pub sharding_disabled: bool,
    pub rejected_payloads: u64,
    pub integrity_failures: u64,
    pub snapshot_count: usize,
}
