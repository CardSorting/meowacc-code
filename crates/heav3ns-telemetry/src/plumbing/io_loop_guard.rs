// [LAYER: PLUMBING]
//! Hard-bounded I/O cycle & write-amplification loop guard (0% I/O).
//! Makes infinite read/write/compaction/retry loops mathematically impossible by bounding
//! per-cycle read/write operations, bytes scanned, consecutive zero-progress iterations,
//! and maximum write-amplification factor (`physical_written / logical_appended`).

/// Hard limits for any single read, compaction, or sweep I/O cycle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IoCycleBudget {
    pub max_read_ops: usize,
    pub max_write_ops: usize,
    pub max_read_bytes: u64,
    pub max_write_bytes: u64,
    pub max_zero_progress_steps: usize,
    pub max_write_amplification: f64,
}

impl Default for IoCycleBudget {
    fn default() -> Self {
        Self {
            max_read_ops: 256,
            max_write_ops: 128,
            max_read_bytes: 32 * 1024 * 1024,
            max_write_bytes: 16 * 1024 * 1024,
            max_zero_progress_steps: 4,
            max_write_amplification: 8.0,
        }
    }
}

/// Deterministic I/O loop breaker enforcing hard read/write/progress/amplification bounds.
#[derive(Debug, Clone)]
pub struct IoCycleGuard {
    budget: IoCycleBudget,
    read_ops: usize,
    write_ops: usize,
    read_bytes: u64,
    write_bytes: u64,
    logical_bytes: u64,
    zero_progress_streak: usize,
    tripped_reason: Option<&'static str>,
}

impl IoCycleGuard {
    pub fn new(budget: IoCycleBudget) -> Self {
        Self {
            budget,
            read_ops: 0,
            write_ops: 0,
            read_bytes: 0,
            write_bytes: 0,
            logical_bytes: 0,
            zero_progress_streak: 0,
            tripped_reason: None,
        }
    }

    pub fn try_record_read(&mut self, bytes: u64) -> Result<(), String> {
        if let Some(reason) = self.tripped_reason {
            return Err(format!("IO_LOOP_GUARD_TRIPPED:{reason}"));
        }
        let next_ops = self.read_ops.saturating_add(1);
        let next_bytes = self.read_bytes.saturating_add(bytes);
        if next_ops > self.budget.max_read_ops {
            self.tripped_reason = Some("max_read_ops_exceeded");
            return Err("IO_LOOP_GUARD_TRIPPED:max_read_ops_exceeded".to_string());
        }
        if next_bytes > self.budget.max_read_bytes {
            self.tripped_reason = Some("max_read_bytes_exceeded");
            return Err("IO_LOOP_GUARD_TRIPPED:max_read_bytes_exceeded".to_string());
        }
        self.read_ops = next_ops;
        self.read_bytes = next_bytes;
        Ok(())
    }

    pub fn try_record_write(&mut self, physical_bytes: u64, logical_bytes: u64) -> Result<(), String> {
        if let Some(reason) = self.tripped_reason {
            return Err(format!("IO_LOOP_GUARD_TRIPPED:{reason}"));
        }
        let next_ops = self.write_ops.saturating_add(1);
        let next_phys = self.write_bytes.saturating_add(physical_bytes);
        let next_log = self.logical_bytes.saturating_add(logical_bytes);
        if next_ops > self.budget.max_write_ops {
            self.tripped_reason = Some("max_write_ops_exceeded");
            return Err("IO_LOOP_GUARD_TRIPPED:max_write_ops_exceeded".to_string());
        }
        if next_phys > self.budget.max_write_bytes {
            self.tripped_reason = Some("max_write_bytes_exceeded");
            return Err("IO_LOOP_GUARD_TRIPPED:max_write_bytes_exceeded".to_string());
        }
        if next_log >= 4096 {
            let amp = next_phys as f64 / next_log as f64;
            if amp > self.budget.max_write_amplification {
                self.tripped_reason = Some("write_amplification_exceeded");
                return Err(format!(
                    "IO_LOOP_GUARD_TRIPPED:write_amplification_exceeded ({amp:.2}x > {:.2}x)",
                    self.budget.max_write_amplification
                ));
            }
        }
        self.write_ops = next_ops;
        self.write_bytes = next_phys;
        self.logical_bytes = next_log;
        Ok(())
    }

    pub fn try_record_progress(&mut self, made_progress: bool) -> Result<(), String> {
        if made_progress {
            self.zero_progress_streak = 0;
            return Ok(());
        }
        self.zero_progress_streak = self.zero_progress_streak.saturating_add(1);
        if self.zero_progress_streak >= self.budget.max_zero_progress_steps.max(1) {
            self.tripped_reason = Some("zero_progress_loop");
            return Err("IO_LOOP_GUARD_TRIPPED:zero_progress_loop".to_string());
        }
        Ok(())
    }

    pub fn read_bytes(&self) -> u64 {
        self.read_bytes
    }

    pub fn write_bytes(&self) -> u64 {
        self.write_bytes
    }

    pub fn write_amplification(&self) -> f64 {
        if self.logical_bytes == 0 {
            1.0
        } else {
            ((self.write_bytes as f64 / self.logical_bytes as f64) * 1000.0).round() / 1000.0
        }
    }

    pub fn is_tripped(&self) -> bool {
        self.tripped_reason.is_some()
    }
}
