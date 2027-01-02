// [LAYER: DOMAIN]
//! Pure zero-I/O dynamic auth-plan & budget-exhaustion failover planner (`<= 3` structs, `0%` I/O).
//!
//! Dynamically selects the **newest live models** for every failover provider (combining live
//! `/backend-api/codex/models` probes, live `ModelPricingCatalog` `created_unix` rankings, and
//! live local Ollama tags) with an ordered intra-provider model step-down list (`fallback_models`)
//! so failover never gets stuck on a stale hardcoded model string or inaccessible tier.

use crate::domain::pricing_and_taxonomy::{
    is_codex_oauth_compatible_model, is_xai_oauth_compatible_model, prompt_has_error_signal,
    resolve_adaptive_reasoning_effort, ErrorCategory,
};
use crate::domain::types::model_catalog::ModelPricingCatalog;
use crate::domain::types::provider_registry::{
    canonicalize_provider_id, is_retired_provider, lookup_provider_descriptor,
    resolve_provider_route, ProviderBillingClass, WireDialect, PROVIDER_DESCRIPTORS,
};
use std::collections::{BTreeMap, BTreeSet};

/// Default TTL (`15 min`) before retrying a metered provider that returned budget/credit exhaustion.
pub const DEFAULT_PROVIDER_EXHAUSTION_COOLDOWN_MS: u64 = 15 * 60_000;
/// Bounded maximum tracked exhausted providers in `ProviderExhaustionState`.
pub const MAX_TRACKED_EXHAUSTED_PROVIDERS: usize = 32;

/// Concrete, dynamically model-ranked failover route ready for `ICoreRuntime::create_http_provider`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailoverCandidate {
    pub provider_id: String,
    /// Primary dynamically selected newest model for this provider.
    pub model_name: String,
    /// Ordered step-down models tried automatically if `model_name` returns `model_not_found`/`404`.
    pub fallback_models: Vec<String>,
    pub api_endpoint: String,
    pub api_key: Option<String>,
    pub wire_dialect: WireDialect,
    pub billing_class: ProviderBillingClass,
    pub uses_codex_oauth: bool,
    pub uses_xai_oauth: bool,
    pub source: String,
}

/// Pure input snapshot for synthesizing ordered failover candidates without performing I/O.
#[derive(Debug, Clone)]
pub struct AuthPlanFailoverContext<'a> {
    pub active_provider: &'a str,
    pub active_model: &'a str,
    pub trigger_category: ErrorCategory,
    pub configured_fallbacks: &'a [String],
    pub provider_keys: &'a BTreeMap<String, String>,
    pub provider_endpoints: &'a BTreeMap<String, String>,
    pub has_codex_oauth_account: bool,
    pub has_ready_codex_oauth_account: bool,
    pub codex_fallback_model_override: Option<&'a str>,
    pub live_codex_models: &'a [String],
    pub has_xai_oauth_account: bool,
    pub has_ready_xai_oauth_account: bool,
    pub live_xai_models: &'a [String],
    pub live_ollama_models: &'a [String],
    pub catalog: &'a ModelPricingCatalog,
    pub excluded_providers: &'a BTreeSet<String>,
}

/// Bounded in-memory cooldown table tracking metered providers that exhausted billing/quota,
/// preventing repeated failing turns or sibling bot jobs from hammering a depleted API key.
#[derive(Debug, Clone, Default)]
pub struct ProviderExhaustionState {
    exhausted_until_ms: BTreeMap<String, (u64, String)>,
}

impl ProviderExhaustionState {
    pub fn mark_exhausted(&mut self, provider_id: &str, now_ms: u64, cooldown_ms: u64, reason: &str) {
        let canon = canonicalize_provider_id(provider_id);
        if canon.is_empty() {
            return;
        }
        self.prune_expired(now_ms);
        if self.exhausted_until_ms.len() >= MAX_TRACKED_EXHAUSTED_PROVIDERS
            && !self.exhausted_until_ms.contains_key(&canon)
        {
            if let Some(oldest) = self
                .exhausted_until_ms
                .iter()
                .min_by_key(|(_, (until, _))| *until)
                .map(|(k, _)| k.clone())
            {
                self.exhausted_until_ms.remove(&oldest);
            }
        }
        let until = now_ms.saturating_add(cooldown_ms.max(1_000));
        self.exhausted_until_ms
            .insert(canon, (until, reason.chars().take(120).collect()));
    }

