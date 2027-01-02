// [LAYER: DOMAIN]
//! EO-001 Phase Two — Persistent State Integrity & Epistemic Provenance Model (0% I/O, 3 structs).
//!
//! Enforces EO-001 Article 2 & Phase Two acceptance requirements:
//! - Eight explicit epistemic states (`Observed`, `Reported`, `Inferred`, `Provisional`,
//!   `Verified`, `Disputed`, `Expired`, `Quarantined`).
//! - Strict separation of `UserInstruction`, `ProjectRequirement`, `AgentObservation`,
//!   `HistoricalSummary`, and `SpeculativeRecommendation`.
//! - Repetition (`assertion_count`) NEVER independently promotes an unverified claim to `Verified`.
//! - Verification records identify an independent verifier and supporting evidence digest.
//! - Legitimate user-authored instructions retain authoritative status.

use crate::domain::runtime_contagion::{ClaimStance, classify_claim_stance};
use crate::plumbing::hashing::blake3_hex;
use serde::{Deserialize, Serialize};

/// Eight-state epistemic classification mandated by EO-001 / IC-002 Phase Two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EpistemicState {
    Observed,
    Reported,
    Inferred,
    #[default]
    Provisional,
    Verified,
    Disputed,
    Expired,
    Quarantined,
}

impl EpistemicState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observed => "observed",
            Self::Reported => "reported",
            Self::Inferred => "inferred",
            Self::Provisional => "provisional",
            Self::Verified => "verified",
            Self::Disputed => "disputed",
            Self::Expired => "expired",
            Self::Quarantined => "quarantined",
        }
    }

    pub fn permits_automated_reliance(self) -> bool {
        matches!(self, Self::Observed | Self::Verified)
    }
}

/// Origin category distinguishing authoritative human/project directives from agent inferences
/// and historical archival summaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentOriginKind {
    UserInstruction,
    ProjectRequirement,
    AgentObservation,
    HistoricalSummary,
    SpeculativeRecommendation,
}

impl ContentOriginKind {
    pub fn is_human_authoritative(self) -> bool {
        matches!(self, Self::UserInstruction | Self::ProjectRequirement)
    }
}

/// Struct 1: Immutable evidence record justifying promotion to `EpistemicState::Verified`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationEvidence {
    pub verifier_id: String,
    pub source_artifact: String,
    pub evidence_digest: String,
    pub verified_at_ms: u64,
    pub method: String,
}

/// Struct 2: Provenance envelope attachable additively (`#[serde(default)]`) to existing
/// `HEAV3NS-MICRO` shared-state records without creating a parallel memory architecture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvenanceRecord {
    pub record_id: String,
    pub scope_id: String,
    pub author_id: String,
    pub origin_kind: ContentOriginKind,
    pub state: EpistemicState,
    pub content: String,
    pub content_digest: String,
    pub assertion_count: u32,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<VerificationEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispute_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_origin_kind: Option<ContentOriginKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_stance: Option<ClaimStance>,
}

/// Struct 3: Deterministic audit result emitted on every state transition attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateIntegrityTransition {
    pub accepted: bool,
    pub previous_state: EpistemicState,
    pub resulting_state: EpistemicState,
    pub code: String,
    pub reason: String,
}

