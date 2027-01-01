// [LAYER: INFRASTRUCTURE]
//! Hard-fought lessons distilled from BroccoliQ-main (`ShardState.ts`, `Operations.ts::groupOps`,
//! `BufferedDbPool/index.ts`):
//! 1. **Double-Buffered Coalescing Delta Log (`CoalescingDeltaBuffer`)**: Coalesces repeated
//!    mutations to the same job/queue/lock key inside an active buffer, swaps atomically to
//!    in-flight for O(1) binary `GLXB` v3 `.jsonb` delta writes (`broccoli_queue/delta_XXXX.jsonb`),
//!    and fails soft (preserving the in-flight buffer for retry) if persistence transiently fails.
//! 2. **Bounded Lazy-Sorted `LatencyWindow`**: 5,000-sample ring buffer with dirty-flag cached
//!    sorting delivering exact `p50 / p95 / p99` microsecond percentiles with O(1) hot-path recording.

use crate::domain::interfaces::IStorageDrManager;
use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::queue_lock_types::{QueueLatencyPercentiles, QueueResourceLock};
use meow_joy::plumbing::jsonb::encode_jsonb_document;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Path-confined, atomic disk store for `BroccoliJobQueue` delta WAL frames and `GLXB` v3
/// checkpoints, honoring live `IStorageDrManager` containment overrides (`safe_mode` /
/// `disable_compression`).
pub struct QueueDiskStore {
    root: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
    _writer_lock: Option<std::fs::File>,
}

impl QueueDiskStore {
    pub fn new(root: PathBuf, dr: Option<Arc<dyn IStorageDrManager>>) -> Self {
        let writer_lock = Self::try_acquire_writer_lock_file(&root).ok();
        Self {
            root,
            dr,
            _writer_lock: writer_lock,
        }
    }

