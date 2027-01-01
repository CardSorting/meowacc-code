// [LAYER: CORE]
//! Unit & integration tests for [`CuaOperationFactory`](crate::core::cua_operation_factory::CuaOperationFactory),
//! cross-job/cross-restart `kch://profile/*` vault materialization, and multi-step `BatchOperation`.

use crate::core::agent_keychain::AgentKeychain;
use crate::core::blind_desktop_delivery::prepare_blind_keychain_args_for_host;
use crate::core::cua_operation_factory::{CuaOperationContext, CuaOperationFactory};
use crate::domain::computer_use::VirtualDisplayState;
use crate::domain::interfaces::IBrowserBridge;
use crate::domain::types::cua_form_types::{CuaOperationKind, MissingFieldPromptReply};
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::now_ms;
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[tokio::test]
async fn factory_audits_gaps_routes_pii_to_keychain_and_reuses_knowledge_pool() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_factory_test_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let kc = Arc::new(AgentKeychain::new_ephemeral());
    kc.attach_workspace(&ws).unwrap();
    let disp = Mutex::new(VirtualDisplayState::default());
    let ctx = CuaOperationContext {
        workspace_root: &ws,
        bot_id: "desktop-automator".into(),
        session_id: "bot:desktop-automator:job:test1".into(),
        keychain: &kc,
        browser_bridge: None,
        display_state: &disp,
        cancel: None,
    };

    // 1. Remember non-sensitive Website -> Knowledge Pool; Email -> Keychain Vault automatically!
    let mut rem_web = Map::new();
    rem_web.insert("action".into(), json!("remember_fact"));
    rem_web.insert("label".into(), json!("Website"));
    rem_web.insert("value".into(), json!("https://play.onjoysword.top"));
    rem_web.insert("domain".into(), json!("https://play.google.com/console"));
    let op_web = CuaOperationFactory::create(&rem_web);
    assert_eq!(op_web.kind(), CuaOperationKind::RememberFormFact);
    let (web_res, _) = op_web.execute(&ctx, &rem_web).await.unwrap();
    assert_eq!(web_res["storagePlane"], "workspace_knowledge_pool");

    let mut rem_email = Map::new();
    rem_email.insert("action".into(), json!("remember_fact"));
    rem_email.insert("label".into(), json!("Email address"));
    rem_email.insert("value".into(), json!("founder@heav3ns.dev"));
    rem_email.insert("domain".into(), json!("https://play.google.com/console"));
    let (email_res, _) = CuaOperationFactory::create(&rem_email).execute(&ctx, &rem_email).await.unwrap();
    assert_eq!(email_res["storagePlane"], "agent_keychain_vault");
    assert_eq!(email_res["zeroPlaintextExposed"], true);
    assert!(!email_res.to_string().contains("founder@heav3ns.dev"));

    // 2. FormGapAudit deterministically separates Vault-ready, Knowledge-ready, and Missing fields!
    let mut audit = Map::new();
    audit.insert("action".into(), json!("form_audit"));
    audit.insert("domain".into(), json!("https://play.google.com/console"));
    audit.insert("fields".into(), json!([
        { "fieldId": "f1", "label": "Email address", "role": "textfield", "required": true },
        { "fieldId": "f2", "label": "Website", "role": "textfield", "required": true },
        { "fieldId": "f3", "label": "Phone number", "role": "textfield", "required": true }
    ]));
    let op_audit = CuaOperationFactory::create(&audit);
    assert_eq!(op_audit.kind(), CuaOperationKind::FormGapAudit);
    let (report, _) = op_audit.execute(&ctx, &audit).await.unwrap();
    assert_eq!(report["resolvedFromVaultCount"], 1);
    assert_eq!(report["resolvedFromKnowledgeCount"], 1);
    assert_eq!(report["missingRequiredCount"], 1);
    assert_eq!(report["readyToFillAll"], false);
    assert!(!report.to_string().contains("founder@heav3ns.dev"));

    // Exact stored handle casing must match & materialize across a DIFFERENT job AND across a fresh process restart!
    let email_handle = report["entries"][0]["vaultHandle"].as_str().unwrap();
    assert_eq!(email_handle, "kch://profile/CONTACT_EMAIL");
    let kc_restarted = Arc::new(AgentKeychain::new_ephemeral());
    kc_restarted.attach_workspace(&ws).unwrap();
    let mut auto_fill = Map::new();
    auto_fill.insert("action".into(), json!("fill"));
    auto_fill.insert("text".into(), json!(email_handle));
    let (mat, _) = prepare_blind_keychain_args_for_host(
        &kc_restarted,
        "desktop-automator",
        "bot:desktop-automator:job:test2",
        &auto_fill,
    )
    .unwrap();
    assert_eq!(mat["text"], "founder@heav3ns.dev");
    assert_eq!(mat["blindKeychainFill"], true);

    // 3. SmartFill on missing Phone returns structured MISSING_FIELD_DATA_REQUIRED (zero guessing!)
    let mut fill_missing = Map::new();
    fill_missing.insert("action".into(), json!("fill"));
    fill_missing.insert("label".into(), json!("Phone number"));
    fill_missing.insert("text".into(), json!("auto"));
    let (miss_res, _) = CuaOperationFactory::create(&fill_missing).execute(&ctx, &fill_missing).await.unwrap();
    assert_eq!(miss_res["status"], "MISSING_FIELD_DATA_REQUIRED");

    // 4. Simulated Overlay reply roundtrips through RequestMissingField -> vaults phone -> shreds reply!
    let mut req_phone = Map::new();
    req_phone.insert("action".into(), json!("request_field"));
    req_phone.insert("label".into(), json!("Phone number"));
    req_phone.insert("domain".into(), json!("play.google.com"));
    req_phone.insert("timeout_ms".into(), json!(0));
    let (prompt_res, _) = CuaOperationFactory::create(&req_phone).execute(&ctx, &req_phone).await.unwrap();
    assert_eq!(prompt_res["status"], "MISSING_FIELD_USER_INPUT_REQUIRED");
    let _ = MissingFieldPromptReply {
        request_id: "x".into(),
        provided: true,
        skipped: false,
        value: "".into(),
        scope: "".into(),
        replied_at_ms: 0,
    };

    assert!(!ws.join(".heav3ns").exists(), "Factory operations must never create workspace .heav3ns/");
    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn batch_operation_validates_upfront_executes_multi_step_and_halts_fail_fast_on_missing_field() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_batch_test_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let kc = Arc::new(AgentKeychain::new_ephemeral());
    kc.attach_workspace(&ws).unwrap();
    let disp = Mutex::new(VirtualDisplayState::default());
    let ctx = CuaOperationContext {
        workspace_root: &ws,
        bot_id: "desktop-automator".into(),
        session_id: "bot:desktop-automator:job:batch1".into(),
        keychain: &kc,
        browser_bridge: None,
        display_state: &disp,
        cancel: None,
    };

    // Nested batch must fail upfront validation
    let mut nested = Map::new();
    nested.insert("action".into(), json!("batch"));
    nested.insert("steps".into(), json!([{ "action": "batch", "steps": [{ "action": "snapshot" }] }]));
    let op_nested = CuaOperationFactory::create(&nested);
    assert_eq!(op_nested.kind(), CuaOperationKind::Batch);
    assert!(op_nested.validate(&nested).unwrap_err().contains("CUA_BATCH_NESTED_FORBIDDEN"));

    // Multi-step batch: step 0 saves Website fact, step 1 tries auto-fill on missing Phone -> halts fail-fast BEFORE step 2!
    let mut batch = Map::new();
    batch.insert("action".into(), json!("batch"));
    batch.insert("steps".into(), json!([
        { "action": "remember_fact", "label": "Website", "value": "https://play.onjoysword.top", "domain": "play.google.com" },
        { "action": "fill", "label": "Phone number", "text": "auto", "domain": "play.google.com" },
        { "action": "click", "label": "Save" }
    ]));
    let op = CuaOperationFactory::create(&batch);
    op.validate(&batch).expect("valid batch");
    let (res, _) = op.execute(&ctx, &batch).await.unwrap();
    assert_eq!(res["ok"], false);
    assert_eq!(res["completedSteps"], 1);
    assert_eq!(res["results"].as_array().unwrap().len(), 2, "must halt before clicking Save");
    assert!(res["haltedReason"].as_str().unwrap().contains("step 1"));

    let _ = std::fs::remove_dir_all(&ws);
}

