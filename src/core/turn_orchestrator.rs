// [LAYER: CORE]
use crate::core::engine::AgentEngine;
use crate::core::session_store::SessionStore;
use crate::domain::interfaces::{ILlmProvider, ProgressCallback};
use crate::domain::pricing_and_taxonomy::{
    compute_tenant_jittered_retry_delay_ms,
    resolve_compatible_fallback_model_with_catalog, BillingMetering, ErrorCategory, ErrorEnvelope,
    ProviderTokenUsage,
};
use crate::domain::provider_failover::{
    is_routine_progressing_coding_followup, is_synthetic_runtime_user_message,
    resolve_resilient_reasoning_effort, tool_message_has_real_error_signal,
};
use crate::domain::types::meow_schedule::OrchestrationMetrics;
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::posture_types::RepoConstitution;
use crate::domain::types::progress::{
    EngineProgressMetadata, EngineProgressPhase, EngineProgressStatus,
};
use crate::domain::types::runtime::{AgentConfig, CancellationToken};
use crate::domain::types::session_diagnostics::sanitize_canonical_error_code;
use crate::domain::types::tick_result::{ProviderError, ProviderRequest, ProviderResponse};
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::plumbing::cua_context_budget::is_routine_progressing_cua_tool_slice;
use crate::plumbing::text_tokens::estimate_text_tokens;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Loads `constitution.json` from external workspace runtime state first, then legacy
/// `.heav3ns/constitution.json` or `.codewhale/constitution.json` (`RepoLaw`), failing closed if malformed.
pub fn load_workspace_constitution(workspace_root: &Path) -> Option<RepoConstitution> {
    let mut candidates = Vec::with_capacity(3);
    if let Some(rt) = crate::domain::interfaces::runtime_port::try_core_runtime() {
        candidates.push(rt.workspace_runtime_dir(workspace_root).join("constitution.json"));
    }
    candidates.push(workspace_root.join(".heav3ns").join("constitution.json"));
    candidates.push(workspace_root.join(".codewhale").join("constitution.json"));
    for candidate in candidates {
        if candidate.exists() {
            return match fs::read_to_string(&candidate) {
                Ok(raw) => Some(RepoConstitution::parse_strict(&raw)),
                Err(e) => Some(RepoConstitution {
                    version: 0,
                    rules: Vec::new(),
                    invalid_error: Some(format!("Failed reading constitution ({e}); fail-closed")),
                }),
            };
        }
    }
    None
}

/// Ensures `SessionStore` never ends on dangling `Role::Tool` results when `max_rounds` is exhausted or a turn aborts mid-tool-loop.
pub fn heal_dangling_tool_tail(session: &mut SessionStore, summary_note: &str) {
    let ends_with_tool = session
        .messages()
        .last()
        .map(|m| m.role == Role::Tool)
        .unwrap_or(false);
    if ends_with_tool {
        session.add_message(SessionMessage::new(Role::Assistant, summary_note));
    }
}

fn compute_round_usage(req: &ProviderRequest, resp: &ProviderResponse) -> ProviderTokenUsage {
    if let Some(ref u) = resp.usage {
        u.clone()
    } else {
        let req_str = serde_json::to_string(&req.messages).unwrap_or_default();
        let tools_str = serde_json::to_string(&req.tools).unwrap_or_default();
        let out_str = resp.content.as_deref().unwrap_or("");
        let tc_tokens: usize = resp
            .tool_calls
            .iter()
            .map(|tc| {
                8 + estimate_text_tokens(&tc.function.name)
                    + estimate_text_tokens(&tc.function.arguments)
            })
            .sum();
        ProviderTokenUsage {
            prompt_tokens: estimate_text_tokens(&req_str) + estimate_text_tokens(&tools_str),
            completion_tokens: estimate_text_tokens(out_str) + tc_tokens,
            is_exact: false,
            ..Default::default()
        }
    }
}

/// Accumulates exact or estimated token usage across multi-round tool calls within a single turn.
pub fn accumulate_round_usage(
    accum: &mut ProviderTokenUsage,
    req: &ProviderRequest,
    resp: &ProviderResponse,
) {
    let round_usage = compute_round_usage(req, resp);
    accum.accumulate(&round_usage);
}