    /// Fail-closed exclusive writer open enforcing OS `flock(LOCK_EX | LOCK_NB)` on
    /// `<root>/.writer.lock` so two separate processes can never corrupt `delta_*.jsonb` (`G3`).
    pub fn try_open_exclusive(
        root: PathBuf,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Result<Self, String> {
        let lock_file = Self::try_acquire_writer_lock_file(&root)?;
        Ok(Self {
            root,
            dr,
            _writer_lock: Some(lock_file),
        })
    }

    fn try_acquire_writer_lock_file(root: &Path) -> Result<std::fs::File, String> {
        crate::infrastructure::workspace_state_dir::ensure_private_runtime_dir(root)
            .map_err(|e| format!("QUEUE_WRITER_LOCK_CONTENTION: {e}"))?;
        let lock_path = root.join(".writer.lock");
        let mut opts = fs::OpenOptions::new();
        opts.create(true).read(true).write(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let file = opts
            .open(&lock_path)
            .map_err(|e| format!("QUEUE_WRITER_LOCK_CONTENTION: open {} failed: {e}", lock_path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
            if rc != 0 {
                return Err(format!(
                    "QUEUE_WRITER_LOCK_CONTENTION: another process already holds writer lock '{}'",
                    lock_path.display()
                ));
            }
        }
        Ok(file)
    }

    fn normalize_key_rel(&self, key: &str) -> Result<PathBuf, String> {
        crate::infrastructure::confined_fs_openat::normalize_confined_rel_path(Path::new(key))
            .map_err(|e| e.replace("CONFINED_PATH_ESCAPE", "QUEUE_PATH_ESCAPE"))
    }

    pub(crate) fn encode_payload<T: Serialize>(&self, doc: &T) -> Result<Vec<u8>, String> {
        let raw_fallback = self.dr.as_ref().is_some_and(|d| {
            let p = d.containment_posture();
            p.safe_mode_active || p.compression_disabled
        });
        if raw_fallback {
            serde_json::to_vec(doc).map_err(|e| format!("queue raw JSON encode failed: {e}"))
        } else {
            encode_jsonb_document(doc).map(|(bytes, _)| bytes)
        }
    }

    pub(crate) fn put_object(&self, key: &str, bytes: &[u8]) -> Result<(), String> {
        let rel = self.normalize_key_rel(key)?;
        crate::infrastructure::confined_fs_openat::write_atomic_confined_nofollow(
            &self.root, &rel, bytes,
        )
        .map_err(|e| {
            e.replace("RUNTIME_FILE_SYMLINK_REFUSED", "QUEUE_SYMLINK_REFUSED")
                .replace("CONFINED_PARENT_SYMLINK_REFUSED", "QUEUE_SYMLINK_REFUSED")
        })
    }

    pub(crate) fn get_object(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        const MAX_QUEUE_OBJECT_BYTES: usize = 64 * 1024 * 1024;
        let rel = self.normalize_key_rel(key)?;
        crate::infrastructure::confined_fs_openat::read_file_confined_nofollow(
            &self.root,
            &rel,
            MAX_QUEUE_OBJECT_BYTES,
        )
        .map_err(|e| {
            e.replace("CONFINED_FILE_SYMLINK_REFUSED", "QUEUE_SYMLINK_REFUSED")
                .replace("CONFINED_PARENT_SYMLINK_REFUSED", "QUEUE_SYMLINK_REFUSED")
                .replace("CONFINED_FILE_TOO_LARGE", "QUEUE_OBJECT_TOO_LARGE")
        })
    }

    pub(crate) fn delete_object(&self, key: &str) -> Result<bool, String> {
        let rel = self.normalize_key_rel(key)?;
        crate::infrastructure::confined_fs_openat::unlink_file_confined_nofollow(&self.root, &rel)
            .map_err(|e| {
                e.replace("CONFINED_FILE_SYMLINK_REFUSED", "QUEUE_SYMLINK_REFUSED")
                    .replace("CONFINED_PARENT_SYMLINK_REFUSED", "QUEUE_SYMLINK_REFUSED")
            })
    }

    pub(crate) fn list_objects(&self, prefix: &str) -> Vec<String> {
        let (dir_rel, file_prefix) = match prefix.rsplit_once('/') {
            Some((d, f)) => (d, f),
            None => ("", prefix),
        };
        let Ok(names) = crate::infrastructure::confined_fs_openat::list_dir_confined_nofollow(
            &self.root,
            Path::new(dir_rel),
        ) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for name in names {
            if name.starts_with(file_prefix) && !name.contains(".tmp.") {
                let rel = if dir_rel.is_empty() {
                    name
                } else {
                    format!("{dir_rel}/{name}")
                };
                out.push(rel);
            }
        }
        out.sort();
        out
    }
}

pub(crate) const SCHEMA_VERSION: u32 = 1;
pub(crate) const QUEUE_STATE_OBJECT_KEY: &str = "broccoli_queue/state.jsonb";
pub(crate) const QUEUE_DELTA_PREFIX: &str = "broccoli_queue/delta_";
pub(crate) const CHECKPOINT_DELTA_THRESHOLD: u64 = 128;
const LATENCY_RING_CAP: usize = 5_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QueueMetaRecord {
    pub(crate) name: String,
    pub(crate) paused: bool,
    pub(crate) created_at_ms: u64,
    pub(crate) updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PersistedQueueSnapshot {
    pub(crate) schema_version: u32,
    pub(crate) namespace: String,
    pub(crate) sequence: u64,
    pub(crate) queues: Vec<QueueMetaRecord>,
    pub(crate) jobs: Vec<QueueJobRecord>,
    #[serde(default)]
    pub(crate) locks: Vec<QueueResourceLock>,
}

/// Bounded 5,000-sample latency tracker with lazy dirty-flag percentile sorting (`ShardState.ts`).
pub(crate) struct LatencyWindow {
    samples: VecDeque<u64>,
    sorted_cache: Vec<u64>,
    dirty: bool,
}

impl LatencyWindow {
    pub(crate) fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(256),
            sorted_cache: Vec::new(),
            dirty: false,
        }
    }

    pub(crate) fn record(&mut self, value_us: u64) {
        if self.samples.len() >= LATENCY_RING_CAP {
            self.samples.pop_front();
        }
        self.samples.push_back(value_us);
        self.dirty = true;
    }

    pub(crate) fn snapshot_percentiles(&mut self) -> QueueLatencyPercentiles {
        if self.samples.is_empty() {
            return QueueLatencyPercentiles::default();
        }
        if self.dirty {
            self.sorted_cache.clear();
            self.sorted_cache.extend(self.samples.iter().copied());
            self.sorted_cache.sort_unstable();
            self.dirty = false;
        }
        let n = self.sorted_cache.len();
        let pick = |pct: f64| -> u64 {
            let idx = (((n - 1) as f64) * pct).round() as usize;
            self.sorted_cache[idx.min(n - 1)]
        };
        QueueLatencyPercentiles {
            samples: n,
            p50_us: pick(0.50),
            p95_us: pick(0.95),
            p99_us: pick(0.99),
        }
    }
}

/// Coalesced O(1) delta frame persisted as binary `GLXB` v3 `.jsonb` between full checkpoints.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QueueDeltaBatch {
    pub(crate) delta_seq: u64,
    pub(crate) max_job_sequence: u64,
    #[serde(default)]
    pub(crate) upsert_queues: BTreeMap<String, QueueMetaRecord>,
    #[serde(default)]
    pub(crate) upsert_jobs: BTreeMap<String, QueueJobRecord>,
    #[serde(default)]
    pub(crate) delete_jobs: Vec<String>,
    #[serde(default)]
    pub(crate) upsert_locks: BTreeMap<String, QueueResourceLock>,
    #[serde(default)]
    pub(crate) delete_locks: Vec<String>,
}

impl QueueDeltaBatch {
    pub(crate) fn is_empty(&self) -> bool {
        self.upsert_queues.is_empty()
            && self.upsert_jobs.is_empty()
            && self.delete_jobs.is_empty()
            && self.upsert_locks.is_empty()
            && self.delete_locks.is_empty()
    }

