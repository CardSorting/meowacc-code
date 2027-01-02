// [LAYER: DOMAIN]
//! Pure domain layer for `heav3ns-shield` (0% I/O, zero unsafe, <= 3 structs per file).

#[cfg(feature = "scanner")]
pub mod baseline_models;
pub mod contagion_events;
pub mod core_enums;
pub mod delegation_policy;
pub mod drift_models;
#[cfg(feature = "scanner")]
pub mod interfaces;
pub mod loop_containment;
pub mod memory_lifecycle;
#[cfg(feature = "scanner")]
pub mod models;
#[cfg(feature = "scanner")]
pub mod repo_invariants;
#[cfg(feature = "scanner")]
pub mod rules_catalog;
pub mod runtime_contagion;
pub mod runtime_invite_gate;
pub mod runtime_loop_breaker;
pub mod runtime_state_auditor;
#[cfg(feature = "scanner")]
pub mod scan_models;
pub mod state_integrity;