    pub fn clear_provider(&mut self, provider_id: &str) {
        let canon = canonicalize_provider_id(provider_id);
        self.exhausted_until_ms.remove(&canon);
    }

    pub fn clear_all(&mut self) {
        self.exhausted_until_ms.clear();
    }

    pub fn is_exhausted(&self, provider_id: &str, now_ms: u64) -> bool {
        let canon = canonicalize_provider_id(provider_id);
        self.exhausted_until_ms
            .get(&canon)
            .is_some_and(|(until, _)| *until > now_ms)
    }

    pub fn active_exhausted_set(&self, now_ms: u64) -> BTreeSet<String> {
        self.exhausted_until_ms
            .iter()
            .filter(|(_, (until, _))| *until > now_ms)
            .map(|(k, _)| k.clone())
            .collect()
    }

    fn prune_expired(&mut self, now_ms: u64) {
        self.exhausted_until_ms.retain(|_, (until, _)| *until > now_ms);
    }
}

fn push_unique_model(list: &mut Vec<String>, candidate: &str) {
    let clean = candidate.trim();
    if !clean.is_empty() && !list.iter().any(|m| m.eq_ignore_ascii_case(clean)) {
        list.push(clean.to_string());
    }
}

/// Dynamically builds an ordered, deduplicated Codex-OAuth-compatible model roster:
/// 1. Explicit override (if set & Codex-compatible),
/// 2. Live probed models from `{codex_base}/models` (ranked newest-first via catalog `created_unix`,
///    preserving server order for uncataloged brand-new releases!),
/// 3. Live `ModelPricingCatalog` newest Codex-compatible models (sorted newest-first),
/// 4. Current model (if already on `openai`/`openai-codex` and Codex-compatible),
/// 5. Descriptor default fallback.
pub fn resolve_dynamic_codex_models(
    explicit_override: Option<&str>,
    current_provider: &str,
    current_model: &str,
    live_codex_models: &[String],
    catalog: &ModelPricingCatalog,
) -> Vec<String> {
    let mut ranked = Vec::new();
    if let Some(ov) = explicit_override
        .map(str::trim)
        .filter(|m| !m.is_empty() && is_codex_oauth_compatible_model(m))
    {
        push_unique_model(&mut ranked, ov);
    }

    // Rank live-probed Codex models: brand-new uncataloged models retain server priority at the
    // front (codex backend lists newest first), while cataloged models sort by `created_unix` desc.
    let mut live_filtered: Vec<(usize, u64, &str)> = live_codex_models
        .iter()
        .enumerate()
        .filter_map(|(idx, m)| {
            let s = m.trim();
            if s.is_empty() || !is_codex_oauth_compatible_model(s) {
                return None;
            }
            let created = catalog
                .lookup("openai", s)
                .map(|e| e.created_unix)
                .unwrap_or(u64::MAX - idx as u64);
            Some((idx, created, s))
        })
        .collect();
    live_filtered.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (_, _, slug) in live_filtered {
        push_unique_model(&mut ranked, slug);
    }

    // If user was already on a compatible OpenAI model and no live Codex probe returned newer models,
    // keep model continuity before catalog discovery.
    let cur_prov = canonicalize_provider_id(current_provider);
    if matches!(cur_prov.as_str(), "openai" | "openai-codex")
        && is_codex_oauth_compatible_model(current_model)
        && ranked.is_empty()
    {
        push_unique_model(&mut ranked, current_model);
    }

    // Consult the live auto-refreshing `ModelPricingCatalog` (sorted newest-first by `created_unix`).
    let (cat_fast, cat_strong) = catalog.recommend_tiers("openai-codex");
    for tier_model in [cat_strong.as_str(), cat_fast.as_str()] {
        if is_codex_oauth_compatible_model(tier_model) {
            push_unique_model(&mut ranked, tier_model);
        }
    }
    for entry in catalog.newest_models_for_provider("openai", 12) {
        let bare = entry
            .id
            .split_once('/')
            .map(|(_, s)| s)
            .unwrap_or(&entry.id);
        if is_codex_oauth_compatible_model(bare) {
            push_unique_model(&mut ranked, bare);
        }
    }

    if let Some(desc) = lookup_provider_descriptor("openai-codex") {
        if is_codex_oauth_compatible_model(desc.default_model) {
            push_unique_model(&mut ranked, desc.default_model);
        }
    }
    if ranked.is_empty() {
        ranked.push("gpt-5.4".to_string());
    }
    ranked.truncate(6);
    ranked
}

