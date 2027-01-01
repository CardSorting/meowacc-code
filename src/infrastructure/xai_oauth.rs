// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::{BoxFuture, IXaiAccountStore};
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::xai_account_types::{XaiAccountCredentials, XaiAccountStoreData};
use crate::domain::types::xai_tool_types::XaiDeviceAuthChallenge;
use crate::domain::types::xai_usage_types::XaiUsageSnapshot;
use crate::infrastructure::codex_oauth_http::random_bytes_32;
use crate::infrastructure::xai_oauth_extras::{fetch_xai_usage_snapshot, poll_xai_device_token_once, request_xai_device_authorization, XaiDevicePollOutcome};
use crate::infrastructure::xai_oauth_http::{bind_xai_callback_listener, discover_xai_live_models_cached, exchange_xai_code_for_tokens, invalidate_xai_models_cache, probe_xai_models_v2_live, read_grok_cli_credentials_from_path, refresh_xai_oauth_token, wait_for_xai_callback, XAI_OAUTH_AUTH_URL, XAI_OAUTH_CLIENT_ID, XAI_OAUTH_SCOPE, XAI_TOKEN_REFRESH_SKEW_MS};
use crate::infrastructure::workspace_state_dir::{read_file_private_confined, write_atomic_private};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::oauth_pkce::{build_xai_authorize_url, encode_base64url, encode_hex_lower, generate_pkce_challenge};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::OnceLock;
use tokio::sync::Mutex as AsyncMutex;

const MAX_XAI_OAUTH_STORE_BYTES: usize = 4 * 1024 * 1024;

static XAI_REFRESH_FLIGHT_LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
static XAI_STORE_IO_LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();
static XAI_PENDING_PKCE: OnceLock<std::sync::Mutex<Option<PendingXaiPkceSession>>> =
    OnceLock::new();

#[derive(Debug, Clone)]
struct PendingXaiPkceSession {
    state: String,
    verifier: String,
    redirect_uri: String,
    cancel: CancellationToken,
    created_at_ms: u64,
}

fn xai_pending_pkce_slot() -> &'static std::sync::Mutex<Option<PendingXaiPkceSession>> {
    XAI_PENDING_PKCE.get_or_init(|| std::sync::Mutex::new(None))
}

fn xai_refresh_flight_lock() -> &'static AsyncMutex<()> {
    XAI_REFRESH_FLIGHT_LOCK.get_or_init(|| AsyncMutex::new(()))
}

fn xai_store_io_lock() -> &'static std::sync::Mutex<()> {
    XAI_STORE_IO_LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

/// Persisted multi-account xAI / Grok OAuth store (`~/.heav3ns/xai-accounts.json`),
/// implementing `IXaiAccountStore` with single-flight refresh and `~/.grok/auth.json` reuse.
#[derive(Debug, Clone)]
pub struct XaiAccountStore {
    path: PathBuf,
}

impl XaiAccountStore {
    pub fn default_store() -> Self {
        Self {
            path: resolve_xai_accounts_path(),
        }
    }

