// [LAYER: INFRASTRUCTURE]
use crate::domain::types::cas_types::{CasReconcileStats, CasSnapshotManifest};
use crate::infrastructure::workspace_cas_storage_lock::{
    committed_cas_bytes_locked, is_regular_direct_child, is_valid_sha256_hex,
    load_manifests_with_paths, reject_if_symlink, CasLock,
};
use crate::infrastructure::workspace_cas_tx::{cas_fault_check, sync_dir_strict};
use crate::infrastructure::workspace_fs_confined::ConfinedWorkspaceDir;
use crate::infrastructure::workspace_restore_tx::{
    has_pending_restore_tx_journal, recover_restore_tx_journal,
};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn gc_unreferenced_blobs_locked(
    cas_root: &Path,
    manifests: &[(PathBuf, CasSnapshotManifest)],
    lock: &CasLock,
) -> usize {
    let empty: HashSet<&str> = HashSet::new();
    gc_unreferenced_blobs_with_pins_locked(cas_root, manifests, &empty, lock)
}

fn list_unreferenced_blob_paths_locked(
    cas_root: &Path,
    manifests: &[(PathBuf, CasSnapshotManifest)],
    pinned_hashes: &HashSet<&str>,
    _lock: &CasLock,
) -> Vec<PathBuf> {
    let mut live_hashes: HashSet<&str> = pinned_hashes.clone();
    for (_, snap) in manifests {
        for entry in snap.files.values() {
            live_hashes.insert(entry.sha256.as_str());
        }
    }
    let blobs_dir = cas_root.join("blobs");
    if reject_if_symlink(&blobs_dir).is_err() {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(&blobs_dir) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for entry in rd.flatten() {
        if !is_regular_direct_child(&blobs_dir, &entry) {
            continue;
        }
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.contains(".tmp.") {
            continue;
        }
        if !live_hashes.contains(name_str) {
            paths.push(entry.path());
        }
    }
    paths
}

pub fn gc_unreferenced_blobs_with_pins_locked(
    cas_root: &Path,
    manifests: &[(PathBuf, CasSnapshotManifest)],
    pinned_hashes: &HashSet<&str>,
    lock: &CasLock,
) -> usize {
    let mut removed = 0usize;
    for path in list_unreferenced_blob_paths_locked(cas_root, manifests, pinned_hashes, lock) {
        if fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn reconcile_cas_locked(
    cas_root: &Path,
    confined_opt: Option<&ConfinedWorkspaceDir>,
    max_snapshots: usize,
    lock: &CasLock,
) -> Result<(Vec<(PathBuf, CasSnapshotManifest)>, CasReconcileStats), String> {
    let empty: HashSet<&str> = HashSet::new();
    reconcile_cas_with_pins_locked(
        cas_root,
        confined_opt,
        max_snapshots,
        &empty,
        &empty,
        true,
        lock,
    )
}

pub fn reconcile_cas_with_pins_locked(
    cas_root: &Path,
    confined_opt: Option<&ConfinedWorkspaceDir>,
    max_snapshots: usize,
    pinned_hashes: &HashSet<&str>,
    pinned_manifests: &HashSet<&str>,
    reclaim_restore_journal: bool,
    lock: &CasLock,
) -> Result<(Vec<(PathBuf, CasSnapshotManifest)>, CasReconcileStats), String> {
    cas_fault_check("gc_or_reconcile")?;
    let mut stats = CasReconcileStats::default();
    if reclaim_restore_journal {
        match confined_opt {
            Some(confined) => {
                // Fail closed: NEVER run manifest eviction or blob GC while a crashed/corrupt restore journal exists!
                stats.tmp_restore_files_removed =
                    recover_restore_tx_journal(cas_root, Some(confined))?;
            }
            None => {
                // R2 fix: if workspace_root could not be opened via ConfinedWorkspaceDir (e.g. symlink/deleted),
                // NEVER fall back to trusting `journal.workspace_root`! Abort before GC if any journal exists.
                if !matches!(has_pending_restore_tx_journal(cas_root), Ok(false)) {
                    return Err("CAS_RECOVERY_CONFINEMENT_UNAVAILABLE: pending or unreadable restore journal with unavailable workspace root".to_string());
                }
            }
        }
    }
    let blobs_dir = cas_root.join("blobs");
    if reject_if_symlink(&blobs_dir).is_ok() {
        if let Ok(rd) = fs::read_dir(&blobs_dir) {
            for entry in rd.flatten() {
                if !is_regular_direct_child(&blobs_dir, &entry) {
                    continue;
                }
                if entry
                    .file_name()
                    .to_str()
                    .is_some_and(|s| s.contains(".tmp."))
                    && fs::remove_file(entry.path()).is_ok()
                {
                    stats.tmp_blobs_removed += 1;
                }
            }
        }
    }
    let manifests_dir = cas_root.join("manifests");
    if reject_if_symlink(&manifests_dir).is_ok() {
        if let Ok(rd) = fs::read_dir(&manifests_dir) {
            for entry in rd.flatten() {
                if !is_regular_direct_child(&manifests_dir, &entry) {
                    continue;
                }
                if entry
                    .file_name()
                    .to_str()
                    .is_some_and(|s| s.starts_with(".tmp_"))
                    && fs::remove_file(entry.path()).is_ok()
                {
                    stats.tmp_manifests_removed += 1;
                }
            }
        }
    }
    if reject_if_symlink(cas_root).is_ok() {
        if let Ok(rd) = fs::read_dir(cas_root) {
            for entry in rd.flatten() {
                if !is_regular_direct_child(cas_root, &entry) {
                    continue;
                }
                if entry
                    .file_name()
                    .to_str()
                    .is_some_and(|s| s.starts_with(".receipts.jsonl.tmp."))
                    && fs::remove_file(entry.path()).is_ok()
                {
                    stats.tmp_receipts_removed += 1;
                }
            }
        }
    }
    let mut manifests = load_manifests_with_paths(cas_root);
    let cap = max_snapshots.max(1);
    let mut evicted_any = false;
    while manifests.len() > cap {
        let Some(evict_idx) = manifests
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, (_, m))| !pinned_manifests.contains(m.id.as_str()))
            .map(|(i, _)| i)
        else {
            break;
        };
        match fs::remove_file(&manifests[evict_idx].0) {
            Ok(()) => {
                manifests.remove(evict_idx);
                stats.evicted_manifests += 1;
                evicted_any = true;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                manifests.remove(evict_idx);
                evicted_any = true;
            }
            Err(_) => break, // NEVER remove from manifests Vec or GC blobs if manifest unlink failed!
        }
    }
    let mut manifests_synced = false;
    if evicted_any || stats.tmp_manifests_removed > 0 {
        // Strict C2.1 durability barrier: manifests/ sync failure MUST abort BEFORE blob GC!
        cas_fault_check("reconcile_manifests_dir_sync")
            .and_then(|()| sync_dir_strict(&manifests_dir))?;
        manifests_synced = true;
    }
    if stats.tmp_receipts_removed > 0 {
        cas_fault_check("reconcile_cas_root_dir_sync").and_then(|()| sync_dir_strict(cas_root))?;
    }
    let orphan_blobs =
        list_unreferenced_blob_paths_locked(cas_root, &manifests, pinned_hashes, lock);
    if !orphan_blobs.is_empty() {
        if !manifests_synced {
            // Unconditional C2.1 retry barrier: if a prior manifest unlink (in reconcile, eviction,
            // open(), or before SIGKILL) was never dir-synced, sync manifests/ strictly BEFORE unlinking blobs!
            cas_fault_check("reconcile_manifests_dir_sync")
                .and_then(|()| sync_dir_strict(&manifests_dir))?;
        }
        for path in orphan_blobs {
            if fs::remove_file(path).is_ok() {
                stats.orphan_blobs_removed += 1;
            }
        }
    }
    if stats.orphan_blobs_removed > 0 || stats.tmp_blobs_removed > 0 {
        cas_fault_check("reconcile_blobs_dir_sync").and_then(|()| sync_dir_strict(&blobs_dir))?;
    }
    stats.committed_cas_bytes = committed_cas_bytes_locked(cas_root, lock);
    Ok((manifests, stats))
}

fn baseline_and_pinned_retained_bytes(
    cas_root: &Path,
    manifests: &[(PathBuf, CasSnapshotManifest)],
    pinned_hashes: &HashSet<&str>,
    pinned_manifests: &HashSet<&str>,
) -> u64 {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut total = 0u64;
    for (idx, (m_path, manifest)) in manifests.iter().enumerate() {
        if idx == 0 || pinned_manifests.contains(manifest.id.as_str()) {
            total = total.saturating_add(fs::metadata(m_path).map(|m| m.len()).unwrap_or(0));
            for entry in manifest.files.values() {
                if is_valid_sha256_hex(&entry.sha256) && seen.insert(entry.sha256.as_str()) {
                    let p = cas_root.join("blobs").join(&entry.sha256);
                    if let Ok(meta) = fs::metadata(&p) {
                        total = total.saturating_add(meta.len());
                    }
                }
            }
        }
    }
    for &h in pinned_hashes {
        if is_valid_sha256_hex(h) && seen.insert(h) {
            let p = cas_root.join("blobs").join(h);
            if let Ok(meta) = fs::metadata(&p) {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

/// Pre-write admission check over combined `blobs/` + `manifests/` logical bytes.
/// Preserves the index-0 baseline, any pinned manifest IDs (e.g. active restore/undo targets),
/// and any pinned on-disk blobs (`pinned_hashes`), rejecting infeasible writes BEFORE eviction.
pub fn ensure_cas_budget_locked(
    cas_root: &Path,
    needed_new_bytes: u64,
    max_cas_bytes: u64,
    manifests: &mut Vec<(PathBuf, CasSnapshotManifest)>,
    pinned_hashes: &HashSet<&str>,
    pinned_manifests: &HashSet<&str>,
    lock: &CasLock,
) -> Result<u64, String> {
    if needed_new_bytes > max_cas_bytes {
        return Err(format!(
            "CAS_BUDGET_EXCEEDED: incoming snapshot requires {needed_new_bytes} bytes, exceeding workspace CAS budget of {max_cas_bytes} bytes"
        ));
    }
    let min_retained =
        baseline_and_pinned_retained_bytes(cas_root, manifests, pinned_hashes, pinned_manifests);
    if min_retained.saturating_add(needed_new_bytes) > max_cas_bytes {
        return Err(format!(
            "CAS_BUDGET_EXCEEDED: retained ({min_retained} bytes) + incoming ({needed_new_bytes} bytes) exceeds workspace CAS budget ({max_cas_bytes} bytes); existing snapshots preserved"
        ));
    }
    let manifests_dir = cas_root.join("manifests");
    let blobs_dir = cas_root.join("blobs");
    let mut current = committed_cas_bytes_locked(cas_root, lock);
    while current.saturating_add(needed_new_bytes) > max_cas_bytes {
        let Some(evict_idx) = manifests
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, (_, m))| !pinned_manifests.contains(m.id.as_str()))
            .map(|(i, _)| i)
        else {
            break;
        };
        let evicted_path = manifests[evict_idx].0.clone(); // preserve index 0 baseline & pinned manifests
        if let Err(e) = fs::remove_file(&evicted_path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(format!(
                    "CAS_EVICTION_UNLINK_FAILED: '{}': {e}",
                    evicted_path.display()
                ));
            }
        }
        manifests.remove(evict_idx);
        // Durability ordering: flush manifest unlink to `manifests/` BEFORE unlinking newly unreferenced blobs!
        sync_dir_strict(&manifests_dir)?;
        let removed_blobs =
            gc_unreferenced_blobs_with_pins_locked(cas_root, manifests, pinned_hashes, lock);
        if removed_blobs > 0 {
            sync_dir_strict(&blobs_dir)?;
        }
        current = committed_cas_bytes_locked(cas_root, lock);
    }
    if current.saturating_add(needed_new_bytes) > max_cas_bytes {
        return Err(format!(
            "CAS_BUDGET_EXCEEDED: committed ({current} bytes) + incoming ({needed_new_bytes} bytes) exceeds workspace CAS budget ({max_cas_bytes} bytes); existing snapshots preserved"
        ));
    }
    Ok(current)
}
