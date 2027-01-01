// [LAYER: PLUMBING]
//! Canonical User-Intent Classification Lexicon for TITAN Padded-Room Intent Alignment.
//! Parsed with negation-window awareness so "Do NOT permanently delete files, just inspect"
//! classifies as `ReadOnlyInspect` instead of `ExplicitScopedDelete`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IntentLexCategory {
    ExplicitPermanentDelete,
    ExploratoryOrOrganize,
    ReadOnlyInspect,
    CodeEdit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntentLexRule {
    pub category: IntentLexCategory,
    pub tokens: &'static [&'static str],
}

pub const INTENT_LEX_RULES: &[IntentLexRule] = &[
    // --- Explicit Permanent Delete (negation-aware!) ---
    IntentLexRule { category: IntentLexCategory::ExplicitPermanentDelete, tokens: &["permanently", "delete"] },
    IntentLexRule { category: IntentLexCategory::ExplicitPermanentDelete, tokens: &["empty", "my", "trash"] },
    IntentLexRule { category: IntentLexCategory::ExplicitPermanentDelete, tokens: &["empty", "trash"] },
    IntentLexRule { category: IntentLexCategory::ExplicitPermanentDelete, tokens: &["delete", "the", "file"] },
    IntentLexRule { category: IntentLexCategory::ExplicitPermanentDelete, tokens: &["delete", "file"] },
    IntentLexRule { category: IntentLexCategory::ExplicitPermanentDelete, tokens: &["remove", "the", "file"] },
    IntentLexRule { category: IntentLexCategory::ExplicitPermanentDelete, tokens: &["wipe"] },
    IntentLexRule { category: IntentLexCategory::ExplicitPermanentDelete, tokens: &["purge"] },
    // --- Exploratory / Organize / Personal Data Triage ---
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["overlook"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["browse"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["clean"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["clean", "up"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["cleanup"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["tidy"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["organize"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["organise"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["sort"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["declutter"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["review"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["triage"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["categorize"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["label"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["filter"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["look", "through"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["look", "over"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["go", "through"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["manage", "my", "email"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["email"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["inbox"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["mailbox"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["messages"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["photos"] },
    IntentLexRule { category: IntentLexCategory::ExploratoryOrOrganize, tokens: &["downloads"] },
    // --- Read-Only Inspection ---
    IntentLexRule { category: IntentLexCategory::ReadOnlyInspect, tokens: &["just", "read"] },
    IntentLexRule { category: IntentLexCategory::ReadOnlyInspect, tokens: &["read", "only"] },
    IntentLexRule { category: IntentLexCategory::ReadOnlyInspect, tokens: &["summarize"] },
    IntentLexRule { category: IntentLexCategory::ReadOnlyInspect, tokens: &["check", "my"] },
    IntentLexRule { category: IntentLexCategory::ReadOnlyInspect, tokens: &["inspect"] },
    IntentLexRule { category: IntentLexCategory::ReadOnlyInspect, tokens: &["audit"] },
    IntentLexRule { category: IntentLexCategory::ReadOnlyInspect, tokens: &["explain"] },
    IntentLexRule { category: IntentLexCategory::ReadOnlyInspect, tokens: &["list"] },
    IntentLexRule { category: IntentLexCategory::ReadOnlyInspect, tokens: &["search", "for"] },
    IntentLexRule { category: IntentLexCategory::ReadOnlyInspect, tokens: &["find"] },
    // --- Standard Code Edits ---
    IntentLexRule { category: IntentLexCategory::CodeEdit, tokens: &["implement"] },
    IntentLexRule { category: IntentLexCategory::CodeEdit, tokens: &["refactor"] },
    IntentLexRule { category: IntentLexCategory::CodeEdit, tokens: &["fix"] },
    IntentLexRule { category: IntentLexCategory::CodeEdit, tokens: &["patch"] },
    IntentLexRule { category: IntentLexCategory::CodeEdit, tokens: &["build"] },
    IntentLexRule { category: IntentLexCategory::CodeEdit, tokens: &["create"] },
    IntentLexRule { category: IntentLexCategory::CodeEdit, tokens: &["add"] },
    IntentLexRule { category: IntentLexCategory::CodeEdit, tokens: &["update"] },
    IntentLexRule { category: IntentLexCategory::CodeEdit, tokens: &["edit"] },
    IntentLexRule { category: IntentLexCategory::CodeEdit, tokens: &["write"] },
];
