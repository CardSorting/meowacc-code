// [LAYER: CORE]
//! Curated Specialized Directory for the Sovereign Ephemeral Trace Pathway Factory.
//!
//! Organizes short-lived sensory/probe trace classification, zero-recall digest distillation,
//! Focus-Trap containment directives, and fail-safe durable settlement routing behind a
//! clean Abstract Factory + Strategy Registry (`EphemeralPathwayFactory`).

pub mod cua_sensory_pathway;
pub mod durable_settlement_pathway;
pub mod factory;
pub mod focus_trap_pathway;
pub mod orchestrator;
pub mod preflight_gate;
pub mod traits;
pub mod working_mutation_pathway;
pub mod workspace_probe_pathway;
#[cfg(test)]
pub mod ephemeral_pathways_tests;

pub use crate::core::ephemeral_pathways::factory::{global_ephemeral_pathway_factory, EphemeralPathwayFactory};
pub use crate::core::ephemeral_pathways::orchestrator::{EphemeralPathwayOrchestrator, OrchestratedTraceOutcome};
pub use crate::core::ephemeral_pathways::preflight_gate::PreflightBatchPartition;
pub use crate::core::ephemeral_pathways::traits::{FocusTrapEscapeDirective, IEphemeralPathwayFactory, IEphemeralTracePathway, PathwayDecision, PathwayDescriptor, TracePathwayInput};
