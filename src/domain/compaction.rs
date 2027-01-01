// [LAYER: DOMAIN]
use crate::domain::providers::factory::global_provider_factory;
use crate::domain::providers::traits::IProviderFactory;
use crate::domain::types::model_catalog::ModelPricingCatalog;
use crate::domain::types::provider_registry::{
    canonicalize_provider_id, lookup_provider_descriptor, ProviderBillingClass,
};
use serde::{Deserialize, Serialize};

pub const CONTEXT_CHECKPOINT_PREFIX: &str = "LUMI-CONTEXT/1";
pub const DEFAULT_CONFIGURED_CONTEXT_WINDOW: usize = 128_000;
/// Soft economic pre-cliff compaction trigger ONLY for metered Anthropic models that charge a
/// 2x long-context surcharge past 200K tokens when CUA/spend-cap governance is active.
pub const METERED_200K_CLIFF_SOFT_TRIGGER_TOKENS: usize = 172_000;
pub const METERED_200K_CLIFF_SOFT_TARGET_TOKENS: usize = 120_000;
pub type CheckpointId = String;

/// Abstract contract for context window budget and compaction strategies.
pub trait ICompactionPolicy {
    fn is_forced(&self) -> bool;
}

/// Resolves the authoritative catalog context window for `(provider, model)` from the live
/// `ModelPricingCatalog` and static `ProviderFactory` model descriptors (`0%` I/O).
pub fn resolve_catalog_context_window(
    provider: &str,
    model: &str,
    catalog: Option<&ModelPricingCatalog>,
) -> Option<usize> {
    let from_pricing = catalog
        .and_then(|c| c.lookup(provider, model))
        .map(|e| e.context_length)
        .filter(|&w| w >= 4_096);
    let resolved_factory = global_provider_factory().resolve_model(provider, model);
    let from_factory = (resolved_factory.is_catalog_model
        && resolved_factory.context_window_tokens >= 4_096)
        .then_some(resolved_factory.context_window_tokens as usize);
    match (from_pricing, from_factory) {
        (Some(p), Some(f)) => Some(p.max(f)),
        (Some(p), None) => Some(p),
        (None, Some(f)) => Some(f),
        (None, None) => None,
    }
}

/// Resolves the effective context window for `(provider, model)` without ever hard-clamping
/// 200K/400K/1M/2M catalog models down to a stale default (`128K` or `140K`):
/// - When `configured_window` is `0` or the generic `128_000` default, automatically unlocks the
///   full catalog context window (`200K`, `256K`, `400K`, `1M`, `2M`).
/// - When failing over to a smaller-window model (`configured_window > catalog_window`), down-clamps
///   safely to the active model's real window to prevent avoidable `ContextOverflow` errors.
/// - When the caller explicitly configured a custom sub-window cap (e.g., `16_000` / `32_000`),
///   respects that cap.
pub fn resolve_effective_context_window(
    provider: &str,
    model: &str,
    configured_window: usize,
    catalog: Option<&ModelPricingCatalog>,
) -> usize {
    let floor = configured_window.max(4_096);
    let Some(cat) = resolve_catalog_context_window(provider, model, catalog) else {
        return floor;
    };
    if configured_window == 0
        || configured_window == DEFAULT_CONFIGURED_CONTEXT_WINDOW
        || configured_window > cat
    {
        cat
    } else {
        floor
    }
}

/// Estimates dedicated thinking/reasoning token headroom to reserve so high-reasoning turns
/// never starve input/output budgets or trigger avoidable `ContextOverflow` failures.
pub fn estimate_reasoning_headroom_tokens(
    reasoning_effort: Option<&str>,
    context_window_tokens: usize,
) -> usize {
    let raw = match reasoning_effort
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("none" | "off" | "disabled" | "false") => 0,
        Some("low" | "minimal" | "min" | "fast") => 1_024,
        Some("medium" | "med" | "balanced") => 4_096,
        Some("xhigh" | "max" | "ultra" | "highest" | "extrahigh") => 16_384,
        Some("high" | "deep") => 8_192,
        _ => 2_048,
    };
    raw.min(context_window_tokens / 4)
}

