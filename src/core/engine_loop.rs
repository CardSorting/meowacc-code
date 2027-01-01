// [LAYER: CORE]
use crate::core::engine::AgentEngine;
use crate::core::engine_loop_helpers::CiGateRoundAction;
use crate::domain::compaction::CompactionPolicy;
use crate::domain::interfaces::ILlmProvider;
use crate::domain::pricing_and_taxonomy::{ProviderTokenUsage, CREDENTIAL_REJECTED_UNSENT_CODE};
use crate::domain::profiles::CiGateReceipt;
use crate::domain::types::meow_schedule::OrchestrationMetrics;
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::progress::{
    EngineProgressMetadata, EngineProgressPhase, EngineProgressStatus, ToolExecutionRecord,
};
use crate::domain::types::runtime::{
    AgentConfig, EngineTickInput, EngineTickOutcome, ExecutionAuthorityLevel, ExecutionPosture,
};
use crate::domain::types::tick_result::{EngineTickResult, ProviderError, ProviderRequest};
use crate::plumbing::hash_and_math::now_ms;
use std::sync::Arc;

impl AgentEngine {
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn run_tick_rounds(
        &self,
        input: EngineTickInput,
        cfg: &AgentConfig,
        turn_num: u64,
        frame_index: u64,
        effective_posture: ExecutionPosture,
        authority: ExecutionAuthorityLevel,
        snap_before: Option<String>,
        pre_cas_ms: u64,
        started_ms: u64,
        turn_activity_id: &str,
        max_rounds: usize,
        mut active_model: String,
        mut is_fallback_model: bool,
        mut turn_route: Option<(Arc<dyn ILlmProvider>, String, String)>,
        mut all_tool_results: Vec<ToolExecutionRecord>,
        mut tools_admitted: bool,
        mut last_composed_summary: String,
        mut final_response: String,
        mut accumulated_usage: ProviderTokenUsage,
        mut last_prefix_hash: String,
        mut last_prefix_status: String,
        mut completed_with_assistant_reply: bool,
    ) -> EngineTickResult {
        let mut dev_mutations_performed = false;
        let mut mutated_rel_paths: Vec<String> = Vec::new();
        let mut ci_gate_checked_after_mutation = false;
        let mut ci_gate_failed_blocking = false;
        let mut last_ci_receipt: Option<CiGateReceipt> = None;
        let mut last_compaction: Option<crate::domain::compaction::CompactionReport> = None;
        let mut compactions_this_turn: usize = 0;
        let mut overflow_recoveries: usize = 0;
        let mut attempted_failover_providers: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        let mut orch = OrchestrationMetrics {
            cas_ms: pre_cas_ms,
            ..Default::default()
        };
        let mut round_dispatch_start = std::time::Instant::now();
        let mut truncation_recoveries: usize = 0;
        // Unlock prompt-requested deferred tools ONCE before the round loop so round 1+
        // never re-touches keywords and evicts tools unlocked explicitly via `tool_search`.
        {
            let before: Vec<&str> = self
                .tools
                .unlocked_tools
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .copied()
                .collect();
            let _ = self
                .tools
                .select_tool_schemas_for(&input.prompt, self.forbid_swarm_delegation);
            let after: Vec<&str> = self
                .tools
                .unlocked_tools
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .copied()
                .collect();
            if after != before {
                self.prefix_tracker
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .declare_repin("tool_schema_unlock");
            }
        }
        for round in 0..max_rounds {
            if input
                .cancel_token
                .as_ref()
                .map(|t| t.is_cancelled())
                .unwrap_or(false)
            {
                let msg = "Turn cancelled by user.".to_string();
                {
                    let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
                    Self::heal_dangling_tools(&mut sess, "[Turn cancelled by user]");
                }
                return self.finalize_turn_exit(
                    &input.on_progress,
                    turn_activity_id,
                    cfg,
                    turn_num,
                    frame_index,
                    effective_posture,
                    started_ms,
                    EngineTickOutcome::Cancelled,
                    EngineProgressPhase::Cancelled,
                    EngineProgressStatus::Cancelled,
                    &msg,
                    msg.clone(),
                    active_model,
                    is_fallback_model,
                    turn_route,
                    last_composed_summary,
                    all_tool_results,
                    tools_admitted,
                    accumulated_usage,
                    last_prefix_hash,
                    last_prefix_status,
                    snap_before,
                    None,
                    orch,
                    last_compaction,
                );
            }

            if round > 0 && input.should_defer.as_ref().map(|f| f()).unwrap_or(false) {
                let msg = "Turn deferred between tool rounds.".to_string();
                {
                    let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
                    Self::heal_dangling_tools(&mut sess, "[Turn deferred between tool rounds]");
                }
                return self.finalize_turn_exit(
                    &input.on_progress,
                    turn_activity_id,
                    cfg,
                    turn_num,
                    frame_index,
                    effective_posture,
                    started_ms,
                    EngineTickOutcome::Deferred,
                    EngineProgressPhase::Deferred,
                    EngineProgressStatus::Deferred,
                    &msg,
                    msg.clone(),
                    active_model,
                    is_fallback_model,
                    turn_route,
                    last_composed_summary,
                    all_tool_results,
                    tools_admitted,
                    accumulated_usage,
                    last_prefix_hash,
                    last_prefix_status,
                    snap_before,
                    None,
                    orch,
                    last_compaction,
                );
            }

            // Mid-turn 4-stage model-aware context compaction (catalog-resolved window, zero 140K
            // hard-clamp, circuit-breaker bounded, and scope-anchor preserving).
            if round > 0 {
                let live_prov = turn_route
                    .as_ref()
                    .map(|(_, p, _)| p.as_str())
                    .unwrap_or(&cfg.provider);
                if let Some(report) = self.maybe_compact_mid_turn(
                    cfg,
                    live_prov,
                    &active_model,
                    turn_num,
                    &mut compactions_this_turn,
                ) {
                    last_compaction = Some(report);
                }
            }

            let (openai_tools, messages_for_provider, prefix_hash, prefix_status, composed_summary) =
                self.compose_round_prompt_and_prefix(cfg, authority, effective_posture);
            last_prefix_hash = prefix_hash;
            last_prefix_status = prefix_status;
            last_composed_summary = composed_summary;

            let round_dispatch_ms = if round == 0 {
                now_ms()
                    .saturating_sub(started_ms)
                    .saturating_sub(pre_cas_ms)
                    .max(round_dispatch_start.elapsed().as_millis() as u64)
            } else {
                round_dispatch_start.elapsed().as_millis() as u64
            };
            orch.record_dispatch_ms(round_dispatch_ms);

            let llm_started = std::time::Instant::now();
            orch.llm_rounds = orch.llm_rounds.saturating_add(1);
            // Pre-flight Dead-Key Loop Breaker: never send a known-quarantined key over the wire.
            let mut active_cfg = if turn_route.is_some() {
                self.config_snapshot()
            } else {
                cfg.clone()
            };
            if turn_route.is_none() {
                if let Some(ref raw_k) = active_cfg.api_key.clone() {
                    let slot = crate::domain::types::provider_registry::lookup_provider_descriptor(&active_cfg.provider)
                        .map(|d| d.secret_slot)
                        .unwrap_or(active_cfg.provider.as_str());
                    if Self::key_health_store().quarantined_entry(slot, raw_k).is_some() {
                        let _ = self.evict_dead_key_in_memory(slot, raw_k);
                        active_cfg = self.config_snapshot();
                    }
                }
            }
            let round_llm_cfg = &active_cfg;
            let llm_res = self
                .complete_round_with_backoff(
                    round_llm_cfg,
                    round,
                    max_rounds,
                    tools_admitted,
                    &mut active_model,
                    &mut is_fallback_model,
                    &mut turn_route,
                    &mut attempted_failover_providers,
                    &messages_for_provider,
                    &openai_tools,
                    &input.cancel_token,
                    &input.on_progress,
                    started_ms,
                    &mut orch,
                )
                .await;
            let round_llm_ms = llm_started.elapsed().as_millis() as u64;
            let (obs_ttft, obs_stream, obs_rtt, obs_streaming) = match &llm_res {
                Ok(r) => (
                    r.ttft_ms,
                    r.provider_stream_ms,
                    r.network_rtt_ms,
                    r.streaming,
                ),
                Err(_) => (None, None, None, None),
            };
            orch.record_provider_round_timing(
                round_llm_ms,
                obs_ttft,
                obs_stream,
                obs_rtt,
                obs_streaming,
            );
            let resp = match llm_res {
                Ok(r) => r,
                Err((ProviderError::Cancelled, _)) => {
                    let msg = "Turn cancelled by user.".to_string();
                    {
                        let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
                        Self::heal_dangling_tools(&mut sess, "[Turn cancelled by user]");
                    }
                    return self.finalize_turn_exit(
                        &input.on_progress,
                        turn_activity_id,
                        cfg,
                        turn_num,
                        frame_index,
                        effective_posture,
                        started_ms,
                        EngineTickOutcome::Cancelled,
                        EngineProgressPhase::Cancelled,
                        EngineProgressStatus::Cancelled,
                        &msg,
                        msg.clone(),
                        active_model,
                        is_fallback_model,
                        turn_route,
                        last_composed_summary,
                        all_tool_results,
                        tools_admitted,
                        accumulated_usage,
                        last_prefix_hash,
                        last_prefix_status,
                        snap_before,
                        None,
                        orch,
                        last_compaction,
                    );
                }
                Err((err, envelope)) => {
                    // Self-healing mid-turn ContextOverflow recovery (HTTP 400/413/streamed overflow):
                    let is_ctx_overflow = envelope.as_ref().is_some_and(|e| {
                        e.category == crate::domain::pricing_and_taxonomy::ErrorCategory::ContextOverflow
                    });
                    if is_ctx_overflow && overflow_recoveries < 2 && round + 1 < max_rounds {
                        overflow_recoveries += 1;
                        let live_prov = turn_route
                            .as_ref()
                            .map(|(_, p, _)| p.as_str())
                            .unwrap_or(&cfg.provider);
                        if let Some(rep) = self.emergency_recover_context_overflow(
                            cfg,
                            live_prov,
                            &active_model,
                            turn_num,
                            overflow_recoveries,
                            &input.on_progress,
                            started_ms,
                        ) {
                            last_compaction = Some(rep);
                            continue;
                        }
                    }
                    let is_unsent_auth = envelope.as_ref().and_then(|e| e.code.as_deref())
                        == Some(CREDENTIAL_REJECTED_UNSENT_CODE);
                    let mut evicted_note = String::new();
                    if is_unsent_auth {
                        let slot = crate::domain::types::provider_registry::lookup_provider_descriptor(&round_llm_cfg.provider)
                            .map(|d| d.secret_slot)
                            .unwrap_or(round_llm_cfg.provider.as_str());
                        if let Some(ref raw_k) = round_llm_cfg.api_key {
                            let reason = envelope
                                .as_ref()
                                .map(|e| e.message.as_str())
                                .unwrap_or("401 Unauthorized");
                            let _ = Self::key_health_store().record_dead_key(slot, raw_k, reason, Some(401));
                            if self.evict_dead_key_in_memory(slot, raw_k) {
                                let preview = crate::plumbing::text_tokens::mask_secret_preview(raw_k);
                                evicted_note = if slot == "openai" && Self::default_account_store().has_active_account() {
                                    format!(" | Auto-evicted dead key ({preview}); next turn will use connected ChatGPT OAuth ('openai-codex').")
                                } else if slot == "xai" && Self::default_xai_account_store().has_active_account() {
                                    format!(" | Auto-evicted dead key ({preview}); next turn will use connected xAI Grok OAuth ('xai-auth').")
                                } else {
                                    format!(" | Auto-evicted dead key ({preview}) from runtime so subsequent turns do not loop; run `heav3ns-micro config sweep-keys --apply` to clean config.json.")
                                };
                            }
                        }
                    }
                    if is_unsent_auth && !tools_admitted {
                        let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
                        sess.truncate_active_messages(1);
                    } else {
                        let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
                        Self::heal_dangling_tools(&mut sess, "[Turn halted due to provider error]");
                    }
                    let err_str = if let Some(env) = envelope {
                        let code_tag = env
                            .code
                            .as_deref()
                            .map(|c| format!("[{c}] "))
                            .unwrap_or_default();
                        format!("{code_tag}{} — {}{evicted_note}", env.message, env.remediation)
                    } else {
                        format!("{err}{evicted_note}")
                    };
                    return self.finalize_turn_exit(
                        &input.on_progress,
                        turn_activity_id,
                        cfg,
                        turn_num,
                        frame_index,
                        effective_posture,
                        started_ms,
                        EngineTickOutcome::Failed,
                        EngineProgressPhase::Failed,
                        EngineProgressStatus::Failed,
                        &err_str,
                        err_str.clone(),
                        active_model,
                        is_fallback_model,
                        turn_route,
                        last_composed_summary,
                        all_tool_results,
                        tools_admitted,
                        accumulated_usage,
                        last_prefix_hash,
                        last_prefix_status,
                        snap_before,
                        None,
                        orch,
                        last_compaction,
                    );
                }
            };

            let req_for_usage = ProviderRequest {
                model: active_model.clone(),
                messages: messages_for_provider,
                tools: openai_tools,
                max_tokens: cfg.max_output_tokens,
                temperature: cfg.temperature,
                reasoning_effort: cfg.reasoning_effort.clone(),
                prompt_cache_key: Some(self.session_cache_key()),
            };
            let (u_prov, u_ep) = turn_route
                .as_ref()
                .map(|(_, p, e)| (p.as_str(), e.as_str()))
                .unwrap_or((&cfg.provider, &cfg.api_endpoint));
            let prev_round_cost = accumulated_usage.accumulated_round_cost_usd.unwrap_or(0.0);
            if let Some(ref u) = resp.usage {
                if u.is_exact && u.prompt_tokens >= 256 {
                    let est_in = crate::domain::types::messages::estimate_messages_tokens(
                        &req_for_usage.messages,
                    ) + crate::plumbing::text_tokens::estimate_text_tokens(
                        &serde_json::to_string(&req_for_usage.tools).unwrap_or_default(),
                    );
                    self.failover_state
                        .record_token_calibration(est_in, u.prompt_tokens);
                }
            }
            Self::accumulate_usage_with_billing(
                &mut accumulated_usage,
                u_prov,
                &active_model,
                u_ep,
                &req_for_usage,
                &resp,
            );
            let delta_usd = accumulated_usage
                .accumulated_round_cost_usd
                .unwrap_or(prev_round_cost)
                - prev_round_cost;
            if delta_usd > 0.0 {
                self.failover_state.record_metered_usd(delta_usd);
            }

            if resp.tool_calls.is_empty() {
                if self.maybe_recover_reasoning_truncation(cfg, &resp, round, max_rounds, &mut truncation_recoveries) {
                    continue;
                }
                let candidate_reply = resp.content.unwrap_or_default();
                match self.evaluate_post_mutation_ci_gate(
                    round,
                    max_rounds,
                    &candidate_reply,
                    &input.on_progress,
                    started_ms,
                    dev_mutations_performed,
                    &mutated_rel_paths,
                    &mut ci_gate_checked_after_mutation,
                    &mut ci_gate_failed_blocking,
                    &mut last_ci_receipt,
                ) {
                    CiGateRoundAction::ContinueLoop => continue,
                    CiGateRoundAction::FailClosed(fail_resp) => {
                        final_response = fail_resp;
                        completed_with_assistant_reply = true;
                        break;
                    }
                    CiGateRoundAction::Proceed => {}
                }

                final_response = candidate_reply;
                completed_with_assistant_reply = true;
                let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
                sess.add_message(SessionMessage::new(Role::Assistant, final_response.clone()));
                if sess.messages().len() > cfg.max_turns {
                    let report = sess.compact_session(
                        &self.compactor,
                        &CompactionPolicy {
                            max_messages: Some(cfg.max_turns),
                            preserve_recent_turns: 4,
                            ..Default::default()
                        },
                    );
                    if report.compacted {
                        last_compaction = Some(report);
                    }
                }
                break;
            }

            tools_admitted = true;
            {
                let mut assistant_msg =
                    SessionMessage::new(Role::Assistant, resp.content.clone().unwrap_or_default());
                assistant_msg.tool_calls = Some(resp.tool_calls.clone());
                assistant_msg.reasoning_content = resp.reasoning_content.clone();
                self.session
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .add_message(assistant_msg);
            }

            let (scheduled_calls, tool_desc) = self.build_scheduled_tool_calls(&resp.tool_calls);
            let batch_id = format!("tools-r{round}");
            self.emit_progress_internal(
                &input.on_progress,
                &batch_id,
                EngineProgressPhase::Tool,
                EngineProgressStatus::Started,
                tool_desc.join("; "),
                None,
                started_ms,
                Some(EngineProgressMetadata {
                    source: Some("scheduler".to_string()),
                    scope: Some("step".to_string()),
                    attempt: Some(1),
                    item_type: Some("tool".to_string()),
                    completed_steps: Some(0),
                    total_steps: Some(scheduled_calls.len()),
                    ..Default::default()
                }),
            );

            let before_batch: Vec<&str> = self
                .tools
                .unlocked_tools
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .copied()
                .collect();
            let step_cb = |done: usize, total: usize, rec: &ToolExecutionRecord| {
                let label = if rec.success {
                    format!("{} (done)", rec.name)
                } else if let Some(ref e) = rec.error {
                    let brief: String = crate::core::orchestration_activity_log::compact_activity_text(e)
                        .chars()
                        .take(96)
                        .collect();
                    format!("{} (failed: {brief})", rec.name)
                } else {
                    format!("{} (failed)", rec.name)
                };
                self.emit_progress_internal(
                    &input.on_progress,
                    &batch_id,
                    EngineProgressPhase::Tool,
                    EngineProgressStatus::InProgress,
                    label,
                    None,
                    started_ms,
                    Some(EngineProgressMetadata {
                        source: Some("meow_scheduler".to_string()),
                        scope: Some("step".to_string()),
                        attempt: Some(1),
                        item_type: Some("tool".to_string()),
                        completed_steps: Some(done),
                        total_steps: Some(total),
                        ..Default::default()
                    }),
                );
            };
            let approval_before = self.tools.turn_approval_wait_ms();
            let batch_started = std::time::Instant::now();
            let tool_summary_label: String = tool_desc.join("; ").chars().take(120).collect();
            let (records, batch_max_par, batch_coalesced) = {
                let mut batch_fut = Box::pin(self.execute_turn_tool_batch(
                    &scheduled_calls,
                    authority,
                    input.cancel_token.as_ref(),
                    Some(&step_cb),
                ));
                loop {
                    tokio::select! {
                        biased;
                        out = &mut batch_fut => break out,
                        _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {
                            if input.on_progress.is_some() {
                                let secs = batch_started.elapsed().as_secs();
                                self.emit_progress_internal(
                                    &input.on_progress,
                                    &batch_id,
                                    EngineProgressPhase::Tool,
                                    EngineProgressStatus::InProgress,
                                    format!("Running {tool_summary_label} ({secs}s elapsed)…"),
                                    None,
                                    started_ms,
                                    Some(EngineProgressMetadata {
                                        source: Some("scheduler_heartbeat".to_string()),
                                        scope: Some("step".to_string()),
                                        item_type: Some("tool".to_string()),
                                        total_steps: Some(scheduled_calls.len()),
                                        ..Default::default()
                                    }),
                                );
                            }
                        }
                    }
                }
            };
            let batch_elapsed_ms = batch_started.elapsed().as_millis() as u64;
            let batch_approval_ms = self
                .tools
                .turn_approval_wait_ms()
                .saturating_sub(approval_before)
                .min(batch_elapsed_ms);
            orch.approval_wait_ms = orch.approval_wait_ms.saturating_add(batch_approval_ms);
            orch.tool_exec_ms = orch
                .tool_exec_ms
                .saturating_add(batch_elapsed_ms.saturating_sub(batch_approval_ms));
            if batch_max_par >= 2 {
                orch.parallel_tool_rounds = orch.parallel_tool_rounds.saturating_add(1);
            }
            if batch_max_par > orch.max_parallel_tools {
                orch.max_parallel_tools = batch_max_par;
            }
            orch.coalesced_reads = orch.coalesced_reads.saturating_add(batch_coalesced);
            let after_batch: Vec<&str> = self
                .tools
                .unlocked_tools
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .copied()
                .collect();
            if after_batch != before_batch {
                self.prefix_tracker
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .declare_repin("tool_schema_unlock");
            }

            self.record_round_tool_results(
                round,
                &resp.tool_calls,
                records,
                &mut all_tool_results,
                &mut dev_mutations_performed,
                &mut ci_gate_checked_after_mutation,
                &mut ci_gate_failed_blocking,
                &mut mutated_rel_paths,
            );

            self.emit_tool_batch_completed_progress(
                &input.on_progress,
                &batch_id,
                &all_tool_results,
                resp.tool_calls.len(),
                started_ms,
            );
            round_dispatch_start = std::time::Instant::now();
        }

        let cancelled = !completed_with_assistant_reply
            && input
                .cancel_token
                .as_ref()
                .is_some_and(|t| t.is_cancelled());
        if cancelled {
            final_response = "Turn cancelled by user.".to_string();
        } else if final_response.trim().is_empty() {
            final_response = if !all_tool_results.is_empty() {
                let success_count = all_tool_results.iter().filter(|r| r.success).count();
                let tool_names: Vec<String> =
                    all_tool_results.iter().map(|r| r.name.clone()).collect();
                format!(
                    "Completed {} tool action(s) successfully: {}.",
                    success_count,
                    tool_names.join(", ")
                )
            } else {
                "Turn completed with no text response from model.".to_string()
            };
        }
        if !completed_with_assistant_reply {
            Self::heal_dangling_tools(
                &mut self.session.lock().unwrap_or_else(|e| e.into_inner()),
                if cancelled {
                    "[Turn cancelled by user]"
                } else {
                    &final_response
                },
            );
        }
        let (outcome, phase, status, note) = if cancelled {
            (
                EngineTickOutcome::Cancelled,
                EngineProgressPhase::Cancelled,
                EngineProgressStatus::Cancelled,
                "Turn cancelled by user.",
            )
        } else if ci_gate_failed_blocking {
            (
                EngineTickOutcome::Failed,
                EngineProgressPhase::Failed,
                EngineProgressStatus::Failed,
                "MEOW-JOY CI gate failed (fail_closed=true)",
            )
        } else {
            (
                EngineTickOutcome::Completed,
                EngineProgressPhase::Completed,
                EngineProgressStatus::Completed,
                "Turn completed",
            )
        };
        self.finalize_turn_exit(
            &input.on_progress,
            turn_activity_id,
            cfg,
            turn_num,
            frame_index,
            effective_posture,
            started_ms,
            outcome,
            phase,
            status,
            note,
            final_response,
            active_model,
            is_fallback_model,
            turn_route,
            last_composed_summary,
            all_tool_results,
            tools_admitted,
            accumulated_usage,
            last_prefix_hash,
            last_prefix_status,
            snap_before,
            last_ci_receipt,
            orch,
            last_compaction,
        )
    }

