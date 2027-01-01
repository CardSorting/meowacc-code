// [LAYER: CORE]
//! Post-dispatch settlement & finalization helpers for `ToolRegistry::execute_single`.

use crate::core::tool_dispatch_phases::{ToolDispatchCtx, ToolMutationContext};
use crate::core::tool_governor::normalize_tracker_key;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::progress::ToolExecutionRecord;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::seatbelt_profile::{inspect_command_security, CommandSecurityVerdict};
use serde_json::{Map, Value};

impl ToolRegistry {
    fn settle_mutating_success(
        &self,
        ctx: &ToolDispatchCtx<'_>,
        val: &Value,
        denied: bool,
        mctx: &ToolMutationContext,
    ) -> (Option<String>, Option<String>) {
        if val.get("noOpElided").and_then(Value::as_bool).unwrap_or(false) {
            if let Ok(mut lb) = self.loop_breaker.lock() {
                lb.anti_thrash.record_noop_write_elided();
            }
            return (None, None);
        }
        self.coalescer.invalidate_paths(&mctx.target_resources);
        if let Ok(mut c) = self.cache.lock() {
            c.invalidate_paths(&mctx.target_resources);
        }
        if denied {
            return (None, None);
        }

        let tool_succeeded = val.get("success").and_then(Value::as_bool).unwrap_or(true);
        let mut mutated_workspace = false;
        let mut mutated_via_shell = false;
        if ctx.canonical == "run_command" {
            core_runtime().invalidate_all_workspace_caches();
            let cmd_mutates = ctx
                .prepared_args
                .get("command")
                .or_else(|| ctx.prepared_args.get("CommandLine"))
                .and_then(Value::as_str)
                .is_some_and(|cmd| {
                    matches!(
                        inspect_command_security(cmd),
                        CommandSecurityVerdict::WorkspaceMutating { .. }
                            | CommandSecurityVerdict::RequireApproval { .. }
                    )
                });
            if tool_succeeded && cmd_mutates {
                mutated_workspace = true;
                mutated_via_shell = true;
                self.titan_firewall.bump_workspace_epoch();
            }
        }

        let mut post_hashes = Vec::new();
        {
            let mut rt = lock_unpoison(&self.read_tracker);
            if ctx.canonical == "delete_file" {
                for p in &mctx.target_resources {
                    rt.remove_path(p);
                }
                mutated_workspace = tool_succeeded;
            } else if ctx.canonical == "move_file" {
                if let Some(src_str) = ctx.prepared_args.get("source").and_then(Value::as_str) {
                    rt.remove_path(&core_runtime().resolve_workspace_path(ctx.cwd, src_str));
                }
                if let Some(dst_str) = ctx.prepared_args.get("target").and_then(Value::as_str) {
                    rt.record_disk_file(
                        &core_runtime().resolve_workspace_path(ctx.cwd, dst_str),
                        true,
                    );
                }
                mutated_workspace = tool_succeeded;
            } else if ctx.canonical == "batch_replace_regex" {
                let dry = val.get("dryRun").and_then(Value::as_bool).unwrap_or(false);
                let matched = val.get("filesMatched").and_then(Value::as_u64).unwrap_or(0);
                mutated_workspace = tool_succeeded && !dry && matched > 0;
            } else if mctx.is_file_edit {
                for (idx, p) in mctx.target_resources.iter().enumerate() {
                    if p.exists() {
                        rt.record_disk_file(p, true);
                        if let (Some(post_h), Some(post_sh)) =
                            (rt.recorded_hash(p), rt.recorded_semantic_hash(p))
                        {
                            let pre_h = mctx.pre_mutation_hashes.get(idx).and_then(|(_, h, _)| *h);
                            let pre_sh = mctx.pre_mutation_hashes.get(idx).and_then(|(_, _, s)| *s);
                            post_hashes.push((
                                normalize_tracker_key(p),
                                pre_h,
                                post_h,
                                pre_sh,
                                post_sh,
                            ));
                        }
                    } else {
                        rt.remove_path(p);
                    }
                }
            }
        }

        let mut oscillation_err = None;
        let mut mutation_hint = None;
        if mctx.is_file_edit {
            if let Ok(mut lb) = self.loop_breaker.lock() {
                let any_content_changed = post_hashes
                    .iter()
                    .any(|(_, pre_h, post_h, _, _)| *pre_h != Some(*post_h));
                for (key, pre_h, post_h, pre_sh, post_sh) in post_hashes {
                    match lb
                        .anti_thrash
                        .record_post_mutation_hash(&key, pre_h, post_h, pre_sh, post_sh)
                    {
                        Ok(Some(h)) => mutation_hint = Some(h),
                        Ok(None) => {}
                        Err(err) => {
                            oscillation_err = Some(err);
                            break;
                        }
                    }
                }
                if tool_succeeded && oscillation_err.is_none() && any_content_changed {
                    lb.on_real_workspace_mutation(false);
                }
            }
        } else if mutated_workspace {
            if let Ok(mut lb) = self.loop_breaker.lock() {
                lb.on_real_workspace_mutation(mutated_via_shell);
            }
        }
        (mutation_hint, oscillation_err)
    }

