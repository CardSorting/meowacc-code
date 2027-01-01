// [LAYER: CORE]
use crate::core::tool_governor::{normalize_tracker_key, ToolExecutionCache};
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::meow_schedule::{
    is_provably_readonly_shell_command, ExecutionEffect, MeowBatchPlan,
};
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::runtime::{CancellationToken, ExecutionAuthorityLevel};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::text_tokens::canonical_tool_name;
use futures::stream::{FuturesUnordered, StreamExt};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Instant;

/// Optional callback invoked immediately as each tool step completes (out-of-order early results).
pub type StepCompleteCallback<'a> = &'a (dyn Fn(usize, usize, &ToolExecutionRecord) + Send + Sync);

/// Execution telemetry returned alongside MEOW DAG batch execution.
#[derive(Debug, Clone)]
pub struct MeowExecutionSummary {
    pub plan: MeowBatchPlan,
    pub halted_early: bool,
    pub intra_batch_coalesced: usize,
    pub max_concurrent_observed: usize,
    pub first_result_ms: Option<u64>,
    pub total_duration_ms: u64,
}

type MeowBatchFuture<'a> = Pin<
    Box<
        dyn Future<Output = (Vec<Option<ToolExecutionRecord>>, MeowExecutionSummary)> + Send + 'a,
    >,
>;
type MeowStepFuture<'a> = Pin<Box<dyn Future<Output = (usize, ToolExecutionRecord)> + Send + 'a>>;

impl ToolRegistry {
    /// Compiles a MEOW dependency-aware DAG for a batch of scheduled tool calls.
    pub fn build_meow_plan(&self, calls: &[ScheduledToolCall], cwd: &Path) -> MeowBatchPlan {
        let mut descriptors = Vec::with_capacity(calls.len());
        for call in calls {
            let canonical = canonical_tool_name(&call.name);
            let spec = self.get_spec(canonical);
            let is_mutating = spec.map(|s| s.is_mutating).unwrap_or(true);
            let resources = self.extract_target_resources(call, cwd);

            let (effect, resources) = if canonical == "run_command" {
                let cmd = call
                    .args
                    .get("command")
                    .or_else(|| call.args.get("CommandLine"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if is_provably_readonly_shell_command(cmd) {
                    // Empty resources ensures a read-only shell command runs concurrently with
                    // other ReadOnly tools while strictly serializing with ANY TargetedMutation
                    // (even if `cwd` is a subdirectory and the command references `../file`).
                    (ExecutionEffect::ReadOnly, Vec::new())
                } else {
                    (ExecutionEffect::GlobalBarrier, resources)
                }
            } else if canonical == "execute_tools" {
                self.classify_execute_tools_effect(call, cwd)
            } else if canonical == "bot_coordinate" {
                classify_bot_coordinate_meow_effect(call, cwd)
            } else if canonical == "queue_control" {
                classify_queue_control_meow_effect(call)
            } else if matches!(canonical, "rollback_last_mutation" | "batch_replace_regex")
                || (canonical == "workspace_hygiene"
                    && !matches!(
                        call.args.get("action").and_then(Value::as_str).unwrap_or("audit"),
                        "status" | "audit" | "dry_run" | "dry-run"
                    ))
            {
                (ExecutionEffect::GlobalBarrier, resources)
            } else if !is_mutating {
                (ExecutionEffect::ReadOnly, resources)
            } else if resources.is_empty() {
                (ExecutionEffect::GlobalBarrier, resources)
            } else {
                (ExecutionEffect::TargetedMutation, resources)
            };

            let coalesce_key = if effect == ExecutionEffect::ReadOnly
                && (ToolExecutionCache::is_cacheable(canonical)
                    || matches!(canonical, "bot_coordinate" | "queue_control"))
            {
                spec.and_then(|s| {
                    let (prepared, validation) =
                        self.parser.prepare_arguments(&call.args, &s.parameters);
                    if validation.valid {
                        Some(ToolExecutionCache::compute_key(canonical, &prepared, cwd))
                    } else {
                        None
                    }
                })
            } else {
                None
            };

            descriptors.push((canonical.to_string(), effect, resources, coalesce_key));
        }

        MeowBatchPlan::build(descriptors)
    }

    /// Executes a batch of tool calls using the MEOW (Model-Efficient Order-aware Workflow) DAG scheduler:
    /// - Independent jobs start immediately up to `self.max_concurrency` without wave-barrier stalls.
    /// - Conflicting mutations and global barriers remain strictly serialized.
    /// - Identical read-only calls with identical prerequisites coalesce onto a single leader execution.
    /// - Cancellation settles immediately without waiting for unstarted or slow blocking jobs.
    /// - Outputs are reassembled in exact original request order (`0..calls.len()`).
    pub fn execute_batch_meow_raw<'a>(
        &'a self,
        calls: &'a [ScheduledToolCall],
        cwd: &'a Path,
        authority: ExecutionAuthorityLevel,
        cancel_token: Option<&'a CancellationToken>,
        stop_on_error: bool,
    ) -> MeowBatchFuture<'a> {
        self.execute_batch_meow_stream(calls, cwd, authority, cancel_token, stop_on_error, None)
    }

