// [LAYER: DOMAIN]
//! Pure domain DTOs and deterministic cryptographic chain/manifest primitives for the
//! Sovereign Project Context Bridge: keyed knowledge reconciliation, fenced settlement
//! receipts, and sprint finality seals (`<= 3` structs, 0% I/O).

use crate::plumbing::titan_firewall::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_BRIDGE_KNOWLEDGE_ENTRIES: usize = 96;
pub const MAX_BRIDGE_SETTLEMENT_RECEIPTS: usize = 128;
pub const GENESIS_SETTLEMENT_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Monotonic finality tier for a bridged work record (`prose` can NEVER forge `ReceiptVerified`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WorkFinality {
    /// Active claim or zero-file task without CAS/disk artifact verification yet.
    #[default]
    Provisional,
    /// Specialist claimed completion in prose while declared file artifacts were missing/unmodified.
    /// NEVER blocks future specialists with `DEDUP_BRIDGE_HIT`!
    UnverifiedProse,
    /// Backed by runtime-verified `TurnReceipt` CAS hashes or live on-disk SHA-256 verification.
    ReceiptVerified,
    /// Sealed by `finalize_project_sprint` at mission closeout after full disk-truth reconciliation.
    Finalized,
    /// Previously verified deliverable was later deleted on disk; re-opened for clean regeneration.
    Stale,
}

impl WorkFinality {
    /// Returns `true` if this finality tier is authoritative enough to short-circuit duplicate work.
    /// EO-001 Phase Two: unverified `Provisional` or `UnverifiedProse` claims NEVER block work.
    #[inline]
    pub const fn blocks_duplicate_work(self) -> bool {
        matches!(self, Self::ReceiptVerified | Self::Finalized)
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Provisional => "provisional",
            Self::UnverifiedProse => "unverified_prose",
            Self::ReceiptVerified => "receipt_verified",
            Self::Finalized => "finalized",
            Self::Stale => "stale",
        }
    }
}

/// Lifecycle status of a canonical knowledge fact inside a project's reconciled knowledge ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeStatus {
    #[default]
    Active,
    Superseded,
    Stale,
    UserOverridden,
}

/// Kind of hash-chained settlement transition recorded in `ProjectContextBridgeSnapshot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SettlementReceiptKind {
    #[default]
    Claimed,
    Completed,
    DedupShortCircuited,
    Aborted,
    Reconciled,
    UserOverrideDetected,
    SprintFinalized,
}

/// Struct 1: One canonical, versioned knowledge entry inside a project's knowledge ledger.
/// Updating the same `fact_key` deterministically transitions the prior revision `Active -> Superseded`
/// so sibling specialists NEVER receive contradictory active truths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeKnowledgeEntry {
    pub fact_key: String,
    pub revision: u64,
    pub status: KnowledgeStatus,
    #[serde(default)]
    pub provenance_tier: heav3ns_shield::EpistemicState,
    #[serde(default)]
    pub assertion_count: u32,
    pub value: String,
    pub value_hash: String,
    pub source_bot_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by_revision: Option<u64>,
    #[serde(default)]
    pub epoch: u64,
    pub updated_at_ms: u64,
}

/// Struct 2: One SHA-256 hash-chained settlement receipt providing tamper-evident provenance
/// across claims, verified completions, dedup short-circuits, aborts, reconciliations, and finality seals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeSettlementReceipt {
    pub seq: u64,
    pub kind: SettlementReceiptKind,
    pub work_record_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_record_id: Option<String>,
    pub bot_id: String,
    pub fencing_epoch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_receipt_id: Option<String>,
    pub finality: WorkFinality,
    #[serde(default)]
    pub verified_artifacts: BTreeMap<String, String>,
    pub summary: String,
    pub prev_hash: String,
    pub receipt_hash: String,
    pub timestamp_ms: u64,
}

/// Struct 3: Deterministic audit and self-healing reconciliation report emitted by
/// `reconcile_with_workspace` and `finalize_sprint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BridgeReconciliationReport {
    pub project_id: String,
    pub chain_valid: bool,
    pub chain_head: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finality_seal_hash: Option<String>,
    pub stale_artifacts_reopened: usize,
    pub user_overrides_detected: usize,
    pub orphaned_claims_aborted: usize,
    pub unverified_prose_flagged: usize,
    pub superseded_facts_count: usize,
    pub verified_artifacts_count: usize,
    pub reconciled_at_ms: u64,
}

