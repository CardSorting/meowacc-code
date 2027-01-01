// [LAYER: DOMAIN]
//! Pure Domain models for Workspace Build-Cache Hygiene & Git Maintenance Sweeping.
//! Wire-compatible with HEAV3NS-MICRO / MEOWACC RPCs while adding structured `warnings` observability.
//! Hard Invariant: 0% I/O.

use crate::plumbing::hygiene_utils::{
    classify_disk_pressure_slug, format_bytes_human, normalize_protected_rel_path,
};
use serde::{Deserialize, Serialize};

pub const DEFAULT_HYGIENE_INTERVAL_SECS: u64 = 6 * 3600;
pub const DEFAULT_MIN_ARTIFACT_AGE_SECS: u64 = 30 * 60;
pub const DEFAULT_STALE_FULL_TARGET_AGE_SECS: u64 = 24 * 3600;
pub const DEFAULT_SURGICAL_PRUNE_THRESHOLD_BYTES: u64 = 512 * 1024 * 1024;
pub const DEFAULT_RECLAIM_THRESHOLD_BYTES: u64 = 1_536 * 1024 * 1024;
pub const DEFAULT_MAX_TARGET_CACHE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const DEFAULT_GIT_GC_LOOSE_THRESHOLD: usize = 500;
pub const DEFAULT_LOW_DISK_FREE_BYTES: u64 = 10 * 1024 * 1024 * 1024;
pub const DEFAULT_MAX_WALK_ENTRIES: usize = 50_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HygieneArtifactKind {
    RustTarget,
    SwiftBuild,
    FrontendBuild,
    TypeScriptIncremental,
    WranglerCache,
    PythonCache,
    OsMetadata,
    GitObjects,
    ProtectedDependency,
    ProtectedLocalState,
    StaleTrashRecovery,
    OtherCache,
}