    pub(crate) fn op_count(&self) -> usize {
        self.upsert_queues.len()
            + self.upsert_jobs.len()
            + self.delete_jobs.len()
            + self.upsert_locks.len()
            + self.delete_locks.len()
    }

    /// Merges `newer` on top of `self` with last-writer-wins coalescing (`groupOps` pattern).
    pub(crate) fn merge_from(&mut self, newer: QueueDeltaBatch) -> u64 {
        let mut coalesced = 0u64;
        self.max_job_sequence = self.max_job_sequence.max(newer.max_job_sequence);
        for (k, v) in newer.upsert_queues {
            if self.upsert_queues.insert(k, v).is_some() {
                coalesced += 1;
            }
        }
        for (id, job) in newer.upsert_jobs {
            self.delete_jobs.retain(|d| d != &id);
            if self.upsert_jobs.insert(id, job).is_some() {
                coalesced += 1;
            }
        }
        for id in newer.delete_jobs {
            if self.upsert_jobs.remove(&id).is_some() {
                coalesced += 1;
            }
            if !self.delete_jobs.contains(&id) {
                self.delete_jobs.push(id);
            }
        }
        for (res, lock) in newer.upsert_locks {
            self.delete_locks.retain(|d| d != &res);
            if self.upsert_locks.insert(res, lock).is_some() {
                coalesced += 1;
            }
        }
        for res in newer.delete_locks {
            if self.upsert_locks.remove(&res).is_some() {
                coalesced += 1;
            }
            if !self.delete_locks.contains(&res) {
                self.delete_locks.push(res);
            }
        }
        coalesced
    }
}

/// Active ↔ In-Flight double-buffered coalescing WAL coordinator (fail-soft on flush error).
pub(crate) struct CoalescingDeltaBuffer {
    pub(crate) active: QueueDeltaBatch,
    pub(crate) in_flight: Option<QueueDeltaBatch>,
    pub(crate) next_delta_seq: u64,
    pub(crate) deltas_since_checkpoint: u64,
    pub(crate) checkpoints_total: u64,
    pub(crate) coalesced_writes: u64,
}

impl CoalescingDeltaBuffer {
    pub(crate) fn new() -> Self {
        Self {
            active: QueueDeltaBatch::default(),
            in_flight: None,
            next_delta_seq: 1,
            deltas_since_checkpoint: 0,
            checkpoints_total: 0,
            coalesced_writes: 0,
        }
    }