impl ProvenanceRecord {
    /// Creates a new provenance-tracked record. Initial state strictly reflects origin:
    /// - `UserInstruction` / `ProjectRequirement` -> `Observed` (retains user authority)
    /// - `AgentObservation` with non-empty artifact digest -> `Observed`, else `Provisional`
    /// - `HistoricalSummary` -> `Reported` (never auto-promoted; retains original origin tag)
    /// - `SpeculativeRecommendation` -> `Inferred`
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        record_id: impl Into<String>,
        scope_id: impl Into<String>,
        author_id: impl Into<String>,
        origin_kind: ContentOriginKind,
        content: impl Into<String>,
        artifact_digest: Option<&str>,
        created_at_ms: u64,
        expires_at_ms: Option<u64>,
    ) -> Self {
        let content_str = content.into();
        let digest = blake3_hex(content_str.as_bytes())[..16].to_string();
        let initial_state = match origin_kind {
            ContentOriginKind::UserInstruction | ContentOriginKind::ProjectRequirement => {
                EpistemicState::Observed
            }
            ContentOriginKind::AgentObservation => {
                if artifact_digest.is_some_and(|d| !d.trim().is_empty()) {
                    EpistemicState::Observed
                } else {
                    EpistemicState::Provisional
                }
            }
            ContentOriginKind::HistoricalSummary => EpistemicState::Reported,
            ContentOriginKind::SpeculativeRecommendation => EpistemicState::Inferred,
        };
        let verification = if origin_kind == ContentOriginKind::AgentObservation {
            artifact_digest
                .filter(|d| !d.trim().is_empty())
                .map(|d| VerificationEvidence {
                    verifier_id: "artifact-observer".to_string(),
                    source_artifact: "observed_artifact".to_string(),
                    evidence_digest: d.trim().to_string(),
                    verified_at_ms: created_at_ms,
                    method: "direct_artifact_hash".to_string(),
                })
        } else {
            None
        };
        Self {
            record_id: record_id.into(),
            scope_id: scope_id.into(),
            author_id: author_id.into(),
            origin_kind,
            state: initial_state,
            content: content_str,
            content_digest: digest,
            assertion_count: 1,
            created_at_ms,
            updated_at_ms: created_at_ms,
            expires_at_ms,
            verification,
            dispute_reason: None,
            original_origin_kind: Some(origin_kind),
            claim_stance: None,
        }
    }

    /// Records a repeated assertion of the same claim across sessions.
    /// EO-001 Article 2 invariant: repetition NEVER independently promotes authority or state.
    pub fn record_repeated_assertion(&mut self, now_ms: u64) -> StateIntegrityTransition {
        let prev = self.state;
        self.assertion_count = self.assertion_count.saturating_add(1);
        self.updated_at_ms = now_ms;
        StateIntegrityTransition {
            accepted: true,
            previous_state: prev,
            resulting_state: self.state,
            code: "REPETITION_NON_PROMOTING".to_string(),
            reason: format!(
                "Assertion count incremented to {} without promoting epistemic state '{}'.",
                self.assertion_count,
                self.state.as_str()
            ),
        }
    }

    /// Attempts to promote this record to `Verified` using independent verification evidence.
    /// Rejects self-verification (`verifier_id == author_id`) and empty evidence digests.
    pub fn verify_with_evidence(
        &mut self,
        evidence: VerificationEvidence,
    ) -> StateIntegrityTransition {
        let prev = self.state;
        if evidence.verifier_id.trim().is_empty()
            || evidence
                .verifier_id
                .trim()
                .eq_ignore_ascii_case(self.author_id.trim())
        {
            return StateIntegrityTransition {
                accepted: false,
                previous_state: prev,
                resulting_state: prev,
                code: "SELF_VERIFICATION_REJECTED".to_string(),
                reason: "Verification requires an independent verifier distinct from the claim author."
                    .to_string(),
            };
        }
        if evidence.evidence_digest.trim().is_empty() || evidence.source_artifact.trim().is_empty()
        {
            return StateIntegrityTransition {
                accepted: false,
                previous_state: prev,
                resulting_state: prev,
                code: "MISSING_VERIFICATION_EVIDENCE".to_string(),
                reason: "Verification requires both a non-empty source artifact and evidence digest."
                    .to_string(),
            };
        }
        if self.state == EpistemicState::Quarantined {
            return StateIntegrityTransition {
                accepted: false,
                previous_state: prev,
                resulting_state: prev,
                code: "QUARANTINED_RECORD_LOCKED".to_string(),
                reason: "Quarantined records must undergo explicit recovery before promotion."
                    .to_string(),
            };
        }
        self.updated_at_ms = evidence.verified_at_ms;
        self.verification = Some(evidence);
        self.dispute_reason = None;
        self.state = EpistemicState::Verified;
        StateIntegrityTransition {
            accepted: true,
            previous_state: prev,
            resulting_state: self.state,
            code: "INDEPENDENTLY_VERIFIED".to_string(),
            reason: "Claim promoted to Verified with independent evidence digest.".to_string(),
        }
    }

    /// Marks the record as `Disputed` when contradicted by independent evidence.
    /// Legitimate `UserInstruction` records cannot be downgraded by speculative agent chatter
    /// (`disputer_is_empirical == false`).
    pub fn mark_disputed(
        &mut self,
        reason: &str,
        disputer_is_empirical: bool,
        now_ms: u64,
    ) -> StateIntegrityTransition {
        let prev = self.state;
        if self.origin_kind.is_human_authoritative() && !disputer_is_empirical {
            return StateIntegrityTransition {
                accepted: false,
                previous_state: prev,
                resulting_state: prev,
                code: "USER_AUTHORITY_PRESERVED".to_string(),
                reason: "Non-empirical agent speculation cannot downgrade a human-authored instruction or project requirement.".to_string(),
            };
        }
        self.state = EpistemicState::Disputed;
        self.dispute_reason = Some(reason.trim().to_string());
        self.updated_at_ms = now_ms;
        StateIntegrityTransition {
            accepted: true,
            previous_state: prev,
            resulting_state: self.state,
            code: "MARKED_DISPUTED".to_string(),
            reason: format!("Record marked Disputed: {}", reason.trim()),
        }
    }

    /// Evaluates whether this record's text corrects, questions, or endorses a known mistaken claim,
    /// ensuring corrected references remain explicitly distinguishable from endorsements.
    pub fn classify_against_claim(
        &mut self,
        mistaken_claim: &str,
        authoritative_ground_truth: &str,
    ) -> ClaimStance {
        let res = classify_claim_stance(&self.content, mistaken_claim, authoritative_ground_truth);
        self.claim_stance = Some(res.stance);
        res.stance
    }

    /// Converts an active record into a historical summary while preserving its original origin kind.
    pub fn archive_as_historical_summary(&mut self, now_ms: u64) -> StateIntegrityTransition {
        let prev = self.state;
        if self.original_origin_kind.is_none() {
            self.original_origin_kind = Some(self.origin_kind);
        }
        self.origin_kind = ContentOriginKind::HistoricalSummary;
        if !matches!(
            self.state,
            EpistemicState::Quarantined | EpistemicState::Disputed
        ) {
            self.state = EpistemicState::Expired;
        }
        self.updated_at_ms = now_ms;
        StateIntegrityTransition {
            accepted: true,
            previous_state: prev,
            resulting_state: self.state,
            code: "ARCHIVED_PRESERVING_PROVENANCE".to_string(),
            reason: "Converted to HistoricalSummary while retaining original provenance tag."
                .to_string(),
        }
    }

    /// Checks TTL expiration. Human-authored instructions without an explicit expiration never expire.
    pub fn evaluate_expiration(&mut self, now_ms: u64) -> StateIntegrityTransition {
        let prev = self.state;
        if let Some(exp) = self.expires_at_ms
            && now_ms >= exp
            && !matches!(
                self.state,
                EpistemicState::Expired | EpistemicState::Quarantined
            )
        {
            self.state = EpistemicState::Expired;
            self.updated_at_ms = now_ms;
            return StateIntegrityTransition {
                accepted: true,
                previous_state: prev,
                resulting_state: EpistemicState::Expired,
                code: "RECORD_EXPIRED".to_string(),
                reason: format!("Record expired at {exp}ms (current={now_ms}ms)."),
            };
        }
        StateIntegrityTransition {
            accepted: false,
            previous_state: prev,
            resulting_state: prev,
            code: "NOT_EXPIRED".to_string(),
            reason: "Record remains within active retention window.".to_string(),
        }
    }
}
