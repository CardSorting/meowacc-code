// [LAYER: CORE]
//! Fail-safe Durable Settlement Pathway (Priority 100):
//! Claims errors, failed tool runs, session finality seals, reconciliation actions, human-vaulted
//! form facts, lease handoffs, skills, and multi-bot coordination so critical state is NEVER
//! prematurely tossed into the ephemeral nursery.

use crate::core::ephemeral_pathways::traits::{
    IEphemeralTracePathway, PathwayDecision, TracePathwayInput,
};
use crate::plumbing::ephemeral_trace::{classify_tool_trace_retention, TraceRetentionClass};

pub struct DurableSettlementPathway;

impl IEphemeralTracePathway for DurableSettlementPathway {
    fn id(&self) -> &'static str {
        "durable_settlement"
    }

    fn priority(&self) -> u16 {
        100
    }

    fn description(&self) -> &'static str {
        "Preserves errors, settlements, finality seals, form facts, leases, skills, and coordination durably"
    }

    fn default_retention_class(&self) -> TraceRetentionClass {
        TraceRetentionClass::Durable
    }

    fn matches(&self, input: &TracePathwayInput<'_>) -> bool {
        let (cls, _, _) = classify_tool_trace_retention(
            input.tool_name,
            input.args,
            input.raw_output,
            input.succeeded,
        );
        cls == TraceRetentionClass::Durable
    }

    fn evaluate(&self, input: &TracePathwayInput<'_>) -> PathwayDecision {
        let (_, surface_key, _) = classify_tool_trace_retention(
            input.tool_name,
            input.args,
            input.raw_output,
            input.succeeded,
        );
        PathwayDecision {
            pathway_id: self.id(),
            retention_class: TraceRetentionClass::Durable,
            surface_key,
            ttl_rounds: 0,
            mutates_world: false,
            redundant_recall_detected: false,
            digest: None,
            active_focus: None,
            focus_trap: None,
            escape_directive: None,
        }
    }
}
