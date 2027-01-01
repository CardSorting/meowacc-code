// [LAYER: CORE]
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::core::engine::AgentEngine;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::memory::MemoryStore;
use crate::domain::provider_failover::{build_failover_candidates, AuthPlanFailoverContext};
use crate::domain::types::bot_types::{BotHierarchyTier, BotProfile};
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::model_catalog::ModelPricingCatalog;
use crate::domain::types::provider_registry::{
    canonicalize_provider_id, lookup_provider_descriptor, resolve_provider_route,
    ProviderBillingClass, WireDialect,
};
use crate::domain::types::runtime::{AgentConfig, ExecutionPosture};
use crate::domain::ErrorCategory;
use crate::domain::types::tick_result::ProviderRequest;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::oauth_pkce::{
    build_xai_authorize_url, encode_base64url, is_xai_oauth_compatible_model,
    is_xai_reasoning_model, normalize_xai_model_id,
};

struct EnvResetGuard(Vec<(&'static str, Option<String>)>);

impl EnvResetGuard {
    fn capture(keys: &[&'static str]) -> Self {
        let saved = keys
            .iter()
            .map(|&k| (k, std::env::var(k).ok()))
            .collect();
        Self(saved)
    }

    fn set(&self, key: &'static str, val: impl AsRef<std::ffi::OsStr>) {
        std::env::set_var(key, val);
    }
}

impl Drop for EnvResetGuard {
    fn drop(&mut self) {
        for (k, prev) in &self.0 {
            match prev {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
}

fn sample_xai_jwt(sub: &str, email: &str) -> String {
    let header = encode_base64url(br#"{"alg":"none"}"#);
    let payload = json!({
        "sub": sub,
        "email": email,
        "exp": 2_000_000_000u64,
    });
    let body = encode_base64url(payload.to_string().as_bytes());
    format!("{header}.{body}.sig")
}

#[test]
fn test_xai_oauth_pkce_aliases_catalog_and_failover_isolation() {
    let url = build_xai_authorize_url(
        "https://auth.x.ai/oauth2/authorize",
        "b1a00492-073a-47ea-816f-4c329264a828",
        "http://127.0.0.1:56121/callback",
        "openid profile email offline_access grok-cli:access api:access conversations:read conversations:write",
        "ch-1",
        "st-1",
        "nn-1",
    );
    assert!(url.starts_with("https://auth.x.ai/oauth2/authorize?"));
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains("nonce=nn-1"));
    assert!(!url.contains("plan="));

    assert_eq!(canonicalize_provider_id("xai-oauth"), "xai-auth");
    assert_eq!(canonicalize_provider_id("supergrok"), "xai-auth");
    assert_eq!(canonicalize_provider_id("xai"), "xai");
    assert_eq!(normalize_xai_model_id("grok-4.6[reasoning=high]"), "grok-4.6");
    assert!(!is_xai_reasoning_model("grok-4.3"));
    assert!(is_xai_reasoning_model("grok-4.6"));
    assert!(is_xai_oauth_compatible_model("grok-4.6"));
    assert!(!is_xai_oauth_compatible_model("claude-sonnet-4.6"));

    let desc = lookup_provider_descriptor("xai-auth").expect("xai-auth descriptor");
    assert_eq!(desc.wire_dialect, WireDialect::OpenAiResponses);
    assert_eq!(desc.billing_class, ProviderBillingClass::Subscription);
    assert!(desc.requires_api_key);
    assert_eq!(desc.responses_profile, Some("xai_oauth"));

    let mut xai_keys = BTreeMap::new();
    xai_keys.insert("xai".to_string(), "xai-metered-secret".to_string());
    let eps = BTreeMap::new();
    let excluded = BTreeSet::new();
    let catalog = ModelPricingCatalog::embedded_baseline();
    let live_xai = vec!["grok-4.7".to_string(), "grok-4.6".to_string()];
    let ctx = AuthPlanFailoverContext {
        active_provider: "xai",
        active_model: "grok-4.7",
        trigger_category: ErrorCategory::Budget,
        configured_fallbacks: &[],
        provider_keys: &xai_keys,
        provider_endpoints: &eps,
        has_codex_oauth_account: false,
        has_ready_codex_oauth_account: false,
        codex_fallback_model_override: None,
        live_codex_models: &[],
        has_xai_oauth_account: true,
        has_ready_xai_oauth_account: true,
        live_xai_models: &live_xai,
        live_ollama_models: &[],
        catalog: &catalog,
        excluded_providers: &excluded,
    };
    let cands = build_failover_candidates(&ctx, |_| None);
    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].provider_id, "xai-auth");
    assert!(cands[0].uses_xai_oauth);
    assert!(cands[0].api_key.is_none());
    assert_eq!(cands[0].api_endpoint, "https://cli-chat-proxy.grok.com/v1");
    assert_eq!(cands[0].billing_class, ProviderBillingClass::Subscription);
}

#[tokio::test]
async fn test_xai_oauth_import_grok_cli_responses_refresh_and_models_v2_e2e() {
    let _env_lock = crate::core::cua_cost_and_failover_zenith_tests::oauth_env_test_lock()
        .lock()
        .await;
    crate::ensure_core_runtime();

    let dir = std::env::temp_dir().join(format!("heav3ns-xai-oauth-e2e-{}", now_ms()));
    let _ = fs::create_dir_all(&dir);
    let acct_path = dir.join("xai-accounts.json");
    let cli_auth_path = dir.join("grok-auth.json");

    let initial_jwt = sample_xai_jwt("user_grok_1", "pilot@x.ai");
    let cli_json = json!({
        "https://auth.x.ai::b1a00492-073a-47ea-816f-4c329264a828": {
            "accessToken": initial_jwt,
            "refreshToken": "xai_rt_init",
            "expiresAt": 4_102_444_800_000u64,
            "tokenType": "Bearer"
        }
    });
    fs::write(&cli_auth_path, serde_json::to_string_pretty(&cli_json).unwrap()).unwrap();

    let fresh_jwt = sample_xai_jwt("user_grok_fresh", "pilot@x.ai");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let captured_bodies: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_for_srv = Arc::clone(&captured_bodies);
    let init_for_srv = initial_jwt.clone();
    let fresh_for_srv = fresh_jwt.clone();

    let srv = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 16384];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let first_line = req.lines().next().unwrap_or("");
            if first_line.contains("/oauth2/token") {
                let body = json!({
                    "access_token": fresh_for_srv,
                    "refresh_token": "xai_rt_rotated",
                    "expires_in": 3600
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            } else if first_line.contains("/v1/models-v2") {
                let low = req.to_ascii_lowercase();
                assert!(low.contains("x-xai-token-auth: xai-grok-cli"));
                let body = json!({
                    "data": [
                        { "id": "grok-4.6", "apiBackend": "responses" },
                        { "id": "grok-build", "apiBackend": "responses" },
                        { "id": "grok-hidden", "hidden": true, "apiBackend": "responses" },
                        { "id": "grok-chat-only", "apiBackend": "chat" }
                    ]
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            } else if req.contains(&format!("Bearer {init_for_srv}")) {
                let body = r#"{"error":"token revoked"}"#;
                let resp = format!(
                    "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            } else {
                let low = req.to_ascii_lowercase();
                assert!(low.contains("x-xai-token-auth: xai-grok-cli"));
                assert!(low.contains("x-authenticateresponse: authenticate-response"));
                assert!(low.contains("x-grok-client-identifier:"));
                assert!(low.contains("x-grok-client-version:"));
                if let Some((_, raw_body)) = req.split_once("\r\n\r\n") {
                    if let Ok(val) = serde_json::from_str::<Value>(raw_body) {
                        captured_for_srv.lock().unwrap().push(val);
                    }
                }
                let sse = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Grok OAuth E2E OK\"}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":12,\"output_tokens\":5}}}\n\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                    sse.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        }
    });

    let guard = EnvResetGuard::capture(&[
        "HEAV3NS_XAI_ACCOUNTS_PATH",
        "HEAV3NS_GROK_CLI_AUTH_PATH",
        "HEAV3NS_XAI_TOKEN_URL",
        "HEAV3NS_XAI_CLI_BASE_URL",
    ]);
    guard.set("HEAV3NS_XAI_ACCOUNTS_PATH", &acct_path);
    guard.set("HEAV3NS_GROK_CLI_AUTH_PATH", &cli_auth_path);
    guard.set(
        "HEAV3NS_XAI_TOKEN_URL",
        format!("http://127.0.0.1:{port}/oauth2/token"),
    );
    guard.set(
        "HEAV3NS_XAI_CLI_BASE_URL",
        format!("http://127.0.0.1:{port}/v1"),
    );

    let store = core_runtime().create_xai_account_store();
    let imported = store
        .import_grok_cli_async()
        .await
        .expect("import ~/.grok/auth.json");
    assert_eq!(imported["saved"], json!(true));
    assert!(store.has_active_account());

    let discovered = store.discover_live_models_async().await;
    assert_eq!(
        discovered,
        vec!["grok-4.6".to_string(), "grok-build".to_string()]
    );

    let provider = core_runtime().create_http_provider(
        "xai-auth".to_string(),
        "https://cli-chat-proxy.grok.com/v1".to_string(),
        None,
        5_000,
        Some(WireDialect::OpenAiResponses),
        false,
    );
    let req = ProviderRequest {
        model: "grok-4.5".to_string(),
        messages: vec![SessionMessage::new(Role::User, "hello grok")],
        tools: Vec::new(),
        temperature: 0.7,
        max_tokens: 128,
        reasoning_effort: Some("xhigh".to_string()),
        prompt_cache_key: None,
    };
    let res = provider.complete(req, None).await.expect("401 refresh + retry");
    assert_eq!(res.content.as_deref(), Some("Grok OAuth E2E OK"));

    let bodies = captured_bodies.lock().unwrap();
    let last_body = bodies.last().expect("captured responses body");
    assert_eq!(last_body["store"], json!(false));
    assert_eq!(last_body["include"], json!(["reasoning.encrypted_content"]));
    assert!(last_body.get("temperature").is_none());
    // grok-4.5 caps xhigh -> high and omits summary:auto for xai_oauth
    assert_eq!(last_body["reasoning"]["effort"], json!("high"));
    assert!(last_body["reasoning"].get("summary").is_none());

    drop(guard);
    srv.abort();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_fork_for_bot_assigns_dedicated_xai_driver_for_computer_use_bot() {
    crate::ensure_core_runtime();
    let dir = std::env::temp_dir().join(format!("heav3ns-xai-bot-lane-{}", now_ms()));
    let _ = fs::create_dir_all(&dir);
    let rt = core_runtime();
    let route = resolve_provider_route(
        "openai-codex",
        None,
        None,
        None,
        None,
        None,
        None,
        &BTreeMap::new(),
        &BTreeMap::new(),
        |_| None,
    );
    let parent_provider = rt.create_http_provider(
        route.provider_id.clone(),
        route.api_endpoint.clone(),
        None,
        5_000,
        Some(route.wire_dialect),
        false,
    );
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    let mut cfg = AgentConfig {
        provider: "openai-codex".to_string(),
        model_name: "gpt-6.3-astra".to_string(),
        api_endpoint: route.api_endpoint,
        ..Default::default()
    };
    cfg.provider_keys
        .insert("openai".to_string(), "sk-parent-only".to_string());
    let parent = AgentEngine::with_shared_substrate(
        dir.clone(),
        cfg,
        parent_provider,
        memory,
        tools,
    );

    let computer_bot = BotProfile {
        id: "desktop-automator".to_string(),
        name: "Desktop Automator".to_string(),
        role: "Computer Use Driver".to_string(),
        system_prompt: "Operate macOS safely.".to_string(),
        tier: BotHierarchyTier::Specialist,
        reports_to: None,
        hired_by: None,
        mission_id: None,
        avatar_symbol: "display".to_string(),
        accent_hex: "#FF6B00".to_string(),
        profile_id: "computer-use-operator".to_string(),
        default_posture: ExecutionPosture::Ask,
        model_override: Some("grok-build".to_string()),
        provider_override: Some("xai-auth".to_string()),
        workspace_path: None,
        skills: vec![],
        allow_gui_control: true,
        paused: false,
        built_in: true,
        created_at_ms: 0,
        updated_at_ms: 0,
        routines: vec![],
    };

    let forked = parent.fork_for_bot(&computer_bot, PathBuf::from(&dir));
    let forked_cfg = forked.config_snapshot();
    assert_eq!(forked_cfg.provider, "xai-auth");
    assert_eq!(forked_cfg.model_name, "grok-build");
    assert_eq!(forked_cfg.api_endpoint, "https://cli-chat-proxy.grok.com/v1");
    assert!(forked_cfg.api_key.is_none());

    // Parent Agent remains untouched on openai-codex / gpt-6.3-astra
    let parent_cfg = parent.config_snapshot();
    assert_eq!(parent_cfg.provider, "openai-codex");
    assert_eq!(parent_cfg.model_name, "gpt-6.3-astra");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_budget_exhaustion_classifier_catches_quota_markers_cleanly() {
    use crate::plumbing::cua_context_budget::classify_budget_exhaustion_body;

    assert!(classify_budget_exhaustion_body(402, "Payment required"));
    assert!(classify_budget_exhaustion_body(
        429,
        r#"{"error":{"message":"You are out of quota on this tier"}}"#
    ));
    assert!(classify_budget_exhaustion_body(
        429,
        r#"{"error":{"message":"Credits exhausted for organization"}}"#
    ));
    assert!(classify_budget_exhaustion_body(
        403,
        r#"{"error":{"message":"Subscription quota exceeded for this billing period"}}"#
    ));
    assert!(!classify_budget_exhaustion_body(
        429,
        r#"{"error":{"message":"Rate limit reached: requests per minute exceeded"}}"#
    ));
}

#[tokio::test]
async fn test_xai_auth_unsigned_preflight_returns_clear_401_instead_of_http_400() {
    let _env_lock = crate::core::cua_cost_and_failover_zenith_tests::oauth_env_test_lock()
        .lock()
        .await;
    crate::ensure_core_runtime();
    let dir = std::env::temp_dir().join(format!("heav3ns-xai-unsigned-{}", now_ms()));
    let _ = fs::create_dir_all(&dir);
    let empty_acct = dir.join("missing-xai-accounts.json");
    let empty_grok = dir.join("missing-grok-auth.json");
    let guard = EnvResetGuard::capture(&["HEAV3NS_XAI_ACCOUNTS_PATH", "HEAV3NS_GROK_CLI_AUTH_PATH"]);
    guard.set("HEAV3NS_XAI_ACCOUNTS_PATH", &empty_acct);
    guard.set("HEAV3NS_GROK_CLI_AUTH_PATH", &empty_grok);

    let provider = core_runtime().create_http_provider(
        "xai-auth".to_string(),
        "https://cli-chat-proxy.grok.com/v1".to_string(),
        None,
        5_000,
        Some(WireDialect::OpenAiResponses),
        false,
    );
    let req = ProviderRequest {
        model: "grok-4.6".to_string(),
        messages: vec![SessionMessage::new(Role::User, "hi")],
        tools: Vec::new(),
        temperature: 0.2,
        max_tokens: 64,
        reasoning_effort: None,
        prompt_cache_key: None,
    };
    let err = provider.complete(req, None).await.expect_err("must fail pre-flight");
    let err_text = err.to_string();
    assert!(err_text.contains("401"), "expected clear 401, got: {err_text}");
    assert!(
        err_text.contains("Sign in with Grok"),
        "expected actionable sign-in guidance, got: {err_text}"
    );

    drop(guard);
    let _ = fs::remove_dir_all(&dir);
}
