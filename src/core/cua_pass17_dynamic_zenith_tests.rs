// [LAYER: CORE]
//! Pass 17 Zenith Adversarial Verification Suite:
//! - Live `/backend-api/codex/models` dynamic newest-model discovery (zero hardcoded staleness!)
//! - Automatic intra-provider model step-down on `404 model_not_found`
//! - Live `ModelPricingCatalog` newest-model ranking for subscription/backup providers
//! - Mid-stream SSE `HTTP 200` `event: error` budget exhaustion → immediate Codex OAuth failover
//! - Mid-turn `ContextOverflow` self-healing via forced snapshot fold + emergency compaction
//! - Durable key-fingerprinted `KeyHealthStore` budget cooldown surviving restart + instant
//!   auto-heal when a new funded API key is supplied
//! - Redundant post-click `snapshot` deflection & hysteresis base64 screenshot pruning.

use crate::core::cua_cost_and_failover_zenith_tests::oauth_env_test_lock;
use crate::core::engine::AgentEngine;
use crate::domain::pricing_and_taxonomy::ErrorCategory;
use crate::domain::provider_failover::{build_failover_candidates, AuthPlanFailoverContext};
use crate::domain::types::account_types::{ChatGptAccountCredentials, ChatGptAccountStoreData};
use crate::domain::types::messages::{Role, SessionMessage, ToolCall, ToolCallFunction};
use crate::domain::types::model_catalog::{ModelCatalogEntry, ModelPricingCatalog};
use crate::domain::types::runtime::{AgentConfig, EngineTickInput, EngineTickOutcome};
use crate::infrastructure::codex_oauth::CodexAccountStore;
use crate::infrastructure::http_provider::HttpProvider;
use crate::plumbing::cua_context_budget::{
    project_cua_tool_output_for_wire, prune_older_base64_screenshots_with_hysteresis,
};
use crate::plumbing::cua_outcome_telemetry::{
    evaluate_click_transition_fp, evaluate_snapshot_novelty, CuaEfficiencyLedger, StateFingerprint,
};
use crate::plumbing::hash_and_math::now_ms;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn write_single_codex_account(path: &std::path::Path, account_id: &str) {
    let store = CodexAccountStore::at_path(path);
    store
        .save_accounts_store(&ChatGptAccountStoreData {
            version: 1,
            active_id: Some(account_id.to_string()),
            auto_switch: true,
            accounts: vec![ChatGptAccountCredentials {
                id: account_id.to_string(),
                label: "codex-live".to_string(),
                email: Some("pilot@example.com".to_string()),
                plan_type: Some("pro".to_string()),
                account_id: Some(account_id.to_string()),
                access_token: "live_codex_tok".to_string(),
                refresh_token: Some("rt_live".to_string()),
                id_token: None,
                expires_at_ms: Some(now_ms() + 3_600_000),
                limited_until_ms: None,
                limit_estimated: false,
                updated_at_ms: now_ms(),
            }],
        })
        .unwrap();
}

#[test]
fn test_live_pricing_catalog_newest_model_dynamically_selected_for_subscription_failover() {
    let mut catalog = ModelPricingCatalog::embedded_baseline();
    catalog.upsert_entry(ModelCatalogEntry {
        id: "anthropic/claude-sonnet-6.9".to_string(),
        display_name: "Claude Sonnet 6.9".to_string(),
        context_length: 1_000_000,
        input_per_million: 3.0,
        output_per_million: 15.0,
        cached_per_million: 0.30,
        cache_write_per_million: Some(3.75),
        created_unix: 1_900_000_000,
    });
    let mut keys = BTreeMap::new();
    keys.insert(
        "claude-subscription".to_string(),
        "sk-ant-oat-live-sub".to_string(),
    );
    let eps = BTreeMap::new();
    let excluded = BTreeSet::new();
    let ctx = AuthPlanFailoverContext {
        active_provider: "openai",
        active_model: "gpt-5.4",
        trigger_category: ErrorCategory::Budget,
        configured_fallbacks: &[],
        provider_keys: &keys,
        provider_endpoints: &eps,
        has_codex_oauth_account: false,
        has_ready_codex_oauth_account: false,
        codex_fallback_model_override: None,
        live_codex_models: &[],
        has_xai_oauth_account: false,
        has_ready_xai_oauth_account: false,
        live_xai_models: &[],
        live_ollama_models: &[],
        catalog: &catalog,
        excluded_providers: &excluded,
    };
    let cands = build_failover_candidates(&ctx, |_| None);
    assert_eq!(cands.len(), 1);
    assert_eq!(
        cands[0].provider_id,
        "claude-subscription-directsdk-experimental"
    );
    assert_eq!(
        cands[0].model_name, "claude-sonnet-6.9",
        "Must dynamically select newest live catalog model over static descriptor default"
    );
    assert!(!cands[0].fallback_models.is_empty());
}

