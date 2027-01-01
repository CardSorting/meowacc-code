// [LAYER: INFRASTRUCTURE]
use crate::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas_codec::{
    ingest_opened_file_streaming_budgeted, max_staging_bytes_for, probe_encoded_size_opened_file,
    stream_hash_opened_file, validate_existing_blob_header,
};
use crate::infrastructure::workspace_cas_storage::{
    committed_cas_bytes_locked, ensure_cas_budget_locked, gc_unreferenced_blobs_with_pins_locked,
    reconcile_cas_with_pins_locked, reject_if_symlink, CasFileEntry, CasLock, CasSnapshotManifest,
    MAX_STORED_SNAPSHOTS,
};
use crate::infrastructure::workspace_cas_tx::{
    cas_fault_check, cas_telemetry, sync_dir_strict, CasBudgetLedger,
};
use crate::infrastructure::workspace_fs_confined::{ConfinedLeafState, ConfinedWorkspaceDir};
use crate::infrastructure::workspace_restore_tx::{
    execute_confined_restore_tx, recover_restore_tx_journal,
};
use crate::plumbing::hash_and_math::now_ms;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

impl WorkspaceSnapshotCas {
    fn sha256_hex(bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        format!("{:x}", hasher.finalize())
    }

    pub(crate) fn capture_snapshot_locked(
        &mut self,
        label: &str,
        turn_number: u64,
        lock: &CasLock,
    ) -> Result<String, String> {
        let empty: HashSet<&str> = HashSet::new();
        self.capture_snapshot_locked_with_pins(label, turn_number, &empty, &empty, true, lock)
    }

