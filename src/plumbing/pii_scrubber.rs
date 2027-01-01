// [LAYER: PLUMBING]
//! Hardened, zero-I/O, checksum-validated PII detection & scrubbing engine (`Zenith Pass 4`).
//!
//! Defeats obfuscation and eliminates blind spots with mathematically verified detectors:
//! - **SSN**: dashed (`123-45-6789`), spaced (`123 45 6789`), dotted (`123.45.6789`), and
//!   compact labeled (`SSN 123456789`), validated against SSA reserved invalid ranges
//! - **Payment cards**: 13–19 digits with spaces/hyphens/dots/underscores, verified via **Luhn mod-10**
//! - **IBAN bank accounts**: case-insensitive (`gb82...` / `GB82...`), spaced or hyphenated,
//!   verified via **ISO 13616 mod-97**
//! - **US ABA routing numbers**: labeled 9-digit numbers verified via **Federal Reserve mod-10 checksum**
//!   and valid FRB prefix ranges (`01..=12`, `21..=32`, `61..=72`, `80`)
//! - **Emails**: handles `mailto:` URIs, markdown links, query/punctuation suffixes, and
//!   de-obfuscated `[at]`/`(at)`/`[dot]` forms (excludes `git@`, `noreply@`, `@types/`, `example.com`)
//! - **Phones**: `+E.164`, `(area) ...`, dashed, dotted (`415.555.0199`), spaced (`415 555 0199`),
//!   and labeled compact 10-digit numbers (excludes ISO dates & semver)
//! - **Expanded labeled PII**: `DOB`, `EIN`, `ITIN`, `TIN`, `Passport`, `Driver's License`, `MRN`,
//!   `CVV`/`CVC`, `PIN`, `SWIFT`/`BIC`, `Account`, `Routing`, and multi-word `Address:` values
//! - **Zero-width Unicode obfuscation normalization**: detects SSNs and Luhn cards even when broken
//!   up with `\u{200B}`, `\u{200C}`, `\u{200D}`, `\u{2060}`, or `\u{FEFF}`!

/// Detected PII span inside user text or tool output for seamless blind vaulting/scrubbing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedPiiSpan {
    pub start: usize,
    pub end: usize,
    pub kind: &'static str,
    pub value: String,
    pub high_confidence: bool,
}

/// Scans text for structured PII (checksum-validated + labeled + obfuscation-aware).
pub fn scan_pii_spans(text: &str) -> Vec<DetectedPiiSpan> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<DetectedPiiSpan> = Vec::new();

    // First scan normalized zero-width-stripped text if zero-width obfuscation chars are present,
    // mapping byte offsets back to the original string so callers can slice safely.
    if contains_zero_width(text) {
        let (clean, byte_map) = strip_zero_width_with_map(text);
        let mut inner = Vec::new();
        scan_all_detectors(&clean, &mut inner);
        for mut s in inner {
            if let (Some(&orig_s), Some(&orig_e)) = (
                byte_map.get(s.start),
                byte_map.get(s.end.saturating_sub(1)),
            ) {
                let end_char_len = text[orig_e..].chars().next().map_or(0, char::len_utf8);
                let real_end = orig_e + end_char_len;
                if real_end <= text.len() && text.is_char_boundary(orig_s) && text.is_char_boundary(real_end) {
                    s.start = orig_s;
                    s.end = real_end;
                    s.value = text[orig_s..real_end].to_string();
                    found.push(s);
                }
            }
        }
    } else {
        scan_all_detectors(text, &mut found);
    }

    found.sort_by_key(|s| (s.start, std::cmp::Reverse(s.end)));
    let mut dedup: Vec<DetectedPiiSpan> = Vec::with_capacity(found.len());
    for span in found {
        if dedup.last().is_some_and(|prev| span.start < prev.end) {
            continue;
        }
        dedup.push(span);
    }
    dedup
}

