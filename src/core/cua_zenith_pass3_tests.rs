// [LAYER: CORE]
//! Zenith Pass-3 Adversarial Proof Suite:
//! 1. Cross-tool `computer_use` <-> `spatial_interact` <-> `orchestrate` signature parity (0 triple clicks).
//! 2. `spatial_interact` active focus-trap containment + unified `CuaSessionBridge` reconciliation.
//! 3. Epistemic native `verified_no_op` & browser `precondition_blocked` -> `Aborted` (safe retry)
//!    while `verified_transition` promotes directly to `PredicateVerified`.
//! 4. `browser_use(action="batch")` per-step dedup & partial-failure retry anti-double-execution.
//! 5. `ProjectScoped` mid-turn `ProjectContextBridge` delta propagation + fenced Swarm claim-before-run.
//! 6. Zero-clone borrowed CUA persistence, unchanged-state write skip, and bounded `dedup_status`.

use crate::core::engine::AgentEngine;
use crate::domain::cua_session_bridge::CuaScopeLedger;
use crate::domain::interfaces::{
    BridgeDispatchCallback, IBrowserBridge, ICuaSessionPersistence, IDesktopBridge,
};
use crate::domain::swarm::{SwarmAssignment, SwarmItemReport};
use crate::domain::types::bot_types::BotProfile;
use crate::domain::types::context_bridge_types::{BridgeWorkStatus, WorkClaimDisposition};
use crate::domain::types::overlay_types::{DesktopBridgeRequest, DesktopBridgeResponse};
use crate::domain::types::runtime::{
    AgentConfig, CancellationToken, EngineTickOutcome, ExecutionAuthorityLevel, ExecutionPosture,
};
use crate::infrastructure::scripted_provider::ScriptedProvider;
use crate::plumbing::cua_focus_trap::{FocusTrapKind, FocusTrapState};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct ScriptedBrowser {
    calls: AtomicUsize,
    responses: Vec<Result<Value, String>>,
}

impl IBrowserBridge for ScriptedBrowser {
    fn is_connected(&self) -> bool { true }
    fn backend_name(&self) -> &'static str { "scripted_pass3_browser" }
    fn probe_status(&self) -> Value { json!({ "connected": true }) }
    fn execute_browser(&self, _args: &Value, _cancel: Option<&CancellationToken>) -> Result<Value, String> {
        let i = self.calls.fetch_add(1, Ordering::SeqCst);
        self.responses.get(i).cloned().unwrap_or_else(|| Ok(json!({ "ok": true })))
    }
}

struct ScriptedDesktop {
    calls: AtomicUsize,
    responses: Vec<Result<DesktopBridgeResponse, String>>,
}

impl IDesktopBridge for ScriptedDesktop {
    fn attach_host_callback(&self, _callback: BridgeDispatchCallback) {}
    fn detach_host(&self, _reason: &str) {}
    fn is_connected(&self) -> bool { true }
    fn pending_count(&self) -> usize { 0 }
    fn execute_native(
        &self,
        req: DesktopBridgeRequest,
        _cancel: Option<&CancellationToken>,
    ) -> Result<DesktopBridgeResponse, String> {
        let i = self.calls.fetch_add(1, Ordering::SeqCst);
        self.responses.get(i).cloned().unwrap_or_else(|| {
            Ok(DesktopBridgeResponse {
                request_id: req.request_id,
                ok: true,
                payload: json!({ "ok": true, "effect": "confirmed" }),
                error: None,
                duration_ms: 4,
                observed_app: Some("Heav3nsCode".into()),
                observed_window: Some("Main".into()),
            })
        })
    }
    fn resolve_response(&self, _response: DesktopBridgeResponse) -> bool { false }
    fn cancel_all_pending(&self, _reason: &str) {}
}

struct CountingBorrowedPersistence {
    encoded_writes: AtomicUsize,
    cloned_writes: AtomicUsize,
}