    pub(crate) fn capture_snapshot_locked_with_pins(
        &mut self,
        label: &str,
        turn_number: u64,
        extra_pins: &HashSet<&str>,
        pinned_manifests: &HashSet<&str>,
        reclaim_restore_journal: bool,
        lock: &CasLock,
    ) -> Result<String, String> {
        let blobs_dir = self.cas_root.join("blobs");
        let manifests_dir = self.cas_root.join("manifests");
        reject_if_symlink(&blobs_dir)?;
        reject_if_symlink(&manifests_dir)?;
        let confined = ConfinedWorkspaceDir::open(&self.workspace_root)?;
        if reclaim_restore_journal {
            // Propagate journal corruption / missing backup errors instead of capturing a torn workspace!
            recover_restore_tx_journal(&self.cas_root, Some(&confined))?;
        }
        let (mut manifests, _) = reconcile_cas_with_pins_locked(
            &self.cas_root,
            Some(&confined),
            MAX_STORED_SNAPSHOTS,
            extra_pins,
            pinned_manifests,
            false,
            lock,
        )?;

        // Hint map (rel -> size) from latest manifest ONLY for branch-predicting >64 KiB dedup checks;
        // NEVER trusted as identity (cryptographic SHA-256 always governs dedup).
        let latest_hints: HashMap<String, u64> = manifests
            .last()
            .map(|(_, m)| m.files.iter().map(|(k, v)| (k.clone(), v.size)).collect())
            .unwrap_or_default();

        let workspace_files = self.collect_workspace_files(&confined)?;
        // Exact JSON-escaped upper bound (handling 6x `\u00xx` control-byte & 2x `"`/`\` escapes)
        let json_escaped_max = |s: &str| -> u64 {
            s.chars()
                .map(|ch| {
                    if (ch as u32) < 0x20 {
                        6u64
                    } else if ch == '"' || ch == '\\' {
                        2u64
                    } else {
                        ch.len_utf8() as u64
                    }
                })
                .sum()
        };
        let est_manifest_bytes: u64 = 256u64
            .saturating_add(json_escaped_max(label))
            .saturating_add(
                workspace_files
                    .iter()
                    .map(|(rel, _)| json_escaped_max(rel).saturating_add(128))
                    .sum::<u64>(),
            );
        let mut ledger = CasBudgetLedger::new(
            committed_cas_bytes_locked(&self.cas_root, lock),
            self.max_cas_bytes,
        );

        struct StagedBatchGuard(Vec<(String, PathBuf, u64, u64)>);
        impl Drop for StagedBatchGuard {
            fn drop(&mut self) {
                for (_, path, _, _) in &self.0 {
                    let _ = fs::remove_file(path);
                }
            }
        }

        let mut staged_guard = StagedBatchGuard(Vec::new());
        let mut staged_hashes: HashSet<String> = HashSet::new();
        let mut files: BTreeMap<String, CasFileEntry> = BTreeMap::new();

        for (file_idx, (rel, initial_len)) in workspace_files.iter().enumerate() {
            let req_bound = max_staging_bytes_for(*initial_len);
            let tight_budget = !ledger.can_reserve(req_bound);

            // When budget is tight, first check whether this file is ALREADY validly deduplicated
            // (zero disk writes, zero eviction!) with full FileIdentity + confined path recheck!
            if tight_budget {
                let maybe_hashed = match confined.inspect_leaf(rel)? {
                    ConfinedLeafState::RegularFile(mut f, m_before)
                        if m_before.len() <= self.max_single_blob_bytes =>
                    {
                        let (h, sz) = stream_hash_opened_file(&mut f)?;
                        let same_meta = |a: &fs::Metadata, b: &fs::Metadata| -> bool {
                            let base_ok =
                                a.len() == b.len() && a.modified().ok() == b.modified().ok();
                            #[cfg(unix)]
                            {
                                use std::os::unix::fs::MetadataExt;
                                base_ok
                                    && a.dev() == b.dev()
                                    && a.ino() == b.ino()
                                    && a.ctime() == b.ctime()
                                    && a.ctime_nsec() == b.ctime_nsec()
                            }
                            #[cfg(not(unix))]
                            {
                                base_ok
                            }
                        };
                        let fd_ok = f
                            .metadata()
                            .ok()
                            .is_some_and(|m_after| same_meta(&m_before, &m_after));
                        let path_ok = matches!(confined.inspect_leaf(rel), Ok(ConfinedLeafState::RegularFile(_, m_path)) if same_meta(&m_before, &m_path));
                        if sz <= self.max_single_blob_bytes
                            && sz == m_before.len()
                            && fd_ok
                            && path_ok
                        {
                            Some((h, sz))
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some((sha256, size)) = maybe_hashed {
                    let dest = self.blob_path(&sha256);
                    let already_valid = staged_hashes.contains(&sha256)
                        || (dest.exists()
                            && validate_existing_blob_header(&dest, &sha256, size).is_ok());
                    if already_valid {
                        files.insert(rel.clone(), CasFileEntry { sha256, size });
                        continue;
                    }
                    // Genuinely new blob cannot fit in remaining budget: probe ALL remaining workspace files
                    // via zero-disk-write descriptor-confined streaming to compute exact sequential peak + manifest_len
                    // BEFORE evicting any committed non-baseline snapshot!
                    if manifests.len() > 1 {
                        let mut all_pins: HashSet<String> =
                            extra_pins.iter().map(|s| (*s).to_string()).collect();
                        for e in files.values() {
                            all_pins.insert(e.sha256.clone());
                        }
                        let mut running_staged = ledger.staged();
                        let mut seq_peak = running_staged;
                        let mut seen_new: HashSet<String> = staged_hashes.clone();
                        for (rem_rel, _) in &workspace_files[file_idx..] {
                            let probed = match confined.inspect_leaf(rem_rel) {
                                Ok(ConfinedLeafState::RegularFile(mut f, _)) => {
                                    probe_encoded_size_opened_file(
                                        &mut f,
                                        self.max_single_blob_bytes,
                                    )?
                                }
                                Ok(_) => None,
                                Err(e) if e.contains("CAS_CONFINEMENT_SYMLINK") => None,
                                Err(e) => return Err(e),
                            };
                            if let Some((h, raw_l, enc_bytes)) = probed {
                                all_pins.insert(h.clone());
                                let bp = self.blob_path(&h);
                                let valid_disk = bp.exists()
                                    && validate_existing_blob_header(&bp, &h, raw_l).is_ok();
                                if !valid_disk && seen_new.insert(h) {
                                    seq_peak = seq_peak.max(
                                        running_staged.saturating_add(max_staging_bytes_for(raw_l)),
                                    );
                                    running_staged = running_staged.saturating_add(enc_bytes);
                                }
                            }
                        }
                        let needed_for_room =
                            seq_peak.max(running_staged.saturating_add(est_manifest_bytes));
                        let pin_refs: HashSet<&str> = all_pins.iter().map(String::as_str).collect();
                        let new_committed = ensure_cas_budget_locked(
                            &self.cas_root,
                            needed_for_room,
                            self.max_cas_bytes,
                            &mut manifests,
                            &pin_refs,
                            pinned_manifests,
                            lock,
                        )?;
                        self.snapshots = manifests.iter().map(|(_, m)| m.clone()).collect();
                        ledger.set_committed(new_committed);
                    }
                }
            }

            let src_file = match confined.inspect_leaf(rel) {
                Ok(ConfinedLeafState::RegularFile(f, _)) => f,
                Ok(ConfinedLeafState::Absent) => continue,
                Ok(ConfinedLeafState::Symlink) => {
                    return Err(format!(
                        "CAS_SOURCE_MUTATED: '{rel}' became a symlink during capture"
                    ));
                }
                Ok(_) => continue,
                Err(e) => return Err(e),
            };
            let recheck = || match confined.inspect_leaf(rel) {
                Ok(ConfinedLeafState::RegularFile(_, meta)) => Ok(meta),
                Ok(ConfinedLeafState::Symlink) => Err(format!(
                    "CAS_SOURCE_MUTATED: '{rel}' replaced by symlink during capture"
                )),
                Ok(_) => Err(format!(
                    "CAS_SOURCE_MUTATED: '{rel}' vanished or changed type during capture"
                )),
                Err(e) => Err(format!(
                    "CAS_SOURCE_MUTATED: '{rel}' confinement recheck failed: {e}"
                )),
            };
            let hint_match = latest_hints.get(rel).copied() == Some(*initial_len) || tight_budget;
            let Some(ingested) = ingest_opened_file_streaming_budgeted(
                src_file,
                rel,
                &recheck,
                &blobs_dir,
                self.max_single_blob_bytes,
                &staged_hashes,
                hint_match,
                &mut ledger,
            )?
            else {
                continue;
            };
            if let Some(staged_path) = ingested.staged_path {
                staged_guard.0.push((
                    ingested.sha256.clone(),
                    staged_path,
                    ingested.encoded_disk_bytes,
                    ingested.raw_len,
                ));
                staged_hashes.insert(ingested.sha256.clone());
            }
            files.insert(
                rel.clone(),
                CasFileEntry {
                    sha256: ingested.sha256,
                    size: ingested.raw_len,
                },
            );
        }

        let ts = now_ms();
        let tree_digest =
            Self::sha256_hex(serde_json::to_string(&files).unwrap_or_default().as_bytes());
        let mut seq = 0u64;
        let mut id = format!("snap_{turn_number}_{}", &tree_digest[..8]);
        while manifests.iter().any(|(_, s)| s.id == id) {
            seq += 1;
            id = format!("snap_{turn_number}_{}_{seq}", &tree_digest[..8]);
        }
        let manifest = CasSnapshotManifest {
            id: id.clone(),
            label: label.to_string(),
            turn_number,
            timestamp_ms: ts,
            files,
        };
        let serialized = serde_json::to_string(&manifest)
            .map_err(|e| format!("CAS manifest serialization failed: {e}"))?;
        let manifest_len = serialized.len() as u64;

        let mut pinned_hashes: HashSet<&str> =
            manifest.files.values().map(|e| e.sha256.as_str()).collect();
        pinned_hashes.extend(extra_pins.iter().copied());

        if !ledger.can_reserve(manifest_len) {
            let needed_total = ledger.staged().saturating_add(manifest_len);
            let new_committed = ensure_cas_budget_locked(
                &self.cas_root,
                needed_total,
                self.max_cas_bytes,
                &mut manifests,
                &pinned_hashes,
                pinned_manifests,
                lock,
            )?;
            self.snapshots = manifests.iter().map(|(_, m)| m.clone()).collect();
            ledger.set_committed(new_committed);
        }
        let manifest_reserved = ledger.reserve(manifest_len)?;

        // Atomically publish staged objects without overwriting valid existing objects.
        let mut published_any = false;
        while let Some((sha256, staged_path, _, raw_len)) = staged_guard.0.pop() {
            let dest = self.blob_path(&sha256);
            if let Err(e) = reject_if_symlink(&dest) {
                let _ = fs::remove_file(&staged_path);
                ledger.release_reservation(manifest_reserved);
                let _ = gc_unreferenced_blobs_with_pins_locked(
                    &self.cas_root,
                    &manifests,
                    extra_pins,
                    lock,
                );
                return Err(e);
            }
            if dest.exists() && validate_existing_blob_header(&dest, &sha256, raw_len).is_ok() {
                let _ = fs::remove_file(&staged_path);
            } else {
                if let Err(e) = cas_fault_check("blob_publish_rename").and_then(|()| {
                    fs::rename(&staged_path, &dest)
                        .map_err(|err| format!("CAS blob publish failed for '{sha256}': {err}"))
                }) {
                    let _ = fs::remove_file(&staged_path);
                    ledger.release_reservation(manifest_reserved);
                    let _ = gc_unreferenced_blobs_with_pins_locked(
                        &self.cas_root,
                        &manifests,
                        extra_pins,
                        lock,
                    );
                    return Err(e);
                }
                published_any = true;
            }
        }
        if published_any {
            if let Err(e) =
                cas_fault_check("blob_dir_sync").and_then(|()| sync_dir_strict(&blobs_dir))
            {
                ledger.release_reservation(manifest_reserved);
                let _ = gc_unreferenced_blobs_with_pins_locked(
                    &self.cas_root,
                    &manifests,
                    extra_pins,
                    lock,
                );
                return Err(e);
            }
        }

        let manifest_path = manifests_dir.join(format!("{ts}_{id}.json"));
        if let Err(e) = reject_if_symlink(&manifest_path) {
            ledger.release_reservation(manifest_reserved);
            let _ = gc_unreferenced_blobs_with_pins_locked(
                &self.cas_root,
                &manifests,
                extra_pins,
                lock,
            );
            return Err(e);
        }
        static CAS_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp_seq = CAS_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp_manifest = manifests_dir.join(format!(
            ".tmp_{ts}_{id}_{}_{tmp_seq}.json",
            std::process::id()
        ));
        let write_res = (|| -> Result<(), String> {
            use std::io::Write;
            cas_fault_check("manifest_create")?;
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_manifest)
                .map_err(|e| format!("CAS manifest create failed: {e}"))?;
            f.write_all(serialized.as_bytes())
                .map_err(|e| format!("CAS manifest write failed: {e}"))?;
            f.sync_all()
                .map_err(|e| format!("CAS manifest sync failed: {e}"))?;
            cas_telemetry::record_file_sync();
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp_manifest);
            ledger.release_reservation(manifest_reserved);
            let _ = gc_unreferenced_blobs_with_pins_locked(
                &self.cas_root,
                &manifests,
                extra_pins,
                lock,
            );
            return Err(e);
        }
        if let Err(e) = cas_fault_check("manifest_publish_rename").and_then(|()| {
            fs::rename(&tmp_manifest, &manifest_path)
                .map_err(|err| format!("CAS manifest commit failed: {err}"))
        }) {
            let _ = fs::remove_file(&tmp_manifest);
            ledger.release_reservation(manifest_reserved);
            let _ = gc_unreferenced_blobs_with_pins_locked(
                &self.cas_root,
                &manifests,
                extra_pins,
                lock,
            );
            return Err(e);
        }
        cas_fault_check("manifest_dir_sync").and_then(|()| sync_dir_strict(&manifests_dir))?;
        ledger.release_reservation(manifest_reserved);
        ledger.clear_staged();

        manifests.push((manifest_path, manifest));
        let mut evicted_any = false;
        while manifests.len() > MAX_STORED_SNAPSHOTS {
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
                    evicted_any = true;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    manifests.remove(evict_idx);
                    evicted_any = true;
                }
                Err(_) => break, // NEVER remove from manifests or GC blobs if manifest unlink failed!
            }
        }
        if evicted_any {
            // Strict durability ordering: manifest removal MUST be durable in `manifests/` BEFORE unlinking orphan blobs!
            sync_dir_strict(&manifests_dir)?;
            let _ = gc_unreferenced_blobs_with_pins_locked(
                &self.cas_root,
                &manifests,
                extra_pins,
                lock,
            );
            sync_dir_strict(&blobs_dir)?;
        }
        self.snapshots = manifests.into_iter().map(|(_, m)| m).collect();
        Ok(id)
    }

