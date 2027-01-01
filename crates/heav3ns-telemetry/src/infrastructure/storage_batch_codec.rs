// [LAYER: INFRASTRUCTURE]
//! Pooled-buffer JSONL serialization & bundle byte-size estimation helpers shared by
//! [`crate::infrastructure::storage_batch_writer::BatchedTelemetryVaultWriter`].

use crate::domain::factory_types::ProcessedTurnTelemetry;
use crate::domain::storage_policy_types::{StorageBatchPolicy, StorageSyncMode};
use crate::infrastructure::audit_chain::append_audit_chain_batch;
use crate::infrastructure::vault_io::{append_bytes_o1_with_sync, ensure_private_dir, VaultFileLock};
use crate::infrastructure::vault_segments::rotate_and_prune_segments;
use crate::plumbing::buffer_pool::{ByteBufferPool, PooledByteBuffer};
use crate::plumbing::crypto_hash::{fnv1a_64, sha256_hex};
use serde::Serialize;
use serde_json::json;
use std::path::Path;

const STREAM_FILES: [&str; 7] = [
    "structural.jsonl",
    "harness.jsonl",
    "sft_episodes.jsonl",
    "dpo_pairs.jsonl",
    "rlm_trees.jsonl",
    "long_horizons.jsonl",
    "quarantine.jsonl",
];

