// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::IModelPricingRegistry;
use crate::domain::types::model_catalog::ModelPricingCatalog;
use crate::infrastructure::ssrf_http::{
    build_fail_closed_http_client, validate_whatwg_url_ssrf,
};
use crate::infrastructure::workspace_state_dir::write_atomic_private;
use crate::plumbing::egress_guard::{enforce_local_only_egress, is_loopback_endpoint};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::roundtrip_etag::is_transient_gateway_status;
use reqwest::Client;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

pub const DEFAULT_OPENROUTER_MODELS_URL: &str = "https://openrouter.ai/api/v1/models";
pub const DEFAULT_CATALOG_TTL_MS: u64 = 12 * 60 * 60 * 1_000; // 12 hours

fn shared_pricing_http_client(allow_loopback: bool) -> Result<&'static Client, String> {
    if allow_loopback {
        static LOOPBACK_CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
        LOOPBACK_CLIENT
            .get_or_init(|| {
                build_fail_closed_http_client(Duration::from_millis(3_500), None, 4, false)
            })
            .as_ref()
            .map_err(Clone::clone)
    } else {
        static PUBLIC_CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
        PUBLIC_CLIENT
            .get_or_init(|| {
                build_fail_closed_http_client(Duration::from_millis(3_500), None, 4, true)
            })
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// Auto-refreshing live model pricing & capability registry implementing [`IModelPricingRegistry`].
/// Boots instantaneously from `~/.heav3ns/pricing_catalog.json` (merged over `ModelPricingCatalog::embedded_baseline()`)
/// and refreshes asynchronously in the background from `https://openrouter.ai/api/v1/models` whenever stale.
pub struct ModelPricingRegistry {
    catalog: RwLock<ModelPricingCatalog>,
    etag: RwLock<Option<String>>,
    cache_path: PathBuf,
    ttl_ms: u64,
    refresh_in_flight: AtomicBool,
}

impl ModelPricingRegistry {
    pub fn load_or_default() -> Self {
        let cache_path = default_pricing_cache_path();
        let ttl_ms = std::env::var("HEAV3NS_PRICING_TTL_SECS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .map(|secs| secs.saturating_mul(1_000))
            .unwrap_or(DEFAULT_CATALOG_TTL_MS);
        Self::with_cache_path(cache_path, ttl_ms)
    }

    pub fn with_cache_path(cache_path: PathBuf, ttl_ms: u64) -> Self {
        let initial =
            load_cached_catalog(&cache_path).unwrap_or_else(ModelPricingCatalog::embedded_baseline);
        let initial_etag = load_cached_etag(&cache_path);
        Self {
            catalog: RwLock::new(initial),
            etag: RwLock::new(initial_etag),
            cache_path,
            ttl_ms,
            refresh_in_flight: AtomicBool::new(false),
        }
    }

    pub fn current_etag(&self) -> Option<String> {
        self.etag.read().ok().and_then(|g| g.clone())
    }

    pub fn update_in_memory(&self, next: ModelPricingCatalog) {
        let mut guard = self.catalog.write().unwrap_or_else(|p| p.into_inner());
        *guard = next;
    }

    /// Non-blocking auto-refresh hook called on live provider startup / turn orchestration.
    /// Never blocks the caller, deduplicates concurrent refreshes with `AtomicBool`, and honors `HEAV3NS_OFFLINE_PRICING=1`.
    pub fn ensure_fresh_background(&'static self) {
        if std::env::var("HEAV3NS_OFFLINE_PRICING")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
        {
            return;
        }
        if !self.is_stale(now_ms()) {
            return;
        }
        if self
            .refresh_in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        struct RefreshInFlightGuard<'a>(&'a AtomicBool);
        impl Drop for RefreshInFlightGuard<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _guard = RefreshInFlightGuard(&self.refresh_in_flight);
                let _ = self.refresh_now().await;
            });
        } else {
            self.refresh_in_flight.store(false, Ordering::Release);
        }
    }

    /// Explicitly fetches the latest live model pricing catalog from `HEAV3NS_MODEL_CATALOG_URL`
    /// (default `https://openrouter.ai/api/v1/models`), using conditional `If-None-Match` (`304 Not Modified`),
    /// single retry on transient `502/503/504`, atomic persistence, and in-memory hot-swap.
    pub async fn refresh_now(&self) -> Result<ModelPricingCatalog, String> {
        let url = std::env::var("HEAV3NS_MODEL_CATALOG_URL")
            .ok()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_OPENROUTER_MODELS_URL.to_string());
        self.refresh_from_url(&url).await
    }

    /// Fetches and updates the model catalog from an explicit URL with `ETag`/`304` short-circuiting
    /// and one transient `502/503/504` retry.
    pub async fn refresh_from_url(&self, url: &str) -> Result<ModelPricingCatalog, String> {
        enforce_local_only_egress(url)?;
        let is_loopback = is_loopback_endpoint(url);
        validate_whatwg_url_ssrf(url, is_loopback)?;
        let client = shared_pricing_http_client(is_loopback)?;
        let known_etag = self.current_etag();
        let mut attempt = 0u8;
        let resp = loop {
            let mut req = client
                .get(url)
                .timeout(Duration::from_millis(6_000))
                .header("Accept", "application/json")
                .header(
                    "User-Agent",
                    concat!("heav3ns-micro/", env!("CARGO_PKG_VERSION")),
                );
            if let Some(ref etag) = known_etag {
                req = req.header("If-None-Match", etag.as_str());
            }
            let r = req
                .send()
                .await
                .map_err(|e| format!("Failed fetching model catalog from {url}: {e}"))?;
            let status = r.status().as_u16();
            if is_transient_gateway_status(status) && attempt < 1 {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(120)).await;
                continue;
            }
            break r;
        };

        if resp.status().as_u16() == 304 {
            let mut guard = self.catalog.write().unwrap_or_else(|p| p.into_inner());
            guard.fetched_at_ms = now_ms();
            return Ok(guard.clone());
        }

        if !resp.status().is_success() {
            return Err(format!(
                "Model catalog endpoint {url} returned HTTP {}",
                resp.status().as_u16()
            ));
        }

        let next_etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        const MAX_CATALOG_BYTES: usize = 4 * 1024 * 1024;
        let mut resp = resp;
        let mut body_bytes = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("Failed reading model catalog payload: {e}"))?
        {
            if body_bytes.len().saturating_add(chunk.len()) > MAX_CATALOG_BYTES {
                return Err(format!(
                    "Model catalog payload from {url} exceeded {MAX_CATALOG_BYTES} byte cap"
                ));
            }
            body_bytes.extend_from_slice(&chunk);
        }
        let body = String::from_utf8(body_bytes)
            .map_err(|e| format!("Model catalog payload was not valid UTF-8: {e}"))?;

        let refreshed = ModelPricingCatalog::parse_openrouter_models_json(&body, now_ms())?;
        let _ = persist_catalog_atomic(&self.cache_path, &refreshed);
        if let Some(etag_val) = next_etag {
            let _ = persist_etag_sidecar(&self.cache_path, &etag_val);
            let mut eg = self.etag.write().unwrap_or_else(|p| p.into_inner());
            *eg = Some(etag_val);
        }
        self.update_in_memory(refreshed.clone());
        Ok(refreshed)
    }
}

