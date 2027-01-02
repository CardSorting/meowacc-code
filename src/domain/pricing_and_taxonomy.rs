// [LAYER: DOMAIN]
use crate::domain::types::model_catalog::ModelPricingCatalog;
use crate::domain::types::provider_registry::{lookup_provider_descriptor, ProviderBillingClass};
use crate::plumbing::hash_and_math::fnv1a_32;
use serde::{Deserialize, Serialize};

/// Abstract contract for honest provider token billing & error envelope classification.
pub trait IBillingMeter {
    fn honest_cost_summary(&self) -> String;
}

/// Abstract contract for structured HTTP/provider error recoverability classification.
pub trait IErrorClassifier {
    fn is_recoverable_error(&self) -> bool;
}

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

/// Exact or estimated token usage returned from an LLM completion call (`Pricing & Receipts`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProviderTokenUsage {
    #[serde(rename = "promptTokens")]
    pub prompt_tokens: usize,
    #[serde(rename = "completionTokens")]
    pub completion_tokens: usize,
    #[serde(rename = "cachedPromptTokens")]
    pub cached_prompt_tokens: usize,
    #[serde(
        default,
        skip_serializing_if = "is_zero_usize",
        rename = "reasoningTokens"
    )]
    pub reasoning_tokens: usize,
    #[serde(
        default,
        skip_serializing_if = "is_zero_usize",
        rename = "cacheCreationTokens"
    )]
    pub cache_creation_tokens: usize,
    #[serde(
        default,
        skip_serializing_if = "is_zero_usize",
        rename = "cacheCreation1hTokens"
    )]
    pub cache_creation_1h_tokens: usize,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "providerReportedCostUsd"
    )]
    pub provider_reported_cost_usd: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "accumulatedRoundCostUsd"
    )]
    pub accumulated_round_cost_usd: Option<f64>,
    #[serde(rename = "isExact")]
    pub is_exact: bool,
}

impl ProviderTokenUsage {
    pub fn accumulate(&mut self, other: &Self) {
        let was_empty = self.prompt_tokens == 0
            && self.completion_tokens == 0
            && self.cached_prompt_tokens == 0
            && self.reasoning_tokens == 0
            && self.cache_creation_tokens == 0
            && !self.is_exact;
        let clamped_other_cached = other.cached_prompt_tokens.min(other.prompt_tokens);
        let clamped_other_cc_1h = other
            .cache_creation_1h_tokens
            .min(other.cache_creation_tokens);
        self.prompt_tokens = self.prompt_tokens.saturating_add(other.prompt_tokens);
        self.completion_tokens = self
            .completion_tokens
            .saturating_add(other.completion_tokens);
        self.cached_prompt_tokens = self
            .cached_prompt_tokens
            .saturating_add(clamped_other_cached)
            .min(self.prompt_tokens);
        self.reasoning_tokens = self.reasoning_tokens.saturating_add(other.reasoning_tokens);
        self.cache_creation_tokens = self
            .cache_creation_tokens
            .saturating_add(other.cache_creation_tokens);
        self.cache_creation_1h_tokens = self
            .cache_creation_1h_tokens
            .saturating_add(clamped_other_cc_1h)
            .min(self.cache_creation_tokens);
        let other_reported = other
            .provider_reported_cost_usd
            .filter(|c| c.is_finite() && *c >= 0.0);
        self.provider_reported_cost_usd = if was_empty {
            other_reported
        } else {
            match (self.provider_reported_cost_usd, other_reported) {
                (Some(a), Some(b)) => Some(a + b),
                _ => None,
            }
        };
        if let Some(rc) = other
            .accumulated_round_cost_usd
            .filter(|c| c.is_finite() && *c >= 0.0)
        {
            self.accumulated_round_cost_usd =
                Some(self.accumulated_round_cost_usd.unwrap_or(0.0) + rc);
        }
        self.is_exact = if was_empty {
            other.is_exact
        } else {
            self.is_exact && other.is_exact
        };
    }

