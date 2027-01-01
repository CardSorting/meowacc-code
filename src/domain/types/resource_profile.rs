// [LAYER: DOMAIN]
//! Sovereign Resource Budget Profiles & Forward-Deployment Capability Manifests.
//!
//! Pure Domain types (`0%` I/O, `<= 3` structs) enabling `HEAV3NS-MICRO` to adapt its memory
//! footprints, slab capacities, WAL ring bounds, and control-plane capability advertisement
//! deterministically across Desktop workstations, Constrained Containers/SBCs, and Micro-Edge
//! environments (32–128 MiB RAM).

use serde::{Deserialize, Serialize};

/// Canonical runtime resource profile scaling all slab, WAL, queue, and concurrency bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResourceBudgetProfile {
    /// Full workstation workstation profile (default when `full` feature is compiled).
    Desktop,
    /// Headless edge / container / SBC profile (`64–256 MiB` RAM class).
    Constrained,
    /// Extreme compute & memory scarce relay/embedded profile (`<= 64 MiB` RAM class).
    MicroEdge,
}

impl Default for ResourceBudgetProfile {
    fn default() -> Self {
        if cfg!(feature = "micro-relay") && !cfg!(feature = "full") {
            Self::MicroEdge
        } else if cfg!(feature = "headless-edge") && !cfg!(feature = "full") {
            Self::Constrained
        } else {
            Self::Desktop
        }
    }
}

impl ResourceBudgetProfile {
    #[inline]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Constrained => "constrained",
            Self::MicroEdge => "micro-edge",
        }
    }

    pub fn parse_label(raw: &str) -> Option<Self> {
        let t = raw.trim();
        if t.eq_ignore_ascii_case("desktop") || t.eq_ignore_ascii_case("full") {
            Some(Self::Desktop)
        } else if t.eq_ignore_ascii_case("constrained")
            || t.eq_ignore_ascii_case("edge")
            || t.eq_ignore_ascii_case("headless-edge")
            || t.eq_ignore_ascii_case("container")
        {
            Some(Self::Constrained)
        } else if t.eq_ignore_ascii_case("micro")
            || t.eq_ignore_ascii_case("micro-edge")
            || t.eq_ignore_ascii_case("micro_edge")
            || t.eq_ignore_ascii_case("micro-relay")
            || t.eq_ignore_ascii_case("embedded")
        {
            Some(Self::MicroEdge)
        } else {
            None
        }
    }

    /// Derives a safe profile automatically from an explicit memory budget in MiB.
    #[inline]
    pub const fn from_memory_budget_mb(budget_mb: u32) -> Self {
        if budget_mb <= 64 {
            Self::MicroEdge
        } else if budget_mb <= 256 {
            Self::Constrained
        } else {
            Self::Desktop
        }
    }

    /// Returns the deterministic hard memory & concurrency limits for this profile.
    #[inline]
    pub const fn limits(self) -> ResourceBudgetLimits {
        match self {
            Self::Desktop => ResourceBudgetLimits {
                memory_budget_mb: 512,
                arena_capacity_bytes: 16 * 1024 * 1024,
                wal_max_ram_events_per_stream: 4_096,
                wal_max_ram_seq_hashes: 16_384,
                stdio_max_frame_bytes: 4 * 1024 * 1024,
                equilibrium_class_c_cap: 8,
                queue_max_terminal_retained: 10_000,
                lazy_background_tasks: false,
            },
            Self::Constrained => ResourceBudgetLimits {
                memory_budget_mb: 128,
                arena_capacity_bytes: 1024 * 1024,
                wal_max_ram_events_per_stream: 256,
                wal_max_ram_seq_hashes: 1_024,
                stdio_max_frame_bytes: 512 * 1024,
                equilibrium_class_c_cap: 2,
                queue_max_terminal_retained: 1_024,
                lazy_background_tasks: true,
            },
            Self::MicroEdge => ResourceBudgetLimits {
                memory_budget_mb: 48,
                arena_capacity_bytes: 256 * 1024,
                wal_max_ram_events_per_stream: 64,
                wal_max_ram_seq_hashes: 256,
                stdio_max_frame_bytes: 256 * 1024,
                equilibrium_class_c_cap: 1,
                queue_max_terminal_retained: 256,
                lazy_background_tasks: true,
            },
        }
    }
}

