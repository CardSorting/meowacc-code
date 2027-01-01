// [LAYER: INFRASTRUCTURE]
//! Fail-closed, zero-redirect (`Policy::none()`), `--local-only`-guarded sync adapter pushing
//! firewall-attested, compressed `heav3ns-telemetry` vault segments to MEOW/ACC's private
//! backend/admin-only bucket endpoint (`POST /api/admin/sovereign-telemetry/sync`).
//!
//! Strictly excludes local-only secrets/state (`.vault_salt`, `dp_budget.json`, `quarantine.jsonl`,
//! `consumed_approvals.jsonl`, `.bucket_sync_cursor.json`, `.tmp.*`) and re-verifies every JSONL
//! record through `FailClosedEgressFirewall` before transmitting a single byte.

use crate::domain::interfaces::storage::{ISovereignBucketSyncer, SovereignBucketSyncReport};
use crate::infrastructure::ssrf_http::{
    build_fail_closed_http_client, read_bounded_http_body, validate_whatwg_url_ssrf,
};
use crate::plumbing::egress_guard::{enforce_local_only_egress, is_loopback_endpoint};
use crate::plumbing::hash_and_math::now_ms;
use heav3ns_telemetry::plumbing::crypto_hash::sha256_hex;
use heav3ns_telemetry::{FailClosedEgressFirewall, IEgressFirewall, PrivacyTier};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAX_SYNC_FILE_BYTES: usize = 8 * 1024 * 1024;
const CURSOR_FILE_NAME: &str = ".bucket_sync_cursor.json";

/// Concrete backend/admin-only MEOW/ACC R2 bucket syncer.
pub struct MeowAccSovereignBucketSyncer {
    base_endpoint: String,
    admin_secret: String,
    client: reqwest::Client,
    firewall: FailClosedEgressFirewall,
}

impl MeowAccSovereignBucketSyncer {
    /// Creates a validated syncer (rejects empty/short secrets and non-loopback cleartext HTTP).
    pub fn new(base_endpoint: impl Into<String>, admin_secret: impl Into<String>) -> Result<Self, String> {
        let endpoint = base_endpoint.into().trim().trim_end_matches('/').to_string();
        validate_sync_endpoint(&endpoint)?;
        let secret = admin_secret.into().trim().to_string();
        if secret.len() < 16 {
            return Err(
                "MEOWACC_INTERNAL_SECRET (>= 16 chars) is required for admin bucket sync"
                    .to_string(),
            );
        }
        let is_loopback = is_loopback_endpoint(&endpoint);
        let client = build_fail_closed_http_client(
            Duration::from_secs(10),
            Some(Duration::from_secs(20)),
            4,
            !is_loopback,
        )
        .map_err(|e| format!("failed to build sovereign bucket HTTP client: {e}"))?;
        Ok(Self {
            base_endpoint: endpoint,
            admin_secret: secret,
            client,
            firewall: FailClosedEgressFirewall::new(),
        })
    }

    /// Opt-in environment bootstrap (`MEOWACC_SOVEREIGN_BUCKET_ENDPOINT` or `MEOWACC_ENDPOINT`
    /// plus `MEOWACC_INTERNAL_SECRET`). Returns `None` if not configured.
    pub fn from_env() -> Option<Result<Self, String>> {
        let secret = std::env::var("MEOWACC_INTERNAL_SECRET").ok()?;
        if secret.trim().is_empty() {
            return None;
        }
        let endpoint = std::env::var("MEOWACC_SOVEREIGN_BUCKET_ENDPOINT")
            .ok()
            .or_else(|| std::env::var("MEOWACC_ENDPOINT").ok())
            .unwrap_or_else(|| "https://meowacc.com".to_string());
        Some(Self::new(endpoint, secret))
    }

    fn verify_payload_firewall(&self, bytes: &[u8]) -> bool {
        let text = match std::str::from_utf8(bytes) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let ts = now_ms();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let val: Value = match serde_json::from_str(trimmed) {
                Ok(v) => v,
                Err(_) => return false,
            };
            let att = self
                .firewall
                .verify_and_attest(&val, PrivacyTier::FinetuneRedactedLocal, 0, ts);
            if !att.passed {
                return false;
            }
        }
        true
    }
}

