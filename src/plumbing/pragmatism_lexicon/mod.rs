// [LAYER: PLUMBING]
//! Sovereign Reasoning Lexicon & Clause Parser for the Pragmatism & Anti-Ceremony Guard Engine.

pub mod anti_cheat_lexicon;
pub mod desktop_surface_lexicon;
pub mod escalation_lexicon;
pub mod governance_lexicon;
pub mod injection_lexicon;
pub mod intent_lexicon;
pub mod internal_docs_lexicon;
pub mod lexicon_tables;
pub mod normalizer;
pub mod privacy_exfil_lexicon;
pub mod reasoning_parser;
pub mod shell_risk_lexicon;
pub mod stream_lexicon;
pub mod tribunal_lexicon;

pub use crate::plumbing::pragmatism_lexicon::anti_cheat_lexicon::{
    AntiCheatViolationKind, CONFIG_WEAKENING_COMPACT_SIGNATURES, JS_TS_TRIVIAL_TEST_SNIPPETS,
    PROTECTED_GOVERNANCE_CONFIG_SUFFIXES, PYTHON_TRIVIAL_TEST_BODIES, RUST_BLANKET_SUPPRESSIONS,
    RUST_TRIVIAL_TEST_BODIES, SWIFT_TRIVIAL_TEST_BODIES,
};
pub use crate::plumbing::pragmatism_lexicon::desktop_surface_lexicon::{
    DesktopSurfaceCategory, CREDENTIAL_VAULT_APPS, IRREVERSIBLE_UI_TARGETS, OUTBOUND_COMMIT_APPS,
    OUTBOUND_COMMIT_LABELS, OUTBOUND_EXACT_BUTTONS, SECURE_INPUT_LABELS, SYSTEM_SECURITY_SURFACES,
};
pub use crate::plumbing::pragmatism_lexicon::escalation_lexicon::{
    EscalationLexCategory, EscalationLexRule, ESCALATION_LEX_RULES,
};
pub use crate::plumbing::pragmatism_lexicon::governance_lexicon::{
    GovernanceLexCategory, GovernanceLexRule, GOVERNANCE_LEX_RULES,
    GOVERNANCE_WEAKENING_ASSIGNMENTS,
};
pub use crate::plumbing::pragmatism_lexicon::injection_lexicon::{
    InjectionLexRule, INJECTION_TOKEN_RULES, RAW_DELIMITER_MARKERS,
};
pub use crate::plumbing::pragmatism_lexicon::intent_lexicon::{
    IntentLexCategory, IntentLexRule, INTENT_LEX_RULES,
};
pub use crate::plumbing::pragmatism_lexicon::internal_docs_lexicon::{
    matches_forbidden_internal_doc, FORBIDDEN_INTERNAL_DOC_DIRS,
    FORBIDDEN_INTERNAL_DOC_EXACT_NAMES, FORBIDDEN_INTERNAL_DOC_PREFIXES,
};
pub use crate::plumbing::pragmatism_lexicon::lexicon_tables::{
    LexiconCategory, LexiconRule, HARD_PROOF_PREFIXES, LEXICON_RULES, NEGATION_TOKENS,
};
pub use crate::plumbing::pragmatism_lexicon::normalizer::{
    count_numbered_plan_steps, fold_confusable_char, normalize_evasion_collapsed,
    strip_invisible_evasion_chars,
};
pub use crate::plumbing::pragmatism_lexicon::privacy_exfil_lexicon::{
    PrivacyExfilKind, HARD_SECRET_EXFIL_PATTERNS, MASS_DELETION_PATTERNS, RAW_PRIVATE_KEY_MARKERS,
    SENSITIVE_OSASCRIPT_TARGETS,
};
pub use crate::plumbing::pragmatism_lexicon::reasoning_parser::{
    parse_anti_cheat_violation, parse_desktop_surface_risk, parse_escalation_signal,
    parse_governance_signals, parse_governance_weakening, parse_intent_signals,
    parse_is_shell_command_bypassable, parse_is_transient_stream_failure,
    parse_mass_deletion_pattern, parse_privacy_exfil_command, parse_prompt_injection,
    parse_reasoning, parse_shell_command_risk, parse_tribunal_violation, ClauseKind, ParsedClause,
    ParsedReasoning,
};
pub use crate::plumbing::pragmatism_lexicon::shell_risk_lexicon::{
    ShellRiskKind, ShellRiskPattern, EXTRA_CATASTROPHIC_OS_PATTERNS, IRREVERSIBLE_VCS_PATTERNS,
    NON_BYPASSABLE_OS_PATTERNS, PRIVILEGE_ESCALATION_PATTERNS, PROD_DB_AND_CLOUD_PATTERNS,
    RCE_PIPE_SHELL_SINKS, RCE_PIPE_SOURCES,
};
pub use crate::plumbing::pragmatism_lexicon::stream_lexicon::{
    StreamFailureCategory, StreamFailureRule, STREAM_FAILURE_RULES,
};
pub use crate::plumbing::pragmatism_lexicon::tribunal_lexicon::{
    TribunalCategory, TribunalRule, TRIBUNAL_RULES,
};

/// Maximum character budget for any Blackboard delta injected into a sibling bot turn.
pub const MAX_BLACKBOARD_DELTA_CHARS: usize = 1_600;

/// Maximum character budget for a single contract summary inside a delta or compaction anchor.
pub const MAX_BLACKBOARD_ENTRY_SUMMARY_CHARS: usize = 160;

/// Maximum character budget for a `pm_handoff` assignment directive body.
pub const MAX_HANDOFF_DIRECTIVE_CHARS: usize = 2_400;

/// Maximum numbered steps allowed in a single handoff/remediation before flagging ceremonial bloat.
pub const MAX_CONCISE_PLAN_STEPS: usize = 7;

/// Formats a compact, immutable Mission Goal Anchor pinned above specialist handoffs,
/// remediation mandates, and post-compaction checkpoints so sibling agents never lose the
/// user's primary objective or accidentally undo a target optimization.
pub fn format_immutable_goal_anchor(mission_id: &str, objective: &str) -> String {
    let compact_obj: String = objective
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(260)
        .collect();
    format!(
        "[IMMUTABLE MISSION GOAL ANCHOR | mission=`{mission_id}`]\n\
         Primary Objective: {compact_obj}\n\
         Non-Regression Law: Preserve the primary objective/optimization. Before adding defensive code or reverting a read-path optimization, verify whether the write path or consuming route already enforces the invariant/deduplication. Accept negligible residual risk plainly in 1 line; escalate to the user instead of undoing the goal."
    )
}

/// Clips an assignment directive cleanly to `MAX_HANDOFF_DIRECTIVE_CHARS` on a char boundary.
pub fn clip_handoff_directive(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= MAX_HANDOFF_DIRECTIVE_CHARS {
        trimmed.to_string()
    } else {
        let clipped: String = trimmed.chars().take(MAX_HANDOFF_DIRECTIVE_CHARS).collect();
        format!("{clipped}\n...[directive clipped to preserve sibling context budget]")
    }
}