/// Returns `true` ONLY for metered Anthropic API models subject to Anthropic's >200K 2x
/// long-context pricing surcharge. Never matches subscriptions (`claude-subscription`,
/// `openai-codex`), local models, OpenAI, Gemini, or open-weights hubs.
pub fn is_metered_anthropic_200k_cliff(provider: &str, model: &str) -> bool {
    let canon = canonicalize_provider_id(provider);
    if canon != "anthropic" {
        return false;
    }
    let is_metered = lookup_provider_descriptor(&canon)
        .map(|d| d.billing_class == ProviderBillingClass::Metered)
        .unwrap_or(false);
    if !is_metered {
        return false;
    }
    model.trim().to_ascii_lowercase().contains("claude")
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ContextBudgetInfo {
    pub context_window_tokens: usize,
    pub reserved_output_tokens: usize,
    pub safety_margin_tokens: usize,
    pub available_input_tokens: usize,
    pub compaction_trigger_tokens: usize,
    pub target_input_tokens: usize,
}

impl ContextBudgetInfo {
    pub fn calculate(context_window_tokens: usize, requested_output_tokens: usize) -> Self {
        Self::calculate_with_reasoning(context_window_tokens, requested_output_tokens, None)
    }

    pub fn calculate_with_reasoning(
        context_window_tokens: usize,
        requested_output_tokens: usize,
        reasoning_effort: Option<&str>,
    ) -> Self {
        let window = context_window_tokens.max(4_096);
        let reserved_out = requested_output_tokens.clamp(256, window / 2);
        let reasoning_headroom = estimate_reasoning_headroom_tokens(reasoning_effort, window);
        let base_safety = (window / 20).clamp(256, 16_384);
        let safety = base_safety
            .saturating_add(reasoning_headroom)
            .min(window / 3);
        let available_in = window.saturating_sub(reserved_out + safety).max(1_024);
        Self {
            context_window_tokens: window,
            reserved_output_tokens: reserved_out,
            safety_margin_tokens: safety,
            available_input_tokens: available_in,
            compaction_trigger_tokens: ((available_in as u64 * 80) / 100) as usize,
            target_input_tokens: ((available_in as u64 * 60) / 100) as usize,
        }
    }

    /// Model- and catalog-aware context budget calculation:
    /// - Resolves the active model's real catalog window (`200K`, `400K`, `1M`, `2M`, etc.) —
    ///   NEVER hard-clamps catalog models back to `140K` tokens!
    /// - Reserves reasoning/thinking headroom proportional to `reasoning_effort`.
    /// - Only applies a soft pre-200K economic cliff guard (`172K` trigger / `120K` target) on
    ///   metered Anthropic `claude-*` API calls when CUA-heavy or spend-capped (`apply_economic_cliff_guard`).
    #[allow(clippy::too_many_arguments)]
    pub fn calculate_for_model(
        provider: &str,
        model: &str,
        configured_window: usize,
        requested_output_tokens: usize,
        reasoning_effort: Option<&str>,
        catalog: Option<&ModelPricingCatalog>,
        apply_economic_cliff_guard: bool,
    ) -> Self {
        let effective_window =
            resolve_effective_context_window(provider, model, configured_window, catalog);
        let mut info =
            Self::calculate_with_reasoning(effective_window, requested_output_tokens, reasoning_effort);
        if apply_economic_cliff_guard
            && effective_window > 200_000
            && is_metered_anthropic_200k_cliff(provider, model)
        {
            info.compaction_trigger_tokens = info
                .compaction_trigger_tokens
                .min(METERED_200K_CLIFF_SOFT_TRIGGER_TOKENS);
            info.target_input_tokens = info
                .target_input_tokens
                .min(METERED_200K_CLIFF_SOFT_TARGET_TOKENS);
        }
        info
    }

    /// Proportional emergency compaction target scaling cleanly with the real model window
    /// (50% of available input tokens, never hard-clamped down to 48K on 1M/2M models).
    #[inline]
    pub fn emergency_target_tokens(&self) -> usize {
        (self.available_input_tokens / 2).max(1_024)
    }

    /// Dynamic per-turn prompt ingestion budget scaling with the real model window (`35%` of
    /// available input, capped at `256K` for single-turn ergonomics rather than a tight `48K` ceiling).
    #[inline]
    pub fn max_prompt_ingest_tokens(&self) -> usize {
        ((self.available_input_tokens as u64 * 35) / 100).clamp(3_000, 256_000) as usize
    }

    /// Returns input utilization percentage in `[0.0, 200.0]`.
    #[inline]
    pub fn utilization_pct(&self, used_tokens: usize) -> f64 {
        if self.available_input_tokens == 0 {
            return 100.0;
        }
        ((used_tokens as f64 / self.available_input_tokens as f64) * 100.0).clamp(0.0, 200.0)
    }
}

#[derive(Debug, Clone, Default)]
pub struct CompactionPolicy {
    pub max_messages: Option<usize>,
    pub max_input_tokens: Option<usize>,
    pub trigger_input_tokens: Option<usize>,
    pub target_input_tokens: Option<usize>,
    pub reserved_tokens: usize,
    pub preserve_recent_turns: usize,
    pub summary_max_tokens: usize,
    pub force: bool,
}

impl ICompactionPolicy for CompactionPolicy {
    fn is_forced(&self) -> bool {
        self.force
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactionReport {
    pub compacted: bool,
    pub input_message_count: usize,
    pub output_message_count: usize,
    pub input_tokens: usize,
    pub output_tokens: usize,
    pub summarized_message_count: usize,
    pub checkpoint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default)]
    pub pruned_tool_outputs: usize,
    #[serde(default)]
    pub anchors_reinjected: bool,
}