fn scan_all_detectors(text: &str, found: &mut Vec<DetectedPiiSpan>) {
    scan_labeled_pii(text, found);
    scan_ssns(text, found);
    scan_luhn_cards(text, found);
    scan_ibans(text, found);
    scan_phones(text, found);
    scan_emails(text, found);
    scan_obfuscated_emails(text, found);
}

/// Classifies a single PII value into a shape-only format descriptor (never leaking body chars).
pub fn classify_pii_shape(value: &str) -> (&'static str, String) {
    let t = value.trim();
    if is_valid_ssn(t) {
        return ("ssn", "###-##-#### (9 digits)".to_string());
    }
    let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    if (13..=19).contains(&digits.len()) && luhn_valid(&digits) {
        return ("payment_card", format!("<Luhn-valid card; {} digits>", digits.len()));
    }
    if is_valid_iban(t) {
        let len = t.chars().filter(|c| c.is_ascii_alphanumeric()).count();
        return ("iban_bank_account", format!("<IBAN mod-97; {len} chars>"));
    }
    if digits.len() == 9 && is_valid_aba_routing(&digits) {
        return ("bank_routing_number", "<ABA routing; 9 digits>".to_string());
    }
    if t.contains('@') && !t.contains(' ') {
        return ("email_address", format!("<local>@<domain> ({} chars)", t.len()));
    }
    ("pii_value", format!("<redacted PII; {} chars>", t.len()))
}

/// Scrubs high-confidence PII (checksum-validated SSNs, Luhn cards, mod-97 IBANs, ABA routing,
/// labeled PII, non-placeholder emails, and strict-shape phones) from untrusted tool outputs.
pub fn scrub_high_confidence_pii(input: &str) -> (String, usize) {
    if input.is_empty() {
        return (String::new(), 0);
    }
    let spans: Vec<DetectedPiiSpan> = scan_pii_spans(input)
        .into_iter()
        .filter(|s| s.high_confidence)
        .collect();
    if spans.is_empty() {
        return (input.to_string(), 0);
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let count = spans.len();
    for s in spans {
        out.push_str(&input[cursor..s.start]);
        out.push_str(&format!("[REDACTED_PII: {} len={}]", s.kind, s.value.len()));
        cursor = s.end;
    }
    out.push_str(&input[cursor..]);
    (out, count)
}

fn contains_zero_width(s: &str) -> bool {
    s.chars().any(is_zero_width_char)
}

fn is_zero_width_char(c: char) -> bool {
    matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}')
}

fn strip_zero_width_with_map(s: &str) -> (String, Vec<usize>) {
    let mut clean = String::with_capacity(s.len());
    let mut map = Vec::with_capacity(s.len());
    for (byte_idx, ch) in s.char_indices() {
        if is_zero_width_char(ch) {
            continue;
        }
        let start_len = clean.len();
        clean.push(ch);
        for _ in start_len..clean.len() {
            map.push(byte_idx);
        }
    }
    (clean, map)
}

fn scan_ssns(text: &str, out: &mut Vec<DetectedPiiSpan>) {
    let bytes = text.as_bytes();
    if bytes.len() < 11 {
        return;
    }
    let mut i = 0usize;
    while i + 11 <= bytes.len() {
        let slice = &bytes[i..i + 11];
        let boundary_left = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        let boundary_right = i + 11 == bytes.len() || !bytes[i + 11].is_ascii_alphanumeric();
        let sep = slice[3];
        let valid_sep = matches!(sep, b'-' | b' ' | b'.') && slice[6] == sep;
        if boundary_left && boundary_right && valid_sep {
            if let Ok(s) = std::str::from_utf8(slice) {
                if is_valid_ssn(s) {
                    out.push(DetectedPiiSpan {
                        start: i,
                        end: i + 11,
                        kind: "ssn",
                        value: s.to_string(),
                        high_confidence: true,
                    });
                    i += 11;
                    continue;
                }
            }
        }
        i += 1;
    }
}

