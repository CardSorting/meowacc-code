// [LAYER: PLUMBING]
//! Pure stateless phone & labeled-ID PII detectors (0% I/O).

use crate::plumbing::match_types::PiiMatch;
use crate::plumbing::pii_bank::is_valid_aba_routing;
use crate::plumbing::pii_ssn_card::is_valid_ssn;

pub fn scan_labeled_ids(text: &str, out: &mut Vec<PiiMatch>) {
    let low = text.to_ascii_lowercase();
    for (label, kind) in [
        ("ssn:", "ssn"),
        ("ssn=", "ssn"),
        ("routing:", "aba_routing"),
        ("routing number:", "aba_routing"),
        ("passport:", "passport"),
        ("dob:", "date_of_birth"),
        ("ein:", "tax_id"),
    ] {
        scan_single_label(text, &low, label, kind, out);
    }
}

fn scan_single_label(
    text: &str,
    low: &str,
    label: &str,
    kind: &'static str,
    out: &mut Vec<PiiMatch>,
) {
    let mut from = 0;
    while let Some(rel) = low[from..].find(label) {
        let pos = from + rel;
        let after = pos + label.len();
        if pos > 0 && low.as_bytes()[pos - 1].is_ascii_alphanumeric() {
            from = after;
            continue;
        }
        let ws = text[after..].bytes().take_while(|c| *c == b' ' || *c == b'\t').count();
        let vs = after + ws;
        let vl = text[vs..]
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'/' | b'.'))
            .count();
        if vl >= 6 {
            let val = &text[vs..vs + vl];
            let valid = match kind {
                "ssn" => is_valid_ssn(val),
                "aba_routing" => is_valid_aba_routing(val),
                _ => val.bytes().any(|c| c.is_ascii_digit()),
            };
            if valid {
                out.push(PiiMatch { start: vs, end: vs + vl, kind });
            }
        }
        from = after;
    }
}

pub fn scan_phones(text: &str, out: &mut Vec<PiiMatch>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i + 10 <= b.len() {
        let start_ok = (b[i] == b'+' || b[i] == b'(' || b[i].is_ascii_digit())
            && (i == 0 || !b[i - 1].is_ascii_alphanumeric());
        if !start_ok {
            i += 1;
            continue;
        }
        if let Some(end) = match_phone_at(text, b, i) {
            out.push(PiiMatch { start: i, end, kind: "phone" });
            i = end;
            continue;
        }
        i += 1;
    }
}

fn match_phone_at(text: &str, b: &[u8], start: usize) -> Option<usize> {
    let mut j = start;
    let mut digits = 0;
    let mut sep = false;
    while j < b.len() && j - start < 20 {
        if b[j].is_ascii_digit() {
            digits += 1;
            j += 1;
        } else if matches!(b[j], b'+' | b'(' | b')' | b'-' | b' ' | b'.') {
            if b[j] != b'+' {
                sep = true;
            }
            if j == start && b[j] != b'+' && b[j] != b'(' {
                break;
            }
            j += 1;
        } else {
            break;
        }
    }
    while j > start && !b[j - 1].is_ascii_digit() {
        j -= 1;
    }
    let s = &text[start..j];
    let sb = s.as_bytes();
    let right_ok = j == b.len() || !b[j].is_ascii_alphanumeric();
    let is_date = sb.len() == 10 && sb[4] == b'-' && sb[7] == b'-';
    let is_us = sb.len() == 12
        && matches!(sb[3], b'-' | b'.' | b' ')
        && sb[7] == sb[3]
        && sb[0..3].iter().all(u8::is_ascii_digit)
        && sb[4..7].iter().all(u8::is_ascii_digit)
        && sb[8..12].iter().all(u8::is_ascii_digit);
    let ok = sep && right_ok && (10..=15).contains(&digits) && !is_date && (s.starts_with('+') || s.starts_with('(') || is_us);
    ok.then_some(j)
}
