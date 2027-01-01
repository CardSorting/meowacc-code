// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Runtime-measured turn orchestration latency and concurrency attribution (`heav3ns.receipt/v1`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrchestrationMetrics {
    #[serde(rename = "llmRounds")]
    pub llm_rounds: usize,
    #[serde(rename = "llmWaitMs")]
    pub llm_wait_ms: u64,
    #[serde(rename = "toolExecMs")]
    pub tool_exec_ms: u64,
    #[serde(rename = "casMs")]
    pub cas_ms: u64,
    #[serde(rename = "parallelToolRounds")]
    pub parallel_tool_rounds: usize,
    #[serde(rename = "maxParallelTools")]
    pub max_parallel_tools: usize,
    #[serde(rename = "coalescedReads")]
    pub coalesced_reads: usize,
    pub retries: usize,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "ttftMs")]
    pub ttft_ms: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "dispatchMs"
    )]
    pub dispatch_ms: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "orchestrationMs"
    )]
    pub orchestration_ms: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "localOverheadMs"
    )]
    pub local_overhead_ms: Option<u64>,
    #[serde(default, rename = "approvalWaitMs")]
    pub approval_wait_ms: u64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "providerStreamMs"
    )]
    pub provider_stream_ms: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "networkRttMs"
    )]
    pub network_rtt_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streaming: Option<bool>,
    #[serde(default, rename = "serializedEdges")]
    pub serialized_edges: usize,
    // Zero-PII provider transport & creditworthiness forensics for MEOW/ACC CreditWatch
    #[serde(default, rename = "rateLimitHits")]
    pub rate_limit_hits: usize,
    #[serde(default, rename = "serverErrorHits")]
    pub server_error_hits: usize,
    #[serde(default, rename = "timeoutHits")]
    pub timeout_hits: usize,
    #[serde(default, rename = "networkErrorHits")]
    pub network_error_hits: usize,
    #[serde(default, rename = "budgetErrorHits")]
    pub budget_error_hits: usize,
    #[serde(default, rename = "contractErrorHits")]
    pub contract_error_hits: usize,
    #[serde(default, rename = "authErrorHits")]
    pub auth_error_hits: usize,
    #[serde(default, rename = "fallbackModelTriggered")]
    pub fallback_model_triggered: bool,
    #[serde(default, rename = "providerFailoverTriggered")]
    pub provider_failover_triggered: bool,
    /// Canonical slug of the primary provider that failed before a fallback provider rescued the turn.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "failedPrimaryProvider"
    )]
    pub failed_primary_provider: Option<String>,
    #[serde(default, rename = "backoffWaitMs")]
    pub backoff_wait_ms: u64,
    #[serde(default, rename = "minRoundLlmMs")]
    pub min_round_llm_ms: u64,
    #[serde(default, rename = "maxRoundLlmMs")]
    pub max_round_llm_ms: u64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "lastHttpStatus"
    )]
    pub last_http_status: Option<u16>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "lastErrorCategory"
    )]
    pub last_error_category: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "lastErrorCode"
    )]
    pub last_error_code: Option<String>,
}

impl OrchestrationMetrics {
    pub fn record_dispatch_ms(&mut self, ms: u64) {
        self.dispatch_ms = Some(self.dispatch_ms.unwrap_or(0).saturating_add(ms));
    }

    pub fn record_round_llm_ms(&mut self, round_ms: u64) {
        self.record_provider_round_timing(round_ms, None, None, None, None);
    }

    pub fn record_provider_round_timing(
        &mut self,
        round_ms: u64,
        observed_ttft_ms: Option<u64>,
        observed_stream_ms: Option<u64>,
        observed_rtt_ms: Option<u64>,
        observed_streaming: Option<bool>,
    ) {
        self.llm_wait_ms = self.llm_wait_ms.saturating_add(round_ms);
        if self.ttft_ms.is_none() {
            self.ttft_ms = Some(observed_ttft_ms.unwrap_or(round_ms).min(round_ms));
        }
        if let Some(stream_ms) = observed_stream_ms {
            self.provider_stream_ms = Some(
                self.provider_stream_ms
                    .unwrap_or(0)
                    .saturating_add(stream_ms),
            );
        }
        if let Some(rtt_ms) = observed_rtt_ms {
            self.network_rtt_ms = Some(match self.network_rtt_ms {
                Some(prev) => prev.min(rtt_ms),
                None => rtt_ms,
            });
        }
        if let Some(is_stream) = observed_streaming {
            self.streaming = Some(is_stream);
        }
        if self.min_round_llm_ms == 0 || (round_ms > 0 && round_ms < self.min_round_llm_ms) {
            self.min_round_llm_ms = round_ms;
        }
        if round_ms > self.max_round_llm_ms {
            self.max_round_llm_ms = round_ms;
        }
    }