impl HygieneArtifactKind {
    pub fn display_label(self) -> &'static str {
        match self {
            Self::RustTarget => "Rust build cache",
            Self::SwiftBuild => "Swift build cache",
            Self::FrontendBuild => "Frontend build output",
            Self::TypeScriptIncremental => "TypeScript incremental cache",
            Self::WranglerCache => "Wrangler local cache",
            Self::PythonCache => "Python cache",
            Self::OsMetadata => "OS metadata",
            Self::GitObjects => "Git object store",
            Self::ProtectedDependency => "Dependencies (kept)",
            Self::ProtectedLocalState => "Local dev state (kept)",
            Self::StaleTrashRecovery => "Interrupted sweep recovery",
            Self::OtherCache => "Tool build cache",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HygieneCandidateAction {
    Sweep,
    PruneSurgical,
    KeepProtected,
    SkipActive,
    SkipTracked,
    SkipFresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiskPressureLevel {
    Healthy,
    Elevated,
    High,
    Critical,
}

impl DiskPressureLevel {
    pub fn evaluate(free_bytes: u64, total_bytes: u64, low_disk_free_bytes: u64) -> Self {
        match classify_disk_pressure_slug(free_bytes, total_bytes, low_disk_free_bytes) {
            "critical" => Self::Critical,
            "high" => Self::High,
            "elevated" => Self::Elevated,
            _ => Self::Healthy,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Elevated => "elevated",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    pub fn is_urgent(self) -> bool {
        matches!(self, Self::High | Self::Critical)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HygieneSweepMode {
    Audit,
    Scheduled,
    Manual,
}

impl HygieneSweepMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Audit => "audit",
            Self::Scheduled => "scheduled",
            Self::Manual => "manual",
        }
    }
}

fn default_stale_full_target_age_secs() -> u64 {
    DEFAULT_STALE_FULL_TARGET_AGE_SECS
}

fn default_surgical_prune_threshold_bytes() -> u64 {
    DEFAULT_SURGICAL_PRUNE_THRESHOLD_BYTES
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HygieneSchedulePolicy {
    pub enabled: bool,
    pub interval_secs: u64,
    pub min_artifact_age_secs: u64,
    #[serde(default = "default_stale_full_target_age_secs")]
    pub stale_full_target_age_secs: u64,
    #[serde(default = "default_surgical_prune_threshold_bytes")]
    pub surgical_prune_threshold_bytes: u64,
    pub reclaim_threshold_bytes: u64,
    pub max_target_cache_bytes: u64,
    pub git_gc_loose_threshold: usize,
    pub low_disk_free_bytes: u64,
    pub sweep_git_gc: bool,
    pub include_node_modules: bool,
    pub max_walk_entries: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protected_paths: Vec<String>,
}

impl Default for HygieneSchedulePolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_secs: DEFAULT_HYGIENE_INTERVAL_SECS,
            min_artifact_age_secs: DEFAULT_MIN_ARTIFACT_AGE_SECS,
            stale_full_target_age_secs: DEFAULT_STALE_FULL_TARGET_AGE_SECS,
            surgical_prune_threshold_bytes: DEFAULT_SURGICAL_PRUNE_THRESHOLD_BYTES,
            reclaim_threshold_bytes: DEFAULT_RECLAIM_THRESHOLD_BYTES,
            max_target_cache_bytes: DEFAULT_MAX_TARGET_CACHE_BYTES,
            git_gc_loose_threshold: DEFAULT_GIT_GC_LOOSE_THRESHOLD,
            low_disk_free_bytes: DEFAULT_LOW_DISK_FREE_BYTES,
            sweep_git_gc: true,
            include_node_modules: false,
            max_walk_entries: DEFAULT_MAX_WALK_ENTRIES,
            protected_paths: Vec::new(),
        }
    }
}

impl HygieneSchedulePolicy {
    pub fn sanitized(mut self) -> Self {
        self.interval_secs = self.interval_secs.clamp(300, 30 * 24 * 3600);
        self.min_artifact_age_secs = self.min_artifact_age_secs.min(7 * 24 * 3600);
        self.stale_full_target_age_secs = self
            .stale_full_target_age_secs
            .max(self.min_artifact_age_secs)
            .min(90 * 24 * 3600);
        self.surgical_prune_threshold_bytes = self
            .surgical_prune_threshold_bytes
            .clamp(16 * 1024 * 1024, 50 * 1024 * 1024 * 1024);
        self.reclaim_threshold_bytes = self
            .reclaim_threshold_bytes
            .clamp(32 * 1024 * 1024, 100 * 1024 * 1024 * 1024);
        self.max_target_cache_bytes = self
            .max_target_cache_bytes
            .clamp(64 * 1024 * 1024, 100 * 1024 * 1024 * 1024);
        self.git_gc_loose_threshold = self.git_gc_loose_threshold.clamp(50, 50_000);
        self.max_walk_entries = self.max_walk_entries.clamp(1_000, 250_000);
        self.protected_paths = self
            .protected_paths
            .into_iter()
            .filter_map(|p| normalize_protected_rel_path(&p))
            .take(64)
            .collect();
        self
    }

    /// Deterministic FNV-1a-64 fingerprint of all policy knobs so audit caches never collide across policies.
    pub fn policy_fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |bytes: &[u8]| {
            for &b in bytes {
                h ^= b as u64;
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&[
            u8::from(self.enabled),
            u8::from(self.sweep_git_gc),
            u8::from(self.include_node_modules),
        ]);
        mix(&self.interval_secs.to_le_bytes());
        mix(&self.min_artifact_age_secs.to_le_bytes());
        mix(&self.stale_full_target_age_secs.to_le_bytes());
        mix(&self.surgical_prune_threshold_bytes.to_le_bytes());
        mix(&self.reclaim_threshold_bytes.to_le_bytes());
        mix(&self.max_target_cache_bytes.to_le_bytes());
        mix(&(self.git_gc_loose_threshold as u64).to_le_bytes());
        mix(&self.low_disk_free_bytes.to_le_bytes());
        mix(&(self.max_walk_entries as u64).to_le_bytes());
        for p in &self.protected_paths {
            mix(p.as_bytes());
            mix(&[0]);
        }
        h
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HygieneArtifactCandidate {
    pub relative_path: String,
    pub kind: HygieneArtifactKind,
    pub size_bytes: u64,
    pub file_count: usize,
    pub age_secs: u64,
    pub action: HygieneCandidateAction,
    pub reason: String,
    #[serde(default)]
    pub size_estimated: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HygieneLedgerState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_root: Option<String>,
    pub last_sweep_at_ms: u64,
    pub last_audit_at_ms: u64,
    pub last_reclaimed_bytes: u64,
    pub total_reclaimed_bytes: u64,
    pub sweep_count: u64,
    pub consecutive_failures: u32,
    pub cooldown_until_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HygieneSweepReport {
    pub workspace_root: String,
    pub mode: HygieneSweepMode,
    pub started_at_ms: u64,
    pub duration_ms: u64,
    pub reclaimable_bytes: u64,
    pub reclaimed_bytes: u64,
    pub removed_count: usize,
    pub git_gc_ran: bool,
    pub git_loose_objects_before: usize,
    pub git_bytes_before: u64,
    pub git_bytes_after: u64,
    pub cas_reconciled: bool,
    pub disk_free_bytes: u64,
    pub disk_total_bytes: u64,
    pub disk_pressure: DiskPressureLevel,
    pub walk_budget_reached: bool,
    pub removed_items: Vec<HygieneArtifactCandidate>,
    pub untouched_advisories: Vec<HygieneArtifactCandidate>,
    pub skipped_items: Vec<HygieneArtifactCandidate>,
    pub orphan_process_advisories: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub next_scheduled_at_ms: u64,
    pub summary: String,
}

impl HygieneSweepReport {
    pub fn format_human_report(&self) -> String {
        let mut lines = Vec::new();
        let mode_title = match self.mode {
            HygieneSweepMode::Audit => "Workspace Hygiene Audit (Dry Run)",
            HygieneSweepMode::Scheduled => "Scheduled Workspace Hygiene Sweep",
            HygieneSweepMode::Manual => "Workspace Hygiene Sweep",
        };
        lines.push(format!("{mode_title} — {}", self.workspace_root));
        lines.push(self.summary.clone());
        lines.push(format!(
            "Disk health: {} free / {} total ({})",
            format_bytes_human(self.disk_free_bytes),
            format_bytes_human(self.disk_total_bytes),
            self.disk_pressure.as_str()
        ));

        if !self.removed_items.is_empty() {
            let heading = if self.mode == HygieneSweepMode::Audit {
                "Reclaimable Build Caches"
            } else {
                "Removed / Compacted"
            };
            lines.push(String::new());
            lines.push(heading.to_string());
            for item in &self.removed_items {
                lines.push(format!(
                    "  - {} — {} ({}, {} files)",
                    item.relative_path,
                    format_bytes_human(item.size_bytes),
                    item.kind.display_label(),
                    item.file_count
                ));
            }
        }

        if self.git_gc_ran {
            let saved = self.git_bytes_before.saturating_sub(self.git_bytes_after);
            lines.push(format!(
                "  - .git/ — {} -> {} ({} saved via git gc; {} loose objects before)",
                format_bytes_human(self.git_bytes_before),
                format_bytes_human(self.git_bytes_after),
                format_bytes_human(saved),
                self.git_loose_objects_before
            ));
        } else if self.mode == HygieneSweepMode::Audit && self.git_loose_objects_before > 0 {
            lines.push(format!(
                "  - .git/ — {} ({} loose objects)",
                format_bytes_human(self.git_bytes_before),
                self.git_loose_objects_before
            ));
        }

        if !self.untouched_advisories.is_empty() {
            lines.push(String::new());
            lines.push("Left Untouched (Protected)".to_string());
            for item in &self.untouched_advisories {
                lines.push(format!(
                    "  - {} — {} ({})",
                    item.relative_path,
                    format_bytes_human(item.size_bytes),
                    item.reason
                ));
            }
        }

        if !self.skipped_items.is_empty() {
            lines.push(String::new());
            lines.push("Skipped (Active / Fresh / Tracked)".to_string());
            for item in &self.skipped_items {
                lines.push(format!(
                    "  - {} — {} ({})",
                    item.relative_path,
                    format_bytes_human(item.size_bytes),
                    item.reason
                ));
            }
        }

        if !self.orphan_process_advisories.is_empty() {
            lines.push(String::new());
            lines.push("Long-Running Workspace Processes (Left Untouched)".to_string());
            for note in &self.orphan_process_advisories {
                lines.push(format!("  - {note}"));
            }
        }

        if !self.warnings.is_empty() {
            lines.push(String::new());
            lines.push("Observability Warnings".to_string());
            for w in &self.warnings {
                lines.push(format!("  - {w}"));
            }
        }

        lines.join("\n")
    }
}
