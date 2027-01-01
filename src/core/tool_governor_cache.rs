// [LAYER: CORE]
use crate::plumbing::text_tokens::canonical_tool_name;
use crate::plumbing::traversal_guard::is_mtime_racy_at;
use meow_joy::plumbing::intrusive_lru::IntrusiveLru;
use meow_joy::plumbing::jsonb::shard_index_for_id;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use tokio::sync::watch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TargetStatStamp {
    exists: bool,
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    ino: u64,
    racy_at_record_time: bool,
}

fn capture_target_stat(path: &Path) -> TargetStatStamp {
    let now = SystemTime::now();
    match fs::metadata(path) {
        Ok(meta) => {
            let modified = meta.modified().ok();
            #[cfg(unix)]
            let ino = {
                use std::os::unix::fs::MetadataExt;
                meta.ino()
            };
            TargetStatStamp {
                exists: true,
                len: meta.len(),
                modified,
                #[cfg(unix)]
                ino,
                racy_at_record_time: is_mtime_racy_at(modified, now),
            }
        }
        Err(_) => TargetStatStamp {
            exists: false,
            len: 0,
            modified: None,
            #[cfg(unix)]
            ino: 0,
            racy_at_record_time: false,
        },
    }
}

/// Maximum aggregate serialized byte budget retained by `ToolExecutionCache` (32 MiB).
pub const MAX_TOOL_CACHE_BYTES: usize = 32 * 1024 * 1024;
/// Maximum single entry size eligible for in-memory caching (2 MiB).
pub const MAX_TOOL_CACHE_ENTRY_BYTES: usize = 2 * 1024 * 1024;

/// Zero-allocation serialized JSON byte estimator avoiding `serde_json::to_string` heap churn on cache stores.
fn estimate_json_value_bytes(val: &Value) -> usize {
    match val {
        Value::Null => 4,
        Value::Bool(true) => 4,
        Value::Bool(false) => 5,
        Value::Number(_) => 12,
        Value::String(s) => s.len().saturating_add(2),
        Value::Array(arr) => {
            let inner: usize = arr
                .iter()
                .map(|v| estimate_json_value_bytes(v).saturating_add(1))
                .sum();
            inner.saturating_add(2)
        }
        Value::Object(map) => {
            let inner: usize = map
                .iter()
                .map(|(k, v)| {
                    k.len()
                        .saturating_add(4)
                        .saturating_add(estimate_json_value_bytes(v))
                })
                .sum();
            inner.saturating_add(2)
        }
    }
}

/// Maximum number of entries retained by `ToolExecutionCache`.
pub const MAX_TOOL_CACHE_ENTRIES: usize = 512;

/// Deterministic SHA-256 keyed in-memory read cache backed by `MEOW-JOY` / `HEAV3NS-OVER`'s
/// true O(1) intrusive-arena LRU (`IntrusiveLru`) with epoch-guarded coherence, zero-allocation
/// byte estimation, and path-scoped invalidation.
struct CachedToolEntry {
    paths: Vec<PathBuf>,
    value: Value,
    stat_stamp: Option<TargetStatStamp>,
}

pub struct ToolExecutionCache {
    lru: IntrusiveLru<CachedToolEntry>,
    pub max_bytes: usize,
    epoch: u64,
    pub hits: u64,
    pub misses: u64,
    pub stale_writes_rejected: u64,
}

impl fmt::Debug for ToolExecutionCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolExecutionCache")
            .field("entries", &self.lru.len())
            .field("total_bytes", &self.lru.total_bytes())
            .field("max_bytes", &self.max_bytes)
            .field("epoch", &self.epoch)
            .field("hits", &self.hits)
            .field("misses", &self.misses)
            .field("evictions", &self.lru.evictions())
            .field("stale_writes_rejected", &self.stale_writes_rejected)
            .finish()
    }
}

impl Default for ToolExecutionCache {
    fn default() -> Self {
        Self {
            lru: IntrusiveLru::new(MAX_TOOL_CACHE_ENTRIES, MAX_TOOL_CACHE_BYTES),
            max_bytes: MAX_TOOL_CACHE_BYTES,
            epoch: 0,
            hits: 0,
            misses: 0,
            stale_writes_rejected: 0,
        }
    }
}

