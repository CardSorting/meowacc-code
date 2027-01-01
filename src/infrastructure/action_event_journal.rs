// [LAYER: INFRASTRUCTURE]
//! Off-Lock Group-Commit IEEE-802.3 CRC32 Action Event Journal (`action_events.wal`)
//! (ported from `HEAV3NS-OVER` ADR-0023).
//!
//! - Dedicated `hoej-wal-worker` thread drains up to 64 ready frames per group-commit batch into
//!   ONE `write_all` + ONE `sync_data()` — decoupling `RwLock` readers from disk `fsync`.
//! - Binary `HOEJ` encoding, offline auditing, and torn-tail recovery live in
//!   [`crate::infrastructure::action_event_journal_codec`].

use crate::domain::interfaces::IActionEventJournal;
use crate::domain::types::journal_types::{ActionEventRecord, JournalAuditReport, JournalRecoveryReport, JournalWriteOutcome};
use crate::infrastructure::action_event_journal_codec::{audit_wal_file, encode_frame, open_wal_regular_nofollow, replay_wal_file, sha256_raw_bytes, FinalizedMarker, ReplayState, MAX_RAM_EVENTS_PER_STREAM, MAX_RAM_SEQ_HASHES, RECORD_KIND_EVENT, RECORD_KIND_FINALIZED};
use crate::infrastructure::workspace_state_dir::{fallback_temp_state_root, is_symlink, migrate_legacy_file_if_missing, resolve_workspace_runtime_dir};
use crate::plumbing::hash_and_math::lock_unpoison;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
#[cfg(test)]
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;

const WAL_QUEUE_CAP: usize = 2_048;
const MAX_GROUP_COMMIT_BATCH: usize = 256;

enum JournalCmd {
    WriteFrame {
        frame_bytes: Vec<u8>,
        ack_tx: Option<SyncSender<Result<u64, String>>>,
    },
    Flush {
        ack_tx: SyncSender<Result<u64, String>>,
    },
    Shutdown,
}

struct JournalIndex {
    streams: HashMap<String, VecDeque<ActionEventRecord>>,
    seq_hashes: HashMap<(String, u64), [u8; 32]>,
    seq_hash_order: VecDeque<(String, u64)>,
    finalized: HashSet<String>,
    total_appended: u64,
    total_duplicates_ignored: u64,
    ram_evicted_events: u64,
    highest_seq: u64,
    recovery: JournalRecoveryReport,
}

/// Off-lock group-commit IEEE CRC32 action event journal implementing [`IActionEventJournal`].
pub struct FileActionEventJournal {
    path: PathBuf,
    index: RwLock<JournalIndex>,
    tx: Mutex<Option<SyncSender<JournalCmd>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    flushed_batches: Arc<AtomicU64>,
    flushed_frames: Arc<AtomicU64>,
    async_io_errors: Arc<AtomicU64>,
    poisoned: Arc<AtomicBool>,
    last_io_error: Arc<Mutex<Option<String>>>,
}

impl Drop for FileActionEventJournal {
    fn drop(&mut self) {
        if let Some(tx) = lock_unpoison(&self.tx).take() {
            let _ = tx.send(JournalCmd::Shutdown);
        }
        if let Some(handle) = lock_unpoison(&self.worker).take() {
            let _ = handle.join();
        }
    }
}

