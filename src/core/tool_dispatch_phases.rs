// [LAYER: CORE]
//! Phase helpers decomposed from `ToolRegistry::execute_single` for cognitive clarity and Tier-1 bounds.

use crate::core::tool_governor::{normalize_tracker_key, FlightSlot, ToolExecutionCache};
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::IActionBudgetGuard;
use crate::domain::types::posture_eval::evaluate_tool_posture;
use crate::domain::types::posture_types::{AuthorizationVerdict, ExecutionPosture};
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::runtime::{CancellationToken, ExecutionAuthorityLevel, UserApprovalChoice};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::fuzzy_patch::DeterministicPatchEngine;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub(crate) struct ToolDispatchCtx<'a> {
    pub call: &'a ScheduledToolCall,
    pub canonical: &'a str,
    pub is_mutating: bool,
    pub prepared_args: &'a Map<String, Value>,
    pub prepared_val: &'a Value,
    pub cwd: &'a Path,
    pub authority: ExecutionAuthorityLevel,
    pub posture: ExecutionPosture,
    pub started: Instant,
}

pub(crate) struct ToolMutationContext {
    pub is_file_edit: bool,
    pub target_resources: Vec<PathBuf>,
    pub pre_mutation_hashes: Vec<(PathBuf, Option<u32>, Option<u32>)>,
    pub view_file_span: Option<(PathBuf, usize, usize)>,
}

pub(crate) enum CacheProbeOutcome {
    Hit(Box<ToolExecutionRecord>),
    Miss(Option<String>),
}

pub(crate) fn is_file_edit_tool(canonical: &str) -> bool {
    matches!(
        canonical,
        "write_file"
            | "replace_file_content"
            | "multi_replace_file_content"
            | "edit_file_anchored"
            | "apply_unified_diff"
    )
}