    /// Descriptor-confined, WAL-ordered FSM one-pass restore/undo execution on a single pinned `ConfinedWorkspaceDir`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn execute_one_pass_restore_tx(
        &mut self,
        confined: &ConfinedWorkspaceDir,
        pre_snap_label: &str,
        pre_snap_turn: u64,
        to_remove: &[String],
        to_restore: &[(String, CasFileEntry)],
        pinned_manifest_ids: &[String],
        extra_pinned_blobs: &[String],
        required_old_hashes: Option<&BTreeMap<String, Option<String>>>,
        lock: &CasLock,
    ) -> Result<Vec<String>, String> {
        let cas_root = self.cas_root.clone();
        let restore_specs: Vec<(String, String, u64)> = to_restore
            .iter()
            .map(|(rel, e)| (rel.clone(), e.sha256.clone(), e.size))
            .collect();
        let mut extra_pins_owned: Vec<String> =
            to_restore.iter().map(|(_, e)| e.sha256.clone()).collect();
        extra_pins_owned.extend(extra_pinned_blobs.iter().cloned());
        execute_confined_restore_tx(
            &cas_root,
            confined,
            to_remove,
            &restore_specs,
            required_old_hashes,
            || {
                let extra_pins: HashSet<&str> =
                    extra_pins_owned.iter().map(String::as_str).collect();
                let pinned_m: HashSet<&str> =
                    pinned_manifest_ids.iter().map(String::as_str).collect();
                self.capture_snapshot_locked_with_pins(
                    pre_snap_label,
                    pre_snap_turn,
                    &extra_pins,
                    &pinned_m,
                    false,
                    lock,
                )
                .map(|_| ())
            },
        )
    }
}
