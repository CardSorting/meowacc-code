// [LAYER: INFRASTRUCTURE]
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::xai_account_types::XaiAccountCredentials;
use crate::infrastructure::codex_oauth_http::{is_safe_oauth_url, is_valid_loopback_host, oauth_http_client, random_bytes_32, read_oauth_body_bounded, write_http_html};
use crate::infrastructure::workspace_state_dir::{read_file_private_confined, remove_file_private_confined, write_atomic_private};
use crate::plumbing::egress_guard::enforce_local_only_egress;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::oauth_pkce::{encode_hex_lower, extract_jwt_expiry_ms, extract_xai_email, extract_xai_subject, is_xai_oauth_compatible_model, normalize_xai_model_id, parse_query_params, url_encode_component};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub const XAI_OAUTH_CLIENT_ID: &str = "b1a00492-073a-47ea-816f-4c329264a828";
pub const XAI_OAUTH_ISSUER: &str = "https://auth.x.ai";
pub const XAI_OAUTH_AUTH_URL: &str = "https://auth.x.ai/oauth2/authorize";
pub const XAI_OAUTH_TOKEN_URL: &str = "https://auth.x.ai/oauth2/token";
pub const XAI_OAUTH_SCOPE: &str =
    "openid profile email offline_access grok-cli:access api:access conversations:read conversations:write";
pub const XAI_OAUTH_PREFERRED_PORT: u16 = 56121;
pub const XAI_OAUTH_CALLBACK_PATH: &str = "/callback";
pub const XAI_CLI_BASE_URL: &str = "https://cli-chat-proxy.grok.com/v1";
pub(crate) const XAI_TOKEN_REFRESH_SKEW_MS: u64 = 120_000;
pub(crate) const XAI_CLIENT_IDENTIFIER: &str = "heav3ns-micro";
pub(crate) const XAI_CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

pub(crate) fn resolve_xai_token_url() -> String {
    std::env::var("HEAV3NS_XAI_TOKEN_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && is_safe_oauth_url(s))
        .unwrap_or_else(|| XAI_OAUTH_TOKEN_URL.to_string())
}

pub(crate) fn resolve_xai_cli_base_url() -> String {
    std::env::var("HEAV3NS_XAI_CLI_BASE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty() && is_safe_oauth_url(s))
        .unwrap_or_else(|| XAI_CLI_BASE_URL.to_string())
}

pub(crate) fn xai_user_agent() -> String {
    format!("{XAI_CLIENT_IDENTIFIER}/{XAI_CLIENT_VERSION}")
}

pub(crate) fn xai_client_mode() -> &'static str {
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        "interactive"
    } else {
        "headless"
    }
}

fn new_request_uuid() -> String {
    if let Ok(b) = random_bytes_32() {
        format!(
            "{}-{}-4{}-8{}-{}",
            encode_hex_lower(&b[0..4]),
            encode_hex_lower(&b[4..6]),
            &encode_hex_lower(&b[6..8])[1..],
            &encode_hex_lower(&b[8..10])[1..],
            encode_hex_lower(&b[10..16])
        )
    } else {
        format!("req-{}", now_ms())
    }
}

/// Binds the xAI loopback callback listener (`127.0.0.1:56121`, falling back to ephemeral port `0`).
pub(crate) async fn bind_xai_callback_listener(
    cancel: &CancellationToken,
) -> Result<(TcpListener, String), String> {
    if cancel.is_cancelled() {
        return Err("xAI Grok sign-in was cancelled.".to_string());
    }
    let listener = match TcpListener::bind(("127.0.0.1", XAI_OAUTH_PREFERRED_PORT)).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("Could not start local xAI OAuth listener: {e}"))?,
    };
    let port = listener
        .local_addr()
        .map_err(|e| format!("Could not determine xAI OAuth callback port: {e}"))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}{XAI_OAUTH_CALLBACK_PATH}");
    Ok((listener, redirect_uri))
}

