// [LAYER: DOMAIN]
//! Pure domain models for heterogeneous worker-pool discovery, adaptive concurrency snapshots,
//! and comparative work-pipeline telemetry (`<= 3` structs, 0% I/O).

use serde::{Deserialize, Serialize};

/// Heterogeneous worker resource classes coordinated by the GEN-3 Work DAG Coordinator (§I, §5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerPoolKind {
    LlmBot,
    LocalProcess,
    DeterministicTransform,
    ExternalApi,
    BrowserSession,
}

impl WorkerPoolKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LlmBot => "llm_bot",
            Self::LocalProcess => "local_process",
            Self::DeterministicTransform => "deterministic_transform",
            Self::ExternalApi => "external_api",
            Self::BrowserSession => "browser_session",
        }
    }

    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "llm_bot" | "llm" | "agent" | "bot" => Some(Self::LlmBot),
            "local_process" | "process" | "shell" | "runner" => Some(Self::LocalProcess),
            "deterministic_transform" | "transform" | "media" | "compute" => {
                Some(Self::DeterministicTransform)
            }
            "external_api" | "http" | "api" => Some(Self::ExternalApi),
            "browser_session" | "browser" | "cdp" => Some(Self::BrowserSession),
            _ => None,
        }
    }
}

/// Verified operational status of a discovered worker pool (§3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerPoolAvailability {
    VerifiedOperational,
    Degraded,
    Unavailable,
}

/// Verified capability and capacity descriptor for one authorized worker pool (§3.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerPoolDescriptor {
    pub worker_id: String,
    pub kind: WorkerPoolKind,
    pub availability: WorkerPoolAvailability,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    pub max_concurrency: usize,
    pub observed_p95_latency_ms: u64,
    pub failure_rate_pct: u8,
    pub throttle_events: u64,
}

/// Live snapshot of the AIMD Adaptive Concurrency Governor for one resource pool (§5.2, §5.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdaptiveConcurrencySnapshot {
    pub pool_name: String,
    pub current_limit: usize,
    pub min_limit: usize,
    pub max_limit: usize,
    pub in_flight: usize,
    pub queue_wait_p95_ms: u64,
    pub integration_backlog: usize,
    pub verification_backlog: usize,
    pub failure_rate_pct: u8,
    pub recent_throttle_events: u32,
    pub equilibrium_state: String,
    pub last_adjustment_reason: String,
    pub adjustments_total: u64,
}

/// Reproducible end-to-end pipeline metrics for telemetry and comparative benchmarking (§XI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkPipelineMetrics {
    pub batch_id: String,
    pub strategy_label: String,
    pub wall_clock_ms: u64,
    pub aggregate_run_ms: u64,
    pub throughput_items_per_sec: f64,
    pub avg_queue_latency_ms: f64,
    pub avg_integration_latency_ms: f64,
    pub avg_verification_latency_ms: f64,
    pub peak_concurrency: usize,
    pub final_concurrency_limit: usize,
    pub retries_total: u64,
    pub failures_total: u64,
    pub verified_total: u64,
    pub duplicate_work_prevented: u64,
    pub stale_commits_rejected: u64,
    pub uncertain_recoveries_total: u64,
    pub recovery_time_ms: u64,
}
