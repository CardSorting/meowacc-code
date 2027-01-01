// [LAYER: CORE]
use crate::core::engine::AgentEngine;
use crate::core::request_queue::PromptComposer;
use crate::domain::compaction::CompactionReport;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::ILlmProvider;
use crate::domain::prefix_and_manifest::PrefixFingerprint;
use crate::domain::pricing_and_taxonomy::ProviderTokenUsage;
use crate::domain::profiles::{AgentProfile, CiGateReceipt};
use crate::domain::types::meow_schedule::OrchestrationMetrics;
use crate::domain::types::messages::{Role, SessionMessage, ToolCall};
use crate::domain::types::progress::{
    EngineProgressPhase, EngineProgressStatus, ToolExecutionRecord,
};
use crate::domain::types::runtime::{
    AgentConfig, EngineTickOutcome, ExecutionAuthorityLevel, ExecutionPosture,
    SharedProgressListener,
};
use crate::domain::types::tick_result::EngineTickResult;
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::seatbelt_profile::{inspect_command_security, CommandSecurityVerdict};
use crate::plumbing::secret_redactor::DeterministicSecretRedactor;
use crate::plumbing::text_tokens::{canonical_tool_name, estimate_text_tokens};
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) enum CiGateRoundAction {
    Proceed,
    ContinueLoop,
    FailClosed(String),
}

/// Projects tool execution output into a lean, zero-loss LLM wire payload without modifying
/// `ToolExecutionRecord.output` (preserving full telemetry for UI streaming, receipts, and tests).
fn project_coding_tool_output_for_wire(tool_name: &str, raw: &Value) -> Value {
    if crate::plumbing::cua_context_budget::is_cua_wire_tool(tool_name) {
        return crate::plumbing::cua_context_budget::project_cua_tool_output_for_wire(
            tool_name, raw,
        );
    }
    let Some(obj) = raw.as_object() else {
        return raw.clone();
    };
    let mut t = obj.clone();
    if t.contains_key("relativePath") {
        t.remove("diff");
    }
    if t.get("diffTruncated") == Some(&Value::Bool(false)) {
        t.remove("diffTruncated");
    }
    if t.get("autoHealed") == Some(&Value::Bool(false)) {
        t.remove("autoHealed");
    }
    if t.get("escapeDriftCorrected") == Some(&Value::Null) {
        t.remove("escapeDriftCorrected");
    }
    if t.get("confidence").and_then(Value::as_f64) == Some(1.0) {
        t.remove("confidence");
    }
    if t.get("servedFromMemory") == Some(&Value::Bool(false)) {
        t.remove("servedFromMemory");
    }
    if t.get("success") == Some(&Value::Bool(true)) && t.len() > 1 {
        t.remove("success");
    }
    let canon = canonical_tool_name(tool_name);
    if canon == "run_command" {
        for key in [
            "paddedRoom",
            "sandboxBackend",
            "containerId",
            "isolationTier",
            "mountMode",
            "egressPolicy",
        ] {
            t.remove(key);
        }
        if t.get("stderr").and_then(Value::as_str).is_some_and(str::is_empty) {
            t.remove("stderr");
        }
        if t.get("stdout").and_then(Value::as_str).is_some_and(str::is_empty)
            && t.contains_key("stderr")
        {
            t.remove("stdout");
        }
    }
    Value::Object(t)
}