/// Serializes `batch` into pooled buffers and commits all streams + audit chain under ONE `flock`.
pub(crate) fn commit_in_flight_batch(
    root_dir: &Path,
    policy: &StorageBatchPolicy,
    pool: &ByteBufferPool,
    batch: &[ProcessedTurnTelemetry],
) -> Result<(u64, u64, u64), String> {
    let mut bufs: Vec<PooledByteBuffer> =
        (0..STREAM_FILES.len()).map(|_| pool.checkout()).collect();
    let mut audit_owned: Vec<(&'static str, String, u64)> = Vec::with_capacity(batch.len());

    for bundle in batch {
        serialize_bundle_into_buffers(bundle, &mut bufs, &mut audit_owned)?;
    }

    ensure_private_dir(root_dir)?;
    let _lock = VaultFileLock::acquire(&root_dir.join(".vault.lock"))?;
    let per_stream_sync = policy.sync_mode == StorageSyncMode::StrictPerStreamFsync;

    let mut logical_bytes = 0u64;
    let mut physical_bytes = 0u64;
    let mut rotated = 0u64;

    for (idx, name) in STREAM_FILES.iter().enumerate() {
        if bufs[idx].is_empty() {
            continue;
        }
        let path = root_dir.join(name);
        logical_bytes = logical_bytes.saturating_add(bufs[idx].len() as u64);
        let written = append_bytes_o1_with_sync(&path, bufs[idx].as_slice(), per_stream_sync)?;
        physical_bytes = physical_bytes.saturating_add(written);
        let (did_rot, _, _) = rotate_and_prune_segments(
            &path,
            policy.max_segment_bytes,
            policy.max_cold_segments_per_stream,
        )?;
        if did_rot {
            rotated = rotated.saturating_add(1);
        }
    }

    let audit_refs: Vec<(&str, &str, u64)> = audit_owned
        .iter()
        .map(|(k, sha, ts)| (*k, sha.as_str(), *ts))
        .collect();
    let audit_max = policy
        .max_segment_bytes
        .saturating_mul((policy.max_cold_segments_per_stream as u64).max(1))
        .max(1024 * 1024);
    append_audit_chain_batch(&root_dir.join("audit_chain.jsonl"), &audit_refs, audit_max)?;
    Ok((logical_bytes, physical_bytes, rotated))
}

/// Computes an O(1) 64-bit deduplication fingerprint for burst-duplicate suppression at ingress.
pub(crate) fn bundle_dedup_fingerprint(bundle: &ProcessedTurnTelemetry) -> Option<u64> {
    if bundle.quarantined {
        return None;
    }
    if let Some(ref tree) = bundle.rlm_tree {
        return Some(fnv1a_64(tree.rollout_id.as_bytes()));
    }
    if let Some(ref ep) = bundle.sft_episode {
        return Some(fnv1a_64(ep.episode_id.as_bytes()));
    }
    if let Some(ref h) = bundle.harness_frame {
        return Some(fnv1a_64(h.event_id.as_bytes()));
    }
    if let Some(eid) = bundle
        .structural_frame
        .as_ref()
        .and_then(|v| v.get("eventId"))
        .and_then(serde_json::Value::as_str)
    {
        return Some(fnv1a_64(eid.as_bytes()));
    }
    bundle
        .attestations
        .first()
        .map(|a| fnv1a_64(a.payload_sha256.as_bytes()))
}

pub(crate) fn serialize_bundle_into_buffers(
    bundle: &ProcessedTurnTelemetry,
    bufs: &mut [PooledByteBuffer],
    audit_events: &mut Vec<(&'static str, String, u64)>,
) -> Result<(), String> {
    let ts = bundle.attestations.first().map_or(1, |a| a.attested_at_ms);
    if bundle.quarantined {
        let q_entry = json!({
            "privacyEpochId": bundle.budget_status.epoch_id,
            "coarsenedTimestampMs": ts,
            "profile": bundle.profile,
            "tier": bundle.effective_tier,
            "reason": bundle.quarantine_reason,
            "violationCount": bundle.attestations.iter().map(|a| a.violations.len()).sum::<usize>(),
            "attestations": bundle.attestations,
        });
        push_json_line(&mut bufs[6], &q_entry)?;
        let q_sha = sha256_hex(serde_json::to_vec(&q_entry).unwrap_or_default().as_slice());
        audit_events.push(("quarantine", q_sha, ts));
        return Ok(());
    }
    if let Some(ref s) = bundle.structural_frame {
        push_json_line(&mut bufs[0], s)?;
    }
    if let Some(ref h) = bundle.harness_frame {
        push_json_line(&mut bufs[1], h)?;
    }
    if let Some(ref ep) = bundle.sft_episode {
        push_json_line(&mut bufs[2], ep)?;
    }
    if let Some(ref pair) = bundle.dpo_pair {
        push_json_line(&mut bufs[3], pair)?;
    }
    if let Some(ref tree) = bundle.rlm_tree {
        push_json_line(&mut bufs[4], tree)?;
    }
    if let Some(ref hor) = bundle.long_horizon {
        push_json_line(&mut bufs[5], hor)?;
    }
    let mut att_buf = String::new();
    for a in &bundle.attestations {
        att_buf.push_str(a.tier.as_slug());
        att_buf.push(':');
        att_buf.push_str(&a.payload_sha256);
        att_buf.push('|');
    }
    let b_sha = sha256_hex(if att_buf.is_empty() { b"empty" } else { att_buf.as_bytes() });
    audit_events.push(("append_attested", b_sha, ts));
    Ok(())
}

pub(crate) fn estimate_bundle_bytes(b: &ProcessedTurnTelemetry) -> usize {
    let mut n = 512usize;
    if b.structural_frame.is_some() {
        n += 768;
    }
    if b.harness_frame.is_some() {
        n += 1_536;
    }
    if let Some(ref ep) = b.sft_episode {
        n += ep.sanitized_task_summary.len() + ep.sanitized_outcome_summary.len() + 512;
    }
    if b.dpo_pair.is_some() {
        n += 1_024;
    }
    if let Some(ref tree) = b.rlm_tree {
        n += tree.spans.len() * 256 + 512;
    }
    if b.long_horizon.is_some() {
        n += 1_536;
    }
    n
}

fn push_json_line<T: Serialize>(buf: &mut PooledByteBuffer, val: &T) -> Result<(), String> {
    let vec = buf.as_mut_vec();
    serde_json::to_writer(&mut *vec, val)
        .map_err(|e| format!("failed to serialize batched telemetry line: {e}"))?;
    vec.push(b'\n');
    Ok(())
}