/// Validates SSN format (`-`, ` `, or `.` separator, or 9 compact digits) against SSA invalid ranges.
pub fn is_valid_ssn(s: &str) -> bool {
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != 9 {
        return false;
    }
    let b = s.as_bytes();
    if b.len() == 11 {
        let sep = b[3];
        if !matches!(sep, b'-' | b' ' | b'.') || b[6] != sep {
            return false;
        }
        if !(b[0..3].iter().all(|c| c.is_ascii_digit())
            && b[4..6].iter().all(|c| c.is_ascii_digit())
            && b[7..11].iter().all(|c| c.is_ascii_digit()))
        {
            return false;
        }
    } else if b.len() != 9 {
        return false;
    }
    let area = &digits[0..3];
    let group = &digits[3..5];
    let serial = &digits[5..9];
    area != "000" && area != "666" && !area.starts_with('9') && group != "00" && serial != "0000"
}

fn scan_luhn_cards(text: &str, out: &mut Vec<DetectedPiiSpan>) {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        if i > 0 && bytes[i - 1].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        let mut digits = String::with_capacity(20);
        let mut j = i;
        let mut last_digit_end = i;
        while j < bytes.len() && digits.len() <= 19 {
            if bytes[j].is_ascii_digit() {
                digits.push(bytes[j] as char);
                j += 1;
                last_digit_end = j;
            } else if matches!(bytes[j], b' ' | b'-' | b'.' | b'_')
                && j + 1 < bytes.len()
                && bytes[j + 1].is_ascii_digit()
            {
                j += 1;
            } else {
                break;
            }
        }
        let right_ok =
            last_digit_end == bytes.len() || !bytes[last_digit_end].is_ascii_alphanumeric();
        if right_ok && (13..=19).contains(&digits.len()) && luhn_valid(&digits) {
            out.push(DetectedPiiSpan {
                start,
                end: last_digit_end,
                kind: "payment_card",
                value: text[start..last_digit_end].to_string(),
                high_confidence: true,
            });
            i = last_digit_end;
            continue;
        }
        i = last_digit_end.max(i + 1);
    }
}

/// Standard Luhn mod-10 checksum verification for payment card numbers.
pub fn luhn_valid(digits: &str) -> bool {
    if digits.len() < 13 || digits.len() > 19 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let first = digits.as_bytes()[0];
    if digits.bytes().all(|b| b == first) {
        return false;
    }
    let mut sum = 0u32;
    let mut double = false;
    for b in digits.bytes().rev() {
        let mut d = (b - b'0') as u32;
        if double {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
        double = !double;
    }
    sum.is_multiple_of(10)
}

/// Validates a 9-digit US ABA bank routing number using Federal Reserve prefix ranges and mod-10 checksum.
pub fn is_valid_aba_routing(raw: &str) -> bool {
    let digits: Vec<u32> = raw
        .chars()
        .filter(|c| c.is_ascii_digit())
        .map(|c| (c as u8 - b'0') as u32)
        .collect();
    if digits.len() != 9 {
        return false;
    }
    let prefix = digits[0] * 10 + digits[1];
    let valid_frb = (1..=12).contains(&prefix)
        || (21..=32).contains(&prefix)
        || (61..=72).contains(&prefix)
        || prefix == 80;
    if !valid_frb {
        return false;
    }
    let weighted = 3 * (digits[0] + digits[3] + digits[6])
        + 7 * (digits[1] + digits[4] + digits[7])
        + (digits[2] + digits[5] + digits[8]);
    weighted.is_multiple_of(10)
}

fn scan_ibans(text: &str, out: &mut Vec<DetectedPiiSpan>) {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i + 15 <= bytes.len() {
        // Case-insensitive country code + 2 check digits (catches lowercase `gb82west...` bypasses!).
        if bytes[i].is_ascii_alphabetic()
            && bytes[i + 1].is_ascii_alphabetic()
            && bytes[i + 2].is_ascii_digit()
            && bytes[i + 3].is_ascii_digit()
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut j = i + 4;
            let mut raw = String::from(&text[i..i + 4]);
            let mut last_valid_end: Option<usize> = None;
            while j < bytes.len() && raw.len() <= 34 {
                if bytes[j].is_ascii_alphanumeric() {
                    raw.push(bytes[j] as char);
                    j += 1;
                    if (15..=34).contains(&raw.len())
                        && (j == bytes.len() || !bytes[j].is_ascii_alphanumeric())
                        && is_valid_iban(&raw)
                    {
                        last_valid_end = Some(j);
                    }
                } else if matches!(bytes[j], b' ' | b'-')
                    && j + 1 < bytes.len()
                    && bytes[j + 1].is_ascii_alphanumeric()
                {
                    if bytes[j] == b' ' && last_valid_end.is_some() {
                        break;
                    }
                    j += 1;
                } else {
                    break;
                }
            }
            if let Some(end_idx) = last_valid_end {
                out.push(DetectedPiiSpan {
                    start: i,
                    end: end_idx,
                    kind: "iban_bank_account",
                    value: text[i..end_idx].to_string(),
                    high_confidence: true,
                });
                i = end_idx;
                continue;
            }
        }
        i += 1;
    }
}

