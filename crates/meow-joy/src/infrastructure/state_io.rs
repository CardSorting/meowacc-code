// [LAYER: INFRASTRUCTURE]
//! Sovereign 16-Shard Lock-Striped `GLXB` v3 Binary JSONB Database Substrate (`state_io`).
//! Ported from `HEAV3NS-OVER` (`ADR-0020` / `ADR-0021`) for all `MEOW-JOY` stores
//! (`trust`, `arch`, `zenith`, `sweep`, `pressure`, `hygiene`).
//!
//! Guarantees:
//! - **16-Shard In-Process Lock Striping** (FNV-1a partitioned `RwLock`) + OS `fs2` advisory locks
//!   in strict canonical lock order (in-process stripe -> OS file lock) preventing both contention
//!   and lock-inversion deadlocks under concurrent multi-agent runs.
//! - **Compressed `GLXB` v3 `.jsonb` Persistence**: winner-take-all zlib + FNV-32 integrity check
//!   with `.bak` shadow recovery and transparent legacy `.json` read/auto-migration.
//! - **16-Shard Stat-Verified O(1) `ShardedLruCache` RAM Layer**: zero disk reads on unchanged state.
//! - Unified env precedence: `MEOW_JOY_STATE_DIR` -> `XDG_STATE_HOME/meow-joy` -> `~/.local/state/meow-joy`.

use crate::infrastructure::sharded_cache::{DEFAULT_SHARD_COUNT, ShardedLruCache};
use crate::plumbing::jsonb::{
    decode_jsonb_or_json, encode_jsonb_document, is_jsonb_magic, shard_index_for_id,
};
use fs2::FileExt;
use serde::{Serialize, de::DeserializeOwned};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::UNIX_EPOCH;

static STATE_TMP_SEQ: AtomicU64 = AtomicU64::new(0);
static STATE_JSONB_WRITES: AtomicU64 = AtomicU64::new(0);
static STATE_JSONB_READS: AtomicU64 = AtomicU64::new(0);
static STATE_JSONB_RAM_HITS: AtomicU64 = AtomicU64::new(0);
static STATE_JSONB_BAK_RECOVERIES: AtomicU64 = AtomicU64::new(0);

const MAX_STATE_RAM_ENTRIES: usize = 256;
const MAX_STATE_RAM_BYTES: usize = 32 * 1024 * 1024;
const MAX_STATE_FILE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone)]
struct CachedStateBlob {
    len: u64,
    mtime_ns: u128,
    bytes: Arc<[u8]>,
}

fn state_stripes() -> &'static Vec<RwLock<()>> {
    static STRIPES: OnceLock<Vec<RwLock<()>>> = OnceLock::new();
    STRIPES.get_or_init(|| (0..DEFAULT_SHARD_COUNT).map(|_| RwLock::new(())).collect())
}

fn state_ram_cache() -> &'static ShardedLruCache<CachedStateBlob> {
    static CACHE: OnceLock<ShardedLruCache<CachedStateBlob>> = OnceLock::new();
    CACHE.get_or_init(|| {
        ShardedLruCache::new(DEFAULT_SHARD_COUNT, MAX_STATE_RAM_ENTRIES, MAX_STATE_RAM_BYTES)
    })
}

fn stripe_for(path: &Path) -> &'static RwLock<()> {
    let key = path.to_string_lossy();
    let idx = shard_index_for_id(&key, DEFAULT_SHARD_COUNT);
    &state_stripes()[idx]
}

fn stat_stamp(path: &Path) -> Option<(u64, u128)> {
    let meta = fs::metadata(path).ok()?;
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((meta.len(), mtime_ns))
}

/// Maps `<dir>/<name>.json` -> `<dir>/<name>.jsonb` (or returns `<target>` if already `.jsonb`).
pub fn jsonb_path_for(target: &Path) -> PathBuf {
    if target.extension().and_then(|e| e.to_str()) == Some("json") {
        target.with_extension("jsonb")
    } else if target.extension().and_then(|e| e.to_str()) == Some("jsonb") {
        target.to_path_buf()
    } else {
        PathBuf::from(format!("{}.jsonb", target.display()))
    }
}

