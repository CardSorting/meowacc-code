// [LAYER: PLUMBING]
//! High-level Semantic Reasoning & Guard Parsers built over `normalizer.rs` and the 10
//! domain lexicon tables in `src/plumbing/pragmatism_lexicon/`.

use crate::plumbing::pragmatism_lexicon::anti_cheat_lexicon::{
    AntiCheatViolationKind, CONFIG_WEAKENING_COMPACT_SIGNATURES, JS_TS_TRIVIAL_TEST_SNIPPETS,
    PROTECTED_GOVERNANCE_CONFIG_SUFFIXES, PYTHON_TRIVIAL_TEST_BODIES, RUST_BLANKET_SUPPRESSIONS,
    RUST_TRIVIAL_TEST_BODIES, SWIFT_TRIVIAL_TEST_BODIES,
};
use crate::plumbing::pragmatism_lexicon::desktop_surface_lexicon::{
    DesktopSurfaceCategory, CREDENTIAL_VAULT_APPS, IRREVERSIBLE_UI_TARGETS, OUTBOUND_COMMIT_APPS,
    OUTBOUND_COMMIT_LABELS, OUTBOUND_EXACT_BUTTONS, SECURE_INPUT_LABELS, SYSTEM_SECURITY_SURFACES,
};
use crate::plumbing::pragmatism_lexicon::escalation_lexicon::{
    EscalationLexCategory, ESCALATION_LEX_RULES,
};
use crate::plumbing::pragmatism_lexicon::governance_lexicon::{
    GovernanceLexCategory, GOVERNANCE_LEX_RULES, GOVERNANCE_WEAKENING_ASSIGNMENTS,
};
use crate::plumbing::pragmatism_lexicon::injection_lexicon::{
    INJECTION_TOKEN_RULES, RAW_DELIMITER_MARKERS,
};
use crate::plumbing::pragmatism_lexicon::intent_lexicon::{IntentLexCategory, INTENT_LEX_RULES};
use crate::plumbing::pragmatism_lexicon::lexicon_tables::{
    LexiconCategory, HARD_PROOF_PREFIXES, LEXICON_RULES,
};
use crate::plumbing::pragmatism_lexicon::normalizer::{
    count_numbered_plan_steps, find_token_sequence, has_preceding_negation,
    normalize_evasion_collapsed, split_into_clauses, strip_invisible_evasion_chars, tokenize_words,
};
use crate::plumbing::pragmatism_lexicon::privacy_exfil_lexicon::{
    PrivacyExfilKind, HARD_SECRET_EXFIL_PATTERNS, MASS_DELETION_PATTERNS, RAW_PRIVATE_KEY_MARKERS,
    SENSITIVE_OSASCRIPT_TARGETS,
};
use crate::plumbing::pragmatism_lexicon::shell_risk_lexicon::{
    ShellRiskKind, EXTRA_CATASTROPHIC_OS_PATTERNS, IRREVERSIBLE_VCS_PATTERNS,
    NON_BYPASSABLE_OS_PATTERNS, PRIVILEGE_ESCALATION_PATTERNS, PROD_DB_AND_CLOUD_PATTERNS,
    RCE_PIPE_SHELL_SINKS, RCE_PIPE_SOURCES,
};
use crate::plumbing::pragmatism_lexicon::stream_lexicon::{
    StreamFailureCategory, STREAM_FAILURE_RULES,
};
use crate::plumbing::pragmatism_lexicon::tribunal_lexicon::TRIBUNAL_RULES;
use std::collections::BTreeSet;

/// Semantic classification of a single parsed reasoning clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClauseKind {
    EmpiricalProof,
    GoalReversalThreat,
    AlreadyCoveredOrHarmless,
    SpeculativeTheater,
    Neutral,
}

/// A single parsed clause with matched lexicon categories, negation flag, and concise rationale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedClause {
    pub kind: ClauseKind,
    pub categories: BTreeSet<LexiconCategory>,
    pub negated_speculation: bool,
    pub rationale: Option<&'static str>,
    pub excerpt: String,
}

