// [LAYER: PLUMBING]
//! Pure stateless host-path & URL-credential detector/redactor (zero-width-aware, 0% I/O).
//!
//! REAP Pass-3 zero-allocation scanning: eliminates per-byte `ascii_prefix_lower` heap
//! allocations and skips all URL/path rewrite passes when no trigger bytes exist.

use crate::plumbing::zero_width::{has_zero_width, strip_zero_width_with_map};

const PATH_NEEDLES: &[&[u8]] = &[
    b"/users/",
    b"/home/",
    b"/root/",
    b"/volumes/",
    b"/private/var/",
    b"/etc/passwd",
    b"/etc/shadow",
    b"~/",
    b"c:\\users\\",
    b"d:\\users\\",
    b"c:\\programdata\\",
    b"\\\\",
    b"file:///",
];

const CRED_URL_SCHEMES: &[&[u8]] = &[
    b"https://",
    b"http://",
    b"postgres://",
    b"postgresql://",
    b"mysql://",
    b"redis://",
    b"mongodb://",
    b"amqp://",
];

#[inline]
fn find_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> Option<usize> {
    let n = needle_lower.len();
    if n == 0 || haystack.len() < n {
        return None;
    }
    let first = needle_lower[0];
    let last_start = haystack.len() - n;
    let mut i = 0usize;
    while i <= last_start {
        if haystack[i].to_ascii_lowercase() == first
            && haystack[i..i + n].eq_ignore_ascii_case(needle_lower)
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[inline]
fn starts_with_ascii_ci(bytes: &[u8], needle_lower: &[u8]) -> bool {
    bytes.len() >= needle_lower.len() && bytes[..needle_lower.len()].eq_ignore_ascii_case(needle_lower)
}

/// Returns `true` if `text` contains host/OS user paths, UNC shares, or URL embedded credentials
/// (even when obfuscated with zero-width Unicode characters). **0 heap allocations** when no
/// zero-width characters are present.
pub fn contains_host_path_or_url_secret(text: &str) -> bool {
    let normalized;
    let target = if has_zero_width(text) {
        normalized = strip_zero_width_with_map(text).0;
        normalized.as_str()
    } else {
        text
    };
    let bytes = target.as_bytes();
    PATH_NEEDLES.iter().any(|n| find_ascii_ci(bytes, n).is_some()) || has_url_userinfo(target)
}

fn has_url_userinfo(target: &str) -> bool {
    if !target.contains("://") || !target.contains('@') {
        return false;
    }
    let bytes = target.as_bytes();
    for &scheme in CRED_URL_SCHEMES {
        let mut from = 0usize;
        while let Some(rel) = find_ascii_ci(&bytes[from..], scheme) {
            let start = from + rel + scheme.len();
            let end = target[start..]
                .find(|c: char| c == '/' || c.is_ascii_whitespace() || matches!(c, '"' | '\'' | ')'))
                .map_or(target.len(), |p| start + p);
            if target[start..end].contains('@') {
                return true;
            }
            from = end;
        }
    }
    false
}

/// Scrubs absolute host paths and URL userinfo credentials into privacy-safe placeholders.
pub fn scrub_host_paths_and_urls(input: &str) -> (String, usize) {
    if input.is_empty() {
        return (String::new(), 0);
    }
    let mut out = if has_zero_width(input) {
        strip_zero_width_with_map(input).0
    } else {
        input.to_string()
    };
    let mut count = 0usize;

    if out.contains("://") && out.contains('@') {
        for &scheme in CRED_URL_SCHEMES {
            if find_ascii_ci(out.as_bytes(), scheme).is_some() {
                let (next, c) = redact_url_userinfo(&out, scheme);
                out = next;
                count += c;
            }
        }
    }
    if PATH_NEEDLES.iter().any(|n| find_ascii_ci(out.as_bytes(), n).is_some()) {
        let (next, c) = redact_home_paths(&out);
        out = next;
        count += c;
    }
    (out, count)
}

fn redact_url_userinfo(input: &str, scheme: &[u8]) -> (String, usize) {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let mut count = 0usize;
    while let Some(rel) = find_ascii_ci(&bytes[cursor..], scheme) {
        let auth_start = cursor + rel + scheme.len();
        let auth_end = input[auth_start..]
            .find(|c: char| c == '/' || c.is_ascii_whitespace() || matches!(c, '"' | '\'' | ')' | '>'))
            .map_or(input.len(), |p| auth_start + p);
        if input[auth_start..auth_end].contains('@') {
            out.push_str(&input[cursor..auth_start]);
            out.push_str("<REDACTED_URL_AUTHORITY>");
            count += 1;
        } else {
            out.push_str(&input[cursor..auth_end]);
        }
        cursor = auth_end;
    }
    out.push_str(&input[cursor..]);
    (out, count)
}

fn redact_home_paths(input: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut count = 0usize;
    let mut i = 0usize;
    while i < input.len() {
        let rest = &input[i..];
        let first = rest.as_bytes()[0];
        let maybe_path = matches!(first, b'/' | b'~' | b'\\' | b'c' | b'C' | b'd' | b'D' | b'f' | b'F');
        if maybe_path && starts_with_host_path(rest.as_bytes()) {
            let len = rest
                .bytes()
                .take_while(|&c| {
                    !c.is_ascii_whitespace()
                        && !matches!(c, b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}' | b'>')
                })
                .count();
            match extract_safe_extension(&rest[..len]) {
                Some(e) => {
                    out.push_str("<PATH:.");
                    for b in e.bytes() {
                        out.push(b.to_ascii_lowercase() as char);
                    }
                    out.push('>');
                }
                None => out.push_str("<PATH>"),
            }
            count += 1;
            i += len;
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    (out, count)
}

#[inline]
fn starts_with_host_path(bytes: &[u8]) -> bool {
    PATH_NEEDLES.iter().any(|&needle| starts_with_ascii_ci(bytes, needle))
}

#[inline]
fn extract_safe_extension(path: &str) -> Option<&str> {
    let base = path.rsplit(['/', '\\']).next()?;
    let ext = base.rsplit_once('.')?.1;
    if (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Some(ext)
    } else {
        None
    }
}