    /// Executes a batch via MEOW DAG scheduling with critical-path priority ordering and optional
    /// real-time per-step completion streaming (`on_step_complete`).
    pub fn execute_batch_meow_stream<'a>(
        &'a self,
        calls: &'a [ScheduledToolCall],
        cwd: &'a Path,
        authority: ExecutionAuthorityLevel,
        cancel_token: Option<&'a CancellationToken>,
        stop_on_error: bool,
        on_step_complete: Option<StepCompleteCallback<'a>>,
    ) -> MeowBatchFuture<'a> {
        Box::pin(async move {
            let batch_started = Instant::now();
            let mut plan = self.build_meow_plan(calls, cwd);
            let n = calls.len();
            if stop_on_error {
                // Under stop_on_error, no mutating step may execute until all earlier steps succeed.
                for i in 0..n {
                    if plan.nodes[i].effect != ExecutionEffect::ReadOnly {
                        for j in 0..i {
                            if !plan.nodes[i].dependencies.contains(&j) {
                                plan.nodes[i].dependencies.push(j);
                                plan.nodes[j].dependents.push(i);
                                plan.serialized_edges += 1;
                            }
                        }
                    }
                }
                for i in (0..n).rev() {
                    let max_child = plan.nodes[i]
                        .dependents
                        .iter()
                        .map(|&d| plan.nodes[d].critical_depth + 1)
                        .max()
                        .unwrap_or(0);
                    plan.nodes[i].critical_depth = max_child;
                }
            }
            if n == 0 {
                return (
                    Vec::new(),
                    MeowExecutionSummary {
                        plan,
                        halted_early: false,
                        intra_batch_coalesced: 0,
                        max_concurrent_observed: 0,
                        first_result_ms: None,
                        total_duration_ms: 0,
                    },
                );
            }

            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                return (
                    vec![None; n],
                    MeowExecutionSummary {
                        plan,
                        halted_early: true,
                        intra_batch_coalesced: 0,
                        max_concurrent_observed: 0,
                        first_result_ms: None,
                        total_duration_ms: batch_started.elapsed().as_millis() as u64,
                    },
                );
            }

            // Intra-batch coalescing: map identical cacheable ReadOnly nodes with identical dependency sets
            // to the earliest leader node so repeated reads/searches execute once.
            let mut leader_for_key: HashMap<(String, Vec<usize>), usize> = HashMap::new();
            let mut followers_of: Vec<Vec<usize>> = vec![Vec::new(); n];
            let mut is_follower: Vec<bool> = vec![false; n];
            let mut intra_batch_coalesced = 0usize;

            for node in &plan.nodes {
                if let Some(ref key) = node.coalesce_key {
                    let sig = (key.clone(), node.dependencies.clone());
                    if let Some(&leader_idx) = leader_for_key.get(&sig) {
                        followers_of[leader_idx].push(node.index);
                        is_follower[node.index] = true;
                        intra_batch_coalesced += 1;
                    } else {
                        leader_for_key.insert(sig, node.index);
                    }
                }
            }

            let mut in_degree: Vec<usize> =
                plan.nodes.iter().map(|n| n.dependencies.len()).collect();
            // Critical-path priority heap: highest critical_depth first, breaking ties by earliest index.
            let mut ready: BinaryHeap<(usize, Reverse<usize>)> = plan
                .initial_ready()
                .into_iter()
                .filter(|&idx| !is_follower[idx])
                .map(|idx| (plan.nodes[idx].critical_depth, Reverse(idx)))
                .collect();

            let mut slots: Vec<Option<ToolExecutionRecord>> = vec![None; n];
            let concurrency_limit = self.max_concurrency.max(1);
            let mut in_flight: FuturesUnordered<MeowStepFuture<'a>> = FuturesUnordered::new();

            let mut halted_early = false;
            let mut max_concurrent_observed = 0usize;
            let mut completed_count = 0usize;
            let mut first_result_ms: Option<u64> = None;

            while in_flight.len() < concurrency_limit {
                let Some((_, Reverse(idx))) = ready.pop() else {
                    break;
                };
                let call = &calls[idx];
                in_flight.push(Box::pin(async move {
                    let rec = self
                        .execute_single(call, cwd, authority, cancel_token)
                        .await;
                    (idx, rec)
                }));
                if in_flight.len() > max_concurrent_observed {
                    max_concurrent_observed = in_flight.len();
                }
            }

            while !in_flight.is_empty() {
                let next_done = if let Some(tok) = cancel_token {
                    tokio::select! {
                        biased;
                        _ = tok.cancelled() => {
                            halted_early = true;
                            None
                        }
                        item = in_flight.next() => item,
                    }
                } else {
                    in_flight.next().await
                };

                let Some((done_idx, rec)) = next_done else {
                    if halted_early {
                        drop(in_flight);
                        break;
                    }
                    break;
                };

                let failed = !rec.success;
                if first_result_ms.is_none() {
                    first_result_ms = Some(batch_started.elapsed().as_millis() as u64);
                }
                completed_count += 1;
                if let Some(cb) = on_step_complete {
                    cb(completed_count, n, &rec);
                }
                slots[done_idx] = Some(rec.clone());

                // Propagate leader result to all intra-batch coalesced followers.
                let mut completed_indices = Vec::with_capacity(1 + followers_of[done_idx].len());
                completed_indices.push(done_idx);
                for &follower_idx in &followers_of[done_idx] {
                    let mut cloned = rec.clone();
                    cloned.name = calls[follower_idx].name.clone();
                    cloned.call_id = Some(calls[follower_idx].id.clone());
                    cloned.duration_ms = 0;
                    completed_count += 1;
                    if let Some(cb) = on_step_complete {
                        cb(completed_count, n, &cloned);
                    }
                    slots[follower_idx] = Some(cloned);
                    completed_indices.push(follower_idx);
                }

                if stop_on_error && failed {
                    halted_early = true;
                }

                if !halted_early && !cancel_token.is_some_and(CancellationToken::is_cancelled) {
                    for comp_idx in completed_indices {
                        for &dep_idx in &plan.nodes[comp_idx].dependents {
                            in_degree[dep_idx] = in_degree[dep_idx].saturating_sub(1);
                            if in_degree[dep_idx] == 0 && !is_follower[dep_idx] {
                                ready.push((plan.nodes[dep_idx].critical_depth, Reverse(dep_idx)));
                            }
                        }
                    }
                    while in_flight.len() < concurrency_limit {
                        let Some((_, Reverse(idx))) = ready.pop() else {
                            break;
                        };
                        let call = &calls[idx];
                        in_flight.push(Box::pin(async move {
                            let rec = self
                                .execute_single(call, cwd, authority, cancel_token)
                                .await;
                            (idx, rec)
                        }));
                        if in_flight.len() > max_concurrent_observed {
                            max_concurrent_observed = in_flight.len();
                        }
                    }
                } else if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                    halted_early = true;
                    drop(in_flight);
                    break;
                }
            }

            (
                slots,
                MeowExecutionSummary {
                    plan,
                    halted_early,
                    intra_batch_coalesced,
                    max_concurrent_observed,
                    first_result_ms,
                    total_duration_ms: batch_started.elapsed().as_millis() as u64,
                },
            )
        })
    }

    /// Executes a batch via MEOW DAG scheduling and fills any cancelled/unstarted slots with
    /// deterministic cancelled records so the returned vector always aligns 1:1 with `calls`.
    pub async fn execute_batch_meow(
        &self,
        calls: &[ScheduledToolCall],
        cwd: &Path,
        authority: ExecutionAuthorityLevel,
        cancel_token: Option<&CancellationToken>,
    ) -> (Vec<ToolExecutionRecord>, MeowExecutionSummary) {
        self.execute_batch_meow_with_progress(calls, cwd, authority, cancel_token, None)
            .await
    }

    /// Executes a batch via MEOW DAG scheduling, streaming each step completion via `on_step_complete`
    /// as soon as it finishes, and filling any cancelled slots so outputs align 1:1 with `calls`.
    pub async fn execute_batch_meow_with_progress(
        &self,
        calls: &[ScheduledToolCall],
        cwd: &Path,
        authority: ExecutionAuthorityLevel,
        cancel_token: Option<&CancellationToken>,
        on_step_complete: Option<StepCompleteCallback<'_>>,
    ) -> (Vec<ToolExecutionRecord>, MeowExecutionSummary) {
        let (slots, summary) = self
            .execute_batch_meow_stream(calls, cwd, authority, cancel_token, false, on_step_complete)
            .await;
        let now = Instant::now();
        let records = slots
            .into_iter()
            .enumerate()
            .map(|(idx, slot)| {
                slot.unwrap_or_else(|| {
                    Self::failed_record(
                        &calls[idx],
                        calls[idx].args.clone(),
                        "Tool execution cancelled by user before dispatch".to_string(),
                        None,
                        now,
                    )
                })
            })
            .collect();
        (records, summary)
    }

    /// Dynamically classifies an `execute_tools` batch from its constituent `calls`:
    /// - All steps `ReadOnly` -> `ExecutionEffect::ReadOnly` (runs concurrently with sibling reads).
    /// - Any `TargetedMutation` with bounded resources and no `GlobalBarrier` -> `TargetedMutation` with unioned resources.
    /// - Any `GlobalBarrier`, unknown tool, or unbounded mutation -> `GlobalBarrier`.
    fn classify_execute_tools_effect(
        &self,
        call: &ScheduledToolCall,
        cwd: &Path,
    ) -> (ExecutionEffect, Vec<std::path::PathBuf>) {
        let Some(items) = call.args.get("calls").and_then(Value::as_array) else {
            return (ExecutionEffect::GlobalBarrier, Vec::new());
        };
        if items.is_empty() {
            return (ExecutionEffect::ReadOnly, Vec::new());
        }
        let mut combined_effect = ExecutionEffect::ReadOnly;
        let mut combined_resources: Vec<std::path::PathBuf> = Vec::new();
        for item in items {
            let Some(obj) = item.as_object() else {
                return (ExecutionEffect::GlobalBarrier, Vec::new());
            };
            let Some(raw_name) = obj
                .get("tool")
                .or_else(|| obj.get("name"))
                .and_then(Value::as_str)
            else {
                return (ExecutionEffect::GlobalBarrier, Vec::new());
            };
            let sub_canon = canonical_tool_name(raw_name);
            let sub_args = obj
                .get("args")
                .or_else(|| obj.get("arguments"))
                .cloned()
                .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
            let sub_call = ScheduledToolCall {
                id: String::new(),
                name: raw_name.to_string(),
                args: sub_args,
            };
            let sub_res = self.extract_target_resources(&sub_call, cwd);
            let sub_effect = if sub_canon == "run_command" {
                let cmd = sub_call
                    .args
                    .get("command")
                    .or_else(|| sub_call.args.get("CommandLine"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if is_provably_readonly_shell_command(cmd) {
                    ExecutionEffect::ReadOnly
                } else {
                    ExecutionEffect::GlobalBarrier
                }
            } else if matches!(
                sub_canon,
                "execute_tools" | "rollback_last_mutation" | "batch_replace_regex"
            ) {
                ExecutionEffect::GlobalBarrier
            } else {
                let is_mut = self
                    .get_spec(sub_canon)
                    .map(|s| s.is_mutating)
                    .unwrap_or(true);
                if !is_mut {
                    ExecutionEffect::ReadOnly
                } else if sub_res.is_empty() {
                    ExecutionEffect::GlobalBarrier
                } else {
                    ExecutionEffect::TargetedMutation
                }
            };
            if sub_effect == ExecutionEffect::GlobalBarrier {
                return (ExecutionEffect::GlobalBarrier, Vec::new());
            }
            if sub_effect == ExecutionEffect::TargetedMutation {
                combined_effect = ExecutionEffect::TargetedMutation;
            }
            for p in sub_res {
                if !combined_resources.contains(&p) {
                    combined_resources.push(p);
                }
            }
        }
        (combined_effect, combined_resources)
    }
}

/// Action-aware MEOW DAG classification for `bot_coordinate` (`G158`):
/// - Pure read-only queries run concurrently and coalesce identical intra-batch calls.
/// - `claim_files` / `release_files` bind as `TargetedMutation` on their exact file paths so
///   MEOW DAG strictly serializes `claim_files(p)` -> `write_file(p)` -> `release_files(p)`
///   while allowing disjoint file work to run in parallel.
/// - State-mutating orchestration actions (`post_contract`, `handoff_job`, `pm_handoff`,
///   `arbiter_signoff`, `rewind_*`, `cas_*`, `dr_*`, `looping_propose_cycle`, etc.) act as
///   causal `GlobalBarrier`s so orchestration mutations never execute out-of-order.
fn classify_bot_coordinate_meow_effect(
    call: &ScheduledToolCall,
    cwd: &Path,
) -> (ExecutionEffect, Vec<std::path::PathBuf>) {
    let action = call
        .args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("read_blackboard")
        .trim()
        .to_ascii_lowercase();
    match action.as_str() {
        "read_blackboard"
        | "kanban_status"
        | "governor_status"
        | "ledger_status"
        | "phase_status"
        | "arbiter_status"
        | "arbiter_triangulation_brief"
        | "docs_brief"
        | "pool_status"
        | "pool_query"
        | "pool_retrieve"
        | "looping_status"
        | "looping_kb_search"
        | "dr_status"
        | "rewind_status"
        | "firewall_audit"
        | "ledger_audit"
        | "executive_status"
        | "executive_audit"
        | "compress_context" => (ExecutionEffect::ReadOnly, Vec::new()),
        "claim_files" | "release_files" => {
            let paths: Vec<std::path::PathBuf> = call
                .args
                .get("files")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .filter(|raw| !raw.trim().is_empty())
                        .map(|raw| {
                            normalize_tracker_key(
                                &core_runtime().resolve_workspace_path(cwd, raw.trim()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            if paths.is_empty() {
                (ExecutionEffect::GlobalBarrier, Vec::new())
            } else {
                (ExecutionEffect::TargetedMutation, paths)
            }
        }
        _ => (ExecutionEffect::GlobalBarrier, Vec::new()),
    }
}

/// Action-aware MEOW DAG classification for `queue_control` (`G158`).
fn classify_queue_control_meow_effect(
    call: &ScheduledToolCall,
) -> (ExecutionEffect, Vec<std::path::PathBuf>) {
    let action = call
        .args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("overview")
        .trim()
        .to_ascii_lowercase();
    match action.as_str() {
        "overview" | "list_jobs" | "list_locks" | "get_job" | "status" => {
            (ExecutionEffect::ReadOnly, Vec::new())
        }
        _ => (ExecutionEffect::GlobalBarrier, Vec::new()),
    }
}
