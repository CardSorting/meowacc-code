// [LAYER: CORE]
//! Multi-pass deterministic privacy scrubber implementing [`IPrivacyScrubber`].
//! Strips secrets (including URL query secrets, percent-encoded & Base64-encoded smuggling),
//! checksum-validated PII, URL credentials, and replaces host paths with structure-preserving
//! per-episode topology aliases so multi-file coding traces retain full training coherence.

use crate::domain::interfaces::{IPrivacyScrubber, ScrubResult};
use crate::plumbing::crypto_hash::derive_epoch_pseudonym;
use crate::plumbing::encoded_secret_scanner::find_encoded_secret_matches;
use crate::plumbing::host_path_redactor::scrub_host_paths_and_urls;
use crate::plumbing::internal_host_redactor::alias_internal_hostnames;
use crate::plumbing::pii_detectors::find_pii_matches;
use crate::plumbing::secret_detectors::find_secret_matches;
use crate::plumbing::topology_path_aliaser::alias_host_paths_in_text;
use std::collections::BTreeSet;

const MAX_SCRUB_PASSES: usize = 3;
const MAX_PRE_SCRUB_BYTES: usize = 65_536;
const MAX_SCRUB_TEXT_BYTES: usize = 16_384;

/// Multi-layer privacy scrubber for Tier-3 local finetuning & RLM rollout artifacts.
#[derive(Debug, Clone, Default)]
pub struct MultiLayerPrivacyScrubber;

impl MultiLayerPrivacyScrubber {
    pub fn new() -> Self {
        Self
    }
}

impl IPrivacyScrubber for MultiLayerPrivacyScrubber {
    fn scrub_text(&self, raw: &str, episode_salt: &[u8]) -> ScrubResult {
        if raw.is_empty() {
            return ScrubResult {
                scrubbed_text: String::new(),
                redactions_applied: 0,
                categories: Vec::new(),
            };
        }
        let mut current = truncate_at_word_boundary(raw, MAX_PRE_SCRUB_BYTES).to_string();
        let mut total_redactions = 0usize;
        let mut cats: BTreeSet<String> = BTreeSet::new();

        if current.contains('\0') {
            current = current.replace('\0', "");
            total_redactions += 1;
            cats.insert("control_null_byte".to_string());
        }

        for _ in 0..MAX_SCRUB_PASSES {
            let mut pass_changes = 0usize;

            let (after_enc, enc_n) = replace_encoded_secret_spans(&current, &mut cats);
            current = after_enc;
            pass_changes += enc_n;

            let (after_secrets, sec_n) = replace_secret_spans(&current, &mut cats);
            current = after_secrets;
            pass_changes += sec_n;

            // Topology-preserving path aliasing runs before fallback host-path scrubbing so
            // multi-file coding traces stay structurally coherent within each episode!
            let (after_topo, topo_n) = alias_host_paths_in_text(&current, episode_salt);
            if topo_n > 0 {
                cats.insert("topology_aliased_path".to_string());
            }
            current = after_topo;
            pass_changes += topo_n;

            let (after_urls, url_n) = scrub_host_paths_and_urls(&current);
            if url_n > 0 {
                cats.insert("host_path_or_url_cred".to_string());
            }
            current = after_urls;
            pass_changes += url_n;

            let (after_hosts, host_n) = alias_internal_hostnames(&current, episode_salt);
            if host_n > 0 {
                cats.insert("internal_corporate_host".to_string());
            }
            current = after_hosts;
            pass_changes += host_n;

            let (after_pii, pii_n) = replace_pii_spans(&current, episode_salt, &mut cats);
            current = after_pii;
            pass_changes += pii_n;

            total_redactions += pass_changes;
            if pass_changes == 0 {
                break;
            }
        }

        let bounded = truncate_preserving_redaction_tags(&current, MAX_SCRUB_TEXT_BYTES).to_string();

        ScrubResult {
            scrubbed_text: bounded,
            redactions_applied: total_redactions,
            categories: cats.into_iter().collect(),
        }
    }
}

fn replace_encoded_secret_spans(input: &str, cats: &mut BTreeSet<String>) -> (String, usize) {
    let matches = find_encoded_secret_matches(input);
    if matches.is_empty() {
        return (input.to_string(), 0);
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let count = matches.len();
    for m in matches {
        if m.start < cursor || m.end > input.len() {
            continue;
        }
        out.push_str(&input[cursor..m.start]);
        out.push_str(&format!("<REDACTED_ENCODED:{}>", m.kind));
        cats.insert(format!("encoded:{}", m.kind));
        cursor = m.end;
    }
    out.push_str(&input[cursor..]);
    (out, count)
}

fn replace_secret_spans(input: &str, cats: &mut BTreeSet<String>) -> (String, usize) {
    let matches = find_secret_matches(input);
    if matches.is_empty() {
        return (input.to_string(), 0);
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let count = matches.len();
    for m in matches {
        if m.start < cursor || m.end > input.len() {
            continue;
        }
        out.push_str(&input[cursor..m.start]);
        out.push_str(&format!("<REDACTED_SECRET:{}>", m.kind));
        cats.insert(format!("secret:{}", m.kind));
        cursor = m.end;
    }
    out.push_str(&input[cursor..]);
    (out, count)
}

fn replace_pii_spans(
    input: &str,
    episode_salt: &[u8],
    cats: &mut BTreeSet<String>,
) -> (String, usize) {
    let matches = find_pii_matches(input);
    if matches.is_empty() {
        return (input.to_string(), 0);
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let count = matches.len();
    for m in matches {
        if m.start < cursor || m.end > input.len() {
            continue;
        }
        out.push_str(&input[cursor..m.start]);
        let alias = derive_epoch_pseudonym(m.kind, episode_salt, 0, &input[m.start..m.end]);
        out.push_str(&format!(
            "<REDACTED_PII:{}:{}>",
            m.kind,
            &alias[alias.len().saturating_sub(8)..]
        ));
        cats.insert(format!("pii:{}", m.kind));
        cursor = m.end;
    }
    out.push_str(&input[cursor..]);
    (out, count)
}

fn truncate_at_word_boundary(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let prefix = &s[..end];
    prefix
        .rfind(|c: char| c.is_ascii_whitespace())
        .map(|ws| &s[..ws])
        .unwrap_or(prefix)
}

fn truncate_preserving_redaction_tags(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let slice = &s[..end];
    if let Some(open) = slice.rfind("<REDACTED_") {
        if !slice[open..].contains('>') {
            return &s[..open];
        }
    }
    slice
}