impl ToolExecutionCache {
    pub fn is_cacheable(tool_name: &str) -> bool {
        matches!(
            canonical_tool_name(tool_name),
            "view_file"
                | "list_dir"
                | "file_info"
                | "find_files"
                | "grep_search"
                | "directory_tree"
                | "search_symbols"
        )
    }

    /// Computes a deterministic SHA-256 cache key by streaming canonical JSON directly into
    /// `Sha256` without cloning `args` or allocating an intermediate JSON `String`.
    pub fn compute_key(tool_name: &str, args: &Map<String, Value>, cwd: &Path) -> String {
        struct Sha256Writer<'a>(&'a mut Sha256);
        impl std::io::Write for Sha256Writer<'_> {
            #[inline]
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.update(buf);
                Ok(buf.len())
            }
            #[inline]
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let canonical = canonical_tool_name(tool_name);
        let mut hasher = Sha256::new();
        hasher.update(canonical.as_bytes());
        hasher.update(b":");
        hasher.update(cwd.to_string_lossy().as_bytes());
        hasher.update(b":");
        let strip_default_dot = matches!(
            canonical,
            "list_dir" | "find_files" | "grep_search" | "directory_tree" | "search_symbols"
        );
        let skip_path = strip_default_dot
            && args
                .get("path")
                .and_then(Value::as_str)
                .is_some_and(|p| matches!(p.trim(), "" | "." | "./"));

        if skip_path {
            hasher.update(b"{");
            let mut first = true;
            for (k, v) in args {
                if k == "path" {
                    continue;
                }
                if !first {
                    hasher.update(b",");
                }
                first = false;
                let _ = serde_json::to_writer(Sha256Writer(&mut hasher), k);
                hasher.update(b":");
                let _ = serde_json::to_writer(Sha256Writer(&mut hasher), v);
            }
            hasher.update(b"}");
        } else {
            let _ = serde_json::to_writer(Sha256Writer(&mut hasher), args);
        }

        let digest = hasher.finalize();
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for &b in &digest {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
        out
    }

    /// O(1) cache lookup with zero heap allocation on LRU promotion.
    pub fn lookup(&mut self, key: &str) -> Option<Value> {
        if let Some(entry) = self.lru.get(key) {
            self.hits += 1;
            Some(entry.value.clone())
        } else {
            self.misses += 1;
            None
        }
    }

    /// Verifies that the cached single-path target's live kernel `(exists, ino, len, mtime)` still
    /// matches the snapshot captured at store time (catching external edits to `list_dir` / `file_info`).
    pub fn are_target_stats_fresh(&self, key: &str) -> bool {
        let Some(entry) = self.lru.peek(key) else {
            return false;
        };
        let (Some(path), Some(stamp)) = (entry.paths.first(), &entry.stat_stamp) else {
            return true;
        };
        if stamp.racy_at_record_time {
            return false;
        }
        let cur = capture_target_stat(path);
        #[cfg(unix)]
        let ino_ok = cur.ino == stamp.ino;
        #[cfg(not(unix))]
        let ino_ok = true;
        cur.exists == stamp.exists && cur.len == stamp.len && cur.modified == stamp.modified && ino_ok
    }

    pub fn total_bytes(&self) -> usize {
        self.lru.total_bytes()
    }

    pub fn evictions(&self) -> u64 {
        self.lru.evictions()
    }

    pub fn len(&self) -> usize {
        self.lru.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lru.is_empty()
    }

    pub fn current_epoch(&self) -> u64 {
        self.epoch
    }

    /// Monotonically advances the cache epoch without clearing unrelated entries.
    /// Called before a mutating tool begins so concurrent in-flight readers cannot poison the cache.
    pub fn bump_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    pub fn store(&mut self, key: String, paths: Vec<PathBuf>, value: Value) {
        let entry_bytes = estimate_json_value_bytes(&value);
        if entry_bytes > MAX_TOOL_CACHE_ENTRY_BYTES.min(self.max_bytes) {
            return;
        }
        let _ = self.lru.resize_budget(MAX_TOOL_CACHE_ENTRIES, self.max_bytes);
        let stat_stamp = if paths.len() == 1 {
            Some(capture_target_stat(&paths[0]))
        } else {
            None
        };
        self.lru.insert(
            key,
            CachedToolEntry {
                paths,
                value,
                stat_stamp,
            },
            entry_bytes,
        );
    }

    /// Inserts into the cache only if no mutation invalidation occurred since `expected_epoch`.
    /// Prevents stale in-flight reads from poisoning the cache after a concurrent write.
    pub fn store_if_epoch(
        &mut self,
        expected_epoch: u64,
        key: String,
        paths: Vec<PathBuf>,
        value: Value,
    ) -> bool {
        if self.epoch != expected_epoch {
            self.stale_writes_rejected += 1;
            return false;
        }
        self.store(key, paths, value);
        true
    }

    pub fn invalidate_paths(&mut self, mutated: &[PathBuf]) {
        self.epoch = self.epoch.wrapping_add(1);
        if mutated.is_empty() {
            self.lru.clear();
            return;
        }
        self.lru.retain(|_, entry| {
            !entry.paths.is_empty()
                && !entry.paths.iter().any(|cp| {
                    mutated
                        .iter()
                        .any(|mp| cp == mp || cp.starts_with(mp) || mp.starts_with(cp))
                })
        });
    }

    pub fn clear(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.lru.clear();
    }
}

