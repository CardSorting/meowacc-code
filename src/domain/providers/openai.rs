// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

fn openai_model(
    id: &str,
    display_name: &str,
    role: &str,
    summary: &str,
    ctx: u32,
    billing_class: ProviderBillingClass,
    aliases: &[&str],
) -> FactoryModelDescriptor {
    FactoryModelDescriptor {
        id: id.to_string(),
        display_name: display_name.to_string(),
        role: role.to_string(),
        summary: summary.to_string(),
        context_window_tokens: ctx,
        billing_class,
        aliases: aliases.iter().map(|s| (*s).to_string()).collect(),
    }
}

#[derive(Debug, Default)]
pub struct OpenAiProviderModule;

impl OpenAiProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for OpenAiProviderModule {
    fn id(&self) -> &'static str {
        "openai"
    }

    fn display_name(&self) -> &'static str {
        "OpenAI"
    }

    fn monogram(&self) -> &'static str {
        "OA"
    }

    fn color_hex(&self) -> &'static str {
        "#3a5ee0"
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::Flagship
    }

    fn wire_dialect(&self) -> WireDialect {
        WireDialect::OpenAiResponses
    }

    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }

    fn best_for(&self) -> &'static str {
        "Flagship multi-file coding, Responses API caching & fast iteration"
    }

    fn billing_hint(&self) -> &'static str {
        "Pay-per-token"
    }

    fn docs_url(&self) -> &'static str {
        "https://platform.openai.com/docs/models"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["openai-api", "openai_api", "gpt", "chatgpt-api"]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        let m = ProviderBillingClass::Metered;
        vec![
            openai_model("gpt-6.3-astra", "GPT-6.3 Astra", "Agentic Coding", "High-precision parallel tool fan-out tuned for long multi-step repository engineering.", 1_050_000, m, &["gpt-6.2-astra"]),
            openai_model("gpt-6.1-terra-pro", "GPT-6.1 Terra Pro", "Pro Workhorse", "Extended-effort Terra reasoning with 1M context window.", 1_050_000, m, &[]),
            openai_model("gpt-6.1-terra", "GPT-6.1 Terra", "Balanced Frontier", "Fast 1M-context daily coding engine with low TTFT.", 1_050_000, m, &[]),
            openai_model("gpt-6.1-sol-pro", "GPT-6.1 Sol Pro", "Deep Reasoning", "High-throughput deep analysis for complex architectural refactors.", 1_050_000, m, &[]),
            openai_model("gpt-6.1-sol", "GPT-6.1 Sol", "Balanced Reasoning", "Steady multi-turn reasoning with disciplined diff edits.", 1_050_000, m, &[]),
            openai_model("gpt-6-luna-pro", "GPT-6 Luna Pro", "Deep Reasoning", "High-effort architectural synthesis and verification-heavy refactors.", 1_050_000, m, &[]),
            openai_model("gpt-6-luna", "GPT-6 Luna", "Balanced Frontier", "Low-latency structured tool calling and steady prefix cache reuse across coding loops.", 1_050_000, m, &["gpt6-luna"]),
            openai_model("gpt-6-sol", "GPT-6 Sol", "Reasoning", "Balanced GPT-6 reasoning tier for structured engineering turns.", 1_050_000, m, &[]),
            openai_model("gpt-6-astra-pro", "GPT-6 Astra Pro", "Frontier Architect", "Maximum-depth GPT-6 synthesis for invariant-heavy systems.", 1_050_000, m, &[]),
            openai_model("gpt-6-astra", "GPT-6 Astra", "Frontier", "Flagship GPT-6 Astra agentic coding tier.", 1_050_000, m, &[]),
            openai_model("gpt-5.6-terra-pro", "GPT-5.6 Terra Pro", "Workhorse Pro", "High-reliability Terra Pro for sustained multi-file sessions.", 1_050_000, m, &[]),
            openai_model("gpt-5.6-terra", "GPT-5.6 Terra", "High-Volume Workhorse", "Fast, reliable everyday coding workhorse with tight edit discipline.", 1_050_000, m, &[]),
            openai_model("gpt-5.6-luna", "GPT-5.6 Luna", "Fast Value", "Economical high-tempo Luna tier for quick repository tasks.", 1_050_000, m, &[]),
            openai_model("gpt-5.6-sol", "GPT-5.6 Sol", "Reasoning", "Structured multi-step reasoning for debugging and migrations.", 1_050_000, m, &[]),
            openai_model("gpt-5.5", "GPT-5.5", "Frontier", "Generalist frontier reasoning and repository engineering.", 1_050_000, m, &[]),
            openai_model("gpt-5.4", "GPT-5.4", "Balanced", "Reliable all-around coding and technical review model.", 1_050_000, m, &[]),
            openai_model("gpt-5.4-mini", "GPT-5.4 Mini", "Fast Mini", "Low-cost rapid edits, test fixes, and search synthesis.", 400_000, m, &[]),
            openai_model("gpt-5.4-nano", "GPT-5.4 Nano", "Ultra-Light", "Sub-second micro-edits, routing, and classification.", 400_000, m, &[]),
            openai_model("gpt-5.3-codex", "GPT-5.3 Codex", "Code Specialist", "Dedicated agentic coding model optimized for terminal + patch loops.", 400_000, m, &[]),
            openai_model("gpt-5", "GPT-5", "Generalist", "Foundational GPT-5 reasoning and software engineering.", 400_000, m, &[]),
            openai_model("gpt-4.1", "GPT-4.1", "Long-Context", "1M-context instruction follower for wide codebase sweeps.", 1_047_576, m, &[]),
            openai_model("gpt-4.1-mini", "GPT-4.1 Mini", "Fast Long-Context", "Economical 1M-context coding assistant.", 1_047_576, m, &[]),
            openai_model("o4-mini", "OpenAI o4-mini", "Fast Reasoning", "Compact high-speed STEM and algorithmic reasoning.", 200_000, m, &[]),
            openai_model("o3", "OpenAI o3", "Deep Reasoning", "Dedicated deliberative reasoning for hard debugging.", 200_000, m, &[]),
            openai_model("gpt-4o", "GPT-4o", "Fast Generalist", "Responsive multimodal generalist used for quick triage and docs.", 128_000, m, &["gpt-4o-latest"]),
        ]
    }
}

