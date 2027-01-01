// [LAYER: PLUMBING]
//! Pure stateless known-format secret scanners (case-insensitive PEM, provider prefixes,
//! JWTs, and HTTP auth/API-key/cookie headers).

use crate::plumbing::match_types::SecretMatch;

const KNOWN_PREFIXES: &[(&str, &str, usize)] = &[
    ("sk-ant-", "anthropic_api_key", 16),
    ("sk-proj-", "openai_project_key", 16),
    ("sk-or-v1-", "openrouter_key", 16),
    ("sk-live-", "live_secret_key", 12),
    ("sk_live_", "stripe_live_key", 12),
    ("pk_live_", "stripe_publishable_live_key", 12),
    ("rk_live_", "stripe_restricted_key", 12),
    ("sk-", "generic_secret_key", 18),
    ("gsk_", "groq_api_key", 16),
    ("csk-", "cerebras_api_key", 16),
    ("glpat-", "gitlab_pat", 16),
    ("ghp_", "github_pat", 16),
    ("gho_", "github_oauth", 16),
    ("ghu_", "github_user_token", 16),
    ("ghs_", "github_server_token", 16),
    ("ghr_", "github_refresh_token", 16),
    ("github_pat_", "github_fine_grained_pat", 16),
    ("AKIA", "aws_access_key_id", 16),
    ("ASIA", "aws_temp_access_key", 16),
    ("AIzaSy", "google_api_key", 20),
    ("ya29.", "google_oauth_token", 20),
    ("xoxb-", "slack_bot_token", 16),
    ("xoxp-", "slack_user_token", 16),
    ("xoxa-", "slack_app_token", 16),
    ("xoxr-", "slack_refresh_token", 16),
    ("hf_", "huggingface_token", 16),
    ("npm_", "npm_token", 16),
    ("pypi-", "pypi_token", 16),
    ("sq0atp-", "square_token", 16),
    ("SG.", "sendgrid_key", 20),
    ("AGE-SECRET-KEY-1", "age_private_key", 20),
    ("whsec_", "stripe_webhook_secret", 16),
    ("dop_v1_", "digitalocean_token", 16),
    ("dapi", "databricks_token", 24),
    ("xoxe.xoxp-", "slack_rotation_token", 16),
    ("cfut_", "cloudflare_user_token", 16),
    ("cfat_", "cloudflare_account_token", 16),
];

#[inline]
fn find_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> Option<usize> {
    let n = needle_lower.len();
    if n == 0 || haystack.len() < n {
        return None;
    }
    let first = needle_lower[0];
    let last_start = haystack.len() - n;
    let mut i = 0usize;
    while i <= last_start {
        if haystack[i].to_ascii_lowercase() == first
            && haystack[i..i + n].eq_ignore_ascii_case(needle_lower)
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Case-insensitive PEM block detector (catches uppercase and lowercase `-----begin ...-----`)
/// with **0 heap allocations** (zero full-text `.to_ascii_lowercase()` copy).
pub fn scan_pem_blocks(text: &str, out: &mut Vec<SecretMatch>) {
    if !text.contains("-----") {
        return;
    }
    let bytes = text.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = find_ascii_ci(&bytes[from..], b"-----begin ") {
        let start = from + rel;
        let end = find_ascii_ci(&bytes[start..], b"-----end ")
            .and_then(|end_rel| {
                let tail_start = start + end_rel + 9;
                text[tail_start..]
                    .find("-----")
                    .map(|k| tail_start + k + 5)
            })
            .unwrap_or(text.len());
        out.push(SecretMatch { start, end, kind: "pem_private_key" });
        from = end;
    }
}

pub fn scan_prefixed_tokens(text: &str, out: &mut Vec<SecretMatch>) {
    let b = text.as_bytes();
    for &(prefix, kind, min_tail) in KNOWN_PREFIXES {
        let mut from = 0;
        while let Some(rel) = text[from..].find(prefix) {
            let start = from + rel;
            let left_ok = start == 0 || !b[start - 1].is_ascii_alphanumeric();
            let tail_start = start + prefix.len();
            let tail_len = b[tail_start..]
                .iter()
                .take_while(|&&c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
                .count();
            if left_ok && tail_len >= min_tail {
                out.push(SecretMatch { start, end: tail_start + tail_len, kind });
                from = tail_start + tail_len;
            } else {
                from = tail_start;
            }
        }
    }
}

pub fn scan_jwts(text: &str, out: &mut Vec<SecretMatch>) {
    let b = text.as_bytes();
    let mut from = 0;
    while let Some(rel) = text[from..].find("eyJ") {
        let start = from + rel;
        let left_ok = start == 0 || !b[start - 1].is_ascii_alphanumeric();
        let len = b[start..]
            .iter()
            .take_while(|&&c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
            .count();
        let tok = &text[start..start + len];
        let mut parts = tok.split('.');
        let valid_jwt = left_ok
            && parts.next().is_some_and(|p| p.len() >= 10)
            && parts.next().is_some_and(|p| p.len() >= 10)
            && parts.next().is_some_and(|p| p.len() >= 10)
            && parts.next().is_none();
        if valid_jwt {
            out.push(SecretMatch { start, end: start + len, kind: "jwt_token" });
            from = start + len;
        } else {
            from = start + 3;
        }
    }
}

pub fn scan_auth_headers(text: &str, out: &mut Vec<SecretMatch>) {
    let bytes = text.as_bytes();
    if bytes.len() < 18 {
        return;
    }
    for (kw, kind) in [
        (b"bearer ".as_slice(), "bearer_token"),
        (b"bearer\t".as_slice(), "bearer_token"),
        (b"basic ".as_slice(), "basic_auth"),
        (b"basic\t".as_slice(), "basic_auth"),
        (b"x-api-key:".as_slice(), "api_key_header"),
        (b"x-auth-token:".as_slice(), "auth_token_header"),
        (b"authorization: token ".as_slice(), "auth_token_header"),
        (b"set-cookie:".as_slice(), "cookie_header"),
        (b"cookie:".as_slice(), "cookie_header"),
    ] {
        let mut from = 0usize;
        while let Some(rel) = find_ascii_ci(&bytes[from..], kw) {
            let pos = from + rel;
            let after = pos + kw.len();
            let ws = bytes[after..]
                .iter()
                .take_while(|&&c| c == b' ' || c == b'\t')
                .count();
            let vs = after + ws;
            let vl = bytes[vs..]
                .iter()
                .take_while(|&&c| {
                    c.is_ascii_alphanumeric()
                        || matches!(c, b'_' | b'-' | b'.' | b'+' | b'/' | b'=')
                })
                .count();
            if vl >= 12 {
                out.push(SecretMatch { start: pos, end: vs + vl, kind });
                from = vs + vl;
            } else {
                from = after;
            }
        }
    }
}