#[test]
fn test_redundant_post_click_snapshot_deflected_and_screenshot_hysteresis_stable() {
    let mut ledger = CuaEfficiencyLedger::default();
    let before = StateFingerprint {
        url: "https://example.com/form".to_string(),
        combined_hash: "h_before".to_string(),
        controls_hash: "ctrl_before".to_string(),
        element_count: 12,
        ..Default::default()
    };
    let after = StateFingerprint {
        url: "https://example.com/form".to_string(),
        combined_hash: "h_after".to_string(),
        controls_hash: "ctrl_after".to_string(),
        element_count: 13,
        ..Default::default()
    };
    let click_v = evaluate_click_transition_fp(
        &mut ledger,
        "button",
        "Expand",
        None,
        None,
        &before,
        &after,
        1,
        12,
        24,
    );
    assert!(click_v.state_changed);

    // Immediately calling `snapshot` over identical `h_after` must be flagged redundant!
    let snap_v = evaluate_snapshot_novelty(&mut ledger, "h_after", 14);
    assert_eq!(snap_v.outcome_class.as_str(), "wasteful");
    assert!(snap_v.reason.contains("redundant snapshot"));

    let raw_dup = json!({
        "ok": true,
        "url": "https://example.com/form",
        "stateHash": "h_after",
        "interactiveCount": 90,
        "interactiveElements": vec![json!({"somId": 1, "role": "button", "label": "Save"}); 90],
        "textDigest": "Duplicate page text ".repeat(100),
        "transitionVerdict": serde_json::to_value(&snap_v).unwrap()
    });
    let wire = project_cua_tool_output_for_wire("browser_use", &raw_dup);
    assert_eq!(wire["unchangedRedundantSnapshot"], json!(true));
    assert!(wire.get("interactiveElements").is_none());

    // Hysteresis screenshot pruning: 4 screenshots (< trigger 5) -> 0 mutations (KV-cache intact).
    let b64 = "A".repeat(256);
    let mut msgs: Vec<String> = (0..4)
        .map(|i| json!({ "turn": i, "screenshotDataUrl": format!("data:image/jpeg;base64,{b64}") }).to_string())
        .collect();
    let orig = msgs.clone();
    assert_eq!(prune_older_base64_screenshots_with_hysteresis(&mut msgs, 2, 5), 0);
    assert_eq!(msgs, orig);
    msgs.push(json!({ "turn": 4, "screenshotDataUrl": format!("data:image/jpeg;base64,{b64}") }).to_string());
    assert_eq!(prune_older_base64_screenshots_with_hysteresis(&mut msgs, 2, 5), 3);
    assert!(msgs[0].contains("[screenshot_omitted_older_turn]"));
    assert!(msgs[4].contains("data:image/jpeg;base64,"));
}

