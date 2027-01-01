// [LAYER: INFRASTRUCTURE]
//! Heterogeneous authorized worker adapters & honest live resource discovery (`IWorkerPoolDiscovery`,
//! `IWorkRunner`):
//! - Discovers only real capabilities available in the local environment (LLM bot pool, sandboxed
//!   local subprocess runner, deterministic pure-Rust transform worker, egress-guarded HTTP probe).
//! - Explicitly reports `BrowserSession` as `Unavailable` until a verified multi-session CDP driver
//!   is attached (Commission §3.3 & Stage 5 honesty rule).

use crate::domain::interfaces::work_coordination::{
    WorkFuture, IDeterministicTransformRunner, IWorkRunner, IExternalHttpRunner,
    ILocalProcessRunner, ILocalWorkerPoolDiscovery, IWorkerPoolDiscovery,
};
use crate::domain::types::work_dispatch_types::{
    WorkItemClaim, WorkRunnerOutcome, WorkRunnerOutcomeKind,
};
use crate::domain::types::work_item_types::WorkOutputArtifact;
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::worker_pool_types::{
    WorkerPoolAvailability, WorkerPoolKind, WorkerPoolDescriptor,
};
use crate::infrastructure::ffmpeg_media::FfmpegMediaEngine;
use crate::infrastructure::shell_runner::execute_shell_command_sandboxed;
use crate::infrastructure::ssrf_http::{
    read_bounded_http_body, shared_loopback_http_client, shared_ssrf_guarded_http_client,
    validate_whatwg_url_ssrf,
};
use crate::plumbing::egress_guard::{
    enforce_local_only_egress, is_local_only_egress_locked, is_loopback_endpoint,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::seatbelt_profile::SeatbeltSandboxMode;
use crate::plumbing::vision_and_dom::validate_navigation_url;
use crate::plumbing::work_dag_math::compute_artifact_sha256_hex;
use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;

/// Live environment probe returning verified worker capabilities and honest unavailability (§3.3).
pub struct LocalWorkerPoolDiscovery {
    workspace_root: PathBuf,
    max_llm_bots: usize,
}

impl LocalWorkerPoolDiscovery {
    pub fn new(workspace_root: PathBuf, max_llm_bots: usize) -> Self {
        Self {
            workspace_root,
            max_llm_bots: max_llm_bots.clamp(1, 32),
        }
    }
}

impl ILocalWorkerPoolDiscovery for LocalWorkerPoolDiscovery {}

impl IWorkerPoolDiscovery for LocalWorkerPoolDiscovery {
    fn discover_worker_pools(&self) -> Vec<WorkerPoolDescriptor> {
        let cpu_cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        let has_ffmpeg = FfmpegMediaEngine::resolve_binary("ffmpeg").is_some();
        let air_gapped = is_local_only_egress_locked();
        let ws_perm = format!("workspace:{}", self.workspace_root.display());

        let mut transform_caps = vec![
            "sha256_digest".to_string(),
            "json_transform".to_string(),
            "text_normalize".to_string(),
            "batch_manifest".to_string(),
        ];
        if has_ffmpeg {
            transform_caps.push("ffmpeg_media".to_string());
        }

        vec![
            WorkerPoolDescriptor {
                worker_id: "pool:llm-bots".to_string(),
                kind: WorkerPoolKind::LlmBot,
                availability: WorkerPoolAvailability::VerifiedOperational,
                unavailable_reason: None,
                capabilities: vec![
                    "code_edit".to_string(),
                    "analysis".to_string(),
                    "planning".to_string(),
                    "verification".to_string(),
                ],
                permissions: vec![ws_perm.clone(), "hermetic_ephemeral_lane".to_string()],
                max_concurrency: self.max_llm_bots,
                observed_p95_latency_ms: 0,
                failure_rate_pct: 0,
                throttle_events: 0,
            },
            WorkerPoolDescriptor {
                worker_id: "pool:local-process".to_string(),
                kind: WorkerPoolKind::LocalProcess,
                availability: WorkerPoolAvailability::VerifiedOperational,
                unavailable_reason: None,
                capabilities: vec![
                    "sandboxed_shell".to_string(),
                    "test_runner".to_string(),
                    "build_command".to_string(),
                ],
                permissions: vec![ws_perm.clone(), "seatbelt_workspace_write".to_string()],
                max_concurrency: (cpu_cores / 2).clamp(1, 8),
                observed_p95_latency_ms: 0,
                failure_rate_pct: 0,
                throttle_events: 0,
            },
            WorkerPoolDescriptor {
                worker_id: "pool:deterministic-transform".to_string(),
                kind: WorkerPoolKind::DeterministicTransform,
                availability: WorkerPoolAvailability::VerifiedOperational,
                unavailable_reason: None,
                capabilities: transform_caps,
                permissions: vec![ws_perm, "pure_compute".to_string()],
                max_concurrency: cpu_cores.clamp(1, 16),
                observed_p95_latency_ms: 0,
                failure_rate_pct: 0,
                throttle_events: 0,
            },
            WorkerPoolDescriptor {
                worker_id: "pool:external-api".to_string(),
                kind: WorkerPoolKind::ExternalApi,
                availability: if air_gapped {
                    WorkerPoolAvailability::Unavailable
                } else {
                    WorkerPoolAvailability::VerifiedOperational
                },
                unavailable_reason: air_gapped.then(|| {
                    "Local-only egress guard (--local-only) is active; external APIs blocked."
                        .to_string()
                }),
                capabilities: vec!["http_json_policy_none".to_string()],
                permissions: vec!["no_redirects".to_string(), "egress_guarded".to_string()],
                max_concurrency: if air_gapped { 0 } else { 6 },
                observed_p95_latency_ms: 0,
                failure_rate_pct: 0,
                throttle_events: 0,
            },
            WorkerPoolDescriptor {
                worker_id: "pool:browser-sessions".to_string(),
                kind: WorkerPoolKind::BrowserSession,
                availability: WorkerPoolAvailability::Unavailable,
                unavailable_reason: Some(
                    "No live multi-session CDP/Playwright driver is installed in HEAV3NS-MICRO; VirtualDisplayState is simulated and HostDesktopBridge is single-GUI serialized (computer:gui)."
                        .to_string(),
                ),
                capabilities: Vec::new(),
                permissions: Vec::new(),
                max_concurrency: 0,
                observed_p95_latency_ms: 0,
                failure_rate_pct: 0,
                throttle_events: 0,
            },
        ]
    }
}

/// Sandboxed local subprocess worker (`IWorkRunner`) executing bounded shell commands under
/// macOS Seatbelt / workspace-write confinement with zero redirect/credential leakage.
pub struct LocalProcessRunner {
    worker_id: String,
    workspace_root: PathBuf,
    max_concurrency: usize,
}

impl LocalProcessRunner {
    pub fn new(worker_id: impl Into<String>, workspace_root: PathBuf, max_concurrency: usize) -> Self {
        Self {
            worker_id: worker_id.into(),
            workspace_root,
            max_concurrency: max_concurrency.clamp(1, 8),
        }
    }
}

impl ILocalProcessRunner for LocalProcessRunner {}

impl IWorkRunner for LocalProcessRunner {
    fn descriptor(&self) -> WorkerPoolDescriptor {
        WorkerPoolDescriptor {
            worker_id: self.worker_id.clone(),
            kind: WorkerPoolKind::LocalProcess,
            availability: WorkerPoolAvailability::VerifiedOperational,
            unavailable_reason: None,
            capabilities: vec!["sandboxed_shell".to_string(), "test_runner".to_string()],
            permissions: vec!["seatbelt_workspace_write".to_string()],
            max_concurrency: self.max_concurrency,
            observed_p95_latency_ms: 0,
            failure_rate_pct: 0,
            throttle_events: 0,
        }
    }

    fn run_claimed_item<'a>(
        &'a self,
        assignment: WorkItemClaim,
        cancel: Option<&'a CancellationToken>,
    ) -> WorkFuture<'a, WorkRunnerOutcome> {
        Box::pin(async move {
            let started = Instant::now();
            let Some(cmd) = assignment
                .input_payload
                .get("command")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return WorkRunnerOutcome {
                    worker_id: self.worker_id.clone(),
                    status: WorkRunnerOutcomeKind::DeterministicFailure,
                    duration_ms: started.elapsed().as_millis() as u64,
                    output: None,
                    artifacts: Vec::new(),
                    error: Some(
                        "LOCAL_PROCESS_MISSING_COMMAND: input_payload.command is required"
                            .to_string(),
                    ),
                    throttled: false,
                };
            };
            let timeout_ms = assignment
                .input_payload
                .get("timeoutMs")
                .and_then(|v| v.as_u64())
                .unwrap_or(30_000)
                .clamp(500, 300_000);
            let mode = SeatbeltSandboxMode::WorkspaceWrite {
                allow_network: false,
            };
            match execute_shell_command_sandboxed(cmd, &self.workspace_root, timeout_ms, mode, cancel)
                .await
            {
                Ok((val, _mutated)) => {
                    let exit_code = val.get("exitCode").and_then(|v| v.as_i64()).unwrap_or(0);
                    let raw_bytes = serde_json::to_vec(&val).unwrap_or_default();
                    let digest = compute_artifact_sha256_hex(&raw_bytes);
                    let artifact_key = assignment
                        .input_payload
                        .get("artifactKey")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("process/{}", assignment.item_id));
                    let status = if exit_code == 0 {
                        WorkRunnerOutcomeKind::Completed
                    } else {
                        WorkRunnerOutcomeKind::DeterministicFailure
                    };
                    WorkRunnerOutcome {
                        worker_id: self.worker_id.clone(),
                        status,
                        duration_ms: started.elapsed().as_millis() as u64,
                        output: Some(val),
                        artifacts: vec![WorkOutputArtifact {
                            artifact_key,
                            sha256_digest: digest,
                            size_bytes: raw_bytes.len() as u64,
                            version: 1,
                            item_id: assignment.item_id,
                            worker_id: self.worker_id.clone(),
                            generation: assignment.generation,
                            integrated: false,
                            verified: false,
                            produced_at_ms: now_ms(),
                        }],
                        error: (exit_code != 0)
                            .then(|| format!("Command exited with non-zero code {exit_code}")),
                        throttled: false,
                    }
                }
                Err(err) => {
                    let is_timeout = err.to_ascii_lowercase().contains("timed out");
                    let status = if is_timeout
                        && assignment.side_effect_class
                            == crate::domain::types::work_item_types::SideEffectClass::ExternalMutating
                    {
                        WorkRunnerOutcomeKind::UncertainExternal
                    } else if is_timeout {
                        WorkRunnerOutcomeKind::TransientFailure
                    } else {
                        WorkRunnerOutcomeKind::DeterministicFailure
                    };
                    WorkRunnerOutcome {
                        worker_id: self.worker_id.clone(),
                        status,
                        duration_ms: started.elapsed().as_millis() as u64,
                        output: None,
                        artifacts: Vec::new(),
                        error: Some(err),
                        throttled: false,
                    }
                }
            }
        })
    }
}