impl ICuaSessionPersistence for CountingBorrowedPersistence {
    fn load_scopes(&self) -> BTreeMap<String, CuaScopeLedger> {
        BTreeMap::new()
    }
    fn save_scopes(&self, _scopes: &BTreeMap<String, CuaScopeLedger>) -> Result<(), String> {
        self.cloned_writes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn encode_scopes_borrowed(
        &self,
        scopes: &BTreeMap<String, CuaScopeLedger>,
    ) -> Result<Option<Vec<u8>>, String> {
        serde_json::to_vec(scopes).map(Some).map_err(|e| e.to_string())
    }
    fn save_encoded_scopes_versioned(&self, _version: u64, _encoded: &[u8]) -> Result<bool, String> {
        self.encoded_writes.fetch_add(1, Ordering::SeqCst);
        Ok(true)
    }
}

fn make_bot(parent: &AgentEngine, id: &str) -> BotProfile {
    let mut base = parent.bot_roster().get_bot("ceo-parent").expect("ceo-parent seed");
    base.id = id.to_string();
    base.name = id.to_string();
    base.mission_id = None;
    base
}

#[tokio::test]
async fn cross_tool_computer_use_spatial_and_orchestrate_signature_parity_blocks_triple_click() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_pass3_cross_tool_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let parent = AgentEngine::new(&ws, AgentConfig::default(), ScriptedProvider::new(vec![]));
    let bot_a = parent.fork_for_bot(&make_bot(&parent, "bot-a"), ws.clone());
    let bot_b = parent.fork_for_bot(&make_bot(&parent, "bot-b"), ws.clone());
    let bot_c = parent.fork_for_bot(&make_bot(&parent, "bot-c"), ws.clone());
    for b in [&bot_a, &bot_b, &bot_c] {
        b.tools.set_context_scope_key("project:cross-tool");
    }

    // Grab an actual element ID from VirtualDisplayState so all 3 tools resolve the exact target.
    let target_el_id = {
        let disp = lock_unpoison(&bot_a.tools.display_state);
        disp.windows[0].elements[0].id.clone()
    };

    // 1. Bot A clicks via `computer_use(action="click", element_id=...)`
    let mut cu_click = Map::new();
    cu_click.insert("action".into(), json!("click"));
    cu_click.insert("element_id".into(), json!(target_el_id));
    let (r1, _) = bot_a.tools.dispatch_computer_use_tool(&cu_click, None).await.unwrap();
    assert_eq!(r1.get("deduplicated"), None);
    assert!(r1.get("settlementClaimId").is_some());

    // 2. Bot B attempts the same click via `spatial_interact(action="execute_plan", target_action="click")`
    let mut sp_plan = Map::new();
    sp_plan.insert("action".into(), json!("execute_plan"));
    sp_plan.insert("target_action".into(), json!("click"));
    sp_plan.insert("target_id".into(), json!(target_el_id));
    let (r2, _) = bot_b.tools.dispatch_spatial_tool(&sp_plan).unwrap();
    assert_eq!(
        r2["deduplicated"], true,
        "spatial_interact(execute_plan) must deduplicate identically against computer_use(click): {r2}"
    );

    // 3. Bot C attempts a third click via `computer_use(action="orchestrate", target_action="click")`
    let mut orch_click = Map::new();
    orch_click.insert("action".into(), json!("orchestrate"));
    orch_click.insert("target_action".into(), json!("click"));
    orch_click.insert("element_id".into(), json!(target_el_id));
    let (r3, _) = bot_c.tools.dispatch_computer_use_tool(&orch_click, None).await.unwrap();
    assert_eq!(
        r3["deduplicated"], true,
        "computer_use(orchestrate) must deduplicate identically against computer_use(click): {r3}"
    );

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn spatial_focus_trap_blocks_outside_click_and_reconcile_syncs_cua_session_bridge() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_pass3_spatial_trap_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let parent = AgentEngine::new(&ws, AgentConfig::default(), ScriptedProvider::new(vec![]));
    let bot = parent.fork_for_bot(&make_bot(&parent, "spatial-bot"), ws.clone());
    bot.tools.set_context_scope_key("project:trap-test");

    lock_unpoison(&bot.tools.cua_snapshot_ledger).record_active_focus_trap(
        "project:trap-test",
        Some(FocusTrapState::active_guard(
            FocusTrapKind::AriaModal,
            "Confirm Delete",
            Some([300.0, 200.0, 400.0, 240.0]),
            3,
            0,
        )),
    );

    // Click at (20, 20) lies strictly outside modal [300..700, 200..440] -> MUST block!
    let mut outside = Map::new();
    outside.insert("action".into(), json!("execute_plan"));
    outside.insert("target_action".into(), json!("click"));
    outside.insert("x".into(), json!(20.0));
    outside.insert("y".into(), json!(20.0));
    let (blocked, _) = bot.tools.dispatch_spatial_tool(&outside).unwrap();
    assert_eq!(blocked["effect"], "focus_trap_blocked");
    assert_eq!(blocked["blockedAttempts"], 1);

