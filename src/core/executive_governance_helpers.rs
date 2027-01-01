// [LAYER: CORE]
//! Pure leaf helpers shared across `executive_governance*` modules (one-way DAG — zero `SPI-201` cycles).

use crate::domain::types::executive_registry_types::{
    ExecutiveDirectiveSnapshot, GENESIS_CHAIN_HASH,
};
use crate::domain::types::executive_types::ExecutiveCriterion;
use crate::plumbing::executive_governance::{compute_ledger_chain_hash, find_duplicate_ids};

/// Fast fail-closed integrity check for the hash-chained audit ledger (used on startup to refuse
/// appending valid hashes on top of an already-tampered chain — zero `SPI-201` cycles).
pub(crate) fn snapshot_chain_healthy(st: &ExecutiveDirectiveSnapshot) -> bool {
    let Some(first) = st.events.first() else {
        return st.ledger_chain_hash == GENESIS_CHAIN_HASH;
    };
    if first.seq == 1 && first.prev_chain_hash != GENESIS_CHAIN_HASH {
        return false;
    }
    let mut prev = first.prev_chain_hash.as_str();
    let mut expected_seq = first.seq;
    for ev in &st.events {
        if ev.seq != expected_seq || ev.prev_chain_hash != prev {
            return false;
        }
        let expected = compute_ledger_chain_hash(
            &ev.prev_chain_hash,
            ev.seq,
            &ev.actor_bot_id,
            &ev.action,
            &ev.entity_id,
            ev.version,
            &ev.content_digest,
        );
        if ev.chain_hash != expected {
            return false;
        }
        prev = ev.chain_hash.as_str();
        expected_seq = expected_seq.saturating_add(1);
    }
    st.events
        .last()
        .is_some_and(|l| l.chain_hash == st.ledger_chain_hash)
}

/// Normalizes empty IDs (`AC-{i+1}`), rejects blank statements, empty lists, and duplicate IDs.
pub(crate) fn normalize_and_validate_criteria(
    raw: Vec<ExecutiveCriterion>,
    empty_err_code: &str,
) -> Result<Vec<ExecutiveCriterion>, String> {
    if raw.is_empty() {
        return Err(format!(
            "{empty_err_code}: Must define at least one acceptance criterion."
        ));
    }
    let mut out = Vec::with_capacity(raw.len());
    for (i, mut c) in raw.into_iter().enumerate() {
        if c.statement.trim().is_empty() {
            return Err(format!(
                "EXEC_EMPTY_CRITERION_STATEMENT: Criterion #{} has a blank statement.",
                i + 1
            ));
        }
        if c.id.trim().is_empty() {
            c.id = format!("AC-{}", i + 1);
        }
        out.push(c);
    }
    let refs: Vec<&str> = out.iter().map(|c| c.id.as_str()).collect();
    let dups = find_duplicate_ids(&refs);
    if !dups.is_empty() {
        return Err(format!(
            "EXEC_DUPLICATE_CRITERION_ID: Duplicate criterion IDs {dups:?}."
        ));
    }
    Ok(out)
}

/// Evicts oldest non-live records when exceeding `cap`, NEVER deleting active/standing entries.
pub(crate) fn prune_non_live<T, F>(items: &mut Vec<T>, cap: usize, is_protected: F)
where
    F: Fn(&T) -> bool,
{
    if items.len() <= cap {
        return;
    }
    let mut excess = items.len() - cap;
    let mut idx = 0;
    while excess > 0 && idx < items.len() {
        if !is_protected(&items[idx]) {
            items.remove(idx);
            excess -= 1;
        } else {
            idx += 1;
        }
    }
}