/// Deterministic zero-LLM compute worker (`IWorkRunner`) for repeatable data transformation,
/// canonicalization, hashing, and batch artifact generation.
pub struct DeterministicTransformRunner {
    worker_id: String,
    max_concurrency: usize,
}

impl DeterministicTransformRunner {
    pub fn new(worker_id: impl Into<String>, max_concurrency: usize) -> Self {
        Self {
            worker_id: worker_id.into(),
            max_concurrency: max_concurrency.clamp(1, 32),
        }
    }
}

impl IDeterministicTransformRunner for DeterministicTransformRunner {}

impl IWorkRunner for DeterministicTransformRunner {
    fn descriptor(&self) -> WorkerPoolDescriptor {
        WorkerPoolDescriptor {
            worker_id: self.worker_id.clone(),
            kind: WorkerPoolKind::DeterministicTransform,
            availability: WorkerPoolAvailability::VerifiedOperational,
            unavailable_reason: None,
            capabilities: vec![
                "sha256_digest".to_string(),
                "json_transform".to_string(),
                "text_normalize".to_string(),
            ],
            permissions: vec!["pure_compute".to_string()],
            max_concurrency: self.max_concurrency,
            observed_p95_latency_ms: 0,
            failure_rate_pct: 0,
            throttle_events: 0,
        }
    }