    pub(crate) fn record_queue(&mut self, rec: QueueMetaRecord) {
        if self.active.upsert_queues.insert(rec.name.clone(), rec).is_some() {
            self.coalesced_writes = self.coalesced_writes.saturating_add(1);
        }
    }

    pub(crate) fn record_job_upsert(&mut self, job: QueueJobRecord) {
        self.active.max_job_sequence = self.active.max_job_sequence.max(job.sequence);
        self.active.delete_jobs.retain(|d| d != &job.id);
        if self.active.upsert_jobs.insert(job.id.clone(), job).is_some() {
            self.coalesced_writes = self.coalesced_writes.saturating_add(1);
        }
    }

    pub(crate) fn record_job_delete(&mut self, id: &str) {
        if self.active.upsert_jobs.remove(id).is_some() {
            self.coalesced_writes = self.coalesced_writes.saturating_add(1);
        }
        if !self.active.delete_jobs.iter().any(|d| d == id) {
            self.active.delete_jobs.push(id.to_string());
        }
    }

    pub(crate) fn record_lock_upsert(&mut self, lock: QueueResourceLock) {
        self.active.delete_locks.retain(|d| d != &lock.resource);
        if self
            .active
            .upsert_locks
            .insert(lock.resource.clone(), lock)
            .is_some()
        {
            self.coalesced_writes = self.coalesced_writes.saturating_add(1);
        }
    }

    pub(crate) fn record_lock_delete(&mut self, resource: &str) {
        if self.active.upsert_locks.remove(resource).is_some() {
            self.coalesced_writes = self.coalesced_writes.saturating_add(1);
        }
        if !self.active.delete_locks.iter().any(|d| d == resource) {
            self.active.delete_locks.push(resource.to_string());
        }
    }

    pub(crate) fn pending_ops(&self) -> u64 {
        let a = self.active.op_count() as u64;
        let f = self.in_flight.as_ref().map(|b| b.op_count() as u64).unwrap_or(0);
        a.saturating_add(f)
    }

    /// Atomically swaps `active` into `in_flight` (merging any prior failed in-flight batch for
    /// fail-soft retry) and writes one O(1) compressed `GLXB` v3 `.jsonb` delta object.
    pub(crate) fn flush_delta(&mut self, storage: &QueueDiskStore) -> Result<bool, String> {
        if self.active.is_empty() && self.in_flight.is_none() {
            return Ok(false);
        }
        let active_batch = std::mem::take(&mut self.active);
        let batch = match self.in_flight.take() {
            Some(mut prior) => {
                self.coalesced_writes = self
                    .coalesced_writes
                    .saturating_add(prior.merge_from(active_batch));
                prior
            }
            None => active_batch,
        };
        if batch.is_empty() {
            return Ok(false);
        }
        let mut to_write = batch;
        if to_write.delta_seq == 0 {
            to_write.delta_seq = self.next_delta_seq;
            self.next_delta_seq = self.next_delta_seq.saturating_add(1);
        }
        let key = format!("{}{:012}.jsonb", QUEUE_DELTA_PREFIX, to_write.delta_seq);
        let write_res = storage
            .encode_payload(&to_write)
            .and_then(|bytes| storage.put_object(&key, &bytes));
        match write_res {
            Ok(()) => {
                self.deltas_since_checkpoint = self.deltas_since_checkpoint.saturating_add(1);
                Ok(true)
            }
            Err(e) => {
                // Fail-soft: preserve in-flight batch for automatic retry on next flush!
                self.in_flight = Some(to_write);
                Err(e)
            }
        }
    }

