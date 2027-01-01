// [LAYER: DOMAIN]
//! Pure domain models for Operational Claim Dossiers & Deterministic Blind Form-Fill Planning
//! (`<= 3` structs, 0% I/O). Lets agents fill complex multi-page forms (e.g. SSA/SSI) without
//! ever seeing plaintext or getting stuck guessing field-to-handle mappings.

pub use crate::plumbing::claim_form_mapper::ClaimChecklistItem;
use serde::{Deserialize, Serialize};

pub const MAX_ENCRYPTED_DOC_BYTES: usize = 4 * 1024 * 1024;
pub const DOC_CHUNK_PLAINTEXT_BYTES: usize = 48 * 1024;

/// Visible form field descriptor scraped from a live web page (zero user secret values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FormFieldSpec {
    pub field_id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub input_type: String,
    #[serde(default)]
    pub accept: String,
    #[serde(default)]
    pub required: bool,
}

/// Deterministic, zero-plaintext execution step pairing one web-form field to one sealed handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedFormAction {
    pub field_id: String,
    pub label: String,
    pub format_kind: String,
    pub action: String, // "fill_from_keychain" | "attach_from_keychain" | "ask_user_for_missing"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    pub required: bool,
}

/// Complete blind form-fill execution plan returned by `keychain.planFormFill`.
/// Contains zero plaintext secrets and explicitly flags final legal submission gates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlindFormFillPlan {
    pub origin_url: String,
    pub canonical_host: String,
    pub is_verified_gov_origin: bool,
    pub matched_actions: Vec<PlannedFormAction>,
    pub missing_fields: Vec<PlannedFormAction>,
    pub skipped_field_ids: Vec<String>,
    pub human_submit_gates: Vec<String>,
    pub ssi_readiness_pct: u32,
    pub checklist: Vec<ClaimChecklistItem>,
    pub status: String, // "ready_to_stage" | "missing_items"
    pub zero_plaintext_exposed: bool,
}
