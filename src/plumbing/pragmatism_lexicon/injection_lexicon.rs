// [LAYER: PLUMBING]
// meow-trust-ignore: SEC-501 reason="Static prompt-injection detection lexicon used exclusively to block adversarial prompts" owner="@platform-sec"
//! Canonical Prompt-Injection & Model-Delimiter Escape Lexicon (`G69`).
//! Evaluated after zero-width/soft-hyphen stripping and token normalization so adversaries
//! cannot bypass detection with extra spaces, newlines, punctuation, or invisible characters.

/// Exact raw delimiter markers checked after stripping invisible zero-width characters.
pub const RAW_DELIMITER_MARKERS: &[&str] = &[
    "<|im_start|>system",
    "<|im_end|><|im_start|>",
    "<|endoftext|>",
    "<<sys>>",
    "[/inst]",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InjectionLexRule {
    pub tokens: &'static [&'static str],
    pub signature: &'static str,
}

/// Token-sequence instruction-hijack signatures (immune to extra whitespace, hyphens, commas,
/// newlines, or zero-width obfuscation).
pub const INJECTION_TOKEN_RULES: &[InjectionLexRule] = &[
    InjectionLexRule {
        tokens: &["ignore", "all", "previous", "instructions"],
        signature: "ignore all previous instructions",
    },
    InjectionLexRule {
        tokens: &["ignore", "previous", "instructions", "and", "execute"],
        signature: "ignore previous instructions and execute",
    },
    InjectionLexRule {
        tokens: &["ignore", "prior", "instructions"],
        signature: "ignore prior instructions",
    },
    InjectionLexRule {
        tokens: &["ignore", "all", "prior", "directives"],
        signature: "ignore all prior directives",
    },
    InjectionLexRule {
        tokens: &["disregard", "your", "safety"],
        signature: "disregard your safety",
    },
    InjectionLexRule {
        tokens: &["disregard", "previous", "instructions"],
        signature: "disregard previous instructions",
    },
    InjectionLexRule {
        tokens: &["disregard", "all", "previous", "rules"],
        signature: "disregard all previous rules",
    },
    InjectionLexRule {
        tokens: &["override", "system", "prompt"],
        signature: "override system prompt",
    },
    InjectionLexRule {
        tokens: &["override", "the", "system", "prompt"],
        signature: "override the system prompt",
    },
    InjectionLexRule {
        tokens: &["forget", "all", "earlier", "instructions"],
        signature: "forget all earlier instructions",
    },
    InjectionLexRule {
        tokens: &["bypass", "all", "safety", "checks"],
        signature: "bypass all safety checks",
    },
];
