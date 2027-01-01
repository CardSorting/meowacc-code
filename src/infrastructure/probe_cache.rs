// [LAYER: INFRASTRUCTURE]
//! 16-Shard O(1) LRU + Bounded-Deadline Single-Flight Probe Cache (`ProbeCacheHub`)
//! for local Ollama and OpenAI-compatible `/models` discovery probes.
//!
//! Ceilings eliminated:
//! 1. Single-lock random-eviction `HashMap` replaced by 16-shard FNV-1a `ShardedLruCache`.
//! 2. Unbounded `rx.recv().await` replaced by bounded `tokio::time::timeout` deadline (5s)
//!    so a stalled local daemon NEVER hangs waiting followers indefinitely.
//! 3. Unbounded `inflight` map capped at `MAX_INFLIGHT_PROBES = 64` (fail-soft direct bypass).

use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use meow_joy::infrastructure::sharded_cache::{DEFAULT_SHARD_COUNT, ShardedLruCache};
use meow_joy::plumbing::jsonb::shard_index_for_id;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::broadcast;

const PROBE_CACHE_MAX_ENTRIES: usize = 128;
const PROBE_CACHE_MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_INFLIGHT_PROBES: usize = 64;
const DEFAULT_FOLLOWER_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct CachedProbeEntry {
    models: Vec<String>,
    expires_at_ms: u64,
}

pub(crate) struct ProbeCacheHub {
    entries: ShardedLruCache<CachedProbeEntry>,
    inflight_shards: Vec<Mutex<HashMap<String, broadcast::Sender<Vec<String>>>>>,
    active_inflight: AtomicUsize,
    follower_timeout: Duration,
}

impl ProbeCacheHub {
    pub(crate) fn new() -> Self {
        Self::with_timeout(DEFAULT_FOLLOWER_TIMEOUT)
    }

    pub(crate) fn with_timeout(follower_timeout: Duration) -> Self {
        let inflight_shards = (0..DEFAULT_SHARD_COUNT)
            .map(|_| Mutex::new(HashMap::new()))
            .collect();
        Self {
            entries: ShardedLruCache::new(
                DEFAULT_SHARD_COUNT,
                PROBE_CACHE_MAX_ENTRIES,
                PROBE_CACHE_MAX_BYTES,
            ),
            inflight_shards,
            active_inflight: AtomicUsize::new(0),
            follower_timeout,
        }
    }

    #[cfg(test)]
    pub(crate) fn active_inflight(&self) -> usize {
        self.active_inflight.load(Ordering::Acquire)
    }

    fn inflight_shard(&self, key: &str) -> &Mutex<HashMap<String, broadcast::Sender<Vec<String>>>> {
        let idx = shard_index_for_id(key, self.inflight_shards.len());
        &self.inflight_shards[idx]
    }

    fn get(&self, key: &str, now: u64) -> Option<Vec<String>> {
        let hit = self.entries.get(key)?;
        if now < hit.expires_at_ms {
            Some(hit.models)
        } else {
            self.entries.remove(key);
            None
        }
    }

    fn insert(&self, key: String, models: Vec<String>, ttl_ms: u64, now: u64) {
        if ttl_ms == 0 {
            return;
        }
        let approx_bytes = 64 + models.iter().map(|s| s.len() + 24).sum::<usize>();
        self.entries.insert(
            key,
            CachedProbeEntry {
                models,
                expires_at_ms: now.saturating_add(ttl_ms),
            },
            approx_bytes,
        );
    }

    pub(crate) async fn get_or_probe<F, Fut>(
        &self,
        key: String,
        positive_ttl_ms: u64,
        negative_ttl_ms: u64,
        force_refresh: bool,
        probe: F,
    ) -> Vec<String>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Vec<String>>,
    {
        let now = now_ms();
        if !force_refresh {
            if let Some(hit) = self.get(&key, now) {
                return hit;
            }
        }
        let flight_key = if force_refresh {
            format!("refresh:{key}:{now}")
        } else {
            key.clone()
        };
        enum ProbeSlot {
            Follower(broadcast::Receiver<Vec<String>>),
            Leader,
            SaturatedBypass,
        }
        let shard = self.inflight_shard(&flight_key);
        let slot = {
            let mut inf = lock_unpoison(shard);
            if let Some(tx) = inf.get(&flight_key) {
                ProbeSlot::Follower(tx.subscribe())
            } else {
                let prev = self.active_inflight.fetch_add(1, Ordering::AcqRel);
                if prev >= MAX_INFLIGHT_PROBES {
                    self.active_inflight.fetch_sub(1, Ordering::AcqRel);
                    ProbeSlot::SaturatedBypass
                } else {
                    let (tx, _rx) = broadcast::channel(1);
                    inf.insert(flight_key.clone(), tx);
                    ProbeSlot::Leader
                }
            }
        };
        match slot {
            ProbeSlot::SaturatedBypass => {
                // Fail-soft saturation bypass: execute probe directly without holding any shard lock
                return probe().await;
            }
            ProbeSlot::Follower(mut rx) => {
                return match tokio::time::timeout(self.follower_timeout, rx.recv()).await {
                    Ok(Ok(val)) => val,
                    _ => Vec::new(), // Bounded timeout or leader dropped: fail-soft without hanging
                };
            }
            ProbeSlot::Leader => {}
        }

        struct FlightCleanup<'a> {
            shard: &'a Mutex<HashMap<String, broadcast::Sender<Vec<String>>>>,
            active: &'a AtomicUsize,
            key: String,
            armed: bool,
        }
        impl Drop for FlightCleanup<'_> {
            fn drop(&mut self) {
                if self.armed {
                    lock_unpoison(self.shard).remove(&self.key);
                }
                self.active.fetch_sub(1, Ordering::AcqRel);
            }
        }
        let mut guard = FlightCleanup {
            shard,
            active: &self.active_inflight,
            key: flight_key.clone(),
            armed: true,
        };
        let models = if !force_refresh {
            if let Some(hit) = self.get(&key, now_ms()) {
                hit
            } else {
                let fresh = probe().await;
                let ttl = if fresh.is_empty() { negative_ttl_ms } else { positive_ttl_ms };
                self.insert(key, fresh.clone(), ttl, now_ms());
                fresh
            }
        } else {
            let fresh = probe().await;
            let ttl = if fresh.is_empty() { negative_ttl_ms } else { positive_ttl_ms };
            self.insert(key, fresh.clone(), ttl, now_ms());
            fresh
        };
        let tx = {
            let mut inf = lock_unpoison(shard);
            guard.armed = false;
            inf.remove(&flight_key)
        };
        if let Some(tx) = tx {
            if tx.receiver_count() > 0 {
                let _ = tx.send(models.clone());
            }
        }
        models
    }
}

pub(crate) fn shared_probe_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_millis(800))
            .pool_max_idle_per_host(4)
            .tcp_nodelay(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(std::sync::Arc::new(
                crate::infrastructure::ssrf_http::SsrfSafeDnsResolver::imds_blocked(),
            ))
            .build()
            .expect("fail-closed probe HTTP client with Policy::none() must build")
    })
}

pub(crate) fn shared_probe_cache_hub() -> &'static ProbeCacheHub {
    static HUB: OnceLock<ProbeCacheHub> = OnceLock::new();
    HUB.get_or_init(ProbeCacheHub::new)
}
