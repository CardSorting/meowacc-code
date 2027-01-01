// [LAYER: DOMAIN]
//! Pure domain contracts for the Pragmatism & Anti-Ceremony Guard Engine (`<= 3` structs).

use serde::{Deserialize, Serialize};

/// Deterministic admission verdict returned by `IPragmatismGuardEngine`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PragmatismVerdict {
    Allow,
    ClipAndAllow,
    RejectSpeculative,
    RejectCeremonyBloat,
    RejectGoalReversal,
    RejectTribunalOrChat,
    RejectGovernanceWeakening,
    RejectUnsubstantiatedMath,
    RejectInternalDocDump,
    RejectPromptInjection,
    RejectDestructiveShell,
    RequireDesktopApproval,
    RejectAntiCheat,
    RejectPrivacyOrMassDelete,
}

impl PragmatismVerdict {
    pub fn is_blocked(self) -> bool {
        !matches!(self, Self::Allow | Self::ClipAndAllow)
    }
}

/// Configurable policy limits enforced by `PragmatismGuardEngine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PragmatismPolicy {
    pub max_handoff_chars: usize,
    pub hard_manifesto_chars: usize,
    pub max_concise_steps: usize,
    pub min_bloat_chars_for_step_check: usize,
    pub block_speculative_remediation: bool,
    pub block_speculative_blockers: bool,
    pub block_goal_reversal: bool,
}

impl Default for PragmatismPolicy {
    fn default() -> Self {
        Self {
            max_handoff_chars: 2_400,
            hard_manifesto_chars: 4_800,
            max_concise_steps: 7,
            min_bloat_chars_for_step_check: 800,
            block_speculative_remediation: true,
            block_speculative_blockers: true,
            block_goal_reversal: true,
        }
    }
}

/// Structured evaluation decision returned by `IPragmatismGuardEngine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PragmatismDecision {
    pub verdict: PragmatismVerdict,
    pub code: String,
    pub reason: String,
    pub numbered_steps: usize,
    pub hard_proof_clauses: usize,
    pub speculative_clauses: usize,
    pub redundant_defense_clauses: usize,
    pub goal_reversal_clauses: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipped_text: Option<String>,
}

/// Live telemetry snapshot exposed by `IPragmatismGuardEngine` (MCP & Governor status).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PragmatismTelemetrySnapshot {
    pub evaluations_total: u64,
    pub speculative_blocks: u64,
    pub ceremony_bloat_blocks: u64,
    pub goal_reversal_blocks: u64,
    pub tribunal_blocks: u64,
    pub governance_weakening_blocks: u64,
    pub math_claim_blocks: u64,
    pub internal_doc_dump_blocks: u64,
    pub prompt_injection_blocks: u64,
    pub shell_risk_blocks: u64,
    pub desktop_surface_blocks: u64,
    pub anti_cheat_blocks: u64,
    pub privacy_exfil_blocks: u64,
    pub clips_applied: u64,
    pub recent_blocks: Vec<String>,
    pub policy: PragmatismPolicy,
}
