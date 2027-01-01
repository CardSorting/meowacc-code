// [LAYER: DOMAIN]
//! Pure Content-Addressable Snapshot (`CAS`) metadata DTOs (0% I/O).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CasFileEntry {
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CasSnapshotManifest {
    pub id: String,
    pub label: String,
    pub turn_number: u64,
    pub timestamp_ms: u64,
    pub files: BTreeMap<String, CasFileEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CasReconcileStats {
    pub tmp_blobs_removed: usize,
    pub tmp_manifests_removed: usize,
    pub tmp_receipts_removed: usize,
    pub tmp_restore_files_removed: usize,
    pub evicted_manifests: usize,
    pub orphan_blobs_removed: usize,
    pub committed_cas_bytes: u64,
}