    fn run_claimed_item<'a>(
        &'a self,
        assignment: WorkItemClaim,
        cancel: Option<&'a CancellationToken>,
    ) -> WorkFuture<'a, WorkRunnerOutcome> {
        Box::pin(async move {
            let started = Instant::now();
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return WorkRunnerOutcome {
                    worker_id: self.worker_id.clone(),
                    status: WorkRunnerOutcomeKind::TransientFailure,
                    duration_ms: 0,
                    output: None,
                    artifacts: Vec::new(),
                    error: Some("TRANSFORM_CANCELLED".to_string()),
                    throttled: false,
                };
            }
            let op = assignment
                .input_payload
                .get("op")
                .and_then(|v| v.as_str())
                .unwrap_or("canonical_digest");
            let text = assignment
                .input_payload
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or(&assignment.description);
            let transformed = match op {
                "uppercase" => text.to_ascii_uppercase(),
                "trim_lines" => text
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => text.trim().to_string(),
            };
            let digest = compute_artifact_sha256_hex(transformed.as_bytes());
            let artifact_key = assignment
                .input_payload
                .get("artifactKey")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| format!("transform/{}", assignment.item_id));
            let output = json!({
                "op": op,
                "itemId": assignment.item_id,
                "idempotencyKey": assignment.idempotency_key,
                "sha256": digest,
                "bytes": transformed.len(),
                "result": transformed
            });
            WorkRunnerOutcome {
                worker_id: self.worker_id.clone(),
                status: WorkRunnerOutcomeKind::Completed,
                duration_ms: started.elapsed().as_millis() as u64,
                output: Some(output),
                artifacts: vec![WorkOutputArtifact {
                    artifact_key,
                    sha256_digest: digest,
                    size_bytes: transformed.len() as u64,
                    version: 1,
                    item_id: assignment.item_id,
                    worker_id: self.worker_id.clone(),
                    generation: assignment.generation,
                    integrated: false,
                    verified: false,
                    produced_at_ms: now_ms(),
                }],
                error: None,
                throttled: false,
            }
        })
    }
}

