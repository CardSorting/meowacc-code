// [LAYER: INFRASTRUCTURE]
//! Deterministic knowledge reconciliation, hash-chained settlement receipts, live on-disk
//! SHA-256 artifact verification, and Sprint finality sealing for `FileProjectContextBridge`.

use crate::domain::types::context_bridge_ledger_types::{compute_artifact_manifest_hash, compute_settlement_receipt_hash, normalize_fact_key, verify_settlement_chain_strict, BridgeKnowledgeEntry, BridgeReconciliationReport, BridgeSettlementReceipt, KnowledgeStatus, SettlementReceiptKind, WorkFinality, GENESIS_SETTLEMENT_HASH, MAX_BRIDGE_KNOWLEDGE_ENTRIES, MAX_BRIDGE_SETTLEMENT_RECEIPTS};
use crate::domain::types::context_bridge_types::{normalize_artifact_key, BridgeWorkStatus, ProjectContextBridgeSnapshot};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::titan_firewall::sha256_hex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

const MAX_ARTIFACT_HASH_BYTES: u64 = 16 * 1024 * 1024;
const STALE_IN_PROGRESS_CLAIM_MS: u64 = 15 * 60 * 1_000;

fn clip(raw: &str, max_chars: usize) -> String {
    raw.trim().chars().take(max_chars).collect()
}

/// Safely resolves a relative deliverable path under `workspace_root`, rejecting traversal or absolute escapes.
pub(crate) fn safe_workspace_artifact_path(workspace_root: &Path, artifact: &str) -> Option<PathBuf> {
    let norm = normalize_artifact_key(artifact);
    if norm.is_empty() {
        return None;
    }
    let rel = Path::new(&norm);
    if rel.is_absolute() {
        return None;
    }
    let mut clean = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        return None;
    }
    Some(workspace_root.join(clean))
}

/// Computes the live on-disk SHA-256 of a workspace artifact (`None` if missing, directory, symlink, or > 16 MiB).
pub(crate) fn hash_workspace_artifact_on_disk(workspace_root: &Path, artifact: &str) -> Option<String> {
    let target = safe_workspace_artifact_path(workspace_root, artifact)?;
    let meta = fs::symlink_metadata(&target).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_ARTIFACT_HASH_BYTES {
        return None;
    }
    let bytes = fs::read(&target).ok()?;
    Some(sha256_hex(&bytes))
}

/// Appends one SHA-256 hash-chained `BridgeSettlementReceipt` onto `snap` (bounded to `MAX_BRIDGE_SETTLEMENT_RECEIPTS`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn append_settlement_receipt(
    snap: &mut ProjectContextBridgeSnapshot,
    kind: SettlementReceiptKind,
    work_record_id: &str,
    canonical_record_id: Option<String>,
    bot_id: &str,
    fencing_epoch: u64,
    turn_receipt_id: Option<String>,
    finality: WorkFinality,
    verified_artifacts: BTreeMap<String, String>,
    summary: &str,
) -> BridgeSettlementReceipt {
    let prev_hash = if snap.settlement_chain_head.is_empty() {
        GENESIS_SETTLEMENT_HASH.to_string()
    } else {
        snap.settlement_chain_head.clone()
    };
    let seq = snap.next_receipt_seq.saturating_add(1);
    snap.next_receipt_seq = seq;
    let mut rec = BridgeSettlementReceipt {
        seq,
        kind,
        work_record_id: clip(work_record_id, 80),
        canonical_record_id: canonical_record_id.map(|s| clip(&s, 80)),
        bot_id: clip(bot_id, 64),
        fencing_epoch,
        turn_receipt_id: turn_receipt_id.map(|s| clip(&s, 80)),
        finality,
        verified_artifacts,
        summary: clip(summary, 240),
        prev_hash,
        receipt_hash: String::new(),
        timestamp_ms: now_ms(),
    };
    rec.receipt_hash = compute_settlement_receipt_hash(&rec);
    snap.settlement_chain_head = rec.receipt_hash.clone();
    snap.settlement_receipts.push(rec.clone());
    if snap.settlement_receipts.len() > MAX_BRIDGE_SETTLEMENT_RECEIPTS {
        let overflow = snap.settlement_receipts.len() - MAX_BRIDGE_SETTLEMENT_RECEIPTS;
        snap.settlement_receipts.drain(0..overflow);
    }
    rec
}

