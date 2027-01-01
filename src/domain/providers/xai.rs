// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

fn xai_model(id: &str, label: &str, role: &str, summary: &str, ctx: u32) -> FactoryModelDescriptor {
    FactoryModelDescriptor {
        id: id.to_string(),
        display_name: label.to_string(),
        role: role.to_string(),
        summary: summary.to_string(),
        context_window_tokens: ctx,
        billing_class: ProviderBillingClass::Metered,
        aliases: vec![],
    }
}

#[derive(Debug, Default)]
pub struct XaiProviderModule;

impl XaiProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for XaiProviderModule {
    fn id(&self) -> &'static str {
        "xai"
    }

    fn display_name(&self) -> &'static str {
        "xAI Grok"
    }

    fn monogram(&self) -> &'static str {
        "XA"
    }

    fn color_hex(&self) -> &'static str {
        "#ff2d8d"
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
        "High-speed coding & live technical triage"
    }

    fn billing_hint(&self) -> &'static str {
        "Pay-per-token"
    }

    fn docs_url(&self) -> &'static str {
        "https://console.x.ai"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["grok", "x-ai"]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        vec![
            xai_model(
                "grok-4.7",
                "Grok 4.7",
                "Flagship",
                "Latest xAI frontier coding & systems reasoning model (500K ctx, vision).",
                500_000,
            ),
            xai_model(
                "grok-4.6",
                "Grok 4.6",
                "Deep Reasoning",
                "High-precision multi-file software engineering (500K ctx, vision).",
                500_000,
            ),
            xai_model(
                "grok-4.5",
                "Grok 4.5",
                "Balanced",
                "Responsive general coding and debugging engine (500K ctx, vision).",
                500_000,
            ),
            xai_model(
                "grok-build-0.1",
                "Grok Build 0.1",
                "Agentic Builder",
                "Dedicated software engineering and test-fix loop specialist.",
                512_000,
            ),
            xai_model(
                "grok-4.3",
                "Grok 4.3",
                "Fast",
                "1M-context snappy lower-latency Grok tier.",
                1_000_000,
            ),
            xai_model(
                "grok-4.20-0309-reasoning",
                "Grok 4.20 Reasoning",
                "2M Reasoning",
                "2M-context automatic reasoning Grok 4.20 tier.",
                2_000_000,
            ),
            xai_model(
                "grok-4.20-multi-agent-0309",
                "Grok 4.20 Multi-Agent",
                "2M Multi-Agent",
                "2M-context 4/16-agent parallel research Grok 4.20 tier.",
                2_000_000,
            ),
            xai_model(
                "grok-code-fast",
                "Grok Code Fast",
                "Fast Coding",
                "Low-latency agent coding model tuned for rapid iterative edits.",
                256_000,
            ),
            xai_model(
                "grok-4",
                "Grok 4",
                "Generalist",
                "Foundational Grok 4 reasoning model.",
                256_000,
            ),
        ]
    }
}

#[derive(Debug, Clone, Default)]
pub struct XaiAuthProviderModule;

impl XaiAuthProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for XaiAuthProviderModule {
    fn id(&self) -> &'static str {
        "xai-auth"
    }

    fn display_name(&self) -> &'static str {
        "xAI Grok (OAuth)"
    }

    fn monogram(&self) -> &'static str {
        "XG"
    }

    fn color_hex(&self) -> &'static str {
        "#ff2d8d"
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::SubscriptionHub
    }

    fn wire_dialect(&self) -> WireDialect {
        WireDialect::OpenAiResponses
    }

    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Subscription
    }

    fn best_for(&self) -> &'static str {
        "SuperGrok / Grok CLI OAuth subscription-backed agent & computer execution"
    }

    fn billing_hint(&self) -> &'static str {
        "Subscription"
    }

    fn docs_url(&self) -> &'static str {
        "https://accounts.x.ai"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &[
            "xai-oauth",
            "xai_oauth",
            "grok-oauth",
            "grok-subscription",
            "supergrok",
        ]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        let s = ProviderBillingClass::Subscription;
        let sub_model = |id: &str, label: &str, role: &str, summary: &str, ctx: u32| {
            FactoryModelDescriptor {
                id: id.to_string(),
                display_name: label.to_string(),
                role: role.to_string(),
                summary: summary.to_string(),
                context_window_tokens: ctx,
                billing_class: s,
                aliases: vec![],
            }
        };
        vec![
            sub_model(
                "grok-4.6",
                "Grok 4.6 (OAuth)",
                "Subscription Flagship",
                "SuperGrok OAuth Responses transport with xhigh reasoning & vision.",
                500_000,
            ),
            sub_model(
                "grok-4.7",
                "Grok 4.7 (OAuth)",
                "Subscription Frontier",
                "Latest xAI frontier coding & computer-use reasoning over Grok OAuth.",
                500_000,
            ),
            sub_model(
                "grok-4.7-build-fast",
                "Grok 4.7 Fast (OAuth)",
                "Subscription Fast",
                "Low-latency Grok 4.7 infrastructure via Grok OAuth proxy.",
                500_000,
            ),
            sub_model(
                "grok-4.5",
                "Grok 4.5 (OAuth)",
                "Subscription Balanced",
                "Responsive Grok 4.5 reasoning & tool execution via Grok OAuth.",
                500_000,
            ),
            sub_model(
                "grok-build",
                "Grok Build (OAuth)",
                "Subscription Builder",
                "Dedicated Grok Build subscription slug on cli-chat-proxy.grok.com.",
                512_000,
            ),
            sub_model(
                "grok-composer-2.5-fast",
                "Composer 2.5 Fast (OAuth)",
                "Subscription Alias",
                "Compatibility alias of entitled Grok 4.5 over Grok OAuth.",
                500_000,
            ),
            sub_model(
                "grok-4.3",
                "Grok 4.3 (OAuth)",
                "Subscription High-Context",
                "1M-context Grok 4.3 route via Grok OAuth.",
                1_000_000,
            ),
            sub_model(
                "grok-4.20-0309-reasoning",
                "Grok 4.20 Reasoning (OAuth)",
                "Subscription 2M Reasoning",
                "2M-context reasoning Grok 4.20 tier.",
                2_000_000,
            ),
            sub_model(
                "grok-4.20-0309-non-reasoning",
                "Grok 4.20 Non-Reasoning (OAuth)",
                "Subscription 2M Fast",
                "2M-context non-reasoning Grok 4.20 tier.",
                2_000_000,
            ),
            sub_model(
                "grok-4.20-multi-agent-0309",
                "Grok 4.20 Multi-Agent (OAuth)",
                "Subscription Multi-Agent",
                "2M-context multi-agent Grok 4.20 tier.",
                2_000_000,
            ),
        ]
    }
}
