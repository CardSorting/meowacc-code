// [LAYER: CORE]
//! First-class `WorkerPoolKind::LlmBot` adapter (`AgentBotRunner`) bridging `AgentEngine`'s
//! hermetic ephemeral job lanes (`fork_for_bot_job`) into the generalized `IWorkRunner` port,
//! plus the fluent `WorkBatchBuilder` ergonomic API.

use crate::core::engine::AgentEngine;
use crate::core::work_dag_coordinator::{
    WorkItemSpec, DEFAULT_ITEM_LEASE_TTL_MS, DEFAULT_ITEM_MAX_RUN_MS,
};
use crate::domain::interfaces::work_coordination::{WorkFuture, IWorkRunner};
use crate::domain::types::bot_types::BotProfile;
use crate::domain::types::work_dispatch_types::{
    WorkItemClaim, WorkRunnerOutcome, WorkRunnerOutcomeKind,
};
use crate::domain::types::work_item_types::{SideEffectClass, WorkOutputArtifact};
use crate::domain::types::runtime::{CancellationToken, EngineTickInput, EngineTickOutcome};
use crate::domain::types::worker_pool_types::{
    WorkerPoolAvailability, WorkerPoolKind, WorkerPoolDescriptor,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::work_dag_math::compute_artifact_sha256_hex;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// Concrete `IWorkRunner` wrapping `AgentEngine` so `WorkerPoolKind::LlmBot` assignments execute
/// inside hermetically isolated, uncached ephemeral job lanes with real SHA-256 provenance.
pub struct AgentBotRunner {
    worker_id: String,
    engine: Arc<AgentEngine>,
    max_concurrency: usize,
}

impl AgentBotRunner {
    pub fn new(engine: Arc<AgentEngine>, max_concurrency: usize) -> Self {
        Self {
            worker_id: "worker:llm-bot-pool".to_string(),
            engine,
            max_concurrency: max_concurrency.clamp(1, 16),
        }
    }

    fn resolve_bot(&self, assignment: &WorkItemClaim) -> BotProfile {
        let requested_bot = assignment
            .input_payload
            .get("botId")
            .and_then(Value::as_str)
            .unwrap_or("code-architect");
        self.engine
            .bot_roster()
            .get_bot(requested_bot)
            .unwrap_or_else(|| {
                let defaults = BotProfile::default_roster(now_ms());
                defaults
                    .into_iter()
                    .find(|b| b.id == requested_bot)
                    .unwrap_or_else(|| BotProfile::default_roster(now_ms()).remove(0))
            })
    }
}

impl IWorkRunner for AgentBotRunner {
    fn descriptor(&self) -> WorkerPoolDescriptor {
        WorkerPoolDescriptor {
            worker_id: self.worker_id.clone(),
            kind: WorkerPoolKind::LlmBot,
            availability: WorkerPoolAvailability::VerifiedOperational,
            unavailable_reason: None,
            capabilities: vec![
                "code_edit".to_string(),
                "analysis".to_string(),
                "planning".to_string(),
                "verification".to_string(),
            ],
            permissions: vec!["hermetic_ephemeral_lane".to_string()],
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
                    error: Some("LLM_BOT_CANCELLED_BEFORE_START".to_string()),
                    throttled: false,
                };
            }
            let bot = self.resolve_bot(&assignment);
            let ws = bot
                .workspace_path
                .as_deref()
                .filter(|p| !p.trim().is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| self.engine.workspace_root().to_path_buf());
            let isolated = self
                .engine
                .fork_for_bot_job(&bot, ws, &format!("{}:{}", assignment.batch_id, assignment.item_id));

            let prompt = assignment
                .input_payload
                .get("prompt")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    format!(
                        "[WORK ITEM {} (gen={})]\nTitle: {}\nObjective: {}\nAcceptance Criteria: {}",
                        assignment.item_id,
                        assignment.generation,
                        assignment.title,
                        assignment.description,
                        assignment.acceptance_criteria.join("; ")
                    )
                });

            let tick = isolated
                .tick(EngineTickInput {
                    prompt,
                    posture: Some(bot.default_posture),
                    cancel_token: cancel.cloned(),
                    ..Default::default()
                })
                .await;

            let elapsed = started.elapsed().as_millis() as u64;
            let low = tick.response.to_ascii_lowercase();
            let throttled = low.contains("429")
                || low.contains("rate limit")
                || low.contains("throttl")
                || low.contains("overloaded");

            match tick.outcome {
                EngineTickOutcome::Completed => {
                    let now = now_ms();
                    let mut artifacts = Vec::new();
                    if let Some(ref rc) = tick.receipt {
                        for fc in &rc.file_changes {
                            if fc.after_hash.len() == 64 {
                                artifacts.push(WorkOutputArtifact {
                                    artifact_key: format!("file:{}", fc.path),
                                    sha256_digest: fc.after_hash.clone(),
                                    size_bytes: (fc.lines_added + fc.lines_removed) as u64,
                                    version: 1,
                                    item_id: assignment.item_id.clone(),
                                    worker_id: format!("bot:{}", bot.id),
                                    generation: assignment.generation,
                                    integrated: false,
                                    verified: false,
                                    produced_at_ms: now,
                                });
                            }
                        }
                    }
                    let reply_digest = compute_artifact_sha256_hex(tick.response.as_bytes());
                    artifacts.push(WorkOutputArtifact {
                        artifact_key: format!("llm/{}", assignment.item_id),
                        sha256_digest: reply_digest,
                        size_bytes: tick.response.len() as u64,
                        version: 1,
                        item_id: assignment.item_id.clone(),
                        worker_id: format!("bot:{}", bot.id),
                        generation: assignment.generation,
                        integrated: false,
                        verified: false,
                        produced_at_ms: now,
                    });
                    WorkRunnerOutcome {
                        worker_id: format!("bot:{}", bot.id),
                        status: WorkRunnerOutcomeKind::Completed,
                        duration_ms: elapsed,
                        output: Some(json!({
                            "botId": bot.id,
                            "model": tick.active_model,
                            "response": tick.response,
                            "toolCalls": tick.tool_results.len(),
                        })),
                        artifacts,
                        error: None,
                        throttled: false,
                    }
                }
                EngineTickOutcome::Deferred | EngineTickOutcome::Cancelled => {
                    let status = if assignment.side_effect_class == SideEffectClass::ExternalMutating
                    {
                        WorkRunnerOutcomeKind::UncertainExternal
                    } else {
                        WorkRunnerOutcomeKind::TransientFailure
                    };
                    WorkRunnerOutcome {
                        worker_id: format!("bot:{}", bot.id),
                        status,
                        duration_ms: elapsed,
                        output: None,
                        artifacts: Vec::new(),
                        error: Some(format!("LLM turn {:?}: {}", tick.outcome, tick.response)),
                        throttled,
                    }
                }
                EngineTickOutcome::Failed => {
                    let is_transient = throttled || tick.safe_to_retry == Some(true);
                    let status = if is_transient {
                        WorkRunnerOutcomeKind::TransientFailure
                    } else {
                        WorkRunnerOutcomeKind::DeterministicFailure
                    };
                    WorkRunnerOutcome {
                        worker_id: format!("bot:{}", bot.id),
                        status,
                        duration_ms: elapsed,
                        output: None,
                        artifacts: Vec::new(),
                        error: Some(tick.response),
                        throttled,
                    }
                }
            }
        })
    }
}

