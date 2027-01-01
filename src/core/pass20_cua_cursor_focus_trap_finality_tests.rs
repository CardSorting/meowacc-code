// [LAYER: CORE]
//! Pass 20 Zenith Adversarial Verification Suite:
//! - Simulated cursor waypoints (`cursorFromPoint` -> `cursorPoint`), `SimulatedCursorMode`,
//!   active keyboard focus ring, and WAI-ARIA/AX Focus-Trap containment + focus-escape detection
//! - Browser surface revision split-brain closure (`snapshot` -> `click` without `url` arg)
//! - Incremental `CuaReconciledFact.epoch` filtering (zero repeated stale facts in warm deltas),
//!   Single-Active-Truth fact reconciliation, and safe `MAX_CUA_SCOPES` eviction
//! - Targeted per-`claim_id` `resolve_ambiguous` with SHA-256 `evidence_hash` binding +
//!   tamper-evident `verify_finality_seal` catching post-finalization active-fact mutation
//! - Cross-wave & overlapping-file swarm deduplication + `ProjectContextBridge` settlement continuity.

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::studio_project_service::launch_project_team;
use crate::domain::cua_session_bridge::CuaSessionBridge;
use crate::domain::interfaces::IBrowserBridge;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::swarm::SwarmAssignment;
use crate::domain::types::bot_types::BotProfile;
use crate::domain::types::cua_settlement_types::{
    CuaActionFinality, CuaClaimDisposition, CuaKnowledgeStatus, MAX_CUA_SCOPES,
};
use crate::domain::types::runtime::{AgentConfig, CancellationToken, EngineTickOutcome};
use crate::domain::types::studio_project_types::StudioProjectPhase;
use crate::infrastructure::cua_live_presence::{
    publish_cua_presence_event, publish_cua_session_state, CuaLivePresenceSnapshot,
    CuaPresenceUpdate,
};
use crate::plumbing::cua_focus_trap::{
    extract_focus_and_trap_from_snapshot, FocusTrapKind, SimulatedCursorMode,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct SurfaceSeqBrowserBridge {
    calls: AtomicUsize,
    responses: Vec<Result<Value, String>>,
}

impl IBrowserBridge for SurfaceSeqBrowserBridge {
    fn is_connected(&self) -> bool {
        true
    }
    fn backend_name(&self) -> &'static str {
        "scripted_p20_browser"
    }
    fn probe_status(&self) -> Value {
        json!({ "connected": true })
    }
    fn execute_browser(&self, _args: &Value, _cancel: Option<&CancellationToken>) -> Result<Value, String> {
        let i = self.calls.fetch_add(1, Ordering::SeqCst);
        self.responses.get(i).cloned().unwrap_or_else(|| Ok(json!({ "ok": true })))
    }
}

fn make_bot(parent: &AgentEngine, id: &str) -> BotProfile {
    let mut base = parent.bot_roster().get_bot("ceo-parent").expect("ceo-parent");
    base.id = id.to_string();
    base.name = id.to_string();
    base.mission_id = None;
    base
}

