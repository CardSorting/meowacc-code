// [LAYER: INFRASTRUCTURE]
//! Revision-pinned xAI OAuth subscription usage (`/v1/user` -> `/v1/billing?format=credits`),
//! RFC 8628 Device Authorization (`auth.x.ai/oauth2/device/code`), and pinned API base resolution.

use crate::domain::types::xai_account_types::XaiAccountCredentials;
use crate::domain::types::xai_tool_types::XaiDeviceAuthChallenge;
use crate::domain::types::xai_usage_types::{
    parse_xai_usage_snapshot, parse_xai_user_id, XaiUsageSnapshot,
};
use crate::infrastructure::codex_oauth_http::{
    is_safe_oauth_url, oauth_http_client, read_oauth_body_bounded,
};
use crate::infrastructure::xai_oauth_http::{
    parse_xai_token_response, resolve_xai_cli_base_url, resolve_xai_token_url, xai_client_mode,
    xai_user_agent, XAI_CLIENT_IDENTIFIER, XAI_CLIENT_VERSION, XAI_OAUTH_CLIENT_ID,
    XAI_OAUTH_SCOPE,
};
use crate::plumbing::egress_guard::enforce_local_only_egress;
use crate::plumbing::oauth_pkce::url_encode_component;
use crate::plumbing::xai_media::is_safe_https_url;
use serde_json::Value;
use std::time::Duration;

pub const XAI_API_BASE_URL: &str = "https://api.x.ai/v1";
pub const XAI_OAUTH_DEVICE_URL: &str = "https://auth.x.ai/oauth2/device/code";
pub const XAI_OAUTH_DEVICE_GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:device_code";
const XAI_USAGE_TIMEOUT_MS: u64 = 15_000;
const XAI_USAGE_MAX_BYTES: usize = 64 * 1024;
const XAI_DEVICE_MAX_DURATION_SECS: u64 = 15 * 60;