/// Dynamically builds an ordered, deduplicated `xai-auth` OAuth-compatible model roster from
/// `/v1/models-v2` discovery, live catalog entries, and `grok-4.6` default fallback.
pub fn resolve_dynamic_xai_oauth_models(
    explicit_override: Option<&str>,
    current_provider: &str,
    current_model: &str,
    live_xai_models: &[String],
    catalog: &ModelPricingCatalog,
) -> Vec<String> {
    let mut ranked = Vec::new();
    if let Some(ov) = explicit_override
        .map(str::trim)
        .filter(|m| !m.is_empty() && is_xai_oauth_compatible_model(m))
    {
        push_unique_model(&mut ranked, ov);
    }
    for m in live_xai_models {
        let s = m.trim();
        if !s.is_empty() && is_xai_oauth_compatible_model(s) {
            push_unique_model(&mut ranked, s);
        }
    }
    let cur_prov = canonicalize_provider_id(current_provider);
    if matches!(cur_prov.as_str(), "xai" | "xai-auth")
        && is_xai_oauth_compatible_model(current_model)
        && ranked.is_empty()
    {
        push_unique_model(&mut ranked, current_model);
    }
    for entry in catalog.newest_models_for_provider("xai-auth", 8) {
        let bare = entry.id.split_once('/').map(|(_, s)| s).unwrap_or(&entry.id);
        if is_xai_oauth_compatible_model(bare) {
            push_unique_model(&mut ranked, bare);
        }
    }
    push_unique_model(&mut ranked, "grok-4.6");
    push_unique_model(&mut ranked, "grok-4.5");
    ranked.truncate(6);
    ranked
}

/// Dynamically builds an ordered newest-first model roster for any non-Codex provider using
/// live `ModelPricingCatalog` rankings (and live Ollama tags for `ollama`).
pub fn resolve_dynamic_provider_models(
    provider_id: &str,
    explicit_override: Option<&str>,
    fallback_descriptor_model: &str,
    live_ollama_models: &[String],
    catalog: &ModelPricingCatalog,
) -> Vec<String> {
    let mut ranked = Vec::new();
    if let Some(ov) = explicit_override.map(str::trim).filter(|s| !s.is_empty()) {
        push_unique_model(&mut ranked, ov);
    }
    let canon = canonicalize_provider_id(provider_id);
    if canon == "ollama" {
        for m in live_ollama_models {
            push_unique_model(&mut ranked, m);
        }
        push_unique_model(&mut ranked, fallback_descriptor_model);
        ranked.truncate(6);
        return ranked;
    }

    let keep_vendor = matches!(
        canon.as_str(),
        "openrouter"
            | "orcarouter"
            | "codewhale"
            | "nvidia-nim"
            | "nvidia"
            | "together"
            | "fireworks"
            | "deepinfra"
            | "huggingface"
            | "modelscope"
            | "atlascloud"
            | "siliconflow"
            | "siliconflow-cn"
            | "baseten"
            | "novita"
            | "edenai"
            | "zenmux"
    );

    let (cat_fast, cat_strong) = catalog.recommend_tiers(&canon);
    push_unique_model(&mut ranked, &cat_strong);
    push_unique_model(&mut ranked, &cat_fast);
    for entry in catalog.newest_models_for_provider(&canon, 8) {
        let id = if keep_vendor {
            entry.id.as_str()
        } else {
            entry
                .id
                .split_once('/')
                .map(|(_, s)| s)
                .unwrap_or(&entry.id)
        };
        let low = id.to_ascii_lowercase();
        if low.contains("image") || low.contains("audio") || low.contains("embed") {
            continue;
        }
        push_unique_model(&mut ranked, id);
    }
    push_unique_model(&mut ranked, fallback_descriptor_model);
    ranked.truncate(6);
    ranked
}

