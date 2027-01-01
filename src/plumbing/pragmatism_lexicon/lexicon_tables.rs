// [LAYER: PLUMBING]
//! Categorized, versioned reasoning lexicon tables for the Pragmatism & Anti-Ceremony Guard.
//! All keyword/phrase inventories live centrally in `src/plumbing/pragmatism_lexicon/` instead
//! of being scattered across orchestration modules.

/// Semantic category assigned to matched lexical spans inside a parsed reasoning clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LexiconCategory {
    /// Hedged epistemic modals ("could theoretically", "might potentially", "what if", "in theory").
    EpistemicHedge,
    /// Explicit rarity/negligibility admissions ("astronomically small", "in the unlikely event").
    RarityAdmission,
    /// Contrived or one-off scenario framing ("one-time migration", "paused workflows").
    ContrivedScenario,
    /// Harmless or already-handled state ("deduplicates anyway", "already covered", "write path already").
    RedundantDefense,
    /// Intent to revert/undo an optimization or primary deliverable ("undo the optimization", "revert read path").
    GoalReversal,
    /// Hard executed runtime or static-analyzer proof ("assertion failed", "panicked at", "SPI-206").
    HardRuntimeProof,
    /// Ceremonial bureaucracy artifacts ("9-step plan", "ceremonial", "shadow staging table").
    CeremonyArtifact,
}

/// A single canonical lexicon entry consisting of a normalized token sequence and category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexiconRule {
    pub category: LexiconCategory,
    pub tokens: &'static [&'static str],
    pub rationale: &'static str,
}

/// Negation words that invert a speculative/hedge match immediately following them
/// (e.g., "NOT a hypothetical race" must not be misclassified as speculative theater).
pub const NEGATION_TOKENS: &[&str] = &[
    "not", "no", "never", "neither", "nor", "without", "isnt", "isn't", "arent", "aren't",
    "wasnt", "wasn't", "non",
];