impl AgentEngine {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finalize_turn_exit(
        &self,
        on_progress: &Option<SharedProgressListener>,
        turn_activity_id: &str,
        cfg: &AgentConfig,
        turn_num: u64,
        frame_index: u64,
        effective_posture: ExecutionPosture,
        started_ms: u64,
        outcome: EngineTickOutcome,
        phase: EngineProgressPhase,
        status: EngineProgressStatus,
        progress_note: &str,
        response: String,
        active_model: String,
        is_fallback_model: bool,
        turn_route: Option<(Arc<dyn ILlmProvider>, String, String)>,
        composed_prompt: String,
        tool_results: Vec<ToolExecutionRecord>,
        tools_admitted: bool,
        accumulated_usage: ProviderTokenUsage,
        last_prefix_hash: String,
        last_prefix_status: String,
        snap_before: Option<String>,
        ci_gate: Option<CiGateReceipt>,
        orch: OrchestrationMetrics,
        last_compaction: Option<CompactionReport>,
    ) -> EngineTickResult {
        self.emit_progress_internal(
            on_progress,
            turn_activity_id,
            phase,
            status,
            progress_note,
            None,
            started_ms,
            None,
        );
        let dur = now_ms().saturating_sub(started_ms);
        let (r_prov, r_ep) = turn_route
            .as_ref()
            .map(|(_, p, e)| (p.as_str(), e.as_str()))
            .unwrap_or((&cfg.provider, &cfg.api_endpoint));
        let receipt = self.build_and_persist_turn_receipt(
            turn_num,
            frame_index,
            r_prov,
            r_ep,
            &active_model,
            effective_posture,
            outcome,
            dur,
            accumulated_usage,
            last_prefix_hash,
            last_prefix_status,
            snap_before,
            &tool_results,
            ci_gate,
            orch,
            last_compaction,
        );
        // Toss remaining raw ephemeral traces at turn boundary while keeping compact fast-digests
        // so subsequent turns start light without clogging RAM or triggering rapid recalls.
        if let Ok(mut sess) = self.session.lock() {
            let drain = sess.ephemeral_nursery_mut().drain_all_raw();
            let _ = sess.toss_ephemeral_tool_results(&drain);
        }
        EngineTickResult {
            frame_index,
            outcome,
            active_model,
            is_fallback_model,
            is_slash_command: false,
            composed_prompt,
            response,
            tool_results,
            safe_to_retry: Some(!tools_admitted),
            duration_ms: dur,
            receipt: Some(receipt),
        }
    }