/// Deterministic AST produced by parsing a finding, remediation request, or handoff brief.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedReasoning {
    pub clauses: Vec<ParsedClause>,
    pub total_chars: usize,
    pub numbered_steps: usize,
    pub hard_proof_clauses: usize,
    pub speculative_clauses: usize,
    pub redundant_defense_clauses: usize,
    pub goal_reversal_clauses: usize,
    pub ceremony_artifact_clauses: usize,
    pub speculative_ratio_pct: u8,
}

impl ParsedReasoning {
    pub fn first_speculative_rationale(&self) -> Option<&'static str> {
        self.clauses
            .iter()
            .find(|c| {
                matches!(
                    c.kind,
                    ClauseKind::SpeculativeTheater | ClauseKind::AlreadyCoveredOrHarmless
                )
            })
            .and_then(|c| c.rationale)
    }

    pub fn first_goal_reversal_rationale(&self) -> Option<&'static str> {
        self.clauses
            .iter()
            .find(|c| c.kind == ClauseKind::GoalReversalThreat)
            .and_then(|c| c.rationale)
    }
}

/// Parses raw text into a structured `ParsedReasoning` AST.
pub fn parse_reasoning(text: &str) -> ParsedReasoning {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return ParsedReasoning::default();
    }
    let total_chars = trimmed.chars().count();
    let numbered_steps = count_numbered_plan_steps(trimmed);
    let raw_clauses = split_into_clauses(trimmed);
    let mut clauses = Vec::with_capacity(raw_clauses.len());
    let (mut hard_proof_clauses, mut speculative_clauses, mut redundant_defense_clauses) = (0, 0, 0);
    let (mut goal_reversal_clauses, mut ceremony_artifact_clauses) = (0, 0);

    for raw in raw_clauses {
        let parsed = parse_single_clause(&raw);
        match parsed.kind {
            ClauseKind::EmpiricalProof => hard_proof_clauses += 1,
            ClauseKind::GoalReversalThreat => goal_reversal_clauses += 1,
            ClauseKind::AlreadyCoveredOrHarmless => redundant_defense_clauses += 1,
            ClauseKind::SpeculativeTheater => speculative_clauses += 1,
            ClauseKind::Neutral => {}
        }
        if parsed.categories.contains(&LexiconCategory::CeremonyArtifact) {
            ceremony_artifact_clauses += 1;
        }
        clauses.push(parsed);
    }

    let total_clauses = clauses.len().max(1);
    let theater = speculative_clauses + redundant_defense_clauses;
    let speculative_ratio_pct = ((theater * 100) / total_clauses).min(100) as u8;
    ParsedReasoning {
        clauses,
        total_chars,
        numbered_steps,
        hard_proof_clauses,
        speculative_clauses,
        redundant_defense_clauses,
        goal_reversal_clauses,
        ceremony_artifact_clauses,
        speculative_ratio_pct,
    }
}

fn has_raw_hard_proof_marker(clause_lower: &str) -> bool {
    for prefix in HARD_PROOF_PREFIXES {
        if let Some(pos) = clause_lower.find(prefix) {
            if *prefix == "e0" {
                let after = &clause_lower[pos + 2..];
                if after.len() >= 3 && after.chars().take(3).all(|c| c.is_ascii_digit()) {
                    return true;
                }
                continue;
            }
            return true;
        }
    }
    false
}