    /// Finalizes disjoint Plumbing vs. Provider vs. Human-Approval timing spans against total
    /// turn wall-clock duration so `dispatchMs <= orchestrationMs <= activeMs` and dark-time
    /// residual stays bounded.
    pub fn finalize_waterfall(&mut self, turn_duration_ms: u64) {
        let approval_ms = self.approval_wait_ms.min(turn_duration_ms);
        self.approval_wait_ms = approval_ms;
        let active_ms = turn_duration_ms.saturating_sub(approval_ms);
        let provider_total_ms = self.llm_wait_ms.max(self.backoff_wait_ms).min(active_ms);
        let harness_budget_ms = active_ms.saturating_sub(provider_total_ms);
        let dispatch_ms = self.dispatch_ms.unwrap_or(0).min(harness_budget_ms);
        self.dispatch_ms = Some(dispatch_ms);
        let tools_and_cas_ms = self
            .tool_exec_ms
            .saturating_add(self.cas_ms)
            .min(harness_budget_ms.saturating_sub(dispatch_ms));
        let local_overhead_ms = harness_budget_ms
            .saturating_sub(dispatch_ms)
            .saturating_sub(tools_and_cas_ms);
        self.local_overhead_ms = Some(local_overhead_ms);
        self.orchestration_ms = Some(
            dispatch_ms
                .saturating_add(local_overhead_ms)
                .saturating_add(tools_and_cas_ms)
                .min(active_ms),
        );
    }
}

/// Side-effect classification of a scheduled tool call for MEOW dependency analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionEffect {
    /// Non-mutating read, search, diagnostic, or provably read-only inspection command.
    ReadOnly,
    /// Mutating operation whose affected filesystem paths are known and bounded.
    TargetedMutation,
    /// Operation with global or unbounded side effects that acts as a strict ordering barrier.
    GlobalBarrier,
}

/// A single node in a MEOW (Model-Efficient Order-aware Workflow) dependency DAG.
#[derive(Debug, Clone)]
pub struct MeowScheduleNode {
    pub index: usize,
    pub canonical_name: String,
    pub effect: ExecutionEffect,
    pub resources: Vec<PathBuf>,
    pub dependencies: Vec<usize>,
    pub dependents: Vec<usize>,
    pub critical_depth: usize,
    pub coalesce_key: Option<String>,
}

/// Compiled dependency-aware execution plan for a batch of tool calls.
#[derive(Debug, Clone)]
pub struct MeowBatchPlan {
    pub nodes: Vec<MeowScheduleNode>,
    pub serialized_edges: usize,
}

impl MeowBatchPlan {
    /// Builds a conflict-safe DAG over ordered tool descriptors `(canonical_name, effect, resources, coalesce_key)`.
    /// Every conflict pair `(j < i)` produces a directed edge `j -> i`, while independent calls have no edges
    /// and can execute concurrently as soon as their own prerequisites complete.
    pub fn build(
        descriptors: Vec<(String, ExecutionEffect, Vec<PathBuf>, Option<String>)>,
    ) -> Self {
        let n = descriptors.len();
        let mut nodes: Vec<MeowScheduleNode> = descriptors
            .into_iter()
            .enumerate()
            .map(
                |(index, (canonical_name, effect, resources, coalesce_key))| MeowScheduleNode {
                    index,
                    canonical_name,
                    effect,
                    resources,
                    dependencies: Vec::new(),
                    dependents: Vec::new(),
                    critical_depth: 0,
                    coalesce_key,
                },
            )
            .collect();

        let mut serialized_edges = 0usize;
        let mut reachable = vec![vec![false; n]; n];
        for i in 0..n {
            for j in (0..i).rev() {
                if !reachable[j][i] && nodes_conflict(&nodes[j], &nodes[i]) {
                    nodes[i].dependencies.push(j);
                    nodes[j].dependents.push(i);
                    serialized_edges += 1;
                    reachable[j][i] = true;
                    for row in reachable.iter_mut().take(j) {
                        if row[j] {
                            row[i] = true;
                        }
                    }
                }
            }
            // Keep dependencies sorted in ascending index order for deterministic coalescing signatures.
            nodes[i].dependencies.sort_unstable();
        }

        // Compute critical-path depth (longest downstream dependency chain) in reverse topological order.
        for i in (0..n).rev() {
            let max_child = nodes[i]
                .dependents
                .iter()
                .map(|&d| nodes[d].critical_depth + 1)
                .max()
                .unwrap_or(0);
            nodes[i].critical_depth = max_child;
        }

        Self {
            nodes,
            serialized_edges,
        }
    }

    /// Returns indices of all nodes that have zero unmet dependencies and can start immediately.
    pub fn initial_ready(&self) -> Vec<usize> {
        self.nodes
            .iter()
            .filter(|n| n.dependencies.is_empty())
            .map(|n| n.index)
            .collect()
    }
}