/// Returns `true` when an HTTP error indicates the selected model slug is unavailable/unsupported
/// on that provider (triggering automatic step-down to `FailoverCandidate::fallback_models`).
pub fn is_model_inaccessible_error(status: u16, body: &str) -> bool {
    if !matches!(status, 400 | 403 | 404) {
        return false;
    }
    let low = body.to_ascii_lowercase();
    low.contains("model_not_found")
        || low.contains("not_in_accessible_catalog")
        || low.contains("does not exist")
        || low.contains("not supported")
        || low.contains("unsupported_model")
        || low.contains("model is not available")
        || low.contains("unknown model")
        || (status == 404 && low.contains("model"))
}

/// Synthesizes an ordered, deduplicated failover chain covering explicit `fallback_providers`,
/// auto-discovered connected subscription/auth plans (`openai-codex` OAuth, `claude-subscription`,
/// etc.), and distinct-slot backup providers on budget exhaustion — dynamically picking the latest
/// live/catalog models for every candidate.
pub fn build_failover_candidates<F>(
    ctx: &AuthPlanFailoverContext<'_>,
    env_lookup: F,
) -> Vec<FailoverCandidate>
where
    F: Fn(&str) -> Option<String>,
{
    let active_canon = canonicalize_provider_id(ctx.active_provider);
    let active_slot = lookup_provider_descriptor(&active_canon)
        .map(|d| d.secret_slot)
        .unwrap_or(active_canon.as_str());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    seen.insert(active_canon.clone());
    for ex in ctx.excluded_providers {
        seen.insert(canonicalize_provider_id(ex));
    }
    let mut out = Vec::new();

    let make_codex_oauth_candidate =
        |explicit_model: Option<&str>, source: &str| -> FailoverCandidate {
            let mut models = resolve_dynamic_codex_models(
                explicit_model.or(ctx.codex_fallback_model_override),
                ctx.active_provider,
                ctx.active_model,
                ctx.live_codex_models,
                ctx.catalog,
            );
            let primary = models.remove(0);
            FailoverCandidate {
                provider_id: "openai-codex".to_string(),
                model_name: primary,
                fallback_models: models,
                api_endpoint: "https://api.openai.com/v1".to_string(),
                api_key: None,
                wire_dialect: WireDialect::OpenAiResponses,
                billing_class: ProviderBillingClass::Subscription,
                uses_codex_oauth: true,
                uses_xai_oauth: false,
                source: source.to_string(),
            }
        };

    let make_xai_oauth_candidate =
        |explicit_model: Option<&str>, source: &str| -> FailoverCandidate {
            let mut models = resolve_dynamic_xai_oauth_models(
                explicit_model,
                ctx.active_provider,
                ctx.active_model,
                ctx.live_xai_models,
                ctx.catalog,
            );
            let primary = models.remove(0);
            FailoverCandidate {
                provider_id: "xai-auth".to_string(),
                model_name: primary,
                fallback_models: models,
                api_endpoint: "https://cli-chat-proxy.grok.com/v1".to_string(),
                api_key: None,
                wire_dialect: WireDialect::OpenAiResponses,
                billing_class: ProviderBillingClass::Subscription,
                uses_codex_oauth: false,
                uses_xai_oauth: true,
                source: source.to_string(),
            }
        };

    let make_dynamic_route_candidate = |provider_id: &str,
                                        explicit_model: Option<&str>,
                                        explicit_key: Option<&str>,
                                        source: &str|
     -> Option<FailoverCandidate> {
        let route = resolve_provider_route(
            provider_id,
            explicit_model,
            None,
            explicit_key,
            None,
            None,
            None,
            ctx.provider_keys,
            ctx.provider_endpoints,
            &env_lookup,
        );
        let requires_key =
            lookup_provider_descriptor(&route.provider_id).is_some_and(|d| d.requires_api_key);
        if requires_key && route.api_key.is_none() {
            return None;
        }
        let mut models = resolve_dynamic_provider_models(
            &route.provider_id,
            explicit_model,
            &route.model_name,
            ctx.live_ollama_models,
            ctx.catalog,
        );
        let primary = models.remove(0);
        Some(FailoverCandidate {
            provider_id: route.provider_id,
            model_name: primary,
            fallback_models: models,
            api_endpoint: route.api_endpoint,
            api_key: route.api_key,
            wire_dialect: route.wire_dialect,
            billing_class: route.billing_class,
            uses_codex_oauth: false,
            uses_xai_oauth: false,
            source: source.to_string(),
        })
    };

    // Tier 1: Explicit user-configured `fallback_providers` (preserving user priority order).
    for raw_entry in ctx.configured_fallbacks {
        let trimmed = raw_entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (raw_prov, model_override) = trimmed
            .split_once(':')
            .map(|(p, m)| (p.trim(), Some(m.trim()).filter(|s| !s.is_empty())))
            .unwrap_or((trimmed, None));
        if is_retired_provider(raw_prov) {
            continue;
        }
        let canon = canonicalize_provider_id(raw_prov);
        if seen.contains(&canon) {
            continue;
        }
        if canon == "openai-codex" && ctx.has_codex_oauth_account {
            seen.insert(canon);
            out.push(make_codex_oauth_candidate(
                model_override,
                "configured_fallback_codex_oauth",
            ));
            continue;
        }
        if canon == "xai-auth" && ctx.has_xai_oauth_account {
            seen.insert(canon);
            out.push(make_xai_oauth_candidate(
                model_override,
                "configured_fallback_xai_oauth",
            ));
            continue;
        }
        if let Some(cand) =
            make_dynamic_route_candidate(&canon, model_override, None, "configured_fallback")
        {
            seen.insert(canon);
            out.push(cand);
        }
    }

    // Tier 2: Auto-discovered connected Subscription / Auth Plans!
    // 2a. Connected ChatGPT / Codex OAuth plan.
    if ctx.has_codex_oauth_account && !seen.contains("openai-codex") {
        let src = if ctx.has_ready_codex_oauth_account {
            "auto_connected_codex_oauth_ready"
        } else {
            "auto_connected_codex_oauth"
        };
        seen.insert("openai-codex".to_string());
        out.push(make_codex_oauth_candidate(None, src));
    }

    // 2a-bis. Connected xAI / Grok OAuth plan (`xai-auth`).
    if ctx.has_xai_oauth_account && !seen.contains("xai-auth") {
        let src = if ctx.has_ready_xai_oauth_account {
            "auto_connected_xai_oauth_ready"
        } else {
            "auto_connected_xai_oauth"
        };
        seen.insert("xai-auth".to_string());
        out.push(make_xai_oauth_candidate(None, src));
    }

    // 2b. Connected Claude Subscription OAuth plan (strictly dedicated OAuth/subscription tokens;
    //     NEVER inherits a depleted `ANTHROPIC_API_KEY`).
    const CLAUDE_SUB_ID: &str = "claude-subscription-directsdk-experimental";
    if !seen.contains(CLAUDE_SUB_ID) {
        let dedicated_sub_token = ctx
            .provider_keys
            .get("claude-subscription")
            .or_else(|| ctx.provider_keys.get(CLAUDE_SUB_ID))
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                env_lookup("CLAUDE_CODE_OAUTH_TOKEN")
                    .or_else(|| env_lookup("ANTHROPIC_AUTH_TOKEN"))
                    .filter(|s| !s.trim().is_empty())
            });
        if let Some(tok) = dedicated_sub_token {
            if let Some(cand) = make_dynamic_route_candidate(
                CLAUDE_SUB_ID,
                None,
                Some(&tok),
                "auto_connected_claude_subscription",
            ) {
                seen.insert(CLAUDE_SUB_ID.to_string());
                out.push(cand);
            }
        }
    }

    // 2c. Any other connected `ProviderBillingClass::Subscription` plan with its OWN dedicated key.
    for desc in PROVIDER_DESCRIPTORS.iter() {
        if desc.retired
            || desc.billing_class != ProviderBillingClass::Subscription
            || seen.contains(desc.id)
            || desc.secret_slot.eq_ignore_ascii_case(active_slot)
        {
            continue;
        }
        let dedicated_key = ctx
            .provider_keys
            .get(desc.secret_slot)
            .or_else(|| ctx.provider_keys.get(desc.id))
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                desc.env_vars
                    .first()
                    .and_then(|ev| env_lookup(ev))
                    .filter(|s| !s.trim().is_empty())
            });
        let Some(key) = dedicated_key else {
            continue;
        };
        if let Some(cand) = make_dynamic_route_candidate(
            desc.id,
            None,
            Some(&key),
            "auto_connected_subscription_plan",
        ) {
            seen.insert(desc.id.to_string());
            out.push(cand);
        }
    }

    // Tier 3: On hard `Budget` exhaustion, consider distinct-slot configured backup providers
    // stored in `provider_keys` so multi-provider users don't terminate when auth plans aren't signed in.
    if ctx.trigger_category == ErrorCategory::Budget {
        for (slot, raw_key) in ctx.provider_keys {
            if raw_key.trim().is_empty() || slot.eq_ignore_ascii_case(active_slot) {
                continue;
            }
            let Some(desc) = lookup_provider_descriptor(slot) else {
                continue;
            };
            if desc.retired
                || seen.contains(desc.id)
                || desc.secret_slot.eq_ignore_ascii_case(active_slot)
            {
                continue;
            }
            if let Some(cand) = make_dynamic_route_candidate(
                desc.id,
                None,
                Some(raw_key),
                "auto_configured_backup_provider",
            ) {
                seen.insert(desc.id.to_string());
                out.push(cand);
            }
        }
    }

    out
}

