// [LAYER: PLUMBING]
//! Pure stateless URL query-string credential scanner (0% I/O).

use crate::plumbing::match_types::SecretMatch;
use crate::plumbing::zero_width::{has_zero_width, remap_span_to_original, strip_zero_width_with_map};

const SENSITIVE_QUERY_KEYS: &[&str] = &[
    "api_key=",
    "apikey=",
    "access_token=",
    "auth_token=",
    "refresh_token=",
    "token=",
    "secret=",
    "client_secret=",
    "password=",
    "passwd=",
    "sig=",
    "signature=",
    "x-amz-signature=",
    "x-amz-security-token=",
    "key=",
];

/// Scans `text` for sensitive URL query parameters (`?api_key=...`, `&token=...`, `&X-Amz-Signature=...`),
/// defeating zero-width Unicode obfuscation inside parameter names or values.
pub fn scan_url_query_secrets(text: &str, out: &mut Vec<SecretMatch>) {
    if has_zero_width(text) {
        let (clean, map) = strip_zero_width_with_map(text);
        let mut inner = Vec::new();
        scan_query_inner(&clean, &mut inner);
        for m in inner {
            if let Some((start, end)) = remap_span_to_original(text, &map, m.start, m.end) {
                out.push(SecretMatch { start, end, kind: m.kind });
            }
        }
    } else {
        scan_query_inner(text, out);
    }
}

fn scan_query_inner(text: &str, out: &mut Vec<SecretMatch>) {
    let low = text.to_ascii_lowercase();
    for &key in SENSITIVE_QUERY_KEYS {
        let mut from = 0;
        while let Some(rel) = low[from..].find(key) {
            let pos = from + rel;
            let left_ok = pos > 0 && matches!(low.as_bytes()[pos - 1], b'?' | b'&' | b';');
            let vs = pos + key.len();
            let vl = text[vs..]
                .bytes()
                .take_while(|&c| {
                    !c.is_ascii_whitespace() && !matches!(c, b'&' | b'#' | b'"' | b'\'' | b')' | b'>')
                })
                .count();
            if left_ok && vl >= 8 {
                let val = &text[vs..vs + vl];
                if !val.starts_with("<REDACTED") && !val.starts_with("[REDACTED") {
                    out.push(SecretMatch { start: vs, end: vs + vl, kind: "url_query_secret" });
                }
            }
            from = vs + vl.max(1);
        }
    }
}
