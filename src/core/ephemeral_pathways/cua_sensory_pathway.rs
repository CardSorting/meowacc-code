// [LAYER: CORE]
//! CUA Sensory Trace Pathway (Priority 70):
//! Handles short-lived browser/desktop observation traces (`snapshot`, `observe`, `screenshot`,
//! `scroll`, `hover`, `wait_for`, `som`, `elements`), distilling URL + `stateHash` + active focus
//! + top `somId:label` anchors so the raw DOM/AX payload is tossed fast with zero rapid recalls.

use crate::core::ephemeral_pathways::traits::{
    IEphemeralTracePathway, PathwayDecision, TracePathwayInput,
};
use crate::plumbing::cua_context_budget::is_cua_wire_tool;
use crate::plumbing::cua_focus_trap::extract_focus_and_trap_from_snapshot;
use crate::plumbing::ephemeral_trace::{
    classify_tool_trace_retention, distill_ephemeral_trace_digest, TraceRetentionClass,
};
use serde_json::Value;

pub struct CuaSensoryPathway;

impl IEphemeralTracePathway for CuaSensoryPathway {
    fn id(&self) -> &'static str {
        "cua_sensory"
    }

    fn priority(&self) -> u16 {
        70
    }

    fn description(&self) -> &'static str {
        "Distills CUA/browser snapshots & sensory probes into zero-recall anchors and tosses raw trees in 1-2 rounds"
    }

    fn default_retention_class(&self) -> TraceRetentionClass {
        TraceRetentionClass::Ephemeral
    }

    fn matches(&self, input: &TracePathwayInput<'_>) -> bool {
        if !is_cua_wire_tool(input.tool_name) {
            return false;
        }
        let (cls, _, _) = classify_tool_trace_retention(
            input.tool_name,
            input.args,
            input.raw_output,
            input.succeeded,
        );
        cls == TraceRetentionClass::Ephemeral
    }

    fn evaluate(&self, input: &TracePathwayInput<'_>) -> PathwayDecision {
        let (_, surface_key, ttl_rounds) = classify_tool_trace_retention(
            input.tool_name,
            input.args,
            input.raw_output,
            input.succeeded,
        );
        let snap = input
            .raw_output
            .get("postSnapshot")
            .filter(|v| v.is_object())
            .unwrap_or(input.raw_output);
        let (active_focus, focus_trap) = extract_focus_and_trap_from_snapshot(snap, true);
        let redundant = input
            .wire_payload
            .pointer("/output/unchangedRedundantSnapshot")
            .and_then(Value::as_bool)
            == Some(true);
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
            redundant_recall_detected: redundant,
            digest: Some(digest),
            active_focus,
            focus_trap,
            escape_directive: None,
        }
    }
}
