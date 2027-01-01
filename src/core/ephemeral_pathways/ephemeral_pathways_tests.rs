// [LAYER: CORE]
//! Adversarial unit & integration tests for the curated `src/core/ephemeral_pathways/` Factory.

use crate::core::ephemeral_pathways::{
    global_ephemeral_pathway_factory, EphemeralPathwayFactory, EphemeralPathwayOrchestrator,
    IEphemeralPathwayFactory, IEphemeralTracePathway, PathwayDecision, TracePathwayInput,
};
use crate::core::session_store::{SessionCompactor, SessionStore};
use crate::domain::compaction::CompactionPolicy;
use crate::domain::cua_session_bridge::CuaSessionBridge;
use crate::domain::types::cua_settlement_types::{CuaActionFinality, CuaClaimDisposition};
use crate::domain::types::messages::{Role, SessionMessage};
use crate::plumbing::ephemeral_trace::{EphemeralTraceDigest, TraceRetentionClass};
use serde_json::json;
use std::sync::Arc;

struct CustomAudioTelemetryPathway;

impl IEphemeralTracePathway for CustomAudioTelemetryPathway {
    fn id(&self) -> &'static str {
        "custom_audio_telemetry"
    }
    fn priority(&self) -> u16 {
        92
    }
    fn description(&self) -> &'static str {
        "Custom high-priority audio waveform ephemeral pathway"
    }
    fn default_retention_class(&self) -> TraceRetentionClass {
        TraceRetentionClass::Ephemeral
    }
    fn matches(&self, input: &TracePathwayInput<'_>) -> bool {
        input.tool_name == "audio_waveform_probe"
    }
    fn evaluate(&self, input: &TracePathwayInput<'_>) -> PathwayDecision {
        PathwayDecision {
            pathway_id: self.id(),
            retention_class: TraceRetentionClass::Ephemeral,
            surface_key: "audio:mic".into(),
            ttl_rounds: 1,
            mutates_world: false,
            redundant_recall_detected: false,
            digest: Some(EphemeralTraceDigest {
                tool: input.tool_name.into(),
                surface_key: "audio:mic".into(),
                summary: "rms=-18dB".into(),
                raw_bytes_tossed: input.wire_bytes,
                ..Default::default()
            }),
            active_focus: None,
            focus_trap: None,
            escape_directive: None,
        }
    }
}

