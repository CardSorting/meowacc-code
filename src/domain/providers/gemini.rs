// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

fn gemini_model(
    id: &str,
    display_name: &str,
    role: &str,
    summary: &str,
    ctx: u32,
) -> FactoryModelDescriptor {
    FactoryModelDescriptor {
        id: id.to_string(),
        display_name: display_name.to_string(),
        role: role.to_string(),
        summary: summary.to_string(),
        context_window_tokens: ctx,
        billing_class: ProviderBillingClass::Metered,
        aliases: vec![],
    }
}

#[derive(Debug, Default)]
pub struct GeminiProviderModule;

impl GeminiProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for GeminiProviderModule {
    fn id(&self) -> &'static str {
        "gemini"
    }

    fn display_name(&self) -> &'static str {
        "Google Gemini"
    }

    fn monogram(&self) -> &'static str {
        "GG"
    }

    fn color_hex(&self) -> &'static str {
        "#a9b9ff"
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::Flagship
    }

    fn wire_dialect(&self) -> WireDialect {
        WireDialect::GoogleGemini
    }

    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }

    fn best_for(&self) -> &'static str {
        "Long-context repository comprehension & multimodal code reviews"
    }

    fn billing_hint(&self) -> &'static str {
        "Pay-per-token"
    }

    fn docs_url(&self) -> &'static str {
        "https://aistudio.google.com/apikey"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &[
            "google",
            "google-gemini",
            "ai-studio",
            "gemini-api",
            "google-ai",
            "vertex",
        ]
    }

    fn models(&self) -> Vec<FactoryModelDescriptor> {
        vec![
            gemini_model(
                "gemini-4-carbon",
                "Gemini 4 Carbon",
                "Flagship",
                "Heavyweight deep-reasoning tier for multi-file migrations and complex specs.",
                1_000_000,
            ),
            gemini_model(
                "gemini-4-neon",
                "Gemini 4 Neon",
                "Balanced",
                "Large-context coding assistant balancing repository breadth with snappy latency.",
                1_000_000,
            ),
            gemini_model(
                "gemini-4-argon",
                "Gemini 4 Argon",
                "High-Efficiency",
                "High-throughput Gemini 4 tier for sustained repo traversal.",
                1_000_000,
            ),
            gemini_model(
                "gemini-4-hydrogen",
                "Gemini 4 Hydrogen",
                "Fastest",
                "Low-cost, low-TTFT engine for high-frequency edits and test loops.",
                1_000_000,
            ),
            gemini_model(
                "gemini-omni-1.2-flash",
                "Gemini Omni 1.2 Flash",
                "Multimodal Fast",
                "Fast vision + code reasoning for UI inspection and screenshot triage.",
                1_000_000,
            ),
            gemini_model(
                "gemini-3.8-flash",
                "Gemini 3.8 Flash",
                "Fast",
                "Snappy 1M-context flash coding model.",
                1_000_000,
            ),
            gemini_model(
                "gemini-3.7-flash",
                "Gemini 3.7 Flash",
                "Fast",
                "Previous-generation fast 1M-context assistant.",
                1_000_000,
            ),
            gemini_model(
                "gemini-3.6-flash",
                "Gemini 3.6 Flash",
                "Fast",
                "Economical flash coding tier.",
                1_000_000,
            ),
            gemini_model(
                "gemini-2.5-pro",
                "Gemini 2.5 Pro",
                "Proven Long-Context",
                "Battle-tested 1M-context repository reasoning.",
                1_000_000,
            ),
            gemini_model(
                "gemini-2.5-flash",
                "Gemini 2.5 Flash",
                "Proven Fast",
                "Reliable low-latency flash tier.",
                1_000_000,
            ),
        ]
    }
}
