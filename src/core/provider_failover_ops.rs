// [LAYER: CORE]
//! Mid-turn-safe, cascading, sticky provider budget failover & spend-cap preemption for `AgentEngine`.
//!
//! - Dynamically discovers the **newest live models** via `ICodexAccountStore::discover_live_models_async`,
//!   auto-refreshing `ModelPricingCatalog`, and live local Ollama probes (zero hardcoded stale models!).
//! - Automatically steps down intra-provider (`FailoverCandidate::fallback_models`) if the newest
//!   model returns `400/403/404 model_not_found`.
//! - Persists key-fingerprinted (`SHA-256`) budget cooldowns via `IKeyHealthStore` so exhausted APIs
//!   stay bypassed across process restarts and auto-heal the instant a new funded key is supplied.

use crate::core::engine::AgentEngine;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::{ILlmProvider, ProgressCallback};
use crate::domain::pricing_and_taxonomy::{ErrorCategory, ErrorEnvelope};
use crate::domain::provider_failover::{
    build_failover_candidates, is_model_inaccessible_error, AuthPlanFailoverContext,
    FailoverCandidate, ProviderExhaustionState, DEFAULT_PROVIDER_EXHAUSTION_COOLDOWN_MS,
};
use crate::domain::types::meow_schedule::OrchestrationMetrics;
use crate::domain::types::messages::SessionMessage;
use crate::domain::types::observability_types::ObsSeverity;
use crate::domain::types::progress::{
    EngineProgressMetadata, EngineProgressPhase, EngineProgressStatus,
};
use crate::domain::types::provider_registry::{
    canonicalize_provider_id, lookup_provider_descriptor, ProviderBillingClass,
};
use crate::domain::types::runtime::{AgentConfig, CancellationToken};
use crate::domain::types::tick_result::{ProviderError, ProviderRequest, ProviderResponse};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Shared per-workspace/session budget-exhaustion cooldown, metered spend tracker, and
/// live empirical token-estimator calibration (`750..=1600` milli-ratio EMA from exact provider usage).
/// Cloned by `Arc` across `fork_bot_lane` and `fork_for_swarm_specialist` so a depleted metered API
/// triggers automatic auth-plan failover once and protects every sibling specialist job.
#[derive(Debug)]
pub struct ProviderFailoverBudgetState {
    exhausted: Mutex<ProviderExhaustionState>,
    metered_spend_micro_usd: AtomicU64,
    promoted_failover_count: AtomicU64,
    token_calibration_milli: AtomicU64,
}

impl Default for ProviderFailoverBudgetState {
    fn default() -> Self {
        Self {
            exhausted: Mutex::new(ProviderExhaustionState::default()),
            metered_spend_micro_usd: AtomicU64::new(0),
            promoted_failover_count: AtomicU64::new(0),
            token_calibration_milli: AtomicU64::new(1_000),
        }
    }
}

impl ProviderFailoverBudgetState {
    /// Updates the empirical token-estimation calibration ratio (`0.75x..1.60x`) via 70/30 EMA
    /// using exact provider `prompt_tokens`, adapting compaction triggers to any active tokenizer.
    pub fn record_token_calibration(&self, estimated_tokens: usize, actual_prompt_tokens: usize) {
        if estimated_tokens < 256 || actual_prompt_tokens < 256 {
            return;
        }
        let observed = ((actual_prompt_tokens as u64).saturating_mul(1_000)
            / (estimated_tokens as u64))
            .clamp(750, 1_600);
        let prev = self
            .token_calibration_milli
            .load(Ordering::Relaxed)
            .clamp(750, 1_600);
        let next = ((prev * 7) + (observed * 3)) / 10;
        self.token_calibration_milli
            .store(next.clamp(750, 1_600), Ordering::Relaxed);
    }

    pub fn reset_token_calibration(&self) {
        self.token_calibration_milli.store(1_000, Ordering::Relaxed);
    }

    #[inline]
    pub fn token_calibration_milli(&self) -> u64 {
        self.token_calibration_milli
            .load(Ordering::Relaxed)
            .clamp(750, 1_600)
    }