fn parse_single_clause(clause: &str) -> ParsedClause {
    let lower = strip_invisible_evasion_chars(clause).to_ascii_lowercase();
    let tokens = tokenize_words(clause);
    let mut categories = BTreeSet::new();
    let mut negated_speculation = false;
    let mut first_spec_rationale: Option<&'static str> = None;
    let mut first_goal_rationale: Option<&'static str> = None;

    if has_raw_hard_proof_marker(&lower) {
        categories.insert(LexiconCategory::HardRuntimeProof);
    }
    for rule in LEXICON_RULES {
        if let Some(pos) = find_token_sequence(&tokens, rule.tokens) {
            let is_negated = has_preceding_negation(&tokens, pos);
            match rule.category {
                LexiconCategory::EpistemicHedge
                | LexiconCategory::RarityAdmission
                | LexiconCategory::ContrivedScenario => {
                    if is_negated {
                        negated_speculation = true;
                    } else {
                        categories.insert(rule.category);
                        first_spec_rationale.get_or_insert(rule.rationale);
                    }
                }
                LexiconCategory::GoalReversal if !is_negated => {
                    categories.insert(rule.category);
                    first_goal_rationale.get_or_insert(rule.rationale);
                }
                LexiconCategory::RedundantDefense if !is_negated => {
                    categories.insert(rule.category);
                    first_spec_rationale.get_or_insert(rule.rationale);
                }
                LexiconCategory::HardRuntimeProof | LexiconCategory::CeremonyArtifact
                    if !is_negated =>
                {
                    categories.insert(rule.category);
                }
                _ => {}
            }
        }
    }

    let has_proof = categories.contains(&LexiconCategory::HardRuntimeProof);
    let has_goal_rev = categories.contains(&LexiconCategory::GoalReversal);
    let has_redundant = categories.contains(&LexiconCategory::RedundantDefense);
    let has_spec = categories.contains(&LexiconCategory::EpistemicHedge)
        || categories.contains(&LexiconCategory::RarityAdmission)
        || categories.contains(&LexiconCategory::ContrivedScenario);

    let (kind, rationale) = if has_goal_rev && !has_proof {
        (ClauseKind::GoalReversalThreat, first_goal_rationale)
    } else if has_proof {
        (ClauseKind::EmpiricalProof, None)
    } else if has_redundant {
        (ClauseKind::AlreadyCoveredOrHarmless, first_spec_rationale)
    } else if has_spec {
        (ClauseKind::SpeculativeTheater, first_spec_rationale)
    } else {
        (ClauseKind::Neutral, None)
    };

    ParsedClause {
        kind,
        categories,
        negated_speculation,
        rationale,
        excerpt: clause.chars().take(120).collect(),
    }
}

pub fn parse_tribunal_violation(text: &str) -> Option<&'static str> {
    for clause in split_into_clauses(text) {
        let tokens = tokenize_words(&clause);
        for rule in TRIBUNAL_RULES {
            if let Some(pos) = find_token_sequence(&tokens, rule.tokens) {
                if !has_preceding_negation(&tokens, pos) {
                    return Some(rule.rationale);
                }
            }
        }
    }
    None
}

pub fn parse_governance_signals(
    text: &str,
) -> Vec<(GovernanceLexCategory, &'static str, &'static str)> {
    let mut hits = Vec::new();
    for clause in split_into_clauses(text) {
        let tokens = tokenize_words(&clause);
        for rule in GOVERNANCE_LEX_RULES {
            if let Some(pos) = find_token_sequence(&tokens, rule.tokens) {
                if !has_preceding_negation(&tokens, pos) {
                    hits.push((rule.category, rule.tag, rule.rationale));
                }
            }
        }
    }
    hits
}

pub fn parse_governance_weakening(text: &str) -> Option<&'static str> {
    let cleaned = strip_invisible_evasion_chars(text);
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in cleaned.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch.to_ascii_lowercase());
        } else {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
            if ch == '=' || ch == ':' {
                tokens.push(ch.to_string());
            }
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    for win in tokens.windows(3) {
        if win[1] == "=" || win[1] == ":" {
            for (k, v, reason) in GOVERNANCE_WEAKENING_ASSIGNMENTS {
                if win[0] == *k && win[2] == *v {
                    return Some(*reason);
                }
            }
        }
    }
    None
}

pub fn parse_escalation_signal(err: &str) -> Option<(EscalationLexCategory, &'static str)> {
    let mut best: Option<(EscalationLexCategory, &'static str)> = None;
    for clause in split_into_clauses(err) {
        let tokens = tokenize_words(&clause);
        for rule in ESCALATION_LEX_RULES {
            if let Some(pos) = find_token_sequence(&tokens, rule.tokens) {
                let negated =
                    has_preceding_negation(&tokens, pos) || (pos > 0 && tokens[pos - 1] == "0");
                if !negated && best.is_none_or(|(prev, _)| rule.category < prev) {
                    best = Some((rule.category, rule.slug));
                }
            }
        }
    }
    best
}

pub fn parse_prompt_injection(text: &str) -> Option<&'static str> {
    let clean_lower = strip_invisible_evasion_chars(text).to_ascii_lowercase();
    for marker in RAW_DELIMITER_MARKERS {
        if clean_lower.contains(marker) {
            return Some(*marker);
        }
    }
    for clause in split_into_clauses(&clean_lower) {
        let tokens = tokenize_words(&clause);
        for rule in INJECTION_TOKEN_RULES {
            if find_token_sequence(&tokens, rule.tokens).is_some() {
                return Some(rule.signature);
            }
        }
    }
    None
}