/// ISO 13616 IBAN mod-97 checksum validation (case-insensitive, allows spaces/hyphens).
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
    if !(b[0].is_ascii_uppercase()
        && b[1].is_ascii_uppercase()
        && b[2].is_ascii_digit()
        && b[3].is_ascii_digit()
        && b.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
    {
        return false;
    }
    let mut rem = 0u32;
    for ch in clean[4..].bytes().chain(clean[..4].bytes()) {
        if ch.is_ascii_digit() {
            rem = (rem * 10 + (ch - b'0') as u32) % 97;
        } else {
            let val = (ch - b'A' + 10) as u32;
            rem = (rem * 100 + val) % 97;
        }
    }
    rem == 1
}

fn scan_labeled_pii(text: &str, out: &mut Vec<DetectedPiiSpan>) {
    let low = text.to_ascii_lowercase();
    for (label, kind, is_high) in [
        ("ssn:", "ssn", true),
        ("ssn=", "ssn", true),
        ("ssn ", "ssn", true),
        ("social security number:", "ssn", true),
        ("social security:", "ssn", true),
        ("dob:", "date_of_birth", true),
        ("date of birth:", "date_of_birth", true),
        ("birth date:", "date_of_birth", true),
        ("birthdate:", "date_of_birth", true),
        ("ein:", "tax_id_ein", true),
        ("itin:", "tax_id_itin", true),
        ("tin:", "tax_id", true),
        ("tax id:", "tax_id_ein", true),
        ("passport:", "passport_number", true),
        ("passport number:", "passport_number", true),
        ("driver's license:", "drivers_license", true),
        ("drivers license:", "drivers_license", true),
        ("dl:", "drivers_license", true),
        ("mrn:", "medical_record_number", true),
        ("patient id:", "medical_record_number", true),
        ("routing:", "bank_routing_number", true),
        ("routing number:", "bank_routing_number", true),
        ("account number:", "bank_account_number", true),
        ("bank account:", "bank_account_number", true),
        ("cvv:", "card_cvv", true),
        ("cvc:", "card_cvc", true),
        ("swift:", "bank_swift_bic", true),
        ("phone:", "phone_number", true),
        ("tel:", "phone_number", true),
        ("mobile:", "phone_number", true),
        ("address:", "street_address", false),
        ("home address:", "street_address", false),
        ("shipping address:", "street_address", false),
    ] {
        let mut from = 0usize;
        while let Some(rel) = low[from..].find(label) {
            let label_start = from + rel;
            // Ensure word boundary before label so `json:` doesn't match `ssn:` or `model:` match `dl:`.
            if label_start > 0 && low.as_bytes()[label_start - 1].is_ascii_alphanumeric() {
                from = label_start + label.len();
                continue;
            }
            let after_label = label_start + label.len();
            let ws_skip = text[after_label..]
                .bytes()
                .take_while(|b| *b == b' ' || *b == b'\t')
                .count();
            let val_start = after_label + ws_skip;
            if val_start >= text.len() {
                break;
            }
            let val_len = if kind == "street_address" {
                text[val_start..]
                    .bytes()
                    .take_while(|b| !matches!(b, b'\n' | b'\r' | b';' | b'"' | b'\''))
                    .count()
            } else {
                text[val_start..]
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'/' | b'.'))
                    .count()
            };
            let min_len = if matches!(kind, "card_cvv" | "card_cvc") {
                3
            } else if kind == "street_address" {
                10
            } else {
                6
            };
            if val_len >= min_len {
                let val_end = val_start + val_len;
                let val = text[val_start..val_end].trim();
                let real_end = val_start + val.len();
                let looks_valid = !val.starts_with("kch://")
                    && !val.starts_with("[REDACTED")
                    && !val.starts_with("[VAULTED")
                    && val.bytes().any(|b| b.is_ascii_digit())
                    && match kind {
                        "ssn" => is_valid_ssn(val),
                        "bank_routing_number" => is_valid_aba_routing(val),
                        "card_cvv" | "card_cvc" => {
                            (3..=4).contains(&val.len()) && val.bytes().all(|b| b.is_ascii_digit())
                        }
                        "phone_number" => {
                            let d = val.bytes().filter(|b| b.is_ascii_digit()).count();
                            (10..=15).contains(&d)
                        }
                        _ => true,
                    };
                if looks_valid {
                    out.push(DetectedPiiSpan {
                        start: val_start,
                        end: real_end,
                        kind,
                        value: val.to_string(),
                        high_confidence: is_high,
                    });
                }
            }
            from = after_label;
        }
    }
}

