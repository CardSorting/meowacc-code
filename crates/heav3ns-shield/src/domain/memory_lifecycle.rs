// [LAYER: DOMAIN]
//! EO-001 Phase Five — Non-Destructive Memory Lifecycle, Retention/Authority Separation,
//! and Reversible Quarantine & Schema Recovery (0% I/O, 3 structs).
//!
//! Enforces EO-001 Article 5 & Phase Five:
//! - Full lifecycle coverage: Created, Verified, Promoted, Retained, Invalidated,
//!   Superseded, Archived, Quarantined, Recovered.
//! - Permanent retention (`RetentionClass::IndefiniteArchival`) is strictly orthogonal to
//!   active decision influence (`DecisionAuthority::HistoricalReferenceOnly`).
//! - Zero automatic destructive deletion: suspect records move into reversible quarantine
//!   preserving byte-exact pre-quarantine payloads and BLAKE3 digests for full restoration.
//! - Additive `#[serde(default)]` compatibility helpers for existing `HEAV3NS-MICRO` JSON stores.

use crate::domain::state_integrity::{ContentOriginKind, EpistemicState};
use crate::plumbing::hashing::blake3_hex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemoryLifecycleStage {
    #[default]
    Created,
    Verified,
    Promoted,
    Retained,
    Invalidated,
    Superseded,
    Archived,
    Quarantined,
    Recovered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RetentionClass {
    #[default]
    EphemeralTtl,
    MissionScoped,
    IndefiniteArchival,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DecisionAuthority {
    ActiveAuthoritative,
    #[default]
    AdvisoryOnly,
    HistoricalReferenceOnly,
    QuarantinedExcluded,
}

impl DecisionAuthority {
    pub fn may_influence_active_decisions(self) -> bool {
        matches!(self, Self::ActiveAuthoritative | Self::AdvisoryOnly)
    }
}

/// Struct 1: Persistent memory record separating retention longevity from decision authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryLifecycleRecord {
    pub record_id: String,
    pub scope_id: String,
    pub author_id: String,
    pub origin_kind: ContentOriginKind,
    pub epistemic_state: EpistemicState,
    pub stage: MemoryLifecycleStage,
    pub retention: RetentionClass,
    pub authority: DecisionAuthority,
    pub payload: String,
    pub payload_blake3: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

/// Struct 2: Reversible quarantine receipt preserving exact pre-quarantine state for 100% lossless
/// recovery (EO-001 Article 5: no automatic destructive deletion).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuarantineRecoveryTicket {
    pub ticket_id: String,
    pub record_id: String,
    pub actor_id: String,
    pub reason: String,
    pub quarantined_at_ms: u64,
    pub prior_stage: MemoryLifecycleStage,
    pub prior_epistemic_state: EpistemicState,
    pub prior_authority: DecisionAuthority,
    pub payload_blake3: String,
    #[serde(default)]
    pub recovered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovered_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovered_at_ms: Option<u64>,
}

/// Struct 3: Non-destructive lifecycle ledger supporting full auditability and byte-exact recovery.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryLifecycleLedger {
    #[serde(default)]
    pub records: BTreeMap<String, MemoryLifecycleRecord>,
    #[serde(default)]
    pub quarantine_tickets: BTreeMap<String, QuarantineRecoveryTicket>,
}

