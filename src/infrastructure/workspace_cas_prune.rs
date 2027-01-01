// [LAYER: INFRASTRUCTURE]
//! TTL-based stale snapshot & orphaned blob garbage collection for `WorkspaceSnapshotCas` (`G79`),
//! preventing long-lived REWIND checkpoints from saturating disk space or causing cache contention.

use crate::domain::types::cas_types::CasReconcileStats;
use crate::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas_storage::{acquire_cas_lock, committed_cas_bytes_locked, gc_unreferenced_blobs_with_pins_locked, load_manifests_with_paths};
use crate::plumbing::hash_and_math::now_ms;
use std::collections::HashSet;
use std::fs;

impl WorkspaceSnapshotCas {
    /// Evicts stale CAS snapshot manifests older than `max_age_ms` (always preserving the
    /// index-0 baseline and the newest `keep_min_snapshots.max(2)` snapshots), then runs
    /// orphan blob GC under exclusive `CasLock` to reclaim disk space (`G79`).
    pub fn prune_stale_snapshots(
        &mut self,
        max_age_ms: u64,
        keep_min_snapshots: usize,
    ) -> Result<CasReconcileStats, String> {
        let lock = acquire_cas_lock(&self.cas_root)?;
        let now = now_ms();
        let keep_tail = keep_min_snapshots.max(2);
        let mut manifests = load_manifests_with_paths(&self.cas_root);
        let mut stats = CasReconcileStats::default();

        if manifests.len() > keep_tail + 1 {
            let protected_tail_start = manifests.len().saturating_sub(keep_tail);
            let mut kept = Vec::with_capacity(manifests.len());
            for (idx, (path, m)) in manifests.into_iter().enumerate() {
                let is_protected = idx == 0 || idx >= protected_tail_start;
                let is_expired = now.saturating_sub(m.timestamp_ms) >= max_age_ms;
                if !is_protected && is_expired {
                    if fs::remove_file(&path).is_ok() {
                        stats.evicted_manifests += 1;
                    } else {
                        kept.push((path, m));
                    }
                } else {
                    kept.push((path, m));
                }
            }
            manifests = kept;
        }

        stats.orphan_blobs_removed = gc_unreferenced_blobs_with_pins_locked(
            &self.cas_root,
            &manifests,
            &HashSet::new(),
            &lock,
        );
        stats.committed_cas_bytes = committed_cas_bytes_locked(&self.cas_root, &lock);
        self.snapshots = manifests.into_iter().map(|(_, m)| m).collect();
        Ok(stats)
    }
}
