// [LAYER: CORE]
//! Working Mutation Pathway (Priority 10 — Catch-All Fallback):
//! Retains active turn code edits, shell runs, file reads under active editing, and mutating
//! desktop/browser clicks/fills in working turn memory while flagging world-mutating actions so
//! the Ephemeral Trace Nursery resets its zero-mutation recall clock cleanly.

use crate::core::ephemeral_pathways::traits::{
    IEphemeralTracePathway, PathwayDecision, TracePathwayInput,
};
use crate::plumbing::ephemeral_trace::TraceRetentionClass;

pub struct WorkingMutationPathway;

impl IEphemeralTracePathway for WorkingMutationPathway {
    fn id(&self) -> &'static str {
        "working_mutation"
    }

    fn priority(&self) -> u16 {
        10
    }

    fn description(&self) -> &'static str {
        "Retains active turn mutations & working file views while advancing nursery mutation epochs"
    }

    fn default_retention_class(&self) -> TraceRetentionClass {
        TraceRetentionClass::Working
    }

    fn matches(&self, _input: &TracePathwayInput<'_>) -> bool {
        true
    }

    fn evaluate(&self, input: &TracePathwayInput<'_>) -> PathwayDecision {
        let tool = input.tool_name.trim().to_ascii_lowercase();
        let is_read_only = matches!(tool.as_str(), "view_file" | "read_file");
        PathwayDecision {
            pathway_id: self.id(),
            retention_class: TraceRetentionClass::Working,
            surface_key: format!("work:{tool}"),
            ttl_rounds: 0,
            mutates_world: !is_read_only,
            redundant_recall_detected: false,
            digest: None,
            active_focus: None,
            focus_trap: None,
            escape_directive: None,
        }
    }
}
