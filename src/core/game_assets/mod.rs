// [LAYER: CORE]
//! Contained Core Game Asset Creator subsystem (`src/core/game_assets/`).
//! Hosts the 5-domain `GameAssetAuditorFactory`, workspace-confined `game_asset_audit`
//! dispatcher (GLXB `.jsonb` manifests + Google Flow / Flow Music / xAI Native tandem
//! compilation + `ProjectContextBridge` lock reconciliation), and full adversarial tests.

pub mod auditor_factory;
pub mod tool_dispatch;
#[cfg(test)]
pub mod game_asset_tests;

pub use crate::core::game_assets::auditor_factory::GameAssetAuditorFactory;
pub use crate::core::game_assets::tool_dispatch::{dispatch_game_asset_tool, dispatch_game_asset_tool_with_bridge, game_asset_tool_spec};