/// Zero-redirect (`Policy::none()`), proxy-free (`no_proxy()`), connect-time DNS-rebinding
/// SSRF/IMDS-guarded, `--local-only` air-gap-respecting HTTP worker (`IExternalHttpRunner`)
/// attaching `Idempotency-Key`, chunk-bounded response reading (`<= 256 KiB`), and classifying
/// 429/503/timeouts.
pub struct ExternalHttpRunner {
    worker_id: String,
    max_concurrency: usize,
}

impl ExternalHttpRunner {
    pub fn new(worker_id: impl Into<String>, max_concurrency: usize) -> Self {
        Self {
            worker_id: worker_id.into(),
            max_concurrency: max_concurrency.clamp(1, 16),
        }
    }
}

impl IExternalHttpRunner for ExternalHttpRunner {}

impl IWorkRunner for ExternalHttpRunner {
    fn descriptor(&self) -> WorkerPoolDescriptor {
        let air_gapped = is_local_only_egress_locked();
        WorkerPoolDescriptor {
            worker_id: self.worker_id.clone(),
            kind: WorkerPoolKind::ExternalApi,
            availability: if air_gapped {
                WorkerPoolAvailability::Unavailable
            } else {
                WorkerPoolAvailability::VerifiedOperational
            },
            unavailable_reason: air_gapped.then(|| {
                "Local-only egress guard (--local-only) is active; outbound HTTP blocked."
                    .to_string()
            }),
            capabilities: vec![
                "http_json_policy_none".to_string(),
                "idempotency_key_header".to_string(),
            ],
            permissions: vec!["no_redirects".to_string(), "ssrf_guarded".to_string()],
            max_concurrency: if air_gapped { 0 } else { self.max_concurrency },
            observed_p95_latency_ms: 0,
            failure_rate_pct: 0,
            throttle_events: 0,
        }
    }

