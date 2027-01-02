// [LAYER: DOMAIN]
//! Pure domain contracts and cryptographic finality primitives for the Unified Computer-Use
//! Session-Context Bridge: anti-duplicate/triple-work claims, keyed knowledge reconciliation,
//! fenced settlement receipts, and SHA-256 session finality seals (`0%` I/O, `<= 3` structs).

use crate::domain::types::cua_lease_types::CuaOwnershipVerdict;
use crate::plumbing::titan_firewall::sha256_hex;
use serde::{Deserialize, Serialize};

pub const MAX_CUA_SCOPES: usize = 64;
pub const MAX_CUA_CLAIMS_PER_SCOPE: usize = 96;
pub const MAX_CUA_FACTS_PER_SCOPE: usize = 96;
pub const MAX_CUA_RECEIPTS_PER_SCOPE: usize = 128;
pub const STALE_CUA_CLAIM_MS: u64 = 120_000;
pub const CUA_GENESIS_RECEIPT_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// Monotonic settlement finality tier for a Computer-Use action claim.
/// Only verified tiers (`DeltaObserved`, `PredicateVerified`, `Finalized`) block duplicate work;
/// `Provisional`, `ExternalDrift`, `Aborted`, and `Superseded` NEVER suppress legitimate retries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CuaActionFinality {
    #[default]
    Provisional,
    DeltaObserved,
    PredicateVerified,
    Finalized,
    Superseded,
    ExternalDrift,
    UnknownAmbiguous,
    Aborted,
}

impl CuaActionFinality {
    #[inline]
    pub const fn blocks_duplicate_work(self) -> bool {
        matches!(
            self,
            Self::DeltaObserved | Self::PredicateVerified | Self::Finalized
        )
    }

    #[inline]
    pub const fn requires_reconciliation_before_retry(self) -> bool {
        matches!(self, Self::UnknownAmbiguous)
    }

    #[inline]
    pub const fn is_promotable_to_finalized(self) -> bool {
        matches!(self, Self::DeltaObserved | Self::PredicateVerified)
    }

    /// Strict monotonic finality state machine preventing silent regressions (e.g. downgrading
    /// `PredicateVerified -> DeltaObserved` or `DeltaObserved -> Aborted`) on late settlements.
    #[inline]
    pub const fn can_transition_to(self, next: Self) -> bool {
        match self {
            Self::Provisional => matches!(
                next,
                Self::DeltaObserved
                    | Self::PredicateVerified
                    | Self::Aborted
                    | Self::UnknownAmbiguous
                    | Self::ExternalDrift
                    | Self::Superseded
            ),
            Self::UnknownAmbiguous => matches!(
                next,
                Self::DeltaObserved
                    | Self::PredicateVerified
                    | Self::Aborted
                    | Self::ExternalDrift
                    | Self::Superseded
            ),
            Self::DeltaObserved => {
                matches!(next, Self::PredicateVerified | Self::Finalized | Self::ExternalDrift)
            }
            Self::PredicateVerified => matches!(next, Self::Finalized | Self::ExternalDrift),
            Self::Finalized => matches!(next, Self::ExternalDrift),
            Self::Aborted | Self::ExternalDrift | Self::Superseded => false,
        }
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Provisional => "provisional",
            Self::DeltaObserved => "delta_observed",
            Self::PredicateVerified => "predicate_verified",
            Self::Finalized => "finalized",
            Self::Superseded => "superseded",
            Self::ExternalDrift => "external_drift",
            Self::UnknownAmbiguous => "unknown_ambiguous",
            Self::Aborted => "aborted",
        }
    }
}

/// Lifecycle state of a canonical reconciled desktop knowledge fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CuaKnowledgeStatus {
    #[default]
    Active,
    Superseded,
    Stale,
    UserOverridden,
}

