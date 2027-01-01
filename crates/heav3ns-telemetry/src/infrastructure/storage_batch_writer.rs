// [LAYER: INFRASTRUCTURE]
//! Contention-free, group-commit batched, buffer-pooled, backpressure- & pressure-governed,
//! deduplicating segmented telemetry vault writer implementing [`IBatchedTelemetryStore`].

use crate::domain::factory_types::ProcessedTurnTelemetry;
use crate::domain::interfaces::IBatchedTelemetryStore;
use crate::domain::storage_policy_types::StorageBatchPolicy;
use crate::domain::storage_report_types::StorageHealthSnapshot;
use crate::infrastructure::storage_batch_codec::{
    bundle_dedup_fingerprint, commit_in_flight_batch, estimate_bundle_bytes,
};
use crate::plumbing::buffer_pool::ByteBufferPool;
use crate::plumbing::storage_backpressure::{
    AdmissionDecision, BackpressureConfig, StorageBackpressureGate,
};
use crate::plumbing::storage_latency::{BoundedIdDedupRing, LatencyWindow};
use crate::plumbing::storage_pressure::{
    evaluate_storage_pressure, should_admit_under_pressure, StoragePressureInputs,
    StoragePressureLevel,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

#[derive(Default)]
struct BatchWriterState {
    pending: Vec<ProcessedTurnTelemetry>,
    pending_bytes: usize,
    oldest_enqueued_ms: u64,
    retry_count: u32,
    total_enqueued: u64,
    total_flushed_records: u64,
    total_flushed_batches: u64,
    total_logical_bytes: u64,
    total_physical_bytes: u64,
    segments_rotated: u64,
    dedup_dropped: u64,
    last_flush_ms: u64,
    dedup: BoundedIdDedupRing,
    latency: LatencyWindow,
}

struct FlushLease<'a>(&'a AtomicBool);
impl Drop for FlushLease<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Single-flight, pooled, deduplicating, pressure-governed group-commit telemetry vault writer.
pub struct BatchedTelemetryVaultWriter {
    root_dir: PathBuf,
    policy: StorageBatchPolicy,
    pool: ByteBufferPool,
    backpressure: StorageBackpressureGate,
    flushing: AtomicBool,
    state: Mutex<BatchWriterState>,
}

impl BatchedTelemetryVaultWriter {
    pub fn new(root_dir: impl Into<PathBuf>, policy: StorageBatchPolicy) -> Self {
        let pool = ByteBufferPool::new(
            policy.pool_max_buffers,
            policy.pool_initial_bytes,
            policy.pool_max_retain_bytes,
        );
        let bp = StorageBackpressureGate::new(BackpressureConfig {
            max_records_per_sec: policy.max_records_per_sec,
            max_bytes_per_sec: policy.max_bytes_per_sec,
            max_pending_records: policy.max_pending_records,
            max_pending_bytes: policy.max_pending_bytes,
            circuit_error_threshold: policy.circuit_error_threshold,
            circuit_cooldown_ms: policy.circuit_cooldown_ms,
        });
        Self {
            root_dir: root_dir.into(),
            policy,
            pool,
            backpressure: bp,
            flushing: AtomicBool::new(false),
            state: Mutex::new(BatchWriterState::default()),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    fn current_pressure_unlocked(&self, g: &mut BatchWriterState, now_ms: u64) -> StoragePressureLevel {
        let bp = self.backpressure.snapshot(now_ms);
        let pct = g.latency.percentiles();
        let rec_r = g.pending.len() as f64 / self.policy.max_pending_records.max(1) as f64;
        let byte_r = g.pending_bytes as f64 / self.policy.max_pending_bytes.max(1) as f64;
        evaluate_storage_pressure(StoragePressureInputs {
            pending_ratio: rec_r.max(byte_r),
            disk_quota_ratio: 0.0,
            p95_flush_us: pct.p95_us,
            target_p95_flush_us: self.policy.target_p95_flush_us,
            circuit_open: bp.circuit_open,
        })
    }

    fn try_flush_single_flight(&self, now_ms: u64) -> Result<usize, String> {
        if self
            .flushing
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Ok(0);
        }
        let _lease = FlushLease(&self.flushing);
        self.drain_once_holding_lease(now_ms)
    }

    fn drain_once_holding_lease(&self, now_ms: u64) -> Result<usize, String> {
        let (in_flight, in_flight_bytes) = {
            let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if g.pending.is_empty() {
                return Ok(0);
            }
            let bytes = g.pending_bytes;
            g.pending_bytes = 0;
            g.oldest_enqueued_ms = 0;
            (std::mem::take(&mut g.pending), bytes)
        };
        let count = in_flight.len();
        let started = Instant::now();
        match commit_in_flight_batch(&self.root_dir, &self.policy, &self.pool, &in_flight) {
            Ok((logical, physical, rotated)) => {
                let dur_us = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
                self.backpressure.record_io_success();
                let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
                g.retry_count = 0;
                g.total_flushed_records = g.total_flushed_records.saturating_add(count as u64);
                g.total_flushed_batches = g.total_flushed_batches.saturating_add(1);
                g.total_logical_bytes = g.total_logical_bytes.saturating_add(logical);
                g.total_physical_bytes = g.total_physical_bytes.saturating_add(physical);
                g.segments_rotated = g.segments_rotated.saturating_add(rotated);
                g.last_flush_ms = now_ms;
                g.latency.record_us(dur_us.max(1));
                Ok(count)
            }
            Err(err) => {
                self.backpressure.record_io_failure(now_ms);
                let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if g.retry_count < self.policy.max_in_flight_retries
                    && g.pending.len().saturating_add(count) <= self.policy.max_pending_records
                {
                    g.retry_count = g.retry_count.saturating_add(1);
                    let mut restored = in_flight;
                    restored.append(&mut g.pending);
                    g.pending = restored;
                    g.pending_bytes = g.pending_bytes.saturating_add(in_flight_bytes);
                }
                Err(err)
            }
        }
    }
}

impl IBatchedTelemetryStore for BatchedTelemetryVaultWriter {
    fn enqueue_processed(&self, bundle: ProcessedTurnTelemetry, now_ms: u64) -> Result<bool, String> {
        if bundle.dropped_by_policy {
            return Ok(true);
        }
        let approx = estimate_bundle_bytes(&bundle);
        let high_prio = bundle
            .rlm_tree
            .as_ref()
            .is_some_and(|t| t.eligible_for_rlm_training)
            || bundle
                .sft_episode
                .as_ref()
                .is_some_and(|e| e.eligible_for_training);
        let dedup_fp = bundle_dedup_fingerprint(&bundle);

        let should_flush = {
            let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(fp) = dedup_fp {
                if !g.dedup.check_and_insert(fp) {
                    g.dedup_dropped = g.dedup_dropped.saturating_add(1);
                    return Ok(false);
                }
            }
            let pressure = self.current_pressure_unlocked(&mut g, now_ms);
            if !should_admit_under_pressure(pressure, high_prio) {
                return Ok(false);
            }
            let decision = self.backpressure.evaluate(
                now_ms,
                approx,
                g.pending.len(),
                g.pending_bytes,
                high_prio,
            );
            if decision != AdmissionDecision::Admit {
                return Ok(false);
            }
            if g.pending.is_empty() {
                g.oldest_enqueued_ms = now_ms;
            }
            g.pending.push(bundle);
            g.pending_bytes = g.pending_bytes.saturating_add(approx);
            g.total_enqueued = g.total_enqueued.saturating_add(1);
            g.pending.len() >= self.policy.max_batch_records.max(1)
                || g.pending_bytes >= self.policy.max_batch_bytes.max(1024)
                || now_ms.saturating_sub(g.oldest_enqueued_ms) >= self.policy.max_flush_interval_ms
        };
        if should_flush {
            // Single-flight non-blocking flush prevents flock thundering-herd convoys!
            let _ = self.try_flush_single_flight(now_ms)?;
        }
        Ok(true)
    }