/// Waits up to 3 minutes for the loopback PKCE callback on `/callback` with constant-time state verification.
pub(crate) async fn wait_for_xai_callback(
    listener: TcpListener,
    expected_state: &str,
    cancel: &CancellationToken,
) -> Result<String, String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(180);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err("xAI Grok sign-in timed out after 3 minutes.".to_string());
        }
        let accepted = tokio::select! {
            _ = cancel.cancelled() => return Err("xAI Grok sign-in was cancelled.".to_string()),
            _ = tokio::time::sleep(remaining) => return Err("xAI Grok sign-in timed out after 3 minutes.".to_string()),
            res = listener.accept() => res.map_err(|e| format!("xAI sign-in listener error: {e}"))?,
        };
        let (mut stream, _) = accepted;
        let mut req_buf = [0u8; 8192];
        let Ok(Ok(n)) =
            tokio::time::timeout(Duration::from_secs(5), stream.read(&mut req_buf)).await
        else {
            continue;
        };
        let req_text = String::from_utf8_lossy(&req_buf[..n]);
        let mut lines = req_text.lines();
        let first_line = lines.next().unwrap_or("");
        let mut req_parts = first_line.split_whitespace();
        let method = req_parts.next().unwrap_or("");
        let target = req_parts.next().unwrap_or("/");
        let mut host_header: Option<String> = None;
        let mut origin_header: Option<String> = None;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("host") {
                    host_header = Some(v.trim().to_ascii_lowercase());
                } else if k.trim().eq_ignore_ascii_case("origin") {
                    origin_header = Some(v.trim().to_string());
                }
            }
        }
        if method == "OPTIONS" {
            let cors_origin = match origin_header.as_deref() {
                Some("https://accounts.x.ai") => Some("https://accounts.x.ai"),
                Some("https://auth.x.ai") => Some("https://auth.x.ai"),
                _ => None,
            };
            let cors_hdrs = cors_origin
                .map(|o| {
                    format!(
                        "Access-Control-Allow-Origin: {o}\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Private-Network: true\r\nVary: Origin\r\n"
                    )
                })
                .unwrap_or_default();
            let resp = format!("HTTP/1.1 204 No Content\r\n{cors_hdrs}Content-Length: 0\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.flush().await;
            continue;
        }
        let host_ok = host_header.as_deref().is_some_and(is_valid_loopback_host);
        if method != "GET" || !host_ok {
            let _ = write_http_html(
                &mut stream,
                400,
                "Invalid request",
                "Rejected non-GET or non-loopback xAI sign-in callback.",
            )
            .await;
            continue;
        }
        if !target.starts_with(XAI_OAUTH_CALLBACK_PATH) {
            let _ = write_http_html(
                &mut stream,
                404,
                "Not found",
                "Waiting for xAI Grok sign-in.",
            )
            .await;
            continue;
        }
        let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let params = parse_query_params(query);
        let state_matches = params.get("state").is_some_and(|s| {
            crate::plumbing::text_tokens::constant_time_eq(s.as_bytes(), expected_state.as_bytes())
        });
        if !state_matches {
            let _ = write_http_html(
                &mut stream,
                400,
                "Invalid state",
                "We couldn't verify this xAI sign-in link.",
            )
            .await;
            continue;
        }
        if let Some(err) = params.get("error") {
            let desc = params
                .get("error_description")
                .cloned()
                .unwrap_or_else(|| err.clone());
            let _ = write_http_html(&mut stream, 400, "Sign-in cancelled", &desc).await;
            return Err(format!("xAI Grok sign-in failed: {desc}"));
        }
        let Some(code) = params.get("code").filter(|s| !s.is_empty()).cloned() else {
            let _ = write_http_html(
                &mut stream,
                400,
                "Missing code",
                "Authorization code missing.",
            )
            .await;
            continue;
        };
        let _ = write_http_html(
            &mut stream,
            200,
            "xAI Grok connected",
            "Your xAI Grok sign-in is connected to HEAV3NS. You can close this tab and return to the app.",
        )
        .await;
        return Ok(code);
    }
}

pub(crate) async fn exchange_xai_code_for_tokens(
    code: &str,
    redirect_uri: &str,
    verifier: &str,
) -> Result<XaiAccountCredentials, String> {
    let body = format!(
        "grant_type=authorization_code&client_id={}&code={}&redirect_uri={}&code_verifier={}",
        url_encode_component(XAI_OAUTH_CLIENT_ID),
        url_encode_component(code),
        url_encode_component(redirect_uri),
        url_encode_component(verifier)
    );
    post_xai_token_form(&body, None, "xAI PKCE OAuth").await
}

pub(crate) async fn refresh_xai_oauth_token(
    refresh_token: &str,
    prev: &XaiAccountCredentials,
) -> Result<XaiAccountCredentials, String> {
    let body = format!(
        "grant_type=refresh_token&client_id={}&refresh_token={}",
        url_encode_component(XAI_OAUTH_CLIENT_ID),
        url_encode_component(refresh_token)
    );
    post_xai_token_form(
        &body,
        Some(prev),
        prev.source.as_deref().unwrap_or("xAI PKCE OAuth"),
    )
    .await
}