/// Kind of hash-chained settlement transition emitted by `CuaSessionBridge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CuaSettlementKind {
    #[default]
    Claimed,
    Settled,
    DedupShortCircuited,
    Aborted,
    AmbiguousRecorded,
    HumanOverrideDrift,
    Reconciled,
    SessionFinalized,
    LeaseAcquired,
    LeaseHandoff,
    LeaseRevoked,
    SessionTerminated,
}

/// Deterministic admission verdict preventing duplicate, ambiguous-replay, or unauthorized GUI mutations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "disposition", content = "claim", rename_all = "snake_case")]
pub enum CuaClaimDisposition {
    Claimed(CuaActionClaim),
    AlreadyInProgress(CuaActionClaim),
    AlreadySettled(CuaActionClaim),
    AmbiguousNeedsReconciliation(CuaActionClaim),
    OwnershipRejected(CuaOwnershipVerdict),
}

/// Struct 1: One fenced, deduplicated Computer-Use mutating action claim inside a tenant scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaActionClaim {
    pub claim_id: String,
    pub scope_key: String,
    pub owner_bot_id: String,
    pub action_signature: String,
    pub action_name: String,
    pub app_name: String,
    pub window_id: String,
    pub target_key: String,
    pub ui_tree_revision: u64,
    pub fencing_epoch: u64,
    pub finality: CuaActionFinality,
    pub in_progress: bool,
    pub delta_count: usize,
    pub summary: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub payload_digest: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub post_action_signature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_hash: Option<String>,
    #[serde(default)]
    pub settled_epoch: u64,
    pub claimed_at_ms: u64,
    pub updated_at_ms: u64,
}

/// Struct 2: One versioned, conflict-reconciled desktop knowledge fact.
/// Updating the same `fact_key` deterministically transitions older revisions to `Superseded`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaReconciledFact {
    pub fact_key: String,
    pub revision: u64,
    pub status: CuaKnowledgeStatus,
    pub value: String,
    pub value_hash: String,
    pub source_bot_id: String,
    pub app_name: String,
    pub ui_tree_revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by_revision: Option<u64>,
    #[serde(default)]
    pub epoch: u64,
    pub updated_at_ms: u64,
}

/// Struct 3: One SHA-256 hash-chained settlement receipt providing tamper-evident provenance
/// across CUA claims, settlements, dedup short-circuits, aborts, human overrides, and finality seals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaSettlementReceipt {
    pub seq: u64,
    pub kind: CuaSettlementKind,
    pub scope_key: String,
    pub claim_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_claim_id: Option<String>,
    pub bot_id: String,
    pub fencing_epoch: u64,
    pub ui_tree_revision: u64,
    pub finality: CuaActionFinality,
    pub summary: String,
    pub prev_hash: String,
    pub receipt_hash: String,
    pub timestamp_ms: u64,
}

/// Canonicalizes a CUA knowledge key (`"Window: Safari / Login"` -> `"window:safari/login"`).
pub fn normalize_cua_fact_key(raw: &str) -> String {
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

/// Computes the short canonical SHA-256 digest of an optional CUA text payload.
pub fn compute_cua_payload_digest(payload_text: Option<&str>) -> String {
    payload_text
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| sha256_hex(s.as_bytes())[..16].to_string())
        .unwrap_or_default()
}

/// Computes a deterministic SHA-256 signature from a precomputed `payload_digest` at a specific
/// UI revision (used for both pre-action admission and post-action settlement binding).
pub fn normalize_cua_action_signature_with_digest(
    app_name: &str,
    window_id: &str,
    action_name: &str,
    target_key: &str,
    payload_digest: &str,
    ui_tree_revision: u64,
) -> String {
    let canonical = format!(
        "cua:v1|app={}|win={}|act={}|tgt={}|pay={}|rev={}",
        app_name.trim().to_ascii_lowercase(),
        window_id.trim().to_ascii_lowercase(),
        action_name.trim().to_ascii_lowercase(),
        target_key.trim().to_ascii_lowercase(),
        payload_digest,
        ui_tree_revision,
    );
    sha256_hex(canonical.as_bytes())[..24].to_string()
}

