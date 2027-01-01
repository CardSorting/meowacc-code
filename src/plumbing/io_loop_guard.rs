// [LAYER: PLUMBING]
//! Hard-bounded I/O & sweep cycle loop guard making unbounded maintenance, compaction,
//! and DR scrub loops structurally impossible.
//!
//! Transferred from MEOW96 (`src/plumbing/io_loop_guard.rs`, `ADR-0008`, `OPERATIONS.md`).

/// Hard limits for any single sweep, compaction, DR scrub, or reconciliation cycle.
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
            max_read_ops: 2_048,
            max_write_ops: 512,
            max_read_bytes: 32 * 1024 * 1024,
            max_write_bytes: 16 * 1024 * 1024,
            max_zero_progress_steps: 4,
            max_write_amplification: 8.0,
        }
    }
}

/// Deterministic cycle breaker enforcing strict read/write op, byte, write-amplification,
/// and zero-progress loop invariants with zero heap allocations.
#[derive(Debug, Clone, Copy)]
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
    #[inline]
    pub const fn new(budget: IoCycleBudget) -> Self {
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

    #[inline]
    pub fn try_record_read(&mut self, bytes: u64) -> Result<(), &'static str> {
        if let Some(reason) = self.tripped_reason {
            return Err(reason);
        }
        let next_ops = self.read_ops.saturating_add(1);
        let next_bytes = self.read_bytes.saturating_add(bytes);
        if next_ops > self.budget.max_read_ops {
            self.tripped_reason = Some("max_read_ops_exceeded");
            return Err("max_read_ops_exceeded");
        }
        if next_bytes > self.budget.max_read_bytes {
            self.tripped_reason = Some("max_read_bytes_exceeded");
            return Err("max_read_bytes_exceeded");
        }
        self.read_ops = next_ops;
        self.read_bytes = next_bytes;
        Ok(())
    }

    #[inline]
    pub fn try_record_write(
        &mut self,
        physical_bytes: u64,
        logical_bytes: u64,
    ) -> Result<(), &'static str> {
        if let Some(reason) = self.tripped_reason {
            return Err(reason);
        }
        let next_ops = self.write_ops.saturating_add(1);
        let next_phys = self.write_bytes.saturating_add(physical_bytes);
        let next_log = self.logical_bytes.saturating_add(logical_bytes);
        if next_ops > self.budget.max_write_ops {
            self.tripped_reason = Some("max_write_ops_exceeded");
            return Err("max_write_ops_exceeded");
        }
        if next_phys > self.budget.max_write_bytes {
            self.tripped_reason = Some("max_write_bytes_exceeded");
            return Err("max_write_bytes_exceeded");
        }
        if next_log >= 4_096 {
            let amp = next_phys as f64 / next_log as f64;
            if amp > self.budget.max_write_amplification {
                self.tripped_reason = Some("write_amplification_exceeded");
                return Err("write_amplification_exceeded");
            }
        }
        self.write_ops = next_ops;
        self.write_bytes = next_phys;
        self.logical_bytes = next_log;
        Ok(())
    }

    #[inline]
    pub fn try_record_progress(&mut self, made_progress: bool) -> Result<(), &'static str> {
        if let Some(reason) = self.tripped_reason {
            return Err(reason);
        }
        if made_progress {
            self.zero_progress_streak = 0;
            return Ok(());
        }
        self.zero_progress_streak = self.zero_progress_streak.saturating_add(1);
        if self.zero_progress_streak >= self.budget.max_zero_progress_steps.max(1) {
            self.tripped_reason = Some("zero_progress_loop");
            return Err("zero_progress_loop");
        }
        Ok(())
    }

    #[inline]
    pub const fn read_ops(&self) -> usize {
        self.read_ops
    }

    #[inline]
    pub const fn write_ops(&self) -> usize {
        self.write_ops
    }

    #[inline]
    pub const fn read_bytes(&self) -> u64 {
        self.read_bytes
    }

    #[inline]
    pub const fn write_bytes(&self) -> u64 {
        self.write_bytes
    }

    #[inline]
    pub const fn tripped_reason(&self) -> Option<&'static str> {
        self.tripped_reason
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_cycle_guard_breaks_read_write_amp_and_zero_progress_loops() {
        let mut g = IoCycleGuard::new(IoCycleBudget {
            max_read_ops: 2,
            max_write_ops: 2,
            max_read_bytes: 1_024,
            max_write_bytes: 100_000,
            max_zero_progress_steps: 2,
            max_write_amplification: 4.0,
        });
        assert!(g.try_record_read(256).is_ok());
        assert!(g.try_record_read(256).is_ok());
        assert_eq!(g.try_record_read(1), Err("max_read_ops_exceeded"));
        assert_eq!(g.tripped_reason(), Some("max_read_ops_exceeded"));

        let mut amp = IoCycleGuard::new(IoCycleBudget {
            max_write_amplification: 2.0,
            ..IoCycleBudget::default()
        });
        assert_eq!(
            amp.try_record_write(20_000, 5_000),
            Err("write_amplification_exceeded")
        );

        let mut zp = IoCycleGuard::new(IoCycleBudget {
            max_zero_progress_steps: 2,
            ..IoCycleBudget::default()
        });
        assert!(zp.try_record_progress(false).is_ok());
        assert_eq!(zp.try_record_progress(false), Err("zero_progress_loop"));
    }
}
