// [LAYER: CORE]
//! Native Rust BroccoliQueue throughput, latency, & correctness benchmark (`heav3ns-over queue-bench`).
//! Reports explicit `durabilityMode` (`in-memory` vs `disk-wal-fsync`) so comparisons never conflate
//! memory-only scheduling with disk-durable `fsync` persistence (`P-06` Benchmark Integrity Parity).

use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::IJobQueue;
use crate::domain::types::queue_ops_types::QueueAddItem;
use crate::domain::types::queue_types::QueueJobOptions;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueBenchmarkReport {
    pub durability_mode: String,
    pub total_jobs: usize,
    pub bulk_batch_size: usize,
    pub claim_batch_size: usize,
    pub payload_bytes: usize,
    pub enqueue_elapsed_ms: f64,
    pub enqueue_jobs_per_sec: f64,
    pub drain_elapsed_ms: f64,
    pub completion_jobs_per_sec: f64,
    pub end_to_end_elapsed_ms: f64,
    pub end_to_end_jobs_per_sec: f64,
    pub p50_batch_us: u64,
    pub p95_batch_us: u64,
    pub p99_batch_us: u64,
    pub completed_verified: usize,
    pub heap_compactions: u64,
    pub priority_order_verified: bool,
    pub fencing_rejection_verified: bool,
}