    // `spatial_interact(action="reconcile")` must reconcile BOTH spatial engine AND CuaSessionBridge!
    let mut rec_args = Map::new();
    rec_args.insert("action".into(), json!("reconcile"));
    rec_args.insert("interactiveElements".into(), json!([]));
    let (rec_out, _) = bot.tools.dispatch_spatial_tool(&rec_args).unwrap();
    assert_eq!(rec_out["bridgeReconciliation"]["chainValid"], true);
    assert_eq!(rec_out["bridgeReconciliation"]["scopeKey"], "project:trap-test");

    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn native_noop_and_browser_precondition_blocked_settle_aborted_allowing_safe_retry() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_pass3_epistemic_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let desk = Arc::new(ScriptedDesktop {
        calls: AtomicUsize::new(0),
        responses: vec![
            // Call 0: native verified_no_op -> MUST settle as Aborted so retry is allowed!
            Ok(DesktopBridgeResponse {
                request_id: "r0".into(),
                ok: true,
                payload: json!({
                    "ok": true,
                    "transitionVerdict": { "stateChanged": false, "verificationStatus": "verified_no_op", "signals": [], "reason": "no_ui_delta" }
                }),
                error: None,
                duration_ms: 5,
                observed_app: Some("Safari".into()),
                observed_window: Some("Form".into()),
            }),
            // Call 1: retry succeeds with verified_transition -> promotes directly to PredicateVerified!
            Ok(DesktopBridgeResponse {
                request_id: "r1".into(),
                ok: true,
                payload: json!({
                    "ok": true,
                    "transitionVerdict": { "stateChanged": true, "verificationStatus": "verified_transition", "signals": ["value_changed"], "reason": "saved" }
                }),
                error: None,
                duration_ms: 5,
                observed_app: Some("Safari".into()),
                observed_window: Some("Form".into()),
            }),
        ],
    });
    let brow = Arc::new(ScriptedBrowser {
        calls: AtomicUsize::new(0),
        responses: vec![
            // Call 0: precondition_blocked -> MUST settle as Aborted (NOT DeltaObserved!) so agent can retry!
            Ok(json!({
                "ok": true,
                "transitionVerdict": { "stateChanged": false, "verificationStatus": "precondition_blocked", "signals": [], "reason": "checkbox_unchecked" }
            })),
            // Call 1: retry after fixing precondition -> PredicateVerified!
            Ok(json!({
                "ok": true,
                "transitionVerdict": { "stateChanged": true, "verificationStatus": "verified_transition", "signals": ["navigation_committed"], "reason": "submitted" }
            })),
        ],
    });

    let parent = AgentEngine::new(&ws, AgentConfig::default(), ScriptedProvider::new(vec![]));
    parent.set_desktop_bridge(Some(desk.clone()));
    parent.set_browser_bridge(Some(brow.clone()));
    let bot = parent.fork_for_bot(&make_bot(&parent, "epistemic-bot"), ws.clone());
    bot.tools.set_context_scope_key("project:epistemic");

    let mut cu = Map::new();
    cu.insert("action".into(), json!("click"));
    cu.insert("x".into(), json!(120.0));
    cu.insert("y".into(), json!(220.0));
    let (n1, _) = bot.tools.dispatch_computer_use_tool(&cu, None).await.unwrap();
    assert_eq!(n1["cuaSettlement"]["finality"], "aborted");
    let (n2, _) = bot.tools.dispatch_computer_use_tool(&cu, None).await.unwrap();
    assert_eq!(n2["cuaSettlement"]["finality"], "predicate_verified");
    assert_eq!(desk.calls.load(Ordering::SeqCst), 2);
    // 3rd identical click now deduplicates cleanly!
    let (n3, _) = bot.tools.dispatch_computer_use_tool(&cu, None).await.unwrap();
    assert_eq!(n3["deduplicated"], true);
    assert_eq!(desk.calls.load(Ordering::SeqCst), 2);

    let mut br = Map::new();
    br.insert("action".into(), json!("click"));
    br.insert("label".into(), json!("Submit"));
    br.insert("domain".into(), json!("https://example.test/checkout"));
    let (b1, _) = bot.tools.dispatch_browser_use_unified(&br, &ws, None).await.unwrap();
    assert_eq!(b1["cuaSettlement"]["finality"], "aborted", "precondition_blocked must not block retry");
    let (b2, _) = bot.tools.dispatch_browser_use_unified(&br, &ws, None).await.unwrap();
    assert_eq!(b2["cuaSettlement"]["finality"], "predicate_verified");
    assert_eq!(brow.calls.load(Ordering::SeqCst), 2);

    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn browser_batch_per_step_dedup_and_partial_failure_retry_never_double_executes() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_pass3_batch_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let brow = Arc::new(ScriptedBrowser {
        calls: AtomicUsize::new(0),
        responses: vec![
            // Call 0: single click("Save") succeeds
            Ok(json!({ "ok": true, "transitionVerdict": { "stateChanged": true, "verificationStatus": "verified_transition", "signals": ["checked_toggled"], "reason": "saved" } })),
            // Call 1: step 1 of batch ("Publish") fails transiently
            Err("transient_cdp_err: element momentarily detached".into()),
            // Call 2: retry of batch skips step 0 ("Save", already settled!) and succeeds on step 1 ("Publish")!
            Ok(json!({ "ok": true, "transitionVerdict": { "stateChanged": true, "verificationStatus": "verified_transition", "signals": ["checked_toggled"], "reason": "published" } })),
        ],
    });

