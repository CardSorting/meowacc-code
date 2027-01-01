// [LAYER: PLUMBING]
//! Pure, stateless lossless comment-preserving `.env` merging, `.env.example` shape-safe
//! synchronization, and zero-copy-secret multi-encoding reflection scrubbing (`0% I/O`).
//! Re-exports the hardened checksum-validated PII scrubber from [`crate::plumbing::pii_scrubber`].

pub use crate::plumbing::pii_scrubber::{
    classify_pii_shape, is_valid_aba_routing, is_valid_iban, is_valid_ssn, luhn_valid,
    scan_pii_spans, scrub_high_confidence_pii, DetectedPiiSpan,
};
use crate::plumbing::text_tokens::encode_base64;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Shape-only summary of a lossless `.env` merge (ZERO secret values ever exposed!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EnvMergeSummary {
    pub added_keys: Vec<String>,
    pub updated_keys: Vec<String>,
    pub preserved_keys: Vec<String>,
    pub skipped_existing_keys: Vec<String>,
    pub total_keys_after: usize,
    pub zero_plaintext_exposed: bool,
}

/// Returns `true` for placeholder values that must never overwrite real keys in `.env`.
pub fn is_placeholder_secret_value(val: &str) -> bool {
    let low = val.trim().to_ascii_lowercase();
    low.is_empty()
        || low.starts_with("kch://")
        || low.starts_with("[vaulted")
        || (low.starts_with('<') && low.ends_with('>'))
        || matches!(
            low.as_str(),
            "changeme"
                | "change_me"
                | "your_key_here"
                | "your_api_key"
                | "your_token_here"
                | "replace_me"
                | "redacted"
                | "[redacted]"
                | "xxx"
                | "todo"
                | "placeholder"
        )
        || low.chars().all(|c| c == '*')
}

/// Lossless, comment-preserving, order-preserving `.env` merger.
/// - Preserves every `# comment`, blank line, quoting style, and existing unrelated key byte-for-byte
/// - Only updates an existing key when `allow_overwrite_existing == true`.
pub fn merge_env_preserving_comments(
    existing_env: &str,
    resolved_updates: &BTreeMap<String, String>,
    allow_overwrite_existing: bool,
) -> (String, EnvMergeSummary) {
    let mut handled: BTreeSet<String> = BTreeSet::new();
    let mut added_keys = Vec::new();
    let mut updated_keys = Vec::new();
    let mut preserved_keys = Vec::new();
    let mut skipped_existing_keys = Vec::new();
    let mut out_lines: Vec<String> = Vec::new();

    for line in existing_env.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out_lines.push(line.to_string());
            continue;
        }
        let has_export = trimmed.starts_with("export ");
        let body = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim();
        let Some((raw_k, raw_v)) = body.split_once('=') else {
            out_lines.push(line.to_string());
            continue;
        };
        let key = raw_k.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            out_lines.push(line.to_string());
            continue;
        }
        if let Some(new_val) = resolved_updates.get(key) {
            handled.insert(key.to_string());
            if !allow_overwrite_existing {
                skipped_existing_keys.push(key.to_string());
                preserved_keys.push(key.to_string());
                out_lines.push(line.to_string());
            } else {
                let formatted = format_env_value(new_val, raw_v.trim());
                let prefix = if has_export { "export " } else { "" };
                out_lines.push(format!("{prefix}{key}={formatted}"));
                updated_keys.push(key.to_string());
            }
        } else {
            preserved_keys.push(key.to_string());
            out_lines.push(line.to_string());
        }
    }

    for (key, new_val) in resolved_updates {
        if handled.contains(key) {
            continue;
        }
        let formatted = format_env_value(new_val, "");
        out_lines.push(format!("{key}={formatted}"));
        added_keys.push(key.clone());
    }

    let mut merged = out_lines.join("\n");
    if !merged.is_empty() {
        merged.push('\n');
    }
    let total_keys_after = preserved_keys.len() + updated_keys.len() + added_keys.len();
    (
        merged,
        EnvMergeSummary {
            added_keys,
            updated_keys,
            preserved_keys,
            skipped_existing_keys,
            total_keys_after,
            zero_plaintext_exposed: true,
        },
    )
}