fn backup_path_for(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.bak", path.display()))
}

/// Returns `(ram_entries, ram_hits, disk_reads, jsonb_writes, bak_recoveries)` telemetry.
pub fn state_jsonb_stats() -> (usize, u64, u64, u64, u64) {
    let st = state_ram_cache().stats();
    (
        st.entries,
        STATE_JSONB_RAM_HITS.load(Ordering::Relaxed),
        STATE_JSONB_READS.load(Ordering::Relaxed),
        STATE_JSONB_WRITES.load(Ordering::Relaxed),
        STATE_JSONB_BAK_RECOVERIES.load(Ordering::Relaxed),
    )
}

/// Clears the 16-shard state RAM cache (useful for `cache.clear` or tests).
pub fn clear_state_ram_cache() {
    state_ram_cache().clear();
}

/// Resolves a canonical external state subdirectory (`trust`, `arch`, `zenith`, `sweep`, `pressure`).
pub fn default_state_subdir(subdir: &str) -> PathBuf {
    if let Ok(env_dir) = std::env::var("MEOW_JOY_STATE_DIR") {
        if !env_dir.trim().is_empty() {
            return PathBuf::from(env_dir).join(subdir);
        }
    }
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("meow-joy").join(subdir);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("meow-joy")
            .join(subdir);
    }
    std::env::temp_dir().join(format!("meow-joy-{subdir}"))
}

fn acquire_lock(lock_path: &Path, exclusive: bool) -> Result<File, String> {
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create state dir {parent:?}: {e}"))?;
    }
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(lock_path)
        .map_err(|e| format!("Failed to open lock file {lock_path:?}: {e}"))?;
    if exclusive {
        FileExt::lock_exclusive(&file)
            .map_err(|e| format!("Failed to acquire exclusive state lock: {e}"))?;
    } else {
        FileExt::lock_shared(&file)
            .map_err(|e| format!("Failed to acquire shared state lock: {e}"))?;
    }
    Ok(file)
}

/// Atomically writes bytes to `target` using a sibling temp file, cleaning up the temp file on any error.
pub fn write_bytes_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    write_bytes_atomic_with_backup(target, bytes, false)
}

struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = fs::remove_file(p);
        }
    }
}

fn read_file_capped(path: &Path, max_bytes: usize) -> std::io::Result<Vec<u8>> {
    let f = File::open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if meta.len() > max_bytes as u64 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("state file exceeds {max_bytes}-byte safety cap"),
        ));
    }
    let mut buf = Vec::with_capacity((meta.len() as usize).min(max_bytes));
    f.take(max_bytes as u64 + 1).read_to_end(&mut buf)?;
    if buf.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("state file exceeds {max_bytes}-byte safety cap"),
        ));
    }
    Ok(buf)
}

/// Rotates `target` -> `bak` atomically via O(1) zero-copy hard-link + rename (consuming 0 extra
/// disk blocks since the subsequent `fs::rename(&tmp, target)` replaces `target` with a fresh inode),
/// falling back to atomic copy-to-temp + rename on filesystems without hard-link support.
fn rotate_backup_atomic(target: &Path, bak: &Path) {
    let Ok(meta) = fs::symlink_metadata(target) else {
        return;
    };
    if !meta.is_file() {
        return;
    }
    let seq = STATE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let bak_tmp = target.with_extension(format!("bak.tmp.{}.{}", std::process::id(), seq));
    let mut guard = TempFileGuard::new(bak_tmp.clone());
    let staged = fs::hard_link(target, &bak_tmp).is_ok() || fs::copy(target, &bak_tmp).is_ok();
    if staged && fs::rename(&bak_tmp, bak).is_ok() {
        guard.disarm();
    }
}

