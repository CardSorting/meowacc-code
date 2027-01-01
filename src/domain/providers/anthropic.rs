// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

fn claude_model(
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
pub struct AnthropicProviderModule;

impl AnthropicProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for AnthropicProviderModule {
    fn id(&self) -> &'static str {
        "anthropic"
    }

    fn display_name(&self) -> &'static str {
        "Anthropic Claude"
    }

    fn monogram(&self) -> &'static str {
        "CL"
    }

    fn color_hex(&self) -> &'static str {
        "#30d158"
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
        "High verified-ship rate, clean surgical edits & prompt cache efficiency"
    }

    fn billing_hint(&self) -> &'static str {
        "Pay-per-token"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.anthropic.com/en/docs/about-claude/models"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["claude", "anthropic-api"]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        let m = ProviderBillingClass::Metered;
        vec![
            claude_model("claude-sonnet-5.5", "Claude 5.5 Sonnet", "Balanced Shipper", "High first-try verification rate with disciplined diff hygiene and low wasted tokens.", 1_000_000, m, &["claude-sonnet-5-5"]),
            claude_model("claude-opus-5.5", "Claude 5.5 Opus", "Flagship Architect", "Deep systems reasoning for multi-crate refactors and invariant-heavy debugging.", 1_000_000, m, &["claude-opus-5-5"]),
            claude_model("claude-haiku-5.5", "Claude 5.5 Haiku", "Fastest", "Sub-second lightweight coding assistant for quick edits, triage, and commit prep.", 1_000_000, m, &["claude-haiku-5-5"]),
            claude_model("claude-fable-5.2", "Claude Fable 5.2", "Creative & Architecture", "High-nuance synthesis and complex narrative/specification design.", 1_000_000, m, &["claude-fable-5-2"]),
            claude_model("claude-fable-5.1", "Claude Fable 5.1", "Expressive Frontier", "Previous-generation Fable model for deep creative & architectural writing.", 1_000_000, m, &[]),
            claude_model("claude-opus-5", "Claude Opus 5", "Deep Reasoning", "Heavyweight Claude 5 architecture and systems debugging.", 1_000_000, m, &[]),
            claude_model("claude-sonnet-5", "Claude Sonnet 5", "Balanced", "Reliable Claude 5 coding balance with 1M context.", 1_000_000, m, &[]),
            claude_model("claude-opus-4.8", "Claude Opus 4.8", "Deep Coding", "High-precision Claude 4.8 reasoning.", 1_000_000, m, &[]),
            claude_model("claude-opus-4.7", "Claude Opus 4.7", "Deep Coding", "Claude 4.7 multi-file reasoning.", 1_000_000, m, &[]),
            claude_model("claude-opus-4.6", "Claude Opus 4.6", "Systems", "Stable Claude 4.6 Opus tier.", 1_000_000, m, &[]),
            claude_model("claude-sonnet-4.6", "Claude Sonnet 4.6", "Workhorse", "Trusted Claude 4.6 everyday software engineering.", 1_000_000, m, &[]),
            claude_model("claude-haiku-4.5", "Claude Haiku 4.5", "Fast Light", "Quick edits and lightweight repository inspection.", 200_000, m, &[]),
            claude_model("claude-sonnet-4", "Claude Sonnet 4", "Legacy Balanced", "Previous-generation Sonnet 4 coding engine.", 200_000, m, &["claude-4-sonnet"]),
            claude_model("claude-4-opus", "Claude 4 Opus", "Legacy Flagship", "Previous-generation Opus 4 reasoning.", 200_000, m, &["claude-opus-4"]),
        ]
    }
}

#[derive(Debug, Default)]
pub struct ClaudeSubscriptionProviderModule;

impl ClaudeSubscriptionProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for ClaudeSubscriptionProviderModule {
    fn id(&self) -> &'static str {
        "claude-subscription-directsdk-experimental"
    }

    fn display_name(&self) -> &'static str {
        "Claude Subscription"
    }

    fn monogram(&self) -> &'static str {
        "CS"
    }

    fn color_hex(&self) -> &'static str {
        "#4ade80"
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::SubscriptionHub
    }

    fn wire_dialect(&self) -> WireDialect {
        WireDialect::AnthropicMessages
    }

    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Subscription
    }

    fn best_for(&self) -> &'static str {
        "Claude Max/Pro OAuth subscription-backed coding sessions"
    }

    fn billing_hint(&self) -> &'static str {
        "Subscription"
    }

    fn docs_url(&self) -> &'static str {
        "https://claude.ai/settings"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["claude-subscription", "claude-max", "claude-code"]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        let s = ProviderBillingClass::Subscription;
        vec![
            claude_model(
                "claude-sonnet-5.5",
                "Claude 5.5 Sonnet (Sub)",
                "Subscription Shipper",
                "Subscription-backed Sonnet 5.5 coding loop.",
                1_000_000,
                s,
                &["claude-sonnet-5-5"],
            ),
            claude_model(
                "claude-opus-5.5",
                "Claude 5.5 Opus (Sub)",
                "Subscription Flagship",
                "Subscription-backed Opus 5.5 architecture.",
                1_000_000,
                s,
                &["claude-opus-5-5"],
            ),
            claude_model(
                "claude-sonnet-4.6",
                "Claude Sonnet 4.6 (Sub)",
                "Subscription Default",
                "Default Claude Subscription coding model.",
                1_000_000,
                s,
                &[],
            ),
        ]
    }
}