#[derive(Debug, Default)]
pub struct OpenAiCodexProviderModule;

impl OpenAiCodexProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for OpenAiCodexProviderModule {
    fn id(&self) -> &'static str {
        "openai-codex"
    }

    fn display_name(&self) -> &'static str {
        "OpenAI Codex"
    }

    fn monogram(&self) -> &'static str {
        "CX"
    }

    fn color_hex(&self) -> &'static str {
        "#ffb340"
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
        "ChatGPT/Codex OAuth subscription-backed agent execution"
    }

    fn billing_hint(&self) -> &'static str {
        "Subscription"
    }

    fn docs_url(&self) -> &'static str {
        "https://platform.openai.com/docs/codex"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &[
            "codex",
            "openai_codex",
            "chatgpt",
            "chatgpt-codex",
            "openai-responses",
        ]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        let s = ProviderBillingClass::Subscription;
        vec![
            openai_model(
                "gpt-6.3-astra",
                "GPT-6.3 Astra (Codex)",
                "Subscription Flagship",
                "Subscription-routed Astra via Codex OAuth Responses transport.",
                1_050_000,
                s,
                &[],
            ),
            openai_model(
                "gpt-6-luna",
                "GPT-6 Luna (Codex)",
                "Subscription Frontier",
                "Subscription-routed Luna execution via the Codex OAuth transport.",
                1_050_000,
                s,
                &[],
            ),
            openai_model(
                "gpt-6-luna-pro",
                "GPT-6 Luna Pro (Codex)",
                "Subscription Deep",
                "Extended-horizon coding turns routed over Codex subscription quotas.",
                1_050_000,
                s,
                &[],
            ),
            openai_model(
                "gpt-5.6-terra",
                "GPT-5.6 Terra (Codex)",
                "Subscription Workhorse",
                "Subscription-backed Terra turns for iterative terminal and test execution.",
                1_050_000,
                s,
                &[],
            ),
            openai_model(
                "gpt-5.3-codex",
                "GPT-5.3 Codex",
                "Subscription Specialist",
                "Purpose-built Codex OAuth agent model.",
                400_000,
                s,
                &[],
            ),
        ]
    }
}
