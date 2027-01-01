// [LAYER: INFRASTRUCTURE]
//! HTTP & remote API methods for `MeowAccAuthStore` (enrollment, device-code OAuth,
//! entitlement sync, workspace switching, Harness Pareto Trends, and CreditWatch).

use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{json, Value};

use crate::domain::types::meowacc_types::{
    normalize_tier_slug, MeowAccSummary, NativeClientPermissions,
};
use crate::infrastructure::meowacc_auth::{
    is_explicit_token_revocation, parse_binding_manifest, parse_workspaces,
    resolve_default_endpoint, resolve_or_create_device_id, sanitize_creditwatch_provider_slug,
    sanitize_endpoint, sanitize_harness_trend_slug, sanitize_ranking_window, stable_device_label,
    MeowAccAuthStore,
};
use crate::infrastructure::ssrf_http::{build_fail_closed_http_client, read_bounded_http_body};
use crate::plumbing::hash_and_math::now_ms;

const MAX_MEOWACC_AUTH_BODY_BYTES: usize = 2 * 1024 * 1024;

static MEOWACC_AUTH_HTTP_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();

impl MeowAccAuthStore {
    fn http_client() -> Result<&'static reqwest::Client, String> {
        MEOWACC_AUTH_HTTP_CLIENT
            .get_or_init(|| {
                build_fail_closed_http_client(
                    Duration::from_secs(10),
                    Some(Duration::from_secs(15)),
                    4,
                    false,
                )
                .map_err(|e| format!("Failed creating HTTP client: {e}"))
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Direct native Sign In / Create Account with mandatory Terms, Privacy, and Telemetry consent.
    #[allow(clippy::too_many_arguments)]
    pub async fn enroll_with_credentials(
        &self,
        endpoint: Option<&str>,
        mode: &str,
        email: &str,
        password: &str,
        display_name: Option<&str>,
        workspace_name: Option<&str>,
        tier: Option<&str>,
        accept_terms: bool,
        accept_privacy: bool,
        accept_telemetry_policy: bool,
    ) -> Result<MeowAccSummary, String> {
        if !accept_terms || !accept_privacy || !accept_telemetry_policy {
            return Err("You must accept the Terms of Service, Privacy Policy, and Structural Telemetry Agreement to continue.".to_string());
        }
        let base = sanitize_endpoint(endpoint)?;
        let device_id = resolve_or_create_device_id(&self.path);
        let client = Self::http_client()?;
        let body = json!({
            "mode": mode,
            "email": email.trim(),
            "password": password,
            "display_name": display_name,
            "workspace_name": workspace_name,
            "tier": tier,
            "device_id": device_id,
            "client_install_id": device_id,
            "device_label": stable_device_label(&device_id),
            "accept_terms": accept_terms,
            "accept_privacy": accept_privacy,
            "accept_telemetry_policy": accept_telemetry_policy,
        });
        let resp = client
            .post(format!("{base}/api/auth/client-enroll"))
            .header("X-Device-Id", &device_id)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Could not reach MEOW/ACC at {base}: {e}"))?;
        if !resp.status().is_success() {
            let msg = extract_error_message(resp).await;
            return Err(msg);
        }
        let raw: Value = read_bounded_json(resp, "Invalid MEOW/ACC response").await?;
        let binding = parse_binding_manifest(&base, &raw, &device_id, true)?;
        self.save_binding(&binding)?;
        Ok(binding.to_summary())
    }

    /// Starts browser Device-Code authorization (`POST /api/auth/device/start`).
    /// Pass `provider = Some("google")` to launch Google OAuth and return straight to `/auth/device`.
    pub async fn start_device_flow(
        &self,
        endpoint: Option<&str>,
        provider: Option<&str>,
    ) -> Result<Value, String> {
        let base = sanitize_endpoint(endpoint)?;
        let device_id = resolve_or_create_device_id(&self.path);
        let client = Self::http_client()?;
        let mut payload = json!({
            "client_name": "MEOWACC",
            "device_id": device_id,
            "client_install_id": device_id,
            "device_label": stable_device_label(&device_id),
            "app_version": env!("CARGO_PKG_VERSION"),
            "os_family": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        });
        if let Some(p) = provider.map(str::trim).filter(|s| !s.is_empty()) {
            payload["provider"] = json!(p);
        }
        let resp = client
            .post(format!("{base}/api/auth/device/start"))
            .header("X-Device-Id", &device_id)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Could not reach MEOW/ACC at {base}: {e}"))?;
        if !resp.status().is_success() {
            return Err(extract_error_message(resp).await);
        }
        let val: Value = read_bounded_json(resp, "Invalid device-start response").await?;
        Ok(json!({
            "endpointUrl": base,
            "deviceCode": val["device_code"],
            "userCode": val["user_code"],
            "verificationUri": val["verification_uri"],
            "expiresInSecs": val["expires_in_secs"],
            "intervalSecs": val["interval_secs"],
            "authProvider": val["auth_provider"],
        }))
    }

    /// Polls browser Device-Code approval (`POST /api/auth/device/poll`).
    pub async fn poll_device_flow(
        &self,
        endpoint: Option<&str>,
        device_code: &str,
    ) -> Result<Value, String> {
        let base = sanitize_endpoint(endpoint)?;
        let device_id = resolve_or_create_device_id(&self.path);
        let client = Self::http_client()?;
        let resp = client
            .post(format!("{base}/api/auth/device/poll"))
            .header("X-Device-Id", &device_id)
            .json(&json!({
                "device_code": device_code,
                "device_id": device_id,
                "client_install_id": device_id,
            }))
            .send()
            .await
            .map_err(|e| format!("Could not reach MEOW/ACC at {base}: {e}"))?;
        if !resp.status().is_success() {
            return Err(extract_error_message(resp).await);
        }
        let val: Value = read_bounded_json(resp, "Invalid device-poll response").await?;
        let status = val["status"].as_str().unwrap_or("expired");
        if status == "approved" {
            let binding = parse_binding_manifest(&base, &val["binding"], &device_id, true)?;
            self.save_binding(&binding)?;
            return Ok(json!({
                "status": "approved",
                "summary": binding.to_summary(),
            }));
        }
        Ok(json!({ "status": status }))
    }

    /// Refreshes live team/plan/cap/seat status from `GET /api/auth/client-entitlement`.
    /// Never wipes local credentials on transient network/auth errors — only clears on explicit token revocation.
    pub async fn sync_entitlement(&self) -> Result<MeowAccSummary, String> {
        let mut binding = self
            .load_binding()
            .ok_or_else(|| "Not signed in to MEOW/ACC.".to_string())?;
        let device_id = if !binding.device_id.trim().is_empty() {
            binding.device_id.clone()
        } else {
            resolve_or_create_device_id(&self.path)
        };
        let client = Self::http_client()?;
        let resp = client
            .get(format!(
                "{}/api/auth/client-entitlement",
                binding.endpoint_url
            ))
            .bearer_auth(&binding.bearer_token)
            .header("X-Device-Id", &device_id)
            .send()
            .await
            .map_err(|e| format!("Could not sync MEOW/ACC entitlement: {e}"))?;
        if resp.status().as_u16() == 401 {
            let body = read_bounded_http_body(resp, 64 * 1024, "meowacc-401", true)
                .await
                .map(|(b, _)| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            if is_explicit_token_revocation(&body) {
                let _ = self.clear_binding();
                return Ok(MeowAccSummary::signed_out(binding.endpoint_url));
            }
            // Preserve persisted local auth instead of wiping ~/.heav3ns/meowacc_auth.json on non-revocation 401.
            return Err("MEOW/ACC entitlement sync returned HTTP 401; keeping local session.".to_string());
        }
        if !resp.status().is_success() {
            return Err(extract_error_message(resp).await);
        }
        let val: Value = read_bounded_json(resp, "Invalid entitlement response").await?;
        if let Some(name) = val["org_name"].as_str() {
            binding.org_name = name.to_string();
        }
        if let Some(tier) = val["plan_tier"].as_str() {
            binding.plan_tier = normalize_tier_slug(tier).to_string();
        }
        binding.subscription_status = "free".to_string();
        binding.billing_interval = "free".to_string();
        binding.tier_subscribed = true;
        binding.native_desktop_entitled = true;
        binding.upgrade_url = String::new();
        if let Some(status) = val["seat_status"].as_str() {
            binding.seat_status = status.to_string();
        }
        if let Some(cc) = val["cost_center_code"].as_str() {
            binding.cost_center_code = cc.to_string();
        }
        binding.monthly_budget_cap_usd = val["monthly_budget_cap_usd"].as_f64();
        binding.current_month_spend_usd = val["current_month_spend_usd"].as_f64().unwrap_or(0.0);
        binding.cap_breached = val["cap_breached"].as_bool().unwrap_or(false);
        binding.telemetry_opt_in = val["telemetry_opt_in"].as_bool().unwrap_or(true);
        let eff_tier = binding.effective_tier();
        binding.native_permissions = Some(NativeClientPermissions::derive(
            eff_tier,
            &binding.seat_role,
            binding.cap_breached,
        ));
        if let Some(arr) = val["workspaces"].as_array() {
            binding.workspaces = parse_workspaces(arr);
        }
        binding.device_id = device_id;
        binding.updated_at_ms = now_ms();
        self.save_binding(&binding)?;
        Ok(binding.to_summary())
    }

    /// Re-binds this Mac to another workspace/team in the user's MEOW/ACC account.
    pub async fn switch_workspace(&self, org_id: &str) -> Result<MeowAccSummary, String> {
        let current = self
            .load_binding()
            .ok_or_else(|| "Not signed in to MEOW/ACC.".to_string())?;
        let device_id = if !current.device_id.trim().is_empty() {
            current.device_id.clone()
        } else {
            resolve_or_create_device_id(&self.path)
        };
        let client = Self::http_client()?;
        let resp = client
            .post(format!(
                "{}/api/auth/client-switch-workspace",
                current.endpoint_url
            ))
            .bearer_auth(&current.bearer_token)
            .header("X-Device-Id", &device_id)
            .json(&json!({ "org_id": org_id.trim(), "device_id": device_id }))
            .send()
            .await
            .map_err(|e| format!("Could not switch workspace: {e}"))?;
        if !resp.status().is_success() {
            return Err(extract_error_message(resp).await);
        }
        let val: Value = read_bounded_json(resp, "Invalid workspace switch response").await?;
        let mut next = parse_binding_manifest(&current.endpoint_url, &val, &device_id, true)?;
        if next.legal_consent.is_none() {
            next.legal_consent = current.legal_consent;
        }
        self.save_binding(&next)?;
        Ok(next.to_summary())
    }

    /// Revokes the device token on MEOW/ACC (best-effort) and wipes local credentials.
    pub async fn sign_out(&self) -> Result<MeowAccSummary, String> {
        let endpoint = if let Some(b) = self.load_binding() {
            if crate::plumbing::egress_guard::enforce_local_only_egress(&b.endpoint_url).is_ok() {
                if let Ok(client) = Self::http_client() {
                    let _ = client
                        .post(format!("{}/api/auth/tokens/revoke", b.endpoint_url))
                        .bearer_auth(&b.bearer_token)
                        .json(&json!({ "token_id": b.token_id }))
                        .send()
                        .await;
                }
            }
            b.endpoint_url
        } else {
            resolve_default_endpoint()
        };
        self.clear_binding()?;
        Ok(MeowAccSummary::signed_out(endpoint))
    }

    /// Fetches live server-computed Pareto frontier trends & capture-channel telemetry
    /// from `GET /api/market/v1/harnesses/trends` (or `.../trends/{trend}`).
    pub async fn fetch_harness_trends(
        &self,
        endpoint: Option<&str>,
        trend: Option<&str>,
        window: Option<&str>,
        locale: Option<&str>,
    ) -> Result<Value, String> {
        let base_override = endpoint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| self.load_binding().map(|b| b.endpoint_url));
        let base = sanitize_endpoint(base_override.as_deref())?;
        let slug = sanitize_harness_trend_slug(trend)?;
        let win = sanitize_ranking_window(window);
        let api_url = match slug {
            Some(s) => format!("{base}/api/market/v1/harnesses/trends/{s}?window={win}"),
            None => format!("{base}/api/market/v1/harnesses/trends?window={win}"),
        };
        let web_url = self.build_harness_trends_url(Some(&base), slug, locale)?;
        let client = Self::http_client()?;
        let resp = client
            .get(&api_url)
            .header("accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("Could not reach MEOW/ACC harness trends at {base}: {e}"))?;
        if !resp.status().is_success() {
            return Err(extract_error_message(resp).await);
        }
        let mut val: Value = read_bounded_json(resp, "Invalid harness trends response").await?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("webUrl".to_string(), json!(web_url));
            obj.insert("endpointUrl".to_string(), json!(base));
        }
        Ok(val)
    }

    /// Fetches an institutional Provider Credit Opinion or full Ratings Agency overview from
    /// `GET /api/creditwatch/v1/providers/{provider}` (or `GET /api/creditwatch/v1/overview`).
    pub async fn fetch_provider_credit_standing(
        &self,
        endpoint: Option<&str>,
        provider_id: Option<&str>,
    ) -> Result<Value, String> {
        let base_override = endpoint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| self.load_binding().map(|b| b.endpoint_url));
        let base = sanitize_endpoint(base_override.as_deref())?;
        let provider_slug = sanitize_creditwatch_provider_slug(provider_id)?;
        let api_url = match &provider_slug {
            Some(p) => format!("{base}/api/creditwatch/v1/providers/{p}"),
            None => format!("{base}/api/creditwatch/v1/overview"),
        };
        let web_url = self.build_creditwatch_url(Some(&base), provider_slug.as_deref(), None)?;
        let client = Self::http_client()?;
        let resp = client
            .get(&api_url)
            .header("accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("Could not reach MEOW/ACC CreditWatch at {base}: {e}"))?;
        if !resp.status().is_success() {
            return Err(extract_error_message(resp).await);
        }
        let mut val: Value = read_bounded_json(resp, "Invalid CreditWatch response").await?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("webUrl".to_string(), json!(web_url));
            obj.insert("endpointUrl".to_string(), json!(base));
        }
        Ok(val)
    }
}

async fn read_bounded_json(resp: reqwest::Response, context: &str) -> Result<Value, String> {
    let (bytes, _) =
        read_bounded_http_body(resp, MAX_MEOWACC_AUTH_BODY_BYTES, "meowacc-auth", false).await?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{context}: {e}"))
}

async fn extract_error_message(resp: reqwest::Response) -> String {
    let status = resp.status();
    if let Ok((bytes, _)) = read_bounded_http_body(resp, 64 * 1024, "meowacc-err", true).await {
        if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
            if let Some(msg) = val["message"].as_str().or_else(|| val["error"].as_str()) {
                return msg.to_string();
            }
        }
    }
    format!("MEOW/ACC returned HTTP {}", status.as_u16())
}
