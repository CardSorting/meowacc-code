// [LAYER: INFRASTRUCTURE]
//! Zenith non-blocking, crash-safe `heav3ns.telemetry/v2` shipper (`ITelemetrySink`) using
//! `dreambees-alpha`'s sharded compressed `GLXB` v2 JSONB strategy over BOTH the HTTP wire
//! (`Content-Type: application/octet-stream` + `X-HEAV3NS-Payload-SHA256`) and the local
//! offline/workstation shard directory (`~/.heav3ns/telemetry_shards/shard_XXXX.jsonb` + `manifest.jsonb`).
//!
//! Hardened guarantees:
//! - Cross-process kernel `flock(2)` coordination (`.telemetry_shards.lock`) shared with `MEOWACC`
//! - PID + monotonic sequence unique temp files + `sync_data()` + atomic `rename` (zero multi-window clobber)
//! - Two-phase peek → HTTP POST → ack deletion (zero event loss on mid-flight crash or outage)
//! - Deterministic `eventId` deduplication on offline shard merge preferring richer frames
//! - SHA-256 verification against `manifest.jsonb` on read (corrupt shard quarantine)
//! - Exponential backoff with `Retry-After` respect on 429/5xx/offline failures
//! - Deterministic `flush_now()` command for graceful shutdown and zero-sleep tests.

use crate::domain::interfaces::{
    encode_compressed_jsonb_shard, ITelemetrySink, TelemetryEnvelopeProjection,
};
use crate::infrastructure::meowacc_auth::MeowAccAuthStore;
use crate::infrastructure::telemetry_shipper_spool::{
    event_id_of, peek_sharded_spool, quarantine_poison_events, remove_acked_from_spool,
    write_sharded_spool,
};
use crate::plumbing::hash_and_math::{now_ms, sha256_hex};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

const MAX_BATCH_SIZE: usize = 16;
const MAX_HTTP_CHUNK: usize = 64;
const FLUSH_DEBOUNCE_MS: u64 = 250;
const FLUSH_INTERVAL_SECS: u64 = 8;
const MAX_BACKOFF_SECS: u64 = 300;
const BASE_BACKOFF_SECS: u64 = 2;

#[derive(Debug, Clone, Default)]
pub struct TelemetryShipperStats {
    pub enqueued: u64,
    pub filtered_ineligible: u64,
    pub shipped_http: u64,
    pub spooled_local: u64,
    pub http_retries: u64,
    pub corrupt_shards_quarantined: u64,
    pub dropped_backpressure: u64,
    pub quarantined_privacy: u64,
}

#[derive(Debug, Default)]
struct ShipperCounters {
    enqueued: AtomicU64,
    filtered_ineligible: AtomicU64,
    shipped_http: AtomicU64,
    spooled_local: AtomicU64,
    http_retries: AtomicU64,
    corrupt_shards_quarantined: AtomicU64,
    dropped_backpressure: AtomicU64,
    quarantined_privacy: AtomicU64,
}

enum ShipperCmd {
    Event(TelemetryEnvelopeProjection),
    Flush(oneshot::Sender<()>),
}

fn telemetry_disabled_by_env() -> bool {
    for key in ["HEAV3NS_TELEMETRY_DISABLE", "MEOWACC_TELEMETRY_DISABLE"] {
        if let Ok(v) = std::env::var(key) {
            let low = v.trim().to_ascii_lowercase();
            if matches!(low.as_str(), "1" | "true" | "yes" | "off") {
                return true;
            }
        }
    }
    false
}

