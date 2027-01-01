// [LAYER: INFRASTRUCTURE]
//! Hardened MEOW/ACC authentication, mandatory Terms/Privacy/Telemetry consent enrollment,
//! browser device-link flow, workspace switching, and `0o600` atomic credential storage.

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde_json::{json, Value};

use crate::domain::types::meowacc_types::{
    normalize_tier_slug, LegalConsentSnapshot, MeowAccBinding, MeowAccSummary,
    MeowAccWorkspaceOption, NativeClientPermissions, DEFAULT_MEOWACC_ENDPOINT,
};
use crate::plumbing::hash_and_math::now_ms;

static MEOWACC_STORE_LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();

fn store_lock() -> &'static std::sync::Mutex<()> {
    MEOWACC_STORE_LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

pub fn resolve_default_endpoint() -> String {
    std::env::var("MEOWACC_ENDPOINT")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_MEOWACC_ENDPOINT.to_string())
}

pub fn resolve_meowacc_auth_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("HEAV3NS_MEOWACC_AUTH_PATH") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let base = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(|h| PathBuf::from(h).join(".heav3ns"))
        .unwrap_or_else(|| std::env::temp_dir().join("heav3ns-state"));
    base.join("meowacc_auth.json")
}

/// Resolves or creates a single persistent per-machine device ID so reopening or upgrading
/// the app never registers a duplicate device.
pub fn resolve_or_create_device_id(auth_path: &std::path::Path) -> String {
    if let Ok(explicit) = std::env::var("HEAV3NS_DEVICE_ID") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let device_id_path = auth_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("device_id");
    if let Ok(existing) = fs::read_to_string(&device_id_path) {
        let trimmed = existing.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    // Reuse existing macOS native client-id if present so existing installations keep identity.
    if let Ok(home) = std::env::var("HOME") {
        let app_support_id = PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("HEAV3NS-CODE")
            .join("client-id");
        if let Ok(existing) = fs::read_to_string(&app_support_id) {
            let trimmed = existing.trim();
            if !trimmed.is_empty() {
                persist_device_id(&device_id_path, trimmed);
                return trimmed.to_string();
            }
        }
    }
    let generated = generate_stable_device_uuid();
    persist_device_id(&device_id_path, &generated);
    generated
}

fn persist_device_id(path: &std::path::Path, id: &str) {
    let _ = crate::infrastructure::workspace_state_dir::write_atomic_private(path, id.as_bytes());
}

fn generate_stable_device_uuid() -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(now_ms().to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    if let Ok(user) = std::env::var("USER").or_else(|_| std::env::var("USERNAME")) {
        hasher.update(user.as_bytes());
    }
    if let Ok(host) = std::env::var("HOSTNAME").or_else(|_| std::env::var("COMPUTERNAME")) {
        hasher.update(host.as_bytes());
    }
    let digest = hasher.finalize();
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-4{:01x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3],
        digest[4], digest[5],
        digest[6] & 0x0f, digest[7],
        (digest[8] & 0x3f) | 0x80, digest[9],
        digest[10], digest[11], digest[12], digest[13], digest[14], digest[15]
    )
}

pub(crate) fn stable_device_label(device_id: &str) -> String {
    let suffix: String = device_id.chars().rev().take(6).collect::<String>().chars().rev().collect();
    format!("MEOWACC ({}/{} · {})", std::env::consts::OS, std::env::consts::ARCH, suffix)
}

