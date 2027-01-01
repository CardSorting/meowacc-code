// [LAYER: CORE]
//! Sovereign Ephemeral Trace Pathway Factory (`EphemeralPathwayFactory`):
//! Maintains a priority-sorted registry of `IEphemeralTracePathway` strategies with a shared
//! `OnceLock` default instance (`global_ephemeral_pathway_factory`) AND extensible custom
//! registration (`register_pathway`) for future domain-specific trace pathways.

use crate::core::ephemeral_pathways::cua_sensory_pathway::CuaSensoryPathway;
use crate::core::ephemeral_pathways::durable_settlement_pathway::DurableSettlementPathway;
use crate::core::ephemeral_pathways::focus_trap_pathway::FocusTrapPathway;
use crate::core::ephemeral_pathways::traits::{
    IEphemeralPathwayFactory, IEphemeralTracePathway, PathwayDecision, PathwayDescriptor,
    TracePathwayInput,
};
use crate::core::ephemeral_pathways::working_mutation_pathway::WorkingMutationPathway;
use crate::core::ephemeral_pathways::workspace_probe_pathway::WorkspaceProbePathway;
use std::sync::{Arc, OnceLock};

/// Priority-ordered Abstract Factory resolving tool outputs onto specialized trace pathways.
pub struct EphemeralPathwayFactory {
    pathways: Vec<Arc<dyn IEphemeralTracePathway>>,
}

impl Default for EphemeralPathwayFactory {
    fn default() -> Self {
        Self::with_builtin_pathways()
    }
}

impl EphemeralPathwayFactory {
    /// Constructs a factory pre-populated with all 5 curated built-in pathways sorted by priority.
    pub fn with_builtin_pathways() -> Self {
        let mut factory = Self {
            pathways: Vec::with_capacity(6),
        };
        factory.register_pathway(Arc::new(DurableSettlementPathway));
        factory.register_pathway(Arc::new(FocusTrapPathway));
        factory.register_pathway(Arc::new(CuaSensoryPathway));
        factory.register_pathway(Arc::new(WorkspaceProbePathway));
        factory.register_pathway(Arc::new(WorkingMutationPathway));
        factory
    }

    /// Registers a custom `IEphemeralTracePathway` (replacing any existing pathway with the same
    /// `id` and maintaining strict descending priority order for deterministic resolution).
    pub fn register_pathway(&mut self, pathway: Arc<dyn IEphemeralTracePathway>) {
        let id = pathway.id();
        self.pathways.retain(|p| p.id() != id);
        self.pathways.push(pathway);
        self.pathways.sort_by(|a, b| {
            b.priority()
                .cmp(&a.priority())
                .then_with(|| a.id().cmp(b.id()))
        });
    }

    pub fn pathway_count(&self) -> usize {
        self.pathways.len()
    }
}

impl IEphemeralPathwayFactory for EphemeralPathwayFactory {
    fn resolve(&self, input: &TracePathwayInput<'_>) -> PathwayDecision {
        for pathway in &self.pathways {
            if pathway.matches(input) {
                return pathway.evaluate(input);
            }
        }
        WorkingMutationPathway.evaluate(input)
    }

    fn list_pathways(&self) -> Vec<PathwayDescriptor> {
        self.pathways.iter().map(|p| p.descriptor()).collect()
    }
}

/// Process-wide singleton `EphemeralPathwayFactory` (zero per-round allocation overhead).
pub fn global_ephemeral_pathway_factory() -> &'static EphemeralPathwayFactory {
    static FACTORY: OnceLock<EphemeralPathwayFactory> = OnceLock::new();
    FACTORY.get_or_init(EphemeralPathwayFactory::with_builtin_pathways)
}
