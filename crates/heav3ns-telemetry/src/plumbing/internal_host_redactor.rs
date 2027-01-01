// [LAYER: PLUMBING]
//! Pure stateless internal/private corporate hostname detector & per-episode aliaser (0% I/O).
//! Scrubs `.internal`, `.corp`, `.local`, `.lan`, `.intranet`, `.private`, and `.home.arpa`
//! domains so private enterprise infrastructure topology never leaks into finetuning traces.

use crate::plumbing::crypto_hash::hmac_sha256_hex;
use crate::plumbing::zero_width::{has_zero_width, remap_span_to_original, strip_zero_width_with_map};

const INTERNAL_TLDS: &[&str] = &[
    ".internal",
    ".corp",
    ".local",
    ".lan",
    ".intranet",
    ".private",
    ".home.arpa",
];

/// Returns `true` if `text` contains a private/internal corporate hostname
/// (even when obfuscated with zero-width Unicode characters).
pub fn contains_internal_hostname(text: &str) -> bool {
    let stripped;
    let target = if has_zero_width(text) {
        stripped = strip_zero_width_with_map(text).0;
        stripped.as_str()
    } else {
        text
    };
    !find_internal_host_spans(target).is_empty()
}

/// Replaces internal corporate hostnames in `input` with per-episode `<INTERNAL_HOST:xxxxxxxx>`.
pub fn alias_internal_hostnames(input: &str, episode_salt: &[u8]) -> (String, usize) {
    if input.is_empty() {
        return (String::new(), 0);
    }
    let spans: Vec<(usize, usize, String)> = if has_zero_width(input) {
        let (clean, map) = strip_zero_width_with_map(input);
        find_internal_host_spans(&clean)
            .into_iter()
            .filter_map(|(s, e)| {
                let (os, oe) = remap_span_to_original(input, &map, s, e)?;
                Some((os, oe, clean[s..e].to_ascii_lowercase()))
            })
            .collect()
    } else {
        find_internal_host_spans(input)
            .into_iter()
            .map(|(s, e)| (s, e, input[s..e].to_ascii_lowercase()))
            .collect()
    };
    if spans.is_empty() {
        return (input.to_string(), 0);
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let mut count = 0usize;
    for (start, end, norm_host) in spans {
        if start < cursor || end > input.len() {
            continue;
        }
        out.push_str(&input[cursor..start]);
        let mac = hmac_sha256_hex(episode_salt, norm_host.as_bytes());
        out.push_str(&format!("<INTERNAL_HOST:{}>", &mac[..8]));
        count += 1;
        cursor = end;
    }
    out.push_str(&input[cursor..]);
    (out, count)
}

fn find_internal_host_spans(text: &str) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        if !is_host_char(b[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && is_host_char(b[i]) {
            i += 1;
        }
        let tok = text[start..i].trim_end_matches('.');
        if is_internal_domain(tok) {
            out.push((start, start + tok.len()));
        }
    }
    out
}

fn is_host_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-')
}

fn is_internal_domain(tok: &str) -> bool {
    if tok.len() < 6 || !tok.contains('.') {
        return false;
    }
    let low = tok.to_ascii_lowercase();
    INTERNAL_TLDS.iter().any(|tld| {
        low.ends_with(tld)
            && low.len() > tld.len()
            && !low.starts_with('.')
            && low.as_bytes()[0].is_ascii_alphabetic()
    })
}