/// Returns `true` if `earlier` (`j`) and `later` (`i`, `j < i`) must be serialized to preserve
/// sequential semantics and filesystem safety.
pub fn nodes_conflict(earlier: &MeowScheduleNode, later: &MeowScheduleNode) -> bool {
    match (earlier.effect, later.effect) {
        (ExecutionEffect::GlobalBarrier, _) | (_, ExecutionEffect::GlobalBarrier) => true,
        (ExecutionEffect::ReadOnly, ExecutionEffect::ReadOnly) => false,
        (ExecutionEffect::TargetedMutation, ExecutionEffect::TargetedMutation) => {
            earlier.resources.is_empty()
                || later.resources.is_empty()
                || paths_overlap(&earlier.resources, &later.resources)
        }
        (ExecutionEffect::TargetedMutation, ExecutionEffect::ReadOnly) => {
            earlier.resources.is_empty()
                || later.resources.is_empty()
                || paths_overlap(&earlier.resources, &later.resources)
        }
        (ExecutionEffect::ReadOnly, ExecutionEffect::TargetedMutation) => {
            earlier.resources.is_empty()
                || later.resources.is_empty()
                || paths_overlap(&earlier.resources, &later.resources)
        }
    }
}

/// Returns `true` if any path in `a` equals, is an ancestor of, or is a descendant of any path in `b`.
pub fn paths_overlap(a: &[PathBuf], b: &[PathBuf]) -> bool {
    a.iter().any(|pa| {
        b.iter()
            .any(|pb| pa == pb || pa.starts_with(pb) || pb.starts_with(pa))
    })
}

/// Conservatively classifies whether a shell command string (or `&&`-chained compound diagnostic
/// command) is provably read-only (no redirections, pipes, `;`, background `&`, command substitution,
/// or mutating subcommands/flags).
pub fn is_provably_readonly_shell_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty()
        || trimmed.contains('\n')
        || trimmed.contains('\r')
        || trimmed.contains('\0')
        || trimmed.contains('>')
        || trimmed.contains('<')
        || trimmed.contains('|')
        || trimmed.contains(';')
        || trimmed.contains('`')
        || trimmed.contains("$(")
        || trimmed.contains("${")
    {
        return false;
    }
    // Split on `&&` outside quotes; reject any stray single `&` (background execution).
    let segments = split_and_chain_unquoted(trimmed);
    if segments.is_empty() || segments.len() > 8 {
        return false;
    }
    segments
        .into_iter()
        .all(|seg| is_single_readonly_command(seg.trim()))
}

fn split_and_chain_unquoted(cmd: &str) -> Vec<&str> {
    let bytes = cmd.as_bytes();
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && !in_single && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if b == b'\'' && !in_double {
            in_single = !in_single;
        } else if b == b'"' && !in_single {
            in_double = !in_double;
        } else if !in_single && !in_double && b == b'&' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'&' {
                let seg = cmd[start..i].trim();
                if seg.is_empty() {
                    return Vec::new();
                }
                parts.push(seg);
                i += 2;
                start = i;
                continue;
            }
            return Vec::new();
        }
        i += 1;
    }
    if in_single || in_double {
        return Vec::new();
    }
    let tail = cmd[start..].trim();
    if tail.is_empty() {
        return Vec::new();
    }
    parts.push(tail);
    parts
}

fn is_single_readonly_command(trimmed: &str) -> bool {
    if trimmed.is_empty() {
        return false;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let Some(&prog) = tokens.first() else {
        return false;
    };
    let rest = &tokens[1..];
    match prog {
        "pwd" | "whoami" | "id" | "uname" | "which" | "ls" | "wc" | "head" | "tail" | "stat"
        | "file" | "du" | "df" | "cat" => !rest
            .iter()
            .any(|t| t.starts_with("--output") || *t == "-o" || *t == "--in-place"),
        "rg" | "grep" => !rest.iter().any(|t| {
            t.starts_with("--pre")
                || t.starts_with("--output")
                || t.starts_with("--exec")
                || t.starts_with("--open-files-in-pager")
        }),
        "git" => match rest.first().copied() {
            Some(
                "status" | "log" | "show" | "rev-parse" | "describe" | "ls-files" | "blame"
                | "shortlog",
            ) => !rest.iter().any(|t| {
                t.starts_with("--output")
                    || t.starts_with("--ext-diff")
                    || t.starts_with("--textconv")
                    || t.starts_with("--exec")
            }),
            Some("diff") => !rest.iter().any(|t| {
                t.starts_with("--output")
                    || *t == "-o"
                    || t.starts_with("--ext-diff")
                    || t.starts_with("--textconv")
            }),
            Some("branch") => {
                rest.len() == 1
                    || rest[1..].iter().all(|t| {
                        matches!(
                            *t,
                            "--show-current" | "--list" | "-a" | "--all" | "-r" | "-v" | "-vv"
                        )
                    })
            }
            Some("tag") => {
                rest.len() == 1
                    || rest[1..]
                        .iter()
                        .all(|t| matches!(*t, "-l" | "--list" | "-n"))
            }
            _ => false,
        },
        "rustc" | "cargo" | "node" | "npm" | "swift" | "python3" => {
            rest.len() == 1 && matches!(rest[0], "--version" | "-V")
        }
        _ => false,
    }
}