    #[inline]
    pub fn calibrate_tokens(&self, raw_estimated: usize) -> usize {
        let ratio = self.token_calibration_milli();
        ((raw_estimated as u128).saturating_mul(ratio as u128) / 1_000) as usize
    }
    pub fn record_metered_usd(&self, usd: f64) {
        if usd.is_finite() && usd > 0.0 {
            let micro = (usd * 1_000_000.0).round().clamp(0.0, u64::MAX as f64) as u64;
            if micro > 0 {
                self.metered_spend_micro_usd
                    .fetch_add(micro, Ordering::Relaxed);
            }
        }
    }

    pub fn metered_spend_usd(&self) -> f64 {
        self.metered_spend_micro_usd.load(Ordering::Relaxed) as f64 / 1_000_000.0
    }

    pub fn reset_metered_spend(&self) {
        self.metered_spend_micro_usd.store(0, Ordering::Relaxed);
    }

    pub fn mark_exhausted(&self, provider_id: &str, reason: &str) {
        lock_unpoison(&self.exhausted).mark_exhausted(
            provider_id,
            now_ms(),
            DEFAULT_PROVIDER_EXHAUSTION_COOLDOWN_MS,
            reason,
        );
    }

    pub fn clear_provider(&self, provider_id: &str) {
        lock_unpoison(&self.exhausted).clear_provider(provider_id);
    }

    pub fn is_exhausted(&self, provider_id: &str) -> bool {
        lock_unpoison(&self.exhausted).is_exhausted(provider_id, now_ms())
    }

    pub fn active_exhausted_set(&self) -> BTreeSet<String> {
        lock_unpoison(&self.exhausted).active_exhausted_set(now_ms())
    }

    pub fn record_promotion(&self) {
        self.promoted_failover_count.fetch_add(1, Ordering::AcqRel);
    }

    pub fn promoted_failover_count(&self) -> u64 {
        self.promoted_failover_count.load(Ordering::Acquire)
    }
}

fn secret_slot_for(provider_id: &str) -> String {
    lookup_provider_descriptor(provider_id)
        .map(|d| d.secret_slot.to_string())
        .unwrap_or_else(|| canonicalize_provider_id(provider_id))
}

impl AgentEngine {
    /// Returns cumulative metered USD recorded across turns on this engine (and forked lanes).
    pub fn session_metered_spend_usd(&self) -> f64 {
        self.failover_state.metered_spend_usd()
    }

    /// Resets cumulative metered spend counter (e.g. after user tops up credits or starts fresh).
    pub fn reset_session_metered_spend(&self) {
        self.failover_state.reset_metered_spend();
    }

    /// Checks BOTH in-memory exhaustion state AND durable key-fingerprinted `KeyHealthStore`
    /// budget cooldowns (which survive restarts and auto-heal immediately on key replacement).
    pub(crate) fn is_provider_key_budget_exhausted(
        &self,
        provider_id: &str,
        raw_key: Option<&str>,
    ) -> bool {
        if self.failover_state.is_exhausted(provider_id) {
            return true;
        }
        if let Some(key) = raw_key.map(str::trim).filter(|k| !k.is_empty()) {
            let slot = secret_slot_for(provider_id);
            if Self::key_health_store()
                .budget_cooldown_until(&slot, key, now_ms())
                .is_some()
            {
                return true;
            }
        }
        false
    }

    fn persist_provider_budget_exhaustion(&self, provider_id: &str, raw_key: Option<&str>, reason: &str) {
        self.failover_state.mark_exhausted(provider_id, reason);
        if let Some(key) = raw_key.map(str::trim).filter(|k| !k.is_empty()) {
            let slot = secret_slot_for(provider_id);
            let until = now_ms().saturating_add(DEFAULT_PROVIDER_EXHAUSTION_COOLDOWN_MS);
            let _ = Self::key_health_store().record_budget_cooldown(&slot, key, until);
        }
    }