    pub fn record_round_cost(&mut self, round_usd: Option<f64>) {
        if let Some(c) = round_usd.filter(|v| v.is_finite() && *v >= 0.0) {
            self.accumulated_round_cost_usd =
                Some(self.accumulated_round_cost_usd.unwrap_or(0.0) + c);
        }
    }
}

/// Returns `(input_multiplier, output_multiplier)` for single-request >200K long-context tiers
/// on Anthropic Claude and Google Gemini 2.5/3.x/4.x models.
fn long_context_multipliers(provider: &str, model: &str, prompt_tokens: usize) -> (f64, f64) {
    if prompt_tokens <= 200_000 {
        return (1.0, 1.0);
    }
    let is_claude = provider.contains("anthropic") || model.contains("claude");
    let is_gemini_tiered = (provider.contains("gemini")
        || provider == "google"
        || model.contains("gemini"))
        && (model.contains("gemini-2.5")
            || model.contains("gemini-3")
            || model.contains("gemini-4"))
        && !model.contains("flash-lite")
        && !model.contains("nano");
    if is_claude || is_gemini_tiered {
        (2.0, 1.5)
    } else {
        (1.0, 1.0)
    }
}

/// Codewhale Honest Pricing invariant (`pricing.rs`): an unrecognized model is NEVER shown as `$0.00`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingMetering {
    Metered {
        usd_cost: f64,
        input_per_million: f64,
        output_per_million: f64,
        cached_per_million: f64,
    },
    LocalNoBill,
    Subscription,
    Unknown,
}

impl BillingMetering {
    /// Evaluates token billing against the embedded 2026 frontier baseline (pure zero-I/O entrypoint).
    pub fn evaluate(
        provider: &str,
        model: &str,
        endpoint: &str,
        usage: &ProviderTokenUsage,
    ) -> Self {
        let baseline = ModelPricingCatalog::embedded_baseline();
        Self::evaluate_with_catalog(provider, model, endpoint, usage, &baseline)
    }

    /// Evaluates token billing against a live/cached [`ModelPricingCatalog`] (`https://openrouter.ai/api/v1/models`).
    /// Unrecognized models strictly return [`BillingMetering::Unknown`] (`"unknown"`), never `$0.0000`.
    pub fn evaluate_with_catalog(
        provider: &str,
        model: &str,
        endpoint: &str,
        usage: &ProviderTokenUsage,
        catalog: &ModelPricingCatalog,
    ) -> Self {
        let p = provider.trim().to_ascii_lowercase();
        let m = model.trim().to_ascii_lowercase();
        let ep = endpoint.trim().to_ascii_lowercase();

        if let Some(desc) = lookup_provider_descriptor(&p) {
            match desc.billing_class {
                ProviderBillingClass::LocalNoBill => return Self::LocalNoBill,
                ProviderBillingClass::Subscription => return Self::Subscription,
                ProviderBillingClass::Metered => {}
            }
        }
        if p == "ollama"
            || p.contains("apple")
            || m.starts_with("apple-")
            || m.ends_with(":local")
            || ep.contains("127.0.0.1:11434")
            || ep.contains("localhost:11434")
        {
            return Self::LocalNoBill;
        }
        if p == "openai-codex" || p == "xai-auth" || p.contains("subscription") || p == "scripted" {
            return Self::Subscription;
        }

        let catalog_entry = catalog.lookup(provider, model);

        if let Some(round_cost) = usage
            .accumulated_round_cost_usd
            .or(usage.provider_reported_cost_usd)
            .filter(|c| c.is_finite() && *c >= 0.0)
        {
            let (in_rate, out_rate, cache_rate) = catalog_entry
                .map(|e| (e.input_per_million, e.output_per_million, e.cached_per_million))
                .unwrap_or((0.0, 0.0, 0.0));
            return Self::Metered {
                usd_cost: round_cost,
                input_per_million: in_rate,
                output_per_million: out_rate,
                cached_per_million: cache_rate,
            };
        }

        let Some(entry) = catalog_entry else {
            return Self::Unknown;
        };

        let (in_mult, out_mult) = long_context_multipliers(&p, &m, usage.prompt_tokens);
        let in_rate = entry.input_per_million * in_mult;
        let out_rate = entry.output_per_million * out_mult;
        let cache_rate = entry.cached_per_million * in_mult;
        let cache_write_5m_rate =
            entry.cache_write_per_million.unwrap_or(entry.input_per_million * 1.25) * in_mult;
        let cache_write_1h_rate = entry.input_per_million * 2.0 * in_mult;

        let cached_in = usage.cached_prompt_tokens.min(usage.prompt_tokens);
        let cache_create_total = usage
            .cache_creation_tokens
            .min(usage.prompt_tokens.saturating_sub(cached_in));
        let cache_create_1h = usage.cache_creation_1h_tokens.min(cache_create_total);
        let cache_create_5m = cache_create_total.saturating_sub(cache_create_1h);
        let uncached_in = usage
            .prompt_tokens
            .saturating_sub(cached_in)
            .saturating_sub(cache_create_total);
        let raw_usd = (uncached_in as f64 * in_rate / 1_000_000.0)
            + (cache_create_5m as f64 * cache_write_5m_rate / 1_000_000.0)
            + (cache_create_1h as f64 * cache_write_1h_rate / 1_000_000.0)
            + (cached_in as f64 * cache_rate / 1_000_000.0)
            + (usage.completion_tokens as f64 * out_rate / 1_000_000.0);
        let usd_cost = if raw_usd.is_finite() && raw_usd >= 0.0 {
            raw_usd
        } else {
            0.0
        };

        Self::Metered {
            usd_cost,
            input_per_million: in_rate,
            output_per_million: out_rate,
            cached_per_million: cache_rate,
        }
    }