    pub fn at_path(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn try_load_accounts_store(&self) -> Result<XaiAccountStoreData, String> {
        match read_file_private_confined(&self.path, MAX_XAI_OAUTH_STORE_BYTES) {
            Ok(Some(bytes)) => {
                let raw = String::from_utf8(bytes)
                    .map_err(|e| format!("Corrupt xAI accounts store UTF-8: {e}"))?;
                serde_json::from_str(&raw).map_err(|e| format!("Corrupt xAI accounts store: {e}"))
            }
            Ok(None) => Ok(XaiAccountStoreData::default()),
            Err(e) if e.contains("SYMLINK_REFUSED") => Err(format!(
                "OAUTH_SYMLINK_REFUSED: refusing to read xAI credentials through symlink '{}': {e}",
                self.path.display()
            )),
            Err(e) => Err(format!("Failed reading xAI accounts store: {e}")),
        }
    }

    pub fn load_accounts_store(&self) -> XaiAccountStoreData {
        let mut data = self.try_load_accounts_store().unwrap_or_default();
        if data.accounts.is_empty() && !data.auto_import_suppressed {
            let grok_path = resolve_grok_cli_auth_path();
            if let Ok(creds) = read_grok_cli_credentials_from_path(&grok_path) {
                let _io = lock_unpoison(xai_store_io_lock());
                let mut fresh = self.try_load_accounts_store().unwrap_or_default();
                if fresh.accounts.is_empty() && !fresh.auto_import_suppressed {
                    upsert_xai_account(&mut fresh, creds);
                    let _ = self.save_accounts_store(&fresh);
                    data = fresh;
                } else {
                    data = fresh;
                }
            }
        }
        data
    }

    pub fn save_accounts_store(&self, data: &XaiAccountStoreData) -> Result<(), String> {
        let serialized = serde_json::to_string_pretty(data)
            .map_err(|e| format!("Failed to serialize xAI accounts: {e}"))?;
        write_atomic_private(&self.path, serialized.as_bytes()).map_err(|e| {
            if e.contains("SYMLINK_REFUSED") {
                format!(
                    "OAUTH_SYMLINK_REFUSED: refusing to write xAI credentials through symlink '{}': {e}",
                    self.path.display()
                )
            } else {
                format!("Failed to persist xAI accounts file: {e}")
            }
        })
    }

    pub fn rpc_snapshot(&self) -> Value {
        snapshot_value(&self.load_accounts_store())
    }

    pub fn switch_account(&self, target_id: &str) -> Result<Value, String> {
        let _io = lock_unpoison(xai_store_io_lock());
        let mut data = self.try_load_accounts_store()?;
        if !data.accounts.iter().any(|a| a.id == target_id) {
            return Err(format!("xAI account '{target_id}' was not found."));
        }
        data.active_id = Some(target_id.to_string());
        self.save_accounts_store(&data)?;
        invalidate_xai_models_cache();
        Ok(snapshot_value(&data))
    }

    pub fn rename_account(&self, target_id: &str, new_label: &str) -> Result<Value, String> {
        let trimmed = new_label.trim();
        if trimmed.is_empty() {
            return Err("Account name cannot be empty.".to_string());
        }
        let _io = lock_unpoison(xai_store_io_lock());
        let mut data = self.try_load_accounts_store()?;
        let Some(acc) = data.accounts.iter_mut().find(|a| a.id == target_id) else {
            return Err(format!("xAI account '{target_id}' was not found."));
        };
        acc.label = trimmed.chars().take(100).collect();
        acc.updated_at_ms = now_ms();
        self.save_accounts_store(&data)?;
        Ok(snapshot_value(&data))
    }

    pub fn remove_account(&self, target_id: &str) -> Result<Value, String> {
        let _io = lock_unpoison(xai_store_io_lock());
        let mut data = self.try_load_accounts_store()?;
        let before = data.accounts.len();
        data.accounts.retain(|a| a.id != target_id);
        if data.accounts.len() == before {
            return Err(format!("xAI account '{target_id}' was not found."));
        }
        if data.active_id.as_deref() == Some(target_id) {
            data.active_id = data.accounts.first().map(|a| a.id.clone());
        }
        if data.accounts.is_empty() {
            data.auto_import_suppressed = true;
        }
        self.save_accounts_store(&data)?;
        invalidate_xai_models_cache();
        Ok(snapshot_value(&data))
    }

    pub fn sign_out(&self, all: bool) -> Result<Value, String> {
        let _io = lock_unpoison(xai_store_io_lock());
        let mut data = self.try_load_accounts_store()?;
        if all {
            data.accounts.clear();
            data.active_id = None;
        } else if let Some(active) = data.active_id.clone() {
            data.accounts.retain(|a| a.id != active);
            data.active_id = data.accounts.first().map(|a| a.id.clone());
        }
        if data.accounts.is_empty() {
            data.auto_import_suppressed = true;
        }
        self.save_accounts_store(&data)?;
        invalidate_xai_models_cache();
        Ok(snapshot_value(&data))
    }

    pub fn clear_limit(&self, target_id: &str) -> Result<Value, String> {
        let _io = lock_unpoison(xai_store_io_lock());
        let mut data = self.try_load_accounts_store()?;
        let Some(acc) = data.accounts.iter_mut().find(|a| a.id == target_id) else {
            return Err(format!("xAI account '{target_id}' was not found."));
        };
        acc.limited_until_ms = None;
        acc.limit_estimated = false;
        acc.updated_at_ms = now_ms();
        self.save_accounts_store(&data)?;
        Ok(snapshot_value(&data))
    }

    pub fn set_auto_switch(&self, enabled: bool) -> Result<Value, String> {
        let _io = lock_unpoison(xai_store_io_lock());
        let mut data = self.try_load_accounts_store()?;
        data.auto_switch = enabled;
        self.save_accounts_store(&data)?;
        Ok(snapshot_value(&data))
    }

    /// Runs the xAI OAuth PKCE S256 browser sign-in flow (`auth.x.ai/oauth2/authorize`) and saves the account.
    pub async fn sign_in<F>(
        &self,
        cancel: CancellationToken,
        on_browser_url: F,
    ) -> Result<Value, String>
    where
        F: FnOnce(String),
    {
        let verifier = encode_base64url(&random_bytes_32()?);
        let state = encode_hex_lower(&random_bytes_32()?[..16]);
        let nonce = encode_hex_lower(&random_bytes_32()?[..16]);
        let challenge = generate_pkce_challenge(&verifier);

        let (listener, redirect_uri) = bind_xai_callback_listener(&cancel).await?;
        let auth_url = build_xai_authorize_url(
            XAI_OAUTH_AUTH_URL,
            XAI_OAUTH_CLIENT_ID,
            &redirect_uri,
            XAI_OAUTH_SCOPE,
            &challenge,
            &state,
            &nonce,
        );
        {
            *lock_unpoison(xai_pending_pkce_slot()) = Some(PendingXaiPkceSession {
                state: state.clone(),
                verifier: verifier.clone(),
                redirect_uri: redirect_uri.clone(),
                cancel: cancel.clone(),
                created_at_ms: now_ms(),
            });
        }
        on_browser_url(auth_url);

        let wait_res = wait_for_xai_callback(listener, &state, &cancel).await;
        {
            let mut slot = lock_unpoison(xai_pending_pkce_slot());
            if slot.as_ref().is_some_and(|p| p.state == state) {
                *slot = None;
            }
        }
        let code = wait_res?;
        if cancel.is_cancelled() {
            return Err("xAI Grok sign-in was cancelled.".to_string());
        }

        let creds = exchange_xai_code_for_tokens(&code, &redirect_uri, &verifier).await?;
        let (access_checked, models) = probe_xai_models_v2_live(&creds.access_token).await;

        let (data, created) = {
            let _io = lock_unpoison(xai_store_io_lock());
            let mut data = self.try_load_accounts_store()?;
            data.auto_import_suppressed = false;
            let created = upsert_xai_account(&mut data, creds.clone());
            self.save_accounts_store(&data)?;
            invalidate_xai_models_cache();
            (data, created)
        };

        let mut out = snapshot_value(&data);
        if let Some(obj) = out.as_object_mut() {
            obj.insert("created".to_string(), json!(created));
            obj.insert("accessChecked".to_string(), json!(access_checked));
            obj.insert("modelCount".to_string(), json!(models.len()));
            obj.insert(
                "account".to_string(),
                json!({ "id": creds.id, "label": creds.label }),
            );
        }
        Ok(out)
    }

    /// Completes a pending browser PKCE flow from a user-pasted full callback URL (`?code=...&state=...`).
    /// Raw authorization codes without a matching OAuth `state` are explicitly rejected (`pi-xai-oauth` invariant).
    pub async fn complete_redirect_url(&self, raw_redirect_url: &str) -> Result<Value, String> {
        let trimmed = raw_redirect_url.trim();
        let query = trimmed
            .split_once('?')
            .map(|(_, q)| q.split('#').next().unwrap_or(q))
            .ok_or_else(|| {
                "Paste the full redirect URL containing both ?code=... and &state=... (raw codes are rejected for CSRF protection)."
                    .to_string()
            })?;
        let params = crate::plumbing::oauth_pkce::parse_query_params(query);
        let state = params
            .get("state")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Redirect URL is missing the OAuth state parameter.".to_string())?;
        if let Some(err) = params.get("error") {
            let desc = params
                .get("error_description")
                .cloned()
                .unwrap_or_else(|| err.clone());
            return Err(format!("xAI Grok sign-in failed: {desc}"));
        }
        let code = params
            .get("code")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Redirect URL is missing the authorization code.".to_string())?
            .clone();

        let pending = {
            let mut slot = lock_unpoison(xai_pending_pkce_slot());
            let Some(p) = slot.as_ref() else {
                return Err("No active xAI browser sign-in session is waiting for a callback. Start 'Sign in with Grok' first.".to_string());
            };
            if now_ms().saturating_sub(p.created_at_ms) > 5 * 60_000 {
                *slot = None;
                return Err("The pending xAI sign-in session expired. Start 'Sign in with Grok' again.".to_string());
            }
            if !crate::plumbing::text_tokens::constant_time_eq(state.as_bytes(), p.state.as_bytes()) {
                return Err("OAuth state mismatch — refusing pasted redirect URL.".to_string());
            }
            slot.take().unwrap()
        };
        pending.cancel.cancel();

        let creds =
            exchange_xai_code_for_tokens(&code, &pending.redirect_uri, &pending.verifier).await?;
        let (access_checked, models) = probe_xai_models_v2_live(&creds.access_token).await;
        let (data, created) = {
            let _io = lock_unpoison(xai_store_io_lock());
            let mut data = self.try_load_accounts_store()?;
            data.auto_import_suppressed = false;
            let created = upsert_xai_account(&mut data, creds.clone());
            self.save_accounts_store(&data)?;
            invalidate_xai_models_cache();
            (data, created)
        };
        let mut out = snapshot_value(&data);
        if let Some(obj) = out.as_object_mut() {
            obj.insert("created".to_string(), json!(created));
            obj.insert("completedViaRedirectPaste".to_string(), json!(true));
            obj.insert("accessChecked".to_string(), json!(access_checked));
            obj.insert("modelCount".to_string(), json!(models.len()));
            obj.insert(
                "account".to_string(),
                json!({ "id": creds.id, "label": creds.label }),
            );
        }
        Ok(out)
    }

    /// Fetches validated subscription usage for the active xAI OAuth account (`/v1/user` -> `/v1/billing?format=credits`).
    pub async fn fetch_usage(&self) -> Result<XaiUsageSnapshot, String> {
        let token = self
            .get_valid_active_credentials()
            .await?
            .ok_or_else(|| "No active xAI Grok OAuth account is signed in.".to_string())?;
        fetch_xai_usage_snapshot(&token).await
    }

    /// Initiates RFC 8628 xAI OAuth Device Authorization (`auth.x.ai/oauth2/device/code`).
    pub async fn start_device_auth(&self) -> Result<XaiDeviceAuthChallenge, String> {
        request_xai_device_authorization().await
    }

    /// Performs one poll of an initiated RFC 8628 xAI device code and persists the account upon approval.
    pub async fn poll_device_auth_once(&self, device_code: &str) -> Result<Value, String> {
        match poll_xai_device_token_once(device_code).await? {
            XaiDevicePollOutcome::Pending => Ok(json!({ "status": "pending" })),
            XaiDevicePollOutcome::SlowDown(interval) => {
                Ok(json!({ "status": "slow_down", "intervalSeconds": interval }))
            }
            XaiDevicePollOutcome::Denied => Ok(json!({
                "status": "denied",
                "error": "xAI device authorization was denied."
            })),
            XaiDevicePollOutcome::Expired => Ok(json!({
                "status": "expired",
                "error": "xAI device authorization expired; start a new device sign-in."
            })),
            XaiDevicePollOutcome::Approved(creds) => {
                let (access_checked, models) = probe_xai_models_v2_live(&creds.access_token).await;
                let (data, created) = {
                    let _io = lock_unpoison(xai_store_io_lock());
                    let mut data = self.try_load_accounts_store()?;
                    let created = upsert_xai_account(&mut data, (*creds).clone());
                    self.save_accounts_store(&data)?;
                    invalidate_xai_models_cache();
                    (data, created)
                };
                let mut out = snapshot_value(&data);
                if let Some(obj) = out.as_object_mut() {
                    obj.insert("status".to_string(), json!("approved"));
                    obj.insert("created".to_string(), json!(created));
                    obj.insert("accessChecked".to_string(), json!(access_checked));
                    obj.insert("modelCount".to_string(), json!(models.len()));
                    obj.insert(
                        "account".to_string(),
                        json!({ "id": creds.id, "label": creds.label }),
                    );
                }
                Ok(out)
            }
        }
    }

    /// Imports official Grok CLI credentials from `~/.grok/auth.json` (refreshing if needed).
    pub async fn import_grok_cli(&self) -> Result<Value, String> {
        let grok_path = resolve_grok_cli_auth_path();
        let mut creds = read_grok_cli_credentials_from_path(&grok_path)?;
        let expired = creds
            .expires_at_ms
            .is_some_and(|exp| exp <= now_ms().saturating_add(XAI_TOKEN_REFRESH_SKEW_MS));
        if expired {
            if let Some(ref rt) = creds.refresh_token.clone().filter(|s| !s.is_empty()) {
                creds = refresh_xai_oauth_token(rt, &creds).await?;
            }
        }
        let (access_checked, models) = probe_xai_models_v2_live(&creds.access_token).await;
        let (data, created) = {
            let _io = lock_unpoison(xai_store_io_lock());
            let mut data = self.try_load_accounts_store()?;
            data.auto_import_suppressed = false;
            let created = upsert_xai_account(&mut data, creds.clone());
            self.save_accounts_store(&data)?;
            invalidate_xai_models_cache();
            (data, created)
        };
        let mut out = snapshot_value(&data);
        if let Some(obj) = out.as_object_mut() {
            obj.insert("imported".to_string(), json!(true));
            obj.insert("created".to_string(), json!(created));
            obj.insert("accessChecked".to_string(), json!(access_checked));
            obj.insert("modelCount".to_string(), json!(models.len()));
            obj.insert(
                "account".to_string(),
                json!({ "id": creds.id, "label": creds.label }),
            );
        }
        Ok(out)
    }

    /// Returns a fresh access token for the active xAI account, auto-switching away from
    /// rate-limited accounts and refreshing single-flight when near expiry.
    pub async fn get_valid_active_credentials(&self) -> Result<Option<String>, String> {
        let mut data = self.load_accounts_store();
        let now = now_ms();
        let mut chosen = active_xai_account(&data).cloned();
        if let Some(ref cur) = chosen {
            let cur_limited = cur.limited_until_ms.is_some_and(|u| u > now);
            if cur_limited && data.auto_switch {
                if let Some(ready) = data
                    .accounts
                    .iter()
                    .find(|a| a.id != cur.id && a.limited_until_ms.is_none_or(|u| u <= now))
                    .cloned()
                {
                    let _io = lock_unpoison(xai_store_io_lock());
                    if let Ok(mut fresh) = self.try_load_accounts_store() {
                        fresh.active_id = Some(ready.id.clone());
                        let _ = self.save_accounts_store(&fresh);
                        data = fresh;
                    }
                    chosen = Some(ready);
                }
            }
        }
        let Some(active) = chosen else {
            return Ok(None);
        };
        let expired = active
            .expires_at_ms
            .is_some_and(|exp| exp <= now.saturating_add(XAI_TOKEN_REFRESH_SKEW_MS));
        if expired {
            return self.refresh_account(&active.id, None).await.map(Some);
        }
        let _ = data;
        Ok(Some(active.access_token))
    }

    /// Forces an OAuth token refresh for the active xAI account (e.g. after HTTP 401).
    pub async fn force_refresh_active(&self, rejected_token: &str) -> Result<String, String> {
        let data = self.load_accounts_store();
        let active = active_xai_account(&data)
            .ok_or_else(|| "No active xAI Grok OAuth account is signed in.".to_string())?;
        self.refresh_account(&active.id, Some(rejected_token)).await
    }

    async fn refresh_account(
        &self,
        id: &str,
        rejected_token: Option<&str>,
    ) -> Result<String, String> {
        let store = self.clone();
        let target_id = id.to_string();
        let rejected = rejected_token.map(String::from);
        tokio::spawn(async move {
            let _guard = xai_refresh_flight_lock().lock().await;
            let data = store.try_load_accounts_store()?;
            let current = data
                .accounts
                .iter()
                .find(|a| a.id == target_id)
                .cloned()
                .ok_or_else(|| "Active xAI Grok account no longer exists.".to_string())?;
            let now = now_ms();
            let still_valid = current
                .expires_at_ms
                .is_some_and(|exp| exp > now.saturating_add(XAI_TOKEN_REFRESH_SKEW_MS));
            let already_rotated = rejected
                .as_deref()
                .is_some_and(|rej| current.access_token != rej);
            if (rejected.is_none() && still_valid) || already_rotated {
                return Ok(current.access_token);
            }
            let refresh_tok = current
                .refresh_token
                .clone()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    "xAI Grok session expired and has no refresh token. Sign in again.".to_string()
                })?;

            let refreshed = refresh_xai_oauth_token(&refresh_tok, &current).await?;
            let result = refreshed.access_token.clone();
            let _io = lock_unpoison(xai_store_io_lock());
            let mut data = store.try_load_accounts_store()?;
            if let Some(slot) = data.accounts.iter_mut().find(|a| a.id == target_id) {
                slot.access_token = refreshed.access_token;
                slot.refresh_token = refreshed.refresh_token;
                slot.id_token = refreshed.id_token;
                slot.expires_at_ms = refreshed.expires_at_ms;
                slot.subject = refreshed.subject;
                slot.email = refreshed.email;
                slot.updated_at_ms = refreshed.updated_at_ms;
            }
            store.save_accounts_store(&data)?;
            Ok(result)
        })
        .await
        .map_err(|e| format!("xAI OAuth refresh task panicked: {e}"))?
    }

    pub fn record_rate_limit(&self, retry_after_ms: Option<u64>) {
        let _ = self.record_rate_limit_and_check_switched(retry_after_ms);
    }

    pub fn record_rate_limit_and_check_switched(&self, retry_after_ms: Option<u64>) -> bool {
        let _io = lock_unpoison(xai_store_io_lock());
        let Ok(mut data) = self.try_load_accounts_store() else {
            return false;
        };
        let now = now_ms();
        let until = now.saturating_add(retry_after_ms.unwrap_or(15 * 60_000).max(5_000));
        let mut switched = false;
        if let Some(active_id) = data.active_id.clone() {
            if let Some(acc) = data.accounts.iter_mut().find(|a| a.id == active_id) {
                acc.limited_until_ms = Some(until);
                acc.limit_estimated = retry_after_ms.is_none();
                acc.updated_at_ms = now;
            }
            if data.auto_switch {
                if let Some(next) = data
                    .accounts
                    .iter()
                    .find(|a| a.id != active_id && a.limited_until_ms.is_none_or(|u| u <= now))
                {
                    data.active_id = Some(next.id.clone());
                    switched = true;
                }
            }
            let _ = self.save_accounts_store(&data);
        }
        switched
    }
}