/// Number of lock-striped shards in `SingleFlightCoalescer` (eliminates single-mutex hot-key contention).
pub const SINGLE_FLIGHT_SHARDS: usize = 16;
/// Hard ceiling on simultaneously tracked in-flight keys to prevent unbounded map growth under floods.
pub const MAX_INFLIGHT_FLIGHTS: usize = 512;

type FlightOutcome = Result<(Value, bool), String>;
type FlightEntry = (u64, Vec<PathBuf>, watch::Receiver<Option<FlightOutcome>>);
type FlightMap = HashMap<String, FlightEntry>;

/// Drop-safe, ABA-proof leader guard for an in-flight coalesced read/search execution.
pub struct SingleFlightGuard {
    key: String,
    flight_id: u64,
    tx: Option<watch::Sender<Option<FlightOutcome>>>,
    inflight: Option<Arc<Mutex<FlightMap>>>,
    active_inflight: Option<Arc<AtomicUsize>>,
}

impl SingleFlightGuard {
    fn remove_if_owned(&self) {
        let Some(ref shard) = self.inflight else {
            return;
        };
        let mut map = shard.lock().unwrap_or_else(|e| e.into_inner());
        if map.get(&self.key).map(|(id, _, _)| *id) == Some(self.flight_id)
            && map.remove(&self.key).is_some()
        {
            if let Some(ref counter) = self.active_inflight {
                counter.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }

    /// Removes this flight (if still the active owner) and broadcasts the outcome to all waiting followers.
    pub fn complete(mut self, outcome: FlightOutcome) {
        self.remove_if_owned();
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Some(outcome));
        }
    }
}

impl Drop for SingleFlightGuard {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            self.remove_if_owned();
            drop(tx);
        }
    }
}

/// Result of attempting to join an in-flight read/search request.
pub enum FlightSlot {
    Leader(SingleFlightGuard),
    Follower(watch::Receiver<Option<FlightOutcome>>),
}

/// 16-shard lock-striped, bounded single-flight request coalescer that deduplicates concurrent
/// identical read-only tool executions with fail-soft saturation bypass (`MAX_INFLIGHT_FLIGHTS`).
#[derive(Debug)]
pub struct SingleFlightCoalescer {
    shards: Vec<Arc<Mutex<FlightMap>>>,
    active_inflight: Arc<AtomicUsize>,
    max_inflight: usize,
    next_flight_id: AtomicU64,
    leader_executions: AtomicU64,
    coalesced_hits: AtomicU64,
    saturation_bypasses: AtomicU64,
}

impl Default for SingleFlightCoalescer {
    fn default() -> Self {
        Self::with_max_inflight(MAX_INFLIGHT_FLIGHTS)
    }
}

