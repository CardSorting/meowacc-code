// [LAYER: DOMAIN]
//! Pure domain models for tamper-evident hash-chained Work DAG Coordinator audit history
//! (Temporal/Restate-style event history, `<= 3` structs, 0% I/O).

use crate::plumbing::work_dag_math::compute_work_audit_chain_hash;
use serde::{Deserialize, Serialize};

pub const MAX_WORK_AUDIT_EVENTS: usize = 512;
pub const WORK_AUDIT_GENESIS_HASH: &str = "genesis:heav3ns-work-v2";

/// Single hash-chained transition record in a `WorkBatch`'s audit history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkAuditEvent {
    pub seq: u64,
    pub at_ms: u64,
    pub item_id: String,
    pub action: String,
    pub generation: u64,
    pub detail: String,
    pub prev_chain_hash: String,
    pub chain_hash: String,
}

/// Result of verifying a `WorkBatch`'s tamper-evident audit hash chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkAuditVerification {
    pub healthy: bool,
    pub event_count: usize,
    pub head_chain_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discrepancy: Option<String>,
}

/// Verifies cryptographic link continuity across all retained `WorkAuditEvent` entries.
pub fn verify_work_audit_chain(
    events: &[WorkAuditEvent],
    expected_head_hash: &str,
) -> WorkAuditVerification {
    if events.is_empty() {
        let healthy = expected_head_hash.is_empty()
            || expected_head_hash == WORK_AUDIT_GENESIS_HASH;
        return WorkAuditVerification {
            healthy,
            event_count: 0,
            head_chain_hash: expected_head_hash.to_string(),
            discrepancy: (!healthy).then(|| {
                format!(
                    "Empty audit log has non-genesis head hash '{expected_head_hash}'."
                )
            }),
        };
    }
    let mut prev_hash = events[0].prev_chain_hash.clone();
    for ev in events {
        if ev.prev_chain_hash != prev_hash {
            return WorkAuditVerification {
                healthy: false,
                event_count: events.len(),
                head_chain_hash: expected_head_hash.to_string(),
                discrepancy: Some(format!(
                    "Audit chain discontinuity at seq={}: expected prev='{}', got '{}'.",
                    ev.seq, prev_hash, ev.prev_chain_hash
                )),
            };
        }
        let recomputed = compute_work_audit_chain_hash(
            &ev.prev_chain_hash,
            ev.seq,
            ev.at_ms,
            &ev.item_id,
            &ev.action,
            &ev.detail,
        );
        if recomputed != ev.chain_hash {
            return WorkAuditVerification {
                healthy: false,
                event_count: events.len(),
                head_chain_hash: expected_head_hash.to_string(),
                discrepancy: Some(format!(
                    "Audit chain digest tamper detected at seq={} (item='{}').",
                    ev.seq, ev.item_id
                )),
            };
        }
        prev_hash = ev.chain_hash.clone();
    }
    if prev_hash != expected_head_hash {
        return WorkAuditVerification {
            healthy: false,
            event_count: events.len(),
            head_chain_hash: expected_head_hash.to_string(),
            discrepancy: Some(format!(
                "Audit head hash mismatch: tail='{prev_hash}' != head='{expected_head_hash}'."
            )),
        };
    }
    WorkAuditVerification {
        healthy: true,
        event_count: events.len(),
        head_chain_hash: prev_hash,
        discrepancy: None,
    }
}
