// [LAYER: CORE]
//! Focus-Trap Containment & Escape Pathway (Priority 85):
//! Claims CUA/Browser sensory traces whenever an active WAI-ARIA modal, dialog, native sheet,
//! dropdown popover, or inert backdrop traps focus — distilling an actionable
//! `FocusTrapEscapeDirective` while still tossing the bulky raw DOM/AX tree fast!

use crate::core::ephemeral_pathways::traits::{
    FocusTrapEscapeDirective, IEphemeralTracePathway, PathwayDecision, TracePathwayInput,
};
use crate::plumbing::cua_context_budget::is_cua_wire_tool;
use crate::plumbing::cua_focus_trap::extract_focus_and_trap_from_snapshot;
use crate::plumbing::ephemeral_trace::{
    classify_tool_trace_retention, distill_ephemeral_trace_digest, TraceRetentionClass,
};
use serde_json::Value;

pub struct FocusTrapPathway;

impl FocusTrapPathway {
    fn snapshot_node(output: &Value) -> &Value {
        output
            .get("postSnapshot")
            .filter(|v| v.is_object())
            .unwrap_or(output)
    }
}

impl IEphemeralTracePathway for FocusTrapPathway {
    fn id(&self) -> &'static str {
        "focus_trap_containment"
    }

    fn priority(&self) -> u16 {
        85
    }

    fn description(&self) -> &'static str {
        "Detects WAI-ARIA/AX focus traps, synthesizes escape directives, and tosses raw trapped DOM dumps fast"
    }

    fn default_retention_class(&self) -> TraceRetentionClass {
        TraceRetentionClass::Ephemeral
    }

    fn matches(&self, input: &TracePathwayInput<'_>) -> bool {
        if !is_cua_wire_tool(input.tool_name) {
            return false;
        }
        let snap = Self::snapshot_node(input.raw_output);
        let (_, trap) = extract_focus_and_trap_from_snapshot(snap, true);
        trap.is_some_and(|t| t.active)
    }

    fn evaluate(&self, input: &TracePathwayInput<'_>) -> PathwayDecision {
        let (cls, surface_key, ttl_rounds) = classify_tool_trace_retention(
            input.tool_name,
            input.args,
            input.raw_output,
            input.succeeded,
        );
        let snap = Self::snapshot_node(input.raw_output);
        let (active_focus, focus_trap) = extract_focus_and_trap_from_snapshot(snap, true);
        let escape_directive = focus_trap.as_ref().filter(|t| t.active).map(|t| {
            FocusTrapEscapeDirective {
                trap_kind: t.kind.as_str().to_string(),
                trap_label: t.label.clone(),
                focus_escaped: t.focus_escaped,
                trapped_element_count: t.trapped_element_count,
                escape_hint: t.escape_hint.clone(),
                active_focus_label: active_focus
                    .as_ref()
                    .map(|f| if f.label.is_empty() { f.element_id.clone() } else { f.label.clone() })
                    .filter(|s| !s.is_empty()),
            }
        });
        let redundant = input
            .wire_payload
            .pointer("/output/unchangedRedundantSnapshot")
            .and_then(Value::as_bool)
            == Some(true);
        let is_ephemeral = cls == TraceRetentionClass::Ephemeral;
        let digest = is_ephemeral.then(|| {
            distill_ephemeral_trace_digest(
                input.tool_name,
                &surface_key,
                input.raw_output,
                input.wire_bytes,
            )
        });
        PathwayDecision {
            pathway_id: self.id(),
            retention_class: cls,
            surface_key,
            ttl_rounds: if is_ephemeral { ttl_rounds.max(1) } else { 0 },
            mutates_world: !is_ephemeral,
            redundant_recall_detected: redundant,
            digest,
            active_focus,
            focus_trap,
            escape_directive,
        }
    }
}
