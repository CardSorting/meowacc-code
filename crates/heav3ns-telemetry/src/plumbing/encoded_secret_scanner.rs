// [LAYER: PLUMBING]
//! Pure stateless encoded-secret scanner (0% I/O): defeats URL query secrets,
//! percent-encoding, `\u00XX`/`\xXX` backslash-escaping, hex encoding, and Base64 smuggling.

use crate::plumbing::codec_decode::{
    decode_base64_utf8, decode_hex_utf8, percent_decode_ascii, unescape_backslash_ascii,
};
use crate::plumbing::host_path_redactor::contains_host_path_or_url_secret;
use crate::plumbing::internal_host_redactor::contains_internal_hostname;
use crate::plumbing::match_types::SecretMatch;
use crate::plumbing::pii_detectors::find_pii_matches;
use crate::plumbing::query_secret_scanner::scan_url_query_secrets;
use crate::plumbing::secret_detectors::{find_secret_matches, shannon_entropy_bits};

/// Scans `text` for encoded secrets across query params, percent, backslash-escape, hex, and Base64.
pub fn find_encoded_secret_matches(text: &str) -> Vec<SecretMatch> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    scan_url_query_secrets(text, &mut found);
    scan_escaped_and_percent_leaks(text, &mut found);
    scan_base64_and_hex_leaks(text, &mut found);
    dedup_matches(found)
}

fn scan_escaped_and_percent_leaks(text: &str, out: &mut Vec<SecretMatch>) {
    if !text.contains('%') && !text.contains("\\u") && !text.contains("\\x") {
        return;
    }
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if is_tok_sep(b[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && !is_tok_sep(b[i]) {
            i += 1;
        }
        let tok = &text[start..i];
        if tok.contains('%') && tok.len() >= 10 {
            let dec1 = percent_decode_ascii(tok);
            let dec = if dec1.contains('%') {
                percent_decode_ascii(&dec1)
            } else {
                dec1
            };
            if dec != tok && contains_any_leak(&dec) {
                out.push(SecretMatch { start, end: i, kind: "percent_encoded_leak" });
                continue;
            }
        }
        if (tok.contains("\\u") || tok.contains("\\x")) && tok.len() >= 12 {
            let dec1 = unescape_backslash_ascii(tok);
            let dec = if dec1.contains('%') {
                percent_decode_ascii(&dec1)
            } else {
                dec1
            };
            if dec != tok && contains_any_leak(&dec) {
                out.push(SecretMatch { start, end: i, kind: "unicode_escaped_leak" });
            }
        }
    }
}

fn scan_base64_and_hex_leaks(text: &str, out: &mut Vec<SecretMatch>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !is_b64_char(b[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && is_b64_char(b[i]) {
            i += 1;
        }
        let tok = &text[start..i];
        if !(24..=512).contains(&tok.len()) {
            continue;
        }
        if tok.len() >= 32 && tok.len() % 2 == 0 && tok.bytes().all(|c| c.is_ascii_hexdigit()) {
            if let Some(decoded) = decode_hex_utf8(tok) {
                if contains_any_leak(&decoded) {
                    out.push(SecretMatch { start, end: i, kind: "hex_encoded_leak" });
                    continue;
                }
            }
        }
        if shannon_entropy_bits(tok) >= 3.2 {
            if let Some(decoded) = decode_base64_utf8(tok) {
                if contains_any_leak(&decoded) {
                    out.push(SecretMatch { start, end: i, kind: "base64_encoded_leak" });
                }
            }
        }
    }
}

fn contains_any_leak(decoded: &str) -> bool {
    !find_secret_matches(decoded).is_empty()
        || !find_pii_matches(decoded).is_empty()
        || contains_host_path_or_url_secret(decoded)
        || contains_internal_hostname(decoded)
}

fn is_tok_sep(c: u8) -> bool {
    c.is_ascii_whitespace() || matches!(c, b'"' | b'\'' | b'<' | b'>' | b')')
}

fn is_b64_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=' | b'-' | b'_')
}

fn dedup_matches(mut items: Vec<SecretMatch>) -> Vec<SecretMatch> {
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
