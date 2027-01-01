// [LAYER: PLUMBING]
//! Pure stateless banking PII detectors (ISO 13616 IBAN mod-97 with exact country-length
//! verification to prevent SHA-256 hex false positives, plus Federal Reserve ABA routing).

use crate::plumbing::match_types::PiiMatch;

/// Canonical ISO 13616 IBAN country codes and their exact required lengths.
const ISO_IBAN_LENGTHS: &[(&str, usize)] = &[
    ("AD", 24), ("AE", 23), ("AL", 28), ("AT", 20), ("AZ", 28), ("BA", 20), ("BE", 16),
    ("BG", 22), ("BH", 22), ("BR", 29), ("BY", 28), ("CH", 21), ("CR", 22), ("CY", 28),
    ("CZ", 24), ("DE", 22), ("DK", 18), ("DO", 28), ("EE", 20), ("EG", 29), ("ES", 24),
    ("FI", 18), ("FO", 18), ("FR", 27), ("GB", 22), ("GE", 22), ("GI", 23), ("GL", 18),
    ("GR", 27), ("GT", 28), ("HR", 21), ("HU", 28), ("IE", 22), ("IL", 23), ("IQ", 23),
    ("IS", 26), ("IT", 27), ("JO", 30), ("KW", 30), ("KZ", 20), ("LB", 28), ("LC", 32),
    ("LI", 21), ("LT", 20), ("LU", 20), ("LV", 21), ("LY", 25), ("MC", 27), ("MD", 24),
    ("ME", 22), ("MK", 19), ("MR", 27), ("MT", 31), ("MU", 30), ("NL", 18), ("NO", 15),
    ("PK", 24), ("PL", 28), ("PS", 29), ("PT", 25), ("QA", 29), ("RO", 24), ("RS", 22),
    ("SA", 24), ("SC", 31), ("SD", 18), ("SE", 24), ("SI", 19), ("SK", 24), ("SM", 27),
    ("ST", 25), ("SV", 28), ("TL", 23), ("TN", 24), ("TR", 26), ("UA", 29), ("VA", 22),
    ("VG", 24), ("XK", 20),
];

/// ISO 13616 IBAN validation enforcing exact country length, non-hex BBAN sanity, and mod-97 checksum.
pub fn is_valid_iban(raw: &str) -> bool {
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if !(15..=34).contains(&clean.len()) {
        return false;
    }
    let b = clean.as_bytes();
    let hdr = b[0].is_ascii_uppercase()
        && b[1].is_ascii_uppercase()
        && b[2].is_ascii_digit()
        && b[3].is_ascii_digit();
    if !hdr || !b.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
        return false;
    }
    let cc = &clean[0..2];
    if !ISO_IBAN_LENGTHS.iter().any(|&(code, len)| code == cc && len == clean.len()) {
        return false;
    }
    // Pure lowercase hex digests (e.g. SHA-256 `ad42...` or `de89...`) are never real IBANs:
    // countries whose codes are hex pairs (`AD`, `AE`, `BA`, `BE`, `DE`, `EE`) have digit-only BBANs.
    let raw_trimmed = raw.trim();
    let is_pure_lower_hex = raw_trimmed
        .bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
    if is_pure_lower_hex && clean[4..].bytes().any(|c| c.is_ascii_alphabetic()) {
        return false;
    }

    let mut rem = 0u32;
    for ch in clean[4..].bytes().chain(clean[..4].bytes()) {
        rem = if ch.is_ascii_digit() {
            (rem * 10 + (ch - b'0') as u32) % 97
        } else {
            (rem * 100 + (ch - b'A' + 10) as u32) % 97
        };
    }
    rem == 1
}

/// Federal Reserve ABA routing number mod-10 validation.
pub fn is_valid_aba_routing(raw: &str) -> bool {
    let d: Vec<u32> = raw
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| (b - b'0') as u32)
        .collect();
    if d.len() != 9 {
        return false;
    }
    let p = d[0] * 10 + d[1];
    let ok = (1..=12).contains(&p) || (21..=32).contains(&p) || (61..=72).contains(&p) || p == 80;
    let w = 3 * (d[0] + d[3] + d[6]) + 7 * (d[1] + d[4] + d[7]) + (d[2] + d[5] + d[8]);
    ok && w % 10 == 0
}

pub fn scan_ibans(text: &str, out: &mut Vec<PiiMatch>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i + 15 <= b.len() {
        let starts = b[i].is_ascii_alphabetic()
            && b[i + 1].is_ascii_alphabetic()
            && b[i + 2].is_ascii_digit()
            && b[i + 3].is_ascii_digit()
            && (i == 0 || !b[i - 1].is_ascii_alphanumeric());
        if starts {
            if let Some(end) = match_iban_at(text, b, i) {
                out.push(PiiMatch { start: i, end, kind: "iban" });
                i = end;
                continue;
            }
        }
        i += 1;
    }
}

fn match_iban_at(text: &str, b: &[u8], start: usize) -> Option<usize> {
    let mut j = start + 4;
    let mut buf = String::from(&text[start..start + 4]);
    let mut best: Option<usize> = None;
    while j < b.len() && buf.len() <= 34 {
        if b[j].is_ascii_alphanumeric() {
            buf.push(b[j] as char);
            j += 1;
            let r_ok = j == b.len() || !b[j].is_ascii_alphanumeric();
            if (15..=34).contains(&buf.len()) && r_ok && is_valid_iban(&text[start..j]) {
                best = Some(j);
            }
        } else if matches!(b[j], b' ' | b'-') && j + 1 < b.len() && b[j + 1].is_ascii_alphanumeric() {
            if b[j] == b' ' && best.is_some() {
                break;
            }
            j += 1;
        } else {
            break;
        }
    }
    best
}