#[test]
fn factory_resolves_all_5_curated_pathways_in_priority_order_and_supports_custom_extension() {
    let factory = global_ephemeral_pathway_factory();
    let list = factory.list_pathways();
    assert_eq!(list.len(), 5);
    assert_eq!(list[0].id, "durable_settlement");
    assert_eq!(list[1].id, "focus_trap_containment");
    assert_eq!(list[2].id, "cua_sensory");
    assert_eq!(list[3].id, "workspace_probe");
    assert_eq!(list[4].id, "working_mutation");

    // 1. Failed CUA snapshot MUST route to DurableSettlementPathway (errors are never tossed!)
    let err_out = json!({"ok": false, "error": "TIMEOUT"});
    let d_err = factory.resolve(&TracePathwayInput {
        round: 1,
        tool_call_id: "c0",
        tool_name: "browser_use",
        args: Some(&json!({"action": "snapshot"})),
        raw_output: &err_out,
        wire_payload: &err_out,
        wire_bytes: 120,
        succeeded: false,
        scope_key: "project:p22",
    });
    assert_eq!(d_err.pathway_id, "durable_settlement");
    assert_eq!(d_err.retention_class, TraceRetentionClass::Durable);

    // 2. CUA snapshot WITH active ARIA modal routes to FocusTrapPathway & emits escape directive
    let trapped_out = json!({
        "ok": true,
        "url": "https://console.example/deploy",
        "stateHash": "trap_h1",
        "focusTrap": { "active": true, "kind": "aria_modal", "label": "Confirm Deploy", "bounds": [200, 120, 480, 260], "trappedElementCount": 3 },
        "activeFocus": { "id": "bg-nav", "role": "link", "label": "Home", "bounds": [10, 10, 60, 24] }
    });
    let d_trap = factory.resolve(&TracePathwayInput {
        round: 2,
        tool_call_id: "c1",
        tool_name: "browser_use",
        args: Some(&json!({"action": "snapshot"})),
        raw_output: &trapped_out,
        wire_payload: &trapped_out,
        wire_bytes: 4_800,
        succeeded: true,
        scope_key: "project:p22",
    });
    assert_eq!(d_trap.pathway_id, "focus_trap_containment");
    assert_eq!(d_trap.retention_class, TraceRetentionClass::Ephemeral);
    let esc = d_trap.escape_directive.expect("escape directive");
    assert_eq!(esc.trap_kind, "aria_modal");
    assert!(esc.focus_escaped, "focus outside modal bounds must flag focus_escaped");

    // 3. Clean CUA snapshot routes to CuaSensoryPathway; grep_search routes to WorkspaceProbePathway
    let clean_out = json!({"ok": true, "url": "https://console.example/home", "stateHash": "clean_h1"});
    let d_cua = factory.resolve(&TracePathwayInput {
        round: 3,
        tool_call_id: "c2",
        tool_name: "browser_use",
        args: Some(&json!({"action": "snapshot"})),
        raw_output: &clean_out,
        wire_payload: &clean_out,
        wire_bytes: 3_200,
        succeeded: true,
        scope_key: "project:p22",
    });
    assert_eq!(d_cua.pathway_id, "cua_sensory");

    let grep_out = json!({"matches": [{"file": "src/main.rs"}]});
    let d_fs = factory.resolve(&TracePathwayInput {
        round: 3,
        tool_call_id: "c3",
        tool_name: "grep_search",
        args: Some(&json!({"query": "EphemeralPathwayFactory"})),
        raw_output: &grep_out,
        wire_payload: &grep_out,
        wire_bytes: 5_000,
        succeeded: true,
        scope_key: "project:p22",
    });
    assert_eq!(d_fs.pathway_id, "workspace_probe");

    // 4. Custom pathway registration slots cleanly into deterministic priority order
    let mut custom_factory = EphemeralPathwayFactory::with_builtin_pathways();
    custom_factory.register_pathway(Arc::new(CustomAudioTelemetryPathway));
    assert_eq!(custom_factory.pathway_count(), 6);
    let audio_out = json!({"rms": -18});
    let d_audio = custom_factory.resolve(&TracePathwayInput {
        round: 4,
        tool_call_id: "c4",
        tool_name: "audio_waveform_probe",
        args: None,
        raw_output: &audio_out,
        wire_payload: &audio_out,
        wire_bytes: 2_048,
        succeeded: true,
        scope_key: "direct:d1",
    });
    assert_eq!(d_audio.pathway_id, "custom_audio_telemetry");
    assert_eq!(d_audio.ttl_rounds, 1);
}

#[test]
fn orchestrator_detects_zero_mutation_rapid_recalls_and_compaction_pre_drains_raw_ephemerals() {
    let mut sess = SessionStore::new("p22-orch", std::env::temp_dir(), None);
    sess.add_message(SessionMessage::new(Role::System, "Sys"));
    sess.add_message(SessionMessage::new(Role::User, "Inspect release page"));

    let big_dom = json!({
        "ok": true,
        "url": "https://console.example/app",
        "stateHash": "same_hash_99",
        "interactiveElements": [{ "somId": 1, "label": "Publish", "role": "button" }],
        "textDigest": "dom ".repeat(1_000)
    });
    let raw_wire = json!({ "success": true, "output": big_dom }).to_string();

    // Round 1: initial observation
    let out1 = EphemeralPathwayOrchestrator::ingest_tool_trace(
        &mut sess,
        &TracePathwayInput {
            round: 1,
            tool_call_id: "tc_r1",
            tool_name: "browser_use",
            args: Some(&json!({"action": "snapshot"})),
            raw_output: &big_dom,
            wire_payload: &json!({ "success": true, "output": big_dom }),
            wire_bytes: raw_wire.len(),
            succeeded: true,
            scope_key: "project:p22",
        },
        raw_wire.clone(),
    );
    assert_eq!(out1.pathway_id, "cua_sensory");

    // Round 2: identical snapshot with ZERO world mutations in between -> detected as rapid recall & supersedes tc_r1!
    let out2 = EphemeralPathwayOrchestrator::ingest_tool_trace(
        &mut sess,
        &TracePathwayInput {
            round: 2,
            tool_call_id: "tc_r2",
            tool_name: "browser_use",
            args: Some(&json!({"action": "snapshot"})),
            raw_output: &big_dom,
            wire_payload: &json!({ "success": true, "output": big_dom }),
            wire_bytes: raw_wire.len(),
            succeeded: true,
            scope_key: "project:p22",
        },
        raw_wire.clone(),
    );
    assert_eq!(out2.tossed_immediately, 1);
    assert_eq!(sess.ephemeral_nursery().stats().rapid_recalls_avoided, 1);

    // Forcing SessionStore::compact_session MUST pre-drain tc_r2 BEFORE building checkpoint!
    let compactor = SessionCompactor::default();
    let _ = sess.compact_session(
        &compactor,
        &CompactionPolicy {
            target_input_tokens: Some(500),
            force: true,
            ..Default::default()
        },
    );
    assert_eq!(sess.ephemeral_nursery().stats().active_raw_entries, 0);
    assert_eq!(sess.ephemeral_nursery().stats().active_raw_bytes, 0);
    let tele = EphemeralPathwayOrchestrator::telemetry_packet(&sess);
    assert_eq!(tele["pathwayCount"], json!(5));
    assert!(tele["totalTossed"].as_u64().unwrap_or(0) >= 2);
}

