// [LAYER: PLUMBING]
//! Pure deterministic helpers for seamless Studio Projects detection, auto-titling,
//! Team Builder proposal extraction, and natural-language launch confirmation.

use crate::plumbing::json_repair::repair_json_string;
use serde_json::Value;

const DIRECT_CHAT_EXCLUSION_PREFIXES: &[&str] = &[
    "what is",
    "what's",
    "who is",
    "where is",
    "when is",
    "why does",
    "how do i",
    "explain ",
    "define ",
    "translate ",
    "summarize ",
    "run tests",
    "git status",
    "check status",
    "fix this typo",
    "hello",
    "hi ",
    "hey ",
    "thanks",
    "thank you",
];

const EXPLICIT_PROJECT_PHRASES: &[&str] = &[
    "start a project",
    "new project",
    "in-house agency",
    "inhouse agency",
    "assemble a team",
    "build a team",
    "team builder",
    "pitch deck",
    "go-to-market",
    "go to market",
    "business plan",
    "marketing plan",
    "marketing campaign",
    "launch campaign",
    "brand identity",
    "product launch",
    "event plan",
    "content strategy",
    "design system",
    "full-stack",
    "full stack",
    "end-to-end",
    "end to end",
    "from scratch",
];

const BROAD_CREATION_VERBS: &[&str] = &[
    "build ",
    "launch ",
    "create ",
    "design ",
    "plan ",
    "develop ",
    "produce ",
    "architect ",
    "organize ",
    "prepare ",
    "put together ",
    "help me start ",
    "help me build ",
    "help me launch ",
    "help me plan ",
    "help me create ",
    "help me design ",
];

const MULTI_DELIVERABLE_SIGNALS: &[&str] = &[
    "brand",
    "website",
    "landing page",
    "campaign",
    "app",
    "application",
    "platform",
    "roadmap",
    "strategy",
    "report",
    "research",
    "proposal",
    "deck",
    "newsletter",
    "podcast",
    "course",
    "curriculum",
    "onboarding",
    "storefront",
    "ecommerce",
    "e-commerce",
    "workflow",
    "agency",
    "company",
    "startup",
    "product",
    "event",
    "video",
    "portfolio",
    "documentation",
];

const LAUNCH_APPROVAL_PHRASES: &[&str] = &[
    "looks good, go",
    "looks good go",
    "looks great, go",
    "launch team",
    "launch the team",
    "launch it",
    "start the team",
    "go ahead",
    "let's do it",
    "lets do it",
    "let's go",
    "lets go",
    "approved",
    "approve",
    "ship it",
    "yes, proceed",
    "yes proceed",
    "yes, launch",
    "yes launch",
    "yes, start",
    "yes start",
    "sounds good, start",
    "sounds good, go",
    "execute",
    "kick it off",
    "kick off",
];

const LAUNCH_REVISION_GUARDS: &[&str] = &[
    "but ",
    "except ",
    "change ",
    "instead",
    "wait",
    "hold on",
    "not yet",
    "don't",
    "dont",
    "drop ",
    "remove ",
    "add ",
    "actually",
    "before we",
    "?",
];

/// Returns `true` when an initial Direct Chat prompt has agency-scale / multi-deliverable scope
/// that should be seamlessly promoted into a contained Project session for back-and-forth
/// deliberation before any action is coordinated.
pub fn should_auto_promote_to_project(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.len() < 18 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if EXPLICIT_PROJECT_PHRASES.iter().any(|p| lower.contains(p)) {
        return true;
    }
    if DIRECT_CHAT_EXCLUSION_PREFIXES
        .iter()
        .any(|p| lower == p.trim() || lower.starts_with(p))
    {
        return false;
    }
    let word_count = trimmed.split_whitespace().count();
    let has_creation_verb = BROAD_CREATION_VERBS.iter().any(|v| lower.contains(v));
    let deliverable_hits = MULTI_DELIVERABLE_SIGNALS
        .iter()
        .filter(|s| lower.contains(*s))
        .count();
    if has_creation_verb && deliverable_hits >= 2 {
        return true;
    }
    if has_creation_verb && deliverable_hits >= 1 && word_count >= 9 {
        return true;
    }
    if deliverable_hits >= 2 && word_count >= 12 {
        return true;
    }
    false
}

