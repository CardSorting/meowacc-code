// [LAYER: INFRASTRUCTURE]
use crate::domain::types::cas_types::CasSnapshotManifest;
use crate::infrastructure::workspace_fs_confined::ConfinedWorkspaceDir;
use crate::plumbing::hash_and_math::lock_unpoison;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

/// Matches `BroccoliGitAdmission.workspaceBytes` (`128 MiB`) as the workspace CAS byte ceiling.
pub const MAX_WORKSPACE_CAS_BYTES: u64 = 128 * 1024 * 1024;
/// Matches `load_recent_receipts` reader tail window (`4 MiB`).
pub const MAX_RECEIPTS_BYTES: u64 = 4 * 1024 * 1024;
/// Maximum retained snapshot manifests per workspace (index 0 baseline + up to 39 rolling).
pub const MAX_STORED_SNAPSHOTS: usize = 40;

#[cfg(unix)]
extern "C" {
    fn flock(fd: std::os::raw::c_int, operation: std::os::raw::c_int) -> std::os::raw::c_int;
}

#[cfg(unix)]
const LOCK_SH: std::os::raw::c_int = 1;
#[cfg(unix)]
const LOCK_EX: std::os::raw::c_int = 2;
#[cfg(unix)]
const LOCK_UN: std::os::raw::c_int = 8;

/// Bounded deadline for acquiring the in-process CAS RwLock (`SEC-705`: prevents indefinite thread stalls).
const CAS_PROCESS_LOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Writer-preferring in-process reader/writer lock paired with kernel `flock(LOCK_SH|LOCK_EX)`.
struct ReleasableProcessRwLock {
    state: Mutex<(usize, bool, usize)>, // (active_readers, writer_active, waiting_writers)
    cvar: std::sync::Condvar,
}

impl ReleasableProcessRwLock {
    fn new() -> Self {
        Self {
            state: Mutex::new((0, false, 0)),
            cvar: std::sync::Condvar::new(),
        }
    }

    fn lock_exclusive_timeout(&self, timeout: std::time::Duration) -> Result<(), String> {
        let deadline = std::time::Instant::now() + timeout;
        let mut st = lock_unpoison(&self.state);
        st.2 += 1;
        while st.0 > 0 || st.1 {
            let now = std::time::Instant::now();
            let Some(remaining) = deadline.checked_duration_since(now) else {
                st.2 = st.2.saturating_sub(1);
                if st.2 == 0 && !st.1 {
                    self.cvar.notify_all();
                }
                return Err(format!(
                    "CAS_LOCK_TIMEOUT: timed out after {}ms waiting for exclusive CAS lock",
                    timeout.as_millis()
                ));
            };
            let (guard, wait_res) = self
                .cvar
                .wait_timeout(st, remaining)
                .unwrap_or_else(|e| e.into_inner());
            st = guard;
            if wait_res.timed_out() && (st.0 > 0 || st.1) {
                st.2 = st.2.saturating_sub(1);
                if st.2 == 0 && !st.1 {
                    self.cvar.notify_all();
                }
                return Err(format!(
                    "CAS_LOCK_TIMEOUT: timed out after {}ms waiting for exclusive CAS lock",
                    timeout.as_millis()
                ));
            }
        }
        st.2 -= 1;
        st.1 = true;
        Ok(())
    }

    fn lock_exclusive(&self) -> Result<(), String> {
        self.lock_exclusive_timeout(CAS_PROCESS_LOCK_TIMEOUT)
    }

    fn unlock_exclusive(&self) {
        let mut st = lock_unpoison(&self.state);
        st.1 = false;
        self.cvar.notify_all();
    }

    fn lock_shared_timeout(&self, timeout: std::time::Duration) -> Result<(), String> {
        let deadline = std::time::Instant::now() + timeout;
        let mut st = lock_unpoison(&self.state);
        while st.1 || st.2 > 0 {
            let now = std::time::Instant::now();
            let Some(remaining) = deadline.checked_duration_since(now) else {
                return Err(format!(
                    "CAS_LOCK_TIMEOUT: timed out after {}ms waiting for shared CAS lock",
                    timeout.as_millis()
                ));
            };
            let (guard, wait_res) = self
                .cvar
                .wait_timeout(st, remaining)
                .unwrap_or_else(|e| e.into_inner());
            st = guard;
            if wait_res.timed_out() && (st.1 || st.2 > 0) {
                return Err(format!(
                    "CAS_LOCK_TIMEOUT: timed out after {}ms waiting for shared CAS lock",
                    timeout.as_millis()
                ));
            }
        }
        st.0 += 1;
        Ok(())
    }

