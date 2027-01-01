// [LAYER: INFRASTRUCTURE]
//! Kernel-mtime-verified, `.gitignore`-aware, single-flight-built in-memory workspace file index
//! and bounded 16 MiB file-content cache with panic-safe mutex recovery and duplicate-free eviction.

use crate::infrastructure::hygiene_ops::resolve_git_dir;
use crate::infrastructure::sharded_cache::{DEFAULT_SHARD_COUNT, ShardedLruCache};
use crate::infrastructure::workspace_fs::{
    read_searchable_text_file_bounded, read_text_file_bounded, verify_canonical_non_symlink_access,
};
use crate::plumbing::hash_utils::lock_unpoison;
use crate::plumbing::traversal_guard::{
    TraversalBudget, is_ignored_workspace_dir, is_likely_binary_extension, is_mtime_racy_at,
    matches_gitignore_dir_with_negations, parse_gitignore_dir_rules,
};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

const MAX_CACHED_WORKSPACES: usize = 8;
const MAX_VERIFIED_DIR_STAMPS: usize = 256;
const MAX_VERIFIED_CONTENT_STAT_FILES: usize = 1_024;
const MAX_INDEX_FALLBACK_TTL: Duration = Duration::from_secs(30);
const MAX_FILE_CONTENT_CACHE_BYTES: usize = 16 * 1024 * 1024;
const MAX_SINGLE_CACHED_FILE_BYTES: usize = 2 * 1024 * 1024;

static INDEX_BUILDS: AtomicU64 = AtomicU64::new(0);
static INDEX_HITS: AtomicU64 = AtomicU64::new(0);
static FILE_CACHE_HITS: AtomicU64 = AtomicU64::new(0);
static FILE_CACHE_MISSES: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct IndexedFileEntry {
    pub abs_path: PathBuf,
    pub rel_path: String,
    pub lower_rel: String,
    pub lower_name: String,
    pub depth: usize,
    pub size_bytes: u64,
    pub modified: Option<SystemTime>,
    #[cfg(unix)]
    pub ino: u64,
    pub likely_binary: bool,
}

#[derive(Debug)]
pub struct WorkspaceFileIndex {
    pub root: PathBuf,
    pub entries: Vec<IndexedFileEntry>,
    pub truncated: bool,
    pub built_at: Instant,
    dir_stamps: Vec<(PathBuf, Option<SystemTime>)>,
    all_dirs_stamped: bool,
}