    pub(crate) fn compose_round_prompt_and_prefix(
        &self,
        cfg: &AgentConfig,
        authority: ExecutionAuthorityLevel,
        effective_posture: ExecutionPosture,
    ) -> (Vec<Value>, Vec<SessionMessage>, String, String, String) {
        let openai_tools = self
            .tools
            .current_active_tool_schemas(self.forbid_swarm_delegation);
        let tool_defs_tokens =
            estimate_text_tokens(&Value::Array(openai_tools.clone()).to_string());
        let soul = Some(
            self.tools
                .skill_catalog
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .active_soul
                .clone(),
        );
        let active_profile = self.active_profile();
        let explicit_profile = self
            .profile_explicitly_selected
            .load(std::sync::atomic::Ordering::SeqCst);
        let spec = crate::domain::prompt_spec::SystemPromptSpec::for_turn_with_profile(
            cfg,
            authority,
            soul,
            Some(active_profile),
        )
        .with_explicit_profile(explicit_profile);
        let pinned_sys = self
            .pinned_system_prompt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let (mut messages_for_provider, composed_summary) = {
            let sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let mem = self.memory.lock().unwrap_or_else(|e| e.into_inner());
            PromptComposer::compose_with_posture(
                cfg,
                &self.workspace_root,
                &sess,
                &mem,
                tool_defs_tokens,
                &spec,
                effective_posture,
                pinned_sys.as_deref(),
            )
        };
        // Hysteresis-gated base64 screenshot pruning (keep 2 once >=5 accumulate) preserves
        // KV-cache prefixes across consecutive visual rounds instead of mutating every round.
        {
            let mut contents: Vec<String> = messages_for_provider
                .iter()
                .map(|m| m.content.clone())
                .collect();
            if crate::plumbing::cua_context_budget::prune_older_base64_screenshots_with_hysteresis(
                &mut contents,
                1,
                3,
            ) > 0
            {
                for (msg, updated) in messages_for_provider.iter_mut().zip(contents.into_iter()) {
                    msg.content = updated;
                }
            }
        }
        // Drain any live mid-run user steering overrides onto the tail of the session & provider prompt
        let steered = self.drain_live_steering();
        if !steered.is_empty() {
            let formatted = format!("[LIVE USER STEERING OVERRIDE]: {}", steered.join(" | "));
            {
                let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
                sess.add_message(SessionMessage::new(Role::User, formatted.clone()));
            }
            messages_for_provider.push(SessionMessage::new(Role::User, formatted));
        }
        // Append active Auto-Roll Phase anchor at the tail (never mutates pinned system prompt!)
        if let Some(anchor) = self
            .tools
            .auto_roll_plan
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|p| p.prompt_anchor_summary())
        {
            messages_for_provider.push(SessionMessage::new(Role::User, anchor));
        }
        // Mid-turn incremental CUA Session Bridge delta: propagates sibling CUA settlements &
        // verified facts across rounds without ever re-emitting already-seen epochs.
        {
            let cua_scope = self.tools.cua_scope_key();
            let last_cua_ep = self.last_cua_bridge_epoch.load(std::sync::atomic::Ordering::Relaxed);
            let cua_delta = self
                .tools
                .cua_session_bridge
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .format_context_delta(&cua_scope, &self.bot_id, last_cua_ep, 900);
            if let Some((new_ep, delta_text)) = cua_delta {
                self.last_cua_bridge_epoch
                    .store(new_ep, std::sync::atomic::Ordering::Relaxed);
                messages_for_provider.push(SessionMessage::new(Role::User, delta_text));
            }
        }
        // Append active CUA focus-trap escape directive ONLY when an urgent modal trap is live
        // (never inject shifting non-persisted fast-digest strips onto normal coding rounds, as
        // transient tail messages mutate array positions on the next round and bust KV caches!).
        if let Some(fast_digest) = {
            let sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
            if sess.ephemeral_nursery().active_focus_trap_directive().is_some() {
                sess.ephemeral_nursery().format_fast_digest_strip(700)
            } else {
                None
            }
        } {
            messages_for_provider.push(SessionMessage::new(Role::User, fast_digest));
        }
        if pinned_sys.is_none() {
            if let Some(sys_msg) = messages_for_provider
                .first()
                .filter(|m| m.role == Role::System)
            {
                *self
                    .pinned_system_prompt
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(sys_msg.content.clone());
            }
        }
        let sys_str = messages_for_provider
            .first()
            .map(|m| m.content.as_str())
            .unwrap_or("");
        let fp = PrefixFingerprint::from_wire_prefix(sys_str, &openai_tools);
        let prefix_hash = fp.combined_hash.clone();
        let prefix_status = self
            .prefix_tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_prefix(fp)
            .label();
        *self
            .last_prefix_status
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = prefix_status.clone();
        (
            openai_tools,
            messages_for_provider,
            prefix_hash,
            prefix_status,
            composed_summary,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn evaluate_post_mutation_ci_gate(
        &self,
        round: usize,
        max_rounds: usize,
        candidate_reply: &str,
        on_progress: &Option<SharedProgressListener>,
        started_ms: u64,
        dev_mutations_performed: bool,
        mutated_rel_paths: &[String],
        ci_gate_checked_after_mutation: &mut bool,
        ci_gate_failed_blocking: &mut bool,
        last_ci_receipt: &mut Option<CiGateReceipt>,
    ) -> CiGateRoundAction {
        let active_profile = self.active_profile();
        let is_scripted_without_custom_gate =
            !self.has_custom_ci_gate && self.provider_arc().provider_name() == "scripted";
        let is_workspace_custom = !AgentProfile::is_builtin_id(&active_profile.id);
        let explicit_profile = self
            .profile_explicitly_selected
            .load(std::sync::atomic::Ordering::SeqCst);
        let workspace_opted_into_joy = self.has_custom_ci_gate
            || !matches!(
                active_profile.methodology.as_str(),
                "meow-joy" | "heav3ns-joy"
            )
            || explicit_profile
            || is_workspace_custom
            || core_runtime()
                .probe_workspace_cached(&self.workspace_root)
                .joyzoning_detected;
        if !(active_profile.ci_gate.enabled
            && active_profile.ci_gate.trigger_on_dev_tasks
            && dev_mutations_performed
            && !*ci_gate_checked_after_mutation
            && !is_scripted_without_custom_gate
            && workspace_opted_into_joy)
        {
            return CiGateRoundAction::Proceed;
        }

        let gate_id = format!("ci-gate-r{round}");
        self.emit_progress_internal(
            on_progress,
            &gate_id,
            EngineProgressPhase::Verifying,
            EngineProgressStatus::Started,
            format!(
                "Running native MEOW-JOY CI gate (profile={}, theme={})",
                active_profile.id, active_profile.ci_gate.theme
            ),
            None,
            started_ms,
            None,
        );
        let use_scoped_gate =
            matches!(active_profile.ci_gate.phase.as_str(), "post-edit" | "delta")
                && !mutated_rel_paths.is_empty();
        let gate_receipt = if use_scoped_gate {
            self.ci_gate_runner.run_ci_gate_scoped(
                &self.workspace_root,
                &active_profile.ci_gate,
                mutated_rel_paths,
            )
        } else {
            self.ci_gate_runner
                .run_ci_gate(&self.workspace_root, &active_profile.ci_gate)
        };
        let gate_passed = gate_receipt.passed;
        let gate_status = if gate_passed {
            EngineProgressStatus::Completed
        } else {
            EngineProgressStatus::Failed
        };
        self.emit_progress_internal(
            on_progress,
            &gate_id,
            EngineProgressPhase::Verifying,
            gate_status,
            format!(
                "MEOW-JOY CI gate {}: {} blocking, {} advisory ({}ms)",
                if gate_passed { "PASSED" } else { "FAILED" },
                gate_receipt.blocking_count,
                gate_receipt.advisory_count,
                gate_receipt.duration_ms
            ),
            Some(gate_receipt.summary.clone()),
            started_ms,
            None,
        );
        *ci_gate_checked_after_mutation = true;
        *last_ci_receipt = Some(gate_receipt.clone());
        *ci_gate_failed_blocking = !gate_passed && active_profile.ci_gate.fail_closed;
        if *ci_gate_failed_blocking && round + 1 < max_rounds {
            let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
            sess.add_message(SessionMessage::new(Role::Assistant, candidate_reply));
            sess.add_message(SessionMessage::new(
                Role::User,
                format!(
                    "[MEOW-JOY CI GATE FAILED — exit={}, blocking={}]\n{}\n\nFix all blocking Joyzoning/Spider/Repo-Rot violations above before concluding (always use valid language comment syntax such as `// [LAYER: ...]` or `# [LAYER: ...]`, and re-run project tests after editing). Re-verify natively in-process using the `spider_check` or `meow_joy` tool (theme={}).",
                    gate_receipt.exit_code,
                    gate_receipt.blocking_count,
                    gate_receipt.summary,
                    active_profile.ci_gate.theme
                ),
            ));
            return CiGateRoundAction::ContinueLoop;
        }
        if *ci_gate_failed_blocking {
            let fail_response = format!(
                "{candidate_reply}\n\n[MEOW-JOY CI GATE FAILED — fail_closed=true, blocking={}]\n{}",
                gate_receipt.blocking_count, gate_receipt.summary
            );
            let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
            sess.add_message(SessionMessage::new(Role::Assistant, fail_response.clone()));
            return CiGateRoundAction::FailClosed(fail_response);
        }
        CiGateRoundAction::Proceed
    }

    pub(crate) fn build_scheduled_tool_calls(
        &self,
        tool_calls: &[ToolCall],
    ) -> (Vec<ScheduledToolCall>, Vec<String>) {
        let scheduled_calls: Vec<ScheduledToolCall> = tool_calls
            .iter()
            .map(|tc| {
                let (parsed_map, _) = self
                    .tools
                    .parser
                    .parse_raw_arguments(&tc.function.arguments);
                ScheduledToolCall {
                    id: tc.id.clone(),
                    name: tc.function.name.clone(),
                    args: Value::Object(parsed_map),
                }
            })
            .collect();
        let tool_desc: Vec<String> = scheduled_calls
            .iter()
            .map(|c| {
                let target = c
                    .args
                    .get("path")
                    .or_else(|| c.args.get("CommandLine"))
                    .or_else(|| c.args.get("command"))
                    .or_else(|| c.args.get("query"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if target.is_empty() {
                    c.name.clone()
                } else {
                    format!("{}: {}", c.name, target)
                }
            })
            .collect();
        (scheduled_calls, tool_desc)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_round_tool_results(
        &self,
        round: usize,
        tool_calls: &[ToolCall],
        records: Vec<ToolExecutionRecord>,
        all_tool_results: &mut Vec<ToolExecutionRecord>,
        dev_mutations_performed: &mut bool,
        ci_gate_checked_after_mutation: &mut bool,
        ci_gate_failed_blocking: &mut bool,
        mutated_rel_paths: &mut Vec<String>,
    ) {
        let liveness_intervention = self.evaluate_tool_round_liveness(round, &records);
        let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let mut gov = self
            .tools
            .governor
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut focus_escape_note: Option<String> = None;
        for (tc, mut rec) in tool_calls.iter().zip(records.into_iter()) {
            let is_skill_call =
                rec.name == "use_skill" || canonical_tool_name(&rec.name) == "use_skill";
            let (out_text, spill_id) = if is_skill_call {
                let raw = match &rec.output {
                    Value::String(s) => s.clone(),
                    other => serde_json::to_string_pretty(other)
                        .unwrap_or_else(|_| other.to_string()),
                };
                (DeterministicSecretRedactor::redact(&raw), None)
            } else {
                // Project tool outputs into compact zero-loss LLM wire form (strip UI-only `diff`
                // and nominal padded-room / default-false telemetry fields while keeping full
                // `rec.output` untouched for UI streaming, receipts, and tests).
                let wire_val = project_coding_tool_output_for_wire(&rec.name, &rec.output);
                let governed = gov.govern(&wire_val);
                if governed.was_truncated {
                    rec.output_limited = Some(true);
                }
                (governed.output_text, governed.spill_id)
            };

            // Avoid double-JSON-escaping structured non-truncated tool outputs on the wire.
            let output_json = if spill_id.is_none()
                && (out_text.starts_with('{') || out_text.starts_with('['))
            {
                serde_json::from_str::<Value>(&out_text).unwrap_or(Value::String(out_text))
            } else {
                Value::String(out_text)
            };
            let mut wire_payload = if rec.success {
                json!({ "success": true, "output": output_json })
            } else {
                json!({
                    "success": false,
                    "error": rec.error.clone().unwrap_or_else(|| "Tool execution failed".to_string()),
                    "output": output_json,
                })
            };
            if let Some(sid) = spill_id {
                wire_payload["spillId"] = json!(sid);
            }

            let wire_str = wire_payload.to_string();
            let scope_key = self.tools.cua_scope_key();
            let pathway_input = crate::core::ephemeral_pathways::TracePathwayInput {
                round: round as u64,
                tool_call_id: &tc.id,
                tool_name: &rec.name,
                args: rec.args.as_ref(),
                raw_output: &rec.output,
                wire_payload: &wire_payload,
                wire_bytes: wire_str.len(),
                succeeded: rec.success,
                scope_key: &scope_key,
            };
            let trace_outcome =
                crate::core::ephemeral_pathways::EphemeralPathwayOrchestrator::ingest_tool_trace(
                    &mut sess,
                    &pathway_input,
                    wire_str,
                );
            if let Some(ref dir) = trace_outcome.escape_directive {
                if dir.focus_escaped {
                    focus_escape_note = Some(format!(
                        "[FOCUS-TRAP ESCAPE DIRECTIVE] Keyboard focus escaped active {} '{}' (trapped controls: {}). {}",
                        dir.trap_kind, dir.trap_label, dir.trapped_element_count, dir.escape_hint
                    ));
                }
            }
            let canon_name = canonical_tool_name(&rec.name);
            let cmd_mutated = canon_name == "run_command"
                && rec
                    .args
                    .as_ref()
                    .and_then(|a| a.get("command").or_else(|| a.get("CommandLine")))
                    .and_then(Value::as_str)
                    .is_some_and(|cmd| {
                        matches!(
                            inspect_command_security(cmd),
                            CommandSecurityVerdict::WorkspaceMutating { .. }
                                | CommandSecurityVerdict::RequireApproval { .. }
                        )
                    });
            let joy_mutated = canon_name == "meow_joy"
                && rec
                    .args
                    .as_ref()
                    .and_then(|a| a.get("action").and_then(Value::as_str))
                    .is_some_and(|act| match act.trim().to_ascii_lowercase().as_str() {
                        "heal" => !rec
                            .args
                            .as_ref()
                            .and_then(|a| a.get("dryRun").and_then(Value::as_bool))
                            .unwrap_or(true),
                        "visual_render"
                        | "visual.render"
                        | "init"
                        | "skills_deploy"
                        | "skills.deploy"
                        | "pressure_deploy"
                        | "pressure.deploy"
                        | "trust_deploy"
                        | "trust.deploy"
                        | "trust_verify"
                        | "trust.verify"
                        | "trust_decide"
                        | "trust.decide" => true,
                        "trust_scan" | "trust.scan" => rec
                            .args
                            .as_ref()
                            .and_then(|a| a.get("save").and_then(Value::as_bool))
                            .unwrap_or(false),
                        "visual_sweep" | "visual.sweep" => rec
                            .args
                            .as_ref()
                            .and_then(|a| a.get("apply").and_then(Value::as_bool))
                            .unwrap_or(false),
                        _ => false,
                    });
            if rec.success
                && (AgentProfile::is_dev_mutation_tool(canon_name) || cmd_mutated || joy_mutated)
            {
                *dev_mutations_performed = true;
                *ci_gate_checked_after_mutation = false;
                *ci_gate_failed_blocking = false;
                if let Some(rel) = rec
                    .output
                    .get("relativePath")
                    .and_then(Value::as_str)
                    .or_else(|| {
                        rec.args
                            .as_ref()
                            .and_then(|a| a.get("path").or_else(|| a.get("target")))
                            .and_then(Value::as_str)
                    })
                {
                    let clean = rel.trim().trim_start_matches("./");
                    if !clean.is_empty()
                        && !clean.starts_with('/')
                        && !mutated_rel_paths.iter().any(|p| p == clean)
                    {
                        mutated_rel_paths.push(clean.to_string());
                    }
                }
            }
            all_tool_results.push(rec);
        }
        if let Some(hint) = liveness_intervention {
            sess.add_message(SessionMessage::new(Role::User, hint));
        }
        if let Some(note) = focus_escape_note {
            sess.add_message(SessionMessage::new(Role::User, note));
        }
        // Sweep short-lived ephemeral traces whose TTL elapsed (O(1) RAM + token reclamation).
        let _ = crate::core::ephemeral_pathways::EphemeralPathwayOrchestrator::sweep_round_expired(
            &mut sess,
            round as u64,
        );
        // Hysteresis-gated screenshot & CUA snapshot folding preserves KV-cache prefixes across
        // consecutive rounds while eliminating O(N^2) dead-media and dead-DOM accumulation.
        let _ = sess.prune_older_screenshots_hysteresis(1, 3);
        let _ = sess.fold_older_cua_snapshots_hysteresis(1, 3);
    }

    /// Emergency mid-turn context recovery when a provider returns `ErrorCategory::ContextOverflow`:
    /// resolves the live active model's real catalog window (never hard-clamped to 48K/140K),
    /// force-prunes screenshots & CUA snapshots, runs Stage 1 micro-compaction + Stage 2/3 forced
    /// compaction with tail-tool shrinking, re-injects scope compaction anchors, and verifies
    /// monotonic token reduction before retrying.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn emergency_recover_context_overflow(
        &self,
        cfg: &AgentConfig,
        active_provider: &str,
        active_model: &str,
        turn_num: u64,
        attempt: usize,
        on_progress: &Option<SharedProgressListener>,
        started_ms: u64,
    ) -> Option<CompactionReport> {
        let budget = self.effective_context_budget(
            cfg,
            active_provider,
            active_model,
            Some("low"),
            true,
        );
        let target_tokens = if attempt <= 1 {
            budget.emergency_target_tokens()
        } else {
            (budget.emergency_target_tokens() / 2).max(1_024)
        };
        let report = {
            let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let before_tokens =
                crate::domain::types::messages::estimate_messages_tokens(sess.messages());
            let _ = sess.prune_older_screenshots(1);
            let _ = sess.fold_older_cua_snapshots_hysteresis(1, 0);
            let pruned_tools = sess.micro_compact_historical_tools(1, 1_600);
            let mut rep = sess.compact_session(
                &self.compactor,
                &crate::domain::compaction::CompactionPolicy {
                    max_messages: Some(12),
                    max_input_tokens: Some(budget.available_input_tokens),
                    target_input_tokens: Some(target_tokens),
                    preserve_recent_turns: if attempt <= 1 { 2 } else { 1 },
                    force: true,
                    ..Default::default()
                },
            );
            rep.pruned_tool_outputs = rep.pruned_tool_outputs.saturating_add(pruned_tools);
            let after_tokens =
                crate::domain::types::messages::estimate_messages_tokens(sess.messages());
            if !rep.compacted && after_tokens < before_tokens {
                rep.compacted = true;
                rep.input_tokens = before_tokens;
                rep.output_tokens = after_tokens;
                rep.stage = Some("emergency_micro_prune".to_string());
            }
            if rep.compacted {
                rep.anchors_reinjected =
                    self.reinject_scope_compaction_anchors(&mut sess, turn_num);
            }
            rep
        };
        self.emit_progress_internal(
            on_progress,
            &format!("ctx-overflow-heal-{attempt}"),
            EngineProgressPhase::Planning,
            EngineProgressStatus::InProgress,
            format!(
                "Context window exceeded on {} ({}t window); auto-compacted snapshots & history ({}t -> {}t) and retrying round.",
                active_model, budget.context_window_tokens, report.input_tokens, report.output_tokens
            ),
            None,
            started_ms,
            None,
        );
        report.compacted.then_some(report)
    }

    /// Detects reasoning-only `max_tokens` cutoffs (including upstream proxies that normalize
    /// `finish_reason="length"` to `"stop"`) where the model exhausted its thinking budget before
    /// emitting a visible reply or tool call. Injects a concise bounded recovery nudge without
    /// polluting `sess.messages` with the truncated chain-of-thought monologue.
    pub(crate) fn maybe_recover_reasoning_truncation(
        &self,
        cfg: &AgentConfig,
        resp: &crate::domain::types::tick_result::ProviderResponse,
        round: usize,
        max_rounds: usize,
        truncation_recoveries: &mut usize,
    ) -> bool {
        if !resp.reasoning_only_fallback
            || !resp.tool_calls.is_empty()
            || *truncation_recoveries >= 2
            || round + 1 >= max_rounds
        {
            return false;
        }
        let fr_len = resp
            .finish_reason
            .as_deref()
            .is_some_and(|r| matches!(r, "length" | "max_tokens" | "MAX_TOKENS" | "incomplete"));
        let near_cap = resp.usage.as_ref().is_some_and(|u| {
            u.completion_tokens > 0 && u.completion_tokens * 100 >= cfg.max_output_tokens.max(512) * 85
        });
        let long_unclosed_thought = resp
            .reasoning_content
            .as_deref()
            .is_some_and(|r| r.len() >= 1_500);
        if !fr_len && !near_cap && !long_unclosed_thought {
            return false;
        }
        *truncation_recoveries = truncation_recoveries.saturating_add(1);
        let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
        sess.add_message(SessionMessage::new(
            Role::User,
            "[Output token limit reached during reasoning before emitting a tool call or final answer. Keep reasoning minimal and immediately issue the required tool call or concise final answer.]",
        ));
        true
    }
}