#[test]
fn warm_cua_bridge_delta_never_re_emits_seen_settled_claims_or_empty_headers() {
    let mut bridge = CuaSessionBridge::new();
    let claim = match bridge.claim_or_dedup_action("project:p22", "bot-a", "click", "Chrome", "w1", "el:save", None, 1, false, 1_000) {
        CuaClaimDisposition::Claimed(c) => c,
        other => panic!("expected Claimed, got {other:?}"),
    };
    bridge.settle_action("project:p22", &claim.claim_id, claim.fencing_epoch, CuaActionFinality::PredicateVerified, 1, 2, "Saved", 1_100).unwrap();
    let (ep1, delta1) = bridge.format_context_delta("project:p22", "bot-b", 0, 900).expect("first delta");
    assert!(delta1.contains("el:save"));

    // Bump epoch via a lease acquire (no new settled claim, no new fact) -> warm delta MUST return None (no blank header bloat!)
    let _ = bridge.acquire_session_lease("project:p22", "bot-b", "t1", 30_000, false, 1_200).unwrap();
    let empty_delta = bridge.format_context_delta("project:p22", "bot-b", ep1, 900);
    assert!(empty_delta.is_none(), "warm delta with no new claims/facts must return None, got: {empty_delta:?}");
}

#[test]
fn preflight_gate_short_circuits_unmutated_recalls_respects_force_refresh_causality_and_ttl() {
    use crate::domain::types::tool_schedule::ScheduledToolCall;
    use crate::plumbing::hash_and_math::now_ms;

    let mut sess = SessionStore::new("p23-preflight", std::env::temp_dir(), None);
    let now = now_ms();
    let trapped_dom = json!({
        "ok": true,
        "url": "https://play.google.com/console/release",
        "stateHash": "trap_hash_99",
        "focusTrap": {
            "active": true,
            "kind": "aria_modal",
            "label": "Confirm Rollout",
            "bounds": [300, 200, 420, 280],
            "trappedElementCount": 4
        },
        "activeFocus": {
            "id": "bg-search",
            "role": "textbox",
            "label": "Search",
            "bounds": [20, 20, 140, 28]
        },
        "interactiveElements": [{ "somId": 1, "label": "Rollout", "role": "button" }]
    });
    let wire = json!({ "success": true, "output": trapped_dom }).to_string();
    let out = EphemeralPathwayOrchestrator::ingest_tool_trace(
        &mut sess,
        &TracePathwayInput {
            round: 1,
            tool_call_id: "tc_trap_1",
            tool_name: "browser_use",
            args: Some(&json!({"action": "snapshot"})),
            raw_output: &trapped_dom,
            wire_payload: &json!({ "success": true, "output": trapped_dom }),
            wire_bytes: wire.len(),
            succeeded: true,
            scope_key: "project:p23",
        },
        wire,
    );
    assert_eq!(out.pathway_id, "focus_trap_containment");
    assert!(out.escape_directive.as_ref().is_some_and(|d| d.focus_escaped));

    // Active focus-trap directive MUST be immediately visible in fast-digest strip (even before first toss!)
    let strip = sess
        .ephemeral_nursery()
        .format_fast_digest_strip(800)
        .expect("trap directive must surface in strip");
    assert!(strip.contains("ACTIVE FOCUS TRAP"));
    assert!(strip.contains("FOCUS_ESCAPED"));

    // 1. Repeat snapshot without explicit url arg within TTL -> 0ms ZERO-COMPUTE SHORT-CIRCUIT!
    let repeat_call = ScheduledToolCall {
        id: "tc_repeat".into(),
        name: "browser_use".into(),
        args: json!({"action": "snapshot"}),
    };
    let part = EphemeralPathwayOrchestrator::preflight_batch(&mut sess, &[repeat_call.clone()], now + 200);
    assert_eq!(part.short_circuited, 1);
    assert!(part.live_calls.is_empty());
    let merged = part.merge_live_results(Vec::new());
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].output["zeroComputeShortCircuit"], json!(true));
    assert_eq!(merged[0].output["stateHash"], json!("trap_hash_99"));
    assert_eq!(sess.ephemeral_nursery().stats().zero_compute_short_circuits, 1);

    // 2. forceRefresh:true MUST bypass short-circuit!
    let forced = ScheduledToolCall {
        id: "tc_forced".into(),
        name: "browser_use".into(),
        args: json!({"action": "snapshot", "forceRefresh": true}),
    };
    let part_forced = EphemeralPathwayOrchestrator::preflight_batch(&mut sess, &[forced], now + 300);
    assert_eq!(part_forced.short_circuited, 0);
    assert_eq!(part_forced.live_calls.len(), 1);

    // 3. Read-after-write causality: mutating call before snapshot prevents short-circuiting the snapshot!
    let mut_call = ScheduledToolCall {
        id: "tc_click".into(),
        name: "browser_use".into(),
        args: json!({"action": "click", "somId": 1}),
    };
    let part_causality = EphemeralPathwayOrchestrator::preflight_batch(&mut sess, &[mut_call, repeat_call.clone()], now + 300);
    assert_eq!(part_causality.short_circuited, 0, "post-mutation snapshot in same batch must execute live");
    assert_eq!(part_causality.live_calls.len(), 2);

    // 4. Past 5s live-UI TTL ceiling -> MUST execute live!
    let part_expired = EphemeralPathwayOrchestrator::preflight_batch(&mut sess, &[repeat_call.clone()], now + 6_500);
    assert_eq!(part_expired.short_circuited, 0);

    // 5. World mutation invalidates prior digest -> MUST execute live even within TTL!
    sess.ephemeral_nursery_mut().record_world_mutation(2);
    let part_mutated = EphemeralPathwayOrchestrator::preflight_batch(&mut sess, &[repeat_call], now + 400);
    assert_eq!(part_mutated.short_circuited, 0);

    // 6. Fresh trap-free CUA snapshot automatically clears the stale active focus-trap directive!
    let clean_dom = json!({
        "ok": true,
        "url": "https://play.google.com/console/release",
        "stateHash": "clean_hash_100",
        "interactiveElements": [{ "somId": 1, "label": "Done", "role": "button" }]
    });
    let clean_wire = json!({ "success": true, "output": clean_dom }).to_string();
    let _ = EphemeralPathwayOrchestrator::ingest_tool_trace(
        &mut sess,
        &TracePathwayInput {
            round: 3,
            tool_call_id: "tc_clean_3",
            tool_name: "browser_use",
            args: Some(&json!({"action": "snapshot"})),
            raw_output: &clean_dom,
            wire_payload: &json!({ "success": true, "output": clean_dom }),
            wire_bytes: clean_wire.len(),
            succeeded: true,
            scope_key: "project:p23",
        },
        clean_wire,
    );
    assert!(sess.ephemeral_nursery().active_focus_trap_directive().is_none());
}