/// Accumulates token usage AND evaluates per-round USD cost against the live pricing catalog
/// so mid-turn model failover and per-request >200K long-context tiers are priced accurately.
pub fn accumulate_round_usage_with_billing(
    accum: &mut ProviderTokenUsage,
    provider: &str,
    model: &str,
    endpoint: &str,
    req: &ProviderRequest,
    resp: &ProviderResponse,
) {
    let round_usage = compute_round_usage(req, resp);
    let catalog = core_runtime().pricing_snapshot_catalog();
    let round_billing = BillingMetering::evaluate_with_catalog(
        provider,
        model,
        endpoint,
        &round_usage,
        &catalog,
    );
    accum.accumulate(&round_usage);
    match round_billing {
        BillingMetering::Metered { usd_cost, .. } => accum.record_round_cost(Some(usd_cost)),
        BillingMetering::LocalNoBill | BillingMetering::Subscription => {
            if accum.accumulated_round_cost_usd.is_some() {
                accum.record_round_cost(Some(0.0));
            }
        }
        BillingMetering::Unknown => {}
    }
}

impl AgentEngine {
    pub(crate) fn load_constitution(workspace_root: &Path) -> Option<RepoConstitution> {
        load_workspace_constitution(workspace_root)
    }

    pub(crate) fn heal_dangling_tools(session: &mut SessionStore, summary_note: &str) {
        heal_dangling_tool_tail(session, summary_note);
    }

    pub(crate) fn accumulate_usage_with_billing(
        accum: &mut ProviderTokenUsage,
        provider: &str,
        model: &str,
        endpoint: &str,
        req: &ProviderRequest,
        resp: &ProviderResponse,
    ) {
        accumulate_round_usage_with_billing(accum, provider, model, endpoint, req, resp);
    }

    /// Evaluates token billing against the live auto-refreshing `ModelPricingCatalog`.
    pub fn evaluate_billing(
        &self,
        provider: &str,
        model: &str,
        endpoint: &str,
        usage: &ProviderTokenUsage,
    ) -> BillingMetering {
        let catalog = core_runtime().pricing_snapshot_catalog();
        BillingMetering::evaluate_with_catalog(provider, model, endpoint, usage, &catalog)
    }

