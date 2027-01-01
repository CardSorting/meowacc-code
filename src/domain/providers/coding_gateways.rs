// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

#[derive(Debug, Clone, Copy)]
pub struct CodingGatewayProviderModule {
    id: &'static str,
    display_name: &'static str,
    monogram: &'static str,
    color_hex: &'static str,
    tier: ProviderTier,
    billing_class: ProviderBillingClass,
    best_for: &'static str,
    billing_hint: &'static str,
    docs_url: &'static str,
    aliases: &'static [&'static str],
    default_model: &'static str,
    default_model_label: &'static str,
}

impl CodingGatewayProviderModule {
    pub const fn all() -> &'static [Self] {
        &[
            Self {
                id: "codewhale",
                display_name: "Codewhale",
                monogram: "CW",
                color_hex: "#0ea5e9",
                tier: ProviderTier::FastRouter,
                billing_class: ProviderBillingClass::Metered,
                best_for: "Codewhale multi-dialect sovereign coding router",
                billing_hint: "Pay-per-token",
                docs_url: "https://codewhale.net",
                aliases: &[
                    "codewhale-api",
                    "codewhale_api",
                    "cw-api",
                    "codewhale-cloud",
                ],
                default_model: "deepseek/deepseek-v4-pro",
                default_model_label: "DeepSeek V4 Pro (Codewhale)",
            },
            Self {
                id: "opencode",
                display_name: "OpenCode Zen",
                monogram: "OZ",
                color_hex: "#2dd4bf",
                tier: ProviderTier::FastRouter,
                billing_class: ProviderBillingClass::Metered,
                best_for: "OpenCode Zen curated frontier coding endpoints",
                billing_hint: "Pay-per-token",
                docs_url: "https://opencode.ai/zen",
                aliases: &["opencode-zen", "opencode_zen", "zen"],
                default_model: "claude-sonnet-4.6",
                default_model_label: "Claude Sonnet 4.6 (Zen)",
            },
            Self {
                id: "opencode-go",
                display_name: "OpenCode Go",
                monogram: "OG",
                color_hex: "#14b8a6",
                tier: ProviderTier::SubscriptionHub,
                billing_class: ProviderBillingClass::Subscription,
                best_for: "OpenCode Go flat-rate coding subscription transport",
                billing_hint: "Subscription",
                docs_url: "https://opencode.ai/auth",
                aliases: &["opencode_go", "opencodego"],
                default_model: "deepseek-v4-pro",
                default_model_label: "DeepSeek V4 Pro (OpenCode Go)",
            },
        ]
    }
}

impl IProviderModule for CodingGatewayProviderModule {
    fn id(&self) -> &'static str {
        self.id
    }
    fn display_name(&self) -> &'static str {
        self.display_name
    }
    fn monogram(&self) -> &'static str {
        self.monogram
    }
    fn color_hex(&self) -> &'static str {
        self.color_hex
    }
    fn tier(&self) -> ProviderTier {
        self.tier
    }
    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }
    fn billing_class(&self) -> ProviderBillingClass {
        self.billing_class
    }
    fn best_for(&self) -> &'static str {
        self.best_for
    }
    fn billing_hint(&self) -> &'static str {
        self.billing_hint
    }
    fn docs_url(&self) -> &'static str {
        self.docs_url
    }
    fn aliases(&self) -> &'static [&'static str] {
        self.aliases
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        vec![FactoryModelDescriptor {
            id: self.default_model.to_string(),
            display_name: self.default_model_label.to_string(),
            role: "Gateway Default".to_string(),
            summary: format!("Default coding route on {}.", self.display_name),
            context_window_tokens: 200_000,
            billing_class: self.billing_class,
            aliases: vec![],
        }]
    }
}