    fn lock_shared(&self) -> Result<(), String> {
        self.lock_shared_timeout(CAS_PROCESS_LOCK_TIMEOUT)
    }

    fn unlock_shared(&self) {
        let mut st = lock_unpoison(&self.state);
        st.0 = st.0.saturating_sub(1);
        if st.0 == 0 {
            self.cvar.notify_all();
        }
    }
}

fn process_lock_for(canonical_root: &Path) -> Arc<ReleasableProcessRwLock> {
    static POOL: OnceLock<Mutex<HashMap<PathBuf, Weak<ReleasableProcessRwLock>>>> = OnceLock::new();
    let map = POOL.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = lock_unpoison(map);
    if guard.len() > 64 {
        guard.retain(|_, weak| weak.strong_count() > 0);
    }
    if let Some(existing) = guard.get(canonical_root).and_then(Weak::upgrade) {
        return existing;
    }
    let arc = Arc::new(ReleasableProcessRwLock::new());
    guard.insert(canonical_root.to_path_buf(), Arc::downgrade(&arc));
    arc
}

/// Exclusive cross-thread and cross-process lock guard (zero `Box::leak`, canonicalized key).
pub struct CasLock {
    file: fs::File,
    proc_lock: Arc<ReleasableProcessRwLock>,
}

impl Drop for CasLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            unsafe {
                let _ = flock(self.file.as_raw_fd(), LOCK_UN);
            }
        }
        self.proc_lock.unlock_exclusive();
    }
}

/// Shared cooperative reader transaction lock (`LOCK_SH`): allows concurrent cooperating readers
/// while strictly excluding in-flight restore/undo/capture mutations (`LOCK_EX`).
pub struct CasSharedLock {
    file: fs::File,
    proc_lock: Arc<ReleasableProcessRwLock>,
}

impl Drop for CasSharedLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            unsafe {
                let _ = flock(self.file.as_raw_fd(), LOCK_UN);
            }
        }
        self.proc_lock.unlock_shared();
    }
}

pub fn reject_if_symlink(path: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "Refusing symlink inside CAS root: '{}'",
                path.display()
            ));
        }
    }
    Ok(())
}

