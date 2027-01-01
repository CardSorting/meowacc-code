// [LAYER: DOMAIN]
//! Pure domain models for the Phased, Trauma-Informed, Touchless SSI Claim Workflow
//! (`<= 3` structs, 0% I/O). Enforces durable resume checkpoints, zero-repetition memory,
//! single-question gentle pacing, and representative/caregiver helper separation.

pub use crate::plumbing::claim_phase_rules::ClaimPhase;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Role operating the current claim session. Regardless of role, the AI agent sees ONLY
/// blind shape metadata and final legal filing ALWAYS pauses for human review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HelperRole {
    #[default]
    SelfApplicant,
    TrustedCaregiver,
    LegalAidAdvocate,
}

impl HelperRole {
    pub fn from_slug(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "caregiver" | "trusted_caregiver" | "family" | "helper" => Self::TrustedCaregiver,
            "advocate" | "legal_aid" | "legal_aid_advocate" | "social_worker" | "representative" => {
                Self::LegalAidAdvocate
            }
            _ => Self::SelfApplicant,
        }
    }
}

/// At most ONE calm, plain-English prompt presented when automation genuinely needs input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GentlePromptCard {
    pub field_kind: String,
    pub phase: ClaimPhase,
    pub question: String,
    pub why_needed: String,
    pub skip_label: String,
    pub is_sensitive_medical: bool,
    pub never_echo_value: bool,
}

/// Durable encrypted checkpoint state of an in-progress touchless claim application.
/// Saved inside `.heav3ns/keychain/env_backups/claim-<id>.json` so tired/overwhelmed users can
/// pause anytime and resume seamlessly with ZERO repeated questions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchlessClaimState {
    pub claim_id: String,
    pub portal_url: String,
    pub current_phase: ClaimPhase,
    pub helper_role: HelperRole,
    pub calm_mode: bool,
    /// Locked trauma-informed default: agents never echo, paraphrase, or re-ask medical history.
    pub suppress_traumatic_details: bool,
    pub completed_phases: BTreeSet<String>,
    pub answered_kinds: BTreeSet<String>,
    pub deferred_kinds: BTreeSet<String>,
    pub staged_field_ids: BTreeSet<String>,
    pub swept_doc_handles: BTreeSet<String>,
    pub repeat_questions_prevented: u64,
    pub updated_at_ms: u64,
}

/// Live calm projection returned by `keychain.claim*` RPCs (ZERO plaintext, ZERO trauma echo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchlessPhaseReport {
    pub state: TouchlessClaimState,
    pub phase_title: String,
    pub ssi_readiness_pct: u32,
    pub documents_attached_count: usize,
    pub medical_history_shielded_by_docs: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_gentle_prompt: Option<GentlePromptCard>,
    pub ready_for_human_submit: bool,
    pub zero_trauma_echo_guarantee: bool,
    pub zero_plaintext_exposed: bool,
    pub calm_status_message: String,
}