    pub fn format_honest(&self) -> String {
        match self {
            Self::Metered { usd_cost, .. } => format!("${usd_cost:.4}"),
            Self::LocalNoBill => "$0.0000 (local)".to_string(),
            Self::Subscription => "subscription".to_string(),
            Self::Unknown => "unknown".to_string(),
        }
    }

    pub fn kind_slug(&self) -> &'static str {
        match self {
            Self::Metered { .. } => "metered",
            Self::LocalNoBill => "local_no_bill",
            Self::Subscription => "subscription",
            Self::Unknown => "unknown",
        }
    }

    pub fn metered_usd(&self) -> Option<f64> {
        match self {
            Self::Metered { usd_cost, .. } if usd_cost.is_finite() && *usd_cost >= 0.0 => {
                Some(*usd_cost)
            }
            _ => None,
        }
    }
}

/// Structured error taxonomy distilled from Codewhale (`crates/error-taxonomy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCategory {
    Authentication,
    Authorization,
    Budget,
    RateLimit,
    Timeout,
    Network,
    ContextOverflow,
    InvalidInput,
    ServerTransient,
    Cancelled,
}

pub const CREDENTIAL_REJECTED_UNSENT_CODE: &str = "llm_auth_rejected_unsent";

/// Actionable error envelope distinguishing non-recoverable 402/spent-balance from retryable 429 rate limits.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorEnvelope {
    pub category: ErrorCategory,
    pub recoverable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub message: String,
    pub remediation: String,
}

