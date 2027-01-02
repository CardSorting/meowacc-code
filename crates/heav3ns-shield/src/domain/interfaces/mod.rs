// [LAYER: DOMAIN]
//! Formal Dependency-Inversion port traits (`IRepoWalker`, `IBaselineStore`) decoupling `CORE`
//! from concrete filesystem and external baseline storage adapters (0% I/O, <= 1 struct).

use crate::domain::baseline_models::ShieldBaseline;
use crate::domain::scan_models::ScanOptions;
use crate::plumbing::code_scanner::{FileDefenseSignals, RawCodeSignal, SuppressionRecord};
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct ScannedRepoSnapshot {
    pub repo_root: String,
    pub anchor_file: String,
    pub files_inspected: usize,
    pub ast_files_parsed: usize,
    pub regex_fallback_files: usize,
    pub files_skipped_binary_or_large: usize,
    pub files_inaccessible: usize,
    pub total_lines: usize,
    pub raw_signals: Vec<RawCodeSignal>,
    pub suppressions: Vec<SuppressionRecord>,
    pub defense: FileDefenseSignals,
    pub content_merkle: String,
}

pub trait IRepoWalker: Send + Sync {
    fn walk_and_scan(
        &self,
        target: &Path,
        options: &ScanOptions,
    ) -> Result<ScannedRepoSnapshot, String>;
}

pub trait IBaselineStore: Send + Sync {
    fn load_latest(&self, repo_root: &str) -> Result<Option<ShieldBaseline>, String>;
    fn save_baseline(&self, baseline: &ShieldBaseline) -> Result<String, String>;
}