impl WorkspaceFileIndex {
    /// Verifies directory mtimes (plus `.git/HEAD` and `.git/index` when present) directly against
    /// the kernel filesystem so external edits, file creations, or `git checkout` invalidate immediately.
    fn is_fresh_on_disk(&self) -> bool {
        if self.built_at.elapsed() > MAX_INDEX_FALLBACK_TTL {
            return false;
        }
        if !self.all_dirs_stamped && self.built_at.elapsed() > Duration::from_secs(2) {
            return false;
        }
        for (path, recorded_mtime) in &self.dir_stamps {
            let current_mtime = fs::metadata(path).ok().and_then(|m| m.modified().ok());
            if current_mtime != *recorded_mtime
                || recorded_mtime.is_some_and(|m| is_coarse_mtime_racy(Some(m)))
            {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone, Default)]
struct ScopedGitignoreRules {
    dir_names: Vec<String>,
    rel_prefixes: Vec<String>,
    negated_names: Vec<String>,
    negated_prefixes: Vec<String>,
}

fn index_pool() -> &'static Mutex<HashMap<PathBuf, Arc<WorkspaceFileIndex>>> {
    static POOL: OnceLock<Mutex<HashMap<PathBuf, Arc<WorkspaceFileIndex>>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

fn build_lock_for(canon_root: &Path) -> Arc<Mutex<()>> {
    static BUILD_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let pool = BUILD_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = lock_unpoison(pool);
    if map.len() > 32 {
        map.retain(|_, v| Arc::strong_count(v) > 1);
    }
    Arc::clone(
        map.entry(canon_root.to_path_buf())
            .or_insert_with(|| Arc::new(Mutex::new(()))),
    )
}

#[derive(Debug, Clone)]
struct CachedFileText {
    content: Arc<String>,
    byte_len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    ino: u64,
    cached_at: Instant,
}

const MAX_FILE_CONTENT_CACHE_ENTRIES: usize = 2048;

fn file_content_pool() -> &'static ShardedLruCache<CachedFileText> {
    static POOL: OnceLock<ShardedLruCache<CachedFileText>> = OnceLock::new();
    POOL.get_or_init(|| {
        ShardedLruCache::new(
            DEFAULT_SHARD_COUNT,
            MAX_FILE_CONTENT_CACHE_ENTRIES,
            MAX_FILE_CONTENT_CACHE_BYTES,
        )
    })
}

pub fn workspace_index_telemetry() -> (u64, u64, u64, u64) {
    (
        INDEX_BUILDS.load(Ordering::Relaxed),
        INDEX_HITS.load(Ordering::Relaxed),
        FILE_CACHE_HITS.load(Ordering::Relaxed),
        FILE_CACHE_MISSES.load(Ordering::Relaxed),
    )
}

/// Invalidates cached workspace file indexes covering `path` (or its ancestors) after real mutations.
pub fn invalidate_workspace_index_for_path(path: &Path) {
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    {
        let mut map = lock_unpoison(index_pool());
        map.retain(|root, _| !canon.starts_with(root) && !root.starts_with(&canon));
    }
    invalidate_file_content_path(&canon);
}

/// Clears a single file (or directory subtree) from the 16-shard file content cache.
pub fn invalidate_file_content_path(path: &Path) {
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    file_content_pool().retain(|k, _| {
        let kp = Path::new(k);
        kp != canon && !kp.starts_with(&canon) && !canon.starts_with(kp)
    });
}

/// Invalidates all workspace file indexes and file content caches (e.g., after shell commands or sweeps).
pub fn invalidate_all_workspace_caches() {
    lock_unpoison(index_pool()).clear();
    file_content_pool().clear();
}

fn merge_dir_gitignore(
    dir: &Path,
    dir_rel: &str,
    parent: &Arc<ScopedGitignoreRules>,
    dir_stamps: &mut Vec<(PathBuf, Option<SystemTime>)>,
) -> Arc<ScopedGitignoreRules> {
    let gi_path = dir.join(".gitignore");
    let Ok(meta) = fs::symlink_metadata(&gi_path) else {
        return Arc::clone(parent);
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 64 * 1024 {
        return Arc::clone(parent);
    }
    if dir_stamps.len() < MAX_VERIFIED_DIR_STAMPS {
        dir_stamps.push((gi_path.clone(), meta.modified().ok()));
    }
    let Ok(raw) = fs::read_to_string(&gi_path) else {
        return Arc::clone(parent);
    };
    let (d, p, nd, np) = parse_gitignore_dir_rules(&raw);
    if d.is_empty() && p.is_empty() && nd.is_empty() && np.is_empty() {
        return Arc::clone(parent);
    }
    let mut merged = (**parent).clone();
    merged.dir_names.extend(d);
    merged.negated_names.extend(nd);
    let prefix_join = |item: String| -> String {
        if dir_rel.is_empty() {
            item
        } else {
            format!("{dir_rel}/{item}")
        }
    };
    merged.rel_prefixes.extend(p.into_iter().map(prefix_join));
    merged
        .negated_prefixes
        .extend(np.into_iter().map(prefix_join));
    Arc::new(merged)
}

/// Returns a kernel-mtime-verified, `.gitignore`-aware (including nested `.gitignore` & `!negations`),
/// single-flight-built in-memory file index for `root`.
/// `is_cancelled` allows callers to abort walks cooperatively without coupling to any async runtime.
pub fn get_or_build_workspace_index_with_cancel<F>(
    root: &Path,
    is_cancelled: F,
) -> (Arc<WorkspaceFileIndex>, bool)
where
    F: Fn() -> bool,
{
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    {
        let mut map = lock_unpoison(index_pool());
        if let Some(existing) = map.get(&canon_root) {
            if existing.is_fresh_on_disk() {
                INDEX_HITS.fetch_add(1, Ordering::Relaxed);
                return (Arc::clone(existing), true);
            }
            map.remove(&canon_root);
        }
    }

    let build_lock = build_lock_for(&canon_root);
    let _guard = lock_unpoison(&build_lock);
    {
        let mut map = lock_unpoison(index_pool());
        if let Some(existing) = map.get(&canon_root) {
            if existing.is_fresh_on_disk() {
                INDEX_HITS.fetch_add(1, Ordering::Relaxed);
                return (Arc::clone(existing), true);
            }
            map.remove(&canon_root);
        }
    }

    let mut entries = Vec::with_capacity(512);
    let mut dir_stamps: Vec<(PathBuf, Option<SystemTime>)> = Vec::with_capacity(64);
    let mut all_dirs_stamped = true;

    let dot_git = canon_root.join(".git");
    let dot_git_mtime = fs::symlink_metadata(&dot_git)
        .ok()
        .and_then(|m| m.modified().ok());
    dir_stamps.push((dot_git, dot_git_mtime));
    let git_dir = resolve_git_dir(&canon_root).unwrap_or_else(|| canon_root.join(".git"));
    for git_marker in ["HEAD", "index"] {
        let gm = git_dir.join(git_marker);
        let mtime = fs::metadata(&gm).ok().and_then(|m| m.modified().ok());
        dir_stamps.push((gm, mtime));
    }

    let empty_rules = Arc::new(ScopedGitignoreRules::default());
    let root_rules = merge_dir_gitignore(&canon_root, "", &empty_rules, &mut dir_stamps);
    let mut budget = TraversalBudget::new(30_000, 0, 0);
    let mut stack: Vec<(PathBuf, String, usize, Arc<ScopedGitignoreRules>)> =
        vec![(canon_root.clone(), String::new(), 0, root_rules)];

    while let Some((dir, dir_rel, depth, rules)) = stack.pop() {
        if depth > 14 || budget.is_exhausted() || is_cancelled() {
            break;
        }
        if dir_stamps.len() < MAX_VERIFIED_DIR_STAMPS {
            let m = fs::metadata(&dir).ok().and_then(|md| md.modified().ok());
            dir_stamps.push((dir.clone(), m));
        } else {
            all_dirs_stamped = false;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            if !budget.try_visit_entry() || is_cancelled() {
                break;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let name_os = entry.file_name();
            let name_cow = name_os.to_string_lossy();
            if ft.is_dir() && is_ignored_workspace_dir(name_cow.as_ref()) {
                continue;
            }
            let name = name_cow.into_owned();
            let path = entry.path();
            let rel = if dir_rel.is_empty() {
                name.clone()
            } else {
                format!("{dir_rel}/{name}")
            };
            if ft.is_dir() {
                if matches_gitignore_dir_with_negations(
                    &name,
                    &rel,
                    &rules.dir_names,
                    &rules.rel_prefixes,
                    &rules.negated_names,
                    &rules.negated_prefixes,
                ) || verify_canonical_non_symlink_access(&path).is_err()
                {
                    continue;
                }
                let child_rules = merge_dir_gitignore(&path, &rel, &rules, &mut dir_stamps);
                stack.push((path, rel, depth + 1, child_rules));
            } else if ft.is_file() && verify_canonical_non_symlink_access(&path).is_ok() {
                let meta_opt = entry.metadata().ok();
                let size_bytes = meta_opt.as_ref().map(|m| m.len()).unwrap_or(0);
                let modified = meta_opt.as_ref().and_then(|m| m.modified().ok());
                #[cfg(unix)]
                let ino = {
                    use std::os::unix::fs::MetadataExt;
                    meta_opt.as_ref().map(|m| m.ino()).unwrap_or(0)
                };
                let lower_name = name.to_lowercase();
                let lower_rel = rel.to_lowercase();
                let likely_binary = is_likely_binary_extension(&name);
                entries.push(IndexedFileEntry {
                    abs_path: path,
                    rel_path: rel,
                    lower_rel,
                    lower_name,
                    depth,
                    size_bytes,
                    modified,
                    #[cfg(unix)]
                    ino,
                    likely_binary,
                });
            }
        }
    }

    entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    let built = Arc::new(WorkspaceFileIndex {
        root: canon_root.clone(),
        entries,
        truncated: budget.is_exhausted(),
        built_at: Instant::now(),
        dir_stamps,
        all_dirs_stamped,
    });
    INDEX_BUILDS.fetch_add(1, Ordering::Relaxed);

    if !is_cancelled() {
        let mut map = lock_unpoison(index_pool());
        if map.len() >= MAX_CACHED_WORKSPACES {
            map.retain(|_, v| v.built_at.elapsed() <= MAX_INDEX_FALLBACK_TTL);
            if map.len() >= MAX_CACHED_WORKSPACES {
                if let Some(oldest_k) = map
                    .iter()
                    .min_by_key(|(_, v)| v.built_at)
                    .map(|(k, _)| k.clone())
                {
                    map.remove(&oldest_k);
                }
            }
        }
        map.insert(canon_root, Arc::clone(&built));
    }

    (built, false)
}

/// Convenience wrapper for synchronous callers without cooperative cancellation.
pub fn get_or_build_workspace_index(root: &Path) -> (Arc<WorkspaceFileIndex>, bool) {
    get_or_build_workspace_index_with_cancel(root, || false)
}

fn is_coarse_mtime_racy(modified: Option<SystemTime>) -> bool {
    is_mtime_racy_at(modified, SystemTime::now())
}

/// Verifies whether the cached `WorkspaceFileIndex` covering `root` is still completely fresh
/// against kernel directory mtimes + `.git/HEAD` + `.git/index`.
pub fn is_workspace_index_fresh_on_disk(root: &Path) -> bool {
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let existing = {
        let map = lock_unpoison(index_pool());
        map.get(&canon_root).cloned()
    };
    let Some(existing) = existing else {
        return false;
    };
    if existing.is_fresh_on_disk() {
        return true;
    }
    lock_unpoison(index_pool()).remove(&canon_root);
    false
}

/// Like `is_workspace_index_fresh_on_disk`, but returns `true` when no index is currently cached.
pub fn is_workspace_index_fresh_if_cached(root: &Path) -> bool {
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let existing = {
        let map = lock_unpoison(index_pool());
        map.get(&canon_root).cloned()
    };
    let Some(existing) = existing else {
        return true;
    };
    if existing.is_fresh_on_disk() {
        return true;
    }
    lock_unpoison(index_pool()).remove(&canon_root);
    false
}

/// Verifies BOTH directory structure AND non-binary file metadata `(ino, len, mtime)` under `root`
/// so content-scanning caches never return stale results after external in-place file edits.
pub fn is_workspace_contents_fresh_on_disk(root: &Path) -> bool {
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let existing = {
        let map = lock_unpoison(index_pool());
        map.get(&canon_root).cloned()
    };
    let Some(existing) = existing else {
        return false;
    };
    if !existing.is_fresh_on_disk() {
        lock_unpoison(index_pool()).remove(&canon_root);
        return false;
    }
    let now = SystemTime::now();
    let mut checked = 0usize;
    for entry in &existing.entries {
        if entry.likely_binary {
            continue;
        }
        checked += 1;
        if checked > MAX_VERIFIED_CONTENT_STAT_FILES {
            return existing.built_at.elapsed() <= Duration::from_secs(1);
        }
        let Ok(meta) = fs::metadata(&entry.abs_path) else {
            lock_unpoison(index_pool()).remove(&canon_root);
            return false;
        };
        let cur_mod = meta.modified().ok();
        #[cfg(unix)]
        let ino_ok = {
            use std::os::unix::fs::MetadataExt;
            meta.ino() == entry.ino
        };
        #[cfg(not(unix))]
        let ino_ok = true;
        if !ino_ok
            || meta.len() != entry.size_bytes
            || cur_mod != entry.modified
            || is_mtime_racy_at(cur_mod, now)
        {
            lock_unpoison(index_pool()).remove(&canon_root);
            return false;
        }
    }
    true
}

/// Reads a UTF-8 file from the bounded in-memory content cache when kernel metadata (`ino`, `len`,
/// `mtime`) matches and is outside any coarse-mtime POSIX racy-git window.
/// Deduplicates `order` queue keys on re-insertion so updated hot files are never prematurely evicted.
pub fn read_text_cached_bounded(
    path: &Path,
    max_bytes: usize,
    searchable_only: bool,
) -> Result<(Arc<String>, bool), String> {
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let meta =
        fs::metadata(&canon).map_err(|e| format!("Failed to stat '{}': {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("'{}' is not a regular file", path.display()));
    }
    let meta_len = meta.len();
    let meta_mod = meta.modified().ok();
    #[cfg(unix)]
    let meta_ino = {
        use std::os::unix::fs::MetadataExt;
        meta.ino()
    };

    let canon_key = canon.to_string_lossy().into_owned();
    if meta_len <= MAX_SINGLE_CACHED_FILE_BYTES as u64 && !is_coarse_mtime_racy(meta_mod) {
        if let Some(hit) = file_content_pool().get(&canon_key) {
            #[cfg(unix)]
            let ino_match = hit.ino == meta_ino;
            #[cfg(not(unix))]
            let ino_match = true;
            if ino_match
                && hit.byte_len == meta_len
                && hit.modified == meta_mod
                && hit.cached_at.elapsed() <= Duration::from_secs(60)
            {
                FILE_CACHE_HITS.fetch_add(1, Ordering::Relaxed);
                return Ok((Arc::clone(&hit.content), true));
            }
        }
    }

    FILE_CACHE_MISSES.fetch_add(1, Ordering::Relaxed);
    let raw = if searchable_only {
        read_searchable_text_file_bounded(&canon, max_bytes)?
    } else {
        read_text_file_bounded(&canon, max_bytes)?
    };
    let arc = Arc::new(raw);
    if arc.len() <= MAX_SINGLE_CACHED_FILE_BYTES {
        let footprint = arc.len().max(64);
        file_content_pool().insert(
            canon_key,
            CachedFileText {
                content: Arc::clone(&arc),
                byte_len: meta_len,
                modified: meta_mod,
                #[cfg(unix)]
                ino: meta_ino,
                cached_at: Instant::now(),
            },
            footprint,
        );
    }
    Ok((arc, false))
}