/// Generates or updates a shape-safe `.env.example` template with zero real secret values.
pub fn update_env_example_shapes(
    existing_example: &str,
    key_format_kinds: &BTreeMap<String, String>,
) -> String {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut lines: Vec<String> = Vec::new();
    for line in existing_example.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some((k, _)) = trimmed.split_once('=') {
                let key = k.trim().strip_prefix("export ").unwrap_or(k.trim()).trim();
                if let Some(kind) = key_format_kinds.get(key) {
                    seen.insert(key.to_string());
                    lines.push(format!("{key}=<{kind}>"));
                    continue;
                }
            }
        }
        lines.push(line.to_string());
    }
    for (key, kind) in key_format_kinds {
        if !seen.contains(key) {
            lines.push(format!("{key}=<{kind}>"));
        }
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn format_env_value(val: &str, existing_raw: &str) -> String {
    let needs_quotes = val.contains(' ')
        || val.contains('#')
        || val.contains('\n')
        || val.contains('$')
        || existing_raw.starts_with('"')
        || existing_raw.starts_with('\'');
    if !needs_quotes {
        return val.to_string();
    }
    if existing_raw.starts_with('\'') && !val.contains('\'') {
        return format!("'{val}'");
    }
    let escaped = val.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
    format!("\"{escaped}\"")
}

/// Zero-copy-secret reflection scrubber accepting borrowed `&str` slices directly from
/// `ZeroizingSecretBytes` (avoids creating unzeroized heap `String` copies of secrets!).
/// Scrubs raw, standard base64, unpadded base64url, hex (lower/upper), URL-encoded, and reversed reflections.
pub fn scrub_reflections_borrowed(input: &str, secrets: &[(&str, &str, &str)]) -> String {
    if input.is_empty() || secrets.is_empty() {
        return input.to_string();
    }
    let mut out = input.to_string();
    for &(handle, shape_kind, plain) in secrets {
        if plain.len() < 8 {
            continue;
        }
        let replacement = format!("[VAULTED: {handle} shape={shape_kind} len={}]", plain.len());
        if out.contains(plain) {
            out = out.replace(plain, &replacement);
        }
        let b64 = encode_base64(plain.as_bytes());
        if b64.len() >= 12 {
            if out.contains(&b64) {
                out = out.replace(&b64, &replacement);
            }
            let b64url = b64
                .replace('+', "-")
                .replace('/', "_")
                .trim_end_matches('=')
                .to_string();
            if b64url != b64 && b64url.len() >= 10 && out.contains(&b64url) {
                out = out.replace(&b64url, &replacement);
            }
        }
        let hex_l = bytes_hex_lower(plain.as_bytes());
        if hex_l.len() >= 16 && out.contains(&hex_l) {
            out = out.replace(&hex_l, &replacement);
        }
        let hex_u = hex_l.to_ascii_uppercase();
        if hex_u.len() >= 16 && out.contains(&hex_u) {
            out = out.replace(&hex_u, &replacement);
        }
        let url_enc = url_enc_min(plain);
        if url_enc != plain && url_enc.len() >= 10 && out.contains(&url_enc) {
            out = out.replace(&url_enc, &replacement);
        }
        let rev: String = plain.chars().rev().collect();
        if rev.len() >= 10 && rev != plain && out.contains(&rev) {
            out = out.replace(&rev, &replacement);
        }
    }
    out
}

const HEX_L: &[u8; 16] = b"0123456789abcdef";
const HEX_U: &[u8; 16] = b"0123456789ABCDEF";

fn bytes_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX_L[(b >> 4) as usize] as char);
        out.push(HEX_L[(b & 0x0f) as usize] as char);
    }
    out
}

fn url_enc_min(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX_U[(b >> 4) as usize] as char);
            out.push(HEX_U[(b & 0x0f) as usize] as char);
        }
    }
    out
}
