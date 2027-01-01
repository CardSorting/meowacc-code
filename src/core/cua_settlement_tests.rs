// [LAYER: CORE]
//! Pass 5 Adversarial Red-Team Tests for Unified Computer-Use Orchestration:
//! - Anti-duplicate / anti-triple-work CUA Session Bridge admission across sibling bots
//! - Zero runaway context leak across DirectPrivate vs ProjectScoped scopes & persistent screenshot pruning
//! - Keyed knowledge reconciliation (`Active -> Superseded -> UserOverridden -> Stale`), human-override
//!   drift invalidation, fenced settlement, and tamper-evident SHA-256 finality seals
//! - Live `IDesktopBridge` closed-loop `ComputerUseOrchestrator` routing + compaction finality anchors.

use crate::core::engine::AgentEngine;
use crate::core::session_store::SessionStore;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::{BridgeDispatchCallback, IDesktopBridge};
use crate::domain::types::bot_types::BotProfile;
use crate::domain::types::computer_use_types::UiElement;
use crate::domain::types::cua_settlement_types::{
    verify_cua_settlement_chain_strict, CuaActionFinality, CuaClaimDisposition, CuaKnowledgeStatus,
};
use crate::domain::types::messages::SessionMessage;
use crate::domain::types::overlay_types::{DesktopBridgeRequest, DesktopBridgeResponse};
use crate::domain::types::runtime::{AgentConfig, CancellationToken};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct LiveOrchMockBridge {
    calls: AtomicUsize,
}

impl IDesktopBridge for LiveOrchMockBridge {
    fn attach_host_callback(&self, _callback: BridgeDispatchCallback) {}
    fn is_connected(&self) -> bool {
        true
    }
    fn execute_native(
        &self,
        req: DesktopBridgeRequest,
        _cancel: Option<&CancellationToken>,
    ) -> Result<DesktopBridgeResponse, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let payload = if req.action == "observe" {
            json!({
                "app": "Safari",
                "windowTitle": "Live Deploy Form",
                "elements": [
                    { "id": "btn-live", "somId": 1, "role": "button", "label": "Deploy Now", "value": "", "bounds": [120, 120, 140, 40], "focused": false, "enabled": true }
                ]
            })
        } else {
            json!({
                "ok": true,
                "action": req.action,
                "changedCount": 1,
                "app": "Safari",
                "windowTitle": "Live Deploy Form",
                "elements": [
                    { "id": "btn-live", "somId": 1, "role": "button", "label": "Deploy Now", "value": "clicked", "bounds": [120, 120, 140, 40], "focused": true, "enabled": true }
                ]
            })
        };
        Ok(DesktopBridgeResponse {
            request_id: req.request_id,
            ok: true,
            payload,
            error: None,
            duration_ms: 4,
            observed_app: Some("Safari".into()),
            observed_window: Some("Live Deploy Form".into()),
        })
    }
    fn resolve_response(&self, _resp: DesktopBridgeResponse) -> bool {
        true
    }
    fn cancel_all_pending(&self, _reason: &str) {}
    fn detach_host(&self, _reason: &str) {}
    fn pending_count(&self) -> usize {
        0
    }
}

fn new_test_engine(tmp: &Path) -> AgentEngine {
    crate::ensure_core_runtime();
    let provider = core_runtime()
        .create_scripted_provider(Vec::new())
        .as_llm_provider();
    AgentEngine::new(tmp.to_path_buf(), AgentConfig::default(), provider)
}

fn make_bot(parent: &AgentEngine, id: &str, profile: &str) -> BotProfile {
    let mut base = parent
        .bot_roster()
        .get_bot("ceo-parent")
        .expect("ceo-parent seed");
    base.id = id.to_string();
    base.name = id.to_string();
    base.profile_id = profile.to_string();
    base.mission_id = None;
    base
}