pub(crate) fn is_explicit_token_revocation(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    [
        "token_revoked",
        "seat_revoked",
        "session_revoked",
        "device_revoked",
        "account_deleted",
        "revoked",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

#[derive(Debug, Clone)]
pub struct MeowAccAuthStore {
    pub(crate) path: PathBuf,
}

impl MeowAccAuthStore {
    pub fn default_store() -> Self {
        Self {
            path: resolve_meowacc_auth_path(),
        }
    }

    pub fn at_path(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn load_binding(&self) -> Option<MeowAccBinding> {
        use std::io::Read;
        let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
        let mut opts = fs::OpenOptions::new();
        opts.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW);
        }
        let file = opts.open(&self.path).ok()?;
        let mut buf = Vec::new();
        file.take(1024 * 1024 + 1).read_to_end(&mut buf).ok()?;
        if buf.len() > 1024 * 1024 {
            return None;
        }
        serde_json::from_slice(&buf).ok()
    }

    pub fn save_binding(&self, binding: &MeowAccBinding) -> Result<(), String> {
        let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
        let serialized = serde_json::to_string_pretty(binding)
            .map_err(|e| format!("Failed serializing MEOW/ACC binding: {e}"))?;
        crate::infrastructure::workspace_state_dir::write_atomic_private(
            &self.path,
            serialized.as_bytes(),
        )
        .map_err(|e| format!("Failed persisting MEOW/ACC binding: {e}"))
    }

    pub fn clear_binding(&self) -> Result<(), String> {
        let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Failed removing MEOW/ACC binding: {e}")),
        }
    }

    pub fn summary(&self) -> MeowAccSummary {
        match self.load_binding() {
            Some(b) => b.to_summary(),
            None => MeowAccSummary::signed_out(resolve_default_endpoint()),
        }
    }

    pub fn rpc_snapshot(&self) -> Value {
        serde_json::to_value(self.summary()).unwrap_or_else(|_| json!({ "authenticated": false }))
    }

    /// Resolves the canonical web URL for MEOW/ACC's dedicated Harness Pareto Trends pages
    /// (`/harnesses/trends` or `/harnesses/trends/{frontier|latency|cache|volume|ecosystem}`).
    pub fn build_harness_trends_url(
        &self,
        endpoint: Option<&str>,
        trend: Option<&str>,
        locale: Option<&str>,
    ) -> Result<String, String> {
        let base_override = endpoint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| self.load_binding().map(|b| b.endpoint_url));
        let base = sanitize_endpoint(base_override.as_deref())?;
        let slug = sanitize_harness_trend_slug(trend)?;
        let mut url = match slug {
            Some(s) => format!("{base}/harnesses/trends/{s}"),
            None => format!("{base}/harnesses/trends"),
        };
        if let Some(lang) = locale
            .map(|l| l.trim().to_ascii_lowercase())
            .filter(|l| matches!(l.as_str(), "en" | "es" | "ja" | "zh" | "de" | "fr"))
        {
            if lang != "en" {
                url.push_str(&format!("?lang={lang}"));
            }
        }
        Ok(url)
    }

    /// Resolves the canonical web URL for MEOW/ACC CreditWatch — Independent Provider Ratings Agency
    /// (`/creditwatch`, optionally deep-linked to a specific provider credit opinion and terminal tab).
    pub fn build_creditwatch_url(
        &self,
        endpoint: Option<&str>,
        provider_id: Option<&str>,
        tab: Option<&str>,
    ) -> Result<String, String> {
        let base_override = endpoint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| self.load_binding().map(|b| b.endpoint_url));
        let base = sanitize_endpoint(base_override.as_deref())?;
        let provider_slug = sanitize_creditwatch_provider_slug(provider_id)?;
        let tab_slug = sanitize_creditwatch_tab(tab)?;
        let mut url = format!("{base}/creditwatch");
        let mut params: Vec<String> = Vec::new();
        if let Some(t) = tab_slug {
            params.push(format!("tab={t}"));
        } else if provider_slug.is_some() {
            params.push("tab=opinions".to_string());
        }
        if let Some(p) = provider_slug {
            params.push(format!("provider={p}"));
        }
        if !params.is_empty() {
            url.push('?');
            url.push_str(&params.join("&"));
        }
        Ok(url)
    }
}

pub const SUPPORTED_CREDITWATCH_TABS: [&str; 7] = [
    "registry",
    "creditwatch",
    "actions",
    "opinions",
    "methodology",
    "desk",
    "surveillance",
];