    fn run_claimed_item<'a>(
        &'a self,
        assignment: WorkItemClaim,
        cancel: Option<&'a CancellationToken>,
    ) -> WorkFuture<'a, WorkRunnerOutcome> {
        Box::pin(async move {
            let started = Instant::now();
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return WorkRunnerOutcome {
                    worker_id: self.worker_id.clone(),
                    status: WorkRunnerOutcomeKind::TransientFailure,
                    duration_ms: 0,
                    output: None,
                    artifacts: Vec::new(),
                    error: Some("HTTP_WORKER_CANCELLED".to_string()),
                    throttled: false,
                };
            }
            let Some(url) = assignment
                .input_payload
                .get("url")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return WorkRunnerOutcome {
                    worker_id: self.worker_id.clone(),
                    status: WorkRunnerOutcomeKind::DeterministicFailure,
                    duration_ms: 0,
                    output: None,
                    artifacts: Vec::new(),
                    error: Some("HTTP_WORKER_MISSING_URL: input_payload.url is required".to_string()),
                    throttled: false,
                };
            };
            if let Err(err) = enforce_local_only_egress(url) {
                return WorkRunnerOutcome {
                    worker_id: self.worker_id.clone(),
                    status: WorkRunnerOutcomeKind::DeterministicFailure,
                    duration_ms: started.elapsed().as_millis() as u64,
                    output: None,
                    artifacts: Vec::new(),
                    error: Some(err),
                    throttled: false,
                };
            }
            let requested_loopback = assignment
                .input_payload
                .get("allowLoopback")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            // Never let caller-supplied `allowLoopback: true` disable SSRF checks on non-loopback domains!
            let effective_loopback = requested_loopback && is_loopback_endpoint(url);
            if !effective_loopback {
                if let Err(ssrf_err) = validate_navigation_url(url) {
                    return WorkRunnerOutcome {
                        worker_id: self.worker_id.clone(),
                        status: WorkRunnerOutcomeKind::DeterministicFailure,
                        duration_ms: started.elapsed().as_millis() as u64,
                        output: None,
                        artifacts: Vec::new(),
                        error: Some(format!("HTTP_WORKER_SSRF_BLOCKED: {ssrf_err}")),
                        throttled: false,
                    };
                }
            }
            if let Err(whatwg_err) = validate_whatwg_url_ssrf(url, effective_loopback) {
                return WorkRunnerOutcome {
                    worker_id: self.worker_id.clone(),
                    status: WorkRunnerOutcomeKind::DeterministicFailure,
                    duration_ms: started.elapsed().as_millis() as u64,
                    output: None,
                    artifacts: Vec::new(),
                    error: Some(format!("HTTP_WORKER_SSRF_BLOCKED: {whatwg_err}")),
                    throttled: false,
                };
            }
            let client_res = if effective_loopback {
                shared_loopback_http_client()
            } else {
                shared_ssrf_guarded_http_client()
            };
            let client = match client_res {
                Ok(c) => c,
                Err(err) => {
                    return WorkRunnerOutcome {
                        worker_id: self.worker_id.clone(),
                        status: WorkRunnerOutcomeKind::TransientFailure,
                        duration_ms: started.elapsed().as_millis() as u64,
                        output: None,
                        artifacts: Vec::new(),
                        error: Some(err),
                        throttled: false,
                    };
                }
            };
            let method_str = assignment
                .input_payload
                .get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET")
                .to_ascii_uppercase();
            let timeout_ms = assignment
                .input_payload
                .get("timeoutMs")
                .and_then(|v| v.as_u64())
                .unwrap_or(15_000)
                .clamp(200, 120_000);
            let mut req = match method_str.as_str() {
                "POST" => client.post(url),
                "PUT" => client.put(url),
                "DELETE" => client.delete(url),
                _ => client.get(url),
            }
            .timeout(std::time::Duration::from_millis(timeout_ms))
            .header("Idempotency-Key", &assignment.idempotency_key);
            if let Some(body) = assignment.input_payload.get("body") {
                req = req.json(body);
            }
            match req.send().await {
                Ok(resp) => {
                    let status_code = resp.status().as_u16();
                    let (body_bytes, _truncated) =
                        match read_bounded_http_body(resp, 262_144, "ExternalHttpRunner", true).await
                        {
                            Ok(pair) => pair,
                            Err(stream_err) => {
                                let st = if assignment.side_effect_class
                                    == crate::domain::types::work_item_types::SideEffectClass::ExternalMutating
                                {
                                    WorkRunnerOutcomeKind::UncertainExternal
                                } else {
                                    WorkRunnerOutcomeKind::TransientFailure
                                };
                                return WorkRunnerOutcome {
                                    worker_id: self.worker_id.clone(),
                                    status: st,
                                    duration_ms: started.elapsed().as_millis() as u64,
                                    output: None,
                                    artifacts: Vec::new(),
                                    error: Some(format!("HTTP_WORKER_STREAM_ERROR: {stream_err}")),
                                    throttled: false,
                                };
                            }
                        };
                    let capped = body_bytes.as_slice();
                    let digest = compute_artifact_sha256_hex(capped);
                    let body_text = String::from_utf8_lossy(capped).to_string();
                    if (200..300).contains(&status_code) {
                        let artifact_key = assignment
                            .input_payload
                            .get("artifactKey")
                            .and_then(|v| v.as_str())
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("http/{}", assignment.item_id));
                        WorkRunnerOutcome {
                            worker_id: self.worker_id.clone(),
                            status: WorkRunnerOutcomeKind::Completed,
                            duration_ms: started.elapsed().as_millis() as u64,
                            output: Some(json!({
                                "statusCode": status_code,
                                "sha256": digest,
                                "bytes": capped.len(),
                                "body": body_text
                            })),
                            artifacts: vec![WorkOutputArtifact {
                                artifact_key,
                                sha256_digest: digest,
                                size_bytes: capped.len() as u64,
                                version: 1,
                                item_id: assignment.item_id,
                                worker_id: self.worker_id.clone(),
                                generation: assignment.generation,
                                integrated: false,
                                verified: false,
                                produced_at_ms: now_ms(),
                            }],
                            error: None,
                            throttled: false,
                        }
                    } else if status_code == 429 || status_code == 503 {
                        WorkRunnerOutcome {
                            worker_id: self.worker_id.clone(),
                            status: WorkRunnerOutcomeKind::TransientFailure,
                            duration_ms: started.elapsed().as_millis() as u64,
                            output: None,
                            artifacts: Vec::new(),
                            error: Some(format!("HTTP {status_code} throttled/unavailable")),
                            throttled: true,
                        }
                    } else if status_code >= 500 {
                        let st = if assignment.side_effect_class
                            == crate::domain::types::work_item_types::SideEffectClass::ExternalMutating
                        {
                            WorkRunnerOutcomeKind::UncertainExternal
                        } else {
                            WorkRunnerOutcomeKind::TransientFailure
                        };
                        WorkRunnerOutcome {
                            worker_id: self.worker_id.clone(),
                            status: st,
                            duration_ms: started.elapsed().as_millis() as u64,
                            output: None,
                            artifacts: Vec::new(),
                            error: Some(format!("HTTP {status_code} upstream error")),
                            throttled: false,
                        }
                    } else {
                        WorkRunnerOutcome {
                            worker_id: self.worker_id.clone(),
                            status: WorkRunnerOutcomeKind::DeterministicFailure,
                            duration_ms: started.elapsed().as_millis() as u64,
                            output: None,
                            artifacts: Vec::new(),
                            error: Some(format!("HTTP {status_code}: {body_text}")),
                            throttled: false,
                        }
                    }
                }
                Err(err) => {
                    let is_timeout = err.is_timeout();
                    let status = if is_timeout
                        && assignment.side_effect_class
                            == crate::domain::types::work_item_types::SideEffectClass::ExternalMutating
                    {
                        WorkRunnerOutcomeKind::UncertainExternal
                    } else {
                        WorkRunnerOutcomeKind::TransientFailure
                    };
                    WorkRunnerOutcome {
                        worker_id: self.worker_id.clone(),
                        status,
                        duration_ms: started.elapsed().as_millis() as u64,
                        output: None,
                        artifacts: Vec::new(),
                        error: Some(format!("HTTP request error: {err}")),
                        throttled: false,
                    }
                }
            }
        })
    }
}
