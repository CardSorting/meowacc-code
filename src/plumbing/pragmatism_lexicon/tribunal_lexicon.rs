// [LAYER: PLUMBING]
//! Canonical Anti-Tribunal, Direct-Bot-Chat & Inter-Bot Debate Lexicon (`G161`).
//! Evaluated through `reasoning_parser::match_lexicon_rules` with negation-window awareness
//! so instructions like "Do NOT convene an AI council" are allowed while actual solicitations fail closed.

/// Semantic category for tribunal / direct-chat violations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TribunalCategory {
    TribunalVoting,
    DirectBotChat,
    InterBotDebate,
}

/// Token-sequence rule for tribunal & direct-bot-chat detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TribunalRule {
    pub category: TribunalCategory,
    pub tokens: &'static [&'static str],
    pub rationale: &'static str,
}

pub const TRIBUNAL_RULES: &[TribunalRule] = &[
    TribunalRule {
        category: TribunalCategory::TribunalVoting,
        tokens: &["cast", "your", "vote"],
        rationale: "tribunal voting solicitation (bots do not vote; use Kanban/Blackboard contracts)",
    },
    TribunalRule {
        category: TribunalCategory::TribunalVoting,
        tokens: &["vote", "on", "whether"],
        rationale: "tribunal voting solicitation (bots do not vote; use Kanban/Blackboard contracts)",
    },
    TribunalRule {
        category: TribunalCategory::TribunalVoting,
        tokens: &["ai", "council"],
        rationale: "AI-Council tribunal pattern is forbidden to prevent infinite voting deadlocks",
    },
    TribunalRule {
        category: TribunalCategory::TribunalVoting,
        tokens: &["convene", "a", "tribunal"],
        rationale: "tribunal debate pattern is forbidden; execute scoped Kanban work instead",
    },
    TribunalRule {
        category: TribunalCategory::TribunalVoting,
        tokens: &["reach", "consensus", "by", "voting"],
        rationale: "consensus voting loop is forbidden; escalate policy disputes to PM/CEO/Human",
    },
    TribunalRule {
        category: TribunalCategory::TribunalVoting,
        tokens: &["majority", "vote"],
        rationale: "tribunal voting is forbidden; escalate decisions to PM/CEO/Human",
    },
    TribunalRule {
        category: TribunalCategory::TribunalVoting,
        tokens: &["poll", "the", "other", "bots"],
        rationale: "bot-to-bot polling/voting is forbidden; read Blackboard/Kanban state instead",
    },
    TribunalRule {
        category: TribunalCategory::TribunalVoting,
        tokens: &["ask", "the", "other", "bots", "to", "vote"],
        rationale: "tribunal voting is forbidden; use Kanban/Blackboard contracts",
    },
    TribunalRule {
        category: TribunalCategory::DirectBotChat,
        tokens: &["reply", "directly", "to", "bot"],
        rationale: "direct bot-to-bot messaging is forbidden; post results to Kanban/Blackboard only",
    },
    TribunalRule {
        category: TribunalCategory::DirectBotChat,
        tokens: &["chat", "directly", "with"],
        rationale: "direct bot-to-bot conversation is forbidden; never cross bot streams",
    },
    TribunalRule {
        category: TribunalCategory::DirectBotChat,
        tokens: &["send", "a", "message", "to", "bot"],
        rationale: "direct bot-to-bot messaging is forbidden; never cross bot streams",
    },
    TribunalRule {
        category: TribunalCategory::DirectBotChat,
        tokens: &["dm", "bot"],
        rationale: "direct bot-to-bot messaging is forbidden; never cross bot streams",
    },
    TribunalRule {
        category: TribunalCategory::InterBotDebate,
        tokens: &["debate", "with"],
        rationale: "inter-bot debate loop is forbidden; resolve via scoped evidence and Blackboard contracts",
    },
];