    /// Writes a fresh full binary `GLXB` v3 checkpoint (`state.jsonb`), clears pending buffers,
    /// and removes superseded delta objects.
    pub(crate) fn write_checkpoint(
        &mut self,
        storage: &QueueDiskStore,
        snap: &PersistedQueueSnapshot,
    ) -> Result<(), String> {
        let bytes = storage.encode_payload(snap)?;
        storage.put_object(QUEUE_STATE_OBJECT_KEY, &bytes)?;
        self.active = QueueDeltaBatch::default();
        self.in_flight = None;
        self.deltas_since_checkpoint = 0;
        self.checkpoints_total = self.checkpoints_total.saturating_add(1);
        for key in storage.list_objects(QUEUE_DELTA_PREFIX) {
            let _ = storage.delete_object(&key);
        }
        Ok(())
    }
}

#[cfg(test)]
mod flock_zenith_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn g3_exclusive_writer_flock_fails_closed_on_second_open() {
        let dir = std::env::temp_dir().join(format!(
            "heav3ns_flock_zenith_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let first = QueueDiskStore::try_open_exclusive(dir.clone(), None)
            .expect("first exclusive writer open must succeed");
        let second = QueueDiskStore::try_open_exclusive(dir.clone(), None);
        assert!(
            second.is_err(),
            "second exclusive writer open on same .heav3ns/ root must fail closed"
        );
        drop(first);
        let third = QueueDiskStore::try_open_exclusive(dir.clone(), None);
        assert!(
            third.is_ok(),
            "exclusive open must succeed once first writer releases flock"
        );
        drop(third);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn get_object_refuses_symlinks_via_o_nofollow_and_returns_valid_blob() {
        let dir = std::env::temp_dir().join(format!(
            "heav3ns_qwal_nofollow_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let store = QueueDiskStore::new(dir.clone(), None);
        store.put_object("good.bin", b"valid-payload").unwrap();
        assert_eq!(store.get_object("good.bin").unwrap(), Some(b"valid-payload".to_vec()));

        let secret = dir.join("host_secret.txt");
        std::fs::write(&secret, b"top-secret").unwrap();
        let link = dir.join("evil.bin");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        assert!(
            store.get_object("evil.bin").is_err(),
            "QueueDiskStore::get_object must refuse symlinks via O_NOFOLLOW"
        );

        // Intermediate parent symlink escape MUST fail closed on both put_object and get_object
        let outside = std::env::temp_dir().join(format!("heav3ns_qwal_out_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.bin"), b"OUTSIDE").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("escape_dir")).unwrap();
        let r_err = store.get_object("escape_dir/secret.bin").unwrap_err();
        assert!(r_err.contains("QUEUE_SYMLINK_REFUSED"), "unexpected err: {r_err}");
        let w_err = store.put_object("escape_dir/pwned.bin", b"bad").unwrap_err();
        assert!(w_err.contains("QUEUE_SYMLINK_REFUSED"), "unexpected err: {w_err}");
        let d_err = store.delete_object("escape_dir/secret.bin").unwrap_err();
        assert!(d_err.contains("QUEUE_SYMLINK_REFUSED"), "unexpected del err: {d_err}");
        assert!(outside.join("secret.bin").exists(), "outside file must never be deleted");
        assert!(store.list_objects("escape_dir/").is_empty(), "symlinked dir must never enumerate outside files");
        assert!(!outside.join("pwned.bin").exists());
        let _ = std::fs::remove_dir_all(&outside);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
