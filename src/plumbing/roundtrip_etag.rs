// [LAYER: PLUMBING]
//! Stateless helpers for conditional revision (`ETag`/`If-None-Match`) and transient HTTP retry
//! classification. Zero-fork & single-fork Git metadata/porcelain parsers are delegated directly
//! to `meow-joy::plumbing::git_porcelain`.

pub use meow_joy::plumbing::git_porcelain::{
    parse_git_config_has_remote, parse_git_config_origin_url, parse_git_head_content,
    parse_git_porcelain_v2_branch_and_entries, ParsedGitStatusEntry, ParsedGitStatusV2,
};
use sha2::{Digest, Sha256};

/// Computes a deterministic weak ETag (`W/"<16-hex>"`) from raw payload bytes.
pub fn compute_weak_etag(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(20);
    out.push_str("W/\"");
    for b in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out.push('"');
    out
}

/// Computes a prefixed compact revision token (`<prefix>-<12-hex>`) from raw payload bytes.
pub fn compute_payload_revision(prefix: &str, bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(prefix.len() + 13);
    out.push_str(prefix);
    out.push('-');
    for b in &digest[..6] {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Normalizes an ETag/revision token by stripping optional `W/` prefix and surrounding quotes.
fn normalize_etag_token(raw: &str) -> &str {
    let trimmed = raw.trim();
    let no_weak = trimmed
        .strip_prefix("W/")
        .or_else(|| trimmed.strip_prefix("w/"))
        .unwrap_or(trimmed)
        .trim();
    no_weak.trim_matches('"')
}

/// Evaluates HTTP/RPC `If-None-Match` semantics against a current ETag or revision token.
/// Supports `*`, comma-separated candidate lists, weak `W/"..."`, strong `"..."`, and bare revisions.
pub fn etag_matches(if_none_match: Option<&str>, current_etag: &str) -> bool {
    let Some(header) = if_none_match else {
        return false;
    };
    let current = normalize_etag_token(current_etag);
    if current.is_empty() {
        return false;
    }
    for candidate in header.split(',') {
        let trimmed = candidate.trim();
        if trimmed == "*" {
            return true;
        }
        if normalize_etag_token(trimmed) == current {
            return true;
        }
    }
    false
}

/// Returns `true` for transient gateway / container-eviction HTTP statuses eligible for one fast GET retry.
#[inline]
pub const fn is_transient_gateway_status(status: u16) -> bool {
    matches!(status, 502..=504)
}