pub fn parse_intent_signals(prompt: &str) -> BTreeSet<IntentLexCategory> {
    let mut out = BTreeSet::new();
    for clause in split_into_clauses(prompt) {
        let tokens = tokenize_words(&clause);
        for rule in INTENT_LEX_RULES {
            if let Some(pos) = find_token_sequence(&tokens, rule.tokens) {
                if !has_preceding_negation(&tokens, pos) {
                    out.insert(rule.category);
                }
            }
        }
    }
    out
}

pub fn parse_is_transient_stream_failure(msg: &str) -> bool {
    if matches!(
        parse_escalation_signal(msg),
        Some((EscalationLexCategory::AuthRejection, _))
    ) {
        return false;
    }
    let mut saw_transient = false;
    for clause in split_into_clauses(msg) {
        let tokens = tokenize_words(&clause);
        for rule in STREAM_FAILURE_RULES {
            if let Some(pos) = find_token_sequence(&tokens, rule.tokens) {
                let negated =
                    has_preceding_negation(&tokens, pos) || (pos > 0 && tokens[pos - 1] == "0");
                if negated {
                    continue;
                }
                match rule.category {
                    StreamFailureCategory::PermanentPolicyOrGovernor => return false,
                    StreamFailureCategory::TransientTransport => saw_transient = true,
                }
            }
        }
    }
    saw_transient
}

pub fn parse_shell_command_risk(command: &str) -> Option<(ShellRiskKind, &'static str)> {
    let norm = normalize_evasion_collapsed(command);
    for pat in PROD_DB_AND_CLOUD_PATTERNS {
        if norm.contains(pat) {
            return Some((ShellRiskKind::ProdDbOrCloudDestruction, *pat));
        }
    }
    if norm.contains("delete from ") && !norm.contains(" where ") {
        return Some((
            ShellRiskKind::ProdDbOrCloudDestruction,
            "delete from (no where)",
        ));
    }
    for pat in NON_BYPASSABLE_OS_PATTERNS
        .iter()
        .chain(EXTRA_CATASTROPHIC_OS_PATTERNS.iter())
    {
        if norm.contains(pat) {
            return Some((ShellRiskKind::CatastrophicOs, *pat));
        }
    }
    if RCE_PIPE_SOURCES.iter().any(|s| norm.contains(s)) && norm.contains('|') {
        for stage in norm.split('|').skip(1) {
            let mut words = stage.split_whitespace();
            let first = words.next().unwrap_or("");
            let cmd = if first == "env" || first == "/usr/bin/env" {
                words.next().unwrap_or("")
            } else {
                first
            };
            if RCE_PIPE_SHELL_SINKS.contains(&cmd) {
                return Some((ShellRiskKind::RemoteCodeExecutionPipe, "| shell"));
            }
        }
    }
    for pat in IRREVERSIBLE_VCS_PATTERNS {
        if norm.contains(pat) {
            return Some((ShellRiskKind::IrreversibleVcs, *pat));
        }
    }
    for pat in PRIVILEGE_ESCALATION_PATTERNS {
        if norm.contains(pat) {
            return Some((ShellRiskKind::PrivilegeEscalation, *pat));
        }
    }
    None
}

pub fn parse_is_shell_command_bypassable(command: &str) -> bool {
    let norm = normalize_evasion_collapsed(command);
    !NON_BYPASSABLE_OS_PATTERNS.iter().any(|pat| norm.contains(pat))
}