pub(crate) fn resolve_xai_api_base_url() -> String {
    std::env::var("HEAV3NS_XAI_API_BASE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty() && is_safe_oauth_url(s))
        .unwrap_or_else(|| XAI_API_BASE_URL.to_string())
}

pub(crate) fn resolve_xai_device_url() -> String {
    std::env::var("HEAV3NS_XAI_DEVICE_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && is_safe_oauth_url(s))
        .unwrap_or_else(|| XAI_OAUTH_DEVICE_URL.to_string())
}

async fn request_bounded_usage_json(
    url: &str,
    access_token: &str,
    transient_user_id: Option<&str>,
) -> Result<Value, String> {
    enforce_local_only_egress(url)?;
    let client = oauth_http_client()?;
    let mut builder = client
        .get(url)
        .timeout(Duration::from_millis(XAI_USAGE_TIMEOUT_MS))
        .header("Accept", "application/json")
        .header("User-Agent", xai_user_agent())
        .header("X-XAI-Token-Auth", "xai-grok-cli")
        .header("x-grok-client-version", XAI_CLIENT_VERSION)
        .header("x-grok-client-mode", xai_client_mode())
        .bearer_auth(access_token);
    if let Some(uid) = transient_user_id {
        builder = builder.header("x-userid", uid);
    }
    let resp = builder
        .send()
        .await
        .map_err(|e| format!("xAI usage request failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(match status {
            401 | 403 => {
                "xAI authentication was rejected. Re-sign in with xAI Grok OAuth and try again."
                    .to_string()
            }
            404 | 300..=399 => "The pinned xAI usage contract is unavailable.".to_string(),
            429 => "xAI usage is rate limited. Try again later.".to_string(),
            _ => format!("xAI usage request failed with status {status}."),
        });
    }
    let text = read_oauth_body_bounded(resp, XAI_USAGE_MAX_BYTES).await?;
    serde_json::from_str::<Value>(&text)
        .map_err(|_| "xAI usage returned malformed JSON.".to_string())
}

/// Performs the revision-pinned two-step OAuth usage lookup (`/v1/user` -> transient `x-userid`
/// -> `/v1/billing?format=credits`), discarding `userId` immediately after the billing call.
pub(crate) async fn fetch_xai_usage_snapshot(
    access_token: &str,
) -> Result<XaiUsageSnapshot, String> {
    if access_token.trim().is_empty() {
        return Err("xAI OAuth credentials are required to inspect subscription usage.".to_string());
    }
    let base = resolve_xai_cli_base_url();
    let user_url = format!("{base}/user");
    let identity = request_bounded_usage_json(&user_url, access_token, None).await?;
    let transient_user_id = parse_xai_user_id(&identity)?;
    let billing_url = format!("{base}/billing?format=credits");
    let billing =
        request_bounded_usage_json(&billing_url, access_token, Some(&transient_user_id)).await?;
    drop(transient_user_id);
    parse_xai_usage_snapshot(&billing)
}

fn validate_device_verification_uri(raw: &str, device_code: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if !is_safe_https_url(trimmed, 2048) {
        return Err("xAI device authorization returned an unsafe verification URL.".to_string());
    }
    let allowed_origin = trimmed.starts_with("https://auth.x.ai/")
        || trimmed == "https://auth.x.ai"
        || trimmed.starts_with("https://accounts.x.ai/")
        || trimmed == "https://accounts.x.ai";
    if !allowed_origin {
        return Err(
            "xAI device authorization verification URL is outside pinned xAI origins.".to_string(),
        );
    }
    if trimmed.contains(device_code) || trimmed.contains('#') {
        return Err("xAI device authorization verification URL failed safety validation.".to_string());
    }
    Ok(trimmed.to_string())
}

/// Initiates RFC 8628 xAI OAuth Device Authorization (`https://auth.x.ai/oauth2/device/code`).
pub(crate) async fn request_xai_device_authorization() -> Result<XaiDeviceAuthChallenge, String> {
    let url = resolve_xai_device_url();
    enforce_local_only_egress(&url)?;
    let form = format!(
        "client_id={}&scope={}&referrer={}",
        url_encode_component(XAI_OAUTH_CLIENT_ID),
        url_encode_component(XAI_OAUTH_SCOPE),
        url_encode_component(XAI_CLIENT_IDENTIFIER),
    );
    let surface = if xai_client_mode() == "interactive" {
        "cli"
    } else {
        "headless"
    };
    let resp = oauth_http_client()?
        .post(&url)
        .timeout(Duration::from_secs(15))
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("User-Agent", xai_user_agent())
        .header("X-Grok-Client-Version", XAI_CLIENT_VERSION)
        .header("X-Grok-Client-Surface", surface)
        .body(form)
        .send()
        .await
        .map_err(|e| format!("xAI device authorization request failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    let text = read_oauth_body_bounded(resp, 64 * 1024).await?;
    if !(200..300).contains(&status) {
        if status == 404 {
            return Err("xAI device authorization is not available; use browser sign-in.".to_string());
        }
        return Err(format!("xAI device authorization failed with status {status}."));
    }
    let data: Value = serde_json::from_str(&text)
        .map_err(|_| "xAI device authorization returned invalid JSON.".to_string())?;
    let device_code = data
        .get("device_code")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 4096)
        .ok_or_else(|| "xAI device authorization response missing device_code.".to_string())?
        .to_string();
    let user_code = data
        .get("user_code")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        .ok_or_else(|| "xAI device authorization response missing valid user_code.".to_string())?
        .to_string();
    let raw_uri = data
        .get("verification_uri")
        .and_then(Value::as_str)
        .ok_or_else(|| "xAI device authorization response missing verification_uri.".to_string())?;
    let verification_uri = validate_device_verification_uri(raw_uri, &device_code)?;
    let expires_in = data
        .get("expires_in")
        .and_then(Value::as_u64)
        .filter(|&v| v > 0 && v <= 86_400)
        .unwrap_or(600)
        .min(XAI_DEVICE_MAX_DURATION_SECS);
    let interval = data
        .get("interval")
        .and_then(Value::as_u64)
        .filter(|&v| v > 0 && v <= 60)
        .unwrap_or(5);
    Ok(XaiDeviceAuthChallenge {
        device_code,
        user_code,
        verification_uri,
        interval_seconds: interval,
        expires_in_seconds: expires_in,
    })
}

pub(crate) enum XaiDevicePollOutcome {
    Pending,
    SlowDown(u64),
    Approved(Box<XaiAccountCredentials>),
    Denied,
    Expired,
}

/// Performs one bounded RFC 8628 token poll for an initiated xAI device authorization code.
pub(crate) async fn poll_xai_device_token_once(
    device_code: &str,
) -> Result<XaiDevicePollOutcome, String> {
    let trimmed = device_code.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return Err("Invalid xAI device_code.".to_string());
    }
    let token_url = resolve_xai_token_url();
    enforce_local_only_egress(&token_url)?;
    let form = format!(
        "grant_type={}&device_code={}&client_id={}",
        url_encode_component(XAI_OAUTH_DEVICE_GRANT_TYPE),
        url_encode_component(trimmed),
        url_encode_component(XAI_OAUTH_CLIENT_ID),
    );
    let surface = if xai_client_mode() == "interactive" {
        "cli"
    } else {
        "headless"
    };
    let resp = oauth_http_client()?
        .post(&token_url)
        .timeout(Duration::from_secs(15))
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("User-Agent", xai_user_agent())
        .header("X-Grok-Client-Version", XAI_CLIENT_VERSION)
        .header("X-Grok-Client-Surface", surface)
        .body(form)
        .send()
        .await
        .map_err(|e| format!("xAI device token poll failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    let text = read_oauth_body_bounded(resp, 64 * 1024).await?;
    if (200..300).contains(&status) {
        let parsed: Value = serde_json::from_str(&text)
            .map_err(|_| "xAI device token response returned invalid JSON.".to_string())?;
        let creds = parse_xai_token_response(&parsed, None, "xAI Device OAuth")?;
        return Ok(XaiDevicePollOutcome::Approved(Box::new(creds)));
    }
    if let Ok(err_json) = serde_json::from_str::<Value>(&text) {
        if let Some(code) = err_json.get("error").and_then(Value::as_str) {
            return match code {
                "authorization_pending" => Ok(XaiDevicePollOutcome::Pending),
                "slow_down" => {
                    let next_iv = err_json
                        .get("interval")
                        .and_then(Value::as_u64)
                        .unwrap_or(10)
                        .clamp(5, 60);
                    Ok(XaiDevicePollOutcome::SlowDown(next_iv))
                }
                "access_denied" | "authorization_denied" => Ok(XaiDevicePollOutcome::Denied),
                "expired_token" => Ok(XaiDevicePollOutcome::Expired),
                _ => Err(format!("xAI device authorization failed ({code}).")),
            };
        }
    }
    Err(format!("xAI device token poll failed with status {status}."))
}