/// Tiered tombstone-first GC for `work_records`: evicts `Superseded` / `Stale` / `UnverifiedProse`
/// records first, then non-finalized `Completed`, preserving active `InProgress` and `Finalized`
/// records so long sprints never lose active locks or sealed deliverables.
pub(crate) fn prune_work_records_safely(
    records: &mut Vec<crate::domain::types::context_bridge_types::BridgeWorkRecord>,
    max_len: usize,
) {
    while records.len() > max_len {
        let victim = records
            .iter()
            .position(|r| {
                r.status == BridgeWorkStatus::Superseded
                    || matches!(r.finality, WorkFinality::Stale | WorkFinality::UnverifiedProse)
            })
            .or_else(|| {
                records
                    .iter()
                    .position(|r| r.status == BridgeWorkStatus::Completed && r.finality != WorkFinality::Finalized)
            })
            .or_else(|| records.iter().position(|r| r.status != BridgeWorkStatus::InProgress))
            .unwrap_or(0);
        records.remove(victim);
    }
}

/// Tiered tombstone-first GC for `knowledge_entries`: evicts `Superseded` and `Stale` historical
/// revisions FIRST so long sprints never evict canonical `Active` or `UserOverridden` truths.
pub(crate) fn prune_knowledge_entries_safely(
    entries: &mut Vec<BridgeKnowledgeEntry>,
    max_len: usize,
) {
    while entries.len() > max_len {
        let victim = entries
            .iter()
            .position(|e| matches!(e.status, KnowledgeStatus::Superseded | KnowledgeStatus::Stale))
            .unwrap_or(0);
        entries.remove(victim);
    }
}

/// Upserts a canonical keyed fact in `snap.knowledge_entries`, automatically superseding any prior
/// active revision for the same `fact_key` (no-op if value hash is already active and unchanged).
pub(crate) fn upsert_knowledge_fact_unlocked(
    snap: &mut ProjectContextBridgeSnapshot,
    raw_key: &str,
    raw_value: &str,
    source_bot_id: &str,
    receipt_turn_id: Option<&str>,
    evidence_hash: Option<&str>,
    status: KnowledgeStatus,
) -> Option<u64> {
    let fact_key = normalize_fact_key(raw_key);
    let value = clip(raw_value, 320);
    if fact_key.is_empty() || value.is_empty() {
        return None;
    }
    let value_hash = sha256_hex(value.as_bytes())[..16].to_string();
    let evidence_clean = evidence_hash.map(|h| clip(h, 64)).filter(|h| !h.is_empty());

    // Idempotent no-op if latest active revision already matches both value_hash and evidence_hash
    // (increments assertion_count without ever promoting provenance_tier — EO-001 Article 2).
    if let Some(latest) = snap
        .knowledge_entries
        .iter_mut()
        .rev()
        .find(|e| e.fact_key == fact_key && e.status == status)
    {
        if latest.value_hash == value_hash && latest.evidence_hash == evidence_clean {
            latest.assertion_count = latest.assertion_count.saturating_add(1);
            return None;
        }
    }

    let next_rev = snap
        .knowledge_entries
        .iter()
        .filter(|e| e.fact_key == fact_key)
        .map(|e| e.revision)
        .max()
        .unwrap_or(0)
        .saturating_add(1);

    let now = now_ms();
    for prev in snap
        .knowledge_entries
        .iter_mut()
        .filter(|e| e.fact_key == fact_key && matches!(e.status, KnowledgeStatus::Active | KnowledgeStatus::UserOverridden))
    {
        prev.status = KnowledgeStatus::Superseded;
        prev.superseded_by_revision = Some(next_rev);
        prev.updated_at_ms = now;
    }

    let provenance_tier = if evidence_clean.is_some() {
        heav3ns_shield::EpistemicState::Verified
    } else if status == KnowledgeStatus::UserOverridden {
        heav3ns_shield::EpistemicState::Observed
    } else {
        heav3ns_shield::EpistemicState::Provisional
    };

    let entry_epoch = snap.epoch;
    snap.knowledge_entries.push(BridgeKnowledgeEntry {
        fact_key,
        revision: next_rev,
        status,
        provenance_tier,
        assertion_count: 1,
        value,
        value_hash,
        source_bot_id: clip(source_bot_id, 64),
        receipt_turn_id: receipt_turn_id.map(|t| clip(t, 80)),
        evidence_hash: evidence_clean,
        superseded_by_revision: None,
        epoch: entry_epoch,
        updated_at_ms: now,
    });
    prune_knowledge_entries_safely(&mut snap.knowledge_entries, MAX_BRIDGE_KNOWLEDGE_ENTRIES);
    Some(next_rev)
}

