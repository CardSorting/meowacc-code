// [LAYER: INFRASTRUCTURE]
//! Connect-Time DNS-Rebinding SSRF Resolver (`SsrfSafeDnsResolver`), WHATWG IP-Literal Guard,
//! Fail-Closed Zero-Redirect HTTP Client Builders, and Chunk-Bounded HTTP Body Readers.
//!
//! Transferred from MEOW96 (`src/infrastructure/outbox_dispatcher.rs`, `ADR-0004`, `ADR-0008`, `PM-002`):
//! - Eliminates DNS-rebinding TOCTOU by validating resolved IPs directly inside `reqwest::dns::Resolve`
//!   at connect time while sharing a single TLS/rustls connection pool across calls.
//! - Closes `reqwest`'s IP-literal bypass of custom resolvers via explicit WHATWG `reqwest::Url` parsing.
//! - Never falls back to `reqwest::Client::new()` / `Default` (which would silently enable redirects).
//! - Streams response bodies chunk-by-chunk up to `max_bytes` so hostile servers cannot trigger OOM.

use crate::plumbing::vision_and_dom::{is_blocked_ssrf_host, is_forbidden_ssrf_ip};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Connect-time DNS policy governing `SsrfSafeDnsResolver`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SsrfDnsPolicy {
    /// Blocks all private RFC1918, loopback, CGNAT, IMDS, link-local, ULA, and special-use IPs.
    Strict,
    /// Allows strictly loopback (`127.0.0.0/8`, `::1`, `::ffff:127.0.0.0/104`) while STILL blocking
    /// RFC1918/IMDS/CGNAT/link-local/ULA at connect time.
    AllowLoopback,
    /// Allows user-configured localhost & LAN LLM gateways (e.g. Ollama/vLLM on RFC1918) while
    /// unconditionally blocking cloud IMDS & link-local endpoints (`169.254.0.0/16`, `fe80::/10`,
    /// `100.100.100.200`, `fd00:ec2::254`, and IPv4-mapped IMDS) at connect time.
    BlockCloudImdsOnly,
}

/// Connect-time DNS resolver enforcing SSRF IP filtering directly inside a shared `reqwest::Client`.
/// Eliminates both DNS-rebinding TOCTOU and per-request TLS/rustls client reconstruction.
#[derive(Debug, Clone, Copy)]
pub struct SsrfSafeDnsResolver {
    pub policy: SsrfDnsPolicy,
}

impl SsrfSafeDnsResolver {
    pub const fn strict() -> Self {
        Self {
            policy: SsrfDnsPolicy::Strict,
        }
    }

    pub const fn loopback_allowed() -> Self {
        Self {
            policy: SsrfDnsPolicy::AllowLoopback,
        }
    }

    pub const fn imds_blocked() -> Self {
        Self {
            policy: SsrfDnsPolicy::BlockCloudImdsOnly,
        }
    }

    #[inline]
    pub fn is_ip_allowed(&self, ip: IpAddr) -> bool {
        match self.policy {
            SsrfDnsPolicy::Strict => !is_forbidden_ssrf_ip(ip),
            SsrfDnsPolicy::AllowLoopback => is_strict_loopback_ip(ip) || !is_forbidden_ssrf_ip(ip),
            SsrfDnsPolicy::BlockCloudImdsOnly => !is_cloud_imds_or_link_local_ip(ip),
        }
    }
}

#[inline]
fn is_cloud_imds_or_link_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_link_local() // 169.254.0.0/16 (AWS/GCP/Azure/DO IMDS)
                || o == [100, 100, 100, 200] // Alibaba Cloud IMDS
                || v4.is_unspecified()
                || o[0] == 0
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return false;
            }
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_cloud_imds_or_link_local_ip(IpAddr::V4(mapped));
            }
            let seg = v6.segments();
            if matches!(
                seg[0..6],
                [0, 0, 0, 0, 0, 0]
                    | [0, 0, 0, 0, 0xffff, 0]
                    | [0x0064, 0xff9b, 0, 0, 0, 0]
            ) {
                let embedded = std::net::Ipv4Addr::from(((seg[6] as u32) << 16) | (seg[7] as u32));
                if is_cloud_imds_or_link_local_ip(IpAddr::V4(embedded)) {
                    return true;
                }
            }
            v6.is_unspecified()
                || (seg[0] & 0xffc0 == 0xfe80) // fe80::/10 link-local
                || (seg[0] == 0xfd00 && seg[1] == 0x0ec2) // AWS EC2 IPv6 IMDS fd00:ec2::254
                || (seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2] == 0x0001) // RFC 8215 local-use NAT64 64:ff9b:1::/48
                || seg[0] == 0x2002 // 6to4 tunneling (embeds arbitrary IPv4 in seg[1..=2])
                || (seg[0] == 0x2001 && seg[1] == 0x0000) // Teredo tunneling (obfuscated IPv4)
        }
    }
}