/// CUA-aware adaptive reasoning effort selector:
/// - Preserves any explicit user override (`low`, `medium`, `high`, `xhigh`, `none`).
/// - On cleanly progressing routine CUA rounds (`is_routine_cua_step && !has_recent_error_signal`),
///   selects `"low"` instead of burning `"high"` reasoning/thinking tokens on every routine click/fill.
/// - Immediately escalates to `"high"` on errors, no-op streaks, oscillation, or complex engineering.
pub fn resolve_cua_aware_reasoning_effort(
    configured: Option<&str>,
    prompt: &str,
    round: usize,
    has_recent_error_signal: bool,
    is_routine_cua_step: bool,
) -> String {
    resolve_resilient_reasoning_effort(
        configured,
        prompt,
        round,
        has_recent_error_signal,
        is_routine_cua_step,
        0.0,
        false,
    )
}

/// Returns `true` when a `Role::User` message is a synthetic runtime envelope (compaction checkpoint,
/// bridge delta, phase anchor, steering note, or liveness intervention) rather than the user's real
/// task objective — preventing keyword heuristics from misclassifying checkpoints as user prompts.
pub fn is_synthetic_runtime_user_message(content: &str) -> bool {
    let t = content.trim_start();
    t.starts_with("LUMI-CONTEXT/1")
        || t.starts_with("[AUTO-ROLL")
        || t.starts_with("[PHASE ANCHOR")
        || t.starts_with("[CUA FINALITY COMPACTION ANCHOR]")
        || t.starts_with("[PROJECT CONTEXT BRIDGE:")
        || t.starts_with("[WORKSPACE BLACKBOARD")
        || t.starts_with("[LIVE USER STEERING OVERRIDE]")
        || t.starts_with("[LIVENESS GUARD")
        || t.starts_with("[MEOW-JOY CI GATE")
        || t.starts_with("[IMMUTABLE MISSION GOAL")
        || t.starts_with("[EPHEMERAL FAST-DIGEST")
        || t.starts_with("[FOCUS-TRAP ESCAPE DIRECTIVE]")
        || t.starts_with("[CUA SESSION BRIDGE")
}

