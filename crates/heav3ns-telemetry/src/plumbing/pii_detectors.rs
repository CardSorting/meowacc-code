// [LAYER: PLUMBING]
//! Thin stateless PII scan orchestrator uniting financial, contact, and network detectors
//! with zero-width obfuscation normalization and deterministic overlap deduplication.

pub use crate::plumbing::match_types::PiiMatch;
use crate::plumbing::pii_contact::{scan_emails, scan_labeled_ids, scan_obfuscated_emails, scan_phones};
use crate::plumbing::pii_financial::{scan_ibans, scan_luhn_cards, scan_ssns};
use crate::plumbing::pii_network::{scan_ipv4, scan_ipv6};
use crate::plumbing::zero_width::{has_zero_width, remap_span_to_original, strip_zero_width_with_map};

/// Scans `text` for high-confidence PII spans, normalizing zero-width obfuscation characters
/// and returning non-overlapping byte-aligned spans in ascending order.
pub fn find_pii_matches(text: &str) -> Vec<PiiMatch> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    if has_zero_width(text) {
        let (clean, map) = strip_zero_width_with_map(text);
        let mut inner = Vec::new();
        run_all_pii_scans(&clean, &mut inner);
        for m in inner {
            if let Some((start, end)) = remap_span_to_original(text, &map, m.start, m.end) {
                found.push(PiiMatch { start, end, kind: m.kind });
            }
        }
    } else {
        run_all_pii_scans(text, &mut found);
    }
    dedup_overlapping(found)
}

fn run_all_pii_scans(text: &str, out: &mut Vec<PiiMatch>) {
    scan_ssns(text, out);
    scan_luhn_cards(text, out);
    scan_ibans(text, out);
    scan_labeled_ids(text, out);
    scan_emails(text, out);
    scan_obfuscated_emails(text, out);
    scan_phones(text, out);
    scan_ipv4(text, out);
    scan_ipv6(text, out);
}

fn dedup_overlapping(mut items: Vec<PiiMatch>) -> Vec<PiiMatch> {
    items.sort_by_key(|m| (m.start, std::cmp::Reverse(m.end)));
    let mut out: Vec<PiiMatch> = Vec::with_capacity(items.len());
    for m in items {
        if out.last().is_some_and(|prev| m.start < prev.end) {
            continue;
        }
        out.push(m);
    }
    out
}
