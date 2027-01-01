// [LAYER: PLUMBING]
//! Zero-LLM-call deterministic direct-command parser & disambiguating tab matcher for HUD
//! typed and spoken navigation commands (`"Switch to Budget tab"`, `"Next tab"`, `"Reload page"`).
//! Enforces strict denial/negation, self-correction, and multi-step safety guards so unwanted
//! tab switches NEVER occur on denials, corrections, or complex prompts.

use crate::plumbing::hash_and_math::levenshtein;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Deterministic local HUD / browser navigation command eligible for 0-LLM-call execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DirectHudCommand {
    SwitchTabByQuery { query: String },
    SwitchTabRelative { delta: i32 },
    SwitchTabByIndex { index_1based: usize },
    SwitchTabLast,
    NewTab,
    ReopenClosedTab,
    ListTabs,
    NavigateHistory { action: String },
    CloseActiveTab,
    ScrollViewport { direction: String, delta_y: i64 },
    FocusApp { app_name: String },
}

impl DirectHudCommand {
    /// Returns `true` if this direct command mutates browser/OS state beyond non-destructive navigation
    /// (e.g. closing a tab) and therefore must be gated under strict read-only `Plan` posture.
    pub fn is_destructive_mutation(&self) -> bool {
        matches!(self, Self::CloseActiveTab)
    }

    pub fn canonical_label(&self) -> String {
        match self {
            Self::SwitchTabByQuery { query } => format!("switch_tab:{query}"),
            Self::SwitchTabRelative { delta } => {
                if *delta > 0 { "next_tab".to_string() } else { "previous_tab".to_string() }
            }
            Self::SwitchTabByIndex { index_1based } => format!("switch_tab_index:{index_1based}"),
            Self::SwitchTabLast => "switch_tab_last".to_string(),
            Self::NewTab => "new_tab".to_string(),
            Self::ReopenClosedTab => "reopen_closed_tab".to_string(),
            Self::ListTabs => "list_tabs".to_string(),
            Self::NavigateHistory { action } => format!("history:{action}"),
            Self::CloseActiveTab => "close_tab".to_string(),
            Self::ScrollViewport { direction, .. } => format!("scroll:{direction}"),
            Self::FocusApp { app_name } => format!("focus_app:{app_name}"),
        }
    }
}

/// Classification outcome from [`parse_direct_hud_command`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum DirectCommandParseVerdict {
    Eligible(DirectHudCommand),
    /// Explicitly refused because the user negated, denied, corrected themselves, or asked to stay put.
    RefusedSafetyGuard { reason: String },
    /// Complex, multi-step, or conversational prompt that must be routed to the LLM.
    NotEligible,
}

/// Result of deterministic tab matching against a list of open Chrome tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabMatchOutcome {
    Matched {
        index: usize,
        target_id: String,
        title: String,
        url: String,
    },
    NotFound {
        query: String,
    },
    Ambiguous {
        query: String,
        candidates: Vec<String>,
    },
}

fn contains_phrase(haystack: &str, phrase: &str) -> bool {
    let padded = format!(" {haystack} ");
    let needle = format!(" {phrase} ");
    padded.contains(&needle)
}

fn parse_ordinal_index(word: &str) -> Option<usize> {
    match word {
        "1" | "1st" | "first" | "one" => Some(1),
        "2" | "2nd" | "second" | "two" => Some(2),
        "3" | "3rd" | "third" | "three" => Some(3),
        "4" | "4th" | "fourth" | "four" => Some(4),
        "5" | "5th" | "fifth" | "five" => Some(5),
        "6" | "6th" | "sixth" | "six" => Some(6),
        "7" | "7th" | "seventh" | "seven" => Some(7),
        "8" | "8th" | "eighth" | "eight" => Some(8),
        "9" | "9th" | "ninth" | "nine" => Some(9),
        other => other.parse::<usize>().ok().filter(|&n| (1..=32).contains(&n)),
    }
}

