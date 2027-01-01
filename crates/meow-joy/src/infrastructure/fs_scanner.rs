// [LAYER: INFRASTRUCTURE]
//! Parallel filesystem workspace scanner using `ignore` (ripgrep walker), `rayon`, and `blake3`.
//! Never uses `mmap` (immune to external truncation SIGBUS crashes) and skips binary/non-UTF-8 files safely.

use crate::domain::interfaces::{
    IWorkspaceScanner, ScannedFileEntry, ScannedWorkspace, StabilityConfig,
};
use crate::infrastructure::sharded_cache::{DEFAULT_SHARD_COUNT, ShardedLruCache};
use crate::plumbing::path_utils::{matches_glob_pattern, normalize_slashes};
use crate::plumbing::rot_healer::blake3_hex;
use ignore::WalkBuilder;
#[cfg(feature = "parallel")]
use rayon::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024; // 8 MB safety ceiling per source file
const MAX_STAT_CACHE_FILES: usize = 16_384;
const MAX_STAT_CACHE_BYTES: usize = 64 * 1024 * 1024;

static FILE_L1_HITS: AtomicU64 = AtomicU64::new(0);
static FILE_L1_MISSES: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
struct CachedScannedFile {
    file_len: u64,
    mtime_ns: u128,
    content_hash: String,
    content: String,
}

fn hot_file_cache() -> &'static ShardedLruCache<CachedScannedFile> {
    static CACHE: OnceLock<ShardedLruCache<CachedScannedFile>> = OnceLock::new();
    CACHE.get_or_init(|| {
        ShardedLruCache::new(DEFAULT_SHARD_COUNT, MAX_STAT_CACHE_FILES, MAX_STAT_CACHE_BYTES)
    })
}

fn meta_stat_stamp(meta: &fs::Metadata) -> (u64, u128) {
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    (meta.len(), mtime_ns)
}

/// Evicts a specific file path from the 16-shard L1 stat-verified scan cache.
pub fn evict_scanned_file_cache(path: &Path) {
    hot_file_cache().remove(&path.to_string_lossy());
    if let Ok(canon) = fs::canonicalize(path) {
        hot_file_cache().remove(&canon.to_string_lossy());
    }
}

/// Clears the process-wide 16-shard L1 stat-verified scan cache.
pub fn clear_scanned_file_cache() {
    hot_file_cache().clear();
}

/// Returns `(cached_files, l1_hits, l1_misses)` for the 16-shard stat-verified file scanner cache.
pub fn scanned_file_cache_stats() -> (usize, u64, u64) {
    let st = hot_file_cache().stats();
    (
        st.entries,
        FILE_L1_HITS.load(Ordering::Relaxed),
        FILE_L1_MISSES.load(Ordering::Relaxed),
    )
}

const SCANNABLE_EXTENSIONS: &[&str] = &[
    ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs", ".rs", ".go", ".py", ".java",
    ".swift", ".c", ".cpp", ".cc", ".h", ".hpp", ".proto", ".sh", ".rb", ".sql", ".vue", ".svelte",
];

#[derive(Debug, Default, Clone)]
pub struct FsWorkspaceScanner;

impl FsWorkspaceScanner {
    pub fn new() -> Self {
        Self
    }
}

impl IWorkspaceScanner for FsWorkspaceScanner {
    fn load_config(&self, root_dir: &str) -> Result<StabilityConfig, String> {
        let cfg_path = Path::new(root_dir).join("stability.config.json");
        if !cfg_path.exists() {
            return Ok(StabilityConfig::default());
        }
        let raw = crate::infrastructure::workspace_fs::read_text_file_bounded(
            &cfg_path,
            1024 * 1024,
        )
        .map_err(|e| format!("Failed to read stability.config.json in {root_dir}: {e}"))?;
        serde_json::from_str::<StabilityConfig>(&raw)
            .map_err(|e| format!("Invalid stability.config.json in {root_dir}: {e}"))
    }

