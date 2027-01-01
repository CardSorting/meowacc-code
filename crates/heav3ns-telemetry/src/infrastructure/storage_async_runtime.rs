// [LAYER: INFRASTRUCTURE]
//! Off-lock background group-commit & stale-telemetry sweeper runtime
//! (`AsyncTelemetryStorageRuntime` implementing [`IBatchedTelemetryStore`] +
//! [`ITelemetryStorageSweeper`]). Uses a strictly bounded `sync_channel` (`try_send` — ZERO
//! caller-thread disk blocking!), coalesces ready batches on a dedicated worker thread, runs
//! anti-thrashing sweeps off-thread, and drains cleanly on `Drop`.

use crate::domain::factory_types::ProcessedTurnTelemetry;
use crate::domain::interfaces::{IBatchedTelemetryStore, ITelemetryStorageSweeper};
use crate::domain::storage_policy_types::{StorageBatchPolicy, StorageRetentionPolicy};
use crate::domain::storage_report_types::{StorageHealthSnapshot, StorageSweepReport};
use crate::infrastructure::storage_batch_writer::BatchedTelemetryVaultWriter;
use crate::infrastructure::storage_sweeper::TelemetryStorageSweeper;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

enum StorageCmd {
    Enqueue {
        bundle: Box<ProcessedTurnTelemetry>,
        now_ms: u64,
    },
    Flush {
        now_ms: u64,
        ack: SyncSender<Result<usize, String>>,
    },
    Sweep {
        now_ms: u64,
        force: bool,
        ack: SyncSender<Result<StorageSweepReport, String>>,
    },
    Shutdown,
}

/// Off-thread non-blocking group-commit storage & dedicated sweeper runtime.
pub struct AsyncTelemetryStorageRuntime {
    writer: Arc<BatchedTelemetryVaultWriter>,
    tx: Mutex<Option<SyncSender<StorageCmd>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    async_queue_dropped: Arc<AtomicU64>,
}

impl AsyncTelemetryStorageRuntime {
    pub fn spawn(
        root_dir: impl Into<PathBuf>,
        batch_policy: StorageBatchPolicy,
        retention_policy: StorageRetentionPolicy,
    ) -> Self {
        let dir = root_dir.into();
        let channel_cap = batch_policy.max_pending_records.clamp(16, 4_096);
        let writer = Arc::new(BatchedTelemetryVaultWriter::new(&dir, batch_policy));
        let sweeper = Arc::new(TelemetryStorageSweeper::new(&dir, retention_policy));
        let (tx, rx) = mpsc::sync_channel::<StorageCmd>(channel_cap);
        let w_bg = Arc::clone(&writer);
        let s_bg = Arc::clone(&sweeper);
        let handle = thread::Builder::new()
            .name("heav3ns-tel-storage".to_string())
            .spawn(move || run_worker_loop(rx, w_bg, s_bg))
            .ok();

        Self {
            writer,
            tx: Mutex::new(Some(tx)),
            worker: Mutex::new(handle),
            async_queue_dropped: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl IBatchedTelemetryStore for AsyncTelemetryStorageRuntime {
    fn enqueue_processed(&self, bundle: ProcessedTurnTelemetry, now_ms: u64) -> Result<bool, String> {
        if bundle.dropped_by_policy {
            return Ok(true);
        }
        let guard = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        let Some(ref tx) = *guard else {
            return Ok(false);
        };
        match tx.try_send(StorageCmd::Enqueue {
            bundle: Box::new(bundle),
            now_ms,
        }) {
            Ok(()) => Ok(true),
            Err(TrySendError::Full(_)) => {
                self.async_queue_dropped.fetch_add(1, Ordering::Relaxed);
                Ok(false)
            }
            Err(TrySendError::Disconnected(_)) => {
                Err("async telemetry storage worker disconnected".to_string())
            }
        }
    }

    fn flush(&self, now_ms: u64) -> Result<usize, String> {
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        {
            let guard = self.tx.lock().unwrap_or_else(|e| e.into_inner());
            let Some(ref tx) = *guard else {
                return self.writer.flush(now_ms);
            };
            tx.send(StorageCmd::Flush { now_ms, ack: ack_tx })
                .map_err(|_| "async telemetry storage worker stopped before flush".to_string())?;
        }
        ack_rx
            .recv()
            .map_err(|_| "async telemetry storage flush ack dropped".to_string())?
    }

    fn health_snapshot(&self, now_ms: u64) -> StorageHealthSnapshot {
        let mut snap = self.writer.health_snapshot(now_ms);
        snap.async_queue_dropped = self.async_queue_dropped.load(Ordering::Relaxed);
        snap
    }
}

impl ITelemetryStorageSweeper for AsyncTelemetryStorageRuntime {
    fn sweep(&self, now_ms: u64, force: bool) -> Result<StorageSweepReport, String> {
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        {
            let guard = self.tx.lock().unwrap_or_else(|e| e.into_inner());
            let Some(ref tx) = *guard else {
                return Err("async telemetry storage worker stopped before sweep".to_string());
            };
            tx.send(StorageCmd::Sweep {
                now_ms,
                force,
                ack: ack_tx,
            })
            .map_err(|_| "async telemetry storage worker stopped before sweep".to_string())?;
        }
        ack_rx
            .recv()
            .map_err(|_| "async telemetry storage sweep ack dropped".to_string())?
    }
}

impl Drop for AsyncTelemetryStorageRuntime {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = tx.send(StorageCmd::Shutdown);
        }
        if let Some(handle) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
    }
}

fn run_worker_loop(
    rx: Receiver<StorageCmd>,
    writer: Arc<BatchedTelemetryVaultWriter>,
    sweeper: Arc<TelemetryStorageSweeper>,
) {
    let mut last_ts = 0u64;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            StorageCmd::Enqueue { bundle, now_ms } => {
                last_ts = now_ms.max(last_ts);
                let _ = writer.enqueue_processed(*bundle, now_ms);
                // Coalesce any additional ready commands immediately without re-sleeping!
                let mut coalesced = 0usize;
                while coalesced < 32 {
                    match rx.try_recv() {
                        Ok(StorageCmd::Enqueue { bundle: b2, now_ms: t2 }) => {
                            last_ts = t2.max(last_ts);
                            let _ = writer.enqueue_processed(*b2, t2);
                            coalesced += 1;
                        }
                        Ok(StorageCmd::Flush { now_ms: t2, ack }) => {
                            let _ = ack.send(writer.flush(t2));
                            break;
                        }
                        Ok(StorageCmd::Sweep { now_ms: t2, force, ack }) => {
                            let _ = writer.flush(t2);
                            let _ = ack.send(sweeper.sweep(t2, force));
                            break;
                        }
                        Ok(StorageCmd::Shutdown) => {
                            let _ = writer.flush(last_ts);
                            return;
                        }
                        Err(_) => break,
                    }
                }
                let _ = sweeper.sweep(last_ts, false);
            }
            StorageCmd::Flush { now_ms, ack } => {
                last_ts = now_ms.max(last_ts);
                let _ = ack.send(writer.flush(now_ms));
            }
            StorageCmd::Sweep { now_ms, force, ack } => {
                last_ts = now_ms.max(last_ts);
                let _ = writer.flush(now_ms);
                let _ = ack.send(sweeper.sweep(now_ms, force));
            }
            StorageCmd::Shutdown => {
                let _ = writer.flush(last_ts);
                return;
            }
        }
    }
    let _ = writer.flush(last_ts);
}
