// [LAYER: DOMAIN]
//! Canonical domain entities, value objects, configuration models, and audit/rot/zenith reports.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Zone {
    Domain,
    Core,
    Infrastructure,
    Plumbing,
    Ui,
}

impl Zone {
    pub fn as_str(&self) -> &'static str {
        match self {
            Zone::Domain => "domain",
            Zone::Core => "core",
            Zone::Infrastructure => "infrastructure",
            Zone::Plumbing => "plumbing",
            Zone::Ui => "ui",
        }
    }

    pub fn from_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "domain" => Some(Zone::Domain),
            "core" => Some(Zone::Core),
            "infrastructure" | "infra" | "adapters" => Some(Zone::Infrastructure),
            "plumbing" | "utils" | "util" => Some(Zone::Plumbing),
            "ui" | "cli" | "views" | "frontend" => Some(Zone::Ui),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Strict,
    Relaxed,
    Safety,
    Zenith,
}

impl Theme {
    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "strict" => Some(Theme::Strict),
            "relaxed" => Some(Theme::Relaxed),
            "safety" => Some(Theme::Safety),
            "zenith" => Some(Theme::Zenith),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Theme::Strict => "strict",
            Theme::Relaxed => "relaxed",
            Theme::Safety => "safety",
            Theme::Zenith => "zenith",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LayerRuleConfig {
    pub optimal_logic_density: f64,
    #[serde(alias = "maxIOEntropy")]
    pub max_io_entropy: f64,
    pub max_complexity: usize,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileSizeTiers {
    pub fat_module_warning: usize,
    pub tier1_max: usize,
    pub tier2_max: usize,
    pub hard_simplicity_cap: usize,
}

impl Default for FileSizeTiers {
    fn default() -> Self {
        Self {
            fat_module_warning: 800,
            tier1_max: 1000,
            tier2_max: 1500,
            hard_simplicity_cap: 2500,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GlobalConfig {
    pub max_path_depth: usize,
    pub max_relative_import_depth: usize,
    pub integrity_alert_threshold: f64,
    pub file_size_tiers: FileSizeTiers,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            max_path_depth: 4,
            max_relative_import_depth: 3,
            integrity_alert_threshold: 0.7,
            file_size_tiers: FileSizeTiers::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StabilityConfig {
    pub version: String,
    pub theme: String,
    pub layers: BTreeMap<String, LayerRuleConfig>,
    pub global: GlobalConfig,
    pub composition_roots: Vec<String>,
    pub exclude: Vec<String>,
}

impl Default for StabilityConfig {
    fn default() -> Self {
        let mut layers = BTreeMap::new();
        layers.insert(
            "domain".into(),
            LayerRuleConfig {
                optimal_logic_density: 0.15,
                max_io_entropy: 0.0,
                max_complexity: 5000,
                paths: vec!["src/domain".into(), "domain".into()],
            },
        );
        layers.insert(
            "core".into(),
            LayerRuleConfig {
                optimal_logic_density: 0.05,
                max_io_entropy: 0.0,
                max_complexity: 3000,
                paths: vec!["src/core".into(), "core".into()],
            },
        );
        layers.insert(
            "infrastructure".into(),
            LayerRuleConfig {
                optimal_logic_density: 0.05,
                max_io_entropy: 1.0,
                max_complexity: 10000,
                paths: vec![
                    "src/infrastructure".into(),
                    "infrastructure".into(),
                    "src/adapters".into(),
                    "src/services".into(),
                    "src/integrations".into(),
                    "src/hosts".into(),
                ],
            },
        );
        layers.insert(
            "plumbing".into(),
            LayerRuleConfig {
                optimal_logic_density: 0.0,
                max_io_entropy: 0.0,
                max_complexity: 500,
                paths: vec![
                    "src/plumbing".into(),
                    "plumbing".into(),
                    "src/utils".into(),
                    "utils".into(),
                    "src/shared/utils".into(),
                ],
            },
        );
        layers.insert(
            "ui".into(),
            LayerRuleConfig {
                optimal_logic_density: 0.0,
                max_io_entropy: 1.0,
                max_complexity: 15000,
                paths: vec![
                    "src/ui".into(),
                    "ui".into(),
                    "src/cli".into(),
                    "webview-ui".into(),
                    "frontend".into(),
                    "src/views".into(),
                    "src/components".into(),
                ],
            },
        );

        Self {
            version: "1.0.0".into(),
            theme: "strict".into(),
            layers,
            global: GlobalConfig {
                max_path_depth: 4,
                max_relative_import_depth: 3,
                integrity_alert_threshold: 0.7,
                file_size_tiers: FileSizeTiers {
                    fat_module_warning: 800,
                    tier1_max: 1000,
                    tier2_max: 1500,
                    hard_simplicity_cap: 2500,
                },
            },
            composition_roots: vec![
                "src/index.ts".into(),
                "src/index.mjs".into(),
                "src/main.ts".into(),
                "src/main.rs".into(),
                "src/lib.rs".into(),
                "bin/joy-check.mjs".into(),
            ],
            exclude: vec![
                "node_modules".into(),
                "target".into(),
                "dist".into(),
                "build".into(),
                "out".into(),
                "coverage".into(),
                ".git".into(),
                ".meow-cache".into(),
                ".meow-state".into(),
                "*.d.ts".into(),
            ],
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScannedFileEntry {
    pub relative_path: String,
    pub extension: String,
    pub content_hash: String,
    pub byte_len: usize,
    pub content: String,
}

#[derive(Debug, Clone, Default)]
pub struct ScannedWorkspace {
    pub files: Vec<ScannedFileEntry>,
    pub package_entry_points: Vec<String>,
    pub skipped_binary_files: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub finding_id: String,
    pub code: String,
    pub severity: Severity,
    pub file: String,
    pub line: usize,
    pub message: String,
    pub sop: String,
    pub remediation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditOptions {
    pub theme: Option<Theme>,
    pub rot_local_only: bool,
    pub use_cache: bool,
    pub scope_files: Vec<String>,
    pub neighborhood_depth: usize,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            theme: None,
            rot_local_only: false,
            use_cache: true,
            scope_files: Vec::new(),
            neighborhood_depth: 1,
        }
    }
}

impl AuditOptions {
    /// Constructs cache-enabled options scoped to an N-hop neighborhood around `scope_files`.
    pub fn scoped(scope_files: Vec<String>, neighborhood_depth: usize) -> Self {
        Self {
            scope_files,
            neighborhood_depth,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpiderCheckFile {
    pub path: String,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpiderCheckFinding {
    pub id: String,
    pub rule: String,
    pub severity: String,
    pub path: String,
    pub message: String,
    pub remediation: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpiderCheckCoverage {
    pub relative_imports: usize,
    pub external_imports: usize,
    pub skipped: usize,
    pub omitted_findings: usize,
    pub limitations: Vec<String>,
}

/// Bounded v1 scoped code-check evidence report shared across CLI, Rust hosts, and native UIs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpiderCheckReport {
    pub version: u32,
    pub id: String,
    pub generated_at: f64,
    pub requested_paths: Vec<String>,
    pub outcome: String,
    pub summary: String,
    pub scope: String,
    pub next_action: String,
    pub files: Vec<SpiderCheckFile>,
    pub findings: Vec<SpiderCheckFinding>,
    pub coverage: SpiderCheckCoverage,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeadFeatureIsland {
    pub files: Vec<String>,
    pub kind: String,
    pub size: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RotSummary {
    pub rot_index: f64,
    pub grade: String,
    pub total_rot_findings: usize,
    pub file_local_rot_count: usize,
    pub graph_rot_count: usize,
    pub unused_import_count: usize,
    pub zombie_export_count: usize,
    pub dead_internal_count: usize,
    pub legacy_sediment_count: usize,
    pub dead_feature_island_count: usize,
    pub barrel_rot_count: usize,
    pub clone_cluster_count: usize,
    pub dead_feature_islands: Vec<DeadFeatureIsland>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotspotEntry {
    pub file: String,
    pub zone: String,
    pub fan_in: usize,
    pub fan_out: usize,
    pub instability: f64,
    pub blast_radius: usize,
    pub cognitive_complexity: usize,
    pub maintainability_index: f64,
    pub lines: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorSummary {
    pub gini_coefficient: f64,
    pub structural_entropy: f64,
    pub cycle_count: usize,
    pub cycles: Vec<Vec<String>>,
    pub articulation_bridges: Vec<String>,
    pub top_hotspots: Vec<HotspotEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryStats {
    pub scan_ms: f64,
    pub analyze_ms: f64,
    pub graph_ms: f64,
    pub total_ms: f64,
    pub cache_hits: usize,
    pub cache_misses: usize,
    pub oxc_parsed_files: usize,
    pub polyglot_parsed_files: usize,
    pub skipped_binary_files: usize,
    pub total_lines: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditSummary {
    pub passed: bool,
    pub theme: String,
    pub status: String,
    pub stability_score: f64,
    pub rot_index: f64,
    pub total_files: usize,
    pub total_edges: usize,
    pub violation_count: usize,
    pub advisory_count: usize,
    pub bypassed_count: usize,
    pub merkle_root: String,
    pub zone_counts: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditReport {
    pub engine: String,
    pub engine_version: String,
    pub root_dir: String,
    pub summary: AuditSummary,
    pub violations: Vec<Diagnostic>,
    pub advisories: Vec<Diagnostic>,
    pub rot: RotSummary,
    pub doctor: DoctorSummary,
    pub telemetry: TelemetryStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealAction {
    pub file: String,
    pub kind: String,
    pub detail: String,
    pub applied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealReport {
    pub dry_run: bool,
    pub files_modified: usize,
    pub total_changes: usize,
    pub actions: Vec<HealAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZenithPolicy {
    pub max_passes: usize,
    pub max_regression_retries: usize,
    pub min_gravity: f64,
    pub plateau_limit: usize,
    pub target_quality: f64,
    pub deep: bool,
}

impl Default for ZenithPolicy {
    fn default() -> Self {
        Self {
            max_passes: 4,
            max_regression_retries: 2,
            min_gravity: 1.0,
            plateau_limit: 1,
            target_quality: 96.0,
            deep: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZenithObservation {
    pub pass: usize,
    pub tier_id: String,
    pub merkle_root: String,
    pub stability_score: f64,
    pub rot_index: f64,
    pub composite_quality: f64,
    pub blocker_count: usize,
    pub rot_count: usize,
    pub advisory_count: usize,
    pub bypassed_count: usize,
    pub tests_passed: Option<bool>,
    pub summary: String,
    pub finding_ids: Vec<String>,
    pub verdict: String,
    pub pass_gravity: f64,
    pub should_continue: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZenithSession {
    pub id: String,
    pub root_dir: String,
    pub status: String,
    pub policy: ZenithPolicy,
    pub current_tier_index: usize,
    pub regression_streak: usize,
    pub plateau_streak: usize,
    pub passes: Vec<ZenithObservation>,
    pub next_directive: Option<String>,
    pub metadata: HashMap<String, String>,
}