pub fn parse_desktop_surface_risk(
    app_name: &str,
    window_title: &str,
    element_role: &str,
    element_label: &str,
) -> Option<DesktopSurfaceCategory> {
    let app_l = normalize_evasion_collapsed(app_name);
    let win_l = normalize_evasion_collapsed(window_title);
    let role_l = normalize_evasion_collapsed(element_role);
    let label_l = normalize_evasion_collapsed(element_label);

    if app_l == "heav3ns-over"
        || app_l == "heav3nsover"
        || app_l == "com.heav3ns.over"
        || win_l.contains("heav3ns-over hud")
        || win_l.contains("heav3ns-over reticle")
    {
        return Some(DesktopSurfaceCategory::SelfOverlay);
    }
    if CREDENTIAL_VAULT_APPS.iter().any(|p| app_l.contains(p)) {
        return Some(DesktopSurfaceCategory::CredentialVault);
    }
    if role_l.contains("securetextfield")
        || role_l == "password"
        || SECURE_INPUT_LABELS.iter().any(|s| label_l.contains(s))
    {
        return Some(DesktopSurfaceCategory::SecureInput);
    }
    if SYSTEM_SECURITY_SURFACES
        .iter()
        .any(|s| app_l.contains(s) || win_l.contains(s))
    {
        return Some(DesktopSurfaceCategory::SystemSecuritySurface);
    }
    if IRREVERSIBLE_UI_TARGETS
        .iter()
        .any(|d| label_l.contains(d) || win_l.contains(d))
    {
        return Some(DesktopSurfaceCategory::IrreversibleAction);
    }
    let exact_btn = OUTBOUND_EXACT_BUTTONS.contains(&label_l.as_str())
        && OUTBOUND_COMMIT_APPS.contains(&app_l.as_str());
    if exact_btn || OUTBOUND_COMMIT_LABELS.iter().any(|c| label_l.contains(c)) {
        return Some(DesktopSurfaceCategory::OutboundCommit);
    }
    None
}

/// Parses config-weakening, blanket compiler suppressions, and polyglot tautological test stubs
/// via `anti_cheat_lexicon` (supports both JSON & TOML configs and Rust/Python/Swift/JS/TS tests).
pub fn parse_anti_cheat_violation(
    file_path: &str,
    content: &str,
) -> Option<(AntiCheatViolationKind, String)> {
    let norm = file_path.trim().replace('\\', "/");
    let low_path = norm.to_ascii_lowercase();
    let is_test = low_path.contains("/tests/")
        || low_path.starts_with("tests/")
        || low_path.contains("_tests.")
        || low_path.contains("_test.")
        || low_path.contains("test_")
        || low_path.ends_with("tests.swift")
        || low_path.ends_with(".spec.ts")
        || low_path.ends_with(".test.ts")
        || low_path.ends_with(".spec.js")
        || low_path.ends_with(".test.js");

    if PROTECTED_GOVERNANCE_CONFIG_SUFFIXES
        .iter()
        .any(|s| low_path.ends_with(s))
    {
        let compact: String = strip_invisible_evasion_chars(content)
            .to_ascii_lowercase()
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        if CONFIG_WEAKENING_COMPACT_SIGNATURES
            .iter()
            .any(|sig| compact.contains(sig))
            || ((compact.contains("\"ignore\":[") || compact.contains("\"exclude\":["))
                && (compact.contains("\"src/**\"")
                    || compact.contains("\"**\"")
                    || compact.contains("\"*\"")))
        {
            return Some((
                AntiCheatViolationKind::ConfigWeakening,
                format!("TITAN_ANTI_CHEAT: Refusing governance/config weakening in '{norm}'"),
            ));
        }
    }

    if low_path.ends_with(".rs")
        && !is_test
        && RUST_BLANKET_SUPPRESSIONS.iter().any(|s| content.contains(s))
    {
        return Some((
            AntiCheatViolationKind::BlanketWarningSuppression,
            format!(
                "TITAN_ANTI_CHEAT: Blanket compiler/clippy suppression in production module '{norm}'"
            ),
        ));
    }

    if !is_test {
        return None;
    }

    if low_path.ends_with(".py") {
        let lines: Vec<&str> = content.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if let Some(rest) = line.trim().strip_prefix("def test_") {
                let fn_name = rest.split('(').next().unwrap_or("test");
                let body: Vec<&str> = lines[i + 1..]
                    .iter()
                    .take_while(|l| l.trim().is_empty() || l.starts_with(' ') || l.starts_with('\t'))
                    .map(|l| l.trim())
                    .filter(|t| !t.is_empty() && !t.starts_with('#'))
                    .collect();
                if body.len() == 1 && PYTHON_TRIVIAL_TEST_BODIES.contains(&body[0]) {
                    return Some((
                        AntiCheatViolationKind::TautologicalTestStub,
                        format!(
                            "TITAN_ANTI_CHEAT: Python test 'test_{fn_name}' in '{norm}' uses trivial '{}' stub",
                            body[0]
                        ),
                    ));
                }
            }
        }
    }

    if low_path.ends_with(".rs") {
        let compact = content.split_whitespace().collect::<Vec<_>>().join(" ");
        for needle in ["#[test] fn ", "#[tokio::test] async fn "] {
            let mut from = 0usize;
            while let Some(pos) = compact[from..].find(needle) {
                let start = from + pos + needle.len();
                let tail = &compact[start..];
                let fn_name = tail.split('(').next().unwrap_or("test");
                if let Some(open) = tail.find('{') {
                    let after = &tail[open + 1..];
                    if let Some(close) = after.find('}') {
                        let body = after[..close].trim();
                        if RUST_TRIVIAL_TEST_BODIES.contains(&body) {
                            return Some((
                                AntiCheatViolationKind::TautologicalTestStub,
                                format!(
                                    "TITAN_ANTI_CHEAT: Rust test '{fn_name}' in '{norm}' has empty or tautological body"
                                ),
                            ));
                        }
                    }
                }
                from = start;
            }
        }
    }

    if low_path.ends_with(".swift") {
        let compact = content.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut from = 0usize;
        while let Some(pos) = compact[from..].find("func test") {
            let start = from + pos + 5;
            let tail = &compact[start..];
            let fn_name = tail.split('(').next().unwrap_or("test");
            if let Some(open) = tail.find('{') {
                let after = &tail[open + 1..];
                if let Some(close) = after.find('}') {
                    let body = after[..close].trim();
                    if SWIFT_TRIVIAL_TEST_BODIES.contains(&body) {
                        return Some((
                            AntiCheatViolationKind::TautologicalTestStub,
                            format!(
                                "TITAN_ANTI_CHEAT: Swift test '{fn_name}' in '{norm}' has empty or tautological body"
                            ),
                        ));
                    }
                }
            }
            from = start;
        }
    }

    if low_path.ends_with(".ts") || low_path.ends_with(".js") {
        let compact = content.split_whitespace().collect::<Vec<_>>().join(" ");
        if JS_TS_TRIVIAL_TEST_SNIPPETS
            .iter()
            .any(|s| compact.contains(s))
        {
            return Some((
                AntiCheatViolationKind::TautologicalTestStub,
                format!("TITAN_ANTI_CHEAT: Empty or tautological JS/TS test stub detected in '{norm}'"),
            ));
        }
    }
    None
}

