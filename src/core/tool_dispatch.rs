// [LAYER: CORE]
//! Single and batched tool dispatch orchestration over `ToolRegistry`.
//! Phase implementations live in `src/core/tool_dispatch_phases.rs`.

use crate::core::tool_dispatch_phases::{CacheProbeOutcome, ToolDispatchCtx};
use crate::core::tool_governor::ToolExecutionCache;
use crate::core::tool_registry::ToolRegistry;
use crate::core::tool_resilience::check_spatial_coordinates;
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::runtime::{CancellationToken, ExecutionAuthorityLevel};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::text_tokens::canonical_tool_name;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Instant;

impl ToolRegistry {
    pub async fn execute_batch(
        &self,
        calls: &[ScheduledToolCall],
        cwd: &Path,
        authority: ExecutionAuthorityLevel,
        cancel_token: Option<&CancellationToken>,
    ) -> Vec<ToolExecutionRecord> {
        self.execute_batch_meow(calls, cwd, authority, cancel_token)
            .await
            .0
    }

    pub async fn execute_single(
        &self,
        call: &ScheduledToolCall,
        cwd: &Path,
        authority: ExecutionAuthorityLevel,
        cancel_token: Option<&CancellationToken>,
    ) -> ToolExecutionRecord {
        let started = Instant::now();
        let canonical = canonical_tool_name(&call.name);
        let Some(spec) = self.get_spec(canonical) else {
            let err_msg = format!("Tool '{}' not found in registry", call.name);
            return Self::failed_record(call, call.args.clone(), err_msg, None, started);
        };
        if self.is_tool_forbidden(spec.name, false) {
            let err_msg = format!(
                "ORCHESTRATION_TOOL_FORBIDDEN: Tool '{}' is disabled in this chat mode. Open a Project under Projects in the left sidebar to coordinate a team.",
                spec.name
            );
            return Self::failed_record(call, call.args.clone(), err_msg, Some(true), started);
        }
        self.unlock_tool_by_name(spec.name);
        let raw_args = if canonical == "xai_native" {
            crate::core::xai_tools::inject_inferred_xai_action(&call.name, &call.args)
        } else {
            call.args.clone()
        };
        let (prepared_args, validation) =
            self.parser.prepare_arguments(&raw_args, &spec.parameters);
        let prepared_val = Value::Object(prepared_args.clone());
        if !validation.valid {
            let err_msg = format!(
                "Tool '{}' argument schema validation failed: {}",
                canonical,
                validation.errors.join("; ")
            );
            return ToolExecutionRecord {
                name: call.name.clone(),
                call_id: Some(call.id.clone()),
                args: Some(prepared_val),
                output: json!({ "error": err_msg, "suggestions": validation.suggestions }),
                success: false,
                denied: None,
                output_limited: None,
                error: Some(err_msg),
                duration_ms: started.elapsed().as_millis() as u64,
            };
        }

        let posture = self.effective_posture_for(authority);
        let ctx = ToolDispatchCtx {
            call,
            canonical,
            is_mutating: spec.is_mutating,
            prepared_args: &prepared_args,
            prepared_val: &prepared_val,
            cwd,
            authority,
            posture,
            started,
        };

        if let Err(rec) = self.phase_authorize_posture(&ctx).await {
            return *rec;
        }
        if let Err(rec) = self.phase_verify_read_before_write(&ctx) {
            return *rec;
        }
        if let Err(rec) = self.phase_check_action_budget(&ctx) {
            return *rec;
        }
        if let Err(err) = check_spatial_coordinates(canonical, &prepared_args) {
            self.record_live_tool_telemetry(
                canonical,
                &call.id,
                spec.is_mutating,
                false,
                true,
                false,
                started.elapsed().as_millis() as u64,
                Some(&err),
            );
            return Self::failed_record(call, prepared_val, err, Some(true), started);
        }

        let mctx = self.phase_build_mutation_context(&ctx);
        let cacheable = !spec.is_mutating && ToolExecutionCache::is_cacheable(canonical);
        let soft_loop = authority.is_autonomous() || !spec.is_mutating;
        let cache_key = match self.phase_check_cache_and_loop_breaker(
            &ctx,
            &mctx,
            cacheable,
            soft_loop,
        ) {
            Ok(CacheProbeOutcome::Hit(record)) => return *record,
            Ok(CacheProbeOutcome::Miss(key)) => key,
            Err(rec) => return *rec,
        };

        if spec.is_mutating {
            self.coalescer.invalidate_paths(&mctx.target_resources);
            if let Ok(mut c) = self.cache.lock() {
                c.bump_epoch();
            }
        }

        let (dispatch_result, was_coalesced_follower) = self
            .phase_dispatch_coalesced(
                &ctx,
                cancel_token,
                cache_key.as_deref(),
                &mctx.target_resources,
                soft_loop,
            )
            .await;

        match dispatch_result {
            Ok((val, denied)) => {
                self.phase_finalize_success(&ctx, val, denied, was_coalesced_follower, &mctx)
            }
            Err(err_msg) => self.phase_finalize_error(&ctx, err_msg, &mctx),
        }
    }
}
