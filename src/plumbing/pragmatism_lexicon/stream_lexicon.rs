// [LAYER: PLUMBING]
//! Canonical Stream-Failure Classification Lexicon (`G184`).
//! Separates permanent policy/governor/auth rejections (NEVER retried as transient) from genuine
//! transient transport hiccups (EOF, TCP reset, rate-limit, 502/503/504, network timeout).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamFailureCategory {
    PermanentPolicyOrGovernor,
    TransientTransport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamFailureRule {
    pub category: StreamFailureCategory,
    pub tokens: &'static [&'static str],
}

pub const STREAM_FAILURE_RULES: &[StreamFailureRule] = &[
    // --- Permanent Policy / Governor Terminations (MUST NEVER trigger transient retries!) ---
    StreamFailureRule { category: StreamFailureCategory::PermanentPolicyOrGovernor, tokens: &["idle", "stall", "timeout"] },
    StreamFailureRule { category: StreamFailureCategory::PermanentPolicyOrGovernor, tokens: &["runaway", "wall", "clock"] },
    StreamFailureRule { category: StreamFailureCategory::PermanentPolicyOrGovernor, tokens: &["titan", "firewall"] },
    StreamFailureRule { category: StreamFailureCategory::PermanentPolicyOrGovernor, tokens: &["internal", "doc", "dump", "blocked"] },
    StreamFailureRule { category: StreamFailureCategory::PermanentPolicyOrGovernor, tokens: &["pm", "scope", "violation"] },
    StreamFailureRule { category: StreamFailureCategory::PermanentPolicyOrGovernor, tokens: &["tenant", "card", "ownership", "denied"] },
    StreamFailureRule { category: StreamFailureCategory::PermanentPolicyOrGovernor, tokens: &["gui", "control", "denied"] },
    // --- Genuine Transient Stream / Network / Provider Hiccups ---
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["premature", "stream", "eof"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["unexpected", "eof"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["connection", "reset"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["broken", "pipe"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["timed", "out"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["timeout"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["rate", "limit"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["429"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["502"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["503"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["504"] },
    StreamFailureRule { category: StreamFailureCategory::TransientTransport, tokens: &["temporarily", "unavailable"] },
];