async fn post_xai_token_form(
    form_body: &str,
    prev: Option<&XaiAccountCredentials>,
    source_label: &str,
) -> Result<XaiAccountCredentials, String> {
    let token_url = resolve_xai_token_url();
    enforce_local_only_egress(&token_url)?;
    crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(&token_url, true)?;
    let surface = if xai_client_mode() == "interactive" {
        "cli"
    } else {
        "headless"
    };
    let resp = oauth_http_client()?
        .post(&token_url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("User-Agent", xai_user_agent())
        .header("X-Grok-Client-Version", XAI_CLIENT_VERSION)
        .header("X-Grok-Client-Surface", surface)
        .body(form_body.to_string())
        .send()
        .await
        .map_err(|e| format!("xAI token request failed: {e}"))?;
    let status = resp.status();
    let text = read_oauth_body_bounded(resp, 64 * 1024).await?;
    if !status.is_success() {
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| {
                let err = v.get("error").and_then(Value::as_str).unwrap_or("");
                let desc = v
                    .get("error_description")
                    .or_else(|| v.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                match (err.is_empty(), desc.is_empty()) {
                    (false, false) => Some(format!(" ({err}: {desc})")),
                    (false, true) => Some(format!(" ({err})")),
                    (true, false) => Some(format!(" ({desc})")),
                    (true, true) => None,
                }
            })
            .unwrap_or_default();
        return Err(format!("xAI token request rejected (HTTP {status}){detail}"));
    }
    let parsed: Value =
        serde_json::from_str(&text).map_err(|_| "xAI token response returned invalid JSON.".to_string())?;
    parse_xai_token_response(&parsed, prev, source_label)
}

pub(crate) fn parse_xai_token_response(
    parsed: &Value,
    prev: Option<&XaiAccountCredentials>,
    source_label: &str,
) -> Result<XaiAccountCredentials, String> {
    let access_token = parsed
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "xAI token response did not include an access_token.".to_string())?
        .to_string();
    let refresh_token = parsed
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| prev.and_then(|p| p.refresh_token.clone()));
    let id_token = parsed
        .get("id_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| prev.and_then(|p| p.id_token.clone()));

    let claim_source = id_token.as_deref().unwrap_or(&access_token);
    let subject = extract_xai_subject(claim_source)
        .or_else(|| extract_xai_subject(&access_token))
        .or_else(|| prev.and_then(|p| p.subject.clone()));
    let email = parsed
        .get("email")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| extract_xai_email(claim_source))
        .or_else(|| extract_xai_email(&access_token))
        .or_else(|| prev.and_then(|p| p.email.clone()));

    let expires_in = parsed.get("expires_in").and_then(Value::as_u64);
    let expires_at_ms = extract_jwt_expiry_ms(&access_token)
        .or_else(|| expires_in.map(|s| now_ms().saturating_add(s.saturating_mul(1_000))))
        .or_else(|| Some(now_ms().saturating_add(3_600_000)));

    let label = prev
        .map(|p| p.label.clone())
        .or_else(|| email.clone())
        .unwrap_or_else(|| "xAI Grok Account".to_string());
    let id = match prev.map(|p| p.id.clone()).or_else(|| subject.clone()) {
        Some(existing) => existing,
        None => format!("xai-{}", &encode_hex_lower(&random_bytes_32()?[..6])),
    };

    Ok(XaiAccountCredentials {
        id: id.chars().take(64).collect(),
        label: label.chars().take(100).collect(),
        subject,
        email,
        source: Some(source_label.to_string()),
        access_token,
        refresh_token,
        id_token,
        expires_at_ms,
        limited_until_ms: prev.and_then(|p| p.limited_until_ms),
        limit_estimated: prev.is_some_and(|p| p.limit_estimated),
        updated_at_ms: now_ms(),
    })
}