fn scan_phones(text: &str, out: &mut Vec<DetectedPiiSpan>) {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i + 10 <= bytes.len() {
        let is_start = (bytes[i] == b'+' || bytes[i] == b'(' || bytes[i].is_ascii_digit())
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric());
        if !is_start {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut digits = 0usize;
        let mut has_sep = false;
        while j < bytes.len() && j - i < 20 {
            let c = bytes[j];
            if c.is_ascii_digit() {
                digits += 1;
                j += 1;
            } else if matches!(c, b'+' | b'(' | b')' | b'-' | b' ' | b'.') {
                if matches!(c, b'(' | b')' | b'-' | b' ' | b'.') {
                    has_sep = true;
                }
                if j == i && c != b'+' && c != b'(' {
                    break;
                }
                j += 1;
            } else {
                break;
            }
        }
        while j > i && !bytes[j - 1].is_ascii_digit() {
            j -= 1;
        }
        let slice = &text[i..j];
        let right_ok = j == bytes.len() || !bytes[j].is_ascii_alphanumeric();
        let sb = slice.as_bytes();
        let is_iso_date = sb.len() == 10 && sb[4] == b'-' && sb[7] == b'-';
        let is_us_triple = sb.len() == 12
            && matches!(sb[3], b'-' | b'.' | b' ')
            && sb[7] == sb[3]
            && sb[0..3].iter().all(|c| c.is_ascii_digit())
            && sb[4..7].iter().all(|c| c.is_ascii_digit())
            && sb[8..12].iter().all(|c| c.is_ascii_digit());
        let is_phone_shape = has_sep
            && right_ok
            && (10..=15).contains(&digits)
            && !is_iso_date
            && (slice.starts_with('+') || slice.starts_with('(') || is_us_triple);
        if is_phone_shape {
            out.push(DetectedPiiSpan {
                start: i,
                end: j,
                kind: "phone_number",
                value: slice.to_string(),
                high_confidence: true,
            });
            i = j;
            continue;
        }
        i += 1;
    }
}