/// Computes a deterministic SHA-256 signature for a mutating desktop action at a specific UI revision
/// so duplicate/triple calls against the same unchanged desktop state deduplicate reliably.
pub fn normalize_cua_action_signature(
    app_name: &str,
    window_id: &str,
    action_name: &str,
    target_key: &str,
    payload_text: Option<&str>,
    ui_tree_revision: u64,
) -> String {
    let payload_digest = compute_cua_payload_digest(payload_text);
    normalize_cua_action_signature_with_digest(
        app_name,
        window_id,
        action_name,
        target_key,
        &payload_digest,
        ui_tree_revision,
    )
}

/// Computes the deterministic SHA-256 hash of a `CuaSettlementReceipt` chained to `prev_hash`.
pub fn compute_cua_receipt_hash(rec: &CuaSettlementReceipt) -> String {
    let payload = format!(
        "cua-rcpt:v1|seq={}|kind={:?}|scope={}|claim={}|canon={}|bot={}|fence={}|rev={}|fin={}|sum={}|ts={}|prev={}",
        rec.seq,
        rec.kind,
        rec.scope_key,
        rec.claim_id,
        rec.canonical_claim_id.as_deref().unwrap_or(""),
        rec.bot_id,
        rec.fencing_epoch,
        rec.ui_tree_revision,
        rec.finality.as_str(),
        rec.summary,
        rec.timestamp_ms,
        rec.prev_hash,
    );
    sha256_hex(payload.as_bytes())
}

/// Strict anti-tamper & anti-truncation verifier for a CUA settlement receipt chain.
pub fn verify_cua_settlement_chain_strict(
    receipts: &[CuaSettlementReceipt],
    expected_head: &str,
    next_receipt_seq: u64,
) -> bool {
    if next_receipt_seq == 0 {
        return receipts.is_empty()
            && (expected_head.is_empty() || expected_head == CUA_GENESIS_RECEIPT_HASH);
    }
    if receipts.is_empty() {
        return false;
    }
    for (idx, rec) in receipts.iter().enumerate() {
        if compute_cua_receipt_hash(rec) != rec.receipt_hash {
            return false;
        }
        if idx > 0 {
            let prev = &receipts[idx - 1];
            if rec.seq != prev.seq.saturating_add(1) || rec.prev_hash != prev.receipt_hash {
                return false;
            }
        }
    }
    let Some(first) = receipts.first() else {
        return false;
    };
    let Some(last) = receipts.last() else {
        return false;
    };
    if last.seq != next_receipt_seq || last.receipt_hash != expected_head {
        return false;
    }
    if next_receipt_seq <= MAX_CUA_RECEIPTS_PER_SCOPE as u64
        && (first.seq != 1 || first.prev_hash != CUA_GENESIS_RECEIPT_HASH)
    {
        return false;
    }
    true
}

/// Computes a deterministic SHA-256 manifest digest across all Active & UserOverridden CUA facts
/// so post-finalization fact tampering invalidates the finality seal.
pub fn compute_cua_fact_manifest_hash(facts: &[CuaReconciledFact]) -> String {
    let mut active_pairs: Vec<String> = facts
        .iter()
        .filter(|f| {
            matches!(
                f.status,
                CuaKnowledgeStatus::Active | CuaKnowledgeStatus::UserOverridden
            )
        })
        .map(|f| format!("{}#r{}={:?}:{}", f.fact_key, f.revision, f.status, f.value_hash))
        .collect();
    active_pairs.sort();
    sha256_hex(format!("cua-facts:v1|{}", active_pairs.join("|")).as_bytes())
}

/// Computes a deterministic SHA-256 session finality seal across settled claims, chain head,
/// and active reconciled knowledge fact manifest.
pub fn compute_cua_finality_seal(
    scope_key: &str,
    chain_head: &str,
    settled_claim_ids: &[String],
    summary: &str,
) -> String {
    compute_cua_finality_seal_with_facts(scope_key, chain_head, settled_claim_ids, "", summary)
}