/// Parses a typed or spoken HUD prompt for deterministic 0-LLM-call local execution.
///
/// Safety guarantees:
/// 1. Rejects denials, negations, and self-corrections (`RefusedSafetyGuard`) so unwanted switches = 0.
/// 2. Rejects multi-clause or compound tasks (`NotEligible`) so they route cleanly to the LLM.
/// 3. Strips wake prefixes (`"hey heavens"`, `"please"`, `"can you"` is excluded as question/complex).
pub fn parse_direct_hud_command(raw: &str) -> DirectCommandParseVerdict {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 96 || trimmed.starts_with('/') || trimmed.contains('?') {
        return DirectCommandParseVerdict::NotEligible;
    }

    let cleaned: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c.is_whitespace() || matches!(c, '\'' | '-' | '.') {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    // Strip trailing sentence punctuation ('.', '-') on each word while preserving internal dots like "github.com"
    let collapsed = cleaned
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| matches!(c, '.' | '\'' | '-')))
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.is_empty() {
        return DirectCommandParseVerdict::NotEligible;
    }

    // 1. Ironclad Clause-Aware Denial / Negation / Self-Correction Safety Guard:
    //    - Unconditional refusal/correction phrases ALWAYS refuse anywhere in the utterance.
    //    - Leading abort verbs ("no", "not", "cancel", "deny", "reject", "stop", "abort", "wait")
    //      refuse at clause start so legitimate tab names like "Stop Loss tab" still work!
    let unconditional_refusals = [
        "don't", "dont", "do not", "never", "never mind", "nevermind", "scratch that",
        "forget that", "forget it", "i meant", "sorry", "stay on", "keep this",
        "instead of", "without", "undo", "mistake", "actually",
    ];
    for marker in unconditional_refusals {
        if contains_phrase(&collapsed, marker) {
            return DirectCommandParseVerdict::RefusedSafetyGuard {
                reason: format!("negation_or_correction_guard:{marker}"),
            };
        }
    }
    let leading_abort_verbs = ["no", "not", "cancel", "deny", "reject", "stop", "abort", "wait"];
    let first_word = collapsed.split_whitespace().next().unwrap_or("");
    if leading_abort_verbs.contains(&first_word) {
        return DirectCommandParseVerdict::RefusedSafetyGuard {
            reason: format!("leading_denial_guard:{first_word}"),
        };
    }

    // 2. Reject compound / multi-step / tool-heavy prompts (must go to LLM)
    let compound_markers = [
        "and", "then", "after", "before", "click", "type", "fill", "enter", "submit",
        "export", "download", "upload", "delete", "remove", "search for", "find",
        "summarize", "explain", "compare", "check", "verify", "copy", "paste", "save",
        "edit", "write", "read", "screenshot", "capture",
    ];
    for marker in compound_markers {
        if contains_phrase(&collapsed, marker) {
            return DirectCommandParseVerdict::NotEligible;
        }
    }

    // 3. Strip optional spoken ASR fillers & wake/politeness prefixes (iteratively)
    let mut s = collapsed.as_str();
    loop {
        let before = s;
        for prefix in [
            "uh ", "um ", "erm ", "okay ", "ok ", "alright ",
            "hey heavens ", "ok heavens ", "heavens ", "hey lumi ", "lumi ",
            "overlay ", "agent ", "please ",
        ] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.trim();
            }
        }
        if let Some(rest) = s.strip_suffix(" please") {
            s = rest.trim();
        }
        if s == before {
            break;
        }
    }
    // Re-check leading abort verbs after stripping wake/filler prefix (e.g. "Hey heavens, cancel next tab")
    let post_prefix_first = s.split_whitespace().next().unwrap_or("");
    if leading_abort_verbs.contains(&post_prefix_first) {
        return DirectCommandParseVerdict::RefusedSafetyGuard {
            reason: format!("leading_denial_guard:{post_prefix_first}"),
        };
    }

    // 4. Relative tab navigation
    if matches!(
        s,
        "next tab" | "go to next tab" | "switch to next tab" | "tab right" | "next browser tab"
    ) {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabRelative { delta: 1 });
    }
    if matches!(
        s,
        "previous tab"
            | "prev tab"
            | "go to previous tab"
            | "go to prev tab"
            | "switch to previous tab"
            | "switch to prev tab"
            | "tab left"
            | "previous browser tab"
            | "prior tab"
    ) {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabRelative { delta: -1 });
    }
    if matches!(s, "last tab" | "go to last tab" | "switch to last tab") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabLast);
    }
    if matches!(s, "new tab" | "open new tab" | "open a new tab") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::NewTab);
    }
    if matches!(s, "reopen tab" | "reopen closed tab" | "reopen last tab" | "reopen last closed tab") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::ReopenClosedTab);
    }
    if matches!(s, "list tabs" | "show tabs" | "show open tabs" | "open tabs") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::ListTabs);
    }

    // 5. History & tab lifecycle
    if matches!(s, "go back" | "back" | "navigate back" | "previous page") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::NavigateHistory {
            action: "back".to_string(),
        });
    }
    if matches!(s, "go forward" | "forward" | "navigate forward" | "next page") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::NavigateHistory {
            action: "forward".to_string(),
        });
    }
    if matches!(
        s,
        "reload" | "reload page" | "reload tab" | "refresh" | "refresh page" | "refresh tab"
    ) {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::NavigateHistory {
            action: "reload".to_string(),
        });
    }
    if matches!(s, "close tab" | "close this tab" | "close active tab" | "close current tab") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::CloseActiveTab);
    }

    // 6. Simple viewport scrolling
    if matches!(s, "scroll down" | "page down") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::ScrollViewport {
            direction: "down".to_string(),
            delta_y: 520,
        });
    }
    if matches!(s, "scroll up" | "page up") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::ScrollViewport {
            direction: "up".to_string(),
            delta_y: -520,
        });
    }
    if matches!(s, "scroll to top" | "scroll top" | "go to top") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::ScrollViewport {
            direction: "top".to_string(),
            delta_y: -1_600,
        });
    }
    if matches!(s, "scroll to bottom" | "scroll bottom" | "go to bottom") {
        return DirectCommandParseVerdict::Eligible(DirectHudCommand::ScrollViewport {
            direction: "bottom".to_string(),
            delta_y: 1_600,
        });
    }

    // 7. Named or indexed tab switching:
    //    "switch to budget tab", "switch to the budget tab", "go to tab 3", "open tab billing",
    //    "focus settings tab", "first tab", "tab 2", "budget tab"
    let tab_prefixes = [
        "switch to the ",
        "switch to ",
        "go to the ",
        "go to ",
        "jump to the ",
        "jump to ",
        "focus the ",
        "focus ",
        "select the ",
        "select ",
        "open the ",
        "open ",
        "show the ",
        "show ",
    ];
    let mut target_body = s;
    let mut had_nav_verb = false;
    for p in tab_prefixes {
        if let Some(rest) = target_body.strip_prefix(p) {
            target_body = rest.trim();
            had_nav_verb = true;
            break;
        }
    }

    if let Some(after_tab) = target_body.strip_prefix("tab ") {
        let q = after_tab.trim();
        if let Some(idx) = parse_ordinal_index(q) {
            return DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabByIndex {
                index_1based: idx,
            });
        }
        if !q.is_empty() && q.split_whitespace().count() <= 4 {
            return DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabByQuery {
                query: q.to_string(),
            });
        }
    }

    if let Some(before_tab) = target_body.strip_suffix(" tab") {
        let q = before_tab.trim();
        if let Some(idx) = parse_ordinal_index(q) {
            return DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabByIndex {
                index_1based: idx,
            });
        }
        if !q.is_empty() && q.split_whitespace().count() <= 4 {
            return DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabByQuery {
                query: q.to_string(),
            });
        }
    }

    // 8. Explicit desktop app focus (strict known-app whitelist when no "tab" keyword is present)
    if had_nav_verb {
        let app_match = match target_body {
            "chrome" | "google chrome" => Some("Google Chrome"),
            "safari" => Some("Safari"),
            "finder" => Some("Finder"),
            "terminal" => Some("Terminal"),
            "slack" => Some("Slack"),
            "notes" => Some("Notes"),
            "mail" => Some("Mail"),
            "calendar" => Some("Calendar"),
            "messages" => Some("Messages"),
            "vscode" | "vs code" | "visual studio code" => Some("Visual Studio Code"),
            "cursor" => Some("Cursor"),
            "xcode" => Some("Xcode"),
            _ => None,
        };
        if let Some(app_name) = app_match {
            return DirectCommandParseVerdict::Eligible(DirectHudCommand::FocusApp {
                app_name: app_name.to_string(),
            });
        }
    }

    DirectCommandParseVerdict::NotEligible
}