#[test]
fn test_pass20_simulated_cursor_waypoints_and_focus_trap_presence_roundtrip() {
    let _guard = crate::infrastructure::cua_live_presence::presence_test_guard();
    let tmp = std::env::temp_dir().join(format!("heav3ns_p20_presence_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::env::set_var("HEAV3NS_LIVE_PRESENCE_DIR", &tmp);

    let dom_snap = json!({
        "windowScreenBounds": [80.0, 40.0, 1280.0, 820.0],
        "viewportOffsetY": 88.0,
        "focusTrap": {
            "active": true,
            "kind": "aria_modal",
            "label": "Delete Production Key",
            "bounds": [340.0, 210.0, 560.0, 320.0],
            "trappedElementCount": 3
        },
        "activeFocus": {
            "id": "cancel-btn",
            "role": "button",
            "label": "Cancel",
            "bounds": [420.0, 460.0, 110.0, 34.0]
        }
    });
    let (focus_ring, focus_trap) = extract_focus_and_trap_from_snapshot(&dom_snap, false);
    let focus_ring = focus_ring.expect("active keyboard focus ring");
    let focus_trap = focus_trap.expect("aria modal focus trap");
    assert!(focus_ring.in_trap, "Cancel button sits inside modal trap bounds");
    assert!(!focus_trap.focus_escaped);
    assert_eq!(focus_trap.kind, FocusTrapKind::AriaModal);

    publish_cua_session_state(true, "desktop-automator", "Desktop Automator", "Release Check");
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: "acting".into(),
        target_app: "Google Chrome".into(),
        action_kind: "click".into(),
        action_title: "Clicking 'Settings'".into(),
        cursor_point: Some([210.0, 160.0]),
        is_synthetic_input: true,
        record_step: true,
        ..Default::default()
    });
    publish_cua_presence_event(CuaPresenceUpdate {
        phase: "focus_trapped".into(),
        target_app: "Google Chrome".into(),
        action_kind: "click".into(),
        action_title: "Clicking 'Cancel'".into(),
        cursor_point: Some([555.0, 605.0]),
        cursor_mode: Some(SimulatedCursorMode::Trapped),
        active_focus: Some(focus_ring.clone()),
        focus_trap: Some(focus_trap.clone()),
        session_context_badge: Some("project:p20 · epoch 4 · dedup 2".into()),
        is_synthetic_input: true,
        record_step: true,
        ..Default::default()
    });

    let raw = std::fs::read_to_string(tmp.join("presence.json")).expect("presence.json");
    let snap: CuaLivePresenceSnapshot = serde_json::from_str(&raw).expect("valid v2 snapshot");
    assert_eq!(snap.version, 2);
    assert_eq!(snap.cursor_from_point, Some([210.0, 160.0]));
    assert_eq!(snap.cursor_point, Some([555.0, 605.0]));
    assert_eq!(snap.cursor_mode, "trapped");
    assert_eq!(snap.cursor_waypoints.len(), 2);
    assert_eq!(snap.active_focus, Some(focus_ring));
    assert_eq!(snap.focus_trap, Some(focus_trap));
    assert_eq!(snap.session_context_badge, "project:p20 · epoch 4 · dedup 2");

    std::env::remove_var("HEAV3NS_LIVE_PRESENCE_DIR");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn test_pass20_browser_surface_tracking_eliminates_split_brain_revision_dedup() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_p20_surface_{}", now_ms()));
    std::fs::create_dir_all(&ws).unwrap();

    let bridge = Arc::new(SurfaceSeqBrowserBridge {
        calls: AtomicUsize::new(0),
        responses: vec![
            // 0: snapshot on https://console.example/app with stateHash = hash_v1
            Ok(json!({ "ok": true, "url": "https://console.example/app", "stateHash": "hash_v1", "interactiveElements": [] })),
            // 1: Bot A click (NO url arg!) -> settles on hash_v1
            Ok(json!({
                "ok": true,
                "transitionVerdict": { "stateChanged": true, "outcomeClass": "useful", "verificationStatus": "verified_transition", "signals": ["dom_changed"], "reason": "clicked" }
            })),
            // 2: fresh snapshot observes stateHash = hash_v2 -> advances ui_tree_revision!
            Ok(json!({ "ok": true, "url": "https://console.example/app", "stateHash": "hash_v2", "interactiveElements": [] })),
            // 3: Bot B click on same label NOW succeeds because tracked surface advanced to rev 2!
            Ok(json!({
                "ok": true,
                "transitionVerdict": { "stateChanged": true, "outcomeClass": "useful", "verificationStatus": "verified_transition", "signals": ["dom_changed"], "reason": "clicked_v2" }
            })),
        ],
    });
    let provider = core_runtime().create_scripted_provider(vec![]).as_llm_provider();
    let parent = AgentEngine::new(&ws, AgentConfig::default(), provider);
    parent.set_browser_bridge(Some(bridge.clone()));
    let bot_a = parent.fork_for_bot(&make_bot(&parent, "bot-a"), ws.clone());
    let bot_b = parent.fork_for_bot(&make_bot(&parent, "bot-b"), ws.clone());
    bot_a.tools.set_context_scope_key("project:p20-surf");
    bot_b.tools.set_context_scope_key("project:p20-surf");

    let mut snap_args = Map::new();
    snap_args.insert("action".into(), json!("snapshot"));
    let _ = bot_a.tools.dispatch_browser_use_unified(&snap_args, &ws, None).await.unwrap();

    // Click with NO `url` or `domain` arg — must inherit tracked `browser:<sha256(url)>` surface!
    let mut click_args = Map::new();
    click_args.insert("action".into(), json!("click"));
    click_args.insert("label".into(), json!("Continue"));
    let (r1, _) = bot_a.tools.dispatch_browser_use_unified(&click_args, &ws, None).await.unwrap();
    assert_eq!(r1["cuaSettlement"]["finality"], "predicate_verified");

    // Sibling Bot B repeating identical click at unchanged rev MUST short-circuit!
    let (r2, _) = bot_b.tools.dispatch_browser_use_unified(&click_args, &ws, None).await.unwrap();
    assert_eq!(r2["deduplicated"], true);
    assert_eq!(bridge.calls.load(Ordering::SeqCst), 2, "duplicate click must not hit browser");

    // Fresh snapshot advances tracked surface stateHash -> Bot B's next click is admitted cleanly!
    let _ = bot_a.tools.dispatch_browser_use_unified(&snap_args, &ws, None).await.unwrap();
    let (r3, _) = bot_b.tools.dispatch_browser_use_unified(&click_args, &ws, None).await.unwrap();
    assert_eq!(r3["cuaSettlement"]["finality"], "predicate_verified");
    assert_eq!(bridge.calls.load(Ordering::SeqCst), 4);

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn test_pass20_targeted_ambiguous_resolution_incremental_facts_seal_tamper_and_safe_eviction() {
    let mut bridge = CuaSessionBridge::new();
    // 1. Targeted per-claim ambiguous resolution with evidence_hash binding
    let c1 = match bridge.claim_or_dedup_action("project:p20", "bot-a", "click", "Chrome", "w1", "el:a", None, 1, false, 1_000) {
        CuaClaimDisposition::Claimed(c) => c,
        other => panic!("expected c1 Claimed, got {other:?}"),
    };
    let c2 = match bridge.claim_or_dedup_action("project:p20", "bot-a", "click", "Chrome", "w1", "el:b", None, 1, false, 1_010) {
        CuaClaimDisposition::Claimed(c) => c,
        other => panic!("expected c2 Claimed, got {other:?}"),
    };
    bridge.settle_action("project:p20", &c1.claim_id, c1.fencing_epoch, CuaActionFinality::UnknownAmbiguous, 0, 1, "timeout1", 1_020).unwrap();
    bridge.settle_action("project:p20", &c2.claim_id, c2.fencing_epoch, CuaActionFinality::UnknownAmbiguous, 0, 1, "timeout2", 1_030).unwrap();

    // Resolve ONLY c1 -> c2 MUST remain UnknownAmbiguous!
    assert_eq!(bridge.resolve_ambiguous_claim("project:p20", Some(&c1.claim_id), true, 2, "verified c1 landed", 1_040), 1);
    let snap_mid = bridge.snapshot_scope("project:p20");
    let c1_after = snap_mid.claims.iter().find(|c| c.claim_id == c1.claim_id).unwrap();
    let c2_after = snap_mid.claims.iter().find(|c| c.claim_id == c2.claim_id).unwrap();
    assert_eq!(c1_after.finality, CuaActionFinality::PredicateVerified);
    assert!(c1_after.evidence_hash.is_some());
    assert_eq!(c2_after.finality, CuaActionFinality::UnknownAmbiguous);

    // Resolve c2 as Aborted -> now finalization succeeds and `verify_finality_seal` passes!
    assert_eq!(bridge.resolve_ambiguous_claim("project:p20", Some(&c2.claim_id), false, 2, "confirmed c2 did not fire", 1_050), 1);
    let _ = bridge.record_fact("project:p20", "page:status", "Draft Saved", "bot-a", "Chrome", 2, CuaKnowledgeStatus::Active, 1_060);
    let ep_after_fact1 = bridge.snapshot_scope("project:p20").epoch;
    let _ = bridge.record_fact("project:p20", "page:next", "Ready To Publish", "bot-a", "Chrome", 3, CuaKnowledgeStatus::Active, 1_070);

    // 2. Incremental fact delta for warm session MUST emit ONLY the newly added fact (`page:next`), NOT old `page:status`!
    let (_new_ep, delta) = bridge
        .format_context_delta("project:p20", "bot-b", ep_after_fact1, 1_200)
        .expect("incremental delta");
    assert!(delta.contains("page:next"), "new fact must appear: {delta}");
    assert!(!delta.contains("page:status"), "already-seen fact must NOT leak again: {delta}");

    // 3. Finalize & verify cryptographic finality seal — mutating an active fact MUST invalidate seal!
    let fin = bridge.reconcile_or_finalize_scope("project:p20", Some("Chrome"), Some(3), true, Some("Pass 20 sealed"), 1_080);
    assert!(fin.finality_verified);
    assert!(bridge.verify_finality_seal("project:p20"));
    if let Some(ledger) = bridge.scopes.get_mut("project:p20") {
        if let Some(f) = ledger.facts.iter_mut().find(|f| f.fact_key == "page:next") {
            f.value_hash = "tampered00000000".to_string();
        }
    }
    assert!(
        !bridge.verify_finality_seal("project:p20"),
        "post-finalization active fact tampering MUST fail verify_finality_seal!"
    );

    // 4. Safe scope eviction MUST protect workspace:global & live leased scopes when > MAX_CUA_SCOPES
    let mut evict_bridge = CuaSessionBridge::new();
    let _ = evict_bridge.record_fact("workspace:global", "root:anchor", "keep", "bot", "App", 1, CuaKnowledgeStatus::Active, 100);
    let _ = evict_bridge.acquire_session_lease("project:live-leased", "bot-owner", "t1", 60_000, false, 200).unwrap();
    for i in 0..(MAX_CUA_SCOPES + 10) {
        let _ = evict_bridge.record_fact(&format!("project:ephemeral-{i}"), "k", "v", "bot", "App", 1, CuaKnowledgeStatus::Active, 1_000 + i as u64);
    }
    assert!(evict_bridge.scopes.contains_key("workspace:global"), "workspace:global must never be evicted");
    assert!(evict_bridge.scopes.contains_key("project:live-leased"), "live leased scope must never be evicted");
}

#[tokio::test]
async fn test_pass20_swarm_dedups_overlapping_files_across_waves_and_settles_project_bridge() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_p20_swarm_{}", now_ms()));
    std::fs::create_dir_all(&ws).unwrap();
    let provider = core_runtime()
        .create_scripted_provider(vec![
            ScriptedStepSpec::Text("Implemented src/billing.rs cleanly.".into()),
            ScriptedStepSpec::Text("Added tests/billing_test.rs cleanly.".into()),
        ])
        .as_llm_provider();
    let parent = Arc::new(AgentEngine::new(ws.clone(), AgentConfig::default(), provider));
    let proj = parent.studio_projects().create_project("Billing App", false, None).unwrap();
    let mut prop = proj.clone();
    prop.phase = StudioProjectPhase::Proposed;
    prop.brief = "Ship billing engine".into();
    let _ = parent.studio_projects().update_project(prop);
    let (launched, _mission, _job, _) = launch_project_team(&parent, &proj.id, None).unwrap();
    let proj_ws = std::path::PathBuf::from(&launched.workspace_path);
    std::fs::create_dir_all(proj_ws.join("src")).unwrap();
    std::fs::write(proj_ws.join("src/billing.rs"), "pub fn bill() -> u64 { 1 }\n").unwrap();
    let lead_profile = launched.team_builder_bot_profile();
    let pool = BotRuntimePool::new(Arc::clone(&parent));
    let lead_engine = pool.engine_for_bot(&lead_profile);
    lead_engine.set_posture(crate::domain::types::runtime::ExecutionPosture::AcceptEdits);

    let res = lead_engine
        .run_swarm(
            "Build billing engine",
            vec![
                SwarmAssignment {
                    id: "spec-1".into(),
                    role: "coder".into(),
                    objective: "Implement billing core".into(),
                    depends_on: vec![],
                    assigned_files: vec!["src/billing.rs".into()],
                },
                // Different objective wording, SAME assigned file in Wave 1 -> MUST short-circuit!
                SwarmAssignment {
                    id: "spec-2-overlap".into(),
                    role: "coder".into(),
                    objective: "Write invoice ledger module".into(),
                    depends_on: vec![],
                    assigned_files: vec!["./src/billing.rs".into()],
                },
                // Wave 2 trying to re-touch src/billing.rs -> MUST short-circuit across waves!
                SwarmAssignment {
                    id: "spec-3-cross-wave-dup".into(),
                    role: "coder".into(),
                    objective: "Refactor billing file again".into(),
                    depends_on: vec!["spec-1".into()],
                    assigned_files: vec!["src/billing.rs".into()],
                },
                // Disjoint Wave 2 file -> runs cleanly!
                SwarmAssignment {
                    id: "spec-4-disjoint".into(),
                    role: "verifier".into(),
                    objective: "Write billing unit tests".into(),
                    depends_on: vec!["spec-1".into()],
                    assigned_files: vec!["tests/billing_test.rs".into()],
                },
            ],
            None,
            None,
        )
        .await;
    assert_eq!(res.outcome, EngineTickOutcome::Completed);
    let r2 = res.reports.iter().find(|r| r.id == "spec-2-overlap").unwrap();
    let r3 = res.reports.iter().find(|r| r.id == "spec-3-cross-wave-dup").unwrap();
    assert!(r2.response.contains("DEDUP_SWARM_BRIDGE_HIT"), "overlapping same-wave file must dedup: {}", r2.response);
    assert!(r3.response.contains("DEDUP_SWARM_BRIDGE_HIT"), "cross-wave overlapping file must dedup: {}", r3.response);

    // Completed ProjectScoped swarm specialist MUST settle verified deliverable into ProjectContextBridge!
    let bridge_snap = parent.project_bridge().snapshot_for_project(&launched.id);
    assert!(
        bridge_snap
            .work_records
            .iter()
            .any(|w| w.artifacts.iter().any(|a| a == "src/billing.rs") && w.finality.blocks_duplicate_work()),
        "ProjectScoped swarm completion must settle verified artifact into ProjectContextBridge"
    );
    let _ = lock_unpoison(lead_engine.session()).messages().len();
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&proj_ws);
}