impl IXaiAccountStore for XaiAccountStore {
    fn has_active_account(&self) -> bool {
        let data = self.load_accounts_store();
        active_xai_account(&data).is_some()
    }

    fn has_ready_account(&self) -> bool {
        let data = self.load_accounts_store();
        let now = now_ms();
        data.accounts
            .iter()
            .any(|a| a.limited_until_ms.is_none_or(|u| u <= now))
    }

    fn discover_live_models_async(&self) -> BoxFuture<'_, Vec<String>> {
        Box::pin(async move {
            let Ok(Some(token)) = self.get_valid_active_credentials().await else {
                return Vec::new();
            };
            discover_xai_live_models_cached(&token).await
        })
    }

    fn active_access_token(&self) -> Option<String> {
        let data = self.load_accounts_store();
        active_xai_account(&data).map(|a| a.access_token.clone())
    }

    fn rpc_snapshot(&self) -> Value {
        Self::rpc_snapshot(self)
    }

    fn switch_account(&self, target_id: &str) -> Result<Value, String> {
        Self::switch_account(self, target_id)
    }

    fn rename_account(&self, target_id: &str, new_label: &str) -> Result<Value, String> {
        Self::rename_account(self, target_id, new_label)
    }

    fn remove_account(&self, target_id: &str) -> Result<Value, String> {
        Self::remove_account(self, target_id)
    }

    fn sign_out(&self, all: bool) -> Result<Value, String> {
        Self::sign_out(self, all)
    }

    fn clear_limit(&self, target_id: &str) -> Result<Value, String> {
        Self::clear_limit(self, target_id)
    }

    fn set_auto_switch(&self, enabled: bool) -> Result<Value, String> {
        Self::set_auto_switch(self, enabled)
    }

    fn sign_in_async(
        &self,
        cancel: CancellationToken,
        on_browser_url: Box<dyn FnOnce(String) + Send>,
    ) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async move { self.sign_in(cancel, on_browser_url).await })
    }

    fn import_grok_cli_async(&self) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async move { self.import_grok_cli().await })
    }

    fn fetch_usage_async(&self) -> BoxFuture<'_, Result<XaiUsageSnapshot, String>> {
        Box::pin(async move { self.fetch_usage().await })
    }

    fn start_device_auth_async(&self) -> BoxFuture<'_, Result<XaiDeviceAuthChallenge, String>> {
        Box::pin(async move { self.start_device_auth().await })
    }

    fn poll_device_auth_once_async(&self, device_code: String) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async move { self.poll_device_auth_once(&device_code).await })
    }

    fn complete_redirect_url_async(&self, redirect_url: String) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async move { self.complete_redirect_url(&redirect_url).await })
    }
}