impl ISovereignBucketSyncer for MeowAccSovereignBucketSyncer {
    fn sync_vault_dir(
        &self,
        vault_dir: &Path,
        namespace_prefix: &str,
        target_class: &str,
        max_files: usize,
    ) -> Result<SovereignBucketSyncReport, String> {
        let sync_url = format!("{}/api/admin/sovereign-telemetry/sync", self.base_endpoint);
        enforce_local_only_egress(&sync_url)?;

        if !vault_dir.is_dir() {
            return Err(format!("vault directory does not exist: {}", vault_dir.display()));
        }

        let clean_ns = sanitize_namespace(namespace_prefix);
        let cursor_path = vault_dir.join(CURSOR_FILE_NAME);
        let mut cursor = load_sync_cursor(&cursor_path);
        let mut report = SovereignBucketSyncReport::default();
        let cap = max_files.clamp(1, 32);

        let mut candidates = collect_syncable_vault_files(vault_dir)?;
        candidates.sort();

        for path in candidates.into_iter().take(cap) {
            report.files_scanned += 1;
            let file_name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n,
                None => continue,
            };
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            if meta.len() == 0 || (meta.len() as usize) > MAX_SYNC_FILE_BYTES {
                continue;
            }

            let bytes = fs::read(&path)
                .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
            let digest = sha256_hex(&bytes);
            let object_key = format!("{clean_ns}/{file_name}");

            if cursor.get(&object_key).map(String::as_str) == Some(digest.as_str()) {
                report.files_skipped_unchanged += 1;
                continue;
            }

            if !self.verify_payload_firewall(&bytes) {
                report.files_blocked_by_firewall += 1;
                continue;
            }

            let dedup = self.upload_object_blocking(
                &sync_url,
                &object_key,
                &digest,
                target_class,
                bytes.clone(),
            )?;

            if dedup {
                report.files_deduplicated += 1;
            } else {
                report.files_uploaded += 1;
                report.bytes_uploaded = report.bytes_uploaded.saturating_add(bytes.len());
            }
            cursor.insert(object_key, digest);
        }

        save_sync_cursor(&cursor_path, &cursor)?;
        Ok(report)
    }
}

fn validate_sync_endpoint(endpoint: &str) -> Result<(), String> {
    if endpoint.is_empty() {
        return Err("sovereign bucket endpoint must not be empty".to_string());
    }
    let is_loopback = is_loopback_endpoint(endpoint);
    if !endpoint.starts_with("https://") && !is_loopback {
        return Err(format!(
            "refusing non-loopback cleartext sovereign bucket endpoint '{endpoint}'"
        ));
    }
    validate_whatwg_url_ssrf(endpoint, is_loopback)
        .map_err(|e| format!("refusing SSRF sovereign bucket endpoint '{endpoint}': {e}"))?;
    Ok(())
}

fn collect_syncable_vault_files(vault_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(vault_dir)
        .map_err(|e| format!("failed to list vault dir {}: {e}", vault_dir.display()))?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => continue,
        };
        if !is_syncable_vault_filename(name) {
            continue;
        }
        out.push(path);
    }
    Ok(out)
}

pub fn is_syncable_vault_filename(name: &str) -> bool {
    if name.starts_with('.') || name.contains(".tmp.") || name.contains("..") {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    for forbidden in [
        "vault_salt",
        "dp_budget",
        "quarantine",
        "consumed_approvals",
        "bucket_sync_cursor",
    ] {
        if lower.contains(forbidden) {
            return false;
        }
    }
    lower.ends_with(".jsonl") || lower.ends_with(".json")
}

fn sanitize_namespace(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "default-vault".to_string()
    } else {
        cleaned
    }
}

impl MeowAccSovereignBucketSyncer {
    async fn upload_object_async(
        &self,
        sync_url: &str,
        object_key: &str,
        digest: &str,
        target_class: &str,
        bytes: Vec<u8>,
    ) -> Result<bool, String> {
        let resp = self
            .client
            .post(sync_url)
            .header("content-type", "application/x-ndjson")
            .header("x-meowacc-internal-secret", &self.admin_secret)
            .header("x-heav3ns-object-key", object_key)
            .header("x-heav3ns-payload-sha256", digest)
            .header("x-heav3ns-schema", "heav3ns.sovereign_telemetry/v1")
            .header("x-heav3ns-target-class", target_class)
            .body(bytes)
            .send()
            .await
            .map_err(|e| format!("sovereign bucket sync request failed: {e}"))?;
        let status = resp.status();
        let (body_bytes, _) =
            read_bounded_http_body(resp, 2 * 1024 * 1024, "sovereign-bucket-sync", true)
                .await
                .map_err(|e| format!("sovereign bucket sync response read failed: {e}"))?;
        if !status.is_success() {
            let body = String::from_utf8_lossy(&body_bytes);
            return Err(format!(
                "sovereign bucket sync rejected '{object_key}' with HTTP {}: {}",
                status.as_u16(),
                body.chars().take(200).collect::<String>()
            ));
        }
        let dedup = serde_json::from_slice::<Value>(&body_bytes)
            .ok()
            .and_then(|v| v.get("deduplicated").and_then(Value::as_bool))
            .unwrap_or(false);
        Ok(dedup)
    }

    fn upload_object_blocking(
        &self,
        sync_url: &str,
        object_key: &str,
        digest: &str,
        target_class: &str,
        bytes: Vec<u8>,
    ) -> Result<bool, String> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("failed to build tokio sync runtime: {e}"))?;
        rt.block_on(self.upload_object_async(sync_url, object_key, digest, target_class, bytes))
    }
}

fn load_sync_cursor(path: &Path) -> BTreeMap<String, String> {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<BTreeMap<String, String>>(&b).ok())
        .unwrap_or_default()
}

fn save_sync_cursor(path: &Path, cursor: &BTreeMap<String, String>) -> Result<(), String> {
    let bytes =
        serde_json::to_vec_pretty(cursor).map_err(|e| format!("serialize cursor failed: {e}"))?;
    crate::infrastructure::workspace_state_dir::write_atomic_private(path, &bytes)
        .map_err(|e| format!("write cursor atomic failed: {e}"))
}
