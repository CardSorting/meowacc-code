// [LAYER: PLUMBING]
//! Pure Single-Source-of-Truth CUA Action Catalog, Metadata, Payload Digest, and Spatial Guard
//! (`src/plumbing/cua_factory/`) covering ALL three CUA modalities:
//! - Desktop (`computer_use`)
//! - Browser (`browser_use`)
//! - Spatial (`spatial_interact`)
//!
//! Zero I/O, zero dependencies on other zones (`DOMAIN`/`CORE`/`INFRASTRUCTURE`/`UI`).

pub mod action_catalog;
pub mod browser_and_spatial_catalog;
pub mod payload_and_coords;

pub use crate::plumbing::cua_factory::action_catalog::{cua_action_requires_human_override, cua_action_routes_to_native_bridge, cua_action_supports_modifiers, is_cua_action_mutating, is_cua_observation_action, lookup_cua_action, CuaActionFamily, CuaActionModality, CuaActionRiskTier, CuaActionSpec, CUA_DESKTOP_ACTION_CATALOG, MAX_CUA_BATCH_STEPS};
pub use crate::plumbing::cua_factory::browser_and_spatial_catalog::{browser_action_requires_focus_trap_guard, browser_action_requires_human_override, is_browser_action_mutating, is_browser_action_read_only_in_plan, is_spatial_action_read_only_in_plan, is_spatial_cua_action_mutating, lookup_browser_action, lookup_spatial_action, BrowserActionFamily, BrowserActionSpec, SpatialActionFamily, SpatialActionSpec, CUA_BROWSER_ACTION_CATALOG, CUA_SPATIAL_ACTION_CATALOG};
pub use crate::plumbing::cua_factory::payload_and_coords::{extract_canonical_cua_payload, validate_cua_action_coordinates};
