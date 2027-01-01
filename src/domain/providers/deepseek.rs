// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

fn deepseek_models() -> Vec<FactoryModelDescriptor> {
    let m = ProviderBillingClass::Metered;
    vec![
        FactoryModelDescriptor {
            id: "deepseek-v4.1-flash".to_string(),
            display_name: "DeepSeek V4.1 Flash".to_string(),
            role: "Fastest Value".to_string(),
            summary: "Ultra-economical high-speed V4.1 coding and tool calling.".to_string(),
            context_window_tokens: 128_000,
            billing_class: m,
            aliases: vec!["deepseek-v4.1-flash-1017".to_string()],
        },
        FactoryModelDescriptor {
            id: "deepseek-v4-pro".to_string(),
            display_name: "DeepSeek V4 Pro".to_string(),
            role: "Flagship Reasoning".to_string(),
            summary: "High-value analytical reasoning for algorithms, compilers, and backend refactors.".to_string(),
            context_window_tokens: 128_000,
            billing_class: m,
            aliases: vec![],
        },
        FactoryModelDescriptor {
            id: "deepseek-v4-flash".to_string(),
            display_name: "DeepSeek V4 Flash".to_string(),
            role: "Fast & Value".to_string(),
            summary: "Economical coding turns with crisp diff execution at a fraction of frontier API cost.".to_string(),
            context_window_tokens: 128_000,
            billing_class: m,
            aliases: vec!["deepseek-flash".to_string()],
        },
        FactoryModelDescriptor {
            id: "deepseek-v3.2".to_string(),
            display_name: "DeepSeek V3.2".to_string(),
            role: "Workhorse".to_string(),
            summary: "Stable V3.2 general coding workhorse.".to_string(),
            context_window_tokens: 128_000,
            billing_class: m,
            aliases: vec![],
        },
        FactoryModelDescriptor {
            id: "deepseek-reasoner".to_string(),
            display_name: "DeepSeek Reasoner".to_string(),
            role: "Deliberative".to_string(),
            summary: "Chain-of-thought reasoning endpoint for hard diagnostics.".to_string(),
            context_window_tokens: 128_000,
            billing_class: m,
            aliases: vec![],
        },
        FactoryModelDescriptor {
            id: "deepseek-chat".to_string(),
            display_name: "DeepSeek Chat".to_string(),
            role: "General".to_string(),
            summary: "Standard DeepSeek conversational coding endpoint.".to_string(),
            context_window_tokens: 128_000,
            billing_class: m,
            aliases: vec![],
        },
    ]
}

#[derive(Debug, Default)]
pub struct DeepSeekProviderModule;

impl DeepSeekProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for DeepSeekProviderModule {
    fn id(&self) -> &'static str {
        "deepseek"
    }

    fn display_name(&self) -> &'static str {
        "DeepSeek"
    }

    fn monogram(&self) -> &'static str {
        "DS"
    }

    fn color_hex(&self) -> &'static str {
        "#5ac8fa"
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::Flagship
    }

    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }

    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }

    fn best_for(&self) -> &'static str {
        "Value-leading frontier reasoning & low cost per verified ship"
    }

    fn billing_hint(&self) -> &'static str {
        "Low-cost per-token"
    }

    fn docs_url(&self) -> &'static str {
        "https://platform.deepseek.com/api_keys"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["deepseek-ai", "deepseek-chat", "deepseek-v4"]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        deepseek_models()
    }
}

#[derive(Debug, Default)]
pub struct DeepSeekAnthropicProviderModule;

impl DeepSeekAnthropicProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for DeepSeekAnthropicProviderModule {
    fn id(&self) -> &'static str {
        "deepseek-anthropic"
    }

    fn display_name(&self) -> &'static str {
        "DeepSeek (Anthropic Wire)"
    }

    fn monogram(&self) -> &'static str {
        "DA"
    }

    fn color_hex(&self) -> &'static str {
        "#38bdf8"
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::Flagship
    }

    fn wire_dialect(&self) -> WireDialect {
        WireDialect::AnthropicMessages
    }

    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }

    fn best_for(&self) -> &'static str {
        "DeepSeek V4/Chat over Anthropic Messages wire compatibility"
    }

    fn billing_hint(&self) -> &'static str {
        "Low-cost per-token"
    }

    fn docs_url(&self) -> &'static str {
        "https://platform.deepseek.com/api_keys"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["deepseek-claude"]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        deepseek_models()
    }
}