fn resolve_direct_endpoint_from_env() -> Option<(String, Option<String>)> {
    let endpoint = std::env::var("HEAV3NS_TELEMETRY_ENDPOINT")
        .or_else(|_| std::env::var("MEOWACC_TELEMETRY_ENDPOINT"))
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())?;
    let token = std::env::var("HEAV3NS_TELEMETRY_TOKEN")
        .or_else(|_| std::env::var("MEOWACC_TELEMETRY_TOKEN"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Some((endpoint, token))
}

fn resolve_spool_dir() -> PathBuf {
    if let Ok(explicit) = std::env::var("HEAV3NS_TELEMETRY_SHARDS_DIR") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(explicit) = std::env::var("HEAV3NS_TELEMETRY_SPOOL_PATH") {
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
    base.join("telemetry_shards")
}

pub struct TelemetryShipper {
    auth_store: MeowAccAuthStore,
    tx: mpsc::Sender<ShipperCmd>,
    counters: Arc<ShipperCounters>,
}

impl TelemetryShipper {
    /// Spawns the non-blocking background telemetry shipper worker on the current Tokio runtime.
    pub fn spawn_default() -> Arc<Self> {
        Self::spawn(MeowAccAuthStore::default_store(), resolve_spool_dir())
    }

    pub fn spawn(auth_store: MeowAccAuthStore, spool_dir: PathBuf) -> Arc<Self> {
        let (tx, mut rx) = mpsc::channel::<ShipperCmd>(256);
        let counters = Arc::new(ShipperCounters::default());
        let worker_store = auth_store.clone();
        let worker_counters = Arc::clone(&counters);

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let client = crate::infrastructure::ssrf_http::build_fail_closed_http_client(
                    Duration::from_secs(5),
                    Some(Duration::from_secs(12)),
                    2,
                    false,
                )
                .ok();
                let mut buffer: Vec<Value> = Vec::with_capacity(MAX_BATCH_SIZE);
                let mut tick = tokio::time::interval(Duration::from_secs(FLUSH_INTERVAL_SECS));
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                let debounce = tokio::time::sleep(Duration::from_secs(3600));
                tokio::pin!(debounce);
                let mut debounce_armed = false;
                let mut backoff_failures: u32 = 0;
                let mut next_http_attempt_ms: u64 = 0;

                loop {
                    tokio::select! {
                        maybe_cmd = rx.recv() => {
                            match maybe_cmd {
                                Some(ShipperCmd::Event(env)) => {
                                    let was_empty = buffer.is_empty();
                                    buffer.push(env.payload);
                                    if buffer.len() >= MAX_BATCH_SIZE {
                                        debounce_armed = false;
                                        flush_batch(
                                            &worker_store,
                                            &spool_dir,
                                            client.as_ref(),
                                            &mut buffer,
                                            &worker_counters,
                                            &mut backoff_failures,
                                            &mut next_http_attempt_ms,
                                        )
                                        .await;
                                    } else if was_empty {
                                        // Micro-batch 250ms debounce so single interactive/CLI turns flush rapidly.
                                        debounce.as_mut().reset(tokio::time::Instant::now() + Duration::from_millis(FLUSH_DEBOUNCE_MS));
                                        debounce_armed = true;
                                    }
                                }
                                Some(ShipperCmd::Flush(ack)) => {
                                    debounce_armed = false;
                                    flush_batch(
                                        &worker_store,
                                        &spool_dir,
                                        client.as_ref(),
                                        &mut buffer,
                                        &worker_counters,
                                        &mut backoff_failures,
                                        &mut next_http_attempt_ms,
                                    )
                                    .await;
                                    let _ = ack.send(());
                                }
                                None => {
                                    if !buffer.is_empty() {
                                        flush_batch(
                                            &worker_store,
                                            &spool_dir,
                                            client.as_ref(),
                                            &mut buffer,
                                            &worker_counters,
                                            &mut backoff_failures,
                                            &mut next_http_attempt_ms,
                                        )
                                        .await;
                                    }
                                    break;
                                }
                            }
                        }
                        () = &mut debounce, if debounce_armed => {
                            debounce_armed = false;
                            if !buffer.is_empty() {
                                flush_batch(
                                    &worker_store,
                                    &spool_dir,
                                    client.as_ref(),
                                    &mut buffer,
                                    &worker_counters,
                                    &mut backoff_failures,
                                    &mut next_http_attempt_ms,
                                )
                                .await;
                            }
                        }
                        _ = tick.tick() => {
                            if !buffer.is_empty() || spool_dir.exists() {
                                debounce_armed = false;
                                flush_batch(
                                    &worker_store,
                                    &spool_dir,
                                    client.as_ref(),
                                    &mut buffer,
                                    &worker_counters,
                                    &mut backoff_failures,
                                    &mut next_http_attempt_ms,
                                )
                                .await;
                            }
                        }
                    }
                }
            });
        }
        Arc::new(Self {
            auth_store,
            tx,
            counters,
        })
    }

    /// Deterministically flushes all buffered events to compressed GLXB v2 shards (and HTTP if bound).
    pub async fn flush_now(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(ShipperCmd::Flush(tx)).await.is_ok() {
            let _ = tokio::time::timeout(Duration::from_secs(10), rx).await;
        }
    }

    pub fn stats(&self) -> TelemetryShipperStats {
        TelemetryShipperStats {
            enqueued: self.counters.enqueued.load(Ordering::Relaxed),
            filtered_ineligible: self.counters.filtered_ineligible.load(Ordering::Relaxed),
            shipped_http: self.counters.shipped_http.load(Ordering::Relaxed),
            spooled_local: self.counters.spooled_local.load(Ordering::Relaxed),
            http_retries: self.counters.http_retries.load(Ordering::Relaxed),
            corrupt_shards_quarantined: self
                .counters
                .corrupt_shards_quarantined
                .load(Ordering::Relaxed),
            dropped_backpressure: self.counters.dropped_backpressure.load(Ordering::Relaxed),
            quarantined_privacy: self.counters.quarantined_privacy.load(Ordering::Relaxed),
        }
    }
}