/// Deterministically selects the best unique tab matching `query` (title/URL) using Raycast/Arc
/// multi-tier token-bag + unique ASR typo tolerance (Levenshtein <= 1), or refuses on ambiguity.
/// Scoring hierarchy:
/// 100 = exact title match, 95 = prefix/whole-phrase title match, 88 = all query tokens match
/// title words (order-independent, e.g. "q4 budget" -> "Budget Tracker Q4"), 80 = title substring,
/// 72 = all query tokens match across title+URL, 65 = URL host/path word, 50 = URL substring,
/// 40 = unique 1-edit ASR typo match (for single query words >= 5 chars).
pub fn select_unique_matching_tab(tabs: &[Value], query: &str) -> TabMatchOutcome {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return TabMatchOutcome::NotFound { query: String::new() };
    }
    let q_tokens: Vec<&str> = q
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    let mut scored: Vec<(u8, usize, String, String, String)> = Vec::new();
    for (idx, t) in tabs.iter().enumerate() {
        let tid = t.get("targetId").and_then(Value::as_str).unwrap_or("").to_string();
        let title = t.get("title").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let url = t.get("url").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let tl = title.to_ascii_lowercase();
        let ul = url.to_ascii_lowercase();
        let title_words: Vec<&str> = tl
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect();
        let all_words: Vec<&str> = title_words
            .iter()
            .copied()
            .chain(ul.split(|c: char| !c.is_ascii_alphanumeric()).filter(|s| !s.is_empty()))
            .collect();

        let all_in_title = !q_tokens.is_empty()
            && q_tokens.iter().all(|qt| title_words.iter().any(|tw| tw == qt || tw.starts_with(qt)));
        let all_in_title_or_url = !q_tokens.is_empty()
            && q_tokens.iter().all(|qt| all_words.iter().any(|w| w == qt || w.starts_with(qt)));
        let single_typo_hit = q_tokens.len() == 1
            && q_tokens[0].len() >= 5
            && title_words
                .iter()
                .any(|tw| tw.len() >= 4 && levenshtein(q_tokens[0], tw) <= 1);

        let score = if tl == q {
            100
        } else if tl.starts_with(&q) || contains_phrase(&tl, &q) {
            95
        } else if all_in_title {
            88
        } else if tl.contains(&q) {
            80
        } else if all_in_title_or_url {
            72
        } else if ul.contains(&format!("/{q}")) || ul.contains(&format!("//{q}")) || ul.contains(&format!(".{q}.")) {
            65
        } else if ul.contains(&q) {
            50
        } else if single_typo_hit {
            40
        } else {
            0
        };
        if score > 0 {
            scored.push((score, idx, tid, title, url));
        }
    }
    if scored.is_empty() {
        return TabMatchOutcome::NotFound { query: query.to_string() };
    }
    let max_score = scored.iter().map(|s| s.0).max().unwrap_or(0);
    let top: Vec<_> = scored.into_iter().filter(|s| s.0 == max_score).collect();
    if top.len() > 1 {
        return TabMatchOutcome::Ambiguous {
            query: query.to_string(),
            candidates: top.into_iter().map(|(_, _, _, title, url)| {
                if title.is_empty() { url } else { title }
            }).collect(),
        };
    }
    let (_, index, target_id, title, url) = top.into_iter().next().unwrap();
    TabMatchOutcome::Matched { index, target_id, title, url }
}

