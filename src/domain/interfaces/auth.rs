// [LAYER: DOMAIN]
//! Pure DIP contracts for persisted OAuth account stores (`ICodexAccountStore`) and
//! fingerprint-only dead-key / budget-cooldown quarantine ledgers (`IKeyHealthStore`).

use crate::domain::types::key_health_types::{DeadKeyEntry, KeyHealthLedgerData};
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::xai_tool_types::XaiDeviceAuthChallenge;
use crate::domain::types::xai_usage_types::XaiUsageSnapshot;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

pub type AuthBoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Persisted ChatGPT / OpenAI Codex OAuth account store interface.
pub trait ICodexAccountStore: Send + Sync {
    fn has_active_account(&self) -> bool;
    /// Returns `true` when at least one saved ChatGPT/Codex OAuth account is NOT currently rate-limited.
    fn has_ready_account(&self) -> bool {
        self.has_active_account()
    }
    /// Dynamically probes live accessible model slugs from the connected ChatGPT/Codex backend
    /// (TTL-cached) so failover always selects the newest live model without hardcoded staleness.
    fn discover_live_models_async(&self) -> AuthBoxFuture<'_, Vec<String>> {
        Box::pin(async { Vec::new() })
    }
    fn active_access_token(&self) -> Option<String>;
    fn active_account_id(&self) -> Option<String>;
    fn rpc_snapshot(&self) -> serde_json::Value;
    fn switch_account(&self, target_id: &str) -> Result<serde_json::Value, String>;
    fn rename_account(&self, target_id: &str, new_label: &str)
        -> Result<serde_json::Value, String>;
    fn remove_account(&self, target_id: &str) -> Result<serde_json::Value, String>;
    fn sign_out(&self, all: bool) -> Result<serde_json::Value, String>;
    fn clear_limit(&self, target_id: &str) -> Result<serde_json::Value, String>;
    fn set_auto_switch(&self, enabled: bool) -> Result<serde_json::Value, String>;
    fn sign_in_async(
        &self,
        cancel: CancellationToken,
        on_browser_url: Box<dyn FnOnce(String) + Send>,
    ) -> AuthBoxFuture<'_, Result<serde_json::Value, String>>;
}

/// Persisted xAI / Grok OAuth account store interface (`xai-auth` via `auth.x.ai` & `cli-chat-proxy.grok.com`).
pub trait IXaiAccountStore: Send + Sync {
    fn has_active_account(&self) -> bool;
    /// Returns `true` when at least one saved xAI OAuth account is NOT currently rate-limited.
    fn has_ready_account(&self) -> bool {
        self.has_active_account()
    }
    /// Dynamically probes live accessible model slugs from `cli-chat-proxy.grok.com/v1/models-v2` (TTL-cached).
    fn discover_live_models_async(&self) -> AuthBoxFuture<'_, Vec<String>> {
        Box::pin(async { Vec::new() })
    }
    fn active_access_token(&self) -> Option<String>;
    fn rpc_snapshot(&self) -> serde_json::Value;
    fn switch_account(&self, target_id: &str) -> Result<serde_json::Value, String>;
    fn rename_account(&self, target_id: &str, new_label: &str)
        -> Result<serde_json::Value, String>;
    fn remove_account(&self, target_id: &str) -> Result<serde_json::Value, String>;
    fn sign_out(&self, all: bool) -> Result<serde_json::Value, String>;
    fn clear_limit(&self, target_id: &str) -> Result<serde_json::Value, String>;
    fn set_auto_switch(&self, enabled: bool) -> Result<serde_json::Value, String>;
    fn sign_in_async(
        &self,
        cancel: CancellationToken,
        on_browser_url: Box<dyn FnOnce(String) + Send>,
    ) -> AuthBoxFuture<'_, Result<serde_json::Value, String>>;
    fn import_grok_cli_async(&self) -> AuthBoxFuture<'_, Result<serde_json::Value, String>>;
    /// Performs the revision-pinned two-step OAuth usage lookup (`/v1/user` -> `/v1/billing?format=credits`).
    fn fetch_usage_async(&self) -> AuthBoxFuture<'_, Result<XaiUsageSnapshot, String>> {
        Box::pin(async { Err("xAI usage lookup is unavailable in this store.".to_string()) })
    }
    /// Initiates RFC 8628 xAI OAuth Device Authorization (`https://auth.x.ai/oauth2/device/code`).
    fn start_device_auth_async(&self) -> AuthBoxFuture<'_, Result<XaiDeviceAuthChallenge, String>> {
        Box::pin(async { Err("xAI device authorization is unavailable in this store.".to_string()) })
    }
    /// Polls xAI OAuth token endpoint for a previously initiated `device_code` and persists credentials on approval.
    fn poll_device_auth_once_async(
        &self,
        _device_code: String,
    ) -> AuthBoxFuture<'_, Result<serde_json::Value, String>> {
        Box::pin(async { Err("xAI device authorization polling is unavailable in this store.".to_string()) })
    }
    /// Completes a pending browser PKCE OAuth flow from a user-pasted full callback URL (`?code=...&state=...`).
    fn complete_redirect_url_async(
        &self,
        _redirect_url: String,
    ) -> AuthBoxFuture<'_, Result<serde_json::Value, String>> {
        Box::pin(async { Err("xAI redirect URL completion is unavailable in this store.".to_string()) })
    }
}

/// Pure DIP contract for executing HEAV3NS-MICRO's native xAI / Grok tool suite
/// (web search, X search, code interpreter, deep/multi-agent research, Imagine image/video, Voice TTS/STT, usage).
pub trait IXaiNativeClient: Send + Sync {
    fn execute_action<'a>(
        &'a self,
        args: &'a serde_json::Map<String, serde_json::Value>,
        cwd: &'a Path,
        active_model: &'a str,
        cancel: Option<&'a CancellationToken>,
    ) -> AuthBoxFuture<'a, Result<serde_json::Value, String>>;
}

/// Quarantine ledger contract for Dead-Key Sweeper & key-fingerprinted budget cooldowns
/// (stores SHA-256 fingerprints and masked previews ONLY — never plaintext keys).
pub trait IKeyHealthStore: Send + Sync {
    fn load_ledger(&self) -> KeyHealthLedgerData;
    fn record_dead_key(
        &self,
        slot: &str,
        raw_key: &str,
        reason: &str,
        http_status: Option<u16>,
    ) -> Result<Option<DeadKeyEntry>, String>;
    fn quarantined_entry(&self, slot: &str, raw_key: &str) -> Option<DeadKeyEntry>;
    fn clear_slot(&self, slot: &str) -> Result<usize, String>;
    fn clear_fingerprint(&self, slot: &str, fingerprint: &str) -> Result<bool, String>;
    fn prune_older_than(&self, max_age_ms: u64) -> Result<usize, String>;
    /// Persists a key-fingerprinted metered budget-exhaustion cooldown (zero plaintext secrets).
    fn record_budget_cooldown(
        &self,
        _slot: &str,
        _raw_key: &str,
        _until_ms: u64,
    ) -> Result<(), String> {
        Ok(())
    }
    /// Returns `Some(until_ms)` if this exact `(slot, raw_key)` fingerprint is still in budget cooldown.
    fn budget_cooldown_until(&self, _slot: &str, _raw_key: &str, _now_ms: u64) -> Option<u64> {
        None
    }
    /// Clears any persisted budget cooldown for `(slot, raw_key)` (e.g. after manual top-up/reset).
    fn clear_budget_cooldown(&self, _slot: &str, _raw_key: &str) -> Result<bool, String> {
        Ok(false)
    }
}
