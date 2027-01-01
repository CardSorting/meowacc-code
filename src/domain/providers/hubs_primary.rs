// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

#[derive(Debug, Default)]
pub struct OpenRouterProviderModule;

impl OpenRouterProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for OpenRouterProviderModule {
    fn id(&self) -> &'static str {
        "openrouter"
    }

    fn display_name(&self) -> &'static str {
        "OpenRouter"
    }

    fn monogram(&self) -> &'static str {
        "OR"
    }

    fn color_hex(&self) -> &'static str {
        "#8b5cf6"
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::FastRouter
    }

    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }

    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }

    fn best_for(&self) -> &'static str {
        "Single-key multi-lab routing & fallback aggregation"
    }

    fn billing_hint(&self) -> &'static str {
        "Unified credits"
    }

    fn docs_url(&self) -> &'static str {
        "https://openrouter.ai/models"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["open-router"]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        vec![FactoryModelDescriptor {
            id: "openrouter/auto".to_string(),
            display_name: "OpenRouter Auto".to_string(),
            role: "Meta Router".to_string(),
            summary: "Dynamic multi-provider routing with automatic upstream failover.".to_string(),
            context_window_tokens: 200_000,
            billing_class: ProviderBillingClass::Metered,
            aliases: vec![],
        }]
    }
}

#[derive(Debug, Default)]
pub struct GroqProviderModule;

impl GroqProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for GroqProviderModule {
    fn id(&self) -> &'static str {
        "groq"
    }

    fn display_name(&self) -> &'static str {
        "Groq LPU"
    }

    fn monogram(&self) -> &'static str {
        "GQ"
    }

    fn color_hex(&self) -> &'static str {
        "#f97316"
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::FastRouter
    }

    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }

    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }

    fn best_for(&self) -> &'static str {
        "Ultra-low TTFT & high tokens/sec open-weights inference"
    }

    fn billing_hint(&self) -> &'static str {
        "Pay-per-token"
    }

    fn docs_url(&self) -> &'static str {
        "https://console.groq.com/docs/models"
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        vec![FactoryModelDescriptor {
            id: "llama-3.3-70b-versatile".to_string(),
            display_name: "Llama 3.3 70B (Groq)".to_string(),
            role: "Ultra-Fast".to_string(),
            summary: "Sub-second time-to-first-token open-weights inference on LPU hardware."
                .to_string(),
            context_window_tokens: 128_000,
            billing_class: ProviderBillingClass::Metered,
            aliases: vec![],
        }]
    }
}

#[derive(Debug, Default)]
pub struct CerebrasProviderModule;

impl CerebrasProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for CerebrasProviderModule {
    fn id(&self) -> &'static str {
        "cerebras"
    }

    fn display_name(&self) -> &'static str {
        "Cerebras"
    }

    fn monogram(&self) -> &'static str {
        "CB"
    }

    fn color_hex(&self) -> &'static str {
        "#ec4899"
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::FastRouter
    }

    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }

    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }

    fn best_for(&self) -> &'static str {
        "Wafer-scale instantaneous code streaming"
    }

    fn billing_hint(&self) -> &'static str {
        "Pay-per-token"
    }

    fn docs_url(&self) -> &'static str {
        "https://inference-docs.cerebras.ai"
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        vec![FactoryModelDescriptor {
            id: "qwen-3-coder-480b".to_string(),
            display_name: "Qwen 3 Coder (Cerebras)".to_string(),
            role: "Wafer-Scale".to_string(),
            summary: "Multi-thousand tokens/sec code generation for rapid test-fix loops."
                .to_string(),
            context_window_tokens: 128_000,
            billing_class: ProviderBillingClass::Metered,
            aliases: vec![],
        }]
    }
}