    fn scan_workspace(
        &self,
        root_dir: &str,
        config: &StabilityConfig,
    ) -> Result<ScannedWorkspace, String> {
        let root = Path::new(root_dir);
        if !root.exists() {
            return Err(format!("Target directory does not exist: {root_dir}"));
        }
        if !root.is_dir() {
            return Err(format!("Target path is not a directory: {root_dir}"));
        }

        let mut builder = WalkBuilder::new(root);
        builder
            .follow_links(false)
            .hidden(true)
            .git_ignore(true)
            .git_global(false)
            .git_exclude(true)
            .add_custom_ignore_filename(".joyignore");

        let clean_excludes: Vec<String> = config
            .exclude
            .iter()
            .map(|p| normalize_slashes(p))
            .collect();

        type CandidatePath = (PathBuf, String, String, Option<(u64, u128)>);
        let mut candidate_paths: Vec<CandidatePath> = Vec::new();
        for entry in builder.build().flatten() {
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                continue;
            }
            let path = entry.path();
            let Ok(rel_os) = path.strip_prefix(root) else {
                continue;
            };
            let rel = normalize_slashes(&rel_os.to_string_lossy());
            let Some(ext_static) = scannable_extension_of(&rel) else {
                continue;
            };
            if is_excluded_normalized(&rel, &clean_excludes) {
                continue;
            }
            let stamp = entry.metadata().ok().map(|m| meta_stat_stamp(&m));
            if let Some((len, _)) = stamp {
                if len > MAX_FILE_BYTES {
                    continue;
                }
            }
            candidate_paths.push((path.to_path_buf(), rel, ext_static.to_string(), stamp));
        }

        let skipped_binary = AtomicUsize::new(0);
        let mut misses_to_cache: Vec<(PathBuf, CachedScannedFile)> = Vec::new();

        let process_candidate = |(abs_path, rel, ext, stamp): CandidatePath| {
            if let Some((len, mtime_ns)) = stamp {
                let key = abs_path.to_string_lossy();
                if let Some(hit) = hot_file_cache().get(&key) {
                    if hit.file_len == len && hit.mtime_ns == mtime_ns {
                        FILE_L1_HITS.fetch_add(1, Ordering::Relaxed);
                        return Some((
                            ScannedFileEntry {
                                relative_path: rel,
                                extension: ext,
                                content_hash: hit.content_hash,
                                byte_len: hit.content.len(),
                                content: hit.content,
                            },
                            None,
                        ));
                    }
                }
            }
            FILE_L1_MISSES.fetch_add(1, Ordering::Relaxed);
            let bytes = crate::infrastructure::workspace_fs::read_bytes_bounded(
                &abs_path,
                MAX_FILE_BYTES as usize,
            )
            .ok()?;
            // Fast binary check: reject files containing NUL bytes in first 1024 bytes
            let probe_len = bytes.len().min(1024);
            if bytes[..probe_len].contains(&0) {
                skipped_binary.fetch_add(1, Ordering::Relaxed);
                return None;
            }
            let Ok(content) = String::from_utf8(bytes) else {
                skipped_binary.fetch_add(1, Ordering::Relaxed);
                return None;
            };
            let byte_len = content.len();
            let content_hash = blake3_hex(content.as_bytes());
            let cache_item = stamp.map(|(file_len, mtime_ns)| {
                (
                    abs_path,
                    CachedScannedFile {
                        file_len,
                        mtime_ns,
                        content_hash: content_hash.clone(),
                        content: content.clone(),
                    },
                )
            });
            Some((
                ScannedFileEntry {
                    relative_path: rel,
                    extension: ext,
                    content_hash,
                    byte_len,
                    content,
                },
                cache_item,
            ))
        };

        #[cfg(feature = "parallel")]
        let results: Vec<(ScannedFileEntry, Option<(PathBuf, CachedScannedFile)>)> =
            candidate_paths
                .into_par_iter()
                .filter_map(process_candidate)
                .collect();
        #[cfg(not(feature = "parallel"))]
        let results: Vec<(ScannedFileEntry, Option<(PathBuf, CachedScannedFile)>)> =
            candidate_paths
                .into_iter()
                .filter_map(process_candidate)
                .collect();

        let mut files: Vec<ScannedFileEntry> = Vec::with_capacity(results.len());
        for (entry, maybe_cache) in results {
            files.push(entry);
            if let Some(item) = maybe_cache {
                misses_to_cache.push(item);
            }
        }
        if !misses_to_cache.is_empty() {
            let batch: Vec<(String, CachedScannedFile, usize)> = misses_to_cache
                .into_iter()
                .map(|(p, item)| {
                    let bytes = item.content.len().max(64);
                    (p.to_string_lossy().into_owned(), item, bytes)
                })
                .collect();
            hot_file_cache().insert_batch(batch);
        }

        files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

        let package_entry_points = discover_manifest_entry_points(root);