    let parent = AgentEngine::new(&ws, AgentConfig::default(), ScriptedProvider::new(vec![]));
    parent.set_browser_bridge(Some(brow.clone()));
    let bot_a = parent.fork_for_bot(&make_bot(&parent, "bot-a"), ws.clone());
    let bot_b = parent.fork_for_bot(&make_bot(&parent, "bot-b"), ws.clone());
    bot_a.tools.set_context_scope_key("project:batch-dedup");
    bot_b.tools.set_context_scope_key("project:batch-dedup");

    // Step 0 already executed as an individual click by Bot A
    let mut single = Map::new();
    single.insert("action".into(), json!("click"));
    single.insert("label".into(), json!("Save"));
    single.insert("domain".into(), json!("https://studio.test/item"));
    let (s1, _) = bot_a.tools.dispatch_browser_use_unified(&single, &ws, None).await.unwrap();
    assert_eq!(s1["cuaSettlement"]["finality"], "predicate_verified");
    assert_eq!(brow.calls.load(Ordering::SeqCst), 1);

    // Bot B sends a 2-step batch [click("Save"), click("Publish")]:
    // Step 0 MUST short-circuit via CuaSessionBridge (0 duplicate bridge calls); step 1 fails transiently.
    let mut batch = Map::new();
    batch.insert("action".into(), json!("batch"));
    batch.insert(
        "steps".into(),
        json!([
            { "action": "click", "label": "Save", "domain": "https://studio.test/item" },
            { "action": "click", "label": "Publish", "domain": "https://studio.test/item" }
        ]),
    );
    let (b1, _) = bot_b.tools.dispatch_browser_use_unified(&batch, &ws, None).await.unwrap();
    assert_eq!(b1["ok"], false);
    assert_eq!(b1["deduplicatedSteps"], 1);
    assert_eq!(b1["results"][0]["deduplicated"], true);
    assert_eq!(brow.calls.load(Ordering::SeqCst), 2, "step 0 must NOT re-hit browser bridge");

    // Retrying the exact batch skips step 0 again and completes step 1!
    let (b2, _) = bot_b.tools.dispatch_browser_use_unified(&batch, &ws, None).await.unwrap();
    assert_eq!(b2["ok"], true);
    assert_eq!(b2["deduplicatedSteps"], 1);
    assert_eq!(b2["completedSteps"], 2);
    assert_eq!(brow.calls.load(Ordering::SeqCst), 3);

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn project_mid_turn_bridge_delta_and_fenced_swarm_claims_prevent_double_work() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_pass3_bridge_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let parent = AgentEngine::new(&ws, AgentConfig::default(), ScriptedProvider::new(vec![]));
    let mut prof = make_bot(&parent, "project-alpha-lead");
    prof.default_posture = ExecutionPosture::AcceptEdits;
    let lead = parent.fork_for_bot(&prof, ws.clone());

    // Simulate Sibling B completing work mid-turn while Lead is between LLM rounds
    let _ = parent.project_bridge().complete_work_verified(
        "alpha",
        "wrk-sibling-1",
        "sibling-bot",
        None,
        Some("turn-sib-1"),
        None,
        "Built auth middleware",
        vec!["src/auth.rs".into()],
        BTreeMap::new(),
    );

    let cfg = lead.config_snapshot();
    let (_, msgs1, _, _, _) = lead.compose_round_prompt_and_prefix(
        &cfg,
        ExecutionAuthorityLevel::Autonomous,
        ExecutionPosture::AcceptEdits,
    );
    assert!(
        msgs1.iter().any(|m| m.content.contains("[PROJECT CONTEXT BRIDGE:") && m.content.contains("src/auth.rs")),
        "mid-turn round must receive newly settled sibling project bridge delta"
    );
    // Warm next round with NO new bridge epoch must NOT re-emit duplicate bridge delta!
    let (_, msgs2, _, _, _) = lead.compose_round_prompt_and_prefix(
        &cfg,
        ExecutionAuthorityLevel::Autonomous,
        ExecutionPosture::AcceptEdits,
    );
    assert!(
        !msgs2.iter().any(|m| m.content.contains("[PROJECT CONTEXT BRIDGE:")),
        "warm round with unchanged bridge epoch must emit 0 redundant bridge deltas"
    );

