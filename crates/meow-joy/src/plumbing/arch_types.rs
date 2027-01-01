// [LAYER: PLUMBING]
//! Pure immutable architectural-intelligence records extracted at class, function, state,
//! and uncertainty granularity, persisted alongside `FileAnalysis` in the incremental cache.

use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum VisibilityKind {
    Public,
    Internal,
    #[default]
    Private,
}

impl VisibilityKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            VisibilityKind::Public => "public",
            VisibilityKind::Internal => "internal",
            VisibilityKind::Private => "private",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum TypeKind {
    #[default]
    Class,
    Struct,
    Trait,
    Interface,
    Enum,
    Service,
}

impl TypeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            TypeKind::Class => "class",
            TypeKind::Struct => "struct",
            TypeKind::Trait => "trait",
            TypeKind::Interface => "interface",
            TypeKind::Enum => "enum",
            TypeKind::Service => "service",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum StateKind {
    Cache,
    Registry,
    GlobalMutable,
    PersistentStore,
    StaticCollection,
    #[default]
    SharedState,
}

impl StateKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            StateKind::Cache => "cache",
            StateKind::Registry => "registry",
            StateKind::GlobalMutable => "global_mutable",
            StateKind::PersistentStore => "persistent_store",
            StateKind::StaticCollection => "static_collection",
            StateKind::SharedState => "shared_state",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UncertaintyKind {
    DynamicImport,
    Reflection,
    DynamicDispatch,
    PluginRegistry,
    EvalOrExec,
    MacroOrCodegen,
    ExternalConfigDriven,
    ParseFallback,
}

impl UncertaintyKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            UncertaintyKind::DynamicImport => "dynamic_import",
            UncertaintyKind::Reflection => "reflection",
            UncertaintyKind::DynamicDispatch => "dynamic_dispatch",
            UncertaintyKind::PluginRegistry => "plugin_registry",
            UncertaintyKind::EvalOrExec => "eval_or_exec",
            UncertaintyKind::MacroOrCodegen => "macro_or_codegen",
            UncertaintyKind::ExternalConfigDriven => "external_config_driven",
            UncertaintyKind::ParseFallback => "parse_fallback",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedFunction {
    pub name: String,
    pub qualified_name: String,
    pub owner_type: Option<String>,
    pub visibility: VisibilityKind,
    pub is_async: bool,
    pub is_method: bool,
    pub is_constructor: bool,
    pub start_line: usize,
    pub end_line: usize,
    pub line_count: usize,
    pub param_count: usize,
    pub local_var_count: usize,
    pub cyclomatic_complexity: usize,
    pub cognitive_complexity: usize,
    pub max_nesting_depth: usize,
    pub branch_count: usize,
    pub error_path_count: usize,
    pub return_count: usize,
    pub is_recursive: bool,
    pub calls: Vec<String>,
    pub mutable_state_accesses: Vec<String>,
    pub global_state_accesses: Vec<String>,
    pub io_ops: Vec<String>,
    pub persistence_ops: Vec<String>,
    pub concurrency_ops: Vec<String>,
    pub blocking_ops: Vec<String>,
    pub allocation_signals: usize,
    pub resource_ops: Vec<String>,
    pub responsibility_tags: Vec<String>,
    pub uncertainty_signals: Vec<String>,
    pub normalized_behavior_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedType {
    pub name: String,
    pub kind: TypeKind,
    pub visibility: VisibilityKind,
    pub start_line: usize,
    pub end_line: usize,
    pub line_count: usize,
    pub extends: Vec<String>,
    pub implements: Vec<String>,
    pub composed_types: Vec<String>,
    pub injected_deps: Vec<String>,
    pub fields: Vec<String>,
    pub mutable_fields: Vec<String>,
    pub public_method_count: usize,
    pub private_method_count: usize,
    pub constructor_complexity: usize,
    pub method_names: Vec<String>,
    pub state_signals: Vec<String>,
    pub cache_signals: Vec<String>,
    pub persistence_signals: Vec<String>,
    pub concurrency_signals: Vec<String>,
    pub error_handling_signals: Vec<String>,
    pub resource_signals: Vec<String>,
    pub responsibility_tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StateRecord {
    pub name: String,
    pub owner_type: Option<String>,
    pub line: usize,
    pub kind: StateKind,
    pub is_mutable: bool,
    pub is_unbounded: bool,
    pub has_eviction_or_cleanup: bool,
    pub has_sync_primitive: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UncertaintySignal {
    pub line: usize,
    pub kind: UncertaintyKind,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FileArchFacts {
    pub language: String,
    pub framework_signals: Vec<String>,
    pub types: Vec<ExtractedType>,
    pub functions: Vec<ExtractedFunction>,
    pub states: Vec<StateRecord>,
    pub uncertainties: Vec<UncertaintySignal>,
    pub is_generated_or_vendored: bool,
}