    /// Collects live dynamically discovered models across Codex OAuth, `ModelPricingCatalog`,
    /// and local Ollama (when referenced) and builds the ordered failover candidate chain.
    async fn discover_dynamic_failover_candidates(
        &self,
        cfg: &AgentConfig,
        active_provider: &str,
        active_model: &str,
        trigger_category: ErrorCategory,
        excluded: &BTreeSet<String>,
    ) -> Vec<FailoverCandidate> {
        let rt = core_runtime();
        rt.pricing_ensure_fresh_background();
        let catalog = rt.pricing_snapshot_catalog();
        let codex_store = rt.create_codex_account_store();
        let (has_codex, has_ready_codex) = (codex_store.has_active_account(), codex_store.has_ready_account());
        let xai_store = rt.create_xai_account_store();
        let (has_xai, has_ready_xai) = (xai_store.has_active_account(), xai_store.has_ready_account());
        let wants_ollama = cfg.fallback_providers.iter().any(|f| f.trim().to_ascii_lowercase().starts_with("ollama"));
        // Probe Codex, xAI, and Ollama live models IN PARALLEL (<=1.2s total instead of 5.4s sequential!).
        let (live_codex_models, live_xai_models, live_ollama_models) = tokio::join!(
            async { if has_codex { tokio::time::timeout(Duration::from_millis(1_200), codex_store.discover_live_models_async()).await.unwrap_or_default() } else { Vec::new() } },
            async { if has_xai { tokio::time::timeout(Duration::from_millis(1_200), xai_store.discover_live_models_async()).await.unwrap_or_default() } else { Vec::new() } },
            async { if wants_ollama { tokio::time::timeout(Duration::from_millis(400), rt.probe_local_ollama_models()).await.unwrap_or_default() } else { Vec::new() } },
        );
        let codex_override = std::env::var("HEAV3NS_CODEX_FALLBACK_MODEL").ok();
        let ctx = AuthPlanFailoverContext {
            active_provider,
            active_model,
            trigger_category,
            configured_fallbacks: &cfg.fallback_providers,
            provider_keys: &cfg.provider_keys,
            provider_endpoints: &cfg.provider_endpoints,
            has_codex_oauth_account: has_codex,
            has_ready_codex_oauth_account: has_ready_codex,
            codex_fallback_model_override: codex_override.as_deref(),
            live_codex_models: &live_codex_models,
            has_xai_oauth_account: has_xai,
            has_ready_xai_oauth_account: has_ready_xai,
            live_xai_models: &live_xai_models,
            live_ollama_models: &live_ollama_models,
            catalog: &catalog,
            excluded_providers: excluded,
        };
        build_failover_candidates(&ctx, |k| std::env::var(k).ok())
    }

