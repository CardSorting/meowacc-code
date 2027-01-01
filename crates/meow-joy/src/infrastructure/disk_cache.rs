// [LAYER: INFRASTRUCTURE]
//! Persistent, 16-shard LRU + `GLXB` v3 compressed binary incremental cache backed by the
//! off-lock coalescing `AsyncPersistenceQueue` (`HEAV3NS-OVER` `ADR-0020`/`ADR-0021` style).
//!
//! Eliminates:
//! - Single-lock `RwLock` contention across concurrent audits/subagents (16 FNV-1a shards).
//! - Random-key eviction (true O(1) intrusive-arena LRU with entry + byte bounds).
//! - Synchronous hot-path disk flush stalls (writes coalesce off-lock via bounded FIFO WAL queue).

use crate::domain::docs_rules::DocsCheckReport;
use crate::domain::interfaces::IAnalysisCache;
use crate::domain::models::AuditReport;
use crate::infrastructure::sharded_cache::{DEFAULT_SHARD_COUNT, ShardedLruCache};
use crate::infrastructure::wal_queue::global_persistence_queue;
use crate::infrastructure::workspace_index::{
    get_or_build_workspace_index, is_workspace_contents_fresh_on_disk,
};
use crate::plumbing::code_types::FileAnalysis;
use crate::plumbing::jsonb::{decode_glxb_blob, encode_glxb_blob, is_jsonb_magic};
use crate::plumbing::rot_healer::blake3_hex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

const CACHE_SCHEMA_VERSION: u32 = 8;
const MAX_HOT_REPOS: usize = 32;
const MAX_HOT_REPO_BYTES: usize = 96 * 1024 * 1024;
const MAX_HOT_REPORTS: usize = 64;
const MAX_HOT_REPORT_BYTES: usize = 48 * 1024 * 1024;

static L1_HITS: AtomicU64 = AtomicU64::new(0);
static L1_MISSES: AtomicU64 = AtomicU64::new(0);
static REPORT_L1_HITS: AtomicU64 = AtomicU64::new(0);
static REPORT_L1_MISSES: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
struct HotAuditReportEntry {
    root: PathBuf,
    cfg_stamp: Option<(u64, u128)>,
    report: AuditReport,
}

#[derive(Clone)]
struct HotDocsReportEntry {
    root: PathBuf,
    cfg_stamp: Option<(u64, u128)>,
    report: DocsCheckReport,
}

#[derive(Clone)]
struct HotRepoEntry {
    disk_len: u64,
    disk_mtime_ns: u128,
    pending_async: bool,
    entries: HashMap<String, FileAnalysis>,
}

fn hot_audit_report_cache() -> &'static ShardedLruCache<HotAuditReportEntry> {
    static CACHE: OnceLock<ShardedLruCache<HotAuditReportEntry>> = OnceLock::new();
    CACHE.get_or_init(|| {
        ShardedLruCache::new(DEFAULT_SHARD_COUNT, MAX_HOT_REPORTS, MAX_HOT_REPORT_BYTES)
    })
}

fn hot_docs_report_cache() -> &'static ShardedLruCache<HotDocsReportEntry> {
    static CACHE: OnceLock<ShardedLruCache<HotDocsReportEntry>> = OnceLock::new();
    CACHE.get_or_init(|| {
        ShardedLruCache::new(DEFAULT_SHARD_COUNT, MAX_HOT_REPORTS, MAX_HOT_REPORT_BYTES)
    })
}

fn hot_analysis_cache() -> &'static ShardedLruCache<HotRepoEntry> {
    static CACHE: OnceLock<ShardedLruCache<HotRepoEntry>> = OnceLock::new();
    CACHE.get_or_init(|| {
        ShardedLruCache::new(DEFAULT_SHARD_COUNT, MAX_HOT_REPOS, MAX_HOT_REPO_BYTES)
    })
}

pub fn lookup_hot_audit_report(cache_key: &str, root: &Path) -> Option<AuditReport> {
    let entry = hot_audit_report_cache().get(cache_key)?;
    let cfg_path = root.join("stability.config.json");
    let cur_cfg = disk_stat_stamp(&cfg_path);
    if cur_cfg == entry.cfg_stamp && is_workspace_contents_fresh_on_disk(&entry.root) {
        REPORT_L1_HITS.fetch_add(1, Ordering::Relaxed);
        return Some(entry.report);
    }
    hot_audit_report_cache().remove(cache_key);
    REPORT_L1_MISSES.fetch_add(1, Ordering::Relaxed);
    None
}

pub fn store_hot_audit_report(cache_key: String, root: &Path, report: &AuditReport) {
    let canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let _ = get_or_build_workspace_index(&canon);
    let cfg_stamp = disk_stat_stamp(&canon.join("stability.config.json"));
    let approx_bytes = 2048 + report.violations.len() * 192 + report.advisories.len() * 192;
    hot_audit_report_cache().insert(
        cache_key,
        HotAuditReportEntry {
            root: canon,
            cfg_stamp,
            report: report.clone(),
        },
        approx_bytes,
    );
}