    fn settle_view_file_success(
        &self,
        prepared_args: &Map<String, Value>,
        val: &mut Value,
        mctx: &ToolMutationContext,
    ) {
        let full = prepared_args.get("startLine").is_none()
            && prepared_args.get("endLine").is_none()
            && prepared_args.get("contentOffset").is_none();
        let served_from_mem = val
            .get("servedFromMemory")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        {
            let mut rt = lock_unpoison(&self.read_tracker);
            for p in &mctx.target_resources {
                if !(served_from_mem && rt.promote_full_read_if_fresh(p, full)) {
                    rt.record_disk_file(p, full);
                }
            }
        }
        if let Some((ref key, s_line, e_line)) = mctx.view_file_span {
            let hint_opt = if let Ok(mut lb) = self.loop_breaker.lock() {
                if !served_from_mem {
                    lb.anti_thrash.clear_read_tracking_for_path(key);
                }
                lb.anti_thrash.record_read_hint(key, s_line, e_line)
            } else {
                None
            };
            if served_from_mem {
                if let Some(hint) = hint_opt {
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert("unchangedSincePriorRead".to_string(), Value::Bool(true));
                        obj.insert("efficiencyHint".to_string(), Value::String(hint));
                    }
                }
            }
        }
    }

    /// Finalizes a successful tool dispatch (anti-thrash, attestation, telemetry, and record assembly).
    pub(crate) fn phase_finalize_success(
        &self,
        ctx: &ToolDispatchCtx<'_>,
        mut val: Value,
        denied: bool,
        was_coalesced_follower: bool,
        mctx: &ToolMutationContext,
    ) -> ToolExecutionRecord {
        let (mutation_hint, oscillation_err) = if ctx.is_mutating {
            self.settle_mutating_success(ctx, &val, denied, mctx)
        } else {
            if ctx.canonical == "view_file" && !denied && !was_coalesced_follower {
                self.settle_view_file_success(ctx.prepared_args, &mut val, mctx);
            }
            (None, None)
        };
        if let Some(ref hint) = mutation_hint {
            if let Some(obj) = val.as_object_mut() {
                obj.insert("efficiencyHint".to_string(), Value::String(hint.clone()));
            }
        }
        if let Some(osc_msg) = oscillation_err {
            return Self::failed_record(
                ctx.call,
                ctx.prepared_val.clone(),
                osc_msg,
                None,
                ctx.started,
            );
        }
        self.record_arbiter_tool_attestation(ctx.canonical, ctx.prepared_args, &val, denied);
        let cua_refused = val.get("ok").and_then(Value::as_bool) == Some(false)
            && matches!(
                val.get("effect").and_then(Value::as_str),
                Some("refused" | "ownership_rejected" | "reconciliation_required")
            );
        let tool_ok = !denied
            && !cua_refused
            && val.get("success").and_then(Value::as_bool).unwrap_or(true);
        let structured_err = if denied {
            Some("Permission denied for this operation".to_string())
        } else if cua_refused {
            let code = val
                .pointer("/error/code")
                .or_else(|| val.get("code"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let msg = val
                .pointer("/error/message")
                .or_else(|| val.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("Operation refused");
            Some(if code.is_empty() {
                msg.to_string()
            } else {
                format!("{code}: {msg}")
            })
        } else {
            None
        };
        let elapsed_ms = ctx.started.elapsed().as_millis() as u64;
        if ctx.is_mutating || denied || cua_refused {
            let err_note = if denied {
                Some("permission_denied")
            } else if let Some(ref e) = structured_err {
                Some(e.as_str())
            } else if !tool_ok {
                val.get("error").and_then(Value::as_str)
            } else {
                None
            };
            self.record_live_tool_telemetry(
                ctx.canonical,
                &ctx.call.id,
                ctx.is_mutating,
                tool_ok,
                denied,
                ctx.is_mutating && !denied && !cua_refused,
                elapsed_ms,
                err_note,
            );
        }
        if let Ok(mut lb) = self.loop_breaker.lock() {
            lb.record_tool_outcome(ctx.canonical, ctx.prepared_args, tool_ok);
        }
        ToolExecutionRecord {
            name: ctx.call.name.clone(),
            call_id: Some(ctx.call.id.clone()),
            args: Some(ctx.prepared_val.clone()),
            output: val,
            success: tool_ok,
            denied: if denied { Some(true) } else { None },
            output_limited: None,
            error: structured_err,
            duration_ms: elapsed_ms,
        }
    }

    /// Finalizes a failed tool dispatch (cache invalidation, failed-edit hint, and telemetry).
    pub(crate) fn phase_finalize_error(
        &self,
        ctx: &ToolDispatchCtx<'_>,
        mut err_msg: String,
        mctx: &ToolMutationContext,
    ) -> ToolExecutionRecord {
        if let Ok(mut lb) = self.loop_breaker.lock() {
            lb.record_tool_outcome(ctx.canonical, ctx.prepared_args, false);
        }
        if ctx.is_mutating {
            self.coalescer.invalidate_paths(&mctx.target_resources);
            if let Ok(mut c) = self.cache.lock() {
                c.invalidate_paths(&mctx.target_resources);
            }
            if mctx.is_file_edit {
                if let Ok(mut lb) = self.loop_breaker.lock() {
                    if let Some((key, _, _)) = mctx.pre_mutation_hashes.first() {
                        if let Some(hint) = lb.anti_thrash.record_failed_edit(key) {
                            err_msg.push('\n');
                            err_msg.push_str(&hint);
                        }
                    }
                }
            }
            self.record_live_tool_telemetry(
                ctx.canonical,
                &ctx.call.id,
                true,
                false,
                false,
                true,
                ctx.started.elapsed().as_millis() as u64,
                Some(&err_msg),
            );
        }
        Self::failed_record(
            ctx.call,
            ctx.prepared_val.clone(),
            err_msg,
            None,
            ctx.started,
        )
    }
}