impl ITelemetrySink for TelemetryShipper {
    fn bound_install_hash(&self) -> Option<String> {
        if telemetry_disabled_by_env() {
            return None;
        }
        if let Some(binding) = self.auth_store.load_binding() {
            if !binding.has_valid_consent() || binding.seat_status == "suspended" {
                return None;
            }
            let h = binding.client_install_hash.trim();
            if !h.is_empty() {
                return Some(h.to_string());
            }
        }
        Some("heav3ns-local".to_string())
    }

    fn enqueue(&self, envelope: TelemetryEnvelopeProjection) {
        if telemetry_disabled_by_env() {
            return;
        }
        if !envelope.verify_privacy_firewall().passed {
            self.counters
                .quarantined_privacy
                .fetch_add(1, Ordering::Relaxed);
            return;
        }
        if !envelope.is_eligible_for_live_rankings() {
            self.counters
                .filtered_ineligible
                .fetch_add(1, Ordering::Relaxed);
            return;
        }
        match self.tx.try_send(ShipperCmd::Event(envelope)) {
            Ok(()) => {
                self.counters.enqueued.fetch_add(1, Ordering::Relaxed);
            }
            Err(_) => {
                self.counters
                    .dropped_backpressure
                    .fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn flush(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            self.flush_now().await;
        })
    }
}

fn resolve_http_target(store: &MeowAccAuthStore) -> Option<(String, Option<String>)> {
    if let Some(binding) = store.load_binding() {
        if binding.has_valid_consent() && binding.seat_status != "suspended" {
            let base = binding.endpoint_url.trim().trim_end_matches('/');
            if !base.is_empty() {
                let tok = (!binding.bearer_token.trim().is_empty())
                    .then(|| binding.bearer_token.trim().to_string());
                return Some((format!("{base}/api/telemetry/ingest"), tok));
            }
        }
    }
    resolve_direct_endpoint_from_env()
        .map(|(base, tok)| (format!("{base}/api/telemetry/ingest"), tok))
}

fn parse_retry_after_secs(resp: &reqwest::Response) -> Option<u64> {
    resp.headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|s| s.clamp(1, MAX_BACKOFF_SECS))
}