#[test]
fn coding_workspace_probes_stay_prefix_immutable_mid_turn_while_draining_at_turn_end() {
    let mut sess = SessionStore::new("kv-prefix-coding", std::env::temp_dir(), None);
    sess.add_message(SessionMessage::new(Role::System, "Sys"));
    sess.add_message(SessionMessage::new(Role::User, "Inspect files and fix bug"));

    let list_out = json!({
        "entries": [
            { "name": "limiter.py", "isDir": false, "size": 512 },
            { "name": "test_limiter.py", "isDir": false, "size": 900 }
        ]
    });
    let raw_wire = json!({ "success": true, "output": list_out }).to_string();
    let out = EphemeralPathwayOrchestrator::ingest_tool_trace(
        &mut sess,
        &TracePathwayInput {
            round: 0,
            tool_call_id: "tc_list_0",
            tool_name: "list_dir",
            args: Some(&json!({ "path": "." })),
            raw_output: &list_out,
            wire_payload: &json!({ "success": true, "output": list_out }),
            wire_bytes: raw_wire.len(),
            succeeded: true,
            scope_key: "workspace:global",
        },
        raw_wire.clone(),
    );
    assert_eq!(out.pathway_id, "workspace_probe");
    assert_eq!(out.tossed_immediately, 0);

    // Mid-turn sweep past TTL MUST NOT mutate small coding probes in-place (preserves 100% KV prefix!)
    let mid_turn_tossed = EphemeralPathwayOrchestrator::sweep_round_expired(&mut sess, 5);
    assert_eq!(mid_turn_tossed, 0, "small coding probes must stay byte-immutable mid-turn");
    let tool_msg = sess
        .messages()
        .iter()
        .find(|m| m.tool_call_id.as_deref() == Some("tc_list_0"))
        .expect("tool msg");
    assert_eq!(tool_msg.content, raw_wire, "historical tool message bytes must be untouched");

    // Turn-end drain still reclaims raw entries cleanly
    let drain = sess.ephemeral_nursery_mut().drain_all_raw();
    assert_eq!(drain.len(), 1);
}