impl ErrorEnvelope {
    pub fn classify_http(status: u16, body: &str, had_side_effects: bool) -> Self {
        let lower = body.to_ascii_lowercase();
        let is_spent_balance =
            crate::plumbing::cua_context_budget::classify_budget_exhaustion_body(status, body);

        if is_spent_balance {
            return Self {
                category: ErrorCategory::Budget,
                recoverable: false,
                code: Some("spent_balance_or_quota".to_string()),
                message: format!("HTTP {status}: Account quota or credit balance exhausted."),
                remediation: "Top up billing credits, connect ChatGPT/Codex OAuth for automatic fallback, or switch via `/model` (`F3`)."
                    .to_string(),
            };
        }

        match status {
            401 => Self {
                category: ErrorCategory::Authentication,
                recoverable: false,
                code: if !had_side_effects {
                    Some(CREDENTIAL_REJECTED_UNSENT_CODE.to_string())
                } else {
                    Some("auth_invalid_key".to_string())
                },
                message: "HTTP 401: Missing or rejected API key.".to_string(),
                remediation: "Configure a valid key via `heav3ns-micro init`, environment variable, or Model Picker (`F3`).".to_string(),
            },
            403 => Self {
                category: ErrorCategory::Authorization,
                recoverable: false,
                code: if !had_side_effects {
                    Some(CREDENTIAL_REJECTED_UNSENT_CODE.to_string())
                } else {
                    Some("auth_forbidden".to_string())
                },
                message: "HTTP 403: Provider refused access to the requested model or endpoint.".to_string(),
                remediation: "Verify model access permissions or switch models with `/model`.".to_string(),
            },
            429 => Self {
                category: ErrorCategory::RateLimit,
                recoverable: true,
                code: Some("rate_limited".to_string()),
                message: "HTTP 429: Provider rate limit reached; applying jittered backoff.".to_string(),
                remediation: "Automatic exponential backoff active; switch to a secondary model if sustained.".to_string(),
            },
            400 | 413 if lower.contains("context_length") || lower.contains("too many tokens") || lower.contains("maximum context") => Self {
                category: ErrorCategory::ContextOverflow,
                recoverable: false,
                code: Some("context_window_exceeded".to_string()),
                message: format!("HTTP {status}: Request exceeded model context window."),
                remediation: "Run `/compact` to compress session history or switch to a larger-context model.".to_string(),
            },
            408 | 504 => Self {
                category: ErrorCategory::Timeout,
                recoverable: true,
                code: Some("upstream_timeout".to_string()),
                message: format!("HTTP {status}: Upstream gateway timeout."),
                remediation: "Retrying with bounded backoff.".to_string(),
            },
            500 | 502 | 503 | 529 => Self {
                category: ErrorCategory::ServerTransient,
                recoverable: true,
                code: Some("upstream_transient".to_string()),
                message: format!("HTTP {status}: Transient provider capacity/server error."),
                remediation: "Retrying with jittered backoff.".to_string(),
            },
            _ => Self {
                category: ErrorCategory::InvalidInput,
                recoverable: false,
                code: Some(format!("http_{status}")),
                message: format!("HTTP {status}: {body}"),
                remediation: "Inspect model name (`heav3ns-micro doctor`) and outbound payload (`/preview-request`).".to_string(),
            },
        }
    }
}

/// Computes bounded exponential backoff with deterministic `50%..100%` jitter, honoring `Retry-After` headers.
pub fn compute_retry_delay_ms(
    attempt: u32,
    category: ErrorCategory,
    retry_after_ms: Option<u64>,
    is_scripted_provider: bool,
) -> u64 {
    if is_scripted_provider {
        return 1;
    }
    if let Some(ra) = retry_after_ms {
        return ra.clamp(50, 30_000);
    }
    let base_ms: u64 = match category {
        ErrorCategory::RateLimit => 600u64.saturating_mul(1u64 << attempt.min(5)),
        _ => 250u64.saturating_mul(1u64 << attempt.min(4)),
    };
    let capped = base_ms.min(15_000);
    let jitter_pct = 50 + (fnv1a_32(&attempt.to_le_bytes()) as u64 % 51);
    (capped * jitter_pct) / 100
}

/// Per-tenant decorrelated retry backoff delegating to pure `plumbing::tenant_stream_seal` (`G188`).
pub fn compute_tenant_jittered_retry_delay_ms(tenant_id: &str, attempt: u32, category: ErrorCategory, retry_after_ms: Option<u64>, is_scripted_provider: bool) -> u64 {
    crate::plumbing::tenant_stream_seal::compute_tenant_jittered_delay_ms(tenant_id, attempt, category == ErrorCategory::RateLimit, retry_after_ms, is_scripted_provider)
}