impl FileActionEventJournal {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        Self::open_with_options(path, true)
    }

    pub fn open_for_workspace(workspace_root: &Path) -> Self {
        let wal_path = resolve_workspace_runtime_dir(workspace_root).join("action_events.wal");
        migrate_legacy_file_if_missing(workspace_root, &wal_path, "action_events.wal");
        Self::open(&wal_path).unwrap_or_else(|_| {
            static FALLBACK_SEQ: AtomicU64 = AtomicU64::new(1);
            let seq = FALLBACK_SEQ.fetch_add(1, Ordering::Relaxed);
            let fallback = fallback_temp_state_root()
                .join("fallback_journals")
                .join(format!("heav3ns_micro_journal_{}_{seq}.wal", std::process::id()));
            Self::open_with_options(fallback, false)
                .expect("fallback action event journal must open")
        })
    }

    pub fn open_with_options(path: impl Into<PathBuf>, fsync_enabled: bool) -> Result<Self, String> {
        let path = path.into();
        if is_symlink(&path) {
            return Err("Refusing symlink action event journal target".to_string());
        }
        // Single-FD confined open from `/`: walks every parent component via O_DIRECTORY|O_NOFOLLOW,
        // creates missing subdirs with 0o700, opens/creates leaf with O_RDWR|O_CREAT|O_NOFOLLOW|O_NONBLOCK (0o600),
        // verifies regular file, clears O_NONBLOCK, and reuses this exact FD for replay + worker writes.
        let mut file = open_wal_regular_nofollow(&path, true, true, "open action journal")?
            .ok_or_else(|| "open action journal returned None".to_string())?;
        let mut replay = ReplayState::default();
        let valid_len = replay_wal_file(&mut file, fsync_enabled, &mut replay)?;
        replay.recovery.recovered_streams = replay.streams.len();
        replay.recovery.unfinalized_streams = replay
            .streams
            .keys()
            .filter(|id| !replay.finalized.contains(*id))
            .count();
        let written_len = file
            .seek(SeekFrom::End(0))
            .map_err(|e| format!("seek action journal end: {e}"))?
            .max(valid_len);

        Self::spawn_with_file(path, file, written_len, fsync_enabled, replay, "hoej-wal-worker")
    }

    #[cfg(test)]
    pub(crate) fn open_with_readonly_worker_for_fault_test(
        path: impl Into<PathBuf>,
    ) -> Result<Self, String> {
        let path = path.into();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| format!("create dir: {e}"))?;
        }
        let _ = OpenOptions::new().create(true).write(true).truncate(false).open(&path);
        let ro_file = OpenOptions::new()
            .read(true)
            .open(&path)
            .map_err(|e| format!("open ro wal: {e}"))?;
        Self::spawn_with_file(
            path,
            ro_file,
            0,
            true,
            ReplayState::default(),
            "hoej-wal-fault-test",
        )
    }

    fn spawn_with_file(
        path: PathBuf,
        file: File,
        written_len: u64,
        fsync_enabled: bool,
        replay: ReplayState,
        thread_name: &str,
    ) -> Result<Self, String> {
        let total_appended = replay.recovery.replayed_events;
        let total_duplicates_ignored = replay.recovery.replayed_duplicates_ignored;
        let flushed_batches = Arc::new(AtomicU64::new(0));
        let flushed_frames = Arc::new(AtomicU64::new(0));
        let async_io_errors = Arc::new(AtomicU64::new(0));
        let poisoned = Arc::new(AtomicBool::new(false));
        let last_io_error = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::sync_channel::<JournalCmd>(WAL_QUEUE_CAP);
        let fb = Arc::clone(&flushed_batches);
        let ff = Arc::clone(&flushed_frames);
        let aie = Arc::clone(&async_io_errors);
        let pois = Arc::clone(&poisoned);
        let lie = Arc::clone(&last_io_error);

        let handle = std::thread::Builder::new()
            .name(thread_name.into())
            .spawn(move || {
                run_group_commit_worker(file, written_len, fsync_enabled, rx, fb, ff, aie, pois, lie);
            })
            .map_err(|e| format!("spawn {thread_name}: {e}"))?;

        Ok(Self {
            path,
            index: RwLock::new(JournalIndex {
                streams: replay.streams,
                seq_hashes: replay.seq_hashes,
                seq_hash_order: replay.seq_hash_order,
                finalized: replay.finalized,
                total_appended,
                total_duplicates_ignored,
                ram_evicted_events: replay.ram_evicted_events,
                highest_seq: replay.highest_seq,
                recovery: replay.recovery,
            }),
            tx: Mutex::new(Some(tx)),
            worker: Mutex::new(Some(handle)),
            flushed_batches,
            flushed_frames,
            async_io_errors,
            poisoned,
            last_io_error,
        })
    }

    fn check_not_poisoned(&self) -> Result<(), String> {
        if self.poisoned.load(Ordering::Acquire) {
            let reason = lock_unpoison(&self.last_io_error)
                .clone()
                .unwrap_or_else(|| "unknown background disk I/O error".to_string());
            return Err(format!(
                "action event journal poisoned after disk I/O error: {reason}"
            ));
        }
        Ok(())
    }

    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }

    pub fn group_commit_stats(&self) -> (u64, u64) {
        (
            self.flushed_batches.load(Ordering::Relaxed),
            self.flushed_frames.load(Ordering::Relaxed),
        )
    }

    fn enqueue_frame(&self, frame_bytes: Vec<u8>, sync_wait: bool) -> Result<u64, String> {
        let tx = lock_unpoison(&self.tx)
            .clone()
            .ok_or_else(|| "journal worker shut down".to_string())?;
        if sync_wait {
            let (ack_tx, ack_rx) = mpsc::sync_channel(1);
            tx.send(JournalCmd::WriteFrame {
                frame_bytes,
                ack_tx: Some(ack_tx),
            })
            .map_err(|_| "journal worker disconnected".to_string())?;
            ack_rx
                .recv()
                .map_err(|_| "journal worker ack channel closed".to_string())?
        } else {
            tx.try_send(JournalCmd::WriteFrame {
                frame_bytes,
                ack_tx: None,
            })
            .map_err(|_| "journal async queue saturated".to_string())?;
            Ok(0)
        }
    }

    pub fn audit_file(path: &Path) -> Result<JournalAuditReport, String> {
        audit_wal_file(path)
    }

    fn append_event_inner(
        &self,
        event: ActionEventRecord,
        sync_wait: bool,
    ) -> Result<JournalWriteOutcome, String> {
        self.check_not_poisoned()?;
        let raw = serde_json::to_vec(&event).map_err(|e| format!("encode event: {e}"))?;
        let payload_hash = sha256_raw_bytes(&raw);
        let frame = encode_frame(RECORD_KIND_EVENT, &raw)?;
        let key = (event.stream_id.clone(), event.seq);

        {
            let mut idx = self.index.write().unwrap_or_else(|e| e.into_inner());
            if let Some(existing_hash) = idx.seq_hashes.get(&key) {
                if existing_hash == &payload_hash {
                    idx.total_duplicates_ignored += 1;
                    return Ok(JournalWriteOutcome::DuplicateIgnored { seq: event.seq });
                }
                return Err(format!(
                    "Conflict: stream '{}' seq {} already committed with a different payload hash",
                    event.stream_id, event.seq
                ));
            }
            idx.seq_hashes.insert(key.clone(), payload_hash);
            idx.seq_hash_order.push_back(key.clone());
            while idx.seq_hash_order.len() > MAX_RAM_SEQ_HASHES {
                if let Some(oldest) = idx.seq_hash_order.pop_front() {
                    idx.seq_hashes.remove(&oldest);
                }
            }
            let mut evicted_now = 0u64;
            let event_seq = event.seq;
            {
                if !idx.streams.contains_key(&event.stream_id) {
                    idx.streams.insert(event.stream_id.clone(), VecDeque::with_capacity(64));
                }
                let stream_buf = idx
                    .streams
                    .get_mut(&event.stream_id)
                    .expect("stream buffer inserted");
                stream_buf.push_back(event);
                while stream_buf.len() > MAX_RAM_EVENTS_PER_STREAM {
                    let _ = stream_buf.pop_front();
                    evicted_now += 1;
                }
            }
            idx.ram_evicted_events += evicted_now;
            idx.total_appended += 1;
            idx.highest_seq = idx.highest_seq.max(event_seq);
        }

        match self.enqueue_frame(frame, sync_wait) {
            Ok(offset) => Ok(JournalWriteOutcome::Appended {
                seq: key.1,
                offset,
            }),
            Err(err) => {
                let mut idx = self.index.write().unwrap_or_else(|e| e.into_inner());
                idx.seq_hashes.remove(&key);
                if let Some(list) = idx.streams.get_mut(&key.0) {
                    if list.back().is_some_and(|e| e.seq == key.1) {
                        list.pop_back();
                    }
                }
                idx.total_appended = idx.total_appended.saturating_sub(1);
                Err(err)
            }
        }
    }
}