    /// Evicts a quarantined/dead API key from in-memory `AgentConfig` (`api_key` & `provider_keys`)
    /// and rebuilds the active `ILlmProvider` without that dead key so subsequent turns/jobs
    /// NEVER loop on the same rejected credential (and `openai` can seamlessly fall back to
    /// connected ChatGPT OAuth when `api_key` is cleared).
    pub fn evict_dead_key_in_memory(&self, slot: &str, dead_raw_key: &str) -> bool {
        let clean_slot = slot.trim().to_ascii_lowercase();
        let target_fp = crate::plumbing::secret_fingerprint::fingerprint_secret(dead_raw_key);
        if clean_slot.is_empty() || target_fp.is_empty() {
            return false;
        }
        let mut cfg = self.config.lock().unwrap_or_else(|e| e.into_inner());
        let mut evicted_active = false;
        let mut changed = false;

        let active_slot = crate::domain::types::provider_registry::lookup_provider_descriptor(&cfg.provider)
            .map(|d| d.secret_slot.to_ascii_lowercase())
            .unwrap_or_else(|| cfg.provider.trim().to_ascii_lowercase());

        if let Some(existing) = cfg.provider_keys.get(&clean_slot).cloned() {
            if crate::plumbing::secret_fingerprint::fingerprint_secret(&existing) == target_fp {
                cfg.provider_keys.remove(&clean_slot);
                changed = true;
                if active_slot == clean_slot {
                    evicted_active = true;
                }
            }
        }
        if active_slot == clean_slot {
            if let Some(existing) = cfg.api_key.clone() {
                if crate::plumbing::secret_fingerprint::fingerprint_secret(&existing) == target_fp {
                    cfg.api_key = None;
                    changed = true;
                    evicted_active = true;
                }
            }
        }
        let rebuild_args = evicted_active.then(|| {
            (
                cfg.provider.clone(),
                cfg.api_endpoint.clone(),
                cfg.wire_dialect.clone(),
                cfg.provider_timeout_ms,
                cfg.api_key.clone(),
            )
        });
        drop(cfg);

        if let Some((prov, ep, dialect, timeout_ms, remaining_key)) = rebuild_args {
            let parsed_dialect = dialect
                .as_deref()
                .and_then(crate::domain::types::provider_registry::WireDialect::parse_override);
            let rebuilt = crate::domain::interfaces::runtime_port::core_runtime()
                .create_http_provider(prov, ep, remaining_key, timeout_ms, parsed_dialect, false);
            *self.provider.lock().unwrap_or_else(|e| e.into_inner()) = rebuilt;
        }
        changed
    }

    /// Evicts any key already present in `key_health_store()` from the active slot in memory.
    /// Returns the masked preview of an evicted key if one was purged.
    pub fn sweep_quarantined_active_key(&self) -> Option<String> {
        let cfg = self.config_snapshot();
        let slot = crate::domain::types::provider_registry::lookup_provider_descriptor(&cfg.provider)
            .map(|d| d.secret_slot.to_string())
            .unwrap_or_else(|| cfg.provider.clone());
        let store = Self::key_health_store();
        let mut evicted_preview = None;
        for candidate in [cfg.api_key, cfg.provider_keys.get(&slot).cloned()].into_iter().flatten() {
            if let Some(entry) = store.quarantined_entry(&slot, &candidate) {
                if self.evict_dead_key_in_memory(&slot, &candidate) {
                    evicted_preview = Some(entry.masked_preview);
                }
            }
        }
        evicted_preview
    }
}