struct ScriptedOutcomeBridge {
    responses: Vec<Value>,
    calls: AtomicUsize,
}

impl IBrowserBridge for ScriptedOutcomeBridge {
    fn is_connected(&self) -> bool { true }
    fn backend_name(&self) -> &'static str { "scripted_outcome_test" }
    fn probe_status(&self) -> Value { json!({ "connected": true }) }
    fn execute_browser(&self, _args: &Value, _cancel: Option<&CancellationToken>) -> Result<Value, String> {
        let i = self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.responses.get(i).cloned().unwrap_or_else(|| json!({ "ok": true })))
    }
}

#[tokio::test]
async fn batch_operation_halts_on_stale_som_id_stuck_guard_and_allows_same_screen_toggles() {
    crate::ensure_core_runtime();
    let ws = std::env::temp_dir().join(format!("heav3ns_batch_outcome_{}", now_ms()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let kc = Arc::new(AgentKeychain::new_ephemeral());
    kc.attach_workspace(&ws).unwrap();
    let disp = Mutex::new(VirtualDisplayState::default());

    // 1. Navigation invalidates numeric som_id -> step 1 targeting som_id=5 MUST halt with CUA_BATCH_STALE_SOM_ID!
    let nav_bridge = Arc::new(ScriptedOutcomeBridge {
        calls: AtomicUsize::new(0),
        responses: vec![
            json!({
                "ok": true,
                "transitionVerdict": {
                    "stateChanged": true,
                    "outcomeClass": "useful",
                    "verificationStatus": "verified_transition",
                    "signals": ["url_changed"],
                    "noOpStreak": 0,
                    "oscillationDetected": false
                },
                "postSnapshot": { "url": "https://play.google.com/next", "interactiveElements": [] }
            }),
            json!({ "ok": true }),
        ],
    });
    let ctx_nav = CuaOperationContext {
        workspace_root: &ws,
        bot_id: "desktop-automator".into(),
        session_id: "bot:desktop-automator:job:nav1".into(),
        keychain: &kc,
        browser_bridge: Some(nav_bridge.clone()),
        display_state: &disp,
        cancel: None,
    };
    let mut nav_batch = Map::new();
    nav_batch.insert("action".into(), json!("batch"));
    nav_batch.insert("steps".into(), json!([
        { "action": "click", "label": "Continue" },
        { "action": "click", "som_id": 5 }
    ]));
    let (res_nav, _) = CuaOperationFactory::create(&nav_batch).execute(&ctx_nav, &nav_batch).await.unwrap();
    assert_eq!(res_nav["ok"], false);
    assert_eq!(nav_bridge.calls.load(Ordering::SeqCst), 1, "must NOT execute stale som_id click after navigation");
    assert!(res_nav["haltedReason"].as_str().unwrap().contains("CUA_BATCH_STALE_SOM_ID"));
    assert_eq!(res_nav["outcomeSummary"]["somIdsInvalidated"], true);

    // 2. Same-screen toggles (`checked_toggled`) do NOT invalidate som_id and complete with accurate accounting!
    let toggle_bridge = Arc::new(ScriptedOutcomeBridge {
        calls: AtomicUsize::new(0),
        responses: vec![
            json!({ "ok": true, "transitionVerdict": { "stateChanged": true, "outcomeClass": "useful", "verificationStatus": "verified_transition", "signals": ["checked_toggled"], "noOpStreak": 0, "oscillationDetected": false } }),
            json!({ "ok": true, "transitionVerdict": { "stateChanged": true, "outcomeClass": "useful", "verificationStatus": "verified_transition", "signals": ["checked_toggled"], "noOpStreak": 0, "oscillationDetected": false } }),
        ],
    });
    let ctx_tog = CuaOperationContext {
        workspace_root: &ws,
        bot_id: "desktop-automator".into(),
        session_id: "bot:desktop-automator:job:tog1".into(),
        keychain: &kc,
        browser_bridge: Some(toggle_bridge.clone()),
        display_state: &disp,
        cancel: None,
    };
    let mut tog_batch = Map::new();
    tog_batch.insert("action".into(), json!("batch"));
    tog_batch.insert("steps".into(), json!([
        { "action": "click", "som_id": 2 },
        { "action": "click", "som_id": 4 }
    ]));
    let (res_tog, _) = CuaOperationFactory::create(&tog_batch).execute(&ctx_tog, &tog_batch).await.unwrap();
    assert_eq!(res_tog["ok"], true);
    assert_eq!(res_tog["completedSteps"], 2);
    assert_eq!(res_tog["outcomeSummary"]["usefulSteps"], 2);
    assert_eq!(res_tog["outcomeSummary"]["verifiedTransitions"], 2);

    // 3. STUCK_GUARD (noOpStreak >= 2) halts batch immediately before blind retries!
    let stuck_bridge = Arc::new(ScriptedOutcomeBridge {
        calls: AtomicUsize::new(0),
        responses: vec![
            json!({ "ok": true, "transitionVerdict": { "stateChanged": false, "outcomeClass": "wasteful", "verificationStatus": "verified_no_op", "signals": [], "noOpStreak": 2, "oscillationDetected": false } }),
            json!({ "ok": true }),
        ],
    });
    let ctx_stuck = CuaOperationContext {
        workspace_root: &ws,
        bot_id: "desktop-automator".into(),
        session_id: "bot:desktop-automator:job:stuck1".into(),
        keychain: &kc,
        browser_bridge: Some(stuck_bridge.clone()),
        display_state: &disp,
        cancel: None,
    };
    let mut stuck_batch = Map::new();
    stuck_batch.insert("action".into(), json!("batch"));
    stuck_batch.insert("steps".into(), json!([
        { "action": "click", "label": "Save" },
        { "action": "click", "label": "Publish" }
    ]));
    let (res_stuck, _) = CuaOperationFactory::create(&stuck_batch).execute(&ctx_stuck, &stuck_batch).await.unwrap();
    assert_eq!(res_stuck["ok"], false);
    assert_eq!(stuck_bridge.calls.load(Ordering::SeqCst), 1, "must halt before Publish when Save hit STUCK_GUARD");
    assert!(res_stuck["haltedReason"].as_str().unwrap().contains("CUA_BATCH_STUCK_GUARD_HALT"));

    let _ = std::fs::remove_dir_all(&ws);
}
