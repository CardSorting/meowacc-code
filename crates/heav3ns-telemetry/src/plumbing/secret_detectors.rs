// [LAYER: PLUMBING]
//! Pure stateless generic secret-assignment scanner & Shannon entropy primitive (0% I/O).
//! Replaces narrow hardcoded key lists by detecting ANY identifier containing secret/credential
//! semantics (`*secret*`, `*token*`, `*passwd*`, `*password*`, `*pwd*`, `*api_key*`, `*apikey*`,
//! `*credential*`, `*private_key*`, `*signing_key*`, `*auth_key*`) assigned a high-entropy value.

use crate::plumbing::match_types::SecretMatch;
use crate::plumbing::secret_patterns::{
    scan_auth_headers, scan_jwts, scan_pem_blocks, scan_prefixed_tokens,
};
use crate::plumbing::zero_width::{has_zero_width, remap_span_to_original, strip_zero_width_with_map};

const SECRET_KEY_ROOTS: &[&str] = &[
    "secret",
    "token",
    "password",
    "passwd",
    "pwd",
    "api_key",
    "apikey",
    "credential",
    "private_key",
    "signing_key",
    "auth_key",
    "database_url",
    "cookie",
];

/// Scans `text` for credentials, tokens, PEM blocks, JWTs, auth headers, and generic
/// high-entropy secret assignments — defeating zero-width Unicode smuggling.
pub fn find_secret_matches(text: &str) -> Vec<SecretMatch> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    if has_zero_width(text) {
        let (clean, map) = strip_zero_width_with_map(text);
        let mut inner = Vec::new();
        run_all_secret_scans(&clean, &mut inner);
        for m in inner {
            if let Some((start, end)) = remap_span_to_original(text, &map, m.start, m.end) {
                found.push(SecretMatch { start, end, kind: m.kind });
            }
        }
    } else {
        run_all_secret_scans(text, &mut found);
    }
    dedup_secrets(found)
}

/// Computes Shannon entropy (bits per byte) of an ASCII token.
pub fn shannon_entropy_bits(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let mut counts = [0u32; 256];
    for &b in s.as_bytes() {
        counts[b as usize] += 1;
    }
    let len = s.len() as f64;
    let mut entropy = 0.0f64;
    for &c in &counts {
        if c > 0 {
            let p = c as f64 / len;
            entropy -= p * p.log2();
        }
    }
    entropy
}

fn run_all_secret_scans(text: &str, out: &mut Vec<SecretMatch>) {
    scan_pem_blocks(text, out);
    scan_prefixed_tokens(text, out);
    scan_jwts(text, out);
    scan_auth_headers(text, out);
    scan_generic_secret_assignments(text, out);
}

/// Generic `KEY = VALUE` / `"key": "value"` scanner covering ALL env/JSON secret naming variants
/// (including `AWS_SECRET_ACCESS_KEY`, `CLOUDFLARE_API_TOKEN`, `PGPASSWORD`, `JWT_SECRET`, etc.).
fn scan_generic_secret_assignments(text: &str, out: &mut Vec<SecretMatch>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !is_ident_char(b[i]) {
            i += 1;
            continue;
        }
        let k_start = i;
        while i < b.len() && is_ident_char(b[i]) {
            i += 1;
        }
        let key_low = text[k_start..i].to_ascii_lowercase();
        if !is_sensitive_key_name(&key_low) {
            continue;
        }
        if let Some((vs, ve)) = extract_assigned_value(text, i) {
            let cand = &text[vs..ve];
            if is_high_entropy_secret_value(cand) {
                out.push(SecretMatch {
                    start: vs,
                    end: ve,
                    kind: "high_entropy_secret",
                });
                i = ve;
            }
        }
    }
}

fn is_ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')
}

fn is_sensitive_key_name(key_low: &str) -> bool {
    !key_low.starts_with("redacted_") && SECRET_KEY_ROOTS.iter().any(|r| key_low.contains(r))
}

fn extract_assigned_value(text: &str, after_key: usize) -> Option<(usize, usize)> {
    let rest = &text[after_key..];
    let skip = rest
        .bytes()
        .take_while(|&c| matches!(c, b' ' | b'\t' | b':' | b'=' | b'"' | b'\''))
        .count();
    if !rest[..skip].bytes().any(|c| c == b':' || c == b'=') {
        return None;
    }
    let vs = after_key + skip;
    let vl = text[vs..]
        .bytes()
        .take_while(|&c| {
            !c.is_ascii_whitespace() && !matches!(c, b'"' | b'\'' | b',' | b';' | b'}' | b')' | b'>')
        })
        .count();
    (vl >= 16).then_some((vs, vs + vl))
}

fn is_high_entropy_secret_value(cand: &str) -> bool {
    let safe = cand.starts_with("[REDACTED")
        || cand.starts_with("<REDACTED")
        || cand.starts_with("kch://")
        || cand.starts_with("env:")
        || cand.starts_with("${");
    !safe && shannon_entropy_bits(cand) >= 3.3
}

fn dedup_secrets(mut items: Vec<SecretMatch>) -> Vec<SecretMatch> {
    items.sort_by_key(|m| (m.start, std::cmp::Reverse(m.end)));
    let mut out: Vec<SecretMatch> = Vec::with_capacity(items.len());
    for m in items {
        if out.last().is_some_and(|prev| m.start < prev.end) {
            continue;
        }
        out.push(m);
    }
    out
}
