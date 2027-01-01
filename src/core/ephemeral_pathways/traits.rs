// [LAYER: CORE]
//! Core contracts for the Curated Ephemeral Trace Pathway Factory (`IEphemeralTracePathway` &
//! `IEphemeralPathwayFactory`) — enabling clean Strategy + Registry extensibility without
//! monolithic dispatch or cross-zone leaks.

use crate::plumbing::cua_focus_trap::{ActiveFocusRing, FocusTrapState};
use crate::plumbing::ephemeral_trace::{EphemeralTraceDigest, TraceRetentionClass};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Immutable observation envelope supplied to every `IEphemeralTracePathway` strategy.
pub struct TracePathwayInput<'a> {
    pub round: u64,
    pub tool_call_id: &'a str,
    pub tool_name: &'a str,
    pub args: Option<&'a Value>,
    pub raw_output: &'a Value,
    pub wire_payload: &'a Value,
    pub wire_bytes: usize,
    pub succeeded: bool,
    pub scope_key: &'a str,
}

/// Actionable escape directive emitted when `FocusTrapPathway` detects a blocking or escaped trap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusTrapEscapeDirective {
    pub trap_kind: String,
    pub trap_label: String,
    pub focus_escaped: bool,
    pub trapped_element_count: usize,
    pub escape_hint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_focus_label: Option<String>,
}

/// Structured classification & fast-digest decision returned by a specialized pathway strategy.
#[derive(Debug, Clone)]
pub struct PathwayDecision {
    pub pathway_id: &'static str,
    pub retention_class: TraceRetentionClass,
    pub surface_key: String,
    pub ttl_rounds: u8,
    pub mutates_world: bool,
    pub redundant_recall_detected: bool,
    pub digest: Option<EphemeralTraceDigest>,
    pub active_focus: Option<ActiveFocusRing>,
    pub focus_trap: Option<FocusTrapState>,
    pub escape_directive: Option<FocusTrapEscapeDirective>,
}

/// Static descriptor advertised by each curated pathway module in `EphemeralPathwayFactory`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathwayDescriptor {
    pub id: String,
    pub priority: u16,
    pub retention_class: TraceRetentionClass,
    pub description: String,
}

/// Strategy contract implemented by every specialized pathway in `src/core/ephemeral_pathways/`.
pub trait IEphemeralTracePathway: Send + Sync {
    /// Unique canonical slug (e.g., `"cua_sensory"`, `"focus_trap"`, `"workspace_probe"`).
    fn id(&self) -> &'static str;

    /// Higher priority wins during deterministic factory resolution (`Durable` > `FocusTrap` > `CuaSensory` > `WorkspaceProbe` > `Working`).
    fn priority(&self) -> u16;

    /// Human-readable description for context packets & operator audits.
    fn description(&self) -> &'static str;

    /// Primary retention class handled by this strategy.
    fn default_retention_class(&self) -> TraceRetentionClass;

    /// Returns `true` when this pathway claims ownership of `input`.
    fn matches(&self, input: &TracePathwayInput<'_>) -> bool;

    /// Evaluates `input` into a deterministic `PathwayDecision` (classification + fast-digest).
    fn evaluate(&self, input: &TracePathwayInput<'_>) -> PathwayDecision;

    fn descriptor(&self) -> PathwayDescriptor {
        PathwayDescriptor {
            id: self.id().to_string(),
            priority: self.priority(),
            retention_class: self.default_retention_class(),
            description: self.description().to_string(),
        }
    }
}

/// Abstract Factory contract resolving any tool trace to its winning specialized pathway.
pub trait IEphemeralPathwayFactory: Send + Sync {
    fn resolve(&self, input: &TracePathwayInput<'_>) -> PathwayDecision;
    fn list_pathways(&self) -> Vec<PathwayDescriptor>;
}
