// [LAYER: PLUMBING]
//! Sovereign `--local-only` / `HEAV3NS_LOCAL_ONLY=1` and strict zero-network `HEAV3NS_AIR_GAP=1`
//! egress enforcement (`HS-25`, Zenith Air-Gap Pass 3).
//! Blocks non-loopback (or ALL under strict air-gap) outbound requests fail-closed before socket
//! creation or DNS lookup, defeating `user@host`, backslash `\`, numeric/hex IP, and proxy bypasses.

use std::sync::atomic::{AtomicBool, Ordering};

static LOCAL_ONLY_EGRESS_LOCK: AtomicBool = AtomicBool::new(false);
static STRICT_AIR_GAP_LOCK: AtomicBool = AtomicBool::new(false);

/// Proxy and remote-transport environment variables scrubbed inside padded rooms.
pub const SCRUBBED_NETWORK_ENV_VARS: &[&str] = &[
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "FTP_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "ftp_proxy",
    "no_proxy",
    "SSH_AUTH_SOCK",
    "GIT_SSH",
    "GIT_SSH_COMMAND",
    "GIT_PROXY_COMMAND",
    "RSYNC_RSH",
];

/// Enables or disables the process-wide local-only egress lock (`--local-only`).
pub fn set_local_only_egress_lock(enabled: bool) {
    LOCAL_ONLY_EGRESS_LOCK.store(enabled, Ordering::SeqCst);
}

/// Enables or disables the strict zero-network air-gap lock (blocks EVEN loopback HTTP calls).
pub fn set_strict_air_gap_lock(enabled: bool) {
    STRICT_AIR_GAP_LOCK.store(enabled, Ordering::SeqCst);
    if enabled {
        LOCAL_ONLY_EGRESS_LOCK.store(true, Ordering::SeqCst);
    }
}

/// Returns `true` if either `--local-only`, `HEAV3NS_LOCAL_ONLY=1|true`, or strict air-gap is active.
pub fn is_local_only_egress_locked() -> bool {
    if LOCAL_ONLY_EGRESS_LOCK.load(Ordering::Acquire) || is_strict_air_gap_locked() {
        return true;
    }
    std::env::var("HEAV3NS_LOCAL_ONLY")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Returns `true` if strict zero-network air-gap (`HEAV3NS_AIR_GAP=1|true` or runtime lock) is active.
pub fn is_strict_air_gap_locked() -> bool {
    if STRICT_AIR_GAP_LOCK.load(Ordering::Acquire) {
        return true;
    }
    std::env::var("HEAV3NS_AIR_GAP")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Extracts the normalized host from an HTTP(S) URL and returns `true` ONLY for strict canonical
/// loopback targets (`localhost`, `127.0.0.1`, `[::1]`, `[0:0:0:0:0:0:0:1]`), rejecting:
/// - host-spoofing suffixes (`localhost.evil.com`, `127.0.0.1.nip.io`)
/// - credentials-in-URL confusion (`user@host`, `evil.com@127.0.0.1`)
/// - backslash normalization confusion (`127.0.0.1\@evil.com`)
/// - non-canonical numeric/hex/short IPv4 (`0x7f000001`, `2130706433`, `127.1`, `0.0.0.0`)
/// - IPv6-mapped IPv4 (`[::ffff:127.0.0.1]`) and unspecified `[::]`
/// - non-HTTP(S) schemes (`file://`, `ftp://`, `gopher://`, `ws://`).
pub fn is_loopback_endpoint(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.contains('\\') || trimmed.bytes().any(|b| b <= 0x20) {
        return false;
    }
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .or_else(|| trimmed.strip_prefix("HTTP://"))
        .or_else(|| trimmed.strip_prefix("HTTPS://"))
        .unwrap_or("");
    if rest.is_empty() {
        return false;
    }
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    if authority.starts_with('[') {
        let Some(end) = authority.find(']') else {
            return false;
        };
        let ipv6 = &authority[1..end];
        let after = &authority[end + 1..];
        if !after.is_empty() && !after.starts_with(':') {
            return false;
        }
        if let Some(port_str) = after.strip_prefix(':') {
            if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
                return false;
            }
        }
        return ipv6 == "::1" || ipv6 == "0:0:0:0:0:0:0:1";
    }
    let (host_raw, port_opt) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if let Some(port_str) = port_opt {
        if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    host_raw.eq_ignore_ascii_case("localhost") || host_raw == "127.0.0.1"
}

/// Fail-closed air-gap egress check:
/// - Under strict air-gap (`HEAV3NS_AIR_GAP=1`), rejects ALL outbound URLs (including loopback).
/// - Under local-only mode (`--local-only` / `HEAV3NS_LOCAL_ONLY=1`), rejects any non-strict-loopback URL.
pub fn enforce_local_only_egress(url: &str) -> Result<(), String> {
    if is_strict_air_gap_locked() {
        return Err(format!(
            "STRICT_AIR_GAP_BLOCKED: outbound request to '{url}' blocked because strict zero-network air-gap mode is active (all sockets including loopback denied)."
        ));
    }
    if !is_local_only_egress_locked() {
        return Ok(());
    }
    if is_loopback_endpoint(url) {
        return Ok(());
    }
    Err(format!(
        "AIR_GAP_EGRESS_BLOCKED: outbound request to '{url}' blocked because --local-only / HEAV3NS_LOCAL_ONLY=1 is active (only canonical loopback 127.0.0.1 / localhost / [::1] permitted)."
    ))
}

/// Offline environment variables injected inside `AirGapped` padded rooms so package managers
/// and VCS tools fail fast offline instead of stalling on DNS.
pub const AIR_GAP_OFFLINE_ENV_VARS: &[(&str, &str)] = &[
    ("HEAV3NS_AIR_GAP", "1"),
    ("CARGO_NET_OFFLINE", "true"),
    ("npm_config_offline", "true"),
    ("NPM_CONFIG_OFFLINE", "true"),
    ("PIP_NO_INDEX", "1"),
    ("PIP_DISABLE_PIP_VERSION_CHECK", "1"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("HF_HUB_OFFLINE", "1"),
    ("TRANSFORMERS_OFFLINE", "1"),
];
