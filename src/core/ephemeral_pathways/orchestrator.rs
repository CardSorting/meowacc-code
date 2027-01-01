// [LAYER: CORE]
//! Ephemeral Pathway Orchestrator — single-pass execution bridge connecting
//! `EphemeralPathwayFactory`, `SessionStore`, `EphemeralTraceNursery`, and live Focus-Trap
//! telemetry (`ICoreRuntime::publish_cua_guard_presence`).

use crate::core::ephemeral_pathways::factory::global_ephemeral_pathway_factory;
use crate::core::ephemeral_pathways::preflight_gate::{preflight_short_circuit_calls, PreflightBatchPartition};
use crate::core::ephemeral_pathways::traits::{FocusTrapEscapeDirective, IEphemeralPathwayFactory, PathwayDescriptor, TracePathwayInput};
use crate::core::session_store::SessionStore;
use crate::domain::interfaces::runtime_port::try_core_runtime;
use crate::domain::types::messages::SessionMessage;
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::cua_context_budget::is_cua_wire_tool;
use crate::plumbing::ephemeral_trace::{render_tossed_tool_envelope, TraceRetentionClass};
use crate::plumbing::hash_and_math::now_ms;
use serde_json::{json, Value};

/// Outcome of routing one tool result through `EphemeralPathwayOrchestrator`.
#[derive(Debug, Clone)]
pub struct OrchestratedTraceOutcome {
    pub pathway_id: &'static str,
    pub retention_class: TraceRetentionClass,
    pub tossed_immediately: usize,
    pub escape_directive: Option<FocusTrapEscapeDirective>,
}

/// Cohesive orchestrator executing the Factory-resolved Ephemeral Trace Pathway lifecycle.
pub struct EphemeralPathwayOrchestrator;

impl EphemeralPathwayOrchestrator {
    /// Routes one tool output through `factory`, updates `SessionStore` & `EphemeralTraceNursery`
    /// atomically (sparing `transcript` from raw ephemeral bloat and tossing superseded payloads
    /// immediately), and publishes live Focus-Trap containment telemetry when triggered.
    pub fn ingest_tool_trace_with_factory(
        factory: &dyn IEphemeralPathwayFactory,
        sess: &mut SessionStore,
        input: &TracePathwayInput<'_>,
        wire_str: String,
    ) -> OrchestratedTraceOutcome {
        let decision = factory.resolve(input);
        sess.ephemeral_nursery_mut()
            .record_pathway_hit(decision.pathway_id);

        if decision.mutates_world {
            sess.ephemeral_nursery_mut().record_world_mutation(input.round);
        }

        if let Some(trap) = decision.focus_trap.as_ref().filter(|t| t.active) {
            if let Some(rt) = try_core_runtime() {
                rt.publish_cua_guard_presence(
                    "focus_trapped",
                    input.tool_name,
                    &format!("Focus Trap: {} ({})", trap.label, trap.kind.as_str()),
                    &trap.escape_hint,
                    Some(trap.clone()),
                    Some(&format!("{} · {}", input.scope_key, decision.pathway_id)),
                );
            }
        }

        if let Some(ref dir) = decision.escape_directive {
            let escaped_tag = if dir.focus_escaped { " [FOCUS_ESCAPED!]" } else { "" };
            let focus_tag = dir
                .active_focus_label
                .as_deref()
                .map(|f| format!(" · focus='{f}'"))
                .unwrap_or_default();
            sess.ephemeral_nursery_mut().set_active_focus_trap_directive(Some(format!(
                "[ACTIVE FOCUS TRAP: {} '{}'{} · {} trapped ctrl{} · escape: {}]",
                dir.trap_kind,
                dir.trap_label,
                escaped_tag,
                dir.trapped_element_count,
                focus_tag,
                dir.escape_hint
            )));
        } else if is_cua_wire_tool(input.tool_name) && input.succeeded {
            // Fresh CUA observation with NO active focus trap clears the stale trap directive.
            sess.ephemeral_nursery_mut().set_active_focus_trap_directive(None);
        }

        let mut tossed_immediately = 0usize;
        if decision.retention_class == TraceRetentionClass::Ephemeral {
            if let Some(digest) = decision.digest {
                let compact_env = render_tossed_tool_envelope(&digest);
                let is_zero_mut_repeat = sess
                    .ephemeral_nursery()
                    .is_zero_mutation_repeat_recall(
                        input.tool_name,
                        &decision.surface_key,
                        &digest.state_hash,
                    );
                if decision.redundant_recall_detected || is_zero_mut_repeat {
                    sess.ephemeral_nursery_mut().record_rapid_recall_avoided();
                }
                let allow_mid_turn_toss = is_cua_wire_tool(input.tool_name)
                    || input.wire_bytes >= 16_384
                    || sess.ephemeral_nursery().stats().active_raw_bytes >= 64 * 1024;
                let superseded = sess.ephemeral_nursery_mut().ingest(
                    input.round,
                    input.tool_call_id.to_string(),
                    input.tool_name.to_string(),
                    decision.surface_key,
                    decision.ttl_rounds,
                    input.wire_bytes,
                    digest,
                );
                sess.ephemeral_nursery_mut()
                    .stamp_latest_digest_time(input.round, now_ms());
                sess.add_ephemeral_tool_result(
                    input.tool_call_id.to_string(),
                    input.tool_name.to_string(),
                    wire_str,
                    compact_env,
                );
                if allow_mid_turn_toss {
                    tossed_immediately = sess.toss_ephemeral_tool_results(&superseded);
                }
            } else {
                sess.add_message(SessionMessage::tool_result(
                    input.tool_call_id.to_string(),
                    input.tool_name.to_string(),
                    wire_str,
                ));
            }
        } else {
            sess.add_message(SessionMessage::tool_result(
                input.tool_call_id.to_string(),
                input.tool_name.to_string(),
                wire_str,
            ));
        }

        OrchestratedTraceOutcome {
            pathway_id: decision.pathway_id,
            retention_class: decision.retention_class,
            tossed_immediately,
            escape_directive: decision.escape_directive,
        }
    }