pub fn acquire_cas_lock(cas_root: &Path) -> Result<CasLock, String> {
    reject_if_symlink(cas_root)?;
    fs::create_dir_all(cas_root)
        .map_err(|e| format!("Failed creating CAS root '{}': {e}", cas_root.display()))?;
    reject_if_symlink(cas_root)?;
    let canonical = cas_root
        .canonicalize()
        .unwrap_or_else(|_| cas_root.to_path_buf());
    let proc_lock = process_lock_for(&canonical);
    proc_lock.lock_exclusive()?;
    let lock_path = canonical.join(".cas.lock");
    if let Err(e) = reject_if_symlink(&lock_path) {
        proc_lock.unlock_exclusive();
        return Err(e);
    }
    let mut opts = fs::OpenOptions::new();
    opts.create(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = match opts.open(&lock_path) {
        Ok(f) => f,
        Err(e) => {
            proc_lock.unlock_exclusive();
            return Err(format!(
                "Failed opening CAS lock '{}': {e}",
                lock_path.display()
            ));
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        loop {
            if unsafe { flock(file.as_raw_fd(), LOCK_EX) } == 0 {
                break;
            }
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            proc_lock.unlock_exclusive();
            return Err(format!(
                "Failed acquiring CAS flock '{}': {err}",
                lock_path.display()
            ));
        }
    }
    Ok(CasLock { file, proc_lock })
}

pub fn acquire_cas_shared_lock(cas_root: &Path) -> Result<CasSharedLock, String> {
    reject_if_symlink(cas_root)?;
    fs::create_dir_all(cas_root)
        .map_err(|e| format!("Failed creating CAS root '{}': {e}", cas_root.display()))?;
    reject_if_symlink(cas_root)?;
    let canonical = cas_root
        .canonicalize()
        .unwrap_or_else(|_| cas_root.to_path_buf());
    let proc_lock = process_lock_for(&canonical);
    proc_lock.lock_shared()?;
    let lock_path = canonical.join(".cas.lock");
    if let Err(e) = reject_if_symlink(&lock_path) {
        proc_lock.unlock_shared();
        return Err(e);
    }
    let mut opts = fs::OpenOptions::new();
    opts.create(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = match opts.open(&lock_path) {
        Ok(f) => f,
        Err(e) => {
            proc_lock.unlock_shared();
            return Err(format!(
                "Failed opening CAS shared lock '{}': {e}",
                lock_path.display()
            ));
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        loop {
            if unsafe { flock(file.as_raw_fd(), LOCK_SH) } == 0 {
                break;
            }
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            proc_lock.unlock_shared();
            return Err(format!(
                "Failed acquiring CAS shared flock '{}': {err}",
                lock_path.display()
            ));
        }
    }
    Ok(CasSharedLock { file, proc_lock })
}

pub(crate) fn is_regular_direct_child(dir: &Path, entry: &fs::DirEntry) -> bool {
    entry.path().parent() == Some(dir)
        && entry
            .file_type()
            .is_ok_and(|ft| ft.is_file() && !ft.is_symlink())
}

pub fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn validate_snapshot_manifest(m: &CasSnapshotManifest) -> Result<(), String> {
    if m.id.trim().is_empty()
        || m.id.contains('/')
        || m.id.contains('\\')
        || m.id.contains('\0')
        || m.id.contains("..")
    {
        return Err(format!(
            "CAS_MANIFEST_INVALID: unsafe snapshot id '{}'",
            m.id
        ));
    }
    for (rel, entry) in &m.files {
        ConfinedWorkspaceDir::parse_rel_components(rel)
            .map_err(|e| format!("CAS_MANIFEST_INVALID: unsafe rel_path '{rel}': {e}"))?;
        if !is_valid_sha256_hex(&entry.sha256) {
            return Err(format!(
                "CAS_MANIFEST_INVALID: unsafe sha256 '{}' for '{rel}'",
                entry.sha256
            ));
        }
    }
    Ok(())
}

pub fn load_manifests_with_paths(cas_root: &Path) -> Vec<(PathBuf, CasSnapshotManifest)> {
    let dir = cas_root.join("manifests");
    if reject_if_symlink(cas_root).is_err() || reject_if_symlink(&dir).is_err() {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for entry in rd.flatten() {
        if !is_regular_direct_child(&dir, &entry) {
            continue;
        }
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.starts_with(".tmp_") || !name_str.ends_with(".json") {
            continue;
        }
        let path = entry.path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(m) = serde_json::from_str::<CasSnapshotManifest>(&raw) {
                if validate_snapshot_manifest(&m).is_ok() {
                    list.push((path, m));
                }
            }
        }
    }
    list.sort_by(|(_, a), (_, b)| {
        (a.timestamp_ms, a.turn_number, a.id.as_str()).cmp(&(
            b.timestamp_ms,
            b.turn_number,
            b.id.as_str(),
        ))
    });
    list
}

pub fn committed_cas_bytes_locked(cas_root: &Path, _lock: &CasLock) -> u64 {
    let mut total = 0u64;
    let blobs_dir = cas_root.join("blobs");
    if reject_if_symlink(&blobs_dir).is_ok() {
        if let Ok(rd) = fs::read_dir(&blobs_dir) {
            for entry in rd.flatten() {
                if !is_regular_direct_child(&blobs_dir, &entry) {
                    continue;
                }
                if entry
                    .file_name()
                    .to_str()
                    .is_none_or(|s| s.contains(".tmp."))
                {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    let manifests_dir = cas_root.join("manifests");
    if reject_if_symlink(&manifests_dir).is_ok() {
        if let Ok(rd) = fs::read_dir(&manifests_dir) {
            for entry in rd.flatten() {
                if !is_regular_direct_child(&manifests_dir, &entry) {
                    continue;
                }
                if entry
                    .file_name()
                    .to_str()
                    .is_none_or(|s| s.starts_with(".tmp_"))
                {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    total
}

#[cfg(test)]
mod cas_lock_timeout_tests {
    use super::ReleasableProcessRwLock;
    use std::sync::{Arc, Barrier};
    use std::time::Duration;

    #[test]
    fn test_exclusive_timeout_releases_waiting_writer_without_starving_readers() {
        let lock = Arc::new(ReleasableProcessRwLock::new());
        lock.lock_shared_timeout(Duration::from_secs(1))
            .expect("initial shared lock");

        let lock_w = Arc::clone(&lock);
        let entered = Arc::new(Barrier::new(2));
        let entered_w = Arc::clone(&entered);
        let writer = std::thread::spawn(move || {
            entered_w.wait();
            lock_w.lock_exclusive_timeout(Duration::from_millis(25))
        });

        entered.wait();
        let err = writer
            .join()
            .expect("writer thread joined")
            .expect_err("writer must time out while reader holds lock");
        assert!(err.contains("CAS_LOCK_TIMEOUT"), "unexpected error: {err}");

        // Waiting-writer counter must have been decremented & notified so a second reader acquires immediately.
        lock.lock_shared_timeout(Duration::from_millis(250))
            .expect("reader must not be starved after writer timeout");
        lock.unlock_shared();
        lock.unlock_shared();
    }
}