/// Builds a pinned `cli-chat-proxy.grok.com/v1/responses` POST request following `pi-xai-oauth`'s
/// reviewed Grok Build wire contract (truthful client identity, session/req UUIDs, no `x-userid`).
pub(crate) fn build_xai_oauth_post(
    client: &reqwest::Client,
    url: &str,
    oauth_token: &str,
    model_id: &str,
    session_id: Option<&str>,
) -> reqwest::RequestBuilder {
    let sess = session_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(new_request_uuid);
    let norm_model = normalize_xai_model_id(model_id);
    client
        .post(url)
        .header("Accept", "text/event-stream")
        .header("Content-Type", "application/json")
        .header("User-Agent", xai_user_agent())
        .header("x-grok-client-identifier", XAI_CLIENT_IDENTIFIER)
        .header("x-grok-client-version", XAI_CLIENT_VERSION)
        .header("X-XAI-Token-Auth", "xai-grok-cli")
        .header("x-authenticateresponse", "authenticate-response")
        .header("x-grok-client-mode", xai_client_mode())
        .header("x-grok-conv-id", &sess)
        .header("x-grok-session-id", &sess)
        .header("x-grok-req-id", new_request_uuid())
        .header("x-grok-model-override", norm_model)
        .bearer_auth(oauth_token)
}

/// Fetches entitled Responses-backend models from `{cli_base}/models-v2`.
pub(crate) async fn probe_xai_models_v2_live(access_token: &str) -> (bool, Vec<String>) {
    let Ok(client) = oauth_http_client() else {
        return (false, Vec::new());
    };
    let url = format!("{}/models-v2", resolve_xai_cli_base_url());
    if enforce_local_only_egress(&url).is_err()
        || crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(&url, true).is_err()
    {
        return (false, Vec::new());
    }
    let Ok(resp) = client
        .get(&url)
        .timeout(Duration::from_millis(4_000))
        .header("Accept", "application/json")
        .header("User-Agent", xai_user_agent())
        .header("X-XAI-Token-Auth", "xai-grok-cli")
        .header("x-authenticateresponse", "authenticate-response")
        .header("x-grok-client-identifier", XAI_CLIENT_IDENTIFIER)
        .header("x-grok-client-version", XAI_CLIENT_VERSION)
        .header("x-grok-client-mode", xai_client_mode())
        .bearer_auth(access_token)
        .send()
        .await
    else {
        return (false, Vec::new());
    };
    if !resp.status().is_success() {
        return (false, Vec::new());
    }
    let Ok(text) = read_oauth_body_bounded(resp, 1024 * 1024).await else {
        return (false, Vec::new());
    };
    let Ok(body) = serde_json::from_str::<Value>(&text) else {
        return (false, Vec::new());
    };
    let Some(entries) = body.get("data").and_then(Value::as_array) else {
        return (false, Vec::new());
    };
    let mut out = Vec::new();
    for item in entries {
        let meta = item.get("_meta");
        if item
            .get("hidden")
            .or_else(|| meta.and_then(|m| m.get("hidden")))
            .and_then(Value::as_bool)
            == Some(true)
        {
            continue;
        }
        let backend = item
            .get("apiBackend")
            .or_else(|| item.get("api_backend"))
            .or_else(|| meta.and_then(|m| m.get("apiBackend")))
            .or_else(|| meta.and_then(|m| m.get("api_backend")))
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase);
        if backend.as_deref() != Some("responses") {
            continue;
        }
        let slug = item
            .get("model")
            .or_else(|| item.get("modelId"))
            .or_else(|| item.get("id"))
            .or_else(|| meta.and_then(|m| m.get("model")))
            .or_else(|| meta.and_then(|m| m.get("modelId")))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(s) = slug {
            if is_xai_oauth_compatible_model(s)
                && !out.iter().any(|existing: &String| existing.eq_ignore_ascii_case(s))
            {
                out.push(s.to_string());
            }
        }
    }
    // Expand verified OAuth compatibility routes when grok-4.5 is entitled (pi-xai-oauth parity).
    if out.iter().any(|m| m.eq_ignore_ascii_case("grok-4.5")) {
        for compat in ["grok-4.3", "grok-composer-2.5-fast"] {
            if !out.iter().any(|m| m.eq_ignore_ascii_case(compat)) {
                out.push(compat.to_string());
            }
        }
    }
    (true, out)
}

type XaiModelsCacheMap = BTreeMap<String, (u64, bool, Vec<String>)>;

static XAI_MODELS_CACHE: OnceLock<Mutex<XaiModelsCacheMap>> = OnceLock::new();