/// Same-provider model routing receipt (`/model auto`) — NEVER cross-routes incompatible provider model IDs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoRouteDecision {
    pub selected_model: String,
    pub tier: String,
    pub reason: String,
}

/// Resolves a safe fallback model strictly compatible with the active provider using the embedded baseline.
pub fn resolve_compatible_fallback_model(
    provider: &str,
    primary_model: &str,
    configured_fallback: Option<&str>,
) -> Option<String> {
    let baseline = ModelPricingCatalog::embedded_baseline();
    resolve_compatible_fallback_model_with_catalog(
        provider,
        primary_model,
        configured_fallback,
        &baseline,
    )
}

/// Validates whether a model identifier is compatible with the ChatGPT OAuth Codex backend
/// (`https://chatgpt.com/backend-api/codex/responses`), rejecting API-only `-pro` and cross-vendor models.
pub fn is_codex_oauth_compatible_model(model: &str) -> bool {
    let low = model.trim().to_ascii_lowercase();
    if low.is_empty() || low.contains('/') {
        return false;
    }
    if ["claude", "gemini", "grok", "deepseek", "qwen", "mistral", "llama"]
        .iter()
        .any(|v| low.contains(v))
    {
        return false;
    }
    if low.ends_with("-pro")
        || ["-pro-", "deep-research", "realtime", "audio", "image", "embed"]
            .iter()
            .any(|v| low.contains(v))
    {
        return false;
    }
    ["gpt-", "codex", "o1", "o3", "o4"]
        .iter()
        .any(|p| low.starts_with(p))
}

pub use crate::plumbing::oauth_pkce::is_xai_oauth_compatible_model;

/// Resolves a safe fallback model strictly compatible with the active provider using the live/cached [`ModelPricingCatalog`].
pub fn resolve_compatible_fallback_model_with_catalog(
    provider: &str,
    primary_model: &str,
    configured_fallback: Option<&str>,
    catalog: &ModelPricingCatalog,
) -> Option<String> {
    let p = provider.trim().to_ascii_lowercase();
    if matches!(p.as_str(), "openai-codex" | "codex" | "chatgpt-codex") {
        // Under ChatGPT OAuth Codex, never escalate to OpenRouter/API-only catalog tiers (e.g. `*-pro`);
        // only honor an explicitly configured, Codex-OAuth-compatible fallback distinct from primary.
        return configured_fallback
            .map(str::trim)
            .filter(|fb| {
                !fb.is_empty() && *fb != primary_model && is_codex_oauth_compatible_model(fb)
            })
            .map(String::from);
    }
    if matches!(p.as_str(), "xai-auth" | "xai-oauth" | "grok-oauth" | "supergrok") {
        return configured_fallback
            .map(str::trim)
            .filter(|fb| !fb.is_empty() && *fb != primary_model && is_xai_oauth_compatible_model(fb))
            .map(String::from)
            .or_else(|| Some(if primary_model != "grok-4.6" { "grok-4.6" } else { "grok-4.5" }.to_string()));
    }
    if p == "scripted" || p == "ollama" {
        if let Some(fb) = configured_fallback.filter(|f| *f != primary_model) {
            return Some(fb.to_string());
        }
        if p == "scripted" {
            return None;
        }
    }
    if let Some(fb) = configured_fallback {
        let fb_low = fb.to_ascii_lowercase();
        let vendor = ModelPricingCatalog::canonical_vendor_prefix(provider);
        let is_gateway = matches!(
            p.as_str(),
            "openrouter"
                | "orcarouter"
                | "edenai"
                | "zenmux"
                | "codewhale"
                | "bedrock"
                | "azure"
        );
        let cross_provider_mismatch = !is_gateway
            && match vendor {
                "anthropic" => !fb_low.contains("claude"),
                "google" => !fb_low.contains("gemini"),
                "deepseek" => !fb_low.contains("deepseek"),
                "x-ai" => !fb_low.contains("grok"),
                "openai" => {
                    fb_low.contains("claude")
                        || fb_low.contains("gemini")
                        || fb_low.contains("grok")
                        || fb_low.contains("deepseek")
                }
                v if !v.is_empty() => {
                    fb_low.contains("claude")
                        || fb_low.contains("gemini")
                        || fb_low.contains("grok")
                        || fb_low.starts_with("gpt-")
                        || fb_low.starts_with("o1")
                        || fb_low.starts_with("o3")
                        || fb_low.starts_with("o4")
                }
                _ => false,
            };
        if !cross_provider_mismatch && fb != primary_model {
            return Some(fb.to_string());
        }
    }
    let (fast, strong) = catalog.recommend_tiers(provider);
    if fast != primary_model {
        Some(fast)
    } else if strong != primary_model {
        Some(strong)
    } else {
        None
    }
}