/// Atomically writes bytes to `target`, optionally rotating the prior clean file to `<target>.bak`.
/// Uses an RAII `TempFileGuard` so temp files are unconditionally cleaned up on any error or panic.
pub fn write_bytes_atomic_with_backup(
    target: &Path,
    bytes: &[u8],
    keep_backup: bool,
) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create dir {parent:?}: {e}"))?;
        }
    }
    if keep_backup {
        let bak = backup_path_for(target);
        rotate_backup_atomic(target, &bak);
    }
    let seq = STATE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = target.with_extension(format!("tmp.{}.{}", std::process::id(), seq));
    let mut guard = TempFileGuard::new(tmp.clone());
    fs::write(&tmp, bytes).map_err(|e| format!("Failed to write temp file {tmp:?}: {e}"))?;
    fs::rename(&tmp, target)
        .map_err(|e| format!("Failed to persist {target:?} atomically: {e}"))?;
    guard.disarm();
    Ok(())
}

fn try_recover_backup<T: DeserializeOwned>(active: &Path, bytes: &[u8]) -> Option<T> {
    if !is_jsonb_magic(bytes) {
        return None;
    }
    let bak_bytes = read_file_capped(&backup_path_for(active), MAX_STATE_FILE_BYTES).ok()?;
    let recovered = decode_jsonb_or_json::<T>(&bak_bytes).ok()?;
    STATE_JSONB_BAK_RECOVERIES.fetch_add(1, Ordering::Relaxed);
    Some(recovered)
}

fn read_state_unlocked<T: DeserializeOwned>(target: &Path) -> Result<Option<T>, String> {
    let jb = jsonb_path_for(target);
    let jb_stamp = stat_stamp(&jb);
    let legacy_stamp = if target != jb {
        stat_stamp(target)
    } else {
        None
    };
    if jb_stamp.is_none() && legacy_stamp.is_none() {
        return Ok(None);
    }

    let use_legacy = match (legacy_stamp, jb_stamp) {
        (Some((_, lm)), Some((_, jm))) => lm > jm,
        (Some(_), None) => true,
        _ => false,
    };

    let (active, stamp) = if use_legacy {
        (target, legacy_stamp)
    } else {
        (jb.as_path(), jb_stamp)
    };
    let key = active.to_string_lossy().into_owned();
    if let Some((len, mtime_ns)) = stamp {
        if let Some(hit) = state_ram_cache()
            .get(&key)
            .filter(|h| h.len == len && h.mtime_ns == mtime_ns)
        {
            STATE_JSONB_RAM_HITS.fetch_add(1, Ordering::Relaxed);
            return decode_jsonb_or_json::<T>(&hit.bytes).map(Some);
        }
    }

    STATE_JSONB_READS.fetch_add(1, Ordering::Relaxed);
    let bytes = read_file_capped(active, MAX_STATE_FILE_BYTES)
        .map_err(|e| format!("Failed to read state file {active:?}: {e}"))?;
    match decode_jsonb_or_json::<T>(&bytes) {
        Ok(parsed) => {
            if let Some((len, mtime_ns)) = stamp {
                let footprint = bytes.len();
                state_ram_cache().insert(
                    key,
                    CachedStateBlob {
                        len,
                        mtime_ns,
                        bytes: Arc::from(bytes),
                    },
                    footprint,
                );
            }
            Ok(Some(parsed))
        }
        Err(primary_err) => {
            if !use_legacy {
                if let Some(recovered) = try_recover_backup::<T>(active, &bytes) {
                    return Ok(Some(recovered));
                }
            }
            Err(format!("Corrupt state file {active:?}: {primary_err}"))
        }
    }
}

