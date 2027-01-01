// [LAYER: PLUMBING]
//! Pure immutable data-transfer records emitted by file-level analyzers and cached on disk.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedImport {
    pub specifier: String,
    pub line: usize,
    pub is_type_only: bool,
    pub is_reexport: bool,
    #[serde(default)]
    pub is_mod_decl: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedExport {
    pub name: String,
    pub line: usize,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnusedImportFinding {
    pub local_name: String,
    pub specifier: String,
    pub line: usize,
    pub is_type_only: bool,
    pub is_namespace: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeadInternalFinding {
    pub name: String,
    pub kind: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacySedimentFinding {
    pub kind: String,
    pub name: String,
    pub line: usize,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BarrelReExportEntry {
    pub local_name: String,
    pub exported_name: String,
    pub specifier: String,
    pub line: usize,
    pub is_star: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BarrelClassFinding {
    pub class_name: String,
    pub kind: String,
    pub line: usize,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionCloneDigest {
    pub name: String,
    pub line: usize,
    pub token_count: usize,
    pub hash: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BypassInfo {
    pub has_file_bypass: bool,
    pub ignored_rules: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CodeMetrics {
    pub line_count: usize,
    pub code_lines: usize,
    pub io_signals: usize,
    pub logic_signals: usize,
    pub io_entropy: f64,
    pub logic_density: f64,
    pub cyclomatic_complexity: usize,
    pub cognitive_complexity: usize,
    pub halstead_volume: f64,
    pub maintainability_index: f64,
    pub class_count: usize,
    pub mutable_top_level_bindings: Vec<(String, usize)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRotFacts {
    pub unused_imports: Vec<UnusedImportFinding>,
    pub dead_internals: Vec<DeadInternalFinding>,
    pub legacy_sediment: Vec<LegacySedimentFinding>,
    pub re_exports: Vec<BarrelReExportEntry>,
    pub barrel_classes: Vec<BarrelClassFinding>,
    pub function_clones: Vec<FunctionCloneDigest>,
    pub is_hollow_wrapper: bool,
    pub hollow_wrapper_detail: Option<String>,
    pub live_symbols_by_specifier: BTreeMap<String, Vec<String>>,
    pub has_bindings_by_specifier: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileAnalysis {
    pub relative_path: String,
    pub extension: String,
    pub content_hash: String,
    pub byte_len: usize,
    pub raw_header_tag: Option<String>,
    pub declared_zone: Option<String>,
    pub bypass: BypassInfo,
    pub imports: Vec<ParsedImport>,
    pub exports: Vec<ParsedExport>,
    pub metrics: CodeMetrics,
    pub rot: FileRotFacts,
    #[serde(default)]
    pub arch: crate::plumbing::arch_types::FileArchFacts,
    pub parser_engine: String,
}