#[test]
fn test_pass21_ephemeral_trace_pathway_tosses_fast_spares_transcript_and_feeds_fast_digest() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_p21_eph_{}", now_ms()));
    std::fs::create_dir_all(&ws).unwrap();
    let provider = core_runtime().create_scripted_provider(vec![]).as_llm_provider();
    let engine = AgentEngine::new(ws.clone(), AgentConfig::default(), provider);

    let make_big_snap = |hash: &str, trap_label: &str| {
        json!({
            "ok": true,
            "url": "https://console.example/app",
            "title": "App Release",
            "stateHash": hash,
            "focusTrap": { "active": true, "kind": "aria_modal", "label": trap_label, "bounds": [100, 100, 420, 260] },
            "activeFocus": { "id": "confirm-btn", "role": "button", "label": "Confirm", "bounds": [340, 300, 100, 32] },
            "interactiveElements": [
                { "somId": 1, "label": "Confirm", "role": "button" },
                { "somId": 2, "label": "Cancel", "role": "button" }
            ],
            "textDigest": "padding ".repeat(600)
        })
    };

    let tc1 = crate::domain::types::messages::ToolCall {
        id: "call_eph_1".into(),
        r#type: "function".into(),
        function: crate::domain::types::messages::ToolCallFunction {
            name: "browser_use".into(),
            arguments: r#"{"action":"snapshot"}"#.into(),
        },
        thought_signature: None,
    };
    let rec1 = crate::domain::types::progress::ToolExecutionRecord {
        name: "browser_use".into(),
        call_id: Some("call_eph_1".into()),
        args: Some(json!({"action": "snapshot"})),
        output: make_big_snap("h_round_1", "Confirm Release v1"),
        success: true,
        denied: None,
        output_limited: None,
        error: None,
        duration_ms: 14,
    };
    let mut all = Vec::new();
    let (mut dev_mut, mut ci_chk, mut ci_fail) = (false, false, false);
    let mut mutated_paths = Vec::new();

    // Round 1: ephemeral snapshot is hot in `messages`, but NEVER cloned raw into `transcript`!
    engine.record_round_tool_results(1, &[tc1], vec![rec1], &mut all, &mut dev_mut, &mut ci_chk, &mut ci_fail, &mut mutated_paths);
    {
        let sess = lock_unpoison(engine.session());
        let tx_msg = sess.transcript().last().expect("transcript digest");
        assert!(tx_msg.content.contains("\"ephemeralTossed\":true"), "transcript must store ONLY compact digest, never raw snapshot!");
        assert!(tx_msg.content.len() < 700, "transcript entry must stay tiny; got {}B", tx_msg.content.len());
        let live_msg = sess.messages().last().expect("live msg");
        assert!(live_msg.content.len() > 2_000, "current round stays hot in messages for immediate action");
    }

    // Round 2: second snapshot on same surface IMMEDIATELY supersedes & tosses Round 1 from `messages`!
    let tc2 = crate::domain::types::messages::ToolCall {
        id: "call_eph_2".into(),
        r#type: "function".into(),
        function: crate::domain::types::messages::ToolCallFunction {
            name: "browser_use".into(),
            arguments: r#"{"action":"snapshot"}"#.into(),
        },
        thought_signature: None,
    };
    let rec2 = crate::domain::types::progress::ToolExecutionRecord {
        name: "browser_use".into(),
        call_id: Some("call_eph_2".into()),
        args: Some(json!({"action": "snapshot"})),
        output: make_big_snap("h_round_2", "Confirm Release v2"),
        success: true,
        denied: None,
        output_limited: None,
        error: None,
        duration_ms: 12,
    };
    engine.record_round_tool_results(2, &[tc2], vec![rec2], &mut all, &mut dev_mut, &mut ci_chk, &mut ci_fail, &mut mutated_paths);
    {
        let sess = lock_unpoison(engine.session());
        let first_tool = sess.messages().iter().find(|m| m.tool_call_id.as_deref() == Some("call_eph_1")).expect("call_eph_1");
        assert!(first_tool.content.contains("\"ephemeralTossed\":true"), "superseded snapshot MUST be tossed immediately from messages!");
        let st = sess.ephemeral_nursery().stats();
        assert_eq!(st.total_superseded, 1);
        assert!(st.total_bytes_reclaimed > 1_500);
        let strip = sess.ephemeral_nursery().format_fast_digest_strip(700).expect("fast digest strip");
        assert!(strip.contains("h_round_2"));
        assert!(strip.contains("aria_modal(Confirm Release v2)"));
        assert!(strip.contains("#1:Confirm"));
    }

    // Unified CUA context packet exposes live Ephemeral Trace Pathway metrics!
    let packet = engine.cua_context_packet();
    assert_eq!(packet["ephemeralTracePathway"]["totalTossed"], json!(1));
    assert!(packet["ephemeralTracePathway"]["totalBytesReclaimed"].as_u64().unwrap_or(0) > 1_500);

    let _ = std::fs::remove_dir_all(&ws);
}

