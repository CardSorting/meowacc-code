// [LAYER: CORE]
//! Workspace Probe Pathway (Priority 55):
//! Claims high-volume read-only filesystem/search probes (`list_dir`, `find_files`, `grep_search`,
//! `directory_tree`, `file_info`, `search_symbols`), distilling matched file/symbol anchors into
//! tiny fast-digests and tossing multi-KB directory/grep listings fast.

use crate::core::ephemeral_pathways::traits::{
    IEphemeralTracePathway, PathwayDecision, TracePathwayInput,
};
use crate::plumbing::ephemeral_trace::{
    classify_tool_trace_retention, distill_ephemeral_trace_digest, TraceRetentionClass,
};

pub struct WorkspaceProbePathway;

impl IEphemeralTracePathway for WorkspaceProbePathway {
    fn id(&self) -> &'static str {
        "workspace_probe"
    }

    fn priority(&self) -> u16 {
        55
    }

    fn description(&self) -> &'static str {
        "Compresses read-only filesystem/search probes into path/symbol anchor digests and reclaims RAM fast"
    }

    fn default_retention_class(&self) -> TraceRetentionClass {
        TraceRetentionClass::Ephemeral
    }

    fn matches(&self, input: &TracePathwayInput<'_>) -> bool {
        let tool = input.tool_name.trim().to_ascii_lowercase();
        matches!(
            tool.as_str(),
            "list_dir"
                | "find_files"
                | "grep_search"
                | "directory_tree"
                | "file_info"
                | "search_symbols"
        )
    }

    fn evaluate(&self, input: &TracePathwayInput<'_>) -> PathwayDecision {
        let (_, surface_key, ttl_rounds) = classify_tool_trace_retention(
            input.tool_name,
            input.args,
            input.raw_output,
            input.succeeded,
        );
        let digest = distill_ephemeral_trace_digest(
            input.tool_name,
            &surface_key,
            input.raw_output,
            input.wire_bytes,
        );
        PathwayDecision {
            pathway_id: self.id(),
            retention_class: TraceRetentionClass::Ephemeral,
            surface_key,
            ttl_rounds: ttl_rounds.max(1),
            mutates_world: false,
            redundant_recall_detected: false,
            digest: Some(digest),
            active_focus: None,
            focus_trap: None,
            escape_directive: None,
        }
    }
}