#[tokio::test]
async fn pass5_anti_duplicate_and_anti_triple_work_blocks_sibling_collision_and_allows_explicit_repeat()
{
    let tmp = std::env::temp_dir().join(format!("cua_pass5_dedup_{}", now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    let parent = new_test_engine(&tmp);

    let bot_a = parent.fork_for_bot(&make_bot(&parent, "project-apollo-lead", "default"), tmp.clone());
    let bot_b = parent.fork_for_bot(&make_bot(&parent, "bot-beta", "default"), tmp.clone());
    let bot_c = parent.fork_for_bot(&make_bot(&parent, "bot-gamma", "default"), tmp.clone());
    // Place all 3 sibling specialists in the exact same ProjectScoped CUA bridge scope
    bot_b.tools.set_context_scope_key("project:apollo");
    bot_c.tools.set_context_scope_key("project:apollo");

    // Seed a target button in shared VirtualDisplayState
    {
        let mut disp = lock_unpoison(&bot_a.tools.display_state);
        if let Some(w) = disp.windows.first_mut() {
            w.elements.push(UiElement {
                id: "btn-deploy".into(),
                som_id: 1,
                role: "button".into(),
                label: "Deploy".into(),
                value: "".into(),
                bounds: [100, 100, 120, 36],
                focused: false,
                enabled: true,
            });
        }
    }

    // 1. Bot A clicks btn-deploy -> granted & settled
    let mut click_args = Map::new();
    click_args.insert("action".into(), json!("click"));
    click_args.insert("som_id".into(), json!(1));
    click_args.insert("element_id".into(), json!("btn-deploy"));
    let (res_a, _) = bot_a
        .tools
        .dispatch_computer_use_tool(&click_args, None)
        .await
        .expect("bot_a click");
    assert!(res_a.get("settlementClaimId").and_then(Value::as_str).is_some());
    assert_eq!(res_a["scopeKey"], json!("project:apollo"));

    // 2. Sibling Bot B tries identical click -> short-circuited (anti-duplicate!)
    let (res_b, _) = bot_b
        .tools
        .dispatch_computer_use_tool(&click_args, None)
        .await
        .expect("bot_b dedup");
    assert_eq!(res_b["deduplicated"], json!(true));
    assert_eq!(res_b["effect"], json!("short_circuited_duplicate"));

    // 3. Sibling Bot C tries identical click -> short-circuited (anti-triple work!)
    let (res_c, _) = bot_c
        .tools
        .dispatch_computer_use_tool(&click_args, None)
        .await
        .expect("bot_c triple dedup");
    assert_eq!(res_c["deduplicated"], json!(true));
    let ctx = bot_a.cua_context_packet();
    assert_eq!(ctx["sessionBridge"]["dedupHitsSaved"], json!(2));
    assert_eq!(ctx["sessionBridge"]["chainValid"], json!(true));
    // Project Bridge received the mirrored reconciled CUA knowledge fact!
    let proj_snap = parent.project_bridge().snapshot_for_project("apollo");
    assert!(proj_snap
        .knowledge_entries
        .iter()
        .any(|k| k.fact_key.starts_with("cua:") && k.fact_key.contains("btn-deploy")));

    // 4. Explicit allow_duplicate: true permits intentional repeat
    let mut repeat_args = click_args.clone();
    repeat_args.insert("allow_duplicate".into(), json!(true));
    let (res_rep, _) = bot_b
        .tools
        .dispatch_computer_use_tool(&repeat_args, None)
        .await
        .expect("explicit repeat");
    assert!(res_rep.get("deduplicated").is_none());

    // 5. Concurrent in-progress claim blocks sibling AND stale fencing epoch is rejected
    let inflight = {
        let mut br = lock_unpoison(&bot_a.tools.cua_session_bridge);
        br.claim_or_dedup_action(
            "project:apollo",
            "bot-a",
            "fill",
            "Safari",
            "win-1",
            "input-token",
            Some("val"),
            9,
            false,
            now_ms(),
        )
    };
    let claim = match inflight {
        CuaClaimDisposition::Claimed(c) => c,
        other => panic!("expected Claimed, got {other:?}"),
    };
    let sibling_try = {
        let mut br = lock_unpoison(&bot_b.tools.cua_session_bridge);
        br.claim_or_dedup_action(
            "project:apollo",
            "bot-b",
            "fill",
            "Safari",
            "win-1",
            "input-token",
            Some("val"),
            9,
            false,
            now_ms(),
        )
    };
    assert!(matches!(sibling_try, CuaClaimDisposition::AlreadyInProgress(_)));
    let stale_err = lock_unpoison(&bot_a.tools.cua_session_bridge).settle_action(
        "project:apollo",
        &claim.claim_id,
        claim.fencing_epoch + 99,
        CuaActionFinality::DeltaObserved,
        1,
        10,
        "stale zombie",
        now_ms(),
    );
    assert!(stale_err.unwrap_err().contains("CUA_FENCING_EPOCH_MISMATCH"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn pass5_zero_runaway_context_leak_and_persistent_screenshot_pruning() {
    let tmp = std::env::temp_dir().join(format!("cua_pass5_leak_{}", now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    let parent = new_test_engine(&tmp);

    let direct = parent.fork_for_bot(
        &make_bot(&parent, "direct-private-1", "direct-conversational"),
        tmp.clone(),
    );
    let proj_a = parent.fork_for_bot(&make_bot(&parent, "project-alpha-lead", "default"), tmp.clone());
    let proj_b = parent.fork_for_bot(&make_bot(&parent, "project-beta-lead", "default"), tmp.clone());

    assert_eq!(direct.tools.cua_scope_key(), "direct:direct-private-1");
    assert_eq!(proj_a.tools.cua_scope_key(), "project:alpha");
    assert_eq!(proj_b.tools.cua_scope_key(), "project:beta");

    // Record high-confidence behavioral outcomes in DirectPrivate — MUST NOT leak into parent studio-main MemoryStore!
    {
        let mut ks = lock_unpoison(&direct.tools.behavioral_store);
        for ep in 1..=4 {
            ks.record_outcome("secret-private-button", "PrivateApp", true, ep);
        }
    }
    let parent_mem_count = lock_unpoison(&parent.memory)
        .list_memories()
        .iter()
        .filter(|m| m.key.contains("secret-private-button"))
        .count();
    assert_eq!(
        parent_mem_count, 0,
        "DirectPrivate behavioral memory_sink leaked into parent studio-main MemoryStore!"
    );
    let direct_mem_count = lock_unpoison(&direct.memory)
        .list_memories()
        .iter()
        .filter(|m| m.key.contains("secret-private-button"))
        .count();
    assert!(
        direct_mem_count >= 1,
        "DirectPrivate isolated MemoryStore should receive its own verified patterns"
    );

    // Record a CUA fact in Project A and verify ZERO bleed into Project B or DirectPrivate
    {
        let mut br = lock_unpoison(&proj_a.tools.cua_session_bridge);
        br.record_fact(
            "project:alpha",
            "cua:window:alpha",
            "Alpha secret window state",
            "project-alpha-lead",
            "Safari",
            3,
            CuaKnowledgeStatus::Active,
            now_ms(),
        );
    }
    let ctx_a = proj_a.cua_context_packet();
    let ctx_b = proj_b.cua_context_packet();
    let ctx_direct = direct.cua_context_packet();
    assert_eq!(ctx_a["sessionBridge"]["activeFactsCount"], json!(1));
    assert_eq!(ctx_b["sessionBridge"]["activeFactsCount"], json!(0));
    assert_eq!(ctx_direct["sessionBridge"]["activeFactsCount"], json!(0));
    assert!(ctx_direct["projectBridge"].is_null());

    // Persistent SessionStore screenshot pruning keeps <= 3 screenshots in BOTH messages & transcript
    let mut sess = SessionStore::new("s-leak-test", &tmp, None);
    let fake_b64 = "A".repeat(400);
    for i in 1..=6 {
        sess.add_message(SessionMessage::tool_result(
            format!("call-{i}"),
            "computer_use",
            format!("{{\"screenshotDataUrl\":\"data:image/png;base64,{fake_b64}\",\"turn\":{i}}}"),
        ));
    }
    let pruned = sess.prune_older_screenshots(3);
    assert_eq!(pruned, 3);
    let live_in_msgs = sess
        .messages()
        .iter()
        .filter(|m| m.content.contains("data:image/png;base64,"))
        .count();
    let live_in_tx = sess
        .transcript()
        .iter()
        .filter(|m| m.content.contains("data:image/png;base64,"))
        .count();
    assert_eq!(live_in_msgs, 3);
    assert_eq!(live_in_tx, 3);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn pass5_knowledge_reconciliation_human_override_drift_and_cryptographic_finality_seal() {
    let tmp = std::env::temp_dir().join(format!("cua_pass5_finality_{}", now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    let parent = new_test_engine(&tmp);
    let proj = parent.fork_for_bot(&make_bot(&parent, "project-zenith-lead", "default"), tmp.clone());

    // 1. Conflicting fact updates deterministically supersede older revision
    {
        let mut br = lock_unpoison(&proj.tools.cua_session_bridge);
        let r1 = br.record_fact(
            "project:zenith",
            "cua:form:status",
            "Draft",
            "project-zenith-lead",
            "Chrome",
            1,
            CuaKnowledgeStatus::Active,
            100,
        );
        let r2 = br.record_fact(
            "project:zenith",
            "cua:form:status",
            "Submitted",
            "project-zenith-lead",
            "Chrome",
            2,
            CuaKnowledgeStatus::Active,
            200,
        );
        assert_eq!(r1, Some(1));
        assert_eq!(r2, Some(2));
        let snap = br.snapshot_scope("project:zenith");
        assert_eq!(snap.facts[0].status, CuaKnowledgeStatus::Superseded);
        assert_eq!(snap.facts[0].superseded_by_revision, Some(2));
        assert_eq!(snap.facts[1].status, CuaKnowledgeStatus::Active);
    }

    // 2. Human override aborts in-flight claims and marks active facts UserOverridden
    let inflight = lock_unpoison(&proj.tools.cua_session_bridge).claim_or_dedup_action(
        "project:zenith",
        "project-zenith-lead",
        "click",
        "Chrome",
        "win-1",
        "btn-pay",
        None,
        2,
        false,
        300,
    );
    assert!(matches!(inflight, CuaClaimDisposition::Claimed(_)));
    let aborted = proj.notify_cua_human_override("physical_pointer_moved");
    assert_eq!(aborted, 1);
    {
        let snap = lock_unpoison(&proj.tools.cua_session_bridge).snapshot_scope("project:zenith");
        assert!(snap
            .claims
            .iter()
            .all(|c| !c.in_progress && c.finality == CuaActionFinality::Aborted));
        assert!(snap
            .facts
            .iter()
            .any(|f| f.status == CuaKnowledgeStatus::UserOverridden));
    }

    // 3. Complete a fresh verified action, then finalize via computer_use(action:"finalize_session")
    let c2 = match lock_unpoison(&proj.tools.cua_session_bridge).claim_or_dedup_action(
        "project:zenith",
        "project-zenith-lead",
        "click",
        "Chrome",
        "win-1",
        "btn-confirm",
        None,
        3,
        false,
        400,
    ) {
        CuaClaimDisposition::Claimed(c) => c,
        _ => panic!("expected claim"),
    };
    lock_unpoison(&proj.tools.cua_session_bridge)
        .settle_action(
            "project:zenith",
            &c2.claim_id,
            c2.fencing_epoch,
            CuaActionFinality::PredicateVerified,
            2,
            4,
            "Confirmed state",
            450,
        )
        .expect("settle");

    let mut fin_args = Map::new();
    fin_args.insert("action".into(), json!("finalize_session"));
    fin_args.insert("summary".into(), json!("Zenith workflow verified"));
    let (fin_val, _) = proj
        .tools
        .dispatch_computer_use_tool(&fin_args, None)
        .await
        .expect("finalize_session");
    assert_eq!(fin_val["chainValid"], json!(true));
    assert_eq!(fin_val["finalizedClaimsCount"], json!(1));
    assert!(fin_val["finalitySealHash"]
        .as_str()
        .is_some_and(|h| h.len() == 64));

    // Verify tamper detection on settlement receipt chain
    let mut tampered = lock_unpoison(&proj.tools.cua_session_bridge).snapshot_scope("project:zenith");
    assert!(verify_cua_settlement_chain_strict(
        &tampered.receipts,
        &tampered.chain_head,
        tampered.next_receipt_seq
    ));
    tampered.receipts[0].summary = "FORGED_SUMMARY".into();
    assert!(!verify_cua_settlement_chain_strict(
        &tampered.receipts,
        &tampered.chain_head,
        tampered.next_receipt_seq
    ));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn pass5_live_bridge_closed_loop_orchestrator_and_compaction_finality_anchor() {
    let tmp = std::env::temp_dir().join(format!("cua_pass5_orch_{}", now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    let engine = new_test_engine(&tmp);
    let bridge = Arc::new(LiveOrchMockBridge {
        calls: AtomicUsize::new(0),
    });
    engine.set_desktop_bridge(Some(bridge.clone()));

    let mut orch_args = Map::new();
    orch_args.insert("action".into(), json!("orchestrate"));
    orch_args.insert("target_action".into(), json!("click"));
    orch_args.insert("target_id".into(), json!("btn-live"));
    orch_args.insert("goal".into(), json!("Submit live form"));
    let (res, _) = engine
        .tools
        .dispatch_computer_use_tool(&orch_args, None)
        .await
        .expect("live orchestrate");
    assert_eq!(res["success"], json!(true));
    assert!(
        bridge.calls.load(Ordering::SeqCst) >= 2,
        "ComputerUseOrchestrator must pull live observe + execute via IDesktopBridge"
    );
    assert!(res.get("settlementClaimId").and_then(Value::as_str).is_some());

    // Compaction anchor preserves settled action so post-compaction agents never duplicate it
    let anchor = lock_unpoison(&engine.tools.cua_session_bridge)
        .format_compaction_anchor(&engine.tools.cua_scope_key(), 900)
        .expect("compaction anchor");
    assert!(anchor.contains("CUA FINALITY COMPACTION ANCHOR"));
    assert!(anchor.contains("btn-live"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn pass6_multi_modality_canonical_dedup_execute_batch_no_false_positive_and_fill_form_dedup()
{
    let tmp = std::env::temp_dir().join(format!("cua_pass6_canon_{}", now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    let engine = new_test_engine(&tmp);
    {
        let mut disp = lock_unpoison(&engine.tools.display_state);
        if let Some(w) = disp.windows.first_mut() {
            w.elements.clear();
            // Full-window container before leaf controls proves smallest-area leaf hit-testing!
            w.elements.push(UiElement {
                id: "bg-panel".into(),
                som_id: 99,
                role: "group".into(),
                label: "Main Panel".into(),
                value: "".into(),
                bounds: [0, 0, 1280, 800],
                focused: false,
                enabled: true,
            });
            w.elements.push(UiElement {
                id: "btn-deploy".into(),
                som_id: 1,
                role: "button".into(),
                label: "Deploy".into(),
                value: "".into(),
                bounds: [100, 100, 120, 36],
                focused: false,
                enabled: true,
            });
            w.elements.push(UiElement {
                id: "txt-email".into(),
                som_id: 2,
                role: "textbox".into(),
                label: "Email".into(),
                value: "".into(),
                bounds: [100, 160, 220, 32],
                focused: false,
                enabled: true,
            });
        }
    }

    // 1. Multi-modality addressing (som_id -> element_id -> raw (x,y) inside bounds) MUST deduplicate!
    let mut click_som = Map::new();
    click_som.insert("action".into(), json!("click"));
    click_som.insert("som_id".into(), json!(1));
    let (r1, _) = engine.tools.dispatch_computer_use_tool(&click_som, None).await.expect("som click");
    assert!(r1.get("deduplicated").is_none());

    let mut click_id = Map::new();
    click_id.insert("action".into(), json!("click"));
    click_id.insert("element_id".into(), json!("btn-deploy"));
    let (r2, _) = engine.tools.dispatch_computer_use_tool(&click_id, None).await.expect("id dedup");
    assert_eq!(r2["deduplicated"], json!(true));

    let mut click_xy = Map::new();
    click_xy.insert("action".into(), json!("click"));
    click_xy.insert("x".into(), json!(160));
    click_xy.insert("y".into(), json!(118));
    let (r3, _) = engine.tools.dispatch_computer_use_tool(&click_xy, None).await.expect("xy dedup");
    assert_eq!(r3["deduplicated"], json!(true));

    // 2. Distinct execute_batch payloads MUST NOT falsely collide, while identical batch deduplicates!
    let mut b1 = Map::new();
    b1.insert("action".into(), json!("execute_batch"));
    b1.insert("actions".into(), json!([{ "type": "click", "x": 10, "y": 10 }]));
    let mut b2 = Map::new();
    b2.insert("action".into(), json!("execute_batch"));
    b2.insert("actions".into(), json!([{ "type": "click", "x": 20, "y": 20 }]));
    // Use claim_cua_mutating_action directly to verify distinct signatures + identical dedup
    let g1 = engine.tools.claim_cua_mutating_action("execute_batch", &b1).expect("b1 claimed");
    g1.settle(true, 1, false, "batch1");
    let g2 = engine.tools.claim_cua_mutating_action("execute_batch", &b2).expect("b2 must NOT falsely collide with b1");
    g2.settle(true, 1, false, "batch2");
    let dup_b1 = engine.tools.claim_cua_mutating_action("execute_batch", &b1);
    assert!(dup_b1.is_err(), "identical execute_batch MUST deduplicate");

    // 3. fill_form is guarded & settled through CuaSessionBridge
    let mut ff = Map::new();
    ff.insert("action".into(), json!("fill_form"));
    ff.insert("entities".into(), json!([{ "label": "Email", "value": "ops@heav3ns.dev" }]));
    let (f1, _) = engine.tools.dispatch_computer_use_tool(&ff, None).await.expect("fill_form 1");
    assert!(f1.get("settlementClaimId").and_then(Value::as_str).is_some());
    let (f2, _) = engine.tools.dispatch_computer_use_tool(&ff, None).await.expect("fill_form dup");
    assert_eq!(f2["deduplicated"], json!(true));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn pass6_raii_claim_guard_aborts_on_drop_verify_state_promotes_and_swarm_shares_bridge() {
    let tmp = std::env::temp_dir().join(format!("cua_pass6_raii_{}", now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    let engine = new_test_engine(&tmp);
    {
        let mut disp = lock_unpoison(&engine.tools.display_state);
        if let Some(w) = disp.windows.first_mut() {
            w.title = "Release Dashboard".into();
            w.elements.push(UiElement {
                id: "btn-ship".into(),
                som_id: 1,
                role: "button".into(),
                label: "Ship".into(),
                value: "ready".into(),
                bounds: [50, 50, 100, 32],
                focused: false,
                enabled: true,
            });
        }
    }

    // 1. Dropping CuaClaimGuard without settle() immediately aborts -> zero 120s zombie lockout!
    let mut args = Map::new();
    args.insert("action".into(), json!("click"));
    args.insert("som_id".into(), json!(1));
    {
        let _abandoned_guard = engine
            .tools
            .claim_cua_mutating_action("click", &args)
            .expect("initial claim");
    }
    let next_guard = engine
        .tools
        .claim_cua_mutating_action("click", &args)
        .expect("dropped guard MUST auto-abort so sibling is NOT blocked");
    next_guard.settle(true, 1, false, "settled_click");

    // 2. verify_state(satisfied) promotes the latest DeltaObserved claim to PredicateVerified!
    let mut vs = Map::new();
    vs.insert("action".into(), json!("verify_state"));
    vs.insert("expect".into(), json!([{ "window": { "title_contains": "Release" } }]));
    vs.insert("stable_samples".into(), json!(1));
    vs.insert("timeout_ms".into(), json!(200));
    let (v_out, _) = engine.tools.dispatch_computer_use_tool(&vs, None).await.expect("verify_state");
    assert_eq!(v_out["status"], json!("satisfied"));
    assert!(v_out.get("promotedClaimId").and_then(Value::as_str).is_some());
    let snap = lock_unpoison(&engine.tools.cua_session_bridge)
        .snapshot_scope(&engine.tools.cua_scope_key());
    assert!(snap
        .claims
        .iter()
        .any(|c| c.finality == CuaActionFinality::PredicateVerified));

    // 3. Swarm specialists share parent's CuaSessionBridge & scope -> zero duplicate GUI work!
    let spec_a = engine.tools.fork_for_swarm_specialist("spec-a", "project:swarm-x");
    let spec_b = engine.tools.fork_for_swarm_specialist("spec-b", "project:swarm-x");
    let mut sc = Map::new();
    sc.insert("action".into(), json!("click"));
    sc.insert("som_id".into(), json!(1));
    let (sa, _) = spec_a.dispatch_computer_use_tool(&sc, None).await.expect("spec_a");
    assert!(sa.get("settlementClaimId").and_then(Value::as_str).is_some());
    let (sb, _) = spec_b.dispatch_computer_use_tool(&sc, None).await.expect("spec_b dedup");
    assert_eq!(sb["deduplicated"], json!(true));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn pass6_durable_jsonb_cua_persistence_survives_process_restart() {
    let tmp = std::env::temp_dir().join(format!("cua_pass6_persist_{}", now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();

    // Process 1: settle a click and finalize the session -> persisted atomically to JSONB
    let seal_before: String;
    {
        let engine1 = new_test_engine(&tmp);
        {
            let mut disp = lock_unpoison(&engine1.tools.display_state);
            if let Some(w) = disp.windows.first_mut() {
                w.elements.push(UiElement {
                    id: "btn-persist".into(),
                    som_id: 1,
                    role: "button".into(),
                    label: "Persist".into(),
                    value: "".into(),
                    bounds: [40, 40, 100, 32],
                    focused: false,
                    enabled: true,
                });
            }
        }
        let mut click_args = Map::new();
        click_args.insert("action".into(), json!("click"));
        click_args.insert("som_id".into(), json!(1));
        let (r1, _) = engine1
            .tools
            .dispatch_computer_use_tool(&click_args, None)
            .await
            .expect("click in proc 1");
        assert!(r1.get("settlementClaimId").and_then(Value::as_str).is_some());
        let rep = engine1.finalize_cua_session("Process 1 finalized");
        assert!(rep.chain_valid);
        seal_before = rep.finality_seal_hash.expect("seal hash");
    }

    // Process 2: brand-new AgentEngine on same workspace hydrates bridge & blocks duplicate replay!
    {
        let engine2 = new_test_engine(&tmp);
        {
            let mut disp = lock_unpoison(&engine2.tools.display_state);
            if let Some(w) = disp.windows.first_mut() {
                w.elements.push(UiElement {
                    id: "btn-persist".into(),
                    som_id: 1,
                    role: "button".into(),
                    label: "Persist".into(),
                    value: "".into(),
                    bounds: [40, 40, 100, 32],
                    focused: false,
                    enabled: true,
                });
            }
        }
        let ctx = engine2.cua_context_packet();
        assert_eq!(ctx["sessionBridge"]["chainValid"], json!(true));
        assert_eq!(ctx["sessionBridge"]["finalitySealHash"], json!(seal_before));
        let mut click_args = Map::new();
        click_args.insert("action".into(), json!("click"));
        click_args.insert("som_id".into(), json!(1));
        let (r2, _) = engine2
            .tools
            .dispatch_computer_use_tool(&click_args, None)
            .await
            .expect("restarted proc 2 dedup");
        assert_eq!(
            r2["deduplicated"],
            json!(true),
            "restarted process MUST block duplicate execution of already-finalized GUI action!"
        );
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn pass7_monotonic_persistence_all_scope_override_swarm_scope_and_orphan_sweep() {
    let tmp = std::env::temp_dir().join(format!("cua_pass7_zenith_{}", now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    let parent = new_test_engine(&tmp);

    // 1. Monotonic version fence prevents stale out-of-order snapshot from overwriting newer state on disk
    let store = core_runtime().open_cua_session_persistence(&tmp, None);
    let mut newer = std::collections::BTreeMap::new();
    let mut br_new = crate::domain::cua_session_bridge::CuaSessionBridge::new();
    br_new.record_fact("project:keep", "cua:k", "v5", "bot", "App", 5, CuaKnowledgeStatus::Active, 500);
    newer.insert("project:keep".into(), br_new.snapshot_scope("project:keep"));
    assert!(store.save_scopes_versioned(5, &newer).expect("v5"));
    let stale = std::collections::BTreeMap::new();
    assert!(!store.save_scopes_versioned(3, &stale).expect("v3 ignored"));
    assert!(store.load_scopes().contains_key("project:keep"));

    // 2. Global hardware human override aborts in-flight claims across ALL scopes (project + direct)!
    let proj = parent.fork_for_bot(&make_bot(&parent, "project-apollo-lead", "default"), tmp.clone());
    let direct = parent.fork_for_bot(&make_bot(&parent, "direct-chat-7", "direct-conversational"), tmp.clone());
    let _ = lock_unpoison(&proj.tools.cua_session_bridge).claim_or_dedup_action(
        "project:apollo", "project-apollo-lead", "click", "Safari", "w1", "el:a", None, 1, false, 100,
    );
    let _ = lock_unpoison(&direct.tools.cua_session_bridge).claim_or_dedup_action(
        "direct:direct-chat-7", "direct-chat-7", "click", "Notes", "w2", "el:b", None, 1, false, 100,
    );
    let aborted = parent.notify_cua_human_override("physical_mouse_moved");
    assert_eq!(aborted, 2, "human override MUST abort in-flight claims across ALL scopes!");

    // 3. Swarm specialist strictly inherits parent's ProjectScoped ContextScope (no WorkspaceGlobal leak!)
    let sw_tools = Arc::new(proj.tools.fork_for_swarm_specialist("sw1", &proj.tools.cua_scope_key()));
    let sw_eng = proj.fork_for_swarm_specialist("sw1", AgentConfig::default(), sw_tools);
    assert_eq!(sw_eng.context_scope(), proj.context_scope());
    assert_eq!(sw_eng.tools.cua_scope_key(), "project:apollo");

    // 4. Orphan CUA scope sweeper reaps deleted project & direct scopes while preserving retained + global
    {
        let mut br = lock_unpoison(&parent.tools.cua_session_bridge);
        br.record_fact("project:ghost", "cua:g", "old", "b", "App", 1, CuaKnowledgeStatus::Active, 1);
        br.record_fact("direct:ghost-sess", "cua:d", "old", "b", "App", 1, CuaKnowledgeStatus::Active, 1);
        br.record_fact("workspace:global", "cua:w", "keep", "b", "App", 1, CuaKnowledgeStatus::Active, 1);
    }
    let retained_p: std::collections::BTreeSet<String> = ["apollo".to_string()].into_iter().collect();
    let retained_t: std::collections::BTreeSet<String> = ["direct-chat-7".to_string()].into_iter().collect();
    let swept = parent.sweep_orphaned_cua_scopes(&retained_p, &retained_t);
    assert_eq!(swept, 2);
    let scopes_after = lock_unpoison(&parent.tools.cua_session_bridge).export_scopes();
    assert!(scopes_after.contains_key("project:apollo"));
    assert!(scopes_after.contains_key("direct:direct-chat-7"));
    assert!(scopes_after.contains_key("workspace:global"));
    assert!(!scopes_after.contains_key("project:ghost"));
    assert!(!scopes_after.contains_key("direct:ghost-sess"));

    let _ = std::fs::remove_dir_all(&tmp);
}
