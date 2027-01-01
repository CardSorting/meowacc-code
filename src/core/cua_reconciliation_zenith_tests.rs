// [LAYER: CORE]
//! Complete 15-Scenario Adversarial Acceptance Suite for the Executive CUA Orchestrator Commission:
//! Single-Writer Ownership, Zero-Bypass Enforcement, Atomic Handoffs, Fencing Epochs, Ambiguous
//! Timeout Anti-Replay, Proof-Gated Idempotent Finality, Knowledge Reconciliation & Scope Isolation.

use crate::core::engine::AgentEngine;
use crate::domain::cua_session_bridge::CuaSessionBridge;
use crate::domain::cua_session_lease::CuaOwnershipVerdict;
use crate::domain::cua_snapshot_ledger::{CuaCaptureRecord, CuaSnapshotLedger, MAX_SNAPSHOT_LANES};
use crate::domain::interfaces::{IBotJobDispatcher, IBrowserBridge};
use crate::domain::types::bot_types::BotProfile;
use crate::domain::types::cua_settlement_types::{CuaActionFinality, CuaClaimDisposition, CuaKnowledgeStatus};
use crate::domain::types::runtime::{AgentConfig, CancellationToken};
use crate::infrastructure::scripted_provider::ScriptedProvider;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct ScriptedBrowserBridge {
    calls: AtomicUsize,
    responses: Vec<Result<Value, String>>,
}

