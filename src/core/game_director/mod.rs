// [LAYER: CORE]
//! Contained Core Game Director subsystem (`src/core/game_director/`).
//! Hosts the 5-domain `GameDirectorAuditorFactory`, workspace-confined `game_director_audit`
//! dispatcher with `ProjectContextBridge` reconciliation & ergonomic navigation, and full tests.

pub mod auditor_factory;
pub mod tool_dispatch;
#[cfg(test)]
pub mod game_director_tests;

pub use crate::core::game_director::auditor_factory::GameDirectorAuditorFactory;
pub use crate::core::game_director::tool_dispatch::{dispatch_game_director_tool, dispatch_game_director_tool_with_bridge, game_director_tool_spec};
