// [LAYER: PLUMBING]
//! Canonical Auto-Escalation & Auth-Rejection Lexicon (`G23` + Dead-Key Sweeper).
//! Parsed with negation-window awareness so "0 auth_required errors" or "no 401 unauthorized"
//! does not trigger false user-gate escalations.

/// Escalation gate classification emitted by the escalation lexicon parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EscalationLexCategory {
    AuthRejection,
    AuthRequired,
    ApprovalGate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EscalationLexRule {
    pub category: EscalationLexCategory,
    pub tokens: &'static [&'static str],
    pub slug: &'static str,
}

pub const ESCALATION_LEX_RULES: &[EscalationLexRule] = &[
    // --- Hard HTTP / Credential Rejection (also triggers Dead-Key Sweeper quarantine) ---
    EscalationLexRule {
        category: EscalationLexCategory::AuthRejection,
        tokens: &["llm", "auth", "rejected", "unsent"],
        slug: "auth_required",
    },
    EscalationLexRule {
        category: EscalationLexCategory::AuthRejection,
        tokens: &["401", "unauthorized"],
        slug: "auth_required",
    },
    EscalationLexRule {
        category: EscalationLexCategory::AuthRejection,
        tokens: &["http", "401"],
        slug: "auth_required",
    },
    EscalationLexRule {
        category: EscalationLexCategory::AuthRejection,
        tokens: &["status", "401"],
        slug: "auth_required",
    },
    EscalationLexRule {
        category: EscalationLexCategory::AuthRejection,
        tokens: &["invalid", "api", "key"],
        slug: "auth_required",
    },
    EscalationLexRule {
        category: EscalationLexCategory::AuthRejection,
        tokens: &["incorrect", "api", "key"],
        slug: "auth_required",
    },
    EscalationLexRule {
        category: EscalationLexCategory::AuthRejection,
        tokens: &["authentication", "error"],
        slug: "auth_required",
    },
    EscalationLexRule {
        category: EscalationLexCategory::AuthRejection,
        tokens: &["credentials", "expired"],
        slug: "auth_required",
    },
    // --- Broader Auth Gates ---
    EscalationLexRule {
        category: EscalationLexCategory::AuthRequired,
        tokens: &["auth", "required"],
        slug: "auth_required",
    },
    EscalationLexRule {
        category: EscalationLexCategory::AuthRequired,
        tokens: &["oauth"],
        slug: "auth_required",
    },
    EscalationLexRule {
        category: EscalationLexCategory::AuthRequired,
        tokens: &["sign", "in", "required"],
        slug: "auth_required",
    },
    EscalationLexRule {
        category: EscalationLexCategory::AuthRequired,
        tokens: &["missing", "api", "key"],
        slug: "auth_required",
    },
    // --- Human Approval / OS Permission Gates ---
    EscalationLexRule {
        category: EscalationLexCategory::ApprovalGate,
        tokens: &["approval", "required"],
        slug: "approval_gate",
    },
    EscalationLexRule {
        category: EscalationLexCategory::ApprovalGate,
        tokens: &["permission", "denied"],
        slug: "approval_gate",
    },
    EscalationLexRule {
        category: EscalationLexCategory::ApprovalGate,
        tokens: &["accessibility", "permission"],
        slug: "approval_gate",
    },
    EscalationLexRule {
        category: EscalationLexCategory::ApprovalGate,
        tokens: &["screen", "recording", "permission"],
        slug: "approval_gate",
    },
    EscalationLexRule {
        category: EscalationLexCategory::ApprovalGate,
        tokens: &["human", "override"],
        slug: "approval_gate",
    },
];