#[inline]
fn is_strict_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

impl Resolve for SsrfSafeDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        let policy = self.policy;
        Box::pin(async move {
            let addrs = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { Box::new(e) })?;
            let resolver = SsrfSafeDnsResolver { policy };
            let mut verified: Vec<SocketAddr> = Vec::new();
            for sock in addrs {
                if !resolver.is_ip_allowed(sock.ip()) {
                    let err: Box<dyn std::error::Error + Send + Sync> =
                        Box::new(std::io::Error::new(
                            std::io::ErrorKind::PermissionDenied,
                            format!(
                                "SSRF_DNS_REBIND_BLOCKED: resolved IP '{}' for host '{host}' is forbidden",
                                sock.ip()
                            ),
                        ));
                    return Err(err);
                }
                verified.push(sock);
            }
            if verified.is_empty() {
                let err: Box<dyn std::error::Error + Send + Sync> = Box::new(std::io::Error::new(
                    std::io::ErrorKind::AddrNotAvailable,
                    format!("SSRF_DNS_EMPTY: resolution returned no addresses for '{host}'"),
                ));
                return Err(err);
            }
            let iter: Addrs = Box::new(verified.into_iter());
            Ok(iter)
        })
    }
}

/// Explicit WHATWG URL + IP-literal SSRF validator (covers `reqwest` skipping custom `Resolve`
/// when a URL targets a raw IPv4/IPv6 literal, `MEOW96 ADR-0008`).
pub fn validate_whatwg_url_ssrf(url: &str, allow_loopback: bool) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url)
        .map_err(|e| format!("SSRF_INVALID_URL: '{url}' failed WHATWG parse: {e}"))?;
    let scheme = parsed.scheme();
    if scheme != "https" && scheme != "http" {
        return Err(format!(
            "SSRF_SCHEME_BLOCKED: unsupported URL scheme '{scheme}'"
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("SSRF_USERINFO_BLOCKED: embedded credentials in URL are forbidden".to_string());
    }
    let Some(host_str) = parsed.host_str() else {
        return Err("SSRF_MISSING_HOST: URL has no host".to_string());
    };
    let bare = host_str.trim_matches(|c| c == '[' || c == ']');
    let trimmed_dot = bare.trim_end_matches('.');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if allow_loopback && is_strict_loopback_ip(ip) {
            return Ok(());
        }
        if is_forbidden_ssrf_ip(ip) {
            return Err(format!(
                "SSRF_IP_LITERAL_BLOCKED: literal IP '{ip}' is forbidden"
            ));
        }
        return Ok(());
    }
    if allow_loopback && trimmed_dot.eq_ignore_ascii_case("localhost") {
        return Ok(());
    }
    if is_blocked_ssrf_host(bare)
        || (trimmed_dot.len() >= 6
            && trimmed_dot.as_bytes()[trimmed_dot.len() - 6..].eq_ignore_ascii_case(b".local"))
    {
        return Err(format!(
            "SSRF_HOST_BLOCKED: host '{bare}' is blocked by SSRF policy"
        ));
    }
    Ok(())
}

/// Pre-send WHATWG URL + raw IP-literal Cloud-IMDS validator paired with `SsrfSafeDnsResolver::imds_blocked()`.
/// Covers `reqwest` skipping custom `Resolve` on raw IPv4/IPv6 literals (including octal/hex/decimal/mapped
/// encodings normalized by `reqwest::Url::parse`) while permitting user-configured localhost & LAN LLM gateways.
pub fn validate_whatwg_url_ssrf_imds_only(url: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url)
        .map_err(|e| format!("SSRF_INVALID_URL: '{url}' failed WHATWG parse: {e}"))?;
    let scheme = parsed.scheme();
    if scheme != "https" && scheme != "http" {
        return Err(format!(
            "SSRF_SCHEME_BLOCKED: unsupported URL scheme '{scheme}'"
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("SSRF_USERINFO_BLOCKED: embedded credentials in URL are forbidden".to_string());
    }
    let Some(host_str) = parsed.host_str() else {
        return Err("SSRF_MISSING_HOST: URL has no host".to_string());
    };
    let bare = host_str.trim_matches(|c| c == '[' || c == ']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_cloud_imds_or_link_local_ip(ip) {
            return Err(format!(
                "SSRF_IMDS_IP_LITERAL_BLOCKED: cloud IMDS/link-local literal IP '{ip}' is forbidden"
            ));
        }
        return Ok(());
    }
    let trimmed_dot = bare.trim_end_matches('.');
    if trimmed_dot.eq_ignore_ascii_case("metadata.google.internal")
        || trimmed_dot.eq_ignore_ascii_case("metadata.goog")
        || trimmed_dot.eq_ignore_ascii_case("metadata.azure.com")
        || trimmed_dot.eq_ignore_ascii_case("instance-data")
        || trimmed_dot.eq_ignore_ascii_case("metadata")
    {
        return Err(format!(
            "SSRF_IMDS_HOST_BLOCKED: cloud metadata host '{bare}' is forbidden"
        ));
    }
    Ok(())
}

