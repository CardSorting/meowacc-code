// [LAYER: CORE]
//! Curated Unified CUA Factory-Pattern Subsystem (`src/core/cua_factory/`).
//!
//! Organizes every Computer-Use Automation modality into single-responsibility Strategy factories
//! backed by the single-source-of-truth [`crate::plumbing::cua_factory`] catalogs:
//! - [`DesktopCuaFactory`] (`computer_use` — 7 capability families)
//! - [`BrowserCuaFactory`] (`browser_use` — Chrome CDP + Tier-2 macOS strategies)
//! - [`SpatialCuaFactory`] (`spatial_interact` — 4 grounded spatial families)

pub mod browser_factory;
pub mod desktop_factory;
pub mod spatial_factory;
#[cfg(test)]
pub mod contract_tests;

pub use crate::core::cua_factory::browser_factory::BrowserCuaFactory;
pub use crate::core::cua_factory::desktop_factory::{DesktopCuaFactory, IDesktopCuaStrategy};
pub use crate::core::cua_factory::spatial_factory::{ISpatialCuaStrategy, SpatialCuaFactory};