#[test]
fn word_boundary_tool_routing_blocks_false_positive_substrings_and_prompt_omits_non_joy_soul() {
    use crate::core::tool_registry::ToolRegistry;
    use crate::domain::memory::MemoryStore;
    use crate::domain::prefix_and_manifest::format_append_only_context_update;
    use crate::domain::prompt_spec::{SystemPromptSpec, WorkspacePromptFacts};
    use crate::domain::skill_tree::SkillTreeCatalog;
    use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel, ExecutionPosture};
    use std::sync::Mutex;

    let reg = ToolRegistry::new(Arc::new(Mutex::new(MemoryStore::new())));
    let schemas = reg.select_tool_schemas_for(
        "Fix the random domain guide to remove different parallel dag nodes cleanly",
        false,
    );
    let names: Vec<&str> = schemas
        .iter()
        .filter_map(|v| v.pointer("/function/name").and_then(|s| s.as_str()))
        .collect();
    assert_eq!(names.len(), 17, "false-positive substrings must not unlock deferred schemas: {names:?}");
    assert!(!names.contains(&"browser_use"), "random/domain must not unlock browser_use");
    assert!(!names.contains(&"computer_use"), "guide must not unlock computer_use");
    assert!(!names.contains(&"engage_swarm"), "parallel must not unlock engage_swarm");
    assert!(!names.contains(&"skill_forge"), "dag must not unlock skill_forge");
    assert!(!names.contains(&"move_file"), "remove must not unlock move_file");
    assert!(!names.contains(&"get_workspace_diff"), "different must not unlock get_workspace_diff");

    // Non-Joyzoning workspaces must NOT emit Joyzoning layer instructions from default Soul
    let cfg = AgentConfig::default();
    let spec = SystemPromptSpec::for_turn(
        &cfg,
        ExecutionAuthorityLevel::Autonomous,
        Some(SkillTreeCatalog::default_soul()),
    );
    let non_joy = spec.render(&cfg, std::path::Path::new("/tmp/ws"), &WorkspacePromptFacts::default(), &[]);
    assert!(!non_joy.contains("PLUMBING -> DOMAIN"), "non-joy workspace should omit layer directive");
    let joy_facts = WorkspacePromptFacts {
        joyzoning_detected: true,
        ..WorkspacePromptFacts::default()
    };
    let joy = spec.render(&cfg, std::path::Path::new("/tmp/ws"), &joy_facts, &[]);
    assert!(joy.contains("PLUMBING -> DOMAIN"), "joy workspace keeps layer directive");

    // FullAccess without memory omits redundant <context_update>
    assert!(format_append_only_context_update(None, ExecutionPosture::FullAccess).is_none());
    assert!(format_append_only_context_update(Some("k=v"), ExecutionPosture::FullAccess).is_some());

    // Global static Role::System split: two completely different workspaces MUST produce
    // 100% byte-identical Role::System so System + tools hit global VRAM KV-cache on Call 1!
    let (sys_a, ws_a) = spec.render_kv_split(
        &cfg,
        std::path::Path::new("/tmp/ws_attempt_1"),
        &WorkspacePromptFacts {
            os: "linux".into(),
            shell: "/bin/sh".into(),
            workspace_files: vec!["dag.py".into()],
            ..WorkspacePromptFacts::default()
        },
        &[],
    );
    let (sys_b, ws_b) = spec.render_kv_split(
        &cfg,
        std::path::Path::new("/tmp/ws_attempt_2"),
        &WorkspacePromptFacts {
            os: "linux".into(),
            shell: "/bin/sh".into(),
            workspace_files: vec!["limiter.py".into(), "test_limiter.py".into()],
            ..WorkspacePromptFacts::default()
        },
        &[],
    );
    assert_eq!(sys_a, sys_b, "Role::System must be 100% byte-identical across workspaces for global KV reuse");
    assert!(!sys_a.contains("/tmp/ws_attempt"), "workspace path must never leak into Role::System");
    let ws_a_str = ws_a.unwrap();
    let ws_b_str = ws_b.unwrap();
    assert!(!ws_a_str.contains("/tmp/ws_attempt_1"), "ephemeral host path must not leak into KV-split <workspace_context>");
    assert!(ws_a_str.contains("dag.py") && ws_b_str.contains("limiter.py"));

    // Identical repo file layouts in two different temp/worktree paths must produce 100% byte-identical
    // <workspace_context> so Turn-1 Call-1 hits global VRAM KV-cache across worktrees & retries!
    let same_facts = WorkspacePromptFacts {
        os: "linux".into(),
        shell: "/bin/sh".into(),
        workspace_files: vec!["limiter.py".into(), "test_limiter.py".into()],
        ..WorkspacePromptFacts::default()
    };
    let (_, ws_wt1) = spec.render_kv_split(&cfg, std::path::Path::new("/tmp/wt_a1"), &same_facts, &[]);
    let (_, ws_wt2) = spec.render_kv_split(&cfg, std::path::Path::new("/tmp/wt_a2"), &same_facts, &[]);
    assert_eq!(ws_wt1, ws_wt2, "identical repo layouts across worktrees must share Call-1 KV prefix");
}

