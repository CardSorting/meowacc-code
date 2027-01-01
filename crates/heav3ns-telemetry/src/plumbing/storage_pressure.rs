// [LAYER: PLUMBING]
//! Adaptive storage saturation & compute/memory pressure governor (0% I/O).
//! Evaluates live queue fill ratio, disk quota fill ratio, p95 flush latency, and circuit state
//! to classify operating pressure (`Nominal` -> `Elevated` -> `Constrained` -> `Critical`) and
//! trigger proactive low-priority shedding & background sweep escalation before slowdowns occur.

/// Operating pressure tier computed by [`evaluate_storage_pressure`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StoragePressureLevel {
    Nominal,
    Elevated,
    Constrained,
    Critical,
}

impl StoragePressureLevel {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::Nominal => "nominal",
            Self::Elevated => "elevated",
            Self::Constrained => "constrained",
            Self::Critical => "critical",
        }
    }
}

/// Inputs sampled from live storage instrumentation to derive adaptive pressure controls.
#[derive(Debug, Clone, Copy, Default)]
pub struct StoragePressureInputs {
    pub pending_ratio: f64,
    pub disk_quota_ratio: f64,
    pub p95_flush_us: u64,
    pub target_p95_flush_us: u64,
    pub circuit_open: bool,
}

/// Deterministic pressure classifier protecting compute- and memory-constrained environments.
pub fn evaluate_storage_pressure(inputs: StoragePressureInputs) -> StoragePressureLevel {
    if inputs.circuit_open || inputs.pending_ratio >= 0.95 || inputs.disk_quota_ratio >= 0.96 {
        return StoragePressureLevel::Critical;
    }
    let target = inputs.target_p95_flush_us.max(5_000);
    if inputs.pending_ratio >= 0.80
        || inputs.disk_quota_ratio >= 0.88
        || inputs.p95_flush_us >= target.saturating_mul(4)
    {
        return StoragePressureLevel::Constrained;
    }
    if inputs.pending_ratio >= 0.60
        || inputs.disk_quota_ratio >= 0.75
        || inputs.p95_flush_us >= target.saturating_mul(2)
    {
        return StoragePressureLevel::Elevated;
    }
    StoragePressureLevel::Nominal
}

/// Returns `true` if a record with `high_priority` should be admitted under `level`.
/// Under `Constrained` pressure, low-priority redundant Tier-1 frames shed cleanly so verified
/// `>= E2` RLM/DPO/SFT episodes keep flowing without stalls; under `Critical`, all non-essential
/// writes shed fail-closed until pressure subsides.
pub fn should_admit_under_pressure(level: StoragePressureLevel, high_priority: bool) -> bool {
    match level {
        StoragePressureLevel::Nominal | StoragePressureLevel::Elevated => true,
        StoragePressureLevel::Constrained => high_priority,
        StoragePressureLevel::Critical => false,
    }
}
