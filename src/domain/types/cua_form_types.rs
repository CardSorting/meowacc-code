// [LAYER: DOMAIN]
//! Pure domain types for the Sovereign CUA Operation Factory, deterministic form-gap auditing,
//! and closed-loop missing-field user fallback -> Keychain Vault / Form Knowledge Pool storage.

pub use crate::plumbing::form_field_classifier::FieldSensitivity;
use serde::{Deserialize, Serialize};

/// Strongly-typed unique operation variants produced by `CuaOperationFactory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CuaOperationKind {
    Observe,
    Navigate,
    Click,
    SmartFill,
    SelectOption,
    UploadFile,
    Scroll,
    FormGapAudit,
    RequestMissingField,
    RememberFormFact,
    Batch,
    WaitFor,
    Screenshot,
    Passthrough,
}

impl CuaOperationKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Observe => "observe",
            Self::Navigate => "navigate",
            Self::Click => "click",
            Self::SmartFill => "smart_fill",
            Self::SelectOption => "select_option",
            Self::UploadFile => "upload_file",
            Self::Scroll => "scroll",
            Self::FormGapAudit => "form_gap_audit",
            Self::RequestMissingField => "request_missing_field",
            Self::RememberFormFact => "remember_form_fact",
            Self::Batch => "batch",
            Self::WaitFor => "wait_for",
            Self::Screenshot => "screenshot",
            Self::Passthrough => "passthrough",
        }
    }
}

/// Input descriptor for a single live form field discovered on screen or supplied for audit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaFormFieldInput {
    #[serde(default)]
    pub field_id: String,
    pub label: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub current_value: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub som_id: Option<u64>,
}

/// Deterministic resolution verdict for a form field audited against Vault + Knowledge Pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormFieldResolutionState {
    AlreadyFilledOnPage,
    ResolvedFromKeychainVault,
    ResolvedFromKnowledgePool,
    MissingAskUser,
}

/// Single audited field entry inside `FormGapAuditReport` (guaranteed zero plaintext for vault items).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormGapAuditEntry {
    pub field_id: String,
    pub som_id: Option<u64>,
    pub label: String,
    pub canonical_key: String,
    pub sensitivity: FieldSensitivity,
    pub required: bool,
    pub resolution: FormFieldResolutionState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault_handle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub knowledge_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_question: Option<String>,
}

/// Complete deterministic gap-analysis report before filling a form (eliminates loose guesses).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormGapAuditReport {
    pub domain: String,
    pub total_fields: usize,
    pub already_filled_count: usize,
    pub resolved_from_vault_count: usize,
    pub resolved_from_knowledge_count: usize,
    pub missing_count: usize,
    pub missing_required_count: usize,
    pub ready_to_fill_all: bool,
    pub entries: Vec<FormGapAuditEntry>,
    pub next_action: String,
}

/// Non-sensitive reusable fact stored in `FormKnowledgeStore` (strictly outside user repos).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredFormFact {
    pub canonical_key: String,
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub domain_scope: String,
    pub updated_at_ms: u64,
}

/// Live cross-process prompt published to `~/.heav3ns/live_presence/field_prompt.json` so the
/// native macOS Overlay Pill can ask the user for missing form information in 1 click.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingFieldPromptRequest {
    pub version: u32,
    pub request_id: String,
    pub pid: u32,
    pub domain: String,
    pub target_app: String,
    pub canonical_key: String,
    pub label: String,
    pub sensitivity: FieldSensitivity,
    pub storage_note: String,
    pub question: String,
    pub required: bool,
    pub scope: String,
    pub created_at_ms: u64,
    /// Authoritative deadline epoch (ms) synced with Rust's wait loop; 0 means legacy/unbounded preview.
    #[serde(default)]
    pub expires_at_ms: u64,
}

/// Ephemeral reply written atomically to `~/.heav3ns/live_presence/field_reply.json` and shredded
/// immediately after Rust ingests the value into `AgentKeychain` or `FormKnowledgeStore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingFieldPromptReply {
    pub request_id: String,
    pub provided: bool,
    pub skipped: bool,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub scope: String,
    pub replied_at_ms: u64,
}