fn sanitize_creditwatch_tab(raw: Option<&str>) -> Result<Option<&'static str>, String> {
    let Some(cleaned) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let lower = cleaned.to_ascii_lowercase();
    for tab in SUPPORTED_CREDITWATCH_TABS {
        if lower == tab {
            return Ok(Some(tab));
        }
    }
    Err(format!(
        "Unsupported CreditWatch tab '{cleaned}'. Expected one of: registry, creditwatch, actions, opinions, methodology, desk, surveillance."
    ))
}

pub(crate) fn sanitize_creditwatch_provider_slug(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(cleaned) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let lower = cleaned.to_ascii_lowercase();
    if lower.len() > 64
        || lower.starts_with('.')
        || lower.contains("..")
        || !lower
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(format!(
            "Invalid CreditWatch provider slug '{cleaned}'. Use lowercase ASCII alphanumerics, '-', '_', or '.'."
        ));
    }
    Ok(Some(lower))
}

pub const SUPPORTED_HARNESS_TREND_SLUGS: [&str; 5] =
    ["frontier", "latency", "cache", "volume", "ecosystem"];

pub(crate) fn sanitize_harness_trend_slug(raw: Option<&str>) -> Result<Option<&'static str>, String> {
    let Some(cleaned) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let lower = cleaned.to_ascii_lowercase();
    for slug in SUPPORTED_HARNESS_TREND_SLUGS {
        if lower == slug {
            return Ok(Some(slug));
        }
    }
    Err(format!(
        "Unsupported harness trend '{cleaned}'. Expected one of: frontier, latency, cache, volume, ecosystem."
    ))
}

pub(crate) fn sanitize_ranking_window(raw: Option<&str>) -> &'static str {
    match raw
        .map(str::trim)
        .unwrap_or("all")
        .to_ascii_lowercase()
        .as_str()
    {
        "24h" => "24h",
        "7d" => "7d",
        "30d" => "30d",
        _ => "all",
    }
}

pub(crate) fn sanitize_endpoint(raw: Option<&str>) -> Result<String, String> {
    let url = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(resolve_default_endpoint)
        .trim_end_matches('/')
        .to_string();
    let is_loopback = crate::plumbing::egress_guard::is_loopback_endpoint(&url);
    let parsed = reqwest::Url::parse(&url).map_err(|_| {
        "MEOW/ACC endpoint must use https:// (or http://127.0.0.1 for local development)."
            .to_string()
    })?;
    let scheme_ok = parsed.scheme() == "https" || (parsed.scheme() == "http" && is_loopback);
    if !scheme_ok || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(
            "MEOW/ACC endpoint must use https:// (or http://127.0.0.1 for local development)."
                .to_string(),
        );
    }
    crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(&url, is_loopback)?;
    crate::plumbing::egress_guard::enforce_local_only_egress(&url)?;
    Ok(url)
}