impl IBrowserBridge for ScriptedBrowserBridge {
    fn is_connected(&self) -> bool { true }
    fn backend_name(&self) -> &'static str { "scripted_browser_e2e" }
    fn probe_status(&self) -> Value { json!({ "connected": true }) }
    fn execute_browser(&self, _args: &Value, _cancel: Option<&CancellationToken>) -> Result<Value, String> {
        let i = self.calls.fetch_add(1, Ordering::SeqCst);
        self.responses.get(i).cloned().unwrap_or_else(|| Ok(json!({ "ok": true })))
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
async fn unified_browser_dedup_ambiguous_anti_replay_and_proof_gated_finality() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_cua_reconcile_e2e_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let bridge = Arc::new(ScriptedBrowserBridge {
        calls: AtomicUsize::new(0),
        responses: vec![
            // 0: verified_transition -> PredicateVerified (blocks duplicate!)
            Ok(json!({ "ok": true, "transitionVerdict": { "stateChanged": true, "outcomeClass": "useful", "verificationStatus": "verified_transition", "signals": ["checked_toggled"], "reason": "toggled" } })),
            // 1: timeout on Page 2 -> UnknownAmbiguous (MUST block blind replay!)
            Err("SUBPROCESS_TIMEOUT: Chrome renderer timed out after click".into()),
            // 2: verified_no_op on Page 3 -> Aborted (allows legitimate retry!)
            Ok(json!({ "ok": true, "transitionVerdict": { "stateChanged": false, "outcomeClass": "wasteful", "verificationStatus": "verified_no_op", "signals": [], "reason": "no change" } })),
            // 3: retry on Page 3 -> verified_transition
            Ok(json!({ "ok": true, "transitionVerdict": { "stateChanged": true, "outcomeClass": "useful", "verificationStatus": "verified_transition", "signals": ["url_changed"], "reason": "saved" } })),
            // 4: isolated DirectPrivate scope click -> allowed!
            Ok(json!({ "ok": true, "transitionVerdict": { "stateChanged": true, "outcomeClass": "useful", "verificationStatus": "verified_transition", "signals": ["checked_toggled"], "reason": "direct ok" } })),
        ],
    });

    let parent = AgentEngine::new(&ws, AgentConfig::default(), ScriptedProvider::new(vec![]));
    parent.set_browser_bridge(Some(bridge.clone()));
    let bot_a = parent.fork_for_bot(&make_bot(&parent, "bot-a"), ws.clone());
    let bot_b = parent.fork_for_bot(&make_bot(&parent, "bot-b"), ws.clone());
    let direct = parent.fork_for_bot(&make_bot(&parent, "direct-bot"), ws.clone());
    bot_a.tools.set_context_scope_key("project:zenith");
    bot_b.tools.set_context_scope_key("project:zenith");
    direct.tools.set_context_scope_key("direct:t-private");

    // Scenario 11: Finalize with ZERO verified proof MUST refuse to seal!
    let unverified_fin = bot_a.finalize_cua_session("Claiming done without proof");
    assert!(!unverified_fin.finality_verified);
    assert!(unverified_fin.finality_seal_hash.is_none(), "cannot seal finality with zero verified claims");

    // Scenario 4: Bot A executes verified click; Bot B gets DEDUP_CUA_BRIDGE_HIT (zero duplicate work)
    let mut click_p1 = Map::new();
    click_p1.insert("action".into(), json!("click"));
    click_p1.insert("label".into(), json!("Save"));
    click_p1.insert("domain".into(), json!("https://play.google.com/page-1"));
    let (r1, _) = bot_a.tools.dispatch_browser_use_unified(&click_p1, &ws, None).await.unwrap();
    assert_eq!(r1["cuaSettlement"]["finality"], "predicate_verified");
    let (r2, _) = bot_b.tools.dispatch_browser_use_unified(&click_p1, &ws, None).await.unwrap();
    assert_eq!(r2["deduplicated"], true);
    assert_eq!(bridge.calls.load(Ordering::SeqCst), 1);

    // Scenario 5: Post-dispatch timeout -> UnknownAmbiguous -> blocks blind replay until inspected!
    let mut click_p2 = Map::new();
    click_p2.insert("action".into(), json!("click"));
    click_p2.insert("label".into(), json!("Submit"));
    click_p2.insert("domain".into(), json!("https://play.google.com/page-2"));
    assert!(bot_a.tools.dispatch_browser_use_unified(&click_p2, &ws, None).await.is_err());
    let (blind_replay, _) = bot_a.tools.dispatch_browser_use_unified(&click_p2, &ws, None).await.unwrap();
    assert_eq!(blind_replay["code"], "CUA_AMBIGUOUS_RECONCILIATION_REQUIRED");
    assert_eq!(bridge.calls.load(Ordering::SeqCst), 2, "blind replay after timeout MUST be blocked");

    // Finalize MUST refuse while unresolved UnknownAmbiguous claim exists!
    let blocked_fin = bot_a.finalize_cua_session("Trying to finalize with ambiguous claim");
    assert_eq!(blocked_fin.unresolved_ambiguous_count, 1);
    assert!(!blocked_fin.finality_verified);
    assert!(blocked_fin.finality_seal_hash.is_none());

    // Explicitly inspect & reconcile ambiguous claim -> unblocks finality!
    let mut res_args = Map::new();
    res_args.insert("action".into(), json!("resolve_ambiguous"));
    res_args.insert("observed_succeeded".into(), json!(true));
    res_args.insert("evidence".into(), json!("Inspected page-2 and confirmed submission banner"));
    let (res_out, _) = bot_a.tools.dispatch_browser_use_unified(&res_args, &ws, None).await.unwrap();
    assert_eq!(res_out["resolvedCount"], 1);

    // Scenario 15: Verified no-op (Aborted) allows safe retry; retry succeeds!
    let mut click_p3 = Map::new();
    click_p3.insert("action".into(), json!("click"));
    click_p3.insert("label".into(), json!("Next"));
    click_p3.insert("domain".into(), json!("https://play.google.com/page-3"));
    let (r3, _) = bot_a.tools.dispatch_browser_use_unified(&click_p3, &ws, None).await.unwrap();
    assert_eq!(r3["cuaSettlement"]["finality"], "aborted");
    let (r4, _) = bot_a.tools.dispatch_browser_use_unified(&click_p3, &ws, None).await.unwrap();
    assert_eq!(r4["cuaSettlement"]["finality"], "predicate_verified");

    // Scenario 9: Isolated DirectPrivate scope operates independently without bleed
    let (r5, _) = direct.tools.dispatch_browser_use_unified(&click_p1, &ws, None).await.unwrap();
    assert_eq!(r5.get("deduplicated"), None);

    // Scenario 10 & Job-Reset Hygiene: repeated delta call returns None when unchanged; job reset resets cursor to 0
    let (ep1, _) = lock_unpoison(&bot_a.tools.cua_session_bridge)
        .format_context_delta("project:zenith", "bot-a", 0, 900)
        .expect("first delta");
    assert!(lock_unpoison(&bot_a.tools.cua_session_bridge)
        .format_context_delta("project:zenith", "bot-a", ep1, 900)
        .is_none(), "unchanged epoch must NOT re-inject duplicate context");
    bot_a.last_cua_bridge_epoch.store(ep1, Ordering::Relaxed);
    bot_a.reset_ephemeral_job_session();
    assert_eq!(bot_a.last_cua_bridge_epoch.load(Ordering::Relaxed), 0);

    // Proof-gated & strictly idempotent finality sealing!
    let fin1 = bot_a.finalize_cua_session("All verified Play Console actions settled");
    assert!(fin1.chain_valid && fin1.finality_verified && fin1.finality_seal_hash.is_some());
    assert!(!fin1.finality_idempotent);
    let fin2 = bot_a.finalize_cua_session("All verified Play Console actions settled");
    assert_eq!(fin2.finality_seal_hash, fin1.finality_seal_hash);
    assert_eq!(fin2.epoch, fin1.epoch);
    assert!(fin2.finality_idempotent);

    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn single_writer_lease_handoff_revocation_termination_and_role_bypass_guards() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_cua_lease_e2e_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let parent = AgentEngine::new(&ws, AgentConfig::default(), ScriptedProvider::new(vec![]));
    let owner = parent.fork_for_bot(&make_bot(&parent, "gen3-executor"), ws.clone());
    let intruder = parent.fork_for_bot(&make_bot(&parent, "deputy-gemini"), ws.clone());
    let observer = parent.fork_for_bot(&make_bot(&parent, "planner-observer"), ws.clone());
    owner.tools.set_context_scope_key("project:alpha");
    intruder.tools.set_context_scope_key("project:alpha");
    observer.tools.set_context_scope_key("project:alpha");
    observer.tools.read_only_cua_observer.store(true, Ordering::Release);

    // Scenario 1: Simultaneous lease acquisition -> exactly ONE receives mutation authority!
    let mut acq = Map::new();
    acq.insert("action".into(), json!("lease_acquire"));
    acq.insert("task_id".into(), json!("task-1"));
    acq.insert("ttl_ms".into(), json!(30_000));
    let (l1, _) = owner.tools.dispatch_browser_use_unified(&acq, &ws, None).await.unwrap();
    assert_eq!(l1["ok"], true);
    let tok1 = l1["lease"]["leaseToken"].as_str().unwrap().to_string();
    let ep1 = l1["lease"]["fencingEpoch"].as_u64().unwrap();

    let (l2, _) = intruder.tools.dispatch_browser_use_unified(&acq, &ws, None).await.unwrap();
    assert_eq!(l2["ok"], false);
    assert_eq!(l2["ownership"]["code"], "rejected_contested");

    // Scenario 2: Third agent bypass (unleased intruder AND read-only observer) REJECTED at execution boundary!
    let mut click = Map::new();
    click.insert("action".into(), json!("click"));
    click.insert("label".into(), json!("Deploy"));
    let (intr_res, _) = intruder.tools.dispatch_browser_use_unified(&click, &ws, None).await.unwrap();
    assert_eq!(intr_res["effect"], "ownership_rejected");
    assert_eq!(intr_res["ownership"]["code"], "rejected_contested");

    let (obs_res, _) = observer.tools.dispatch_browser_use_unified(&click, &ws, None).await.unwrap();
    assert_eq!(obs_res["effect"], "ownership_rejected");
    assert_eq!(obs_res["ownership"]["code"], "rejected_unauthorized_role");

    // Also prove physical-desktop cross-scope mutual exclusion: intruder in DIFFERENT scope cannot steal active desktop!
    intruder.tools.set_context_scope_key("project:other");
    let (cross_res, _) = intruder.tools.dispatch_browser_use_unified(&click, &ws, None).await.unwrap();
    assert_eq!(cross_res["effect"], "ownership_rejected");
    assert_eq!(cross_res["ownership"]["code"], "rejected_contested");
    intruder.tools.set_context_scope_key("project:alpha");

    // Scenario 13: Atomic zero-overlap handoff -> old owner with old token/epoch IMMEDIATELY rejected!
    let mut ho = Map::new();
    ho.insert("action".into(), json!("lease_handoff"));
    ho.insert("lease_token".into(), json!(tok1));
    ho.insert("fencing_epoch".into(), json!(ep1));
    ho.insert("to_agent".into(), json!("deputy-gemini"));
    ho.insert("to_task".into(), json!("task-2"));
    let (ho_res, _) = owner.tools.dispatch_browser_use_unified(&ho, &ws, None).await.unwrap();
    assert_eq!(ho_res["ok"], true);
    let ep2 = ho_res["lease"]["fencingEpoch"].as_u64().unwrap();
    assert!(ep2 > ep1);

    // Stale old owner attempting mutation with old token/epoch is rejected!
    let mut stale_click = click.clone();
    stale_click.insert("lease_token".into(), json!(tok1));
    stale_click.insert("fencing_epoch".into(), json!(ep1));
    let (stale_res, _) = owner.tools.dispatch_browser_use_unified(&stale_click, &ws, None).await.unwrap();
    assert_eq!(stale_res["effect"], "ownership_rejected");

    // Scenario 7 & 14: Termination invalidates all ownership; silent reacquisition forbidden!
    let mut term = Map::new();
    term.insert("action".into(), json!("terminate_session"));
    term.insert("reason".into(), json!("user_closed_tab"));
    let (t_res, _) = intruder.tools.dispatch_browser_use_unified(&term, &ws, None).await.unwrap();
    assert_eq!(t_res["terminated"], true);
    let (post_term, _) = intruder.tools.dispatch_browser_use_unified(&click, &ws, None).await.unwrap();
    assert_eq!(post_term["effect"], "ownership_rejected");
    assert_eq!(post_term["ownership"]["code"], "rejected_revoked");

    // Also prove BotJobDispatcher None-token computer:gui fence blocks unleased browser_use!
    let disp = parent.bot_dispatcher();
    let gui_lock = disp.acquire_gui_lease("gui-worker-1", 30_000).unwrap().expect("gui lock");
    assert!(disp.verify_gui_lock_token_and_epoch(&gui_lock.token, Some(disp.current_fencing_epoch())));
    assert!(!disp.verify_gui_lock_token_and_epoch(&gui_lock.token, Some(0)), "stale fencing epoch MUST fail");
    let fresh_bot = parent.fork_for_bot(&make_bot(&parent, "unleased-browser"), ws.clone());
    fresh_bot.tools.set_context_scope_key("project:beta");
    let (blocked_gui, _) = fresh_bot.tools.dispatch_browser_use_unified(&click, &ws, None).await.unwrap();
    assert_eq!(blocked_gui["effect"], "ownership_rejected");

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn lease_expiration_late_settlement_knowledge_reconciliation_and_durable_restart() {
    let mut bridge = CuaSessionBridge::new();
    let scope = "project:pinnacle";

    // Scenario 3: Lease expiration rejects stale owner continuing after TTL!
    let lease = bridge.acquire_session_lease(scope, "bot-a", "t1", 5_000, false, 10_000).unwrap();
    assert!(bridge.validate_mutation_ownership(scope, "bot-a", Some(&lease.lease_token), Some(lease.fencing_epoch), 12_000).is_ok());
    let exp_err = bridge
        .validate_mutation_ownership(scope, "bot-a", Some(&lease.lease_token), Some(lease.fencing_epoch), 20_000)
        .unwrap_err();
    assert!(matches!(exp_err, CuaOwnershipVerdict::RejectedExpired { .. }));

    // Scenario 12: Late response after Finalized settlement MUST NOT overwrite historical outcome!
    let claim = match bridge.claim_or_dedup_action(scope, "bot-a", "click", "Chrome", "w1", "el:save", None, 1, false, 20_000) {
        CuaClaimDisposition::Claimed(c) => c,
        other => panic!("expected Claimed, got {other:?}"),
    };
    let _ = bridge.settle_action(scope, &claim.claim_id, claim.fencing_epoch, CuaActionFinality::PredicateVerified, 1, 2, "verified", 20_050).unwrap();
    let fin = bridge.reconcile_or_finalize_scope(scope, Some("Chrome"), Some(2), true, Some("sealed"), 20_100);
    assert!(fin.finality_verified && fin.finality_seal_hash.is_some());
    let late_err = bridge.settle_action(scope, &claim.claim_id, claim.fencing_epoch, CuaActionFinality::Aborted, 0, 2, "late timeout", 25_000).unwrap_err();
    assert!(late_err.contains("CUA_CLAIM_ALREADY_IMMUTABLE"), "got: {late_err}");

    // Knowledge reconciliation: stale revision rejected, human override protected!
    assert_eq!(bridge.record_fact(scope, "page:status", "Published v2", "bot-a", "Chrome", 7, CuaKnowledgeStatus::Active, 30_000), Some(1));
    assert_eq!(bridge.record_fact(scope, "page:status", "Stale v1", "bot-old", "Chrome", 3, CuaKnowledgeStatus::Active, 30_010), None);
    assert_eq!(bridge.record_fact(scope, "page:status", "Human v2.1", "user", "Chrome", 7, CuaKnowledgeStatus::UserOverridden, 30_020), Some(2));
    assert_eq!(bridge.record_fact(scope, "page:status", "Bot overwrite", "bot-b", "Chrome", 7, CuaKnowledgeStatus::Active, 30_030), None);
    assert_eq!(bridge.record_fact(scope, "page:status", "Post-human v3", "bot-b", "Chrome", 9, CuaKnowledgeStatus::Active, 30_040), Some(3));
    let snap = bridge.snapshot_scope(scope);
    assert_eq!(snap.stale_writes_rejected, 2);
    assert_eq!(snap.conflicts_reconciled, 2);

    // Scenario 8: Durable JSONB roundtrip across orchestrator restart preserves leases, claims & chain!
    let ws = std::env::temp_dir().join(format!("heav3ns_cua_restart_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let store = crate::infrastructure::cua_session_store::FileCuaSessionPersistence::open_for_workspace(&ws, None);
    use crate::domain::interfaces::ICuaSessionPersistence;
    store.save_scopes_versioned(1, &bridge.export_scopes()).unwrap();
    let reloaded = CuaSessionBridge::from_scopes(store.load_scopes());
    assert!(reloaded.verify_chain(scope));
    assert_eq!(reloaded.snapshot_scope(scope).finality_seal_hash, snap.finality_seal_hash);

    // Scenario 6 & 9: Snapshot ledger pid>0 revision, cross-scope capture isolation & bounded lanes!
    let mut ledger = CuaSnapshotLedger::new();
    assert_eq!(ledger.record_surface_digest(4242, "win-1", "h1"), 1);
    assert_eq!(ledger.current_revision_any_pid("win-1"), Some(1));
    let cap = ledger.record_capture(CuaCaptureRecord {
        capture_id: String::new(), scope_key: "project:alpha".into(), pid: Some(4242),
        window_id: Some("win-1".into()), png_bytes: vec![1, 2, 3, 4],
        encoded_width: 100, encoded_height: 100, native_width: 100.0, native_height: 100.0,
        origin_x: 0.0, origin_y: 0.0,
    });
    assert!(ledger.get_capture_for_scope(&cap.capture_id, "project:alpha").is_some());
    assert!(ledger.get_capture_for_scope(&cap.capture_id, "project:beta").is_none());
    for i in 0..(MAX_SNAPSHOT_LANES + 16) {
        ledger.record_snapshot(&format!("direct:s-{i}"), 0, "w1", vec![], false);
    }
    let purged = ledger.purge_orphaned_scopes(&BTreeSet::new(), &BTreeSet::new());
    assert!(purged > 0 && purged <= MAX_SNAPSHOT_LANES);
    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn runtime_observer_profile_and_plan_posture_block_cua_mutations_automatically() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_cua_observer_auto_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let parent = AgentEngine::new(&ws, AgentConfig::default(), ScriptedProvider::new(vec![]));

    // 1. Bot with profile_id="observer" automatically gets read_only_cua_observer = true!
    let mut obs_profile = make_bot(&parent, "watch-bot");
    obs_profile.profile_id = "observer".into();
    let obs_bot = parent.fork_for_bot(&obs_profile, ws.clone());
    assert!(obs_bot.tools.read_only_cua_observer.load(Ordering::Acquire));

    let mut click = Map::new();
    click.insert("action".into(), json!("click"));
    click.insert("label".into(), json!("Submit"));
    let (res, _) = obs_bot.tools.dispatch_browser_use_unified(&click, &ws, None).await.unwrap();
    assert_eq!(res["effect"], "ownership_rejected");
    assert_eq!(res["ownership"]["code"], "rejected_unauthorized_role");

    // 2. Normal bot switched to ExecutionPosture::Plan is ALSO blocked from mutating live CUA!
    let plan_bot = parent.fork_for_bot(&make_bot(&parent, "planner-bot"), ws.clone());
    plan_bot.tools.configure_turn_security(Some(crate::domain::types::runtime::ExecutionPosture::Plan), None, None);
    let (plan_res, _) = plan_bot.tools.dispatch_browser_use_unified(&click, &ws, None).await.unwrap();
    assert_eq!(plan_res["effect"], "ownership_rejected");
    assert_eq!(plan_res["ownership"]["reason"], "execution_posture_plan_read_only");

    // 3. Deterministic micro-benchmark of ownership arbitration, handoffs & dedup throughput
    let mut bench_bridge = CuaSessionBridge::new();
    let mut acq_us = Vec::with_capacity(200);
    let mut ho_us = Vec::with_capacity(200);
    let mut rej_us = Vec::with_capacity(200);
    let base_ts = now_ms();
    let mut cur_lease = bench_bridge.acquire_session_lease("project:bench", "agent-0", "t0", 60_000, false, base_ts).unwrap();
    for i in 1..=200u64 {
        let t_rej = std::time::Instant::now();
        assert!(bench_bridge.validate_mutation_ownership("project:bench", "intruder", None, None, base_ts + i).is_err());
        rej_us.push(t_rej.elapsed().as_micros() as u64);

        let next_owner = format!("agent-{i}");
        let t_ho = std::time::Instant::now();
        cur_lease = bench_bridge
            .handoff_session_lease("project:bench", &cur_lease.owner_agent_id, &cur_lease.lease_token, cur_lease.fencing_epoch, &next_owner, &format!("t{i}"), 60_000, base_ts + i)
            .unwrap();
        ho_us.push(t_ho.elapsed().as_micros() as u64);

        let t_acq = std::time::Instant::now();
        let _ = bench_bridge.renew_session_lease("project:bench", &cur_lease.owner_agent_id, &cur_lease.lease_token, cur_lease.fencing_epoch, 60_000, base_ts + i).unwrap();
        acq_us.push(t_acq.elapsed().as_micros() as u64);
    }
    let p95_rej = crate::plumbing::cua_outcome_telemetry::percentile_ms(&rej_us, 95.0);
    let p95_ho = crate::plumbing::cua_outcome_telemetry::percentile_ms(&ho_us, 95.0);
    let p95_ren = crate::plumbing::cua_outcome_telemetry::percentile_ms(&acq_us, 95.0);
    println!("CUA_ORCHESTRATION_BENCH_US p95_reject={p95_rej}us p95_handoff={p95_ho}us p95_renew={p95_ren}us");
    assert!(p95_ho < 5_000, "atomic handoff p95 must stay sub-5ms (got {p95_ho}us)");

    let _ = std::fs::remove_dir_all(&ws);
}
