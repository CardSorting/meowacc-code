// [LAYER: PLUMBING]
//! Pure stateless network-identifier PII detectors (non-loopback IPv4 and IPv6).

use crate::plumbing::match_types::PiiMatch;

pub fn scan_ipv4(text: &str, out: &mut Vec<PiiMatch>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let skip = !b[i].is_ascii_digit()
            || (i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'.'));
        if skip {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
            j += 1;
        }
        let right_ok = j == b.len() || !b[j].is_ascii_alphanumeric();
        if right_ok && is_non_loopback_ipv4(&text[i..j]) {
            out.push(PiiMatch { start: i, end: j, kind: "ipv4" });
            i = j;
            continue;
        }
        i = j.max(i + 1);
    }
}

fn is_non_loopback_ipv4(tok: &str) -> bool {
    let parts: Vec<&str> = tok.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    let mut octets = [0u8; 4];
    for (idx, p) in parts.iter().enumerate() {
        if p.is_empty() || (p.len() > 1 && p.starts_with('0')) {
            return false;
        }
        let Ok(v) = p.parse::<u8>() else {
            return false;
        };
        octets[idx] = v;
    }
    if octets[0] == 127 || octets == [0, 0, 0, 0] {
        return false;
    }
    let is_rfc5737 = (octets[0] == 192 && octets[1] == 0 && octets[2] == 2)
        || (octets[0] == 198 && octets[1] == 51 && octets[2] == 100)
        || (octets[0] == 203 && octets[1] == 0 && octets[2] == 113);
    !is_rfc5737
}

pub fn scan_ipv6(text: &str, out: &mut Vec<PiiMatch>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_hexdigit() && b[i] != b':' {
            i += 1;
            continue;
        }
        let start = i;
        let mut colons = 0usize;
        while i < b.len() && (b[i].is_ascii_hexdigit() || b[i] == b':') {
            if b[i] == b':' {
                colons += 1;
            }
            i += 1;
        }
        let tok = &text[start..i];
        if colons >= 3 && tok.len() >= 10 && tok != "::1" && tok.parse::<std::net::Ipv6Addr>().is_ok() {
            out.push(PiiMatch { start, end: i, kind: "ipv6" });
        }
    }
}