    // Swarm claim-before-run fencing: claiming an assignment MUST block concurrent bot claim as AlreadyInProgress!
    let assign = SwarmAssignment {
        id: "spec-1".into(),
        role: "backend".into(),
        objective: "Implement billing webhook".into(),
        assigned_files: vec!["src/billing.rs".into()],
        depends_on: Vec::new(),
    };
    let mut sigs = BTreeSet::new();
    let mut files = BTreeSet::new();
    let fenced = lead
        .claim_swarm_assignment_or_dedup(&assign, &mut sigs, &mut files)
        .expect("fresh swarm claim must succeed")
        .expect("ProjectScoped swarm claim must hold bridge fence");

    let concurrent = parent.project_bridge().claim_or_dedup_work(
        "alpha",
        "other-kanban-bot",
        "Implement billing webhook",
        vec!["src/billing.rs".into()],
    ).unwrap();
    assert!(
        matches!(concurrent, WorkClaimDisposition::AlreadyInProgress(_)),
        "concurrent Kanban bot must see active InProgress swarm fence: {concurrent:?}"
    );

    // Failed swarm specialist MUST release aborted claim cleanly so a follow-up retry can claim it!
    let fail_rep = SwarmItemReport {
        id: assign.id.clone(),
        role: assign.role.clone(),
        outcome: EngineTickOutcome::Failed,
        response: "provider error".into(),
        duration_ms: 10,
    };
    lead.settle_swarm_specialist_to_project_bridge(&assign, &fail_rep, Some(fenced), None, BTreeMap::new());
    let snap = parent.project_bridge().snapshot_for_project("alpha");
    assert!(
        snap.work_records.iter().any(|r| r.title == "Implement billing webhook" && r.status == BridgeWorkStatus::Superseded),
        "failed swarm claim must release cleanly to Superseded"
    );

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn cua_borrowed_persistence_skips_unchanged_and_bounds_dedup_status() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_pass3_persist_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let parent = AgentEngine::new(&ws, AgentConfig::default(), ScriptedProvider::new(vec![]));
    let store = Arc::new(CountingBorrowedPersistence {
        encoded_writes: AtomicUsize::new(0),
        cloned_writes: AtomicUsize::new(0),
    });
    parent.tools.attach_cua_session_persistence(store.clone());
    parent.tools.set_context_scope_key("project:persist-bound");

    // Record 30 facts via bridge & persist once, then call persist again without mutation
    {
        let mut br = lock_unpoison(&parent.tools.cua_session_bridge);
        for i in 0..30usize {
            let _ = br.record_fact(
                "project:persist-bound",
                &format!("field:{i}"),
                &format!("value-{i}"),
                "bot-a",
                "Chrome",
                i as u64 + 1,
                crate::domain::types::cua_settlement_types::CuaKnowledgeStatus::Active,
                now_ms() + i as u64,
            );
        }
    }
    parent.tools.persist_cua_session_bridge();
    parent.tools.persist_cua_session_bridge(); // Unchanged fingerprint -> MUST skip!

    assert_eq!(store.cloned_writes.load(Ordering::SeqCst), 0, "must use zero-clone borrowed encoding");
    assert_eq!(store.encoded_writes.load(Ordering::SeqCst), 1, "unchanged second persist must skip I/O");

    // Default `dedup_status` bounds facts to <= 24 while exposing `totalFacts == 30`
    let mut ds_args = Map::new();
    ds_args.insert("action".into(), json!("dedup_status"));
    let ds = parent.tools.dispatch_cua_unified_action("dedup_status", &ds_args).unwrap().unwrap();
    assert_eq!(ds["totalFacts"], 30);
    assert_eq!(ds["facts"].as_array().unwrap().len(), 24);

    // Explicit `include_all: true` returns all 30
    ds_args.insert("include_all".into(), json!(true));
    let ds_all = parent.tools.dispatch_cua_unified_action("dedup_status", &ds_args).unwrap().unwrap();
    assert_eq!(ds_all["facts"].as_array().unwrap().len(), 30);

    let _ = std::fs::remove_dir_all(&ws);
}