    /// Executes a single provider round with jittered exponential backoff across ALL rounds (`0..max_rounds`),
    /// separating `402`/spent-balance (`Budget`) from `429` (`RateLimit`) and preserving sticky multi-round `ProviderChain` failover.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn complete_round_with_backoff(
        &self,
        cfg: &AgentConfig,
        round: usize,
        max_rounds: usize,
        tools_admitted: bool,
        active_model: &mut String,
        is_fallback_model: &mut bool,
        turn_route: &mut Option<(Arc<dyn ILlmProvider>, String, String)>,
        attempted_providers: &mut BTreeSet<String>,
        messages_for_provider: &[SessionMessage],
        openai_tools: &[Value],
        cancel_token: &Option<CancellationToken>,
        on_progress: &Option<ProgressCallback>,
        started_ms: u64,
        orch: &mut OrchestrationMetrics,
    ) -> Result<ProviderResponse, (ProviderError, Option<ErrorEnvelope>)> {
        let is_scripted = cfg.provider.eq_ignore_ascii_case("scripted")
            || self
                .provider_arc()
                .provider_name()
                .eq_ignore_ascii_case("scripted");
        if !is_scripted
            && !self
                .maybe_preempt_on_exhausted_provider(
                    cfg,
                    active_model,
                    is_fallback_model,
                    turn_route,
                    on_progress,
                    started_ms,
                    orch,
                )
                .await
            {
                self.maybe_preempt_on_spend_cap(
                    cfg,
                    active_model,
                    is_fallback_model,
                    turn_route,
                    on_progress,
                    started_ms,
                    orch,
                )
                .await;
            }
        let max_attempts: u32 = if is_scripted {
            if tools_admitted {
                1
            } else {
                2
            }
        } else {
            3
        };
        let mut last_err: Option<(ProviderError, Option<ErrorEnvelope>)> = None;
        let mut rejected_models: BTreeSet<String> = BTreeSet::new();
        let original_model = active_model.clone();
        let cache_key = Some(self.session_cache_key());
        let latest_user = messages_for_provider
            .iter()
            .rev()
            .find(|m| m.role == Role::User && !is_synthetic_runtime_user_message(&m.content))
            .or_else(|| {
                messages_for_provider
                    .iter()
                    .rev()
                    .find(|m| m.role == Role::User)
            })
            .map(|m| m.content.as_str())
            .unwrap_or("");
        let has_err_sig = messages_for_provider
            .iter()
            .rev()
            .take(4)
            .any(|m| {
                m.role == Role::Tool
                    && tool_message_has_real_error_signal(
                        m.name.as_deref().unwrap_or(""),
                        &m.content,
                    )
            });
        let had_liveness_or_recovery = messages_for_provider
            .iter()
            .rev()
            .take(4)
            .any(|m| {
                m.role == Role::User
                    && (m.content.starts_with("[LIVENESS GUARD")
                        || m.content.starts_with("[MEOW-JOY CI GATE"))
            });
        let recent_tools: Vec<(&str, &str)> = messages_for_provider
            .iter()
            .rev()
            .skip_while(|m| m.role == Role::User && is_synthetic_runtime_user_message(&m.content))
            .take_while(|m| m.role == Role::Tool)
            .map(|m| (m.name.as_deref().unwrap_or(""), m.content.as_str()))
            .collect();
        let is_cua_operator = self.active_profile().id == "computer-use-operator";
        let is_routine_cua = is_routine_progressing_cua_tool_slice(&recent_tools)
            || (is_cua_operator
                && !has_err_sig
                && !had_liveness_or_recovery
                && recent_tools.iter().all(|(_, content)| {
                    let low = content.to_ascii_lowercase();
                    !low.contains("\"success\":false")
                        && !low.contains("\"ok\":false")
                        && !low.contains("\"statechanged\":false")
                        && !low.contains("stuck_guard")
                        && !low.contains("oscillation_guard")
                }));
        let is_routine_coding = !is_routine_cua
            && is_routine_progressing_coding_followup(
                latest_user,
                round,
                &recent_tools,
                has_err_sig,
                had_liveness_or_recovery,
            );
        let active_prov_for_budget = turn_route
            .as_ref()
            .map(|(_, p, _)| p.as_str())
            .unwrap_or(&cfg.provider);
        let round_budget = self.effective_context_budget(
            cfg,
            active_prov_for_budget,
            active_model.as_str(),
            cfg.reasoning_effort.as_deref(),
            is_routine_cua || is_cua_operator,
        );
        let used_prompt_tokens = self.failover_state.calibrate_tokens(
            crate::domain::types::messages::estimate_messages_tokens(messages_for_provider),
        );
        let ctx_util_pct = round_budget.utilization_pct(used_prompt_tokens);
        let effective_round = if is_routine_coding { 1 } else { round };
        let effective_reasoning = Some(resolve_resilient_reasoning_effort(
            cfg.reasoning_effort.as_deref(),
            latest_user,
            effective_round,
            has_err_sig,
            is_routine_cua,
            ctx_util_pct,
            had_liveness_or_recovery,
        ));
        let round_attempt_start = std::time::Instant::now();
        let max_round_retry_budget_ms = cfg.provider_timeout_ms.clamp(20_000, 90_000);

        for attempt in 1..=max_attempts {
            if attempt > 1 {
                orch.retries = orch.retries.saturating_add(1);
            }
            let conn_id = format!("provider-r{round}-a{attempt}");
            let active_prov_id = turn_route
                .as_ref()
                .map(|(_, p, _)| p.as_str())
                .unwrap_or(&cfg.provider);
            // On live HTTP providers, retry the primary model once (attempt 2) to preserve KV-cache
            // and survive transient hiccups before escalating to a validated fallback on attempt 3+.
            let fallback_threshold: u32 = if is_scripted { 2 } else { 3 };
            if attempt >= fallback_threshold && !*is_fallback_model {
                let catalog = core_runtime().pricing_snapshot_catalog();
                if let Some(fb) = resolve_compatible_fallback_model_with_catalog(
                    active_prov_id,
                    active_model,
                    if turn_route.is_none() {
                        cfg.fallback_model.as_deref()
                    } else {
                        None
                    },
                    &catalog,
                ) {
                    *active_model = fb;
                    *is_fallback_model = true;
                    orch.fallback_model_triggered = true;
                }
            }

            self.emit_progress_internal(
                on_progress,
                &conn_id,
                EngineProgressPhase::Connecting,
                EngineProgressStatus::Started,
                format!(
                    "Requesting completion from {} (attempt {attempt})",
                    *active_model
                ),
                None,
                started_ms,
                Some(EngineProgressMetadata {
                    source: Some("provider".to_string()),
                    scope: Some("turn".to_string()),
                    attempt: Some(attempt),
                    item_type: None,
                    completed_steps: Some(round),
                    total_steps: Some(max_rounds),
                    ..Default::default()
                }),
            );

            let req = ProviderRequest {
                model: active_model.clone(),
                messages: messages_for_provider.to_vec(),
                tools: openai_tools.to_vec(),
                max_tokens: cfg.max_output_tokens,
                temperature: cfg.temperature,
                reasoning_effort: effective_reasoning.clone(),
                prompt_cache_key: cache_key.clone(),
            };

            let provider = turn_route
                .as_ref()
                .map(|(p, _, _)| Arc::clone(p))
                .unwrap_or_else(|| self.provider_arc());
            match provider
                .complete_with_progress(req, cancel_token.clone(), on_progress.clone())
                .await
            {
                Ok(resp) => {
                    self.emit_progress_internal(
                        on_progress,
                        &conn_id,
                        EngineProgressPhase::Thinking,
                        EngineProgressStatus::InProgress,
                        "Received model response",
                        None,
                        started_ms,
                        None,
                    );
                    return Ok(resp);
                }
                Err(err) => {
                    if err.is_cancelled()
                        || cancel_token
                            .as_ref()
                            .map(|t| t.is_cancelled())
                            .unwrap_or(false)
                    {
                        return Err((ProviderError::Cancelled, None));
                    }

                    let mut fallback_model_rejected = false;
                    let mut stepped_down_inaccessible_model = false;
                    if let ProviderError::HttpStatus {
                        status, ref body, ..
                    } = err
                    {
                        if crate::domain::provider_failover::is_model_inaccessible_error(
                            status, body,
                        ) {
                            rejected_models.insert(active_model.clone());
                            if !is_scripted && attempt < max_attempts {
                                let prov_for_step = turn_route
                                    .as_ref()
                                    .map(|(_, p, _)| p.clone())
                                    .unwrap_or_else(|| cfg.provider.clone());
                                if let Some(next_m) = self
                                    .resolve_next_accessible_model(
                                        &prov_for_step,
                                        active_model,
                                        &rejected_models,
                                    )
                                    .await
                                {
                                    *active_model = next_m;
                                    *is_fallback_model = true;
                                    orch.fallback_model_triggered = true;
                                    stepped_down_inaccessible_model = true;
                                }
                            }
                            if !stepped_down_inaccessible_model && *is_fallback_model {
                                *active_model = original_model.clone();
                                *is_fallback_model = false;
                                fallback_model_rejected = true;
                            }
                        }
                    }

                    let (envelope, retry_after_ms) = match &err {
                        ProviderError::HttpStatus {
                            status,
                            body,
                            retry_after_ms,
                            ..
                        } => {
                            orch.last_http_status = Some(*status);
                            (
                                Some(ErrorEnvelope::classify_http(*status, body, tools_admitted)),
                                *retry_after_ms,
                            )
                        }
                        ProviderError::Timeout => (
                            Some(ErrorEnvelope {
                                category: ErrorCategory::Timeout,
                                recoverable: true,
                                code: Some("provider_timeout".to_string()),
                                message: err.to_string(),
                                remediation: "Retrying with bounded backoff.".to_string(),
                            }),
                            None,
                        ),
                        ProviderError::Transport(_) => (
                            Some(ErrorEnvelope {
                                category: ErrorCategory::Network,
                                recoverable: true,
                                code: Some("transport_error".to_string()),
                                message: err.to_string(),
                                remediation: "Verify network connectivity or local Ollama server."
                                    .to_string(),
                            }),
                            None,
                        ),
                        ProviderError::Cancelled => (None, None),
                    };

                    // Record strictly zero-PII provider credit & transport forensics
                    if let Some(ref env) = envelope {
                        let cat_slug = match env.category {
                            ErrorCategory::RateLimit => {
                                orch.rate_limit_hits = orch.rate_limit_hits.saturating_add(1);
                                "rate_limit"
                            }
                            ErrorCategory::ServerTransient => {
                                orch.server_error_hits = orch.server_error_hits.saturating_add(1);
                                "server_transient"
                            }
                            ErrorCategory::Timeout => {
                                orch.timeout_hits = orch.timeout_hits.saturating_add(1);
                                "timeout"
                            }
                            ErrorCategory::Network => {
                                orch.network_error_hits = orch.network_error_hits.saturating_add(1);
                                "network"
                            }
                            ErrorCategory::Budget => {
                                orch.budget_error_hits = orch.budget_error_hits.saturating_add(1);
                                "budget"
                            }
                            ErrorCategory::InvalidInput | ErrorCategory::ContextOverflow => {
                                orch.contract_error_hits =
                                    orch.contract_error_hits.saturating_add(1);
                                if env.category == ErrorCategory::ContextOverflow {
                                    "context_overflow"
                                } else {
                                    "invalid_input"
                                }
                            }
                            ErrorCategory::Authentication | ErrorCategory::Authorization => {
                                orch.auth_error_hits = orch.auth_error_hits.saturating_add(1);
                                if env.category == ErrorCategory::Authentication {
                                    "authentication"
                                } else {
                                    "authorization"
                                }
                            }
                            ErrorCategory::Cancelled => "cancelled",
                        };
                        orch.last_error_category = Some(cat_slug.to_string());
                        if let Some(code) =
                            env.code.as_deref().and_then(sanitize_canonical_error_code)
                        {
                            orch.last_error_code = Some(code);
                        } else if let Some(st) = orch.last_http_status {
                            orch.last_error_code = Some(format!("HTTP_{st}"));
                        }
                    }

                    let recoverable = envelope
                        .as_ref()
                        .map(|e| e.recoverable && e.category != ErrorCategory::Budget)
                        .unwrap_or_else(|| err.is_retryable());
                    // For scripted tests, preserve FT-04 exact behavior (`!tools_admitted`); for real HTTP providers,
                    // transient 429/503/timeout mid-turn IS safely retryable because the failed HTTP call produced no new tool calls!
                    let can_retry = attempt < max_attempts
                        && (recoverable || stepped_down_inaccessible_model)
                        && (!is_scripted || !tools_admitted);

                    self.emit_progress_internal(
                        on_progress,
                        &conn_id,
                        EngineProgressPhase::Connecting,
                        EngineProgressStatus::Failed,
                        format!("Provider attempt {attempt} failed: {err}"),
                        envelope.as_ref().map(|e| e.remediation.clone()),
                        started_ms,
                        Some(EngineProgressMetadata {
                            source: Some("provider".to_string()),
                            scope: Some("turn".to_string()),
                            attempt: Some(attempt),
                            item_type: None,
                            completed_steps: Some(round),
                            total_steps: Some(max_rounds),
                            ..Default::default()
                        }),
                    );

                    if !(fallback_model_rejected && last_err.is_some()) {
                        last_err = Some((err, envelope.clone()));
                    }
                    let retry_budget_exhausted = !is_scripted
                        && round_attempt_start.elapsed().as_millis() as u64 >= max_round_retry_budget_ms;
                    if !can_retry || retry_budget_exhausted {
                        break;
                    }

                    let cat = envelope
                        .as_ref()
                        .map(|e| e.category)
                        .unwrap_or(ErrorCategory::ServerTransient);
                    let mut delay_ms = compute_tenant_jittered_retry_delay_ms(
                        &self.bot_id,
                        attempt,
                        cat,
                        retry_after_ms,
                        is_scripted,
                    );
                    if !is_scripted && matches!(cat, ErrorCategory::Timeout | ErrorCategory::Network) {
                        delay_ms = delay_ms.min(3_500);
                    }
                    orch.backoff_wait_ms = orch.backoff_wait_ms.saturating_add(delay_ms);
                    if let Some(tok) = cancel_token.as_ref() {
                        let start_sleep = tokio::time::Instant::now();
                        let target_dur = Duration::from_millis(delay_ms);
                        while start_sleep.elapsed() < target_dur {
                            if tok.is_cancelled() {
                                return Err((ProviderError::Cancelled, None));
                            }
                            let rem = target_dur
                                .saturating_sub(start_sleep.elapsed())
                                .min(Duration::from_millis(25));
                            tokio::time::sleep(rem).await;
                        }
                    } else {
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    }
                }
            }
        }

        if !is_scripted {
            let trigger_cat = last_err.as_ref().and_then(|(err, env)| {
                env.as_ref().map(|e| e.category).or_else(|| {
                    err.is_retryable()
                        .then_some(ErrorCategory::ServerTransient)
                })
            });
            let can_failover = trigger_cat.is_some_and(|cat| {
                matches!(
                    cat,
                    ErrorCategory::Budget
                        | ErrorCategory::Authentication
                        | ErrorCategory::Authorization
                        | ErrorCategory::RateLimit
                        | ErrorCategory::ServerTransient
                        | ErrorCategory::Timeout
                        | ErrorCategory::Network
                )
            });
            if can_failover {
                if let Some(failover_res) = self
                    .attempt_provider_failover(
                        cfg,
                        round,
                        max_rounds,
                        trigger_cat.unwrap_or(ErrorCategory::Budget),
                        active_model,
                        is_fallback_model,
                        turn_route,
                        attempted_providers,
                        messages_for_provider,
                        openai_tools,
                        &effective_reasoning,
                        &cache_key,
                        cancel_token,
                        on_progress,
                        started_ms,
                        orch,
                    )
                    .await
                {
                    return failover_res;
                }
            }
        }

        Err(last_err.unwrap_or_else(|| {
            (
                ProviderError::Transport("Unknown provider failure".to_string()),
                None,
            )
        }))
    }
}
