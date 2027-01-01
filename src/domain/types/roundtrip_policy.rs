// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};

/// Zero-warm freshness & negative-caching policy governing `RoundtripReductionAdapter`.
/// All TTLs are strictly on-demand (zero cron warmers, zero background polling keep-alives).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundtripFreshnessPolicy {
    pub git_status_ttl_ms: u64,
    pub git_history_ttl_ms: u64,
    pub git_remote_ttl_ms: u64,
    pub project_discover_ttl_ms: u64,
    pub negative_missing_ttl_ms: u64,
    pub local_probe_positive_ttl_ms: u64,
    pub local_probe_negative_ttl_ms: u64,
    pub cloud_probe_ttl_ms: u64,
    pub http_transient_retries: u8,
}

impl Default for RoundtripFreshnessPolicy {
    fn default() -> Self {
        Self {
            git_status_ttl_ms: 2_000,
            git_history_ttl_ms: 5_000,
            git_remote_ttl_ms: 10_000,
            project_discover_ttl_ms: 5_000,
            negative_missing_ttl_ms: 10_000,
            local_probe_positive_ttl_ms: 5_000,
            local_probe_negative_ttl_ms: 10_000,
            cloud_probe_ttl_ms: 15_000,
            http_transient_retries: 1,
        }
    }
}

/// Resolution disposition recorded for every read routed through `RoundtripReductionAdapter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoundtripCacheDisposition {
    DirectFastPath,
    FreshHit,
    NotModified304,
    NegativeHit,
    CoalescedSingleFlight,
    OriginMiss,
    FailOpenFallback,
}

impl RoundtripCacheDisposition {
    pub const fn as_header_token(self) -> &'static str {
        match self {
            Self::DirectFastPath => "direct-fast-path",
            Self::FreshHit => "fresh-hit",
            Self::NotModified304 => "not-modified-304",
            Self::NegativeHit => "negative-hit",
            Self::CoalescedSingleFlight => "coalesced-single-flight",
            Self::OriginMiss => "origin-miss",
            Self::FailOpenFallback => "fail-open-fallback",
        }
    }
}

/// Point-in-time headless diagnostics for `RoundtripReductionAdapter`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundtripAdapterStats {
    pub direct_fast_path_hits: u64,
    pub fresh_cache_hits: u64,
    pub not_modified_304_hits: u64,
    pub negative_cache_hits: u64,
    pub single_flight_coalesced: u64,
    pub fail_open_fallbacks: u64,
    pub origin_loads: u64,
    pub subprocesses_avoided: u64,
    pub cached_entries: usize,
    pub cached_bytes: usize,
    pub negative_entries: usize,
    pub workspace_epoch: u64,
}