/// Fluent, ergonomic DAG builder inspired by Temporal/Prefect for composing work batches cleanly.
pub struct WorkBatchBuilder {
    specs: Vec<WorkItemSpec>,
}

impl Default for WorkBatchBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkBatchBuilder {
    pub fn new() -> Self {
        Self { specs: Vec::new() }
    }

    pub fn add_item(&mut self, item_id: impl Into<String>, title: impl Into<String>) -> &mut WorkItemSpec {
        let id = item_id.into();
        let t = title.into();
        self.specs.push(WorkItemSpec {
            item_id: id,
            title: t.clone(),
            description: t,
            dependencies: Vec::new(),
            shared_resources: Vec::new(),
            required_worker_kind: WorkerPoolKind::DeterministicTransform.as_str().to_string(),
            side_effect_class: SideEffectClass::ReadOnly,
            idempotency_key: None,
            acceptance_criteria: Vec::new(),
            input_payload: json!({}),
            max_attempts: 3,
            priority: 0,
            lease_ttl_ms: Some(DEFAULT_ITEM_LEASE_TTL_MS),
            max_run_ms: Some(DEFAULT_ITEM_MAX_RUN_MS),
        });
        self.specs.last_mut().expect("just pushed")
    }

    pub fn build(self) -> Vec<WorkItemSpec> {
        self.specs
    }
}
