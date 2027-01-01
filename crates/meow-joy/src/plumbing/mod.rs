// [LAYER: PLUMBING]
//! Pure, stateless leaf utilities, AST/polyglot analyzers, and surgical rot healers.
//! Hard Invariant: Zero imports from `domain`, `core`, `infrastructure`, or `ui`, and zero mutable global state.

pub mod arch_extract_helpers;
pub mod arch_types;
pub mod bundled_skills;
pub mod code_types;
pub mod comment_styles;
pub mod compression;
pub mod contention_scanner;
pub mod fifo_queue;
pub mod fuzzy_patch;
pub mod git_porcelain;
pub mod hash_utils;
pub mod hygiene_utils;
pub mod intrusive_lru;
pub mod json_repair;
pub mod jsonb;
pub mod oxc_analyzer;
#[cfg(feature = "oxc")]
pub mod oxc_arch_extractor;
pub mod path_utils;
pub mod polyglot_arch_extractor;
pub mod polyglot_scanner;
pub mod project_run_diagnostics;
pub mod rot_healer;
pub mod seatbelt_profile;
pub mod secret_redactor;
pub mod security_scanner;
pub mod shell_guard;
pub mod test_extractor;
pub mod text_diff;
pub mod traversal_guard;
pub mod trust_manifests;
pub mod visual_svg;
pub mod visual_types;
