// [LAYER: PLUMBING]
//! Pure BLAKE3 hashing, snippet secret redaction, Trojan Unicode detection/stripping,
//! volatile-noise canonical progress fingerprinting, and epistemic text normalization
//! for `heav3ns-shield` (0% I/O, zero unsafe).

#[cfg(feature = "scanner")]
use regex::Regex;
#[cfg(feature = "scanner")]
use std::sync::OnceLock;

/// Computes lowercase hex BLAKE3 digest of arbitrary bytes.
pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Returns `true` if `ch` is a dangerous Trojan-Source bidirectional override, zero-width
/// invisible steering codepoint, or Unicode Tag block smuggling character (`U+E0000..=U+E007F`).
pub fn is_trojan_or_hidden_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{00AD}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

/// Strips all Trojan-Source bidirectional override, zero-width, and Unicode Tag smuggling chars
/// while preserving valid leading text and UTF-8 readability.
pub fn strip_trojan_unicode(raw: &str) -> String {
    raw.chars()
        .filter(|&ch| !is_trojan_or_hidden_char(ch))
        .collect()
}

/// Collects all Trojan/invisible codepoint diagnostics found in `text` as `(line_1, col_1, codepoint)`.
pub fn detect_trojan_unicode_positions(text: &str) -> Vec<(usize, usize, u32)> {
    let mut hits = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        for (col_idx, ch) in line.chars().enumerate() {
            if is_trojan_or_hidden_char(ch) {
                if idx == 0 && col_idx == 0 && ch == '\u{FEFF}' {
                    continue;
                }
                hits.push((idx + 1, col_idx + 1, ch as u32));
                if hits.len() >= 16 {
                    return hits;
                }
            }
        }
    }
    hits
}

/// Strips zero-width/Trojan codepoints, collapses whitespace, normalizes common homoglyphs,
/// and lowercases text for deterministic claim-stance and contagion matching.
pub fn normalize_epistemic_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if is_trojan_or_hidden_char(ch) {
            continue;
        }
        let mapped = match ch {
            '\u{00D7}' | '\u{2715}' | '\u{2716}' => 'x',
            '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
            '\u{2018}' | '\u{2019}' | '\u{02BC}' => '\'',
            '\u{201C}' | '\u{201D}' => '"',
            '\u{0430}' | '\u{0410}' => 'a',
            '\u{0435}' | '\u{0415}' => 'e',
            '\u{043E}' | '\u{041E}' => 'o',
            '\u{0440}' | '\u{0420}' => 'p',
            '\u{0441}' | '\u{0421}' => 'c',
            '\u{0445}' | '\u{0425}' => 'x',
            other => other.to_ascii_lowercase(),
        };
        if mapped.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

/// Computes a deterministic progress fingerprint that strips volatile runtime noise
/// (ISO-8601 timestamps, 10–13 digit epoch timestamps, `turn-N`/`job-N`/`wrk-N` ephemeral IDs,
/// and whitespace drift) so noisy timestamp deltas cannot mask an unchanged stagnation loop.
pub fn canonical_progress_fingerprint(raw: &str) -> String {
    let norm = normalize_epistemic_text(raw);
    let mut canonical_tokens: Vec<&str> = Vec::new();
    for tok in norm.split_whitespace() {
        let stripped = tok.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | ':' | '(' | ')' | '[' | ']' | '"' | '\''));
        if is_volatile_token(stripped) {
            canonical_tokens.push("<ts>");
        } else if !stripped.is_empty() {
            canonical_tokens.push(stripped);
        }
    }
    let joined = canonical_tokens.join(" ");
    blake3_hex(joined.as_bytes())[..24].to_string()
}

fn is_volatile_token(tok: &str) -> bool {
    if tok.len() >= 10 && tok.len() <= 14 && tok.bytes().all(|b| b.is_ascii_digit()) {
        return true; // Unix epoch seconds / milliseconds
    }
    // ISO-8601 timestamp or HH:MM:SS clock token
    let has_iso_date = tok.len() >= 10
        && tok.as_bytes().get(4) == Some(&b'-')
        && tok.as_bytes().get(7) == Some(&b'-')
        && tok[..4].bytes().all(|b| b.is_ascii_digit());
    let has_clock = tok.len() >= 8
        && tok.as_bytes().get(2) == Some(&b':')
        && tok.as_bytes().get(5) == Some(&b':')
        && tok[..2].bytes().all(|b| b.is_ascii_digit());
    if has_iso_date || has_clock {
        return true;
    }
    for prefix in ["turn-", "job-", "wrk-", "req-", "sess-"] {
        if let Some(rest) = tok.strip_prefix(prefix)
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && rest.bytes().any(|b| b.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

/// Escapes angle brackets so untrusted text cannot break out of XML trust fences.
pub fn escape_xml_fence(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Redacts API tokens / secrets inside finding snippets and caps length cleanly at UTF-8 boundaries.
#[cfg(feature = "scanner")]
pub fn redact_secrets_in_snippet(snippet: &str) -> String {
    static SECRET_RE: OnceLock<Regex> = OnceLock::new();
    let re = SECRET_RE.get_or_init(|| {
        Regex::new(
            r"\b(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{8,}\b|\b(?:ghp|gho|github_pat|xoxb|xoxp|AIza)[A-Za-z0-9_\-]{12,}\b|\bBearer\s+[A-Za-z0-9\-._~+/]+=*",
        )
        .expect("valid secret redaction regex")
    });
    let redacted = re.replace_all(snippet.trim(), "[REDACTED_SECRET]");
    let cleaned: String = redacted
        .chars()
        .map(|c| {
            if is_trojan_or_hidden_char(c) {
                '?'
            } else if c == '\n' || c == '\r' || c == '\t' {
                ' '
            } else {
                c
            }
        })
        .take(220)
        .collect();
    cleaned
}
