// [LAYER: PLUMBING]
//! Structure-preserving per-episode path topology aliaser (0% I/O).
//! Replaces host paths (`/Users/alice/corp/src/auth.rs`, `~/proj/a.py`, `/Volumes/Work/...`)
//! with deterministic per-episode topology aliases (`ws/d_<8>/d_<8>/f_<8>.rs`) so multi-file
//! coding traces preserve shared-directory & cross-file structure with ZERO PII/path leakage
//! and ZERO cross-episode linkability.

use crate::plumbing::crypto_hash::hmac_sha256_hex;
use crate::plumbing::zero_width::{has_zero_width, strip_zero_width_with_map};

/// Aliases a single host path into a topology-preserving per-episode workspace path.
/// Two paths sharing parent directories receive identical aliased directory prefixes within
/// the same `episode_salt`, while different `episode_salt`s are cryptographically unlinkable.
pub fn alias_path_preserving_topology(raw_path: &str, episode_salt: &[u8]) -> String {
    let trimmed = raw_path
        .strip_prefix("file://")
        .or_else(|| raw_path.strip_prefix("FILE://"))
        .unwrap_or(raw_path);
    let norm = trimmed.replace('\\', "/");
    let segs: Vec<&str> = norm
        .split('/')
        .filter(|s| !s.is_empty() && *s != "." && *s != ".." && !s.ends_with(':'))
        .collect();
    if segs.is_empty() {
        return "ws/f_anon".to_string();
    }
    // Strip leading OS/user-home root segments (e.g. `Users/alice`, `home/bob`, `Volumes/Drive`, `~`).
    let start_idx = skip_host_prefix(&segs);
    let rel = if start_idx < segs.len() {
        &segs[start_idx..]
    } else {
        &segs[segs.len().saturating_sub(1)..]
    };

    let mut out = String::from("ws");
    let mut running_prefix = String::new();
    let last_idx = rel.len().saturating_sub(1);
    for (idx, &seg) in rel.iter().take(6).enumerate() {
        running_prefix.push('/');
        running_prefix.push_str(seg);
        let mac = hmac_sha256_hex(episode_salt, running_prefix.as_bytes());
        let short = &mac[..8];
        if idx == last_idx {
            match extract_safe_ext(seg) {
                Some(ext) => out.push_str(&format!("/f_{short}.{ext}")),
                None => out.push_str(&format!("/f_{short}")),
            }
        } else {
            out.push_str(&format!("/d_{short}"));
        }
    }
    out
}

/// Scrubs all host/home paths in `input` using topology-preserving per-episode aliases.
pub fn alias_host_paths_in_text(input: &str, episode_salt: &[u8]) -> (String, usize) {
    if input.is_empty() {
        return (String::new(), 0);
    }
    let clean = if has_zero_width(input) {
        strip_zero_width_with_map(input).0
    } else {
        input.to_string()
    };
    let mut out = String::with_capacity(clean.len());
    let mut count = 0usize;
    let mut i = 0usize;
    while i < clean.len() {
        let rest = &clean[i..];
        let left_ok = i == 0 || is_path_boundary(clean.as_bytes()[i - 1]);
        if left_ok && starts_with_host_root(rest) {
            let len = rest
                .bytes()
                .take_while(|&c| {
                    !c.is_ascii_whitespace()
                        && !matches!(c, b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}' | b'>')
                })
                .count();
            let aliased = alias_path_preserving_topology(&rest[..len], episode_salt);
            out.push_str(&aliased);
            count += 1;
            i += len;
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    (out, count)
}

fn is_path_boundary(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'(' | b'[' | b'{' | b'=' | b':' | b',')
}

fn starts_with_host_root(rest: &str) -> bool {
    let mut end = rest.len().min(16);
    while end > 0 && !rest.is_char_boundary(end) {
        end -= 1;
    }
    let low = rest[..end].to_ascii_lowercase();
    low.starts_with("/users/")
        || low.starts_with("/home/")
        || low.starts_with("/root/")
        || low.starts_with("/volumes/")
        || low.starts_with("/private/var/")
        || low.starts_with("file:///")
        || low.starts_with("~/")
        || low.starts_with("c:\\users\\")
        || low.starts_with("d:\\users\\")
        || low.starts_with("c:\\programdata\\")
}

fn skip_host_prefix(segs: &[&str]) -> usize {
    if segs.is_empty() {
        return 0;
    }
    let first = segs[0].to_ascii_lowercase();
    if matches!(first.as_str(), "users" | "home" | "volumes") && segs.len() > 2 {
        return 2;
    }
    if matches!(first.as_str(), "~" | "root" | "private") && segs.len() > 1 {
        return 1;
    }
    0
}

fn extract_safe_ext(seg: &str) -> Option<String> {
    let ext = seg.rsplit_once('.')?.1;
    if (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Some(ext.to_ascii_lowercase())
    } else {
        None
    }
}