impl SingleFlightCoalescer {
    pub fn with_max_inflight(max_inflight: usize) -> Self {
        let shards = (0..SINGLE_FLIGHT_SHARDS)
            .map(|_| Arc::new(Mutex::new(HashMap::new())))
            .collect();
        Self {
            shards,
            active_inflight: Arc::new(AtomicUsize::new(0)),
            max_inflight: max_inflight.max(1),
            next_flight_id: AtomicU64::new(0),
            leader_executions: AtomicU64::new(0),
            coalesced_hits: AtomicU64::new(0),
            saturation_bypasses: AtomicU64::new(0),
        }
    }

    fn shard_for(&self, key: &str) -> &Arc<Mutex<FlightMap>> {
        let idx = shard_index_for_id(key, self.shards.len());
        &self.shards[idx]
    }

    pub fn acquire(&self, key: &str) -> FlightSlot {
        self.acquire_with_paths(key, Vec::new())
    }

    pub fn acquire_with_paths(&self, key: &str, resources: Vec<PathBuf>) -> FlightSlot {
        let shard = self.shard_for(key);
        let mut map = shard.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, _, rx)) = map.get(key) {
            self.coalesced_hits.fetch_add(1, Ordering::Relaxed);
            return FlightSlot::Follower(rx.clone());
        }
        let flight_id = self.next_flight_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = watch::channel(None);
        let reserved = self
            .active_inflight
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
                if cur < self.max_inflight {
                    Some(cur + 1)
                } else {
                    None
                }
            })
            .is_ok();
        self.leader_executions.fetch_add(1, Ordering::Relaxed);
        if !reserved {
            drop(map);
            self.saturation_bypasses.fetch_add(1, Ordering::Relaxed);
            return FlightSlot::Leader(SingleFlightGuard {
                key: key.to_string(),
                flight_id,
                tx: Some(tx),
                inflight: None,
                active_inflight: None,
            });
        }
        map.insert(key.to_string(), (flight_id, resources, rx));
        FlightSlot::Leader(SingleFlightGuard {
            key: key.to_string(),
            flight_id,
            tx: Some(tx),
            inflight: Some(Arc::clone(shard)),
            active_inflight: Some(Arc::clone(&self.active_inflight)),
        })
    }

    /// Detaches all currently tracked in-flight keys across all shards.
    pub fn invalidate_all(&self) {
        for shard in &self.shards {
            let mut map = shard.lock().unwrap_or_else(|e| e.into_inner());
            let removed = map.len();
            if removed > 0 {
                map.clear();
                self.active_inflight.fetch_sub(removed, Ordering::AcqRel);
            }
        }
    }

    /// Detaches only in-flight keys whose resources are empty (workspace-wide) or overlap `mutated`,
    /// preserving coalescing for disjoint concurrent reads/searches.
    pub fn invalidate_paths(&self, mutated: &[PathBuf]) {
        if mutated.is_empty() {
            self.invalidate_all();
            return;
        }
        for shard in &self.shards {
            let mut map = shard.lock().unwrap_or_else(|e| e.into_inner());
            let before = map.len();
            if before == 0 {
                continue;
            }
            map.retain(|_, (_, flight_paths, _)| {
                !flight_paths.is_empty()
                    && !flight_paths.iter().any(|fp| {
                        mutated
                            .iter()
                            .any(|mp| fp == mp || fp.starts_with(mp) || mp.starts_with(fp))
                    })
            });
            let removed = before.saturating_sub(map.len());
            if removed > 0 {
                self.active_inflight.fetch_sub(removed, Ordering::AcqRel);
            }
        }
    }

    pub fn active_inflight(&self) -> usize {
        self.active_inflight.load(Ordering::Acquire)
    }

    pub fn saturation_bypasses(&self) -> u64 {
        self.saturation_bypasses.load(Ordering::Relaxed)
    }

    pub fn stats(&self) -> (u64, u64) {
        (
            self.leader_executions.load(Ordering::Relaxed),
            self.coalesced_hits.load(Ordering::Relaxed),
        )
    }

    pub fn reset_stats(&self) {
        self.leader_executions.store(0, Ordering::Relaxed);
        self.coalesced_hits.store(0, Ordering::Relaxed);
        self.saturation_bypasses.store(0, Ordering::Relaxed);
    }
}