    fn flush(&self, now_ms: u64) -> Result<usize, String> {
        // Bounded drain loop waiting cleanly for any active concurrent flusher to finish.
        let mut total_flushed = 0usize;
        for _ in 0..64 {
            let has_pending = !self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pending
                .is_empty();
            if !has_pending && !self.flushing.load(Ordering::Acquire) {
                break;
            }
            if self
                .flushing
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                let _lease = FlushLease(&self.flushing);
                total_flushed += self.drain_once_holding_lease(now_ms)?;
            } else {
                std::thread::yield_now();
            }
        }
        Ok(total_flushed)
    }

    fn health_snapshot(&self, now_ms: u64) -> StorageHealthSnapshot {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let bp = self.backpressure.snapshot(now_ms);
        let pool_st = self.pool.stats();
        let pct = g.latency.percentiles();
        let pressure = self.current_pressure_unlocked(&mut g, now_ms);
        let amp = if g.total_logical_bytes == 0 {
            1.0
        } else {
            ((g.total_physical_bytes as f64 / g.total_logical_bytes as f64) * 1000.0).round()
                / 1000.0
        };
        StorageHealthSnapshot {
            pending_records: g.pending.len(),
            pending_bytes: g.pending_bytes,
            total_enqueued: g.total_enqueued,
            total_flushed_records: g.total_flushed_records,
            total_flushed_batches: g.total_flushed_batches,
            total_logical_bytes: g.total_logical_bytes,
            total_physical_bytes: g.total_physical_bytes,
            write_amplification_ratio: amp,
            shed_rate_limit: bp.shed_rate_limit,
            shed_queue_saturated: bp.shed_queue_saturated,
            shed_circuit_open: bp.shed_circuit_open,
            circuit_open: bp.circuit_open,
            segments_rotated: g.segments_rotated,
            pool_hits: pool_st.hits,
            pool_misses: pool_st.misses,
            pool_oversized_dropped: pool_st.oversized_dropped,
            dedup_dropped: g.dedup_dropped,
            async_queue_dropped: 0,
            flush_p50_us: pct.p50_us,
            flush_p95_us: pct.p95_us,
            flush_p99_us: pct.p99_us,
            pressure_level: pressure.as_slug().to_string(),
            last_flush_ms: g.last_flush_ms,
        }
    }
}

impl Drop for BatchedTelemetryVaultWriter {
    fn drop(&mut self) {
        let _ = self.flush(0);
    }
}