        Ok(ScannedWorkspace {
            files,
            package_entry_points,
            skipped_binary_files: skipped_binary.load(Ordering::Relaxed),
        })
    }

    fn read_file(&self, root_dir: &str, relative_path: &str) -> Result<String, String> {
        let abs = crate::infrastructure::workspace_fs::resolve_and_verify_workspace_path(
            Path::new(root_dir),
            relative_path,
        )?;
        crate::infrastructure::workspace_fs::read_text_file_bounded(&abs, MAX_FILE_BYTES as usize)
            .map_err(|e| format!("Failed to read {relative_path}: {e}"))
    }

    fn write_file(&self, root_dir: &str, relative_path: &str, content: &str) -> Result<(), String> {
        let abs = crate::infrastructure::workspace_fs::resolve_and_verify_workspace_path(
            Path::new(root_dir),
            relative_path,
        )?;
        crate::infrastructure::workspace_fs::atomic_write_file_raw(&abs, content.as_bytes())
            .map_err(|e| format!("Failed to atomically write {relative_path}: {e}"))?;
        evict_scanned_file_cache(&abs);
        crate::infrastructure::disk_cache::evict_hot_reports_for_path(&abs);
        crate::infrastructure::workspace_index::invalidate_workspace_index_for_path(&abs);
        Ok(())
    }
}

/// Zero-allocation scannable extension matcher (avoids per-file lowercase `String` allocation).
#[inline]
fn scannable_extension_of(rel_path: &str) -> Option<&'static str> {
    let base = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let dot = base.rfind('.')?;
    let raw_ext = &base[dot..];
    SCANNABLE_EXTENSIONS
        .iter()
        .copied()
        .find(|ext| ext.eq_ignore_ascii_case(raw_ext))
}

/// Zero-allocation exclusion matcher operating on pre-normalized patterns.
fn is_excluded_normalized(rel_path: &str, clean_excludes: &[String]) -> bool {
    for pat in clean_excludes {
        if let Some(suffix) = pat.strip_prefix('*') {
            if rel_path.ends_with(suffix) {
                return true;
            }
            continue;
        }
        if rel_path == pat {
            return true;
        }
        // Prefix match (`pat/...`) without allocating `format!("{pat}/")`
        if rel_path.len() > pat.len()
            && rel_path.as_bytes()[pat.len()] == b'/'
            && rel_path.starts_with(pat.as_str())
        {
            return true;
        }
        // Interior segment match (`.../pat/...`) without allocating `format!("/{pat}/")`
        if !pat.is_empty() && !pat.contains('*') && !pat.contains('?') {
            let mut rest = rel_path;
            while let Some(pos) = rest.find(pat.as_str()) {
                let before_ok = pos == 0 || rest.as_bytes()[pos - 1] == b'/';
                let end = pos + pat.len();
                let after_ok = end == rest.len() || rest.as_bytes()[end] == b'/';
                if before_ok && after_ok {
                    return true;
                }
                rest = &rest[pos + 1..];
            }
        }
        if matches_glob_pattern(rel_path, pat) {
            return true;
        }
    }
    false
}

/// Discovers declared production entrypoints from `package.json` and `Cargo.toml`.
fn discover_manifest_entry_points(root: &Path) -> Vec<String> {
    let mut entries = Vec::new();

    // Node.js package.json
    let pkg_path = root.join("package.json");
    if let Ok(raw) =
        crate::infrastructure::workspace_fs::read_text_file_bounded(&pkg_path, 1024 * 1024)
    {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            for key in ["main", "module"] {
                if let Some(s) = val.get(key).and_then(|v| v.as_str()) {
                    push_normalized_entry(&mut entries, s);
                }
            }
            if let Some(bin) = val.get("bin") {
                match bin {
                    serde_json::Value::String(s) => push_normalized_entry(&mut entries, s),
                    serde_json::Value::Object(map) => {
                        for v in map.values() {
                            if let Some(s) = v.as_str() {
                                push_normalized_entry(&mut entries, s);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(exports) = val.get("exports") {
                collect_json_strings(exports, &mut entries);
            }
        }
    }

    // Rust Cargo.toml standard entrypoints
    let cargo_path = root.join("Cargo.toml");
    if cargo_path.exists() {
        for candidate in ["src/lib.rs", "src/main.rs"] {
            if root.join(candidate).exists() {
                push_normalized_entry(&mut entries, candidate);
            }
        }
    }

    entries.sort();
    entries.dedup();
    entries
}

fn push_normalized_entry(entries: &mut Vec<String>, raw: &str) {
    let clean = normalize_slashes(raw).trim_start_matches("./").to_string();
    if !clean.is_empty() && !clean.contains('*') {
        entries.push(clean);
    }
}

fn collect_json_strings(val: &serde_json::Value, out: &mut Vec<String>) {
    match val {
        serde_json::Value::String(s) => push_normalized_entry(out, s),
        serde_json::Value::Object(map) => {
            for v in map.values() {
                collect_json_strings(v, out);
            }
        }
        serde_json::Value::Array(arr) => {
            for v in arr {
                collect_json_strings(v, out);
            }
        }
        _ => {}
    }
}