/// Returns `true` when a `Role::Tool` message indicates an ACTUAL tool/command failure rather than
/// source code text containing words like `"panic"` or `"traceback"` inside a successful read.
pub fn tool_message_has_real_error_signal(tool_name: &str, content: &str) -> bool {
    let canon = crate::plumbing::text_tokens::canonical_tool_name(tool_name);
    let is_read_only_probe = matches!(
        canon,
        "view_file"
            | "list_dir"
            | "find_files"
            | "grep_search"
            | "search_symbols"
            | "file_info"
            | "directory_tree"
            | "search_memory"
            | "list_skills"
            | "use_skill"
            | "tool_search"
            | "retrieve_spill_content"
    );
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(content) {
        if val.get("success").and_then(|v| v.as_bool()) == Some(false) {
            return true;
        }
        if is_read_only_probe {
            return false;
        }
        if let Some(err) = val.get("error").and_then(|v| v.as_str()) {
            if !err.trim().is_empty() {
                return true;
            }
        }
        if let Some(out) = val.get("output") {
            if let Some(code) = out.get("exitCode").and_then(|v| v.as_i64()) {
                if code != 0 {
                    return true;
                }
                // Clean exit_0 command: only flag if stderr explicitly carries an error signal.
                return out
                    .get("stderr")
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| !s.trim().is_empty() && prompt_has_error_signal(s));
            }
            if out.get("success").and_then(|v| v.as_bool()) == Some(false) {
                return true;
            }
            if let Some(steps) = out.get("steps").and_then(|v| v.as_array()) {
                return steps.iter().any(|st| {
                    st.get("success").and_then(|v| v.as_bool()) == Some(false)
                        || st
                            .pointer("/output/exitCode")
                            .and_then(|v| v.as_i64())
                            .is_some_and(|c| c != 0)
                });
            }
        }
        return false;
    }
    if is_read_only_probe {
        return false;
    }
    prompt_has_error_signal(content)
}