/// Computes a tamper-evident SHA-256 finality seal binding claims + chain head + active fact manifest.
pub fn compute_cua_finality_seal_with_facts(
    scope_key: &str,
    chain_head: &str,
    settled_claim_ids: &[String],
    fact_manifest_hash: &str,
    summary: &str,
) -> String {
    let mut ids = settled_claim_ids.to_vec();
    ids.sort();
    let payload = if fact_manifest_hash.is_empty() {
        format!(
            "cua-seal:v1|scope={scope_key}|head={chain_head}|claims={}|sum={}",
            ids.join(","),
            summary.trim()
        )
    } else {
        format!(
            "cua-seal:v2|scope={scope_key}|head={chain_head}|claims={}|facts={fact_manifest_hash}|sum={}",
            ids.join(","),
            summary.trim()
        )
    };
    sha256_hex(payload.as_bytes())
}

/// Formats a bounded, KV-cache-safe CUA session context delta from scope ledger state.
/// When `last_seen_epoch > 0`, emits strictly incremental facts (`f.epoch > last_seen_epoch`)
/// so warm multi-turn sessions never suffer duplicate fact leakage on every epoch bump.
#[allow(clippy::too_many_arguments)]
pub fn format_cua_scope_delta(
    scope_key: &str,
    epoch: u64,
    last_seen_epoch: u64,
    dedup_hits_saved: u64,
    claims: &[CuaActionClaim],
    facts: &[CuaReconciledFact],
    finality_seal_hash: Option<&str>,
    bot_id: &str,
    max_chars: usize,
) -> String {
    let mut lines = vec![format!(
        "[CUA SESSION BRIDGE · scope={scope_key} · epoch={epoch} · dedupSaved={dedup_hits_saved}]"
    )];
    let peer_active: Vec<String> = claims
        .iter()
        .rev()
        .filter(|c| c.in_progress && c.owner_bot_id != bot_id)
        .take(3)
        .map(|c| format!("{}@{}({})", c.action_name, c.target_key, c.owner_bot_id))
        .collect();
    if !peer_active.is_empty() {
        lines.push(format!(
            "In-flight peer CUA claims (DO NOT DUPLICATE): {}",
            peer_active.join(", ")
        ));
    }
    let settled: Vec<String> = claims
        .iter()
        .rev()
        .filter(|c| {
            !c.in_progress
                && c.finality.blocks_duplicate_work()
                && (last_seen_epoch == 0 || c.settled_epoch == 0 || c.settled_epoch > last_seen_epoch)
        })
        .take(4)
        .map(|c| {
            format!(
                "{}:{}@{}[rev={},{}]",
                c.action_name,
                c.target_key,
                c.app_name,
                c.ui_tree_revision,
                c.finality.as_str()
            )
        })
        .collect();
    if !settled.is_empty() {
        lines.push(format!("Settled CUA actions: {}", settled.join("; ")));
    }
    let active_facts: Vec<String> = facts
        .iter()
        .rev()
        .filter(|f| {
            matches!(
                f.status,
                CuaKnowledgeStatus::Active | CuaKnowledgeStatus::UserOverridden
            ) && (last_seen_epoch == 0 || f.epoch == 0 || f.epoch > last_seen_epoch)
        })
        .take(4)
        .map(|f| {
            let short_v: String = f.value.trim().chars().take(90).collect();
            format!("{}(r{}, {:?})={short_v}", f.fact_key, f.revision, f.status)
        })
        .collect();
    if !active_facts.is_empty() {
        lines.push(format!("Reconciled desktop facts: {}", active_facts.join(" | ")));
    }
    if let Some(seal) = finality_seal_hash {
        if last_seen_epoch == 0 || epoch > last_seen_epoch {
            lines.push(format!("Finality seal: {}", &seal[..seal.len().min(16)]));
        }
    }
    if lines.len() <= 1 {
        return String::new();
    }
    lines.join("\n").chars().take(max_chars.max(200)).collect()
}