#[tokio::test]
async fn test_live_codex_models_discovery_step_down_and_streamed_sse_budget_failover() {
    let _guard = oauth_env_test_lock().lock().await;
    let dir = std::env::temp_dir().join(format!("heav3ns-p17-dynamic-{}", now_ms()));
    fs::create_dir_all(&dir).unwrap();
    let acct_path = dir.join("accounts.json");
    let kh_path = dir.join("key_health.json");
    write_single_codex_account(&acct_path, "acct_dyn_1");

    // Mock Anthropic: returns HTTP 200 SSE stream carrying mid-stream `event: error` credit exhaustion!
    let anth_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let anth_port = anth_listener.local_addr().unwrap().port();
    let anth_hits = Arc::new(AtomicUsize::new(0));
    let anth_hits_srv = Arc::clone(&anth_hits);
    let anth_srv = tokio::spawn(async move {
        while let Ok((mut stream, _)) = anth_listener.accept().await {
            let mut buf = [0u8; 32_768];
            let _ = stream.read(&mut buf).await;
            anth_hits_srv.fetch_add(1, Ordering::SeqCst);
            let sse = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"Your credit balance is too low to access the Anthropic API.\"}}\n\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                sse.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    // Mock Codex backend:
    // - GET /backend-api/codex/models returns brand-new future models ["gpt-7.2-codex", "gpt-6.5-codex"]
    // - POST /backend-api/codex/responses returns 404 model_not_found for "gpt-7.2-codex", 200 OK for "gpt-6.5-codex"!
    let codex_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let codex_port = codex_listener.local_addr().unwrap().port();
    let seen_models = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_models_srv = Arc::clone(&seen_models);
    let codex_srv = tokio::spawn(async move {
        while let Ok((mut stream, _)) = codex_listener.accept().await {
            let mut buf = [0u8; 65_536];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let first = req.lines().next().unwrap_or("");
            let resp = if first.starts_with("GET ") && first.contains("/models") {
                let body = json!({
                    "models": [
                        { "slug": "gpt-7.2-codex" },
                        { "slug": "gpt-6.5-codex" }
                    ]
                })
                .to_string();
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            } else {
                let body_part = req.split("\r\n\r\n").nth(1).unwrap_or("");
                let parsed: serde_json::Value = serde_json::from_str(body_part).unwrap_or_default();
                let m = parsed["model"].as_str().unwrap_or("").to_string();
                seen_models_srv.lock().unwrap().push(m.clone());
                if m == "gpt-7.2-codex" {
                    let err = r#"{"error":{"code":"model_not_found","message":"The model gpt-7.2-codex does not exist"}}"#;
                    format!(
                        "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{err}",
                        err.len()
                    )
                } else {
                    let sse = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Dynamic step-down to gpt-6.5-codex succeeded\"}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":50,\"output_tokens\":10}}}\n\n";
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                        sse.len()
                    )
                }
            };
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    std::env::set_var("HEAV3NS_ACCOUNTS_PATH", &acct_path);
    std::env::set_var("HEAV3NS_KEY_HEALTH_PATH", &kh_path);
    std::env::set_var(
        "HEAV3NS_CODEX_BASE_URL",
        format!("http://127.0.0.1:{codex_port}/backend-api/codex"),
    );

    let cfg = AgentConfig {
        provider: "anthropic".to_string(),
        model_name: "claude-sonnet-4.6".to_string(),
        api_endpoint: format!("http://127.0.0.1:{anth_port}/v1"),
        api_key: Some("sk-ant-depleted-p17".to_string()),
        fallback_providers: Vec::new(),
        ..Default::default()
    };
    let engine = AgentEngine::new(
        dir.clone(),
        cfg.clone(),
        Arc::new(HttpProvider::new(
            "anthropic",
            &cfg.api_endpoint,
            cfg.api_key.clone(),
            5_000,
        )),
    );

    let res = engine.tick(EngineTickInput::new("Run live task")).await;
    assert_eq!(res.outcome, EngineTickOutcome::Completed, "resp={}", res.response);
    assert!(res.response.contains("Dynamic step-down to gpt-6.5-codex succeeded"));
    assert_eq!(res.active_model, "gpt-6.5-codex");
    assert_eq!(
        *seen_models.lock().unwrap(),
        vec!["gpt-7.2-codex".to_string(), "gpt-6.5-codex".to_string()],
        "Must probe live /models -> try newest gpt-7.2-codex -> step down on 404 to gpt-6.5-codex"
    );
    let hits_after_turn1 = anth_hits.load(Ordering::SeqCst);
    assert_eq!(hits_after_turn1, 1, "Mid-stream SSE budget error must NOT waste retries on Anthropic");

    // Simulate FULL PROCESS RESTART with the SAME depleted key -> durable KeyHealthStore cooldown
    // must preempt immediately with ZERO HTTP hits to Anthropic!
    let restarted_engine = AgentEngine::new(
        dir.clone(),
        cfg.clone(),
        Arc::new(HttpProvider::new(
            "anthropic",
            &cfg.api_endpoint,
            cfg.api_key.clone(),
            5_000,
        )),
    );
    let res_restart = restarted_engine
        .tick(EngineTickInput::new("Continue after restart"))
        .await;
    assert_eq!(res_restart.outcome, EngineTickOutcome::Completed);
    assert_eq!(
        anth_hits.load(Ordering::SeqCst),
        hits_after_turn1,
        "Restarted engine with SAME depleted key must skip Anthropic via durable cooldown"
    );

    // Swap in a brand-new funded API key -> key-fingerprinted cooldown auto-heals immediately!
    let mut funded_cfg = cfg;
    funded_cfg.api_key = Some("sk-ant-brand-new-funded-key".to_string());
    let healed_engine = AgentEngine::new(
        dir.clone(),
        funded_cfg.clone(),
        Arc::new(HttpProvider::new(
            "anthropic",
            &funded_cfg.api_endpoint,
            funded_cfg.api_key.clone(),
            5_000,
        )),
    );
    assert!(
        !healed_engine.is_provider_key_budget_exhausted("anthropic", funded_cfg.api_key.as_deref()),
        "New funded API key fingerprint MUST auto-heal immediately"
    );

    std::env::remove_var("HEAV3NS_ACCOUNTS_PATH");
    std::env::remove_var("HEAV3NS_KEY_HEALTH_PATH");
    std::env::remove_var("HEAV3NS_CODEX_BASE_URL");
    anth_srv.abort();
    codex_srv.abort();
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_mid_turn_context_overflow_self_heals_via_emergency_compaction() {
    let dir = std::env::temp_dir().join(format!("heav3ns-p17-overflow-{}", now_ms()));
    fs::create_dir_all(&dir).unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = Arc::clone(&hits);
    let req_lens = Arc::new(Mutex::new(Vec::<usize>::new()));
    let req_lens_srv = Arc::clone(&req_lens);
    let srv = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = vec![0u8; 256 * 1024];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            req_lens_srv.lock().unwrap().push(n);
            let h = hits_srv.fetch_add(1, Ordering::SeqCst);
            let resp = if h == 0 {
                let err = r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: maximum context length exceeded"}}"#;
                format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{err}",
                    err.len()
                )
            } else {
                let body = json!({
                    "id": "msg_healed",
                    "type": "message",
                    "role": "assistant",
                    "content": [{ "type": "text", "text": "Self-healed after ContextOverflow compaction" }],
                    "stop_reason": "end_turn",
                    "usage": { "input_tokens": 500, "output_tokens": 12 }
                })
                .to_string();
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            };
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    let cfg = AgentConfig {
        provider: "anthropic".to_string(),
        model_name: "claude-sonnet-4.6".to_string(),
        api_endpoint: format!("http://127.0.0.1:{port}/v1"),
        api_key: Some("sk-ant-ok".to_string()),
        context_window_tokens: 16_000,
        max_output_tokens: 2_048,
        max_tool_rounds: Some(4),
        ..Default::default()
    };
    let engine = AgentEngine::new(
        dir.clone(),
        cfg.clone(),
        Arc::new(HttpProvider::new(
            "anthropic",
            &cfg.api_endpoint,
            cfg.api_key.clone(),
            5_000,
        )),
    );
    // Pre-populate session with 10 heavy CUA rounds so forced compaction measurably shrinks payload.
    {
        let mut sess = engine.session.lock().unwrap();
        sess.add_message(SessionMessage::new(Role::User, "Finish long CUA form"));
        for r in 0..10 {
            let mut a = SessionMessage::new(Role::Assistant, "");
            a.tool_calls = Some(vec![ToolCall {
                id: format!("c_{r}"),
                r#type: "function".to_string(),
                function: ToolCallFunction {
                    name: "browser_use".to_string(),
                    arguments: r#"{"action":"snapshot"}"#.to_string(),
                },
                thought_signature: None,
            }]);
            sess.add_message(a);
            sess.add_message(SessionMessage::tool_result(
                format!("c_{r}"),
                "browser_use",
                json!({
                    "success": true,
                    "output": {
                        "stateHash": format!("h{r}"),
                        "interactiveElements": vec![json!({"somId": 1, "role": "button", "label": "Next"}); 25],
                        "textDigest": "Dense console content ".repeat(60)
                    }
                })
                .to_string(),
            ));
        }
    }

    let res = engine.tick(EngineTickInput::new("Proceed")).await;
    assert_eq!(res.outcome, EngineTickOutcome::Completed, "resp={}", res.response);
    assert!(res.response.contains("Self-healed after ContextOverflow compaction"));
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    let lens = req_lens.lock().unwrap();
    assert!(
        lens[1] < lens[0],
        "Compacted retry payload ({}B) must be smaller than overflowed payload ({}B)",
        lens[1],
        lens[0]
    );

    srv.abort();
    let _ = fs::remove_dir_all(&dir);
}