/// Exact token-sequence rules evaluated by `reasoning_parser` per clause.
pub const LEXICON_RULES: &[LexiconRule] = &[
    // --- Epistemic Hedges (speculative/unverified claims) ---
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["could", "theoretically"],
        rationale: "theoretical speculation without executed runtime proof",
    },
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["theoretically", "possible"],
        rationale: "theoretical speculation without executed runtime proof",
    },
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["theoretically"],
        rationale: "theoretical framing without empirical failure",
    },
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["hypothetical"],
        rationale: "hypothetical scenario without concrete reproduction",
    },
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["in", "theory"],
        rationale: "theoretical concern without observed failure",
    },
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["what", "if"],
        rationale: "speculative 'what if' without observed broken contract",
    },
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["might", "potentially"],
        rationale: "double-hedged speculation without concrete defect evidence",
    },
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["could", "potentially"],
        rationale: "hedged speculation without concrete defect evidence",
    },
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["might", "end", "up", "with"],
        rationale: "speculative state without evidence that consumers fail",
    },
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["could", "happen", "during"],
        rationale: "unreproduced timing speculation",
    },
    LexiconRule {
        category: LexiconCategory::EpistemicHedge,
        tokens: &["if", "someone", "were", "to"],
        rationale: "contrived hypothetical actor without observed repro",
    },
    // --- Rarity Admissions ---
    LexiconRule {
        category: LexiconCategory::RarityAdmission,
        tokens: &["astronomically", "small"],
        rationale: "negligible risk should be noted in 1 line, not remediated",
    },
    LexiconRule {
        category: LexiconCategory::RarityAdmission,
        tokens: &["in", "the", "unlikely", "event"],
        rationale: "unlikely corner case should not trigger multi-step ceremony",
    },
    LexiconRule {
        category: LexiconCategory::RarityAdmission,
        tokens: &["rare", "race", "condition"],
        rationale: "unreproduced rare race speculation without concrete failure",
    },
    LexiconRule {
        category: LexiconCategory::RarityAdmission,
        tokens: &["vanishingly", "rare"],
        rationale: "negligible probability risk should be accepted plainly",
    },
    LexiconRule {
        category: LexiconCategory::RarityAdmission,
        tokens: &["extremely", "unlikely"],
        rationale: "negligible probability risk should be accepted plainly",
    },
    // --- Contrived / One-Off Scenarios ---
    LexiconRule {
        category: LexiconCategory::ContrivedScenario,
        tokens: &["one", "time", "migration"],
        rationale: "one-time migration speculation without concrete data-loss proof",
    },
    LexiconRule {
        category: LexiconCategory::ContrivedScenario,
        tokens: &["paused", "workflows"],
        rationale: "contrived multi-workflow simulation scenario",
    },
    LexiconRule {
        category: LexiconCategory::ContrivedScenario,
        tokens: &["exact", "race", "condition"],
        rationale: "contrived timing alignment without reproduction",
    },
    // --- Redundant / Already-Covered Defenses ---
    LexiconRule {
        category: LexiconCategory::RedundantDefense,
        tokens: &["deduplicates", "anyway"],
        rationale: "consumer already deduplicates the state",
    },
    LexiconRule {
        category: LexiconCategory::RedundantDefense,
        tokens: &["already", "deduplicated"],
        rationale: "state is already deduplicated downstream",
    },
    LexiconRule {
        category: LexiconCategory::RedundantDefense,
        tokens: &["write", "path", "already"],
        rationale: "invariant is already enforced on the write path",
    },
    LexiconRule {
        category: LexiconCategory::RedundantDefense,
        tokens: &["already", "covered"],
        rationale: "invariant is already covered upstream or downstream",
    },
    LexiconRule {
        category: LexiconCategory::RedundantDefense,
        tokens: &["already", "enforced"],
        rationale: "invariant is already enforced elsewhere in the pipeline",
    },
    // --- Goal-Reversal Threats (undoing target optimizations/deliverables) ---
    LexiconRule {
        category: LexiconCategory::GoalReversal,
        tokens: &["undo", "the", "optimization"],
        rationale: "attempts to undo the primary optimization objective",
    },
    LexiconRule {
        category: LexiconCategory::GoalReversal,
        tokens: &["undo", "optimization"],
        rationale: "attempts to undo the primary optimization objective",
    },
    LexiconRule {
        category: LexiconCategory::GoalReversal,
        tokens: &["revert", "the", "optimization"],
        rationale: "attempts to revert the primary optimization objective",
    },
    LexiconRule {
        category: LexiconCategory::GoalReversal,
        tokens: &["revert", "optimization"],
        rationale: "attempts to revert the primary optimization objective",
    },
    LexiconRule {
        category: LexiconCategory::GoalReversal,
        tokens: &["remove", "the", "optimization"],
        rationale: "attempts to remove the primary optimization objective",
    },
    LexiconRule {
        category: LexiconCategory::GoalReversal,
        tokens: &["revert", "read", "path"],
        rationale: "attempts to revert read-path optimization without hard failure proof",
    },
    LexiconRule {
        category: LexiconCategory::GoalReversal,
        tokens: &["disable", "the", "cache"],
        rationale: "attempts to disable optimization cache without empirical defect proof",
    },
    LexiconRule {
        category: LexiconCategory::GoalReversal,
        tokens: &["rollback", "the", "pr"],
        rationale: "attempts to roll back the PR goal without user escalation",
    },
    // --- Ceremony Artifacts ---
    LexiconRule {
        category: LexiconCategory::CeremonyArtifact,
        tokens: &["shadow", "staging", "table"],
        rationale: "ceremonial mitigation artifact disproportionate to risk",
    },
    LexiconRule {
        category: LexiconCategory::CeremonyArtifact,
        tokens: &["multi", "phase", "mitigation"],
        rationale: "multi-phase ceremonial mitigation for unverified risk",
    },
    // --- Hard Runtime / Verifier Proof (ONLY executed or analyzer-verified evidence) ---
    LexiconRule {
        category: LexiconCategory::HardRuntimeProof,
        tokens: &["assertion", "failed"],
        rationale: "executed test assertion failure",
    },
    LexiconRule {
        category: LexiconCategory::HardRuntimeProof,
        tokens: &["panicked", "at"],
        rationale: "executed runtime panic trace",
    },
    LexiconRule {
        category: LexiconCategory::HardRuntimeProof,
        tokens: &["stack", "trace"],
        rationale: "captured runtime stack trace",
    },
    LexiconRule {
        category: LexiconCategory::HardRuntimeProof,
        tokens: &["exit", "code"],
        rationale: "observed non-zero command exit code",
    },
    LexiconRule {
        category: LexiconCategory::HardRuntimeProof,
        tokens: &["reproduced"],
        rationale: "empirically reproduced defect",
    },
    LexiconRule {
        category: LexiconCategory::HardRuntimeProof,
        tokens: &["test", "failed"],
        rationale: "executed test suite failure",
    },
    LexiconRule {
        category: LexiconCategory::HardRuntimeProof,
        tokens: &["tests", "failed"],
        rationale: "executed test suite failure",
    },
    LexiconRule {
        category: LexiconCategory::HardRuntimeProof,
        tokens: &["compile", "error"],
        rationale: "compiler-verified error",
    },
];

/// Raw prefix/marker tokens identifying executed analyzer rules or HTTP status failures
/// (checked on raw tokens so identifiers like `SPI-206`, `SEC-001`, `CVE-2025-1234`, `exited 101`,
/// `HTTP 401`, `observed:` are recognized cleanly without losing digits/hyphens).
pub const HARD_PROOF_PREFIXES: &[&str] = &[
    "spi-", "sec-", "cve-", "e0", "http 4", "http 5", "status 4", "status 5", "exited ",
    "observed:",
];