/// Evaluates `/model auto` routing within the active provider family using the embedded baseline.
pub fn select_auto_routed_model(
    provider: &str,
    configured_model: &str,
    prompt: &str,
) -> AutoRouteDecision {
    let baseline = ModelPricingCatalog::embedded_baseline();
    select_auto_routed_model_with_catalog(provider, configured_model, prompt, &baseline)
}

/// Evaluates `/model auto` routing dynamically against the live/refreshed [`ModelPricingCatalog`],
/// automatically selecting the newest fast or strong frontier model for the active provider.
pub fn select_auto_routed_model_with_catalog(
    provider: &str,
    configured_model: &str,
    prompt: &str,
    catalog: &ModelPricingCatalog,
) -> AutoRouteDecision {
    if !configured_model.eq_ignore_ascii_case("auto") {
        return AutoRouteDecision {
            selected_model: configured_model.to_string(),
            tier: "declared".to_string(),
            reason: "Explicitly configured model".to_string(),
        };
    }
    let clean_prompt = crate::plumbing::wire_projection::strip_runtime_envelopes(prompt);
    let lower = clean_prompt.to_ascii_lowercase();
    let needs_deep = clean_prompt.len() > 600
        || lower.contains("architect")
        || lower.contains("refactor")
        || lower.contains("audit")
        || lower.contains("bug")
        || lower.contains("security")
        || lower.contains("implement");

    let (fast, strong) = catalog.recommend_tiers(provider);

    if needs_deep {
        AutoRouteDecision {
            selected_model: strong,
            tier: "strong".to_string(),
            reason: format!(
                "Multi-step engineering/audit complexity routed via {}",
                catalog.source
            ),
        }
    } else {
        AutoRouteDecision {
            selected_model: fast,
            tier: "fast".to_string(),
            reason: format!(
                "Direct lightweight query routed to fast tier via {}",
                catalog.source
            ),
        }
    }
}

/// Detects compiler, runtime, HTTP, or test failure signals in prompt or tool output text.
pub fn prompt_has_error_signal(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    low.contains("error[e")
        || low.contains("http 400")
        || low.contains("http 500")
        || low.contains("http 502")
        || low.contains("http 503")
        || low.contains("panic")
        || low.contains("traceback")
        || low.contains("stack trace")
        || low.contains("unsupported_value")
        || low.contains("invalid_request_error")
        || low.contains("segmentation fault")
        || low.contains("assertion failed")
}