/// Canonicalizes a knowledge ledger fact key (`"Decision: Color Palette"` -> `"decision:color-palette"`).
pub fn normalize_fact_key(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let mut out = String::with_capacity(lower.len());
    let mut prev_sep = false;
    for ch in lower.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, ':' | '/' | '.' | '_') {
            out.push(ch);
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('-');
            prev_sep = true;
        }
    }
    out.trim_matches('-').chars().take(96).collect()
}

/// Computes the deterministic SHA-256 digest of a `BridgeSettlementReceipt` chained to `prev_hash`.
pub fn compute_settlement_receipt_hash(rec: &BridgeSettlementReceipt) -> String {
    let mut payload = format!(
        "v1|seq={}|kind={:?}|wrk={}|canon={}|bot={}|fence={}|turn={}|fin={}|sum={}|ts={}|prev={}",
        rec.seq,
        rec.kind,
        rec.work_record_id,
        rec.canonical_record_id.as_deref().unwrap_or(""),
        rec.bot_id,
        rec.fencing_epoch,
        rec.turn_receipt_id.as_deref().unwrap_or(""),
        rec.finality.as_str(),
        rec.summary,
        rec.timestamp_ms,
        rec.prev_hash,
    );
    for (k, v) in &rec.verified_artifacts {
        payload.push('|');
        payload.push_str(k);
        payload.push('=');
        payload.push_str(v);
    }
    sha256_hex(payload.as_bytes())
}

/// Verifies that a bounded window of settlement receipts is cryptographically self-consistent
/// and terminates at `expected_head`.
pub fn verify_settlement_receipt_chain(
    receipts: &[BridgeSettlementReceipt],
    expected_head: &str,
) -> bool {
    if receipts.is_empty() {
        return expected_head.is_empty() || expected_head == GENESIS_SETTLEMENT_HASH;
    }
    for (idx, rec) in receipts.iter().enumerate() {
        if compute_settlement_receipt_hash(rec) != rec.receipt_hash {
            return false;
        }
        if idx > 0 {
            let prev = &receipts[idx - 1];
            if rec.seq != prev.seq.saturating_add(1) || rec.prev_hash != prev.receipt_hash {
                return false;
            }
        }
    }
    receipts
        .last()
        .is_some_and(|last| last.receipt_hash == expected_head)
}

/// Strict anti-truncation & genesis-anchored chain verifier:
/// - Rejects wiped/empty receipt windows when `next_receipt_seq > 0`
/// - Rejects tail sequence gaps (`last.seq != next_receipt_seq`)
/// - Enforces genesis anchor (`first.seq == 1 && first.prev_hash == GENESIS_SETTLEMENT_HASH`)
///   whenever the log has not yet rotated past `MAX_BRIDGE_SETTLEMENT_RECEIPTS`.
pub fn verify_settlement_chain_strict(
    receipts: &[BridgeSettlementReceipt],
    expected_head: &str,
    next_receipt_seq: u64,
) -> bool {
    if next_receipt_seq == 0 {
        return receipts.is_empty()
            && (expected_head.is_empty() || expected_head == GENESIS_SETTLEMENT_HASH);
    }
    if receipts.is_empty() {
        return false;
    }
    if !verify_settlement_receipt_chain(receipts, expected_head) {
        return false;
    }
    let Some(first) = receipts.first() else { return false; };
    let Some(last) = receipts.last() else { return false; };
    if last.seq != next_receipt_seq {
        return false;
    }
    if next_receipt_seq <= MAX_BRIDGE_SETTLEMENT_RECEIPTS as u64
        && (first.seq != 1 || first.prev_hash != GENESIS_SETTLEMENT_HASH) {
            return false;
        }
    true
}

/// Computes a deterministic SHA-256 manifest digest over sorted `(artifact_path -> sha256)` pairs.
pub fn compute_artifact_manifest_hash(artifacts: &BTreeMap<String, String>) -> String {
    let mut buf = String::from("manifest:v1");
    for (path, hash) in artifacts {
        buf.push('\n');
        buf.push_str(path);
        buf.push('=');
        buf.push_str(hash);
    }
    sha256_hex(buf.as_bytes())
}