struct MockFocusTrapBrowserBridge {
    clicks: AtomicUsize,
}

impl IBrowserBridge for MockFocusTrapBrowserBridge {
    fn is_connected(&self) -> bool { true }
    fn backend_name(&self) -> &'static str { "mock_focus_trap_cdp" }
    fn probe_status(&self) -> Value { json!({"connected": true}) }
    fn execute_browser(&self, args: &Value, _cancel: Option<&CancellationToken>) -> Result<Value, String> {
        let action = args.get("action").and_then(Value::as_str).unwrap_or("snapshot");
        if action == "snapshot" {
            return Ok(json!({
                "ok": true,
                "url": "https://console.example/modal",
                "title": "Modal Gate",
                "stateHash": "modal_trap_hash_1",
                "focusTrap": {
                    "active": true,
                    "kind": "aria_modal",
                    "label": "Confirm Delete",
                    "bounds": [300.0, 200.0, 400.0, 300.0],
                    "trappedElementCount": 3
                },
                "interactiveElements": [{ "somId": 1, "label": "Confirm", "role": "button" }]
            }));
        }
        self.clicks.fetch_add(1, Ordering::SeqCst);
        Ok(json!({
            "ok": true,
            "action": action,
            "x": args.get("x"),
            "y": args.get("y"),
            "transitionVerdict": { "verificationStatus": "verified_transition", "signals": ["clicked"], "reason": "ok" }
        }))
    }
}