/// Returns `true` when a multi-round coding turn is progressing cleanly (all recent tools succeeded
/// with zero errors/thrash) on a non-high-complexity user prompt, preventing `round >= 3` from
/// blindly locking rounds 3..31 to `"high"` reasoning effort.
pub fn is_routine_progressing_coding_followup(
    prompt: &str,
    round: usize,
    recent_tools: &[(&str, &str)],
    has_recent_error_signal: bool,
    had_liveness_or_recovery: bool,
) -> bool {
    if round < 2 || has_recent_error_signal || had_liveness_or_recovery || recent_tools.is_empty() {
        return false;
    }
    if resolve_adaptive_reasoning_effort(None, prompt, 1, false) == "high" {
        return false;
    }
    recent_tools.iter().all(|(name, content)| {
        !tool_message_has_real_error_signal(name, content)
            && !content.contains("\"unchangedSincePriorRead\":true")
            && !content.contains("\"efficiencyHint\"")
            && !content.contains("stuck_guard")
            && !content.contains("oscillation_guard")
    })
}

/// Context-pressure- and recovery-aware adaptive reasoning effort resolver:
/// - Always preserves explicit user overrides (`low`, `medium`, `high`, `xhigh`, `none`).
/// - Under severe context pressure (`>= 92%`), gracefully steps adaptive effort down to `"low"`
///   (or `"medium"` at `>= 85%`) so thinking tokens never trigger avoidable `ContextOverflow` loops.
/// - Escalates adaptive effort to `"high"` on liveness-cycle interventions, error signals, or
///   post-failure recovery (when headroom permits).
/// - Steps down to `"low"` on cleanly progressing routine CUA clicks/fills.
#[allow(clippy::too_many_arguments)]
pub fn resolve_resilient_reasoning_effort(
    configured: Option<&str>,
    prompt: &str,
    round: usize,
    has_recent_error_signal: bool,
    is_routine_cua_step: bool,
    context_utilization_pct: f64,
    had_liveness_or_recovery: bool,
) -> String {
    if let Some(raw) = configured.map(str::trim).filter(|s| !s.is_empty()) {
        let low = raw.to_ascii_lowercase();
        if !matches!(low.as_str(), "default" | "auto" | "clear") {
            return raw.to_string();
        }
    }
    if context_utilization_pct >= 92.0 {
        return "low".to_string();
    }
    let clean_prompt = crate::plumbing::wire_projection::strip_runtime_envelopes(prompt);
    if round == 0
        && !has_recent_error_signal
        && !had_liveness_or_recovery
        && crate::plumbing::wire_projection::is_lightweight_conversational_prompt(&clean_prompt)
    {
        return "low".to_string();
    }
    if is_routine_cua_step
        && !has_recent_error_signal
        && !had_liveness_or_recovery
        && !prompt_has_error_signal(&clean_prompt)
    {
        return "low".to_string();
    }
    let base = if had_liveness_or_recovery {
        "high".to_string()
    } else {
        resolve_adaptive_reasoning_effort(configured, &clean_prompt, round, has_recent_error_signal)
    };
    if context_utilization_pct >= 85.0 && matches!(base.as_str(), "high" | "xhigh" | "max") {
        return "medium".to_string();
    }
    base
}