impl ToolRegistry {
    /// Monotonic 9-layer authorization reducer (`ExecutionPosture` + `RepoLaw` + Credential Guard + Session Allowlist).
    pub(crate) async fn phase_authorize_posture(
        &self,
        ctx: &ToolDispatchCtx<'_>,
    ) -> Result<(), Box<ToolExecutionRecord>> {
        if ctx.canonical == "execute_tools" {
            return Ok(());
        }
        let eval = {
            let law = lock_unpoison(&self.constitution).clone();
            let allowed = lock_unpoison(&self.session_allowlist).clone();
            evaluate_tool_posture(
                ctx.posture,
                ctx.canonical,
                ctx.prepared_val,
                ctx.is_mutating,
                law.as_ref(),
                &allowed,
            )
        };
        match eval.verdict {
            AuthorizationVerdict::Allow => Ok(()),
            AuthorizationVerdict::Deny => {
                self.record_live_tool_telemetry(
                    ctx.canonical,
                    &ctx.call.id,
                    ctx.is_mutating,
                    false,
                    true,
                    false,
                    ctx.started.elapsed().as_millis() as u64,
                    Some(&eval.reason),
                );
                Err(Box::new(Self::failed_record(
                    ctx.call,
                    ctx.prepared_val.clone(),
                    eval.reason,
                    Some(true),
                    ctx.started,
                )))
            }
            AuthorizationVerdict::AskUser => {
                let _approval_serial = self.approval_mutex.lock().await;
                let gate = lock_unpoison(&self.approval_gate).clone();
                let choice = if let Some(cb) = gate {
                    let wait_started = Instant::now();
                    let decision = cb(ctx.canonical, &eval.reason, &eval.session_rule_key);
                    self.turn_approval_wait_ms.fetch_add(
                        wait_started.elapsed().as_millis() as u64,
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    decision
                } else {
                    UserApprovalChoice::Deny
                };
                match choice {
                    UserApprovalChoice::AllowOnce => {
                        lock_unpoison(&self.turn_approvals)
                            .push(format!("{}: allow_once ({})", ctx.canonical, eval.layer));
                        Ok(())
                    }
                    UserApprovalChoice::AllowSession => {
                        let mut allow = lock_unpoison(&self.session_allowlist);
                        if !allow.contains(&eval.session_rule_key) {
                            allow.push(eval.session_rule_key.clone());
                        }
                        lock_unpoison(&self.turn_approvals).push(format!(
                            "{}: allow_session ({})",
                            ctx.canonical, eval.session_rule_key
                        ));
                        Ok(())
                    }
                    UserApprovalChoice::Deny => {
                        let msg = format!(
                            "Approval required ({}) — denied: {}",
                            ctx.posture.display_label(),
                            eval.reason
                        );
                        Err(Box::new(Self::failed_record(
                            ctx.call,
                            ctx.prepared_val.clone(),
                            msg,
                            Some(true),
                            ctx.started,
                        )))
                    }
                }
            }
        }
    }

    /// Read-Before-Write & External Staleness Guard (`FileReadTracker`).
    pub(crate) fn phase_verify_read_before_write(
        &self,
        ctx: &ToolDispatchCtx<'_>,
    ) -> Result<(), Box<ToolExecutionRecord>> {
        let mut paths_to_verify: Vec<PathBuf> = Vec::new();
        if let Some(p_str) = ctx
            .prepared_args
            .get("path")
            .or_else(|| ctx.prepared_args.get("source"))
            .and_then(Value::as_str)
        {
            paths_to_verify.push(core_runtime().resolve_workspace_path(ctx.cwd, p_str));
        }
        if ctx.canonical == "move_file" {
            if let Some(dst_str) = ctx.prepared_args.get("target").and_then(Value::as_str) {
                paths_to_verify.push(core_runtime().resolve_workspace_path(ctx.cwd, dst_str));
            }
        }
        if ctx.canonical == "apply_unified_diff" {
            if let Some(diff_text) = ctx
                .prepared_args
                .get("diff")
                .or_else(|| ctx.prepared_args.get("patch"))
                .and_then(Value::as_str)
            {
                for op in DeterministicPatchEngine::parse(diff_text) {
                    paths_to_verify
                        .push(core_runtime().resolve_workspace_path(ctx.cwd, &op.file_path));
                }
            }
        }
        for resolved in paths_to_verify {
            if let Err(stale_err) = lock_unpoison(&self.read_tracker)
                .verify_before_mutation(ctx.canonical, &resolved, ctx.posture)
            {
                return Err(Box::new(Self::failed_record(
                    ctx.call,
                    ctx.prepared_val.clone(),
                    stale_err,
                    None,
                    ctx.started,
                )));
            }
        }
        Ok(())
    }

    /// Checks live ActionBudgetGuard circuit breaker for mutating tool executions.
    pub(crate) fn phase_check_action_budget(
        &self,
        ctx: &ToolDispatchCtx<'_>,
    ) -> Result<(), Box<ToolExecutionRecord>> {
        if !ctx.is_mutating {
            return Ok(());
        }
        let is_destructive = matches!(
            ctx.canonical,
            "delete_file" | "move_file" | "run_command" | "write_file" | "apply_unified_diff"
        );
        let verdict =
            self.action_budget
                .check_and_consume(ctx.canonical, is_destructive, now_ms() / 1_000);
        if verdict.allowed {
            return Ok(());
        }
        let err = format!(
            "ACTION_BUDGET_BLOCKED: tool '{}' denied by live circuit breaker ({})",
            ctx.canonical, verdict.reason
        );
        self.record_live_tool_telemetry(
            ctx.canonical,
            &ctx.call.id,
            true,
            false,
            true,
            false,
            ctx.started.elapsed().as_millis() as u64,
            Some(&verdict.reason),
        );
        Err(Box::new(Self::failed_record(
            ctx.call,
            ctx.prepared_val.clone(),
            err,
            Some(true),
            ctx.started,
        )))
    }

    /// Snapshots target resources, pre-mutation hashes, and `view_file` span before execution.
    pub(crate) fn phase_build_mutation_context(
        &self,
        ctx: &ToolDispatchCtx<'_>,
    ) -> ToolMutationContext {
        let target_resources =
            self.extract_target_resources_from_map(ctx.canonical, ctx.prepared_args, ctx.cwd);
        let is_file_edit = is_file_edit_tool(ctx.canonical);
        let pre_mutation_hashes = if is_file_edit {
            let rt = lock_unpoison(&self.read_tracker);
            target_resources
                .iter()
                .map(|p| {
                    let key = normalize_tracker_key(p);
                    (key.clone(), rt.recorded_hash(&key), rt.recorded_semantic_hash(&key))
                })
                .collect()
        } else {
            Vec::new()
        };
        let view_file_span = if ctx.canonical == "view_file" {
            ctx.prepared_args
                .get("path")
                .and_then(Value::as_str)
                .map(|p_str| {
                    let key =
                        normalize_tracker_key(&core_runtime().resolve_workspace_path(ctx.cwd, p_str));
                    let s_line = ctx
                        .prepared_args
                        .get("startLine")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let e_line = ctx
                        .prepared_args
                        .get("endLine")
                        .and_then(Value::as_u64)
                        .map(|v| v as usize)
                        .unwrap_or(usize::MAX);
                    (key, s_line, e_line)
                })
        } else {
            None
        };
        ToolMutationContext {
            is_file_edit,
            target_resources,
            pre_mutation_hashes,
            view_file_span,
        }
    }

    fn is_cached_entry_stale_on_disk(
        &self,
        cache: &ToolExecutionCache,
        key: &str,
        canonical: &str,
        prepared_args: &Map<String, Value>,
        scope_path: &Path,
        view_file_span: Option<&(PathBuf, usize, usize)>,
    ) -> bool {
        match canonical {
            "view_file" => view_file_span.is_some_and(|(resolved, _, _)| {
                if !lock_unpoison(&self.read_tracker).is_disk_fresh(resolved) {
                    if let Ok(mut lb) = self.loop_breaker.lock() {
                        lb.anti_thrash.clear_read_tracking_for_path(resolved);
                    }
                    true
                } else {
                    false
                }
            }),
            "file_info" => !cache.are_target_stats_fresh(key),
            "list_dir" => {
                let recursive = prepared_args
                    .get("recursive")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if recursive {
                    !core_runtime().is_workspace_index_fresh_on_disk(scope_path)
                } else {
                    !cache.are_target_stats_fresh(key)
                }
            }
            "find_files" => !core_runtime().is_workspace_index_fresh_on_disk(scope_path),
            "directory_tree" => {
                !cache.are_target_stats_fresh(key)
                    || (scope_path.is_dir()
                        && !core_runtime().is_workspace_index_fresh_if_cached(scope_path))
            }
            "grep_search" | "search_symbols" => {
                if scope_path.is_file() {
                    !cache.are_target_stats_fresh(key)
                } else {
                    !core_runtime().is_workspace_contents_fresh_on_disk(scope_path)
                }
            }
            _ => false,
        }
    }

    /// Probes the read-only execution cache (verifying disk freshness) and enforces loop-breaking.
    pub(crate) fn phase_check_cache_and_loop_breaker(
        &self,
        ctx: &ToolDispatchCtx<'_>,
        mctx: &ToolMutationContext,
        cacheable: bool,
        soft_loop: bool,
    ) -> Result<CacheProbeOutcome, Box<ToolExecutionRecord>> {
        if !cacheable {
            if let Ok(mut lb) = self.loop_breaker.lock() {
                if let Err(loop_err) =
                    lb.record_and_check(ctx.canonical, ctx.prepared_args, soft_loop)
                {
                    return Err(Box::new(Self::failed_record(
                        ctx.call,
                        ctx.prepared_val.clone(),
                        loop_err,
                        None,
                        ctx.started,
                    )));
                }
            }
            return Ok(CacheProbeOutcome::Miss(None));
        }

        let key = ToolExecutionCache::compute_key(ctx.canonical, ctx.prepared_args, ctx.cwd);
        if let Ok(mut c) = self.cache.lock() {
            if let Some(cached_val) = c.lookup(&key) {
                let scope_path = mctx
                    .target_resources
                    .first()
                    .cloned()
                    .unwrap_or_else(|| ctx.cwd.to_path_buf());
                if self.is_cached_entry_stale_on_disk(
                    &c,
                    &key,
                    ctx.canonical,
                    ctx.prepared_args,
                    &scope_path,
                    mctx.view_file_span.as_ref(),
                ) {
                    c.invalidate_paths(&[scope_path]);
                } else {
                    let cache_read_hint = if let Ok(mut lb) = self.loop_breaker.lock() {
                        if let Err(loop_err) =
                            lb.record_and_check(ctx.canonical, ctx.prepared_args, soft_loop)
                        {
                            return Err(Box::new(Self::failed_record(
                                ctx.call,
                                ctx.prepared_val.clone(),
                                loop_err,
                                None,
                                ctx.started,
                            )));
                        }
                        mctx.view_file_span
                            .as_ref()
                            .and_then(|(k, s, e)| lb.anti_thrash.record_read_hint(k, *s, *e))
                    } else {
                        None
                    };
                    let mut out_cached = cached_val;
                    if let Some(ref hint) = cache_read_hint {
                        if let Some(obj) = out_cached.as_object_mut() {
                            obj.insert("servedFromMemory".to_string(), Value::Bool(true));
                            obj.insert("unchangedSincePriorRead".to_string(), Value::Bool(true));
                            obj.insert("efficiencyHint".to_string(), Value::String(hint.clone()));
                        }
                    }
                    return Ok(CacheProbeOutcome::Hit(Box::new(ToolExecutionRecord {
                        name: ctx.call.name.clone(),
                        call_id: Some(ctx.call.id.clone()),
                        args: Some(ctx.prepared_val.clone()),
                        output: out_cached,
                        success: true,
                        denied: None,
                        output_limited: None,
                        error: None,
                        duration_ms: ctx.started.elapsed().as_millis() as u64,
                    })));
                }
            }
        }
        Ok(CacheProbeOutcome::Miss(Some(key)))
    }

    async fn await_coalesced_follower(
        mut rx: tokio::sync::watch::Receiver<Option<Result<(Value, bool), String>>>,
        cancel_token: Option<&CancellationToken>,
    ) -> (Option<Result<(Value, bool), String>>, bool) {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            if let Some(outcome) = rx.borrow().clone() {
                return (Some(outcome), false);
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return (None, true);
            }
            let changed = if let Some(tok) = cancel_token {
                tokio::select! {
                    biased;
                    _ = tok.cancelled() => {
                        return (Some(Err("Tool execution cancelled by user".to_string())), false);
                    }
                    r = tokio::time::timeout(remaining, rx.changed()) => match r {
                        Ok(inner) => inner,
                        Err(_) => return (None, true),
                    },
                }
            } else {
                match tokio::time::timeout(remaining, rx.changed()).await {
                    Ok(inner) => inner,
                    Err(_) => return (None, true),
                }
            };
            if changed.is_err() {
                return (rx.borrow().clone(), false);
            }
        }
    }

