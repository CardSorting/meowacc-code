// [LAYER: PLUMBING]
//! Pure stateless email & obfuscated-email PII detectors (0% I/O).

use crate::plumbing::match_types::PiiMatch;

pub fn scan_emails(text: &str, out: &mut Vec<PiiMatch>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if is_email_delim(b[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && !is_email_delim(b[i]) {
            i += 1;
        }
        let raw = &text[start..i];
        let (off, rest) = if raw.len() > 7 && raw[..7].eq_ignore_ascii_case("mailto:") {
            (7, &raw[7..])
        } else {
            (0, raw)
        };
        let core = rest.split('?').next().unwrap_or(rest).trim_end_matches(['.', '!', ':']);
        if let Some((local, dom)) = core.split_once('@') {
            if is_real_email(local, dom) && !core.contains("://") {
                out.push(PiiMatch {
                    start: start + off,
                    end: start + off + core.len(),
                    kind: "email",
                });
            }
        }
    }
}

pub fn scan_obfuscated_emails(text: &str, out: &mut Vec<PiiMatch>) {
    let low = text.to_ascii_lowercase();
    for marker in [" [at] ", " (at) ", "[at]", "(at)"] {
        let mut from = 0;
        while let Some(rel) = low[from..].find(marker) {
            let at = from + rel;
            let ls = text[..at]
                .rfind(|c: char| {
                    c.is_ascii_whitespace()
                        || matches!(c, '<' | '(' | '[' | '"' | '\'' | '=' | ':' | ';' | ',')
                })
                .map_or(0, |p| p + 1);
            let ds = at + marker.len();
            let de = text[ds..]
                .find(['\n', '\r', ',', ';', '>', '"', '\''])
                .map_or(text.len(), |p| ds + p);
            let local = text[ls..at].trim();
            let dom_norm = text[ds..de]
                .trim()
                .replace(" [dot] ", ".")
                .replace(" (dot) ", ".")
                .replace("[dot]", ".")
                .replace("(dot)", ".");
            let dom_first = dom_norm.split_whitespace().next().unwrap_or("");
            if !local.is_empty() && !local.contains(' ') && is_real_email(local, dom_first) {
                out.push(PiiMatch { start: ls, end: de, kind: "email_obfuscated" });
            }
            from = ds;
        }
    }
}

fn is_email_delim(c: u8) -> bool {
    c.is_ascii_whitespace()
        || matches!(
            c,
            b'"' | b'\'' | b'<' | b'>' | b',' | b';' | b'(' | b')' | b'[' | b']'
        )
}

fn is_real_email(local: &str, domain: &str) -> bool {
    let ld = domain.to_ascii_lowercase();
    let ok_local = !local.is_empty()
        && !local.eq_ignore_ascii_case("git")
        && !local.eq_ignore_ascii_case("noreply")
        && !local.eq_ignore_ascii_case("no-reply")
        && !local.eq_ignore_ascii_case("types")
        && local
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'+' | b'-'));
    let ok_dom = domain.contains('.')
        && !matches!(ld.as_str(), "example.com" | "example.org" | "example.net" | "localhost")
        && domain
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|c| c.is_ascii_alphabetic()))
        && domain
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'));
    ok_local && ok_dom
}