pub(crate) fn parse_workspaces(arr: &[Value]) -> Vec<MeowAccWorkspaceOption> {
    arr.iter()
        .filter_map(|w| {
            Some(MeowAccWorkspaceOption {
                org_id: w["org_id"].as_str()?.to_string(),
                name: w["name"].as_str()?.to_string(),
                tier: w["tier"].as_str().unwrap_or("studio").to_string(),
                cost_center_code: w["cost_center_code"].as_str().unwrap_or("").to_string(),
                seat_limit: w["seat_limit"].as_u64().unwrap_or(1) as usize,
                active: w["active"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

pub(crate) fn parse_binding_manifest(
    endpoint: &str,
    v: &Value,
    device_id: &str,
    consent_confirmed: bool,
) -> Result<MeowAccBinding, String> {
    let bearer_token = v["bearer_token"]
        .as_str()
        .or_else(|| v["bearerToken"].as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Missing bearer_token in MEOW/ACC response".to_string())?
        .to_string();
    let legal_consent = v["legal_consent"]
        .as_object()
        .or_else(|| v["legalConsent"].as_object())
        .map(|c| LegalConsentSnapshot {
            terms_version: c
                .get("terms_version")
                .or_else(|| c.get("termsVersion"))
                .and_then(|x| x.as_str())
                .unwrap_or("2026.12")
                .to_string(),
            privacy_version: c
                .get("privacy_version")
                .or_else(|| c.get("privacyVersion"))
                .and_then(|x| x.as_str())
                .unwrap_or("2026.12")
                .to_string(),
            telemetry_policy_version: c
                .get("telemetry_policy_version")
                .or_else(|| c.get("telemetryPolicyVersion"))
                .and_then(|x| x.as_str())
                .unwrap_or("2026.12")
                .to_string(),
            accepted_at: c
                .get("accepted_at")
                .or_else(|| c.get("acceptedAt"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
        })
        .or_else(|| {
            let server_accepted = v["legal_accepted"].as_bool()
                .or_else(|| v["legalAccepted"].as_bool())
                .unwrap_or(false);
            if consent_confirmed || server_accepted {
                Some(LegalConsentSnapshot {
                    terms_version: "2026.12".to_string(),
                    privacy_version: "2026.12".to_string(),
                    telemetry_policy_version: "2026.12".to_string(),
                    accepted_at: format!("{}", now_ms()),
                })
            } else {
                None
            }
        });
    let plan_tier = normalize_tier_slug(
        v["plan_tier"]
            .as_str()
            .or_else(|| v["planTier"].as_str())
            .unwrap_or("solo"),
    )
    .to_string();
    let seat_role = v["seat_role"]
        .as_str()
        .or_else(|| v["seatRole"].as_str())
        .unwrap_or("owner")
        .to_string();
    let native_permissions = Some(NativeClientPermissions::derive(
        &plan_tier,
        &seat_role,
        false,
    ));
    Ok(MeowAccBinding {
        endpoint_url: endpoint.to_string(),
        bearer_token,
        token_id: v["token_id"].as_str().or_else(|| v["tokenId"].as_str()).unwrap_or("").to_string(),
        account_id: v["account_id"].as_str().or_else(|| v["accountId"].as_str()).unwrap_or("").to_string(),
        email: v["email"].as_str().unwrap_or("").to_string(),
        display_name: v["display_name"]
            .as_str()
            .or_else(|| v["displayName"].as_str())
            .unwrap_or("Developer")
            .to_string(),
        org_id: v["org_id"].as_str().or_else(|| v["orgId"].as_str()).unwrap_or("").to_string(),
        org_name: v["org_name"].as_str().or_else(|| v["orgName"].as_str()).unwrap_or("Workspace").to_string(),
        plan_tier,
        subscription_status: "free".to_string(),
        billing_interval: "free".to_string(),
        tier_subscribed: true,
        native_desktop_entitled: true,
        upgrade_url: String::new(),
        cost_center_code: v["cost_center_code"].as_str().or_else(|| v["costCenterCode"].as_str()).unwrap_or("").to_string(),
        seat_id: v["seat_id"].as_str().or_else(|| v["seatId"].as_str()).unwrap_or("").to_string(),
        seat_handle: v["seat_handle"].as_str().or_else(|| v["seatHandle"].as_str()).unwrap_or("member").to_string(),
        seat_role: seat_role.clone(),
        seat_status: v["seat_status"].as_str().or_else(|| v["seatStatus"].as_str()).unwrap_or("active").to_string(),
        client_install_hash: v["client_install_hash"].as_str().or_else(|| v["clientInstallHash"].as_str()).unwrap_or("").to_string(),
        device_id: device_id.to_string(),
        monthly_budget_cap_usd: v["monthly_budget_cap_usd"].as_f64().or_else(|| v["monthlyBudgetCapUsd"].as_f64()),
        current_month_spend_usd: 0.0,
        cap_breached: false,
        telemetry_opt_in: v["telemetry_opt_in"].as_bool().or_else(|| v["telemetryOptIn"].as_bool()).unwrap_or(true),
        legal_consent,
        native_permissions,
        workspaces: v["workspaces"]
            .as_array()
            .map(|a| parse_workspaces(a))
            .unwrap_or_default(),
        updated_at_ms: now_ms(),
    })
}
