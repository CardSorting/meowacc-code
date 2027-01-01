// [LAYER: PLUMBING]
//! Pure stateless SSN & Luhn payment card detectors (0% I/O).

use crate::plumbing::match_types::PiiMatch;

/// Validates SSA rules for 9-digit SSNs.
pub fn is_valid_ssn(raw: &str) -> bool {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != 9 {
        return false;
    }
    let area = &digits[0..3];
    let group = &digits[3..5];
    let serial = &digits[5..9];
    area != "000" && area != "666" && !area.starts_with('9') && group != "00" && serial != "0000"
}

/// Luhn mod-10 validation for 13–19 digit payment cards.
pub fn is_valid_luhn_card(digits: &str) -> bool {
    if !(13..=19).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let first = digits.as_bytes()[0];
    if digits.bytes().all(|b| b == first) {
        return false;
    }
    let mut sum = 0u32;
    let mut dbl = false;
    for b in digits.bytes().rev() {
        let mut d = (b - b'0') as u32;
        if dbl {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
        dbl = !dbl;
    }
    sum % 10 == 0
}

pub fn scan_ssns(text: &str, out: &mut Vec<PiiMatch>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i + 11 <= b.len() {
        let sep = b[i + 3];
        let bounded = (i == 0 || !b[i - 1].is_ascii_alphanumeric())
            && (i + 11 == b.len() || !b[i + 11].is_ascii_alphanumeric());
        if bounded && matches!(sep, b'-' | b' ' | b'.') && b[i + 6] == sep {
            let s = &b[i..i + 11];
            let d_ok = s[0..3].iter().all(u8::is_ascii_digit)
                && s[4..6].iter().all(u8::is_ascii_digit)
                && s[7..11].iter().all(u8::is_ascii_digit);
            if d_ok && std::str::from_utf8(s).is_ok_and(is_valid_ssn) {
                out.push(PiiMatch { start: i, end: i + 11, kind: "ssn" });
                i += 11;
                continue;
            }
        }
        i += 1;
    }
}

pub fn scan_luhn_cards(text: &str, out: &mut Vec<PiiMatch>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() || (i > 0 && b[i - 1].is_ascii_alphanumeric()) {
            i += 1;
            continue;
        }
        let (digits, end) = collect_card_digits(b, i);
        let right_ok = end == b.len() || !b[end].is_ascii_alphanumeric();
        if right_ok && is_valid_luhn_card(&digits) {
            out.push(PiiMatch { start: i, end, kind: "payment_card" });
            i = end;
            continue;
        }
        i = end.max(i + 1);
    }
}

fn collect_card_digits(b: &[u8], start: usize) -> (String, usize) {
    let mut digits = String::with_capacity(20);
    let mut j = start;
    let mut end = start;
    while j < b.len() && digits.len() <= 19 {
        if b[j].is_ascii_digit() {
            digits.push(b[j] as char);
            j += 1;
            end = j;
        } else if matches!(b[j], b' ' | b'-' | b'.' | b'_') && j + 1 < b.len() && b[j + 1].is_ascii_digit() {
            j += 1;
        } else {
            break;
        }
    }
    (digits, end)
}