fn resolve_xai_models_disk_cache_path() -> std::path::PathBuf {
    let base = std::env::var("HOME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(|h| std::path::PathBuf::from(h).join(".heav3ns").join("cache"))
        .unwrap_or_else(|| std::env::temp_dir().join("heav3ns-cache"));
    base.join("xai-models-v2.json")
}

fn load_xai_models_disk_cache(max_age_ms: u64) -> Option<Vec<String>> {
    if std::env::var("HEAV3NS_XAI_CLI_BASE_URL").is_ok() {
        return None;
    }
    let path = resolve_xai_models_disk_cache_path();
    let bytes = read_file_private_confined(&path, 512 * 1024).ok()??;
    let raw = String::from_utf8(bytes).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let saved_at = val.get("updatedAtMs").and_then(Value::as_u64)?;
    if now_ms().saturating_sub(saved_at) > max_age_ms {
        return None;
    }
    let models: Vec<String> = val
        .get("models")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| is_xai_oauth_compatible_model(s))
        .map(String::from)
        .collect();
    (!models.is_empty()).then_some(models)
}

fn save_xai_models_disk_cache(models: &[String]) {
    if models.is_empty() || std::env::var("HEAV3NS_XAI_CLI_BASE_URL").is_ok() {
        return;
    }
    let path = resolve_xai_models_disk_cache_path();
    let payload = serde_json::json!({
        "schema": 2,
        "updatedAtMs": now_ms(),
        "models": models,
    });
    if let Ok(serialized) = serde_json::to_string_pretty(&payload) {
        let _ = write_atomic_private(&path, serialized.as_bytes());
    }
}

pub(crate) fn invalidate_xai_models_cache() {
    if let Some(cache) = XAI_MODELS_CACHE.get() {
        lock_unpoison(cache).clear();
    }
    if std::env::var("HEAV3NS_XAI_CLI_BASE_URL").is_err() {
        let _ = remove_file_private_confined(&resolve_xai_models_disk_cache_path());
    }
}

/// Bounded TTL cache (15 min fresh / 7-day token-free disk stale fallback / 30s negative) for live xAI `/models-v2`.
pub(crate) async fn discover_xai_live_models_cached(access_token: &str) -> Vec<String> {
    const POS_TTL_MS: u64 = 15 * 60_000;
    const STALE_DISK_MAX_MS: u64 = 7 * 24 * 60 * 60_000;
    const NEG_TTL_MS: u64 = 30_000;
    const MAX_CACHE_KEYS: usize = 8;

    let cache = XAI_MODELS_CACHE.get_or_init(|| Mutex::new(BTreeMap::new()));
    let key = resolve_xai_cli_base_url();
    let now = now_ms();
    {
        let g = lock_unpoison(cache);
        if let Some((at, ok, list)) = g.get(&key) {
            let ttl = if *ok && !list.is_empty() {
                POS_TTL_MS
            } else {
                NEG_TTL_MS
            };
            if now.saturating_sub(*at) < ttl {
                return list.clone();
            }
        }
    }
    if let Some(fresh_disk) = load_xai_models_disk_cache(POS_TTL_MS) {
        let mut g = lock_unpoison(cache);
        g.insert(key, (now_ms(), true, fresh_disk.clone()));
        return fresh_disk;
    }
    let (ok, mut list) = probe_xai_models_v2_live(access_token).await;
    if ok && !list.is_empty() {
        save_xai_models_disk_cache(&list);
    } else if list.is_empty() {
        if let Some(stale) = load_xai_models_disk_cache(STALE_DISK_MAX_MS) {
            list = stale;
        }
    }
    let mut g = lock_unpoison(cache);
    if g.len() >= MAX_CACHE_KEYS && !g.contains_key(&key) {
        if let Some(oldest) = g
            .iter()
            .min_by_key(|(_, (at, _, _))| *at)
            .map(|(k, _)| k.clone())
        {
            g.remove(&oldest);
        }
    }
    g.insert(key, (now_ms(), ok, list.clone()));
    list
}