#[tokio::test]
async fn test_pass23_active_focus_trap_containment_guard_blocks_outside_clicks_and_allows_inside_or_opt_in() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_p23_trap_{}", now_ms()));
    std::fs::create_dir_all(&ws).unwrap();
    let provider = core_runtime().create_scripted_provider(vec![]).as_llm_provider();
    let engine = AgentEngine::new(ws.clone(), AgentConfig::default(), provider);
    engine.set_posture(crate::domain::types::runtime::ExecutionPosture::AcceptEdits);
    let mock = Arc::new(MockFocusTrapBrowserBridge { clicks: AtomicUsize::new(0) });
    engine.set_browser_bridge(Some(mock.clone()));

    // 1. Observe modal snapshot -> arms active Focus-Trap containment fence [300,200,400,300]
    let mut snap_args = Map::new();
    snap_args.insert("action".into(), json!("snapshot"));
    let _ = engine.tools().dispatch_browser_use_unified(&snap_args, &ws, None).await.unwrap();

    // 2. Click OUTSIDE modal at (40, 40) -> BLOCKED (zero clicks executed, blockedAttempts=1)
    let mut out_args = Map::new();
    out_args.insert("action".into(), json!("click"));
    out_args.insert("x".into(), json!(40.0));
    out_args.insert("y".into(), json!(40.0));
    let (res1, _) = engine.tools().dispatch_browser_use_unified(&out_args, &ws, None).await.unwrap();
    assert_eq!(res1["effect"], json!("focus_trap_blocked"));
    assert_eq!(res1["blockedAttempts"], json!(1));
    assert_eq!(mock.clicks.load(Ordering::SeqCst), 0);

    // Second outside click increments blockedAttempts=2
    let (res2, _) = engine.tools().dispatch_browser_use_unified(&out_args, &ws, None).await.unwrap();
    assert_eq!(res2["blockedAttempts"], json!(2));
    assert_eq!(mock.clicks.load(Ordering::SeqCst), 0);

    // Strategy packet MUST reflect active focus trap + blocking gate
    let pkt = engine.cua_context_packet();
    assert_eq!(pkt["orchestratorStrategy"]["recommendedNextAction"], json!("RESOLVE_ACTIVE_FOCUS_TRAP"));
    assert_eq!(pkt["orchestratorStrategy"]["activeFocusTrap"]["blockedAttempts"], json!(2));

    // 3. Click INSIDE modal at (450, 320) -> ALLOWED cleanly!
    let mut in_args = Map::new();
    in_args.insert("action".into(), json!("click"));
    in_args.insert("x".into(), json!(450.0));
    in_args.insert("y".into(), json!(320.0));
    let (res_in, _) = engine.tools().dispatch_browser_use_unified(&in_args, &ws, None).await.unwrap();
    assert_eq!(res_in["ok"], json!(true));
    assert_eq!(mock.clicks.load(Ordering::SeqCst), 1);

    // 4. Outside click with explicit allowOutsideFocusTrap:true -> ALLOWED (backdrop dismiss)!
    out_args.insert("allowOutsideFocusTrap".into(), json!(true));
    let (res_opt, _) = engine.tools().dispatch_browser_use_unified(&out_args, &ws, None).await.unwrap();
    assert_eq!(res_opt["ok"], json!(true));
    assert_eq!(mock.clicks.load(Ordering::SeqCst), 2);

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn test_pass23_mid_turn_cua_bridge_delta_propagates_sibling_settlement_without_stale_reemit() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_p23_delta_{}", now_ms()));
    std::fs::create_dir_all(&ws).unwrap();
    let provider = core_runtime().create_scripted_provider(vec![]).as_llm_provider();
    let cfg = AgentConfig::default();
    let engine = AgentEngine::new(ws.clone(), cfg.clone(), provider);
    let scope = engine.tools().cua_scope_key();

    // Baseline round prompt: zero CUA deltas yet
    let (_, msgs0, _, _, _) = engine.compose_round_prompt_and_prefix(
        &cfg,
        crate::domain::types::runtime::ExecutionAuthorityLevel::Interactive,
        crate::domain::types::runtime::ExecutionPosture::AcceptEdits,
    );
    assert!(!msgs0.iter().any(|m| m.content.contains("CUA SESSION BRIDGE")));

    // Sibling bot settles a CUA action mid-turn!
    {
        let mut br = lock_unpoison(&engine.tools().cua_session_bridge);
        let c = match br.claim_or_dedup_action(&scope, "sibling-bot", "click", "Chrome", "w1", "btn:publish", None, 1, false, 1_000) {
            CuaClaimDisposition::Claimed(c) => c,
            other => panic!("expected Claimed, got {other:?}"),
        };
        br.settle_action(&scope, &c.claim_id, c.fencing_epoch, CuaActionFinality::PredicateVerified, 1, 2, "Published", 1_100).unwrap();
    }

    // Next round prompt MUST immediately see sibling settlement mid-turn!
    let (_, msgs1, _, _, _) = engine.compose_round_prompt_and_prefix(
        &cfg,
        crate::domain::types::runtime::ExecutionAuthorityLevel::Interactive,
        crate::domain::types::runtime::ExecutionPosture::AcceptEdits,
    );
    assert!(
        msgs1.iter().any(|m| m.content.contains("CUA SESSION BRIDGE") && m.content.contains("btn:publish")),
        "mid-turn round must receive newly settled sibling CUA claim"
    );

    // Subsequent round with NO new CUA activity MUST NOT re-emit duplicate bridge delta!
    let (_, msgs2, _, _, _) = engine.compose_round_prompt_and_prefix(
        &cfg,
        crate::domain::types::runtime::ExecutionAuthorityLevel::Interactive,
        crate::domain::types::runtime::ExecutionPosture::AcceptEdits,
    );
    assert!(
        !msgs2.iter().any(|m| m.content.contains("CUA SESSION BRIDGE")),
        "warm round with no new CUA epoch must NOT duplicate bridge delta"
    );

    let _ = std::fs::remove_dir_all(&ws);
}