impl IActionEventJournal for FileActionEventJournal {
    fn append_event(&self, event: ActionEventRecord) -> Result<JournalWriteOutcome, String> {
        self.append_event_inner(event, true)
    }

    fn append_event_async(&self, event: ActionEventRecord) -> Result<JournalWriteOutcome, String> {
        self.append_event_inner(event, false)
    }

    fn flush_sync(&self) -> Result<u64, String> {
        self.check_not_poisoned()?;
        let tx = lock_unpoison(&self.tx)
            .clone()
            .ok_or_else(|| "journal worker shut down".to_string())?;
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        tx.send(JournalCmd::Flush { ack_tx })
            .map_err(|_| "journal worker disconnected".to_string())?;
        let flushed = ack_rx
            .recv()
            .map_err(|_| "journal flush barrier channel closed".to_string())??;
        self.check_not_poisoned()?;
        Ok(flushed)
    }

    fn highest_seq(&self) -> u64 {
        self.index
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .highest_seq
    }

    fn mark_stream_finalized(&self, stream_id: &str) -> Result<JournalWriteOutcome, String> {
        self.check_not_poisoned()?;
        {
            let mut idx = self.index.write().unwrap_or_else(|e| e.into_inner());
            if idx.finalized.contains(stream_id) {
                return Ok(JournalWriteOutcome::Finalized {
                    stream_id: stream_id.to_string(),
                });
            }
            idx.finalized.insert(stream_id.to_string());
        }
        let marker = FinalizedMarker {
            stream_id: stream_id.to_string(),
        };
        let raw = serde_json::to_vec(&marker).map_err(|e| format!("encode finalized: {e}"))?;
        let frame = encode_frame(RECORD_KIND_FINALIZED, &raw)?;
        let _ = self.enqueue_frame(frame, true)?;
        Ok(JournalWriteOutcome::Finalized {
            stream_id: stream_id.to_string(),
        })
    }