fn write_state_unlocked<T: Serialize>(
    target: &Path,
    value: &T,
    keep_backup: bool,
) -> Result<(), String> {
    let jb = jsonb_path_for(target);
    let (encoded, _) = encode_jsonb_document(value)?;
    write_bytes_atomic_with_backup(&jb, &encoded, keep_backup)?;
    STATE_JSONB_WRITES.fetch_add(1, Ordering::Relaxed);
    // Clean up superseded legacy .json so subsequent reads always hit the compressed .jsonb file
    if target != jb && fs::remove_file(target).is_ok() {
        state_ram_cache().remove(&target.to_string_lossy());
    }
    if !keep_backup {
        let _ = fs::remove_file(backup_path_for(&jb));
    }
    if let Some((len, mtime_ns)) = stat_stamp(&jb) {
        let footprint = encoded.len();
        state_ram_cache().insert(
            jb.to_string_lossy().into_owned(),
            CachedStateBlob {
                len,
                mtime_ns,
                bytes: Arc::from(encoded),
            },
            footprint,
        );
    }
    Ok(())
}

/// Reads and deserializes a state document (compressed `GLXB` v3 `.jsonb` or legacy `.json`)
/// under a striped in-process read lock + shared OS `fs2` lock.
pub fn locked_read_json<T: DeserializeOwned>(
    target: &Path,
    lock_path: &Path,
) -> Result<Option<T>, String> {
    let jb = jsonb_path_for(target);
    if !jb.exists() && !target.exists() {
        return Ok(None);
    }
    let _stripe = stripe_for(&jb).read().unwrap_or_else(|e| e.into_inner());
    let _lock = acquire_lock(lock_path, false)?;
    read_state_unlocked(target)
}

/// Serializes and atomically writes a compressed `GLXB` v3 `.jsonb` state document under a
/// striped in-process write lock + exclusive OS `fs2` lock.
pub fn locked_write_json<T: Serialize>(
    target: &Path,
    lock_path: &Path,
    value: &T,
) -> Result<(), String> {
    let jb = jsonb_path_for(target);
    let _stripe = stripe_for(&jb).write().unwrap_or_else(|e| e.into_inner());
    let _lock = acquire_lock(lock_path, true)?;
    write_state_unlocked(target, value, true)
}

/// Like `locked_write_json`, but omits `.bak` shadow copies (ideal for ephemeral telemetry ledgers
/// such as hygiene timestamps to halve inode/disk usage).
pub fn locked_write_json_no_backup<T: Serialize>(
    target: &Path,
    lock_path: &Path,
    value: &T,
) -> Result<(), String> {
    let jb = jsonb_path_for(target);
    let _stripe = stripe_for(&jb).write().unwrap_or_else(|e| e.into_inner());
    let _lock = acquire_lock(lock_path, true)?;
    write_state_unlocked(target, value, false)
}

/// Performs an atomic read-modify-write `GLXB` v3 `.jsonb` update while holding a single
/// striped write lock + exclusive OS `fs2` lock.
pub fn locked_update_json<T, F>(
    target: &Path,
    lock_path: &Path,
    default_fn: impl FnOnce() -> T,
    mutate: F,
) -> Result<T, String>
where
    T: DeserializeOwned + Serialize,
    F: FnOnce(&mut T) -> Result<(), String>,
{
    let jb = jsonb_path_for(target);
    let _stripe = stripe_for(&jb).write().unwrap_or_else(|e| e.into_inner());
    let _lock = acquire_lock(lock_path, true)?;
    let mut state = match read_state_unlocked::<T>(target)? {
        Some(existing) => existing,
        None => default_fn(),
    };
    mutate(&mut state)?;
    write_state_unlocked(target, &state, true)?;
    Ok(state)
}

/// Performs an atomic read-modify-write update on an optional `GLXB` v3 `.jsonb` state file.
pub fn locked_update_optional_json<T, F>(
    target: &Path,
    lock_path: &Path,
    mutate: F,
) -> Result<T, String>
where
    T: DeserializeOwned + Serialize,
    F: FnOnce(Option<T>) -> Result<T, String>,
{
    let jb = jsonb_path_for(target);
    let _stripe = stripe_for(&jb).write().unwrap_or_else(|e| e.into_inner());
    let _lock = acquire_lock(lock_path, true)?;
    let existing = read_state_unlocked::<T>(target)?;
    let next = mutate(existing)?;
    write_state_unlocked(target, &next, true)?;
    Ok(next)
}
