// [LAYER: PLUMBING]
//! Oversaturation & backpressure admission controller with token-bucket rate limiting,
//! priority-aware load shedding, and consecutive-error I/O circuit breaking (0% I/O).

use std::sync::Mutex;

/// Admission decision returned by [`StorageBackpressureGate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmissionDecision {
    Admit,
    ShedRateLimit,
    ShedQueueSaturated,
    ShedCircuitOpen,
}

/// Configuration bounds for oversaturation protection and I/O circuit breaking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackpressureConfig {
    pub max_records_per_sec: u64,
    pub max_bytes_per_sec: u64,
    pub max_pending_records: usize,
    pub max_pending_bytes: usize,
    pub circuit_error_threshold: u32,
    pub circuit_cooldown_ms: u64,
}

impl Default for BackpressureConfig {
    fn default() -> Self {
        Self {
            max_records_per_sec: 2_000,
            max_bytes_per_sec: 16 * 1024 * 1024,
            max_pending_records: 512,
            max_pending_bytes: 8 * 1024 * 1024,
            circuit_error_threshold: 5,
            circuit_cooldown_ms: 5_000,
        }
    }
}

/// Point-in-time backpressure telemetry counters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackpressureSnapshot {
    pub admitted: u64,
    pub shed_rate_limit: u64,
    pub shed_queue_saturated: u64,
    pub shed_circuit_open: u64,
    pub consecutive_io_errors: u32,
    pub circuit_open: bool,
}

#[derive(Debug)]
struct GateState {
    window_start_ms: u64,
    window_records: u64,
    window_bytes: u64,
    admitted: u64,
    shed_rate_limit: u64,
    shed_queue_saturated: u64,
    shed_circuit_open: u64,
    consecutive_io_errors: u32,
    circuit_open_until_ms: u64,
}

/// Thread-safe storage admission controller preventing queue/IOPS oversaturation and error storms.
#[derive(Debug)]
pub struct StorageBackpressureGate {
    cfg: BackpressureConfig,
    state: Mutex<GateState>,
}

impl StorageBackpressureGate {
    pub fn new(cfg: BackpressureConfig) -> Self {
        Self {
            cfg,
            state: Mutex::new(GateState {
                window_start_ms: 0,
                window_records: 0,
                window_bytes: 0,
                admitted: 0,
                shed_rate_limit: 0,
                shed_queue_saturated: 0,
                shed_circuit_open: 0,
                consecutive_io_errors: 0,
                circuit_open_until_ms: 0,
            }),
        }
    }

    /// Evaluates whether a new record of `approx_bytes` may enter the write pipeline.
    /// High-priority verified records (`high_priority = true`) receive a 15% soft headroom above
    /// normal queue watermarks so low-priority traffic sheds first under contention.
    pub fn evaluate(
        &self,
        now_ms: u64,
        approx_bytes: usize,
        pending_records: usize,
        pending_bytes: usize,
        high_priority: bool,
    ) -> AdmissionDecision {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if g.circuit_open_until_ms > now_ms {
            g.shed_circuit_open = g.shed_circuit_open.saturating_add(1);
            return AdmissionDecision::ShedCircuitOpen;
        }

        let rec_limit = if high_priority {
            self.cfg.max_pending_records
        } else {
            (self.cfg.max_pending_records * 85) / 100
        }
        .max(1);
        let byte_limit = if high_priority {
            self.cfg.max_pending_bytes
        } else {
            (self.cfg.max_pending_bytes * 85) / 100
        }
        .max(1024);

        if pending_records >= rec_limit || pending_bytes.saturating_add(approx_bytes) > byte_limit {
            g.shed_queue_saturated = g.shed_queue_saturated.saturating_add(1);
            return AdmissionDecision::ShedQueueSaturated;
        }

        if g.window_start_ms == 0 || now_ms.saturating_sub(g.window_start_ms) >= 1_000 {
            g.window_start_ms = now_ms;
            g.window_records = 0;
            g.window_bytes = 0;
        }
        let next_recs = g.window_records.saturating_add(1);
        let next_bytes = g.window_bytes.saturating_add(approx_bytes as u64);
        if next_recs > self.cfg.max_records_per_sec || next_bytes > self.cfg.max_bytes_per_sec {
            g.shed_rate_limit = g.shed_rate_limit.saturating_add(1);
            return AdmissionDecision::ShedRateLimit;
        }

        g.window_records = next_recs;
        g.window_bytes = next_bytes;
        g.admitted = g.admitted.saturating_add(1);
        AdmissionDecision::Admit
    }

    pub fn record_io_success(&self) {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        g.consecutive_io_errors = 0;
        g.circuit_open_until_ms = 0;
    }

    pub fn record_io_failure(&self, now_ms: u64) {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        g.consecutive_io_errors = g.consecutive_io_errors.saturating_add(1);
        if g.consecutive_io_errors >= self.cfg.circuit_error_threshold.max(1) {
            g.circuit_open_until_ms = now_ms.saturating_add(self.cfg.circuit_cooldown_ms);
        }
    }

    pub fn snapshot(&self, now_ms: u64) -> BackpressureSnapshot {
        let g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        BackpressureSnapshot {
            admitted: g.admitted,
            shed_rate_limit: g.shed_rate_limit,
            shed_queue_saturated: g.shed_queue_saturated,
            shed_circuit_open: g.shed_circuit_open,
            consecutive_io_errors: g.consecutive_io_errors,
            circuit_open: g.circuit_open_until_ms > now_ms,
        }
    }
}