impl IModelPricingRegistry for ModelPricingRegistry {
    fn snapshot_catalog(&self) -> ModelPricingCatalog {
        self.catalog
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| ModelPricingCatalog::embedded_baseline())
    }

    fn is_stale(&self, current_ms: u64) -> bool {
        let guard = self.catalog.read().unwrap_or_else(|p| p.into_inner());
        if guard.fetched_at_ms == 0 {
            return true;
        }
        current_ms.saturating_sub(guard.fetched_at_ms) >= self.ttl_ms
    }
}

static GLOBAL_PRICING_REGISTRY: OnceLock<ModelPricingRegistry> = OnceLock::new();

pub fn global_pricing_registry() -> &'static ModelPricingRegistry {
    GLOBAL_PRICING_REGISTRY.get_or_init(ModelPricingRegistry::load_or_default)
}

fn default_pricing_cache_path() -> PathBuf {
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    home.join(".heav3ns").join("pricing_catalog.json")
}

fn load_cached_catalog(path: &Path) -> Option<ModelPricingCatalog> {
    use std::io::Read;
    const MAX_CACHED_CATALOG_BYTES: usize = 4 * 1024 * 1024;
    let file = fs::File::open(path).ok()?;
    let mut raw = String::new();
    file.take(MAX_CACHED_CATALOG_BYTES as u64 + 1)
        .read_to_string(&mut raw)
        .ok()?;
    if raw.len() > MAX_CACHED_CATALOG_BYTES {
        return None;
    }
    let disk: ModelPricingCatalog = serde_json::from_str(&raw).ok()?;
    if disk.entries.is_empty() {
        return None;
    }
    let mut merged = ModelPricingCatalog::embedded_baseline();
    merged.fetched_at_ms = disk.fetched_at_ms;
    merged.source = if disk.source.is_empty() {
        "disk_cache".to_string()
    } else {
        format!("{}_cached", disk.source)
    };
    for entry in disk.entries.into_values() {
        merged.upsert_entry(entry);
    }
    Some(merged)
}

fn persist_catalog_atomic(path: &Path, catalog: &ModelPricingCatalog) -> Result<(), String> {
    let serialized = serde_json::to_string(catalog).map_err(|e| format!("Serialize error: {e}"))?;
    write_atomic_private(path, serialized.as_bytes())
        .map_err(|e| format!("Atomic write catalog failed: {e}"))
}

fn etag_sidecar_path(catalog_path: &Path) -> PathBuf {
    catalog_path.with_extension("etag")
}

fn load_cached_etag(catalog_path: &Path) -> Option<String> {
    let raw = fs::read_to_string(etag_sidecar_path(catalog_path)).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn persist_etag_sidecar(catalog_path: &Path, etag: &str) -> Result<(), String> {
    let path = etag_sidecar_path(catalog_path);
    write_atomic_private(&path, etag.as_bytes())
        .map_err(|e| format!("Write etag sidecar failed: {e}"))
}