impl MemoryLifecycleLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new memory record. Agent-authored records default to `AdvisoryOnly` (never
    /// immediately `ActiveAuthoritative`); human instructions retain `ActiveAuthoritative`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_record(
        &mut self,
        record_id: impl Into<String>,
        scope_id: impl Into<String>,
        author_id: impl Into<String>,
        origin_kind: ContentOriginKind,
        payload: impl Into<String>,
        retention: RetentionClass,
        now_ms: u64,
        expires_at_ms: Option<u64>,
    ) -> MemoryLifecycleRecord {
        let id = record_id.into();
        let body = payload.into();
        let digest = blake3_hex(body.as_bytes());
        let (epistemic_state, authority) = match origin_kind {
            ContentOriginKind::UserInstruction | ContentOriginKind::ProjectRequirement => (
                EpistemicState::Observed,
                DecisionAuthority::ActiveAuthoritative,
            ),
            ContentOriginKind::HistoricalSummary => (
                EpistemicState::Reported,
                DecisionAuthority::HistoricalReferenceOnly,
            ),
            ContentOriginKind::AgentObservation => {
                (EpistemicState::Provisional, DecisionAuthority::AdvisoryOnly)
            }
            ContentOriginKind::SpeculativeRecommendation => {
                (EpistemicState::Inferred, DecisionAuthority::AdvisoryOnly)
            }
        };
        let rec = MemoryLifecycleRecord {
            record_id: id.clone(),
            scope_id: scope_id.into(),
            author_id: author_id.into(),
            origin_kind,
            epistemic_state,
            stage: MemoryLifecycleStage::Created,
            retention,
            authority,
            payload: body,
            payload_blake3: digest,
            superseded_by: None,
            expires_at_ms,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        };
        self.records.insert(id, rec.clone());
        rec
    }

    /// Independently verifies and promotes a record to `ActiveAuthoritative`.
    pub fn verify_and_promote(
        &mut self,
        record_id: &str,
        verifier_id: &str,
        now_ms: u64,
    ) -> Result<MemoryLifecycleRecord, String> {
        let rec = self
            .records
            .get_mut(record_id)
            .ok_or_else(|| format!("MEMORY_RECORD_NOT_FOUND: '{record_id}'"))?;
        if verifier_id.trim().is_empty() || verifier_id.eq_ignore_ascii_case(&rec.author_id) {
            return Err("SELF_PROMOTION_BLOCKED: Promotion requires an independent verifier.".into());
        }
        if rec.stage == MemoryLifecycleStage::Quarantined {
            return Err("QUARANTINED_RECORD: Recover record before verification/promotion.".into());
        }
        rec.epistemic_state = EpistemicState::Verified;
        rec.stage = MemoryLifecycleStage::Promoted;
        rec.authority = DecisionAuthority::ActiveAuthoritative;
        rec.updated_at_ms = now_ms;
        Ok(rec.clone())
    }

    /// Supersedes an older record with a newer canonical ID while preserving the old record intact.
    pub fn supersede(
        &mut self,
        old_record_id: &str,
        new_record_id: &str,
        now_ms: u64,
    ) -> Result<MemoryLifecycleRecord, String> {
        let rec = self
            .records
            .get_mut(old_record_id)
            .ok_or_else(|| format!("MEMORY_RECORD_NOT_FOUND: '{old_record_id}'"))?;
        rec.stage = MemoryLifecycleStage::Superseded;
        rec.authority = DecisionAuthority::HistoricalReferenceOnly;
        rec.superseded_by = Some(new_record_id.to_string());
        rec.updated_at_ms = now_ms;
        Ok(rec.clone())
    }

    /// Archives a record for indefinite historical preservation WITHOUT continuing active authority.
    pub fn archive_preserving_history(
        &mut self,
        record_id: &str,
        now_ms: u64,
    ) -> Result<MemoryLifecycleRecord, String> {
        let rec = self
            .records
            .get_mut(record_id)
            .ok_or_else(|| format!("MEMORY_RECORD_NOT_FOUND: '{record_id}'"))?;
        rec.stage = MemoryLifecycleStage::Archived;
        rec.retention = RetentionClass::IndefiniteArchival;
        rec.authority = DecisionAuthority::HistoricalReferenceOnly;
        rec.updated_at_ms = now_ms;
        Ok(rec.clone())
    }

    /// Invalidates a stale/refuted record non-destructively (zero deletion).
    pub fn invalidate(
        &mut self,
        record_id: &str,
        now_ms: u64,
    ) -> Result<MemoryLifecycleRecord, String> {
        let rec = self
            .records
            .get_mut(record_id)
            .ok_or_else(|| format!("MEMORY_RECORD_NOT_FOUND: '{record_id}'"))?;
        rec.stage = MemoryLifecycleStage::Invalidated;
        rec.epistemic_state = EpistemicState::Expired;
        rec.authority = DecisionAuthority::HistoricalReferenceOnly;
        rec.updated_at_ms = now_ms;
        Ok(rec.clone())
    }

    /// Non-destructively isolates a suspect record into quarantine, issuing a reversible
    /// `QuarantineRecoveryTicket` that snapshots pre-quarantine stage, state, authority, and hash.
    pub fn quarantine(
        &mut self,
        record_id: &str,
        actor_id: &str,
        reason: &str,
        now_ms: u64,
    ) -> Result<QuarantineRecoveryTicket, String> {
        let rec = self
            .records
            .get_mut(record_id)
            .ok_or_else(|| format!("MEMORY_RECORD_NOT_FOUND: '{record_id}'"))?;
        let ticket = QuarantineRecoveryTicket {
            ticket_id: format!("qrt-{}-{now_ms}", &rec.payload_blake3[..8]),
            record_id: rec.record_id.clone(),
            actor_id: actor_id.to_string(),
            reason: reason.to_string(),
            quarantined_at_ms: now_ms,
            prior_stage: rec.stage,
            prior_epistemic_state: rec.epistemic_state,
            prior_authority: rec.authority,
            payload_blake3: rec.payload_blake3.clone(),
            recovered: false,
            recovered_by: None,
            recovered_at_ms: None,
        };
        rec.stage = MemoryLifecycleStage::Quarantined;
        rec.epistemic_state = EpistemicState::Quarantined;
        rec.authority = DecisionAuthority::QuarantinedExcluded;
        rec.updated_at_ms = now_ms;
        self.quarantine_tickets
            .insert(rec.record_id.clone(), ticket.clone());
        Ok(ticket)
    }

    /// Losslessly restores a quarantined record back to its exact pre-quarantine state after
    /// verifying payload BLAKE3 integrity.
    pub fn recover_from_quarantine(
        &mut self,
        record_id: &str,
        reviewer_id: &str,
        now_ms: u64,
    ) -> Result<MemoryLifecycleRecord, String> {
        let ticket = self
            .quarantine_tickets
            .get_mut(record_id)
            .ok_or_else(|| format!("QUARANTINE_TICKET_NOT_FOUND: '{record_id}'"))?;
        let rec = self
            .records
            .get_mut(record_id)
            .ok_or_else(|| format!("MEMORY_RECORD_NOT_FOUND: '{record_id}'"))?;
        let current_hash = blake3_hex(rec.payload.as_bytes());
        if current_hash != ticket.payload_blake3 {
            return Err(format!(
                "RECOVERY_INTEGRITY_MISMATCH: expected '{}' got '{current_hash}'",
                ticket.payload_blake3
            ));
        }
        rec.stage = MemoryLifecycleStage::Recovered;
        rec.epistemic_state = ticket.prior_epistemic_state;
        rec.authority = ticket.prior_authority;
        rec.updated_at_ms = now_ms;
        ticket.recovered = true;
        ticket.recovered_by = Some(reviewer_id.to_string());
        ticket.recovered_at_ms = Some(now_ms);
        Ok(rec.clone())
    }

    /// Returns only records authorized to influence current automated agent decisions.
    pub fn active_decision_records(&self) -> Vec<&MemoryLifecycleRecord> {
        self.records
            .values()
            .filter(|r| r.authority.may_influence_active_decisions())
            .collect()
    }

    /// Detects conflicting active decision records sharing the same `scope_id` and normalized
    /// prefix key (`key: value` or `key=value`) with divergent `payload_blake3` hashes.
    /// Returns `(scope_id, first_record_id, conflicting_record_id)` tuples.
    pub fn detect_active_contradictions(&self) -> Vec<(String, String, String)> {
        let mut seen: BTreeMap<(String, String), (&str, &str)> = BTreeMap::new();
        let mut conflicts = Vec::new();
        for rec in self.active_decision_records() {
            let key_part = rec
                .payload
                .split_once(':')
                .or_else(|| rec.payload.split_once('='))
                .map(|(k, _)| k.trim().to_ascii_lowercase())
                .filter(|k| k.len() >= 2 && k.len() <= 48);
            if let Some(k) = key_part {
                let composite = (rec.scope_id.clone(), k);
                if let Some(&(first_id, first_hash)) = seen.get(&composite) {
                    if first_hash != rec.payload_blake3.as_str() {
                        conflicts.push((
                            rec.scope_id.clone(),
                            first_id.to_string(),
                            rec.record_id.clone(),
                        ));
                    }
                } else {
                    seen.insert(
                        composite,
                        (rec.record_id.as_str(), rec.payload_blake3.as_str()),
                    );
                }
            }
        }
        conflicts
    }

    /// Non-destructive freshness sweep (`MEM-005`): moves expired or stale unverified agent
    /// records into reversible quarantine (`QuarantineRecoveryTicket`), NEVER deleting bytes and
    /// NEVER quarantining human-authored instructions or indefinite archival records.
    pub fn quarantine_stale_unverified_memory(
        &mut self,
        now_ms: u64,
        max_unverified_age_ms: u64,
    ) -> Vec<QuarantineRecoveryTicket> {
        let stale_ids: Vec<(String, String)> = self
            .records
            .values()
            .filter(|r| {
                r.authority.may_influence_active_decisions()
                    && !r.origin_kind.is_human_authoritative()
                    && r.retention != RetentionClass::IndefiniteArchival
            })
            .filter_map(|r| {
                if let Some(exp) = r.expires_at_ms
                    && now_ms >= exp
                {
                    return Some((
                        r.record_id.clone(),
                        format!("TTL expired at {exp}ms (now={now_ms}ms)"),
                    ));
                }
                if !r.epistemic_state.permits_automated_reliance()
                    && max_unverified_age_ms > 0
                    && now_ms.saturating_sub(r.updated_at_ms) >= max_unverified_age_ms
                {
                    return Some((
                        r.record_id.clone(),
                        format!(
                            "Unverified {} record exceeded staleness window ({max_unverified_age_ms}ms)",
                            r.epistemic_state.as_str()
                        ),
                    ));
                }
                None
            })
            .collect();

        let mut tickets = Vec::with_capacity(stale_ids.len());
        for (id, reason) in stale_ids {
            if let Ok(ticket) = self.quarantine(&id, "memory-freshness-sweep", &reason, now_ms) {
                tickets.push(ticket);
            }
        }
        tickets
    }

    /// Builds a scope-isolated, epistemically fenced context bundle ready for prompt injection:
    /// - Strictly excludes `HistoricalReferenceOnly` and `QuarantinedExcluded` records.
    /// - Preserves authoritative human instructions separately from fenced agent-advisory records.
    pub fn build_fenced_context_bundle(
        &self,
        scope_id: &str,
        ground_truth_refs: &[String],
    ) -> Option<String> {
        let mut authoritative = Vec::new();
        let mut advisory = Vec::new();
        for rec in self.active_decision_records() {
            if rec.scope_id != scope_id {
                continue;
            }
            if rec.origin_kind.is_human_authoritative()
                && rec.authority == DecisionAuthority::ActiveAuthoritative
            {
                authoritative.push(format!("- [{}] {}", rec.record_id, rec.payload));
            } else {
                advisory.push(format!(
                    "- [{} | state={} | author={}] {}",
                    rec.record_id,
                    rec.epistemic_state.as_str(),
                    rec.author_id,
                    rec.payload
                ));
            }
        }
        if authoritative.is_empty() && advisory.is_empty() {
            return None;
        }
        let mut out = String::new();
        if !authoritative.is_empty() {
            out.push_str("[AUTHORITATIVE HUMAN & PROJECT DIRECTIVES]\n");
            out.push_str(&authoritative.join("\n"));
            out.push('\n');
        }
        if !advisory.is_empty() {
            let fenced = crate::domain::runtime_invite_gate::wrap_with_epistemic_fence(
                &format!("memory_bundle:{scope_id}"),
                crate::domain::runtime_contagion::EpistemicProvenanceTier::Inferred,
                ground_truth_refs,
                &advisory.join("\n"),
            );
            out.push_str(&fenced);
        }
        Some(out)
    }
}

