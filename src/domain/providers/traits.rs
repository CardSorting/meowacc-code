// [LAYER: DOMAIN]
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::FactoryProviderDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::providers::types::ResolvedFactoryModel;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

/// Contractual sovereignty trait implemented by every modular provider adapter (`DOMAIN`).
pub trait IProviderModule: Send + Sync {
    /// Canonical lowercase provider identifier shared 1:1 with MEOW/ACC (e.g. `"openai"`, `"openai-codex"`, `"anthropic"`).
    fn id(&self) -> &'static str;

    /// Human-readable display name.
    fn display_name(&self) -> &'static str;

    /// 2-character monogram matching MEOW/ACC rankings badges.
    fn monogram(&self) -> &'static str;

    /// Deterministic hex brand accent matching MEOW/ACC charts.
    fn color_hex(&self) -> &'static str;

    /// Workflow tier grouping.
    fn tier(&self) -> ProviderTier;

    /// Primary wire dialect used by `HEAV3NS-MICRO` `HttpProvider`.
    fn wire_dialect(&self) -> WireDialect;

    /// Default honest billing class when receipts do not explicitly report one.
    fn billing_class(&self) -> ProviderBillingClass;

    /// Whether inference runs locally on user-owned hardware.
    fn is_local(&self) -> bool {
        false
    }

    /// Concise scannable strength.
    fn best_for(&self) -> &'static str;

    /// Plain-English billing cue.
    fn billing_hint(&self) -> &'static str;

    /// Official model catalog / API key URL.
    fn docs_url(&self) -> &'static str;

    /// Known provider ID aliases normalized to `self.id()`.
    fn aliases(&self) -> &'static [&'static str] {
        &[]
    }

    /// Built-in curated models aligned 1:1 with MEOW/ACC's `RankingProviderFactory`.
    fn models(&self) -> Vec<FactoryModelDescriptor>;

    /// Normalizes a raw model slug (trimming whitespace and matching registered aliases).
    fn normalize_model_id(&self, raw_model: &str) -> String {
        let trimmed = raw_model.trim();
        let lower = trimmed.to_ascii_lowercase();
        for model in self.models() {
            if model.id.eq_ignore_ascii_case(&lower)
                || model
                    .aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(&lower))
            {
                return model.id;
            }
        }
        trimmed.to_string()
    }

    /// Resolves a model descriptor (synthesizing a clean observed entry when custom).
    fn describe_model(&self, model_id: &str) -> (FactoryModelDescriptor, bool) {
        let normalized = self.normalize_model_id(model_id);
        if let Some(found) = self
            .models()
            .into_iter()
            .find(|m| m.id.eq_ignore_ascii_case(&normalized))
        {
            return (found, true);
        }
        (
            FactoryModelDescriptor {
                id: normalized.clone(),
                display_name: humanize_model_slug(&normalized),
                role: if self.is_local() {
                    "Local Model".to_string()
                } else {
                    "Observed Model".to_string()
                },
                summary: format!(
                    "Executed via HEAV3NS-MICRO through {}.",
                    self.display_name()
                ),
                context_window_tokens: 128_000,
                billing_class: self.billing_class(),
                aliases: Vec::new(),
            },
            false,
        )
    }

    /// Exports the full public provider descriptor.
    fn descriptor(&self) -> FactoryProviderDescriptor {
        FactoryProviderDescriptor {
            id: self.id().to_string(),
            display_name: self.display_name().to_string(),
            monogram: self.monogram().to_string(),
            color_hex: self.color_hex().to_string(),
            tier: self.tier(),
            wire_dialect: self.wire_dialect(),
            billing_class: self.billing_class(),
            is_local: self.is_local(),
            best_for: self.best_for().to_string(),
            billing_hint: self.billing_hint().to_string(),
            docs_url: self.docs_url().to_string(),
            aliases: self.aliases().iter().map(|s| (*s).to_string()).collect(),
            models: self.models(),
        }
    }
}

/// Contractual sovereignty interface for canonical provider & model factory resolution.
pub trait IProviderFactory: Send + Sync {
    fn normalize_provider_id(&self, raw_provider: &str) -> String;
    fn resolve_model(&self, raw_provider: &str, raw_model: &str) -> ResolvedFactoryModel;
    fn is_placeholder(&self, raw_provider: &str, raw_model: &str) -> bool;
    fn catalog(&self) -> Vec<FactoryProviderDescriptor>;
}

/// Converts a raw slug like `"gpt-6-luna-pro"` into `"GPT-6 Luna Pro"` for custom models.
pub fn humanize_model_slug(slug: &str) -> String {
    let trimmed = slug.trim();
    if trimmed.is_empty() {
        return "Unknown Model".to_string();
    }
    trimmed
        .split(['-', '_', '/'])
        .filter(|part| !part.is_empty())
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "gpt" => "GPT".to_string(),
            "o3" | "o4" => part.to_ascii_lowercase(),
            "ai" | "xl" if part.len() <= 2 => part.to_ascii_uppercase(),
            _ => {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => {
                        let mut out = first.to_uppercase().to_string();
                        out.push_str(chars.as_str());
                        out
                    }
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