fn resolve_xai_accounts_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("HEAV3NS_XAI_ACCOUNTS_PATH") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let base = std::env::var("HOME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(|h| PathBuf::from(h).join(".heav3ns"))
        .unwrap_or_else(|| std::env::temp_dir().join("heav3ns-state"));
    base.join("xai-accounts.json")
}

fn resolve_grok_cli_auth_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("HEAV3NS_GROK_CLI_AUTH_PATH") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let home = std::env::var("HOME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("heav3ns-home"));
    home.join(".grok").join("auth.json")
}

fn active_xai_account(data: &XaiAccountStoreData) -> Option<&XaiAccountCredentials> {
    data.active_id
        .as_deref()
        .and_then(|id| data.accounts.iter().find(|a| a.id == id))
        .or_else(|| data.accounts.first())
}

fn snapshot_value(data: &XaiAccountStoreData) -> Value {
    let summaries = data.summaries(now_ms());
    let saved = !summaries.is_empty();
    let active_summary = summaries
        .iter()
        .find(|s| s.active)
        .or_else(|| summaries.first());
    let mut obj = json!({
        "saved": saved,
        "accounts": summaries,
        "autoSwitch": data.auto_switch,
    });
    if let Some(active) = active_summary {
        obj["account"] = json!({ "id": active.id, "label": active.label });
    }
    obj
}

pub(crate) fn upsert_xai_account(
    data: &mut XaiAccountStoreData,
    mut incoming: XaiAccountCredentials,
) -> bool {
    let existing_idx = data.accounts.iter().position(|a| {
        (incoming.subject.is_some() && a.subject == incoming.subject)
            || (incoming.email.is_some() && a.email == incoming.email)
            || a.id == incoming.id
    });
    if let Some(idx) = existing_idx {
        incoming.id = data.accounts[idx].id.clone();
        if !data.accounts[idx].label.is_empty()
            && !data.accounts[idx].label.starts_with("xAI Grok")
        {
            incoming.label = data.accounts[idx].label.clone();
        }
        data.accounts[idx] = incoming.clone();
        data.active_id = Some(incoming.id);
        false
    } else {
        if data.accounts.len() >= 16 {
            data.accounts.pop();
        }
        let id = incoming.id.clone();
        data.accounts.insert(0, incoming);
        data.active_id = Some(id);
        true
    }
}