/// Reconciles `snap` against live workspace files on disk:
/// - Aborts orphaned `InProgress` claims (>15m, or all when `force_abort_in_progress == true` at sprint closeout)
/// - Re-opens `Completed` deliverables deleted from disk (`WorkFinality::Stale`)
/// - Detects external user modifications (`live_sha256 != recorded_hash` -> `UserOverridden` knowledge revision)
/// - Promotes `ReceiptVerified` work to `Finalized` and computes `finality_seal_hash` when `sprint_seal` is provided.
pub(crate) fn reconcile_snapshot_with_workspace(
    snap: &mut ProjectContextBridgeSnapshot,
    workspace_path: Option<&str>,
    force_abort_in_progress: bool,
    sprint_seal: Option<(&str, &str)>,
) -> BridgeReconciliationReport {
    let now = now_ms();
    let ws_root = workspace_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir());

    let mut stale_artifacts_reopened = 0usize;
    let mut user_overrides_detected = 0usize;
    let mut orphaned_claims_aborted = 0usize;
    let mut unverified_prose_flagged = 0usize;
    let mut changed = false;

    // 1. Reclaim orphaned or sprint-end lingering `InProgress` claims.
    let mut aborted_records: Vec<(String, String, u64)> = Vec::new();
    for rec in &mut snap.work_records {
        if rec.status == BridgeWorkStatus::InProgress
            && (force_abort_in_progress || now.saturating_sub(rec.updated_at_ms) >= STALE_IN_PROGRESS_CLAIM_MS)
        {
            rec.status = BridgeWorkStatus::Superseded;
            rec.updated_at_ms = now;
            orphaned_claims_aborted += 1;
            aborted_records.push((rec.id.clone(), rec.owner_bot_id.clone(), rec.fencing_epoch));
            changed = true;
        }
    }
    for (rid, owner, fence) in aborted_records {
        append_settlement_receipt(
            snap,
            SettlementReceiptKind::Aborted,
            &rid,
            None,
            &owner,
            fence,
            None,
            WorkFinality::Stale,
            BTreeMap::new(),
            if force_abort_in_progress {
                "Sprint closeout aborted lingering InProgress claim"
            } else {
                "Reconciler aborted stale (>15m) InProgress claim"
            },
        );
    }

    // 2. Canonical latest-artifact disk-truth SHA-256 reconciliation:
    //    First find the LATEST authoritative work record per artifact path so historical records
    //    from earlier sprints/edits NEVER trigger false `user_overrides_detected` alerts!
    let mut latest_authoritative_idx: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, rec) in snap.work_records.iter().enumerate() {
        if rec.status == BridgeWorkStatus::Completed && rec.finality != WorkFinality::UnverifiedProse {
            for art in &rec.artifacts {
                latest_authoritative_idx.insert(art.clone(), idx);
            }
        }
    }

    let mut verified_manifest: BTreeMap<String, String> = BTreeMap::new();
    let mut stale_keys: Vec<String> = Vec::new();
    let mut user_override_events: Vec<(String, String, String, String, u64)> = Vec::new();

    for (idx, rec) in snap.work_records.iter_mut().enumerate() {
        if rec.status != BridgeWorkStatus::Completed {
            continue;
        }
        if rec.finality == WorkFinality::UnverifiedProse {
            unverified_prose_flagged += 1;
            continue;
        }
        if let Some(ref root) = ws_root {
            let mut missing_all = !rec.artifacts.is_empty();
            let mut updated_hashes = rec.artifact_hashes.clone();
            for art in &rec.artifacts {
                let is_canonical_latest = latest_authoritative_idx.get(art).copied() == Some(idx);
                if let Some(live_hash) = hash_workspace_artifact_on_disk(root, art) {
                    missing_all = false;
                    if is_canonical_latest {
                        if let Some(prev_hash) = rec.artifact_hashes.get(art) {
                            if prev_hash != &live_hash {
                                user_overrides_detected += 1;
                                updated_hashes.insert(art.clone(), live_hash.clone());
                                user_override_events.push((
                                    rec.id.clone(),
                                    art.clone(),
                                    prev_hash.clone(),
                                    live_hash.clone(),
                                    rec.fencing_epoch,
                                ));
                                changed = true;
                            }
                        } else {
                            updated_hashes.insert(art.clone(), live_hash.clone());
                            changed = true;
                        }
                        verified_manifest.insert(art.clone(), live_hash);
                    } else {
                        // Sync superseded older record to live hash quietly (zero false override alert).
                        updated_hashes.insert(art.clone(), live_hash);
                    }
                } else {
                    updated_hashes.remove(art);
                    if is_canonical_latest {
                        stale_keys.push(art.clone());
                    }
                }
            }
            rec.artifact_hashes = updated_hashes;
            if missing_all && rec.finality != WorkFinality::Stale {
                rec.finality = WorkFinality::Stale;
                rec.updated_at_ms = now;
                stale_artifacts_reopened += 1;
                changed = true;
            } else if !missing_all
                && sprint_seal.is_some()
                && rec.finality.blocks_duplicate_work()
                && rec.finality != WorkFinality::Finalized
            {
                rec.finality = WorkFinality::Finalized;
                rec.updated_at_ms = now;
                changed = true;
            }
        } else {
            for (k, v) in &rec.artifact_hashes {
                verified_manifest.insert(k.clone(), v.clone());
            }
            if sprint_seal.is_some()
                && rec.finality.blocks_duplicate_work()
                && rec.finality != WorkFinality::Finalized
            {
                rec.finality = WorkFinality::Finalized;
                rec.updated_at_ms = now;
                changed = true;
            }
        }
    }

    // 2b. Single-Active-Truth Knowledge Reconciliation: guarantee at most ONE Active/UserOverridden
    // entry survives per `fact_key`, auto-superseding any stale duplicate active revisions.
    {
        let mut max_rev_by_key: BTreeMap<String, u64> = BTreeMap::new();
        for entry in &snap.knowledge_entries {
            if matches!(entry.status, KnowledgeStatus::Active | KnowledgeStatus::UserOverridden) {
                let cur = max_rev_by_key.entry(entry.fact_key.clone()).or_insert(0);
                if entry.revision > *cur {
                    *cur = entry.revision;
                }
            }
        }
        for entry in &mut snap.knowledge_entries {
            if matches!(entry.status, KnowledgeStatus::Active | KnowledgeStatus::UserOverridden) {
                if let Some(&highest) = max_rev_by_key.get(&entry.fact_key) {
                    if entry.revision < highest {
                        entry.status = KnowledgeStatus::Superseded;
                        entry.superseded_by_revision = Some(highest);
                        entry.updated_at_ms = now;
                        changed = true;
                    }
                }
            }
        }
    }

    let manifest_hash = compute_artifact_manifest_hash(&verified_manifest);
    let already_idempotently_sealed = sprint_seal.is_some()
        && !changed
        && snap.finality_seal_hash.is_some()
        && snap.knowledge_entries.iter().rev().any(|e| {
            e.fact_key == "sprint:latest"
                && e.status == KnowledgeStatus::Active
                && e.evidence_hash.as_deref() == Some(manifest_hash.as_str())
        });

    if changed || (sprint_seal.is_some() && !already_idempotently_sealed) {
        snap.epoch = snap.epoch.saturating_add(1);
    }

    for art in stale_keys {
        let key = normalize_fact_key(&format!("artifact:{art}"));
        for entry in snap
            .knowledge_entries
            .iter_mut()
            .filter(|e| e.fact_key == key && matches!(e.status, KnowledgeStatus::Active | KnowledgeStatus::UserOverridden))
        {
            entry.status = KnowledgeStatus::Stale;
            entry.updated_at_ms = now;
            changed = true;
        }
    }

    for (rid, art, prev_h, live_h, fence) in user_override_events {
        let key = format!("artifact:{art}");
        let desc = format!(
            "User externally modified '{art}' on disk (sha256 {} -> {}); respect user changes.",
            &prev_h[..prev_h.len().min(12)],
            &live_h[..live_h.len().min(12)]
        );
        let _ = upsert_knowledge_fact_unlocked(
            snap,
            &key,
            &desc,
            "user",
            None,
            Some(&live_h),
            KnowledgeStatus::UserOverridden,
        );
        let mut arts = BTreeMap::new();
        arts.insert(art, live_h);
        append_settlement_receipt(
            snap,
            SettlementReceiptKind::UserOverrideDetected,
            &rid,
            None,
            "user",
            fence,
            None,
            WorkFinality::ReceiptVerified,
            arts,
            &desc,
        );
    }

    // 3. Emit reconciliation or idempotent sprint finality seal receipt.
    if let Some((mission_id, summary)) = sprint_seal {
        if !already_idempotently_sealed {
            let seal_summary = clip(summary, 220);
            let _ = upsert_knowledge_fact_unlocked(
                snap,
                "sprint:latest",
                &format!("Sprint '{mission_id}' finalized: {seal_summary}"),
                "ceo-parent",
                None,
                Some(&manifest_hash),
                KnowledgeStatus::Active,
            );
            append_settlement_receipt(
                snap,
                SettlementReceiptKind::SprintFinalized,
                mission_id,
                None,
                "ceo-parent",
                snap.next_fencing_epoch,
                None,
                WorkFinality::Finalized,
                verified_manifest.clone(),
                &seal_summary,
            );
            let seal_input = format!(
                "seal:v1|project={}|mission={}|head={}|manifest={}|summary={}",
                snap.project_id, mission_id, snap.settlement_chain_head, manifest_hash, seal_summary
            );
            snap.finality_seal_hash = Some(sha256_hex(seal_input.as_bytes()));
        }
    } else if changed {
        append_settlement_receipt(
            snap,
            SettlementReceiptKind::Reconciled,
            &snap.project_id.clone(),
            None,
            "reconciler",
            snap.next_fencing_epoch,
            None,
            WorkFinality::ReceiptVerified,
            verified_manifest.clone(),
            &format!(
                "Reconciled workspace truth (stale={stale_artifacts_reopened}, userOverrides={user_overrides_detected}, aborted={orphaned_claims_aborted})"
            ),
        );
    }

    snap.last_reconciled_at_ms = now;
    snap.updated_at_ms = now;

    let chain_valid = verify_settlement_chain_strict(
        &snap.settlement_receipts,
        &snap.settlement_chain_head,
        snap.next_receipt_seq,
    );
    let superseded_facts_count = snap
        .knowledge_entries
        .iter()
        .filter(|e| e.status == KnowledgeStatus::Superseded)
        .count();

    BridgeReconciliationReport {
        project_id: snap.project_id.clone(),
        chain_valid,
        chain_head: snap.settlement_chain_head.clone(),
        finality_seal_hash: snap.finality_seal_hash.clone(),
        stale_artifacts_reopened,
        user_overrides_detected,
        orphaned_claims_aborted,
        unverified_prose_flagged,
        superseded_facts_count,
        verified_artifacts_count: verified_manifest.len(),
        reconciled_at_ms: now,
    }
}