pub fn lookup_hot_docs_report(
    cache_key: &str,
    root: &Path,
    cfg_path: Option<&Path>,
) -> Option<DocsCheckReport> {
    let entry = hot_docs_report_cache().get(cache_key)?;
    let resolved_cfg = cfg_path.map(PathBuf::from).or_else(|| {
        [
            root.join(".meow-joy").join("docs.config.json"),
            root.join("docs.config.json"),
        ]
        .into_iter()
        .find(|p| p.is_file())
    });
    let cur_cfg = resolved_cfg.as_ref().and_then(disk_stat_stamp);
    if cur_cfg == entry.cfg_stamp && is_workspace_contents_fresh_on_disk(&entry.root) {
        REPORT_L1_HITS.fetch_add(1, Ordering::Relaxed);
        return Some(entry.report);
    }
    hot_docs_report_cache().remove(cache_key);
    REPORT_L1_MISSES.fetch_add(1, Ordering::Relaxed);
    None
}

pub fn store_hot_docs_report(
    cache_key: String,
    root: &Path,
    cfg_path: Option<&Path>,
    report: &DocsCheckReport,
) {
    let canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let _ = get_or_build_workspace_index(&canon);
    let resolved_cfg = cfg_path.map(PathBuf::from).or_else(|| {
        [
            canon.join(".meow-joy").join("docs.config.json"),
            canon.join("docs.config.json"),
        ]
        .into_iter()
        .find(|p| p.is_file())
    });
    let cfg_stamp = resolved_cfg.as_ref().and_then(disk_stat_stamp);
    let approx_bytes = 2048 + report.broken_links.len() * 160;
    hot_docs_report_cache().insert(
        cache_key,
        HotDocsReportEntry {
            root: canon,
            cfg_stamp,
            report: report.clone(),
        },
        approx_bytes,
    );
}

pub fn evict_hot_reports_for_path(path: &Path) {
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    hot_audit_report_cache().retain(|_, v| !canon.starts_with(&v.root));
    hot_docs_report_cache().retain(|_, v| !canon.starts_with(&v.root));
}

pub fn report_hot_cache_stats() -> (usize, u64, u64) {
    let a = hot_audit_report_cache().stats().entries;
    let d = hot_docs_report_cache().stats().entries;
    (
        a + d,
        REPORT_L1_HITS.load(Ordering::Relaxed),
        REPORT_L1_MISSES.load(Ordering::Relaxed),
    )
}

fn disk_stat_stamp(path: &PathBuf) -> Option<(u64, u128)> {
    let meta = fs::metadata(path).ok()?;
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((meta.len(), mtime_ns))
}

/// Returns process-wide L1 hot cache metrics for diagnostics and `cache.stats`.
pub fn analysis_hot_cache_stats() -> (usize, u64, u64) {
    let repos = hot_analysis_cache().stats().entries;
    (
        repos,
        L1_HITS.load(Ordering::Relaxed),
        L1_MISSES.load(Ordering::Relaxed),
    )
}

/// Clears the process-wide 16-shard L1 analysis, report, and JSONB state caches.
pub fn clear_analysis_hot_cache() {
    hot_analysis_cache().clear();
    hot_audit_report_cache().clear();
    hot_docs_report_cache().clear();
    crate::infrastructure::state_io::clear_state_ram_cache();
}

#[derive(Debug, Serialize, Deserialize)]
struct CacheSnapshot {
    schema_version: u32,
    entries: HashMap<String, FileAnalysis>,
}

/// Zero-clone serialization view eliminating a full `HashMap<String, FileAnalysis>` clone on `save()`.
#[derive(Serialize)]
struct CacheSnapshotRef<'a> {
    schema_version: u32,
    entries: &'a HashMap<String, FileAnalysis>,
}

#[derive(Debug, Clone)]
pub struct BinaryDiskCache {
    cache_root: PathBuf,
}

impl BinaryDiskCache {
    pub fn new(cache_root: Option<PathBuf>) -> Self {
        let resolved = cache_root.unwrap_or_else(default_external_cache_dir);
        Self {
            cache_root: resolved,
        }
    }

    fn cache_file_for(&self, root_dir: &str) -> PathBuf {
        let canonical = fs::canonicalize(root_dir)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| root_dir.to_string());
        let repo_key = blake3_hex(canonical.as_bytes());
        self.cache_root
            .join(format!("repo-{}.bin", &repo_key[..16]))
    }
}

fn decode_cache_snapshot(bytes: &[u8]) -> Option<CacheSnapshot> {
    if is_jsonb_magic(bytes) {
        let raw = decode_glxb_blob(bytes).ok()?;
        bincode::deserialize::<CacheSnapshot>(&raw).ok()
    } else {
        bincode::deserialize::<CacheSnapshot>(bytes).ok()
    }
}