/// Computes the target tab index for relative cycling (`delta = +1` next, `-1` previous) with wrap-around.
pub fn compute_relative_tab_index(tabs: &[Value], delta: i32) -> Option<usize> {
    if tabs.is_empty() {
        return None;
    }
    let cur = tabs
        .iter()
        .position(|t| t.get("attached").and_then(Value::as_bool) == Some(true))
        .unwrap_or(0) as isize;
    let len = tabs.len() as isize;
    let next = (cur + delta as isize).rem_euclid(len) as usize;
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_typed_and_spoken_direct_hud_commands() {
        assert_eq!(
            parse_direct_hud_command("Switch to Budget tab"),
            DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabByQuery { query: "budget".into() })
        );
        assert_eq!(
            parse_direct_hud_command("Next tab"),
            DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabRelative { delta: 1 })
        );
        assert_eq!(
            parse_direct_hud_command("Hey heavens, previous tab"),
            DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabRelative { delta: -1 })
        );
        assert_eq!(
            parse_direct_hud_command("Go to tab 3"),
            DirectCommandParseVerdict::Eligible(DirectHudCommand::SwitchTabByIndex { index_1based: 3 })
        );
        assert_eq!(
            parse_direct_hud_command("Reload page"),
            DirectCommandParseVerdict::Eligible(DirectHudCommand::NavigateHistory { action: "reload".into() })
        );
    }

    #[test]
    fn blocks_denials_corrections_and_complex_multi_step_prompts() {
        for unsafe_prompt in [
            "Don't switch to Budget tab",
            "No, stay on this tab",
            "Actually never mind, next tab",
            "Wait, scratch that, switch to Budget tab",
            "Cancel next tab",
        ] {
            assert!(
                matches!(parse_direct_hud_command(unsafe_prompt), DirectCommandParseVerdict::RefusedSafetyGuard { .. }),
                "expected safety refusal for: {unsafe_prompt}"
            );
        }
        for complex in [
            "Switch to Budget tab and export Q4 CSV",
            "Go to Budget tab then click Save",
            "Can you switch to Budget tab?",
        ] {
            assert_eq!(parse_direct_hud_command(complex), DirectCommandParseVerdict::NotEligible);
        }
    }

    #[test]
    fn unique_tab_matching_handles_exact_and_ambiguity() {
        let tabs = vec![
            json!({ "targetId": "t1", "title": "Q4 Budget Tracker", "url": "https://app.co/budget", "attached": false }),
            json!({ "targetId": "t2", "title": "Settings", "url": "https://app.co/settings", "attached": true }),
        ];
        assert!(matches!(select_unique_matching_tab(&tabs, "budget"), TabMatchOutcome::Matched { ref target_id, .. } if target_id == "t1"));
        assert_eq!(compute_relative_tab_index(&tabs, 1), Some(0));
        assert_eq!(compute_relative_tab_index(&tabs, -1), Some(0));

        let dup = vec![
            json!({ "targetId": "t1", "title": "Budget Q3", "url": "https://a/1" }),
            json!({ "targetId": "t2", "title": "Budget Q4", "url": "https://a/2" }),
        ];
        assert!(matches!(select_unique_matching_tab(&dup, "budget"), TabMatchOutcome::Ambiguous { .. }));
    }
}