/// Deterministic numeric memory, buffer, and concurrency ceilings derived from a `ResourceBudgetProfile`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceBudgetLimits {
    pub memory_budget_mb: u32,
    pub arena_capacity_bytes: usize,
    pub wal_max_ram_events_per_stream: usize,
    pub wal_max_ram_seq_hashes: usize,
    pub stdio_max_frame_bytes: usize,
    pub equilibrium_class_c_cap: usize,
    pub queue_max_terminal_retained: usize,
    pub lazy_background_tasks: bool,
}

/// Machine-readable capability manifest advertised during `hello` handshakes and `--headless-probe`
/// so upstream orchestrators can collaborate seamlessly with forward-deployed constrained nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCapabilitiesManifest {
    pub runtime: String,
    pub version: String,
    pub resource_profile: ResourceBudgetProfile,
    pub memory_budget_mb: u32,
    pub max_frame_bytes: usize,
    pub target_arch: String,
    pub target_os: String,
    pub tokio_flavor: String,
    pub compiled_features: Vec<String>,
    pub wire_formats: Vec<String>,
    pub degraded_fallbacks: Vec<String>,
}

impl RuntimeCapabilitiesManifest {
    /// Builds the deterministic manifest reflecting compile-time features and active resource profile.
    pub fn for_profile(profile: ResourceBudgetProfile) -> Self {
        let limits = profile.limits();
        let mut features = Vec::with_capacity(6);
        let mut fallbacks = Vec::with_capacity(4);
        if cfg!(feature = "full") {
            features.push("full".to_string());
        }
        if cfg!(feature = "headless-edge") {
            features.push("headless-edge".to_string());
        }
        if cfg!(feature = "micro-relay") {
            features.push("micro-relay".to_string());
        }
        if cfg!(feature = "runtime-mt") {
            features.push("runtime-mt".to_string());
        } else {
            fallbacks.push("tokio:current_thread".to_string());
        }
        if cfg!(feature = "joy-oxc") {
            features.push("joy-oxc".to_string());
        } else {
            fallbacks.push("joy_js_ts:polyglot_scanner".to_string());
        }
        if cfg!(feature = "joy-parallel") {
            features.push("joy-parallel".to_string());
        } else {
            fallbacks.push("joy_scan:single_thread".to_string());
        }
        if cfg!(feature = "desktop-cua") {
            features.push("desktop-cua".to_string());
        } else {
            fallbacks.push("desktop_cua:offload_or_cdp_only".to_string());
        }
        Self {
            runtime: "heav3ns-micro".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            resource_profile: profile,
            memory_budget_mb: limits.memory_budget_mb,
            max_frame_bytes: limits.stdio_max_frame_bytes,
            target_arch: std::env::consts::ARCH.to_string(),
            target_os: std::env::consts::OS.to_string(),
            tokio_flavor: if cfg!(feature = "runtime-mt") {
                "multi_thread".to_string()
            } else {
                "current_thread".to_string()
            },
            compiled_features: features,
            wire_formats: vec!["jsonl".to_string(), "hctl-v1".to_string()],
            degraded_fallbacks: fallbacks,
        }
    }
}

// Tier-4 compile-time size proof: ResourceBudgetLimits stays compact (<= 64 bytes).
const _: () = {
    assert!(std::mem::size_of::<ResourceBudgetProfile>() == 1);
    assert!(std::mem::size_of::<ResourceBudgetLimits>() <= 64);
};