/// Derives a concise, human-friendly project title (max ~42 chars) from an initial user prompt
/// so zero "Name your project" modal is ever required.
pub fn derive_project_title(prompt: &str) -> String {
    let first_line = prompt
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("New Project");
    let mut cleaned = first_line.to_string();
    let fillers = [
        "please ",
        "can you ",
        "could you ",
        "help me ",
        "i want to ",
        "i need to ",
        "i'd like to ",
        "we need to ",
        "let's ",
        "lets ",
        "start a project to ",
        "start a project for ",
        "new project: ",
        "new project ",
    ];
    loop {
        let lower = cleaned.to_ascii_lowercase();
        let mut stripped = false;
        for f in fillers {
            if lower.starts_with(f) {
                cleaned = cleaned[f.len()..].trim_start().to_string();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    let words: Vec<&str> = cleaned
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'')))
        .filter(|w| !w.is_empty())
        .take(5)
        .collect();
    if words.is_empty() {
        return "New Project".to_string();
    }
    let mut title = words.join(" ");
    if let Some(first) = title.get(0..1).map(|s| s.to_ascii_uppercase()) {
        if title.is_char_boundary(1) {
            title.replace_range(0..1, &first);
        }
    }
    if title.chars().count() > 42 {
        let truncated: String = title.chars().take(41).collect();
        return format!("{}…", truncated.trim_end());
    }
    title
}

/// Returns `true` when a user's reply to a proposed Team Builder brief is a clear go-ahead
/// (and does not contain revision/question qualifiers).
pub fn is_user_launch_approval(prompt: &str) -> bool {
    let lower = prompt.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.len() > 80 {
        return false;
    }
    if LAUNCH_REVISION_GUARDS.iter().any(|g| lower.contains(g)) {
        return false;
    }
    if matches!(lower.as_str(), "go" | "yes" | "yep" | "yeah" | "ok" | "okay" | "lgtm" | "start" | "launch") {
        return true;
    }
    LAUNCH_APPROVAL_PHRASES.iter().any(|p| lower.contains(p))
}

/// Parsed proposal emitted by MAJO Team Builder inside `<project_proposal>...</project_proposal>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedProjectProposal {
    pub title: Option<String>,
    pub brief: String,
    pub team: Vec<(String, String, Vec<String>)>,
    pub cleaned_reply: String,
}

/// Strips any `<project_proposal>...</project_proposal>` tag block (even malformed/unclosed)
/// so internal machine-readable markup never leaks into human-facing chat bubbles.
pub fn strip_project_proposal_tags(reply: &str) -> String {
    let start_tag = "<project_proposal>";
    let end_tag = "</project_proposal>";
    let Some(start) = reply.find(start_tag) else {
        return reply.to_string();
    };
    let before = reply[..start].trim_end();
    let after = reply[start + start_tag.len()..]
        .find(end_tag)
        .map(|rel_end| reply[start + start_tag.len() + rel_end + end_tag.len()..].trim_start())
        .unwrap_or("");
    match (before.is_empty(), after.is_empty()) {
        (true, true) => String::new(),
        (false, true) => before.to_string(),
        (true, false) => after.to_string(),
        (false, false) => format!("{before}\n\n{after}"),
    }
}

fn strip_code_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest
            .find('\n')
            .map(|idx| &rest[idx + 1..])
            .unwrap_or(rest);
        return after_lang
            .trim()
            .strip_suffix("```")
            .unwrap_or(after_lang)
            .trim();
    }
    trimmed
}

/// Extracts an optional `<project_proposal>{...}</project_proposal>` JSON block from a Team Builder
/// assistant reply (tolerating markdown code fences and minor JSON syntax defects via
/// `repair_json_string`) and strips the raw tag block from the human-facing reply text.
pub fn extract_project_proposal(reply: &str) -> Option<ParsedProjectProposal> {
    let start_tag = "<project_proposal>";
    let end_tag = "</project_proposal>";
    let start = reply.find(start_tag)?;
    let body_start = start + start_tag.len();
    let end = reply[body_start..].find(end_tag)? + body_start;
    let raw_json = strip_code_fences(&reply[body_start..end]);
    let parsed: Value = serde_json::from_str(raw_json)
        .or_else(|_| serde_json::from_str(&repair_json_string(raw_json)))
        .ok()?;
    let brief = parsed
        .get("brief")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let title = parsed
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut team = Vec::new();
    if let Some(arr) = parsed.get("team").and_then(Value::as_array) {
        for item in arr.iter().take(8) {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let role = item
                .get("role")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("Project specialist");
            if let Some(name) = name {
                let skills = item
                    .get("skills")
                    .and_then(Value::as_array)
                    .map(|s| {
                        s.iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .take(6)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                team.push((name.to_string(), role.to_string(), skills));
            }
        }
    }
    if brief.is_empty() && team.is_empty() {
        return None;
    }
    let stripped = strip_project_proposal_tags(reply);
    let cleaned_reply = if stripped.is_empty() {
        brief.clone()
    } else {
        stripped
    };
    Some(ParsedProjectProposal {
        title,
        brief,
        team,
        cleaned_reply,
    })
}