#[test]
fn pass3_compact_tool_schema_and_reasoning_truncation_detection() {
    use crate::core::tool_specs::builtin_tool_specs;
    use crate::infrastructure::sse_and_response_parsers::parse_multidialect_sse_stream;

    // 1. Compact tool schemas omit empty `required` arrays and empty parameter descriptions.
    let core_tools: Vec<serde_json::Value> = builtin_tool_specs()
        .into_iter()
        .filter(|s| s.is_core)
        .map(|s| s.to_openai_tool())
        .collect();
    let list_dir = core_tools
        .iter()
        .find(|t| t["function"]["name"] == "list_dir")
        .expect("list_dir core tool");
    assert!(
        list_dir["function"]["parameters"].get("required").is_none(),
        "tools with zero required params must omit empty required array"
    );
    let total_bytes = serde_json::to_string(&core_tools).unwrap().len();
    assert!(
        total_bytes < 5_000,
        "core 17-tool JSON schema should stay ultra-lean (< 5000 B), got {total_bytes} B"
    );

    // 2. Reasoning-only max_tokens truncation sets finish_reason='length' & reasoning_only_fallback=true.
    let sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"deep thought...\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
        "data: [DONE]\n\n"
    );
    let resp = parse_multidialect_sse_stream(sse, "openai", |_| None).expect("parse sse");
    assert_eq!(resp.finish_reason.as_deref(), Some("length"));
    assert!(resp.reasoning_only_fallback, "must flag reasoning-only fallback for loop recovery");
    assert!(resp.tool_calls.is_empty());
}