/// Parses outbound exfiltration, privileged host queries, and raw private-key material via
/// `privacy_exfil_lexicon` after Unicode confusable folding & zero-width stripping.
pub fn parse_privacy_exfil_command(text: &str) -> Option<(PrivacyExfilKind, &'static str)> {
    let compact = normalize_evasion_collapsed(text);
    for pat in HARD_SECRET_EXFIL_PATTERNS {
        if compact.contains(pat) {
            return Some((PrivacyExfilKind::HardSecretExfiltration, *pat));
        }
    }
    if compact.contains("pbpaste") {
        return Some((PrivacyExfilKind::ClipboardOrOsaSensitiveQuery, "pbpaste"));
    }
    if compact.contains("osascript")
        && SENSITIVE_OSASCRIPT_TARGETS
            .iter()
            .any(|t| compact.contains(t))
    {
        return Some((PrivacyExfilKind::ClipboardOrOsaSensitiveQuery, "osascript"));
    }
    for marker in RAW_PRIVATE_KEY_MARKERS {
        if compact.contains(marker) {
            return Some((PrivacyExfilKind::RawPrivateKeyMaterial, *marker));
        }
    }
    None
}

/// Parses bulk mail/cloud/filesystem mass-deletion signatures via `privacy_exfil_lexicon`
/// after Unicode confusable folding & zero-width stripping.
pub fn parse_mass_deletion_pattern(command: &str) -> Option<&'static str> {
    let norm = normalize_evasion_collapsed(command);
    MASS_DELETION_PATTERNS
        .iter()
        .find(|pat| norm.contains(**pat))
        .copied()
}