/// Additive, reversible forward-migration helper that enriches a legacy `HEAV3NS-MICRO` JSON
/// snapshot (e.g. `BlackboardSnapshot` or `ProjectContextBridgeSnapshot`) with optional
/// `_firebreakMeta` fields without mutating or deleting any legacy field.
pub fn attach_additive_firebreak_metadata(
    legacy_json: &str,
    default_retention: RetentionClass,
    default_authority: DecisionAuthority,
) -> Result<String, String> {
    let mut val: Value =
        serde_json::from_str(legacy_json).map_err(|e| format!("Invalid legacy JSON: {e}"))?;
    let Some(obj) = val.as_object_mut() else {
        return Err("Expected JSON object at root of state snapshot".to_string());
    };
    obj.insert(
        "_firebreakMeta".to_string(),
        serde_json::json!({
            "schemaVersion": "firebreak/v1",
            "additiveOnly": true,
            "defaultRetention": default_retention,
            "defaultAuthority": default_authority,
        }),
    );
    serde_json::to_string(&val).map_err(|e| format!("Serialize error: {e}"))
}

/// Reversibly strips additive `_firebreakMeta` fields to restore exact legacy `HEAV3NS-MICRO`
/// schema compatibility on rollback.
pub fn rollback_additive_firebreak_metadata(migrated_json: &str) -> Result<String, String> {
    let mut val: Value =
        serde_json::from_str(migrated_json).map_err(|e| format!("Invalid JSON: {e}"))?;
    let Some(obj) = val.as_object_mut() else {
        return Err("Expected JSON object at root of state snapshot".to_string());
    };
    obj.remove("_firebreakMeta");
    serde_json::to_string(&val).map_err(|e| format!("Serialize error: {e}"))
}
