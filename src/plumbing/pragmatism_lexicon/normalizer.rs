// [LAYER: PLUMBING]
//! Shared anti-evasion text normalizer, Unicode confusable folder, path-safe clause splitter,
//! comma-bounded tokenizer, clause-scoped negation engine, and token-sequence matcher powering
//! all 12 domain lexicons in `src/plumbing/pragmatism_lexicon/`.

use crate::plumbing::pragmatism_lexicon::lexicon_tables::NEGATION_TOKENS;

/// Folds common Unicode confusables (fullwidth ASCII `U+FF01..=U+FF5E`, Cyrillic/Greek
/// Latin lookalikes, smart apostrophes, dashes, and Unicode spaces) into canonical ASCII.
pub fn fold_confusable_char(ch: char) -> char {
    match ch {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32((ch as u32) - 0xFEE0).unwrap_or(ch),
        '\u{00A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{3000}' => ' ',
        '\u{2018}' | '\u{2019}' | '\u{2032}' => '\'',
        '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2212}' => '-',
        // Cyrillic & Greek lowercase/uppercase Latin homoglyphs
        '\u{0430}' | '\u{03B1}' => 'a',
        '\u{0410}' | '\u{0391}' => 'A',
        '\u{0435}' | '\u{03B5}' => 'e',
        '\u{0415}' | '\u{0395}' => 'E',
        '\u{043E}' | '\u{03BF}' => 'o',
        '\u{041E}' | '\u{039F}' => 'O',
        '\u{0440}' | '\u{03C1}' => 'p',
        '\u{0420}' | '\u{03A1}' => 'P',
        '\u{0441}' => 'c',
        '\u{0421}' => 'C',
        '\u{0443}' => 'y',
        '\u{0445}' | '\u{03C7}' => 'x',
        '\u{0425}' | '\u{03A7}' => 'X',
        '\u{0456}' | '\u{03B9}' => 'i',
        '\u{0406}' | '\u{0399}' => 'I',
        '\u{041C}' | '\u{039C}' => 'M',
        '\u{041D}' | '\u{0397}' => 'H',
        '\u{041A}' | '\u{039A}' => 'K',
        '\u{0422}' | '\u{03A4}' => 'T',
        '\u{0412}' | '\u{0392}' => 'B',
        other => other,
    }
}

/// Strips invisible zero-width and soft-hyphen obfuscation characters (`\u{200B}`, `\u{200C}`,
/// `\u{200D}`, `\u{FEFF}`, `\u{00AD}`, `\u{2060}`) and folds Unicode confusables into ASCII.
pub fn strip_invisible_evasion_chars(raw: &str) -> String {
    raw.chars()
        .filter(|c| {
            !matches!(
                c,
                '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{00AD}' | '\u{2060}'
            )
        })
        .map(fold_confusable_char)
        .collect()
}

/// Normalizes text for space-collapsed, confusable-folded, zero-width-free matching.
pub fn normalize_evasion_collapsed(raw: &str) -> String {
    strip_invisible_evasion_chars(raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Splits text into clauses on newlines, `;`, `?`, `!`, `—`, and sentence-ending `. `
/// without breaking file paths (`src/read.rs:42`) or numeric versions (`1.1.15`).
pub fn split_into_clauses(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut i = 0usize;
    while i < n {
        let ch = chars[i];
        let is_sentence_dot = ch == '.'
            && i + 1 < n
            && chars[i + 1].is_whitespace()
            && !(i > 0 && chars[i - 1].is_ascii_digit() && i <= 2);
        if matches!(ch, '\n' | ';' | '?' | '!' | '—') || is_sentence_dot {
            let s = current.trim();
            if !s.is_empty() {
                out.push(s.to_string());
            }
            current.clear();
        } else {
            current.push(ch);
        }
        i += 1;
    }
    let tail = current.trim();
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    out
}

/// Tokenizes a clause into lowercase word tokens preserving comma sub-boundaries (`","`)
/// so negation windows never bleed across `"No, hypothetical race"`.
pub fn tokenize_words(clause: &str) -> Vec<String> {
    let cleaned = strip_invisible_evasion_chars(clause);
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in cleaned.chars() {
        if ch.is_ascii_alphanumeric() || ch == '\'' {
            cur.push(ch.to_ascii_lowercase());
        } else {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
            if ch == ',' {
                tokens.push(",".to_string());
            }
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

/// Checks local negation within 3 tokens before `match_start` (terminated by `,`) and
/// clause-scoped imperative prohibitions propagating across `or`/`nor` within the same
/// comma-free span (e.g. `"Do NOT convene an AI council or debate with bots"`).
pub fn has_preceding_negation(tokens: &[String], match_start: usize) -> bool {
    let window_start = match_start.saturating_sub(3);
    for tok in tokens[window_start..match_start].iter().rev() {
        if tok == "," {
            return false;
        }
        if NEGATION_TOKENS.contains(&tok.as_str()) {
            return true;
        }
    }
    let mut span_start = match_start;
    while span_start > 0 && tokens[span_start - 1] != "," {
        span_start -= 1;
    }
    let span = &tokens[span_start..match_start];
    let has_clause_prohibition = matches!(
        span.first().map(String::as_str),
        Some("never" | "dont" | "don't" | "cannot")
    ) || matches!(
        (span.first().map(String::as_str), span.get(1).map(String::as_str)),
        (Some("do" | "must" | "should" | "can"), Some("not" | "never"))
    );
    has_clause_prohibition && span.iter().any(|t| t == "or" || t == "nor")
}

/// Matches a token sequence inside `tokens`, skipping intra-phrase commas cleanly.
pub fn find_token_sequence(tokens: &[String], seq: &[&str]) -> Option<usize> {
    if seq.is_empty() || seq.len() > tokens.len() {
        return None;
    }
    'outer: for start in 0..tokens.len() {
        if tokens[start] == "," {
            continue;
        }
        let mut ti = start;
        for expected in seq {
            while ti < tokens.len() && tokens[ti] == "," {
                ti += 1;
            }
            if ti >= tokens.len() || tokens[ti] != *expected {
                continue 'outer;
            }
            ti += 1;
        }
        return Some(start);
    }
    None
}

/// Counts explicit numbered plan steps (`1.`, `2.`, ..., `Step 1`, `Step 2`) in a brief.
pub fn count_numbered_plan_steps(text: &str) -> usize {
    let mut count = 0usize;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let low = line.to_ascii_lowercase();
        let is_step_prefix = low.starts_with("step ")
            && low[5..].chars().next().is_some_and(|c| c.is_ascii_digit());
        let is_num_dot = line
            .split_once('.')
            .or_else(|| line.split_once(')'))
            .is_some_and(|(num, rest)| {
                !num.is_empty()
                    && num.len() <= 2
                    && num.chars().all(|c| c.is_ascii_digit())
                    && rest.starts_with(' ')
            });
        if is_step_prefix || is_num_dot {
            count += 1;
        }
    }
    count
}