/// Builds a fail-closed, zero-redirect (`Policy::none()`), proxy-free (`no_proxy()`) `reqwest::Client`,
/// always armed with connect-time `SsrfSafeDnsResolver`:
/// - `enforce_ssrf_dns == true`: strict resolver blocking loopback + private + IMDS + CGNAT.
/// - `enforce_ssrf_dns == false`: loopback-aware resolver permitting strictly loopback IPs while
///   STILL blocking RFC1918/IMDS/CGNAT/ULA at connect time (defeating DNS-rebinding pivots).
pub fn build_fail_closed_http_client(
    connect_timeout: Duration,
    request_timeout: Option<Duration>,
    pool_max_idle: usize,
    enforce_ssrf_dns: bool,
) -> Result<reqwest::Client, String> {
    let resolver = if enforce_ssrf_dns {
        SsrfSafeDnsResolver::strict()
    } else {
        SsrfSafeDnsResolver::loopback_allowed()
    };
    let mut builder = reqwest::Client::builder()
        .connect_timeout(connect_timeout)
        .pool_max_idle_per_host(pool_max_idle.max(1))
        .tcp_nodelay(true)
        .no_proxy()
        .redirect(Policy::none())
        .dns_resolver(Arc::new(resolver));
    if let Some(t) = request_timeout {
        builder = builder.timeout(t);
    }
    builder
        .build()
        .map_err(|e| format!("FAIL_CLOSED_HTTP_CLIENT_INIT: {e}"))
}

/// Shared zero-redirect, proxy-free, connect-time DNS-rebinding SSRF-guarded HTTP client.
pub fn shared_ssrf_guarded_http_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            build_fail_closed_http_client(Duration::from_secs(15), None, 8, true)
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Shared zero-redirect, proxy-free HTTP client for explicitly authorized loopback endpoints.
pub fn shared_loopback_http_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            build_fail_closed_http_client(Duration::from_secs(10), None, 4, false)
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Streams an HTTP response body chunk-by-chunk up to `max_bytes`, failing closed BEFORE
/// buffering runaway payloads (anti-OOM defense for external HTTP runners & clients).
/// Returns `(bytes, truncated)` when `truncate_on_cap` is true, or `Err` when false.
pub async fn read_bounded_http_body(
    mut resp: reqwest::Response,
    max_bytes: usize,
    label: &str,
    truncate_on_cap: bool,
) -> Result<(Vec<u8>, bool), String> {
    let hint = resp
        .content_length()
        .and_then(|n| usize::try_from(n).ok())
        .map(|n| n.min(max_bytes).min(64 * 1024))
        .unwrap_or(0);
    let mut out = Vec::with_capacity(hint);
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("{label}: response stream read failed: {e}"))?
    {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            if truncate_on_cap {
                let rem = max_bytes.saturating_sub(out.len());
                if rem > 0 {
                    out.extend_from_slice(&chunk[..rem]);
                }
                return Ok((out, true));
            }
            return Err(format!(
                "{label}: response payload exceeded {max_bytes}-byte hard cap"
            ));
        }
        out.extend_from_slice(&chunk);
    }
    Ok((out, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatwg_ssrf_guard_blocks_obfuscated_and_private_ip_literals_and_allows_public() {
        assert!(validate_whatwg_url_ssrf("https://example.com/api", false).is_ok());
        assert!(validate_whatwg_url_ssrf("https://1.1.1.1/dns-query", false).is_ok());
        assert!(validate_whatwg_url_ssrf("https://fcdn.com/hooks", false).is_ok());
        assert!(validate_whatwg_url_ssrf("http://127.0.0.1:8080/health", true).is_ok());
        for bad in [
            "http://127.0.0.1:8080/secret",
            "https://[::ffff:127.0.0.1]/hook",
            "https://[::ffff:169.254.169.254]/latest/meta-data/",
            "https://169.254.169.254/latest/meta-data/",
            "https://100.64.0.1/cgnat",
            "https://198.18.0.1/bench",
            "https://240.0.0.1/reserved",
            "https://0177.0.0.1/octal",
            "https://0xa9.0xfe.0xa9.0xfe/hex",
            "https://user:pass@example.com/secret",
            "https://localhost./admin",
            "https://service.local/internal",
            "file:///etc/passwd",
        ] {
            assert!(
                validate_whatwg_url_ssrf(bad, false).is_err(),
                "expected SSRF block for {bad}"
            );
        }
    }
}
