// [LAYER: CORE]
//! Pass 16 Zenith Adversarial Verification Suite:
//! - CUA wire snapshot compaction & unchanged `postSnapshot` suppression
//! - KV-cache-preserving hysteresis snapshot folding
//! - Anthropic rolling 4-breakpoint message-level prompt caching
//! - Single-turn multi-round CUA compaction preserving objective & tool-call continuity
//! - CUA-aware adaptive reasoning effort (`low` on routine progress, `high` on stuck/error)
//! - Deterministic `stateHash` liveness fingerprinting (fixing millisecond timing blindness)
//! - Comprehensive budget-exhaustion error classification vs transient RPM rate limits
//! - Live mid-turn (`tools_admitted == true`) API budget exhaustion → auto-discovered ChatGPT/Codex
//!   OAuth failover + sticky route promotion + parent/sibling bot propagation
//! - Multi-account Codex OAuth instant 429 account rotation with zero turn failure
//! - Proactive session metered spend-cap preemption to subscription auth plan.

use crate::core::engine::AgentEngine;
use crate::core::session_store::{SessionCompactor, SessionStore};
use crate::domain::compaction::CompactionPolicy;
use crate::domain::interfaces::{ICodexAccountStore, ILlmProvider};
use crate::domain::pricing_and_taxonomy::{ErrorCategory, ErrorEnvelope};
use crate::domain::provider_failover::{
    build_failover_candidates, resolve_cua_aware_reasoning_effort, AuthPlanFailoverContext,
};
use crate::domain::types::account_types::{ChatGptAccountCredentials, ChatGptAccountStoreData};
use crate::domain::types::meow_schedule::OrchestrationMetrics;
use crate::domain::types::messages::{Role, SessionMessage, ToolCall, ToolCallFunction};
use crate::domain::types::provider_registry::ProviderBillingClass;
use crate::domain::types::runtime::{AgentConfig, EngineTickInput, EngineTickOutcome};
use crate::domain::types::tick_result::ProviderRequest;
use crate::infrastructure::codex_oauth::CodexAccountStore;
use crate::infrastructure::http_provider::HttpProvider;
use crate::infrastructure::wire_dialects::build_anthropic_messages_payload;
use crate::plumbing::cua_context_budget::{
    extract_deterministic_cua_screen_hash, fold_older_cua_snapshots_with_hysteresis,
    is_routine_progressing_cua_tool_slice, project_cua_tool_output_for_wire,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::liveness_guard::{DecisionLivenessGuard, LivenessStepInput, LivenessVerdict};
use crate::plumbing::oauth_pkce::encode_base64url;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Serializes env-var mutating OAuth loopback tests so parallel `cargo test` threads never collide.
pub(crate) fn oauth_env_test_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn mock_jwt(email: &str, account_id: &str, plan: &str) -> String {
    let header = encode_base64url(br#"{"alg":"none"}"#);
    let payload = json!({
        "email": email,
        "exp": 2_000_000_000u64,
        "https://api.openai.com/auth": {
            "chatgpt_account_id": account_id,
            "chatgpt_plan_type": plan
        }
    });
    format!(
        "{header}.{}.sig",
        encode_base64url(payload.to_string().as_bytes())
    )
}

fn sample_heavy_cua_snapshot(page_tag: &str, elem_count: usize) -> Value {
    let elements: Vec<Value> = (1..=elem_count)
        .map(|i| {
            json!({
                "somId": i,
                "id": format!("web-ax-{i}"),
                "role": if i % 3 == 0 { "checkbox" } else { "button" },
                "label": format!("{page_tag} Control {i}"),
                "value": "",
                "bounds": [100 + i * 5, 200 + i * 2, 140, 32],
                "center": [170 + i * 5, 216 + i * 2],
                "focused": false,
                "enabled": i != 7,
                "checked": i % 6 == 0
            })
        })
        .collect();
    json!({
        "backend": "macos_chrome_applescript+ax",
        "ok": true,
        "url": format!("https://play.google.com/console/{page_tag}"),
        "title": format!("Console {page_tag}"),
        "stateHash": format!("hash_{page_tag}"),
        "stateFingerprint": {
            "combinedHash": format!("hash_{page_tag}"),
            "url": format!("https://play.google.com/console/{page_tag}"),
            "elementCount": elem_count,
            "checkedSig": "abc123",
            "textSig": "def456"
        },
        "timingMs": { "frontmost": 1, "resolve": 4, "total": 42 },
        "visitedNodes": 912,
        "cdpDiagnostic": "CHROME_CDP_MODAL_GATED: verbose diagnostic",
        "dispatch": { "ok": true, "eventTag": 1212500822 },
        "efficiency": {
            "totalActions": 12,
            "usefulActions": 12,
            "wastefulActions": 0,
            "noOpStreak": 0,
            "actionEfficiencyPct": 100.0,
            "medianLatencyMs": 38,
            "p95LatencyMs": 64
        },
        "interactiveCount": elem_count,
        "interactiveElements": elements,
        "textDigest": "Alpha beta gamma delta ".repeat(200)
    })
}

fn count_cache_control_blocks(val: &Value) -> usize {
    match val {
        Value::Object(map) => {
            let own = usize::from(map.contains_key("cache_control"));
            own + map.values().map(count_cache_control_blocks).sum::<usize>()
        }
        Value::Array(arr) => arr.iter().map(count_cache_control_blocks).sum(),
        _ => 0,
    }
}

#[test]
fn test_cua_wire_projection_cuts_tokens_and_suppresses_unchanged_post_snapshot() {
    let raw = sample_heavy_cua_snapshot("settings", 90);
    let projected = project_cua_tool_output_for_wire("browser_use", &raw);
    let raw_bytes = raw.to_string().len();
    let proj_bytes = projected.to_string().len();
    assert!(
        proj_bytes * 2 < raw_bytes,
        "Expected >50% CUA wire reduction: raw={raw_bytes}B, projected={proj_bytes}B"
    );
    assert!(projected.get("stateFingerprint").is_none());
    assert!(projected.get("timingMs").is_none());
    assert!(projected.get("dispatch").is_none());
    let els = projected["interactiveElements"].as_array().unwrap();
    assert_eq!(els.len(), 90);
    assert!(els[0].get("id").is_none());
    assert!(els[0].get("bounds").is_none());
    assert!(els[0].get("focused").is_none());
    assert!(els[0].get("enabled").is_none());
    assert_eq!(els[6]["enabled"], json!(false));

    // Unchanged postSnapshot on no-op click must collapse to tiny marker.
    let mut noop_click = json!({
        "ok": true,
        "action": "click",
        "stateHash": "same_hash",
        "transitionVerdict": { "stateChanged": false, "outcomeClass": "wasteful" },
        "postSnapshot": sample_heavy_cua_snapshot("unchanged", 80),
    });
    noop_click["postSnapshot"]["stateHash"] = json!("same_hash");
    let proj_noop = project_cua_tool_output_for_wire("browser_use", &noop_click);
    assert_eq!(proj_noop["postSnapshot"]["unchanged"], json!(true));
    assert!(proj_noop["postSnapshot"].get("interactiveElements").is_none());
}

#[test]
fn test_cua_hysteresis_snapshot_folding_preserves_kv_cache_then_folds_batch() {
    let mut contents: Vec<String> = (0..5)
        .map(|i| {
            json!({
                "success": true,
                "output": project_cua_tool_output_for_wire("browser_use", &sample_heavy_cua_snapshot(&format!("p{i}"), 40))
            })
            .to_string()
        })
        .collect();
    let snapshot_before = contents.clone();
    // Below trigger (5 < 6): ZERO mutation so KV-cache prefix remains 100% byte-identical!
    assert_eq!(fold_older_cua_snapshots_with_hysteresis(&mut contents, 2, 6), 0);
    assert_eq!(contents, snapshot_before);

    // 6th snapshot crosses hysteresis threshold: folds oldest 4 in ONE batch, keeps newest 2 intact!
    contents.push(
        json!({
            "success": true,
            "output": project_cua_tool_output_for_wire("browser_use", &sample_heavy_cua_snapshot("p5", 40))
        })
        .to_string(),
    );
    let folded = fold_older_cua_snapshots_with_hysteresis(&mut contents, 2, 6);
    assert_eq!(folded, 4);
    for old in &contents[..4] {
        assert!(old.contains("\"cuaSnapshotFolded\":true"));
        assert!(!old.contains("\"interactiveElements\""));
    }
    for recent in &contents[4..] {
        assert!(recent.contains("\"interactiveElements\""));
    }
}

#[test]
fn test_anthropic_rolling_message_cache_control_respects_4_breakpoint_cap() {
    let mut msgs = vec![SessionMessage::new(Role::System, "You are a CUA operator.")];
    for r in 0..5 {
        msgs.push(SessionMessage::new(Role::User, format!("Step {r} context")));
        let mut asst = SessionMessage::new(Role::Assistant, format!("Executing step {r}"));
        asst.tool_calls = Some(vec![ToolCall {
            id: format!("tc_{r}"),
            r#type: "function".to_string(),
            function: ToolCallFunction {
                name: "browser_use".to_string(),
                arguments: r#"{"action":"click","som_id":1}"#.to_string(),
            },
            thought_signature: None,
        }]);
        msgs.push(asst);
        msgs.push(SessionMessage::tool_result(
            format!("tc_{r}"),
            "browser_use",
            r#"{"success":true,"output":{"ok":true}}"#,
        ));
    }
    let req = ProviderRequest {
        model: "claude-sonnet-4.6".to_string(),
        messages: msgs,
        tools: vec![json!({
            "type": "function",
            "function": {
                "name": "browser_use",
                "description": "Browser CUA",
                "parameters": { "type": "object", "properties": {} }
            }
        })],
        max_tokens: 4096,
        temperature: 0.0,
        reasoning_effort: None,
        prompt_cache_key: None,
    };
    let payload = build_anthropic_messages_payload("anthropic", "https://api.anthropic.com/v1", &req);
    let total_breakpoints = count_cache_control_blocks(&payload);
    assert_eq!(
        total_breakpoints, 4,
        "Anthropic payload must use all 4 breakpoints (system + tools + 2 rolling message breakpoints)"
    );
    let msg_breakpoints = count_cache_control_blocks(&payload["messages"]);
    assert_eq!(msg_breakpoints, 2);
}

#[test]
fn test_single_turn_multi_round_cua_compaction_preserves_objective_and_tool_pairs() {
    let mut store = SessionStore::new("cua-long", std::env::temp_dir(), None);
    store.add_message(SessionMessage::new(Role::System, "System prompt"));
    store.add_message(SessionMessage::new(
        Role::User,
        "Complete all 15 Play Console data safety checkboxes.",
    ));
    for r in 0..16 {
        let mut asst = SessionMessage::new(Role::Assistant, "");
        asst.tool_calls = Some(vec![ToolCall {
            id: format!("call_{r}"),
            r#type: "function".to_string(),
            function: ToolCallFunction {
                name: "browser_use".to_string(),
                arguments: format!(r#"{{"action":"click","som_id":{}}}"#, r + 1),
            },
            thought_signature: None,
        }]);
        store.add_message(asst);
        store.add_message(SessionMessage::tool_result(
            format!("call_{r}"),
            "browser_use",
            format!("{{\"round\":{r},\"payload\":\"{}\"}}", "x".repeat(2_000)),
        ));
    }

    let compactor = SessionCompactor::default();
    let report = store.compact_session(
        &compactor,
        &CompactionPolicy {
            max_messages: Some(14),
            trigger_input_tokens: Some(3_000),
            target_input_tokens: Some(4_000),
            preserve_recent_turns: 3,
            ..Default::default()
        },
    );
    assert!(report.compacted, "Single-turn multi-round CUA session MUST compact");
    assert!(report.output_tokens < report.input_tokens);
    let msgs = store.messages();
    assert!(msgs
        .iter()
        .any(|m| m.role == Role::User && m.content.contains("Play Console data safety")));
    assert!(msgs.iter().any(SessionCompactor::is_checkpoint));
    // Verify every surviving Assistant tool_call has its matching Role::Tool immediately after.
    for (idx, m) in msgs.iter().enumerate() {
        if let Some(calls) = m.tool_calls.as_ref().filter(|c| !c.is_empty()) {
            let next = msgs.get(idx + 1).expect("matching tool result");
            assert_eq!(next.role, Role::Tool);
            assert_eq!(next.tool_call_id.as_deref(), Some(calls[0].id.as_str()));
        }
    }
}

#[test]
fn test_cua_aware_reasoning_and_deterministic_liveness_hash() {
    // Routine CUA click even when webpage textDigest mentions "Error rate: 0.01%" -> steps down to "low"!
    let routine_ok = r#"{"success":true,"output":{"ok":true,"textDigest":"Dashboard Error rate: 0.01%","transitionVerdict":{"stateChanged":true,"outcomeClass":"useful"}}}"#;
    assert!(is_routine_progressing_cua_tool_slice(&[(
        "browser_use",
        routine_ok
    )]));
    assert_eq!(
        resolve_cua_aware_reasoning_effort(None, "Check all checkboxes", 15, false, true),
        "low"
    );
    // Stuck / no-op click escalates back to "high"!
    let stuck_noop = r#"{"success":true,"output":{"ok":true,"transitionVerdict":{"stateChanged":false,"outcomeClass":"wasteful"}}}"#;
    assert!(!is_routine_progressing_cua_tool_slice(&[(
        "browser_use",
        stuck_noop
    )]));
    assert_eq!(
        resolve_cua_aware_reasoning_effort(None, "Check all checkboxes", 15, false, false),
        "high"
    );
    // Explicit override always honored.
    assert_eq!(
        resolve_cua_aware_reasoning_effort(Some("xhigh"), "Click next", 15, false, true),
        "xhigh"
    );

    // Deterministic screen hash ignores millisecond timing jitter so DecisionLivenessGuard fires!
    let out1 = json!({
        "stateHash": "same_screen_fp",
        "timingMs": { "total": 41 },
        "efficiency": { "medianLatencyMs": 41, "totalActions": 5 },
        "transitionVerdict": { "stateChanged": false }
    });
    let out2 = json!({
        "stateHash": "same_screen_fp",
        "timingMs": { "total": 99 },
        "efficiency": { "medianLatencyMs": 70, "totalActions": 6 },
        "transitionVerdict": { "stateChanged": false }
    });
    let h1 = extract_deterministic_cua_screen_hash(&out1);
    let h2 = extract_deterministic_cua_screen_hash(&out2);
    assert_eq!(h1, h2);
    let mut guard = DecisionLivenessGuard::default();
    let mut detected = false;
    for tick in 1..=6 {
        let v = guard.record_step(&LivenessStepInput {
            app: "Google Chrome".to_string(),
            window: "Console".to_string(),
            action: "click".to_string(),
            x: Some(320.0),
            y: Some(440.0),
            screen_hash: h1,
            tick,
        });
        if matches!(v, LivenessVerdict::CycleDetected { .. }) {
            detected = true;
            break;
        }
    }
    assert!(detected, "DecisionLivenessGuard must detect stuck CUA clicks with varying timingMs");
}

#[test]
fn test_budget_exhaustion_taxonomy_and_auth_plan_discovery() {
    for (status, body) in [
        (402, r#"{"error":"insufficient credits"}"#),
        (400, r#"{"error":{"message":"Your credit balance is too low to access the Anthropic API."}}"#),
        (429, r#"{"error":{"code":"insufficient_quota","message":"You exceeded your current quota"}}"#),
        (403, r#"{"error":{"message":"monthly spending limit reached"}}"#),
        (429, r#"{"error":{"status":"RESOURCE_EXHAUSTED","message":"Quota exceeded, limit: 0 on billing plan"}}"#),
    ] {
        let env = ErrorEnvelope::classify_http(status, body, true);
        assert_eq!(env.category, ErrorCategory::Budget, "status={status} body={body}");
    }
    let transient = ErrorEnvelope::classify_http(
        429,
        r#"{"error":{"type":"rate_limit_error","message":"Rate limit reached for requests per min (RPM)"}}"#,
        true,
    );
    assert_eq!(transient.category, ErrorCategory::RateLimit);

    // Auto-discovery finds connected Codex OAuth even when `fallback_providers` is empty and no OPENAI_API_KEY exists!
    let keys = BTreeMap::new();
    let eps = BTreeMap::new();
    let excluded = BTreeSet::new();
    let catalog = crate::domain::types::model_catalog::ModelPricingCatalog::embedded_baseline();
    let live_codex = vec!["gpt-5.4".to_string()];
    let ctx = AuthPlanFailoverContext {
        active_provider: "anthropic",
        active_model: "claude-sonnet-4.6",
        trigger_category: ErrorCategory::Budget,
        configured_fallbacks: &[],
        provider_keys: &keys,
        provider_endpoints: &eps,
        has_codex_oauth_account: true,
        has_ready_codex_oauth_account: true,
        codex_fallback_model_override: None,
        live_codex_models: &live_codex,
        has_xai_oauth_account: false,
        has_ready_xai_oauth_account: false,
        live_xai_models: &[],
        live_ollama_models: &[],
        catalog: &catalog,
        excluded_providers: &excluded,
    };
    let cands = build_failover_candidates(&ctx, |_| None);
    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].provider_id, "openai-codex");
    assert_eq!(cands[0].model_name, "gpt-5.4");
    assert!(cands[0].api_key.is_none());
    assert!(cands[0].uses_codex_oauth);
    assert_eq!(cands[0].billing_class, ProviderBillingClass::Subscription);

    // Switching from depleted `openai` (sk-proj-depleted) to `openai-codex` MUST NOT inherit the depleted API key!
    let mut oai_keys = BTreeMap::new();
    oai_keys.insert("openai".to_string(), "sk-proj-depleted".to_string());
    let ctx_oai = AuthPlanFailoverContext {
        active_provider: "openai",
        active_model: "gpt-5.4-mini",
        trigger_category: ErrorCategory::Budget,
        configured_fallbacks: &["openai-codex".to_string()],
        provider_keys: &oai_keys,
        provider_endpoints: &eps,
        has_codex_oauth_account: true,
        has_ready_codex_oauth_account: true,
        codex_fallback_model_override: None,
        live_codex_models: &[],
        has_xai_oauth_account: false,
        has_ready_xai_oauth_account: false,
        live_xai_models: &[],
        live_ollama_models: &[],
        catalog: &catalog,
        excluded_providers: &excluded,
    };
    let cands_oai = build_failover_candidates(&ctx_oai, |k| {
        (k == "OPENAI_API_KEY").then(|| "sk-proj-depleted".to_string())
    });
    assert_eq!(cands_oai[0].provider_id, "openai-codex");
    assert_eq!(cands_oai[0].model_name, "gpt-5.4-mini");
    assert!(
        cands_oai[0].api_key.is_none(),
        "Codex OAuth failover MUST NOT inherit depleted OPENAI_API_KEY"
    );
    assert!(cands_oai[0].uses_codex_oauth);
}

#[tokio::test]
async fn test_mid_turn_budget_exhaustion_auto_fails_over_to_codex_oauth_and_promotes_sticky_route() {
    let _guard = oauth_env_test_lock().lock().await;
    let dir = std::env::temp_dir().join(format!("heav3ns-budget-failover-{}", now_ms()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("notes.txt"), "sentinel-value-42\n").unwrap();
    let acct_path = dir.join("accounts.json");
    let store = CodexAccountStore::at_path(&acct_path);
    store
        .save_accounts_store(&ChatGptAccountStoreData {
            version: 1,
            active_id: Some("acct_codex_1".to_string()),
            auto_switch: true,
            accounts: vec![ChatGptAccountCredentials {
                id: "acct_codex_1".to_string(),
                label: "codex-pro".to_string(),
                email: Some("pilot@example.com".to_string()),
                plan_type: Some("pro".to_string()),
                account_id: Some("acct_codex_1".to_string()),
                access_token: mock_jwt("pilot@example.com", "acct_codex_1", "pro"),
                refresh_token: Some("rt_live".to_string()),
                id_token: None,
                expires_at_ms: Some(now_ms() + 3_600_000),
                limited_until_ms: None,
                limit_estimated: false,
                updated_at_ms: now_ms(),
            }],
        })
        .unwrap();

    // Mock Anthropic server: Round 0 returns tool_use; Round 1 returns HTTP 400 credit balance exhausted!
    let anth_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let anth_port = anth_listener.local_addr().unwrap().port();
    let anth_hits = Arc::new(AtomicUsize::new(0));
    let anth_hits_srv = Arc::clone(&anth_hits);
    let anth_srv = tokio::spawn(async move {
        while let Ok((mut stream, _)) = anth_listener.accept().await {
            let mut buf = [0u8; 32_768];
            let _ = stream.read(&mut buf).await;
            let hit = anth_hits_srv.fetch_add(1, Ordering::SeqCst);
            let resp = if hit == 0 {
                let body = json!({
                    "id": "msg_1",
                    "type": "message",
                    "role": "assistant",
                    "content": [{
                        "type": "tool_use",
                        "id": "toolu_1",
                        "name": "read_file",
                        "input": { "path": "notes.txt" }
                    }],
                    "stop_reason": "tool_use",
                    "usage": { "input_tokens": 120, "output_tokens": 30 }
                })
                .to_string();
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            } else {
                let body = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API."}}"#;
                format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            };
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    // Mock Codex OAuth Responses server: receives rescued Round 1 + sticky Turn 2!
    let codex_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let codex_port = codex_listener.local_addr().unwrap().port();
    let codex_hits = Arc::new(AtomicUsize::new(0));
    let codex_hits_srv = Arc::clone(&codex_hits);
    let seen_bodies = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_bodies_srv = Arc::clone(&seen_bodies);
    let codex_srv = tokio::spawn(async move {
        while let Ok((mut stream, _)) = codex_listener.accept().await {
            let mut buf = [0u8; 65_536];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let req_text = String::from_utf8_lossy(&buf[..n]).into_owned();
            assert!(
                req_text.to_ascii_lowercase().contains("chatgpt-account-id: acct_codex_1"),
                "Codex OAuth failover must include ChatGPT-Account-ID header"
            );
            let first_line = req_text.lines().next().unwrap_or("");
            if first_line.starts_with("GET ") && first_line.contains("/models") {
                let body = r#"{"models":[{"slug":"gpt-5.4"}]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                continue;
            }
            seen_bodies_srv.lock().unwrap().push(req_text);
            let hit = codex_hits_srv.fetch_add(1, Ordering::SeqCst);
            let msg = if hit == 0 {
                "Rescued mid-turn on Codex OAuth: sentinel-value-42"
            } else {
                "Turn 2 continued directly on Codex OAuth"
            };
            let sse = format!(
                "event: response.output_text.delta\ndata: {{\"type\":\"response.output_text.delta\",\"delta\":\"{msg}\"}}\n\nevent: response.completed\ndata: {{\"type\":\"response.completed\",\"response\":{{\"usage\":{{\"input_tokens\":80,\"output_tokens\":12}}}}}}\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                sse.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    std::env::set_var("HEAV3NS_ACCOUNTS_PATH", &acct_path);
    std::env::set_var("HEAV3NS_KEY_HEALTH_PATH", dir.join("key_health.json"));
    std::env::set_var(
        "HEAV3NS_CODEX_BASE_URL",
        format!("http://127.0.0.1:{codex_port}/backend-api/codex"),
    );

    let mut cfg = AgentConfig {
        provider: "anthropic".to_string(),
        model_name: "claude-sonnet-4.6".to_string(),
        api_endpoint: format!("http://127.0.0.1:{anth_port}/v1"),
        api_key: Some("sk-ant-api-depleted".to_string()),
        fallback_providers: Vec::new(), // EMPTY! Must auto-discover connected Codex OAuth!
        max_tool_rounds: Some(6),
        ..Default::default()
    };
    cfg.provider_keys
        .insert("anthropic".to_string(), "sk-ant-api-depleted".to_string());
    let http_provider = Arc::new(HttpProvider::new(
        "anthropic",
        &cfg.api_endpoint,
        cfg.api_key.clone(),
        5_000,
    ));
    let engine = AgentEngine::new(dir.clone(), cfg.clone(), http_provider);
    let parent_engine = AgentEngine::new(
        dir.clone(),
        cfg,
        Arc::new(HttpProvider::new(
            "anthropic",
            format!("http://127.0.0.1:{anth_port}/v1"),
            Some("sk-ant-api-depleted".to_string()),
            5_000,
        )),
    );

    // Turn 1: Round 0 executes tool_use (`tools_admitted == true`); Round 1 hits Anthropic credit limit -> auto-rescues on Codex!
    let res1 = engine
        .tick(EngineTickInput::new("Read notes.txt and report its value"))
        .await;
    assert_eq!(res1.outcome, EngineTickOutcome::Completed, "resp={}", res1.response);
    assert!(res1.response.contains("Rescued mid-turn on Codex OAuth"));
    assert!(
        crate::domain::pricing_and_taxonomy::is_codex_oauth_compatible_model(&res1.active_model),
        "expected Codex-compatible dynamic model, got {}",
        res1.active_model
    );
    assert_eq!(engine.config_snapshot().provider, "openai-codex");
    assert!(engine.failover_state.is_exhausted("anthropic"));
    let receipt = res1.receipt.expect("turn receipt");
    let orch_m = receipt.orchestration.as_ref().expect("orchestration metrics");
    assert!(orch_m.provider_failover_triggered);
    assert_eq!(orch_m.failed_primary_provider.as_deref(), Some("anthropic"));
    assert_eq!(anth_hits.load(Ordering::SeqCst), 2);
    assert_eq!(codex_hits.load(Ordering::SeqCst), 1);

    // Turn 2: Sticky promotion means Anthropic is NEVER hit again!
    let res2 = engine.tick(EngineTickInput::new("Confirm status")).await;
    assert_eq!(res2.outcome, EngineTickOutcome::Completed);
    assert!(res2.response.contains("Turn 2 continued directly on Codex OAuth"));
    assert_eq!(anth_hits.load(Ordering::SeqCst), 2, "Depleted Anthropic must NOT be re-hit on Turn 2");
    assert_eq!(codex_hits.load(Ordering::SeqCst), 2);

    // Verify parent propagation when child engine shares failover state:
    parent_engine
        .failover_state
        .mark_exhausted("anthropic", "shared_budget_exhausted");
    assert!(parent_engine.sync_promoted_route_from(&engine));
    assert_eq!(parent_engine.config_snapshot().provider, "openai-codex");

    // Verify proactive spend-cap preemption switches to Codex OAuth BEFORE sending another metered request!
    let mut cap_cfg = AgentConfig {
        provider: "anthropic".to_string(),
        model_name: "claude-sonnet-4.6".to_string(),
        max_session_spend_usd: Some(5.0),
        ..Default::default()
    };
    cap_cfg.fallback_providers.clear();
    let cap_engine = AgentEngine::new(
        dir.clone(),
        cap_cfg.clone(),
        Arc::new(HttpProvider::new(
            "anthropic",
            format!("http://127.0.0.1:{anth_port}/v1"),
            Some("sk-ant-api-cap".to_string()),
            5_000,
        )),
    );
    cap_engine.failover_state.record_metered_usd(5.50);
    let mut model = cap_cfg.model_name.clone();
    let mut is_fb = false;
    let mut route = None;
    let mut orch = OrchestrationMetrics::default();
    assert!(cap_engine.maybe_preempt_on_spend_cap(
        &cap_cfg,
        &mut model,
        &mut is_fb,
        &mut route,
        &None,
        now_ms(),
        &mut orch,
    ).await);
    assert!(
        crate::domain::pricing_and_taxonomy::is_codex_oauth_compatible_model(&model),
        "expected Codex-compatible dynamic model, got {model}"
    );
    assert!(is_fb);
    assert_eq!(cap_engine.config_snapshot().provider, "openai-codex");

    std::env::remove_var("HEAV3NS_ACCOUNTS_PATH");
    std::env::remove_var("HEAV3NS_KEY_HEALTH_PATH");
    std::env::remove_var("HEAV3NS_CODEX_BASE_URL");
    anth_srv.abort();
    codex_srv.abort();
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_codex_oauth_multi_account_429_instant_rotation_succeeds_in_single_call() {
    let _guard = oauth_env_test_lock().lock().await;
    let dir = std::env::temp_dir().join(format!("heav3ns-codex-rotate-{}", now_ms()));
    fs::create_dir_all(&dir).unwrap();
    let acct_path = dir.join("accounts.json");
    let store = CodexAccountStore::at_path(&acct_path);
    store
        .save_accounts_store(&ChatGptAccountStoreData {
            version: 1,
            active_id: Some("acct_1".to_string()),
            auto_switch: true,
            accounts: vec![
                ChatGptAccountCredentials {
                    id: "acct_1".to_string(),
                    label: "primary".to_string(),
                    email: Some("a@example.com".to_string()),
                    plan_type: Some("pro".to_string()),
                    account_id: Some("acct_1".to_string()),
                    access_token: "tok_1_rate_limited".to_string(),
                    refresh_token: None,
                    id_token: None,
                    expires_at_ms: Some(now_ms() + 3_600_000),
                    limited_until_ms: None,
                    limit_estimated: false,
                    updated_at_ms: now_ms(),
                },
                ChatGptAccountCredentials {
                    id: "acct_2".to_string(),
                    label: "backup".to_string(),
                    email: Some("b@example.com".to_string()),
                    plan_type: Some("pro".to_string()),
                    account_id: Some("acct_2".to_string()),
                    access_token: "tok_2_healthy".to_string(),
                    refresh_token: None,
                    id_token: None,
                    expires_at_ms: Some(now_ms() + 3_600_000),
                    limited_until_ms: None,
                    limit_estimated: false,
                    updated_at_ms: now_ms(),
                },
            ],
        })
        .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 16_384];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let resp = if req.contains("Bearer tok_1_rate_limited") {
                let body = r#"{"error":"rate_limit_exceeded"}"#;
                format!(
                    "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 120\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            } else {
                assert!(req.contains("Bearer tok_2_healthy"));
                let sse = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Rotated to acct_2 instantly\"}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":20,\"output_tokens\":6}}}\n\n";
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                    sse.len()
                )
            };
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    std::env::set_var("HEAV3NS_ACCOUNTS_PATH", &acct_path);
    std::env::set_var(
        "HEAV3NS_CODEX_BASE_URL",
        format!("http://127.0.0.1:{port}/backend-api/codex"),
    );

    let provider = HttpProvider::new("openai-codex", "https://api.openai.com/v1", None, 5_000);
    let res = provider
        .complete(
            ProviderRequest {
                model: "gpt-5.4".to_string(),
                messages: vec![SessionMessage::new(Role::User, "hello")],
                tools: Vec::new(),
                max_tokens: 128,
                temperature: 0.0,
                reasoning_effort: None,
                prompt_cache_key: None,
            },
            None,
        )
        .await
        .expect("429 on acct_1 must immediately rotate to acct_2 and succeed");
    assert_eq!(res.content.as_deref(), Some("Rotated to acct_2 instantly"));
    assert_eq!(store.active_account_id().as_deref(), Some("acct_2"));

    std::env::remove_var("HEAV3NS_ACCOUNTS_PATH");
    std::env::remove_var("HEAV3NS_CODEX_BASE_URL");
    srv.abort();
    let _ = fs::remove_dir_all(&dir);
}