/// Resolves the effective reasoning effort for a turn across all models and providers.
///
/// - Explicit user overrides (`low`, `medium`, `high`, `xhigh`, `none`) are preserved as-is
///   (and safely clamped by the infrastructure shaper if a model forbids `none`).
/// - Adaptive/default mode (`None`, `"default"`, `"auto"`, `"clear"`) always selects
///   `"medium"` for focused/direct tasks and escalates to `"high"` for complex engineering,
///   debugging, architecture, audit, multi-round tool synthesis, or error recovery tasks.
pub fn resolve_adaptive_reasoning_effort(
    configured: Option<&str>,
    prompt: &str,
    round: usize,
    has_recent_error_signal: bool,
) -> String {
    if let Some(raw) = configured.map(str::trim).filter(|s| !s.is_empty()) {
        let low = raw.to_ascii_lowercase();
        if !matches!(low.as_str(), "default" | "auto" | "clear") {
            return raw.to_string();
        }
    }

    let clean_prompt = crate::plumbing::wire_projection::strip_runtime_envelopes(prompt);
    if round >= 3 || has_recent_error_signal || prompt_has_error_signal(&clean_prompt) {
        return "high".to_string();
    }

    let trimmed = clean_prompt.trim();
    if trimmed.len() >= 380 || trimmed.matches("```").count() >= 2 {
        return "high".to_string();
    }

    let lower = trimmed.to_ascii_lowercase();
    const HIGH_SIGNALS: &[&str] = &[
        "architect",
        "refactor",
        "audit",
        "debug",
        "diagnose",
        "root cause",
        "security",
        "vulnerab",
        "race condition",
        "deadlock",
        "concurren",
        "migration",
        "migrate",
        "optimize",
        "benchmark",
        "algorithm",
        "proof",
        "design",
        "harden",
        "resilien",
        "comprehensive",
        "deeply",
        "thorough",
        "investigate",
        "implement",
        "protocol",
        "invariant",
        "formal",
        "review",
        "strategy",
        "zenith",
        "bug",
        "crash",
        "failure",
        "test suite",
        "memory leak",
    ];
    if HIGH_SIGNALS.iter().any(|kw| lower.contains(kw)) {
        "high".to_string()
    } else {
        "medium".to_string()
    }
}

#[cfg(test)]
mod adaptive_reasoning_tests {
    use super::*;

    #[test]
    fn test_adaptive_reasoning_effort_scales_medium_to_high_by_task() {
        assert_eq!(
            resolve_adaptive_reasoning_effort(None, "What is 2 + 2?", 1, false),
            "medium"
        );
        assert_eq!(
            resolve_adaptive_reasoning_effort(Some("default"), "List files", 1, false),
            "medium"
        );
        assert_eq!(
            resolve_adaptive_reasoning_effort(
                None,
                "Audit the auth race condition and refactor",
                1,
                false
            ),
            "high"
        );
        assert_eq!(
            resolve_adaptive_reasoning_effort(None, "Continue", 3, false),
            "high"
        );
        assert_eq!(
            resolve_adaptive_reasoning_effort(None, "Retry", 1, true),
            "high"
        );
        assert_eq!(
            resolve_adaptive_reasoning_effort(Some("low"), "Audit everything", 5, true),
            "low"
        );
    }

    #[test]
    fn test_cache_creation_billing_and_usage_clamping() {
        let u_anth = ProviderTokenUsage {
            prompt_tokens: 10_000,
            completion_tokens: 500,
            cached_prompt_tokens: 7_000,
            reasoning_tokens: 200,
            cache_creation_tokens: 2_000,
            is_exact: true,
            ..Default::default()
        };
        if let BillingMetering::Metered {
            usd_cost,
            input_per_million,
            output_per_million,
            cached_per_million,
        } = BillingMetering::evaluate(
            "anthropic",
            "claude-sonnet-4",
            "https://api.anthropic.com",
            &u_anth,
        ) {
            let expected = (1000.0 * input_per_million
                + 2000.0 * input_per_million * 1.25
                + 7000.0 * cached_per_million
                + 500.0 * output_per_million)
                / 1_000_000.0;
            assert!((usd_cost - expected).abs() < 1e-9);
        } else {
            panic!("expected Metered billing for claude-sonnet-4");
        }

        let mut acc = ProviderTokenUsage::default();
        acc.accumulate(&ProviderTokenUsage {
            prompt_tokens: 1000,
            completion_tokens: 200,
            cached_prompt_tokens: 1500,
            reasoning_tokens: 120,
            cache_creation_tokens: 100,
            is_exact: true,
            ..Default::default()
        });
        assert_eq!(acc.cached_prompt_tokens, 1000);
        assert_eq!(acc.reasoning_tokens, 120);
        assert_eq!(acc.cache_creation_tokens, 100);
        assert!(acc.is_exact);
    }
}
