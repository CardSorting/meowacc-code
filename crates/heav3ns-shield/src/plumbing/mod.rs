// [LAYER: PLUMBING]
//! Pure, stateless leaf utilities (0% I/O, zero unsafe, zero cross-zone imports).

#[cfg(feature = "scanner")]
pub mod ast_token_helpers;
#[cfg(feature = "scanner")]
pub mod code_scanner;
#[cfg(feature = "scanner")]
pub mod config_parser;
#[cfg(feature = "scanner")]
pub mod defense_collector;
pub mod hashing;
#[cfg(feature = "scanner")]
pub mod markdown_and_state_scanner;
#[cfg(feature = "scanner")]
pub mod rust_ast_scanner;
#[cfg(feature = "scanner")]
pub mod scan_types;