fn percentile(sorted: &[u64], pct: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = (((sorted.len() - 1) as f64) * pct).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

/// Runs a full end-to-end BroccoliQueue benchmark against any `IJobQueue` implementation.
pub fn run_broccoli_queue_benchmark(
    queue: &dyn IJobQueue,
    total_jobs: usize,
    bulk_batch_size: usize,
    claim_batch_size: usize,
    payload_bytes: usize,
) -> Result<QueueBenchmarkReport, String> {
    run_broccoli_queue_benchmark_with_mode(
        queue,
        "unspecified",
        total_jobs,
        bulk_batch_size,
        claim_batch_size,
        payload_bytes,
    )
}

pub fn run_broccoli_queue_benchmark_with_mode(
    queue: &dyn IJobQueue,
    durability_mode: &str,
    total_jobs: usize,
    bulk_batch_size: usize,
    claim_batch_size: usize,
    payload_bytes: usize,
) -> Result<QueueBenchmarkReport, String> {
    let total = total_jobs.clamp(100, 100_000);
    let bulk_sz = bulk_batch_size.clamp(1, 1_000);
    let claim_sz = claim_batch_size.clamp(1, 500);
    let payload_str = "x".repeat(payload_bytes.clamp(16, 4096));
    let qname = "bench_throughput";

    // 1. Verify priority + FIFO tie-breaking and cryptographic fencing token rejection upfront.
    let p_q = "bench_invariants";
    let low = queue.add(
        p_q,
        json!({"k": "low"}),
        QueueJobOptions {
            priority: 1,
            ..Default::default()
        },
    )?;
    let high_a = queue.add(
        p_q,
        json!({"k": "high_a"}),
        QueueJobOptions {
            priority: 10,
            ..Default::default()
        },
    )?;
    let high_b = queue.add(
        p_q,
        json!({"k": "high_b"}),
        QueueJobOptions {
            priority: 10,
            ..Default::default()
        },
    )?;
    let inv_claimed = queue.claim_ready(p_q, "bench-verifier", 3, 10_000)?;
    let priority_order_verified = inv_claimed.len() == 3
        && inv_claimed[0].job.id == high_a.id
        && inv_claimed[1].job.id == high_b.id
        && inv_claimed[2].job.id == low.id;
    let forged_rejected = !queue.complete_claim(&inv_claimed[0].job.id, "forged-token", None)?;
    let mut all_settled = forged_rejected;
    for c in &inv_claimed {
        all_settled &= queue.complete_claim(&c.job.id, &c.token, Some(json!({"ok": true})))?;
    }

    // 2. Enqueue `total` jobs in `bulk_sz` producer batches.
    let e2e_start = Instant::now();
    let enq_start = Instant::now();
    let mut remaining = total;
    let mut idx = 0usize;
    while remaining > 0 {
        let take = remaining.min(bulk_sz);
        let mut batch = Vec::with_capacity(take);
        for _ in 0..take {
            batch.push(QueueAddItem {
                queue_name: qname.to_string(),
                data: json!({ "i": idx, "blob": &payload_str }),
                options: QueueJobOptions {
                    priority: (idx % 5) as i32,
                    ..Default::default()
                },
            });
            idx += 1;
        }
        queue.add_bulk(batch)?;
        remaining -= take;
    }
    let enq_elapsed = enq_start.elapsed();

    // 3. Claim & settle all jobs via pipelined `complete_batch` (BroccoliQ-main 10x settlement pattern).
    let drain_start = Instant::now();
    let mut batch_latencies_us: Vec<u64> = Vec::with_capacity((total / claim_sz) + 8);
    let mut completed = 0usize;
    while completed < total {
        let step_start = Instant::now();
        let claimed = queue.claim_ready(qname, "bench-worker-1", claim_sz, 30_000)?;
        if claimed.is_empty() {
            break;
        }
        let batch_items: Vec<(String, String, Option<serde_json::Value>)> = claimed
            .into_iter()
            .map(|c| (c.job.id, c.token, Some(json!({"done": true}))))
            .collect();
        completed += queue.complete_batch(&batch_items)?;
        batch_latencies_us.push(step_start.elapsed().as_micros() as u64);
    }
    let _ = queue.flush();
    let drain_elapsed = drain_start.elapsed();
    let e2e_elapsed = e2e_start.elapsed();

    batch_latencies_us.sort_unstable();
    let ov = queue.overview();
    let enq_s = enq_elapsed.as_secs_f64().max(1e-9);
    let drain_s = drain_elapsed.as_secs_f64().max(1e-9);
    let e2e_s = e2e_elapsed.as_secs_f64().max(1e-9);

    Ok(QueueBenchmarkReport {
        durability_mode: durability_mode.to_string(),
        total_jobs: total,
        bulk_batch_size: bulk_sz,
        claim_batch_size: claim_sz,
        payload_bytes,
        enqueue_elapsed_ms: (enq_s * 1000.0 * 100.0).round() / 100.0,
        enqueue_jobs_per_sec: ((total as f64) / enq_s).round(),
        drain_elapsed_ms: (drain_s * 1000.0 * 100.0).round() / 100.0,
        completion_jobs_per_sec: ((completed as f64) / drain_s).round(),
        end_to_end_elapsed_ms: (e2e_s * 1000.0 * 100.0).round() / 100.0,
        end_to_end_jobs_per_sec: ((completed as f64) / e2e_s).round(),
        p50_batch_us: percentile(&batch_latencies_us, 0.50),
        p95_batch_us: percentile(&batch_latencies_us, 0.95),
        p99_batch_us: percentile(&batch_latencies_us, 0.99),
        completed_verified: completed,
        heap_compactions: ov.heap_compactions,
        priority_order_verified,
        fencing_rejection_verified: all_settled,
    })
}

/// Runs the default 10,000-job in-memory BroccoliQueue microbenchmark via `ICoreRuntime`.
pub fn run_default_queue_benchmark(total_jobs: usize) -> Result<QueueBenchmarkReport, String> {
    let q = core_runtime().create_in_memory_job_queue();
    run_broccoli_queue_benchmark_with_mode(q.as_ref(), "in-memory", total_jobs, 250, 64, 128)
}

/// Runs a contract-matched disk-backed `fsync` BroccoliQueue benchmark in an isolated temp workspace (`P-06`).
pub fn run_disk_durable_queue_benchmark(total_jobs: usize) -> Result<QueueBenchmarkReport, String> {
    let tmp = std::env::temp_dir().join(format!(
        "heav3ns_disk_queue_bench_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::create_dir_all(&tmp);
    let rt = core_runtime();
    let q = rt.open_job_queue(&tmp, None);
    let res = run_broccoli_queue_benchmark_with_mode(
        q.as_ref(),
        "disk-wal-fsync",
        total_jobs,
        100,
        32,
        128,
    );
    let _ = std::fs::remove_dir_all(&tmp);
    res
}