    /// Convenience entrypoint using the process-wide `global_ephemeral_pathway_factory()`.
    pub fn ingest_tool_trace(
        sess: &mut SessionStore,
        input: &TracePathwayInput<'_>,
        wire_str: String,
    ) -> OrchestratedTraceOutcome {
        Self::ingest_tool_trace_with_factory(
            global_ephemeral_pathway_factory(),
            sess,
            input,
            wire_str,
        )
    }

    /// Sweeps expired raw ephemeral traces at the end of `round` using KV-cache-safe gating:
    /// CUA sensory traces and oversized (`>= 16 KiB`) probes are reclaimed immediately, while
    /// small coding probes (`list_dir`/`grep_search`) stay byte-immutable mid-turn so provider
    /// prefix KV-caches achieve `>= 95%` hit rates (and drain cleanly at turn end / compaction).
    pub fn sweep_round_expired(sess: &mut SessionStore, round: u64) -> usize {
        let expired = sess
            .ephemeral_nursery_mut()
            .sweep_expired_kv_safe(round, 16_384, 64 * 1024);
        sess.toss_ephemeral_tool_results(&expired)
    }

    /// Pre-execution zero-compute short-circuit gate for read-only unmutated ephemeral recalls.
    pub fn preflight_batch(
        sess: &mut SessionStore,
        scheduled_calls: &[ScheduledToolCall],
        at_ms: u64,
    ) -> PreflightBatchPartition {
        preflight_short_circuit_calls(sess, scheduled_calls, at_ms)
    }

    /// Builds a structured manifest + live telemetry JSON packet for `cua_context_packet()`.
    pub fn telemetry_packet(sess: &SessionStore) -> Value {
        let stats = sess.ephemeral_nursery().stats();
        let pathways: Vec<PathwayDescriptor> = global_ephemeral_pathway_factory().list_pathways();
        json!({
            "factory": "EphemeralPathwayFactory",
            "pathwayCount": pathways.len(),
            "pathways": pathways,
            "stats": stats,
            "activeRawEntries": stats.active_raw_entries,
            "activeRawBytes": stats.active_raw_bytes,
            "activeDigestsCount": stats.active_digests_count,
            "totalIngested": stats.total_ingested,
            "totalTossed": stats.total_tossed,
            "totalSuperseded": stats.total_superseded,
            "totalBytesReclaimed": stats.total_bytes_reclaimed,
            "rapidRecallsAvoided": stats.rapid_recalls_avoided,
            "zeroComputeShortCircuits": stats.zero_compute_short_circuits,
            "activeFocusTrapDirective": sess.ephemeral_nursery().active_focus_trap_directive(),
            "pathwayHits": stats.pathway_hits,
        })
    }
}