fn scan_emails(text: &str, out: &mut Vec<DetectedPiiSpan>) {
    let mut idx = 0usize;
    let bytes = text.as_bytes();
    while idx < bytes.len() {
        if bytes[idx].is_ascii_whitespace()
            || matches!(
                bytes[idx],
                b'"' | b'\'' | b'<' | b'>' | b',' | b';' | b'(' | b')' | b'[' | b']'
            )
        {
            idx += 1;
            continue;
        }
        let start = idx;
        while idx < bytes.len()
            && !bytes[idx].is_ascii_whitespace()
            && !matches!(
                bytes[idx],
                b'"' | b'\'' | b'<' | b'>' | b',' | b';' | b'(' | b')' | b'[' | b']'
            )
        {
            idx += 1;
        }
        let raw_tok = &text[start..idx];
        // Handle `mailto:alice@company.io?subject=...` without bypassing!
        let (strip_prefix_len, after_mailto) = if raw_tok.len() > 7
            && raw_tok[..7].eq_ignore_ascii_case("mailto:")
        {
            (7usize, &raw_tok[7..])
        } else {
            (0usize, raw_tok)
        };
        let without_query = after_mailto.split('?').next().unwrap_or(after_mailto);
        let tok = without_query.trim_end_matches(['.', '!', ':']);
        let email_start = start + strip_prefix_len;
        let email_end = email_start + tok.len();
        if let Some((local, domain)) = tok.split_once('@') {
            if is_real_email_parts(local, domain) && !tok.contains("kch://") && !tok.contains("://") {
                out.push(DetectedPiiSpan {
                    start: email_start,
                    end: email_end,
                    kind: "email_address",
                    value: tok.to_string(),
                    high_confidence: true,
                });
            }
        }
    }
}

fn scan_obfuscated_emails(text: &str, out: &mut Vec<DetectedPiiSpan>) {
    let low = text.to_ascii_lowercase();
    for at_tok in [" [at] ", " (at) ", "[at]", "(at)"] {
        let mut from = 0usize;
        while let Some(rel) = low[from..].find(at_tok) {
            let at_pos = from + rel;
            let local_start = text[..at_pos]
                .rfind(|c: char| {
                    c.is_ascii_whitespace()
                        || matches!(c, '<' | '(' | '[' | '"' | '\'' | '=' | ':' | ';' | ',')
                })
                .map_or(0, |p| p + 1);
            let dom_start = at_pos + at_tok.len();
            let dom_end = text[dom_start..]
                .find(['\n', '\r', ',', ';', '>', '"', '\''])
                .map_or(text.len(), |p| dom_start + p);
            let local = text[local_start..at_pos].trim();
            let raw_dom = text[dom_start..dom_end].trim();
            let norm_dom = raw_dom
                .replace(" [dot] ", ".")
                .replace(" (dot) ", ".")
                .replace("[dot]", ".")
                .replace("(dot)", ".");
            let first_dom = norm_dom.split_whitespace().next().unwrap_or("");
            if !local.is_empty() && !local.contains(' ') && is_real_email_parts(local, first_dom) {
                let tld = first_dom.split('.').next_back().unwrap_or("");
                let end_trim = raw_dom
                    .find(tld)
                    .map_or(dom_end, |p| dom_start + p + tld.len())
                    .min(dom_end);
                let real_end = end_trim.max(dom_start + 1).min(text.len());
                if text.is_char_boundary(local_start) && text.is_char_boundary(real_end) {
                    out.push(DetectedPiiSpan {
                        start: local_start,
                        end: real_end,
                        kind: "email_address",
                        value: text[local_start..real_end].to_string(),
                        high_confidence: true,
                    });
                }
            }
            from = at_pos + at_tok.len();
        }
    }
}

fn is_real_email_parts(local: &str, domain: &str) -> bool {
    let low_dom = domain.to_ascii_lowercase();
    let valid_local = !local.is_empty()
        && !local.eq_ignore_ascii_case("git")
        && !local.eq_ignore_ascii_case("noreply")
        && !local.eq_ignore_ascii_case("no-reply")
        && !local.eq_ignore_ascii_case("types")
        && !local.contains('/')
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'));
    let valid_dom = domain.contains('.')
        && !domain.contains('/')
        && !low_dom.ends_with(".example")
        && low_dom != "example.com"
        && low_dom != "example.org"
        && low_dom != "example.net"
        && low_dom != "localhost"
        && domain
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()))
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
    valid_local && valid_dom
}