    /// Proactively switches from a metered API to a connected non-metered subscription/auth plan
    /// (e.g. `openai-codex` OAuth with its newest live model) when `cfg.max_session_spend_usd`
    /// has been reached, preventing runaway API bills before the provider returns HTTP 402/429.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn maybe_preempt_on_spend_cap(
        &self,
        cfg: &AgentConfig,
        active_model: &mut String,
        is_fallback_model: &mut bool,
        turn_route: &mut Option<(Arc<dyn ILlmProvider>, String, String)>,
        on_progress: &Option<ProgressCallback>,
        started_ms: u64,
        orch: &mut OrchestrationMetrics,
    ) -> bool {
        let Some(cap_usd) = cfg
            .max_session_spend_usd
            .filter(|c| c.is_finite() && *c > 0.0)
        else {
            return false;
        };
        let current_prov = turn_route
            .as_ref()
            .map(|(_, p, _)| p.clone())
            .unwrap_or_else(|| cfg.provider.clone());
        let is_metered = lookup_provider_descriptor(&current_prov)
            .map(|d| d.billing_class == ProviderBillingClass::Metered)
            .unwrap_or(true);
        if !is_metered {
            return false;
        }
        let spent = self.failover_state.metered_spend_usd();
        if spent < cap_usd {
            return false;
        }
        let excluded = self.failover_state.active_exhausted_set();
        let candidates = self
            .discover_dynamic_failover_candidates(
                cfg,
                &current_prov,
                active_model.as_str(),
                ErrorCategory::Budget,
                &excluded,
            )
            .await;
        let Some(chosen) = candidates.into_iter().find(|c| {
            matches!(
                c.billing_class,
                ProviderBillingClass::Subscription | ProviderBillingClass::LocalNoBill
            )
        }) else {
            return false;
        };
        let fb_http = core_runtime().create_http_provider(
            chosen.provider_id.clone(),
            chosen.api_endpoint.clone(),
            chosen.api_key.clone(),
            cfg.provider_timeout_ms,
            Some(chosen.wire_dialect),
            false,
        );
        self.persist_provider_budget_exhaustion(
            &current_prov,
            cfg.api_key.as_deref(),
            &format!("session_spend_cap_reached:${spent:.2}/${cap_usd:.2}"),
        );
        self.promote_failover_route(
            &current_prov,
            &chosen,
            &chosen.model_name,
            Arc::clone(&fb_http),
        );
        orch.provider_failover_triggered = true;
        if orch.failed_primary_provider.is_none() {
            orch.failed_primary_provider = Some(current_prov.clone());
        }
        *active_model = chosen.model_name.clone();
        *is_fallback_model = true;
        *turn_route = Some((
            fb_http,
            chosen.provider_id.clone(),
            chosen.api_endpoint.clone(),
        ));
        let note = format!(
            "Metered API spend cap reached (${spent:.2} / ${cap_usd:.2}) on {current_prov}; switched to auth plan '{}' ({}).",
            chosen.provider_id, chosen.model_name
        );
        self.emit_progress_internal(
            on_progress,
            "provider-spend-cap-failover",
            EngineProgressPhase::Connecting,
            EngineProgressStatus::InProgress,
            note,
            None,
            started_ms,
            None,
        );
        true
    }

    /// Pre-flight check for concurrent sibling bots & fresh restarts: if `(provider, api_key)` is
    /// already marked budget-exhausted (in-memory or durably in `KeyHealthStore`), route directly
    /// to the top healthy auth plan with ZERO wasted HTTP calls! Auto-heals if the API key changed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn maybe_preempt_on_exhausted_provider(
        &self,
        cfg: &AgentConfig,
        active_model: &mut String,
        is_fallback_model: &mut bool,
        turn_route: &mut Option<(Arc<dyn ILlmProvider>, String, String)>,
        on_progress: &Option<ProgressCallback>,
        started_ms: u64,
        orch: &mut OrchestrationMetrics,
    ) -> bool {
        if turn_route.is_some()
            || !self.is_provider_key_budget_exhausted(&cfg.provider, cfg.api_key.as_deref())
        {
            return false;
        }
        let excluded = self.failover_state.active_exhausted_set();
        let candidates = self
            .discover_dynamic_failover_candidates(
                cfg,
                &cfg.provider,
                active_model.as_str(),
                ErrorCategory::Budget,
                &excluded,
            )
            .await;
        let Some(chosen) = candidates.into_iter().next() else {
            return false;
        };
        let fb_http = core_runtime().create_http_provider(
            chosen.provider_id.clone(),
            chosen.api_endpoint.clone(),
            chosen.api_key.clone(),
            cfg.provider_timeout_ms,
            Some(chosen.wire_dialect),
            false,
        );
        self.promote_failover_route(
            &cfg.provider,
            &chosen,
            &chosen.model_name,
            Arc::clone(&fb_http),
        );
        orch.provider_failover_triggered = true;
        if orch.failed_primary_provider.is_none() {
            orch.failed_primary_provider = Some(cfg.provider.clone());
        }
        *active_model = chosen.model_name.clone();
        *is_fallback_model = true;
        *turn_route = Some((
            fb_http,
            chosen.provider_id.clone(),
            chosen.api_endpoint.clone(),
        ));
        self.emit_progress_internal(
            on_progress,
            "provider-exhausted-preempt",
            EngineProgressPhase::Connecting,
            EngineProgressStatus::InProgress,
            format!(
                "Skipping budget-exhausted provider '{}'; routing directly to '{}' ({}).",
                cfg.provider, chosen.provider_id, chosen.model_name
            ),
            None,
            started_ms,
            None,
        );
        true
    }

    /// Executes mid-turn-safe, cascading failover with live latest-model discovery and automatic
    /// intra-provider model step-down (`model_name` → `fallback_models`) on `model_not_found`/`404`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn attempt_provider_failover(
        &self,
        cfg: &AgentConfig,
        round: usize,
        max_rounds: usize,
        trigger_category: ErrorCategory,
        active_model: &mut String,
        is_fallback_model: &mut bool,
        turn_route: &mut Option<(Arc<dyn ILlmProvider>, String, String)>,
        attempted_providers: &mut BTreeSet<String>,
        messages_for_provider: &[SessionMessage],
        openai_tools: &[Value],
        effective_reasoning: &Option<String>,
        cache_key: &Option<String>,
        cancel_token: &Option<CancellationToken>,
        on_progress: &Option<ProgressCallback>,
        started_ms: u64,
        orch: &mut OrchestrationMetrics,
    ) -> Option<Result<ProviderResponse, (ProviderError, Option<ErrorEnvelope>)>> {
        let failed_provider = turn_route
            .as_ref()
            .map(|(_, p, _)| p.clone())
            .unwrap_or_else(|| cfg.provider.clone());
        let failed_canon = canonicalize_provider_id(&failed_provider);
        attempted_providers.insert(failed_canon.clone());
        if trigger_category == ErrorCategory::Budget {
            let failed_key = if turn_route.is_none() {
                cfg.api_key.as_deref()
            } else {
                let slot = secret_slot_for(&failed_canon);
                cfg.provider_keys.get(&slot).map(String::as_str)
            };
            self.persist_provider_budget_exhaustion(
                &failed_canon,
                failed_key,
                "provider_budget_exhausted",
            );
        }

        let mut excluded = self.failover_state.active_exhausted_set();
        for p in attempted_providers.iter() {
            excluded.insert(p.clone());
        }
        let candidates = self
            .discover_dynamic_failover_candidates(
                cfg,
                &failed_provider,
                active_model.as_str(),
                trigger_category,
                &excluded,
            )
            .await;
        if candidates.is_empty() {
            return None;
        }

        let failover_started = std::time::Instant::now();
        let failover_budget = Duration::from_secs(60);
        let failover_timeout_ms = if matches!(trigger_category, ErrorCategory::Timeout | ErrorCategory::Network | ErrorCategory::RateLimit) {
            cfg.provider_timeout_ms.min(45_000)
        } else {
            cfg.provider_timeout_ms
        };
        for cand in candidates {
            if cancel_token.as_ref().is_some_and(|t| t.is_cancelled()) {
                return Some(Err((ProviderError::Cancelled, None)));
            }
            if failover_started.elapsed() >= failover_budget {
                break;
            }
            if let Some(ref raw_k) = cand.api_key {
                let slot = secret_slot_for(&cand.provider_id);
                if Self::key_health_store().quarantined_entry(&slot, raw_k).is_some()
                    || Self::key_health_store()
                        .budget_cooldown_until(&slot, raw_k, now_ms())
                        .is_some()
                {
                    continue;
                }
            }
            let cand_canon = canonicalize_provider_id(&cand.provider_id);
            attempted_providers.insert(cand_canon.clone());

            let fb_http = core_runtime().create_http_provider(
                cand.provider_id.clone(),
                cand.api_endpoint.clone(),
                cand.api_key.clone(),
                failover_timeout_ms,
                Some(cand.wire_dialect),
                false,
            );

            // Try primary dynamically discovered newest model, stepping down up to 2 fallback
            // models on the SAME provider if `model_not_found` / `not_supported` / `404` occurs!
            let mut models_to_try = vec![cand.model_name.clone()];
            for m in cand.fallback_models.iter().take(2) {
                if !models_to_try.iter().any(|x| x.eq_ignore_ascii_case(m)) {
                    models_to_try.push(m.clone());
                }
            }

            let reason_tag = if trigger_category == ErrorCategory::Budget {
                "API budget/quota exhausted"
            } else {
                "Primary provider unavailable"
            };

            for (m_idx, try_model) in models_to_try.iter().enumerate() {
                if cancel_token.as_ref().is_some_and(|t| t.is_cancelled()) {
                    return Some(Err((ProviderError::Cancelled, None)));
                }
                let fb_id = format!("provider-failover-r{round}-{}-m{m_idx}", cand.provider_id);
                self.emit_progress_internal(
                    on_progress,
                    &fb_id,
                    EngineProgressPhase::Connecting,
                    EngineProgressStatus::Started,
                    format!(
                        "{reason_tag} on '{failed_provider}'; failing over to '{}' ({try_model}) [{}]",
                        cand.provider_id, cand.source
                    ),
                    None,
                    started_ms,
                    Some(EngineProgressMetadata {
                        source: Some("provider_failover".to_string()),
                        scope: Some("turn".to_string()),
                        attempt: Some((m_idx + 1) as u32),
                        item_type: None,
                        completed_steps: Some(round),
                        total_steps: Some(max_rounds),
                        ..Default::default()
                    }),
                );

                let fb_req = ProviderRequest {
                    model: try_model.clone(),
                    messages: messages_for_provider.to_vec(),
                    tools: openai_tools.to_vec(),
                    max_tokens: cfg.max_output_tokens,
                    temperature: cfg.temperature,
                    reasoning_effort: effective_reasoning.clone(),
                    prompt_cache_key: cache_key.clone(),
                };
                orch.retries = orch.retries.saturating_add(1);
                orch.provider_failover_triggered = true;
                if orch.failed_primary_provider.is_none() {
                    orch.failed_primary_provider = Some(failed_provider.clone());
                }

                match ILlmProvider::complete_with_progress(
                    fb_http.as_ref(),
                    fb_req,
                    cancel_token.clone(),
                    on_progress.clone(),
                )
                .await
                {
                    Ok(resp) => {
                        *active_model = try_model.clone();
                        *is_fallback_model = true;
                        *turn_route = Some((
                            Arc::clone(&fb_http),
                            cand.provider_id.clone(),
                            cand.api_endpoint.clone(),
                        ));
                        if matches!(
                            trigger_category,
                            ErrorCategory::Budget
                                | ErrorCategory::Authentication
                                | ErrorCategory::Authorization
                        ) {
                            self.promote_failover_route(
                                &failed_provider,
                                &cand,
                                try_model,
                                fb_http,
                            );
                        }
                        self.emit_progress_internal(
                            on_progress,
                            &fb_id,
                            EngineProgressPhase::Thinking,
                            EngineProgressStatus::InProgress,
                            format!(
                                "Failover active: continuing seamlessly on '{}' ({try_model})",
                                cand.provider_id
                            ),
                            None,
                            started_ms,
                            None,
                        );
                        return Some(Ok(resp));
                    }
                    Err(ProviderError::Cancelled) => {
                        return Some(Err((ProviderError::Cancelled, None)));
                    }
                    Err(ProviderError::HttpStatus { status, body, .. }) => {
                        if is_model_inaccessible_error(status, &body)
                            && m_idx + 1 < models_to_try.len()
                        {
                            continue;
                        }
                        let fb_env = ErrorEnvelope::classify_http(status, &body, true);
                        if fb_env.category == ErrorCategory::Budget {
                            self.persist_provider_budget_exhaustion(
                                &cand_canon,
                                cand.api_key.as_deref(),
                                "failover_budget_exhausted",
                            );
                        }
                        break;
                    }
                    Err(_) => {
                        if cancel_token.as_ref().is_some_and(|t| t.is_cancelled()) {
                            return Some(Err((ProviderError::Cancelled, None)));
                        }
                        break;
                    }
                }
            }
        }
        None
    }

    /// Resolves the next dynamically ranked accessible model on `provider_id` excluding any
    /// `rejected_models` (used for automatic intra-provider step-down on `400/403/404 model_not_found`
    /// both during normal rounds and preempted/restarted auth-plan routes).
    pub(crate) async fn resolve_next_accessible_model(
        &self,
        provider_id: &str,
        current_model: &str,
        rejected_models: &BTreeSet<String>,
    ) -> Option<String> {
        let rt = core_runtime();
        let catalog = rt.pricing_snapshot_catalog();
        let canon = canonicalize_provider_id(provider_id);
        let roster = if canon == "openai-codex" {
            let codex_store = rt.create_codex_account_store();
            let live = if codex_store.has_active_account() {
                tokio::time::timeout(
                    Duration::from_millis(2_000),
                    codex_store.discover_live_models_async(),
                )
                .await
                .unwrap_or_default()
            } else {
                Vec::new()
            };
            crate::domain::provider_failover::resolve_dynamic_codex_models(
                None,
                &canon,
                current_model,
                &live,
                &catalog,
            )
        } else {
            let live_ollama = if canon == "ollama" {
                tokio::time::timeout(
                    Duration::from_millis(400),
                    rt.probe_local_ollama_models(),
                )
                .await
                .unwrap_or_default()
            } else {
                Vec::new()
            };
            let desc_default = lookup_provider_descriptor(&canon)
                .map(|d| d.default_model)
                .unwrap_or(current_model);
            crate::domain::provider_failover::resolve_dynamic_provider_models(
                &canon,
                None,
                desc_default,
                &live_ollama,
                &catalog,
            )
        };
        roster.into_iter().find(|m| {
            !m.eq_ignore_ascii_case(current_model)
                && !rejected_models
                    .iter()
                    .any(|r| r.eq_ignore_ascii_case(m))
        })
    }

    fn promote_failover_route(
        &self,
        failed_provider: &str,
        cand: &FailoverCandidate,
        selected_model: &str,
        provider_arc: Arc<dyn ILlmProvider>,
    ) {
        {
            let live_catalog = core_runtime().pricing_snapshot_catalog();
            let mut cfg = lock_unpoison(&self.config);
            cfg.provider = cand.provider_id.clone();
            cfg.model_name = selected_model.to_string();
            cfg.api_endpoint = cand.api_endpoint.clone();
            cfg.api_key = cand.api_key.clone();
            cfg.wire_dialect = None;
            if let Some(cat_ctx) = crate::domain::compaction::resolve_catalog_context_window(
                &cfg.provider,
                &cfg.model_name,
                Some(&live_catalog),
            ) {
                cfg.context_window_tokens = cat_ctx;
            }
        }
        *lock_unpoison(&self.provider) = provider_arc;
        self.failover_state.reset_token_calibration();
        self.failover_state.record_promotion();
        let mut attrs = BTreeMap::new();
        attrs.insert("fromProvider".to_string(), failed_provider.to_string());
        attrs.insert("toProvider".to_string(), cand.provider_id.clone());
        attrs.insert("toModel".to_string(), selected_model.to_string());
        attrs.insert("source".to_string(), cand.source.clone());
        attrs.insert("usesCodexOauth".to_string(), cand.uses_codex_oauth.to_string());
        attrs.insert("usesXaiOauth".to_string(), cand.uses_xai_oauth.to_string());
        self.record_resilience_event(
            ObsSeverity::Warn,
            "provider",
            "budget_failover",
            "promoted_auth_plan_route",
            "switched",
            attrs,
        );
    }

    /// Propagates a promoted budget-failover route from a forked ephemeral job engine back to
    /// the parent engine so all sibling bots in a long-horizon mission immediately inherit the
    /// healthy auth plan instead of re-hitting the exhausted metered API.
    pub fn sync_promoted_route_from(&self, child: &AgentEngine) -> bool {
        let (parent_prov, parent_key) = {
            let cfg = lock_unpoison(&self.config);
            (cfg.provider.clone(), cfg.api_key.clone())
        };
        if !self.is_provider_key_budget_exhausted(&parent_prov, parent_key.as_deref()) {
            return false;
        }
        let child_cfg = child.config_snapshot();
        if canonicalize_provider_id(&child_cfg.provider) == canonicalize_provider_id(&parent_prov)
            || self.is_provider_key_budget_exhausted(
                &child_cfg.provider,
                child_cfg.api_key.as_deref(),
            )
        {
            return false;
        }
        let child_provider = child.provider_arc();
        {
            let mut pcfg = lock_unpoison(&self.config);
            pcfg.provider = child_cfg.provider;
            pcfg.model_name = child_cfg.model_name;
            pcfg.api_endpoint = child_cfg.api_endpoint;
            pcfg.api_key = child_cfg.api_key;
            pcfg.wire_dialect = child_cfg.wire_dialect;
            pcfg.context_window_tokens = child_cfg.context_window_tokens;
        }
        *lock_unpoison(&self.provider) = child_provider;
        true
    }
}
