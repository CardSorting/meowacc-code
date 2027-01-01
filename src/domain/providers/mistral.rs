// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

#[derive(Debug, Default)]
pub struct MistralProviderModule;

impl MistralProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for MistralProviderModule {
    fn id(&self) -> &'static str {
        "mistral"
    }

    fn display_name(&self) -> &'static str {
        "Mistral AI"
    }

    fn monogram(&self) -> &'static str {
        "MI"
    }

    fn color_hex(&self) -> &'static str {
        "#ff7f50"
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
        "Dedicated Devstral/Codestral code-native completion & European hosting"
    }

    fn billing_hint(&self) -> &'static str {
        "Pay-per-token"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.mistral.ai/getting-started/models/models_overview/"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["mistral-ai", "mistralai"]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        vec![
            FactoryModelDescriptor {
                id: "devstral-2".to_string(),
                display_name: "Devstral 2".to_string(),
                role: "Agentic Coding".to_string(),
                summary: "Purpose-built software engineering model tuned for repository editing and verification.".to_string(),
                context_window_tokens: 256_000,
                billing_class: ProviderBillingClass::Metered,
                aliases: vec!["devstral-latest".to_string()],
            },
            FactoryModelDescriptor {
                id: "codestral-latest".to_string(),
                display_name: "Codestral".to_string(),
                role: "Fast Code".to_string(),
                summary: "Snappy code completion and fill-in-the-middle edits across 80+ languages.".to_string(),
                context_window_tokens: 256_000,
                billing_class: ProviderBillingClass::Metered,
                aliases: vec![],
            },
        ]
    }
}