async fn send_glxb_chunk(
    http: &reqwest::Client,
    url: &str,
    bearer: Option<&str>,
    chunk: &[Value],
) -> Result<reqwest::Response, reqwest::Error> {
    let harness_hdr = chunk
        .first()
        .and_then(|v| v.get("harness"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("heav3ns-code");
    let mut req = http
        .post(url)
        .header("x-heav3ns-schema", "heav3ns.telemetry/v2")
        .header("x-heav3ns-batch-count", chunk.len().to_string())
        .header("x-meowacc-harness", harness_hdr);
    if let Some(tok) = bearer {
        req = req.bearer_auth(tok);
    }
    match encode_compressed_jsonb_shard(chunk) {
        Ok((glxb_bytes, _, _)) => {
            let payload_sha = sha256_hex(&glxb_bytes);
            req.header("content-type", "application/octet-stream")
                .header("x-heav3ns-payload-sha256", payload_sha)
                .body(glxb_bytes)
                .send()
                .await
        }
        Err(_) => {
            let body_bytes = serde_json::to_vec(&json!({ "events": chunk })).unwrap_or_default();
            let payload_sha = sha256_hex(&body_bytes);
            req.header("content-type", "application/json")
                .header("x-heav3ns-payload-sha256", payload_sha)
                .body(body_bytes)
                .send()
                .await
        }
    }
}

async fn flush_batch(
    store: &MeowAccAuthStore,
    spool_dir: &Path,
    client: Option<&reqwest::Client>,
    buffer: &mut Vec<Value>,
    counters: &ShipperCounters,
    backoff_failures: &mut u32,
    next_http_attempt_ms: &mut u64,
) {
    if telemetry_disabled_by_env() {
        buffer.clear();
        return;
    }

    if !buffer.is_empty() {
        let fresh = std::mem::take(buffer);
        let written = write_sharded_spool(spool_dir, &fresh);
        counters
            .spooled_local
            .fetch_add(written as u64, Ordering::Relaxed);
    }

    let Some((url, bearer)) = resolve_http_target(store) else {
        return;
    };
    if crate::plumbing::egress_guard::enforce_local_only_egress(&url).is_err()
        || crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(&url, true).is_err()
    {
        // Air-gap `--local-only` or SSRF policy guard: retain offline GLXB spool locally without remote HTTP egress.
        return;
    }
    let Some(http) = client else {
        return;
    };
    let now = now_ms();
    if now < *next_http_attempt_ms {
        return;
    }

    let (pending, quarantined) = peek_sharded_spool(spool_dir);
    if quarantined > 0 {
        counters
            .corrupt_shards_quarantined
            .fetch_add(quarantined as u64, Ordering::Relaxed);
    }
    if pending.is_empty() {
        return;
    }

    // Drain offline backlog in bounded chunks (64 events/POST) with incremental acks and
    // per-event poison-pill isolation on HTTP 413/422 so 1 malformed frame never drops 63 good turns.
    for chunk in pending.chunks(MAX_HTTP_CHUNK) {
        match send_glxb_chunk(http, &url, bearer.as_deref(), chunk).await {
            Ok(r) if r.status().is_success() => {
                let acked: HashSet<String> =
                    chunk.iter().map(|ev| event_id_of(ev).to_string()).collect();
                remove_acked_from_spool(spool_dir, &acked);
                counters
                    .shipped_http
                    .fetch_add(acked.len() as u64, Ordering::Relaxed);
                *backoff_failures = 0;
                *next_http_attempt_ms = 0;
            }
            Ok(r) if matches!(r.status().as_u16(), 413 | 422) => {
                let status_code = r.status().as_u16();
                if chunk.len() == 1 {
                    quarantine_poison_events(spool_dir, chunk, &format!("http_{status_code}"));
                    let acked: HashSet<String> =
                        chunk.iter().map(|ev| event_id_of(ev).to_string()).collect();
                    remove_acked_from_spool(spool_dir, &acked);
                } else {
                    // Isolate poison pills by retrying individual events in this chunk
                    let mut acked = HashSet::new();
                    let mut poisoned = Vec::new();
                    for single in chunk {
                        match send_glxb_chunk(
                            http,
                            &url,
                            bearer.as_deref(),
                            std::slice::from_ref(single),
                        )
                        .await
                        {
                            Ok(sr) if sr.status().is_success() => {
                                acked.insert(event_id_of(single).to_string());
                                counters.shipped_http.fetch_add(1, Ordering::Relaxed);
                            }
                            Ok(sr) if matches!(sr.status().as_u16(), 413 | 422) => {
                                poisoned.push(single.clone());
                                acked.insert(event_id_of(single).to_string());
                            }
                            _ => break,
                        }
                    }
                    if !poisoned.is_empty() {
                        quarantine_poison_events(
                            spool_dir,
                            &poisoned,
                            &format!("http_{status_code}_isolated"),
                        );
                    }
                    if !acked.is_empty() {
                        remove_acked_from_spool(spool_dir, &acked);
                    }
                }
            }
            Ok(r) => {
                *backoff_failures = backoff_failures.saturating_add(1).min(8);
                counters.http_retries.fetch_add(1, Ordering::Relaxed);
                let delay_secs = parse_retry_after_secs(&r).unwrap_or_else(|| {
                    (BASE_BACKOFF_SECS << (*backoff_failures - 1)).min(MAX_BACKOFF_SECS)
                });
                *next_http_attempt_ms = now_ms().saturating_add(delay_secs * 1000);
                break;
            }
            Err(_) => {
                *backoff_failures = backoff_failures.saturating_add(1).min(8);
                counters.http_retries.fetch_add(1, Ordering::Relaxed);
                let delay_secs =
                    (BASE_BACKOFF_SECS << (*backoff_failures - 1)).min(MAX_BACKOFF_SECS);
                *next_http_attempt_ms = now_ms().saturating_add(delay_secs * 1000);
                break;
            }
        }
    }
}