impl IAnalysisCache for BinaryDiskCache {
    fn load(&self, root_dir: &str) -> HashMap<String, FileAnalysis> {
        let path = self.cache_file_for(root_dir);
        let key = path.to_string_lossy().into_owned();
        let disk_stamp = disk_stat_stamp(&path);
        if let Some(hit) = hot_analysis_cache().get(&key) {
            if hit.pending_async
                || disk_stamp
                    .is_some_and(|(len, mtime_ns)| hit.disk_len == len && hit.disk_mtime_ns == mtime_ns)
            {
                L1_HITS.fetch_add(1, Ordering::Relaxed);
                return hit.entries;
            }
        }
        L1_MISSES.fetch_add(1, Ordering::Relaxed);
        const MAX_DISK_CACHE_BYTES: usize = 64 * 1024 * 1024;
        let Ok(bytes) =
            crate::infrastructure::workspace_fs::read_bytes_bounded(&path, MAX_DISK_CACHE_BYTES)
        else {
            return HashMap::new();
        };
        let Some(snapshot) = decode_cache_snapshot(&bytes) else {
            return HashMap::new();
        };
        if snapshot.schema_version != CACHE_SCHEMA_VERSION {
            return HashMap::new();
        }
        if let Some((len, mtime_ns)) = disk_stamp.or_else(|| disk_stat_stamp(&path)) {
            let approx = (snapshot.entries.len() * 512).max(1024);
            hot_analysis_cache().insert(
                key,
                HotRepoEntry {
                    disk_len: len,
                    disk_mtime_ns: mtime_ns,
                    pending_async: false,
                    entries: snapshot.entries.clone(),
                },
                approx,
            );
        }
        snapshot.entries
    }

    fn save(&self, root_dir: &str, entries: &HashMap<String, FileAnalysis>) -> Result<(), String> {
        let path = self.cache_file_for(root_dir);
        let key = path.to_string_lossy().into_owned();
        let snapshot = CacheSnapshotRef {
            schema_version: CACHE_SCHEMA_VERSION,
            entries,
        };
        let raw_bincode = bincode::serialize(&snapshot)
            .map_err(|e| format!("Failed to encode cache snapshot: {e}"))?;
        let (glxb_bytes, _) = encode_glxb_blob(&raw_bincode)?;
        let approx = (entries.len() * 512).max(1024);

        // Route disk persistence off the hot path via the coalescing bounded FIFO WAL worker.
        // If saturated, degrade fail-soft to direct atomic write so no save is ever silently lost.
        let queued = global_persistence_queue()
            .is_some_and(|q| q.try_enqueue_write(path.clone(), glxb_bytes.clone(), false).is_ok());

        if queued {
            hot_analysis_cache().insert(
                key,
                HotRepoEntry {
                    disk_len: glxb_bytes.len() as u64,
                    disk_mtime_ns: 0,
                    pending_async: true,
                    entries: entries.clone(),
                },
                approx,
            );
        } else {
            crate::infrastructure::state_io::write_bytes_atomic(&path, &glxb_bytes)?;
            if let Some((len, mtime_ns)) = disk_stat_stamp(&path) {
                hot_analysis_cache().insert(
                    key,
                    HotRepoEntry {
                        disk_len: len,
                        disk_mtime_ns: mtime_ns,
                        pending_async: false,
                        entries: entries.clone(),
                    },
                    approx,
                );
            }
        }
        Ok(())
    }
}

/// No-op in-memory cache implementation for `--no-cache` or pure library tests.
#[derive(Debug, Default, Clone)]
pub struct NoopAnalysisCache;

impl IAnalysisCache for NoopAnalysisCache {
    fn load(&self, _root_dir: &str) -> HashMap<String, FileAnalysis> {
        HashMap::new()
    }

    fn save(
        &self,
        _root_dir: &str,
        _entries: &HashMap<String, FileAnalysis>,
    ) -> Result<(), String> {
        Ok(())
    }
}

pub fn default_external_cache_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("MEOW_JOY_CACHE_DIR") {
        if !env_dir.trim().is_empty() {
            return PathBuf::from(env_dir);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".cache").join("meow-joy");
    }
    std::env::temp_dir().join("meow-joy-cache")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::wal_queue::flush_global_persistence_queue;
    use tempfile::TempDir;

    #[test]
    fn degrades_gracefully_on_corrupt_or_stale_schema_cache() {
        let cache_dir = TempDir::new().unwrap();
        let repo_dir = TempDir::new().unwrap();
        let cache = BinaryDiskCache::new(Some(cache_dir.path().to_path_buf()));
        let target = repo_dir.path().to_str().unwrap();

        let cache_file = cache.cache_file_for(target);
        fs::write(&cache_file, b"not-valid-bincode").unwrap();
        assert!(cache.load(target).is_empty());

        let stale = CacheSnapshot {
            schema_version: 1,
            entries: HashMap::new(),
        };
        fs::write(&cache_file, bincode::serialize(&stale).unwrap()).unwrap();
        assert!(cache.load(target).is_empty());

        std::thread::scope(|s| {
            for _ in 0..8 {
                let c = &cache;
                s.spawn(move || {
                    c.save(target, &HashMap::new()).unwrap();
                });
            }
        });
        assert!(flush_global_persistence_queue());
        let on_disk = fs::read(&cache_file).unwrap();
        assert!(is_jsonb_magic(&on_disk), "cache snapshot must use GLXB v3 envelope");
    }
}