/// Reads reusable OAuth credentials from official Grok CLI `~/.grok/auth.json` (read-only).
pub(crate) fn read_grok_cli_credentials_from_path(
    auth_path: &Path,
) -> Result<XaiAccountCredentials, String> {
    let bytes = read_file_private_confined(auth_path, 1024 * 1024)
        .map_err(|e| format!("Could not read Grok CLI auth at '{}': {e}", auth_path.display()))?
        .ok_or_else(|| format!("Could not read Grok CLI auth at '{}': not found", auth_path.display()))?;
    let raw = String::from_utf8(bytes)
        .map_err(|e| format!("Invalid UTF-8 in Grok CLI auth: {e}"))?;
    let data: Value =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid JSON in Grok CLI auth: {e}"))?;
    let scope_key = format!("{XAI_OAUTH_ISSUER}::{XAI_OAUTH_CLIENT_ID}");
    let legacy_key = "https://accounts.x.ai/sign-in";

    let parse_expiry = |v: Option<&Value>| -> Option<u64> {
        let val = v?;
        if let Some(num) = val.as_u64() {
            return Some(if num < 10_000_000_000 { num * 1000 } else { num });
        }
        val.as_str()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|num| if num < 10_000_000_000 { num * 1000 } else { num })
    };

    if let Some(oidc) = data.get(&scope_key).and_then(Value::as_object) {
        let access = oidc
            .get("key")
            .or_else(|| oidc.get("access_token"))
            .or_else(|| oidc.get("accessToken"))
            .or_else(|| oidc.get("token"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(access_token) = access {
            let refresh_token = oidc
                .get("refresh_token")
                .or_else(|| oidc.get("refreshToken"))
                .or_else(|| oidc.get("refresh"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let expires_at_ms = parse_expiry(oidc.get("expires_at").or_else(|| oidc.get("expiresAt")))
                .or_else(|| extract_jwt_expiry_ms(access_token))
                .unwrap_or_else(|| now_ms().saturating_add(6 * 3_600_000));
            return Ok(XaiAccountCredentials {
                id: "grok-cli".to_string(),
                label: extract_xai_email(access_token)
                    .unwrap_or_else(|| "Grok CLI OAuth".to_string()),
                subject: extract_xai_subject(access_token),
                email: extract_xai_email(access_token),
                source: Some("grok-cli".to_string()),
                access_token: access_token.to_string(),
                refresh_token,
                id_token: None,
                expires_at_ms: Some(expires_at_ms),
                limited_until_ms: None,
                limit_estimated: false,
                updated_at_ms: now_ms(),
            });
        }
    }

    if let Some(legacy) = data.get(legacy_key).and_then(Value::as_object) {
        let access = legacy
            .get("key")
            .or_else(|| legacy.get("access_token"))
            .or_else(|| legacy.get("token"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(access_token) = access {
            return Ok(XaiAccountCredentials {
                id: "grok-cli-legacy".to_string(),
                label: "Grok CLI (Legacy)".to_string(),
                subject: extract_xai_subject(access_token),
                email: extract_xai_email(access_token),
                source: Some("grok-cli-legacy".to_string()),
                access_token: access_token.to_string(),
                refresh_token: None,
                id_token: None,
                expires_at_ms: Some(now_ms().saturating_add(30 * 24 * 3_600_000)),
                limited_until_ms: None,
                limit_estimated: false,
                updated_at_ms: now_ms(),
            });
        }
    }

    Err("No reusable xAI OAuth credentials found in ~/.grok/auth.json.".to_string())
}

#[cfg(test)]
mod tests {
    use crate::plumbing::hash_and_math::now_ms;
    use std::fs;

    #[cfg(unix)]
    #[test]
    fn grok_cli_auth_read_refuses_symlinks_ancestor_symlinks_and_fifos() {
        let base = std::env::temp_dir().join(format!("heav3ns_grok_auth_{}_{}", std::process::id(), now_ms()));
        let outside = base.join("outside");
        let rt = base.join("rt");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&rt).unwrap();
        let target = outside.join("auth.json");
        fs::write(&target, br#"{"https://accounts.x.ai/sign-in":{"key":"tok_secret"}}"#).unwrap();

        let leaf_link = rt.join("auth.json");
        std::os::unix::fs::symlink(&target, &leaf_link).unwrap();
        let e1 = super::read_grok_cli_credentials_from_path(&leaf_link).expect_err("leaf symlink rejected");
        assert!(e1.contains("SYMLINK_REFUSED"), "unexpected leaf err: {e1}");

        let dir_link = rt.join("linked_grok");
        std::os::unix::fs::symlink(&outside, &dir_link).unwrap();
        let e2 = super::read_grok_cli_credentials_from_path(&dir_link.join("auth.json")).expect_err("ancestor symlink rejected");
        assert!(e2.contains("SYMLINK_REFUSED"), "unexpected dir err: {e2}");

        let fifo = rt.join("auth.fifo");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().map(|s| s.success()).unwrap_or(false));
        let e3 = super::read_grok_cli_credentials_from_path(&fifo).expect_err("FIFO rejected without hanging");
        assert!(e3.contains("CONFINED_NOT_REGULAR_FILE"), "unexpected fifo err: {e3}");

        let _ = fs::remove_dir_all(&base);
    }
}