    fn replay_stream(&self, stream_id: &str) -> Vec<ActionEventRecord> {
        self.index
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .streams
            .get(stream_id)
            .map(|d| d.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn recovery_report(&self) -> JournalRecoveryReport {
        self.index
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .recovery
            .clone()
    }

    fn audit(&self) -> Result<JournalAuditReport, String> {
        let flush_err = self.flush_sync().err();
        let (total_appended, total_dups, total_streams, ram_evicted) = {
            let idx = self.index.read().unwrap_or_else(|e| e.into_inner());
            (
                idx.total_appended,
                idx.total_duplicates_ignored,
                idx.streams.len(),
                idx.ram_evicted_events,
            )
        };
        let mut rep = Self::audit_file(&self.path)?;
        rep.total_appended = total_appended;
        rep.total_duplicates_ignored = total_dups;
        rep.total_streams = total_streams;
        rep.async_io_errors = self.async_io_errors.load(Ordering::Acquire);
        rep.poisoned = self.poisoned.load(Ordering::Acquire);
        rep.last_io_error = lock_unpoison(&self.last_io_error)
            .clone()
            .or(flush_err);
        rep.ram_evicted_events = ram_evicted;
        Ok(rep)
    }
}

#[allow(clippy::too_many_arguments)]
fn run_group_commit_worker(
    mut file: File,
    mut written_len: u64,
    fsync_enabled: bool,
    rx: Receiver<JournalCmd>,
    flushed_batches: Arc<AtomicU64>,
    flushed_frames: Arc<AtomicU64>,
    async_io_errors: Arc<AtomicU64>,
    poisoned: Arc<AtomicBool>,
    last_io_error: Arc<Mutex<Option<String>>>,
) {
    let mut batch_buf: Vec<u8> = Vec::with_capacity(64 * 1024);
    let mut write_acks: Vec<(u64, SyncSender<Result<u64, String>>)> = Vec::new();
    let mut flush_acks: Vec<SyncSender<Result<u64, String>>> = Vec::new();

    loop {
        let first = match rx.recv() {
            Ok(cmd) => cmd,
            Err(_) => break,
        };
        batch_buf.clear();
        write_acks.clear();
        flush_acks.clear();
        let mut frames_in_batch = 0u64;
        let mut shutdown = false;

        let mut cmd_opt = Some(first);
        while let Some(cmd) = cmd_opt {
            match cmd {
                JournalCmd::WriteFrame {
                    frame_bytes,
                    ack_tx,
                } => {
                    let offset = written_len + batch_buf.len() as u64;
                    batch_buf.extend_from_slice(&frame_bytes);
                    frames_in_batch += 1;
                    if let Some(tx) = ack_tx {
                        write_acks.push((offset, tx));
                    }
                }
                JournalCmd::Flush { ack_tx } => flush_acks.push(ack_tx),
                JournalCmd::Shutdown => shutdown = true,
            }
            if shutdown || (frames_in_batch as usize) >= MAX_GROUP_COMMIT_BATCH {
                break;
            }
            cmd_opt = rx.try_recv().ok();
        }

        let io_res: Result<(), String> = if !batch_buf.is_empty() {
            file.seek(SeekFrom::Start(written_len))
                .and_then(|_| file.write_all(&batch_buf))
                .and_then(|_| file.flush())
                .and_then(|_| if fsync_enabled { file.sync_data() } else { Ok(()) })
                .map_err(|e| format!("group-commit WAL write failed: {e}"))
        } else if !flush_acks.is_empty() && fsync_enabled {
            file.sync_data()
                .map_err(|e| format!("WAL flush barrier sync_data failed: {e}"))
        } else {
            Ok(())
        };

        match io_res {
            Ok(()) => {
                if !batch_buf.is_empty() {
                    written_len += batch_buf.len() as u64;
                    flushed_batches.fetch_add(1, Ordering::Relaxed);
                    flushed_frames.fetch_add(frames_in_batch, Ordering::Relaxed);
                }
                for (offset, tx) in write_acks.drain(..) {
                    let _ = tx.send(Ok(offset));
                }
                let total_flushed = flushed_frames.load(Ordering::Relaxed);
                let is_poisoned = poisoned.load(Ordering::Acquire);
                let poison_msg = if is_poisoned {
                    lock_unpoison(&last_io_error)
                        .clone()
                        .unwrap_or_else(|| "journal poisoned by prior async write error".to_string())
                } else {
                    String::new()
                };
                for tx in flush_acks.drain(..) {
                    if is_poisoned {
                        let _ = tx.send(Err(poison_msg.clone()));
                    } else {
                        let _ = tx.send(Ok(total_flushed));
                    }
                }
            }
            Err(err) => {
                async_io_errors.fetch_add(1, Ordering::SeqCst);
                *lock_unpoison(&last_io_error) = Some(err.clone());
                poisoned.store(true, Ordering::SeqCst);
                for (_, tx) in write_acks.drain(..) {
                    let _ = tx.send(Err(err.clone()));
                }
                for tx in flush_acks.drain(..) {
                    let _ = tx.send(Err(err.clone()));
                }
            }
        }

        if shutdown {
            break;
        }
    }
}