    /// Dispatches through single-flight coalescing when cacheable, or directly otherwise.
    pub(crate) async fn phase_dispatch_coalesced(
        &self,
        ctx: &ToolDispatchCtx<'_>,
        cancel_token: Option<&CancellationToken>,
        cache_key: Option<&str>,
        target_resources: &[PathBuf],
        soft_loop: bool,
    ) -> (Result<(Value, bool), String>, bool) {
        let Some(key) = cache_key else {
            let res = self
                .dispatch_builtin(
                    ctx.canonical,
                    ctx.prepared_args,
                    ctx.cwd,
                    ctx.authority,
                    ctx.posture,
                    cancel_token,
                )
                .await;
            return (res, false);
        };

        loop {
            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                return (Err("Tool execution cancelled by user".to_string()), false);
            }
            match self
                .coalescer
                .acquire_with_paths(key, target_resources.to_vec())
            {
                FlightSlot::Leader(guard) => {
                    if let Ok(mut lb) = self.loop_breaker.lock() {
                        if let Err(loop_err) =
                            lb.record_and_check(ctx.canonical, ctx.prepared_args, soft_loop)
                        {
                            guard.complete(Err(loop_err.clone()));
                            return (Err(loop_err), false);
                        }
                    }
                    let start_epoch = self.cache.lock().map(|c| c.current_epoch()).unwrap_or(0);
                    let res = self
                        .dispatch_builtin(
                            ctx.canonical,
                            ctx.prepared_args,
                            ctx.cwd,
                            ctx.authority,
                            ctx.posture,
                            cancel_token,
                        )
                        .await;
                    if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                        drop(guard);
                        return (Err("Tool execution cancelled by user".to_string()), false);
                    }
                    if let Ok((ref val, denied)) = res {
                        if !denied {
                            if let Ok(mut c) = self.cache.lock() {
                                c.store_if_epoch(
                                    start_epoch,
                                    key.to_string(),
                                    target_resources.to_vec(),
                                    val.clone(),
                                );
                            }
                        }
                    }
                    guard.complete(res.clone());
                    return (res, false);
                }
                FlightSlot::Follower(rx) => {
                    let (awaited, timed_out) =
                        Self::await_coalesced_follower(rx, cancel_token).await;
                    if let Some(outcome) = awaited {
                        return (outcome, true);
                    }
                    if timed_out {
                        let res = self
                            .dispatch_builtin(
                                ctx.canonical,
                                ctx.prepared_args,
                                ctx.cwd,
                                ctx.authority,
                                ctx.posture,
                                cancel_token,
                            )
                            .await;
                        return (res, false);
                    }
                }
            }
        }
    }
}
