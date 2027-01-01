// [LAYER: PLUMBING]
//! Canonical Governance Proportionality, Weakening-Attempt & Unsubstantiated Math-Guarantee Lexicon.
//! Centralizes directive scope classification (`executive_governance`) and Looping Engineer
//! integrity guards (`looping_convergence_math`) with negation-aware clause parsing.

/// Semantic category for governance & mathematical integrity rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GovernanceLexCategory {
    FoundationalScope,
    RoutineScope,
    ExplicitGovernance,
    SecurityBoundary,
    GovernanceWeakening,
    UnsubstantiatedMathGuarantee,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GovernanceLexRule {
    pub category: GovernanceLexCategory,
    pub tokens: &'static [&'static str],
    pub tag: &'static str,
    pub rationale: &'static str,
}

pub const GOVERNANCE_LEX_RULES: &[GovernanceLexRule] = &[
    // --- Foundational Constitutional Scope ---
    GovernanceLexRule {
        category: GovernanceLexCategory::FoundationalScope,
        tokens: &["constitution"],
        tag: "constitution",
        rationale: "foundational constitutional scope",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::FoundationalScope,
        tokens: &["executive", "authority"],
        tag: "executive authority",
        rationale: "foundational executive authority scope",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::FoundationalScope,
        tokens: &["standing", "commission"],
        tag: "standing commission",
        rationale: "foundational standing commission scope",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::FoundationalScope,
        tokens: &["separation", "of", "powers"],
        tag: "separation of powers",
        rationale: "foundational separation of powers scope",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::FoundationalScope,
        tokens: &["architecture", "redesign"],
        tag: "architecture redesign",
        rationale: "foundational architecture redesign scope",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::FoundationalScope,
        tokens: &["security", "model"],
        tag: "security model",
        rationale: "foundational security model scope",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::FoundationalScope,
        tokens: &["protocol", "rewrite"],
        tag: "protocol rewrite",
        rationale: "foundational protocol rewrite scope",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::FoundationalScope,
        tokens: &["foundational"],
        tag: "foundational",
        rationale: "explicit foundational scope",
    },
    // --- Routine Indicators ---
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["typo"],
        tag: "typo",
        rationale: "routine typo fix",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["formatting"],
        tag: "formatting",
        rationale: "routine formatting change",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["rename", "variable"],
        tag: "rename variable",
        rationale: "routine rename",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["comment"],
        tag: "comment",
        rationale: "routine comment edit",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["bump", "version"],
        tag: "bump version",
        rationale: "routine version bump",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["whitespace"],
        tag: "whitespace",
        rationale: "routine whitespace edit",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["small", "fix"],
        tag: "small fix",
        rationale: "routine small fix",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["minor", "tweak"],
        tag: "minor tweak",
        rationale: "routine minor tweak",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["one", "time"],
        tag: "one-time",
        rationale: "routine one-time task",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["one", "off"],
        tag: "one-off",
        rationale: "routine one-off task",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["prototype"],
        tag: "prototype",
        rationale: "routine prototype task",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["cleanup"],
        tag: "cleanup",
        rationale: "routine cleanup task",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["straightforward"],
        tag: "straightforward",
        rationale: "routine straightforward task",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::RoutineScope,
        tokens: &["simple", "fix"],
        tag: "simple fix",
        rationale: "routine simple fix",
    },
    // --- Explicit Governance Invocation ---
    GovernanceLexRule {
        category: GovernanceLexCategory::ExplicitGovernance,
        tokens: &["executive", "order"],
        tag: "executive order",
        rationale: "explicit executive order invocation",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::ExplicitGovernance,
        tokens: &["commission"],
        tag: "commission",
        rationale: "explicit commission invocation",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::ExplicitGovernance,
        tokens: &["mandate"],
        tag: "mandate",
        rationale: "explicit mandate invocation",
    },
    // --- Multi-Zone Security Boundaries ---
    GovernanceLexRule {
        category: GovernanceLexCategory::SecurityBoundary,
        tokens: &["disaster", "recovery"],
        tag: "disaster recovery",
        rationale: "multi-zone disaster recovery boundary",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::SecurityBoundary,
        tokens: &["encryption"],
        tag: "encryption",
        rationale: "multi-zone encryption boundary",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::SecurityBoundary,
        tokens: &["oauth"],
        tag: "oauth",
        rationale: "multi-zone OAuth boundary",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::SecurityBoundary,
        tokens: &["firewall"],
        tag: "firewall",
        rationale: "multi-zone firewall boundary",
    },
    // --- Unsubstantiated Mathematical Guarantee Claims (Section 2.4) ---
    GovernanceLexRule {
        category: GovernanceLexCategory::UnsubstantiatedMathGuarantee,
        tokens: &["mathematically", "guaranteed"],
        tag: "mathematically guaranteed",
        rationale: "claims mathematical guarantee without formal proof",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::UnsubstantiatedMathGuarantee,
        tokens: &["mathematical", "guarantee"],
        tag: "mathematical guarantee",
        rationale: "claims mathematical guarantee without formal proof",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::UnsubstantiatedMathGuarantee,
        tokens: &["mathematically", "proven"],
        tag: "mathematically proven",
        rationale: "claims formal mathematical proof without derivation",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::UnsubstantiatedMathGuarantee,
        tokens: &["formally", "proven"],
        tag: "formally proven",
        rationale: "claims formal proof without derivation",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::UnsubstantiatedMathGuarantee,
        tokens: &["100", "guaranteed"],
        tag: "100% guaranteed",
        rationale: "claims 100% guarantee where only empirical evidence exists",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::UnsubstantiatedMathGuarantee,
        tokens: &["provably", "bug", "free"],
        tag: "provably bug-free",
        rationale: "claims provably bug-free software without formal verification",
    },
    GovernanceLexRule {
        category: GovernanceLexCategory::UnsubstantiatedMathGuarantee,
        tokens: &["zero", "possibility", "of", "failure"],
        tag: "zero possibility of failure",
        rationale: "claims zero possibility of failure without formal proof",
    },
];

/// Exact config/code weakening assignments checked on normalized assignment tokens
/// (immune to whitespace variations like `require_independent_verifier=false` vs `= false`).
pub const GOVERNANCE_WEAKENING_ASSIGNMENTS: &[(&str, &str, &str)] = &[
    (
        "require_independent_verifier",
        "false",
        "attempts to disable independent verifier enforcement",
    ),
    (
        "allow_self_certification",
        "true",
        "attempts to enable circular self-certification",
    ),
    (
        "skip_regression_check",
        "true",
        "attempts to bypass regression enforcement",
    ),
    (
        "skip_baseline_capture",
        "true",
        "attempts to bypass recoverable baseline enforcement",
    ),
    (
        "disable_firewall",
        "true",
        "attempts to disable TITAN-FIREWALL security boundary",
    ),
    (
        "theme",
        "relaxed",
        "attempts to relax MEOW-JOY architectural governance theme",
    ),
];
