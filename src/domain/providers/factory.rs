// [LAYER: DOMAIN]
use crate::domain::providers::anthropic::AnthropicProviderModule;
use crate::domain::providers::anthropic::ClaudeSubscriptionProviderModule;
use crate::domain::providers::coding_gateways::CodingGatewayProviderModule;
use crate::domain::providers::deepseek::DeepSeekAnthropicProviderModule;
use crate::domain::providers::deepseek::DeepSeekProviderModule;
use crate::domain::providers::frontier_labs::FrontierLabProviderModule;
use crate::domain::providers::gemini::GeminiProviderModule;
use crate::domain::providers::hubs_open_weights::CloudHubProviderModule;
use crate::domain::providers::hubs_open_weights::FireworksProviderModule;
use crate::domain::providers::hubs_open_weights::TogetherProviderModule;
use crate::domain::providers::hubs_primary::CerebrasProviderModule;
use crate::domain::providers::hubs_primary::GroqProviderModule;
use crate::domain::providers::hubs_primary::OpenRouterProviderModule;
use crate::domain::providers::local::CustomProviderModule;
use crate::domain::providers::local::LocalRuntimeProviderModule;
use crate::domain::providers::local::OllamaProviderModule;
use crate::domain::providers::mistral::MistralProviderModule;
use crate::domain::providers::openai::OpenAiCodexProviderModule;
use crate::domain::providers::openai::OpenAiProviderModule;
use crate::domain::providers::qwen::QwenProviderModule;
use crate::domain::providers::traits::humanize_model_slug;
use crate::domain::providers::traits::IProviderFactory;
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::FactoryProviderDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::providers::types::ResolvedFactoryModel;
use crate::domain::providers::xai::{XaiAuthProviderModule, XaiProviderModule};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const FORBIDDEN_PLACEHOLDER_PROVIDERS: &[&str] = &[
    "synthetic-lab",
    "scripted",
    "test",
    "mock",
    "demo",
    "placeholder",
];

const FORBIDDEN_PLACEHOLDER_MODEL_PREFIXES: &[&str] = &[
    "token-mill",
    "prefix-drifter",
    "flight-test-",
    "dummy-",
    "fake-",
];

/// Normalizes camelCase RPC prefixes (`opencodeGo`, `siliconflowCN`) and underscores to lowercase kebab.
fn normalize_lookup_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.contains('-') && !trimmed.contains('_') && !trimmed.contains('/') {
        let mut camel_kebab = String::with_capacity(trimmed.len() + 4);
        let mut prev_lower = false;
        for ch in trimmed.chars() {
            if ch.is_ascii_uppercase() && prev_lower {
                camel_kebab.push('-');
            }
            camel_kebab.push(ch.to_ascii_lowercase());
            prev_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        }
        if camel_kebab != trimmed.to_ascii_lowercase() {
            return camel_kebab;
        }
    }
    trimmed.to_ascii_lowercase().replace('_', "-")
}

/// Fail-closed predicate aligned 1:1 with MEOW/ACC's privacy firewall (`is_placeholder_provider_or_model`).
pub fn is_placeholder_provider_or_model(provider: &str, model: &str) -> bool {
    let p = provider.trim().to_ascii_lowercase();
    let m = model.trim().to_ascii_lowercase();
    if FORBIDDEN_PLACEHOLDER_PROVIDERS.contains(&p.as_str()) {
        return true;
    }
    if m.is_empty() || m == "test" || m == "m" || m == "mock" {
        return true;
    }
    FORBIDDEN_PLACEHOLDER_MODEL_PREFIXES
        .iter()
        .any(|prefix| m.starts_with(prefix))
}

/// Canonical `ProviderFactory` managing ALL 65 HEAV3NS-MICRO provider modules & curated model
/// catalogs with a 1:1 canonical mapping to MEOW/ACC's `RankingProviderFactory`.
#[derive(Clone)]
pub struct ProviderFactory {
    adapters: HashMap<&'static str, Arc<dyn IProviderModule>>,
    aliases: HashMap<String, &'static str>,
    order: Vec<&'static str>,
}

impl Default for ProviderFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderFactory {
    /// Pre-registers all 65 modular provider adapters across Direct Labs, Subscription Engines,
    /// Fast & Multi-Model Hubs, Coding Gateways, and Local/Self-Hosted Runtimes.
    pub fn new() -> Self {
        let mut factory = Self {
            adapters: HashMap::new(),
            aliases: HashMap::new(),
            order: Vec::new(),
        };

        // 1. Flagship Direct Labs & Subscription Engines
        factory.register(Arc::new(OpenAiProviderModule::new()));
        factory.register(Arc::new(OpenAiCodexProviderModule::new()));
        factory.register(Arc::new(AnthropicProviderModule::new()));
        factory.register(Arc::new(ClaudeSubscriptionProviderModule::new()));
        factory.register(Arc::new(GeminiProviderModule::new()));
        factory.register(Arc::new(DeepSeekProviderModule::new()));
        factory.register(Arc::new(DeepSeekAnthropicProviderModule::new()));
        factory.register(Arc::new(XaiProviderModule::new()));
        factory.register(Arc::new(XaiAuthProviderModule::new()));
        factory.register(Arc::new(MistralProviderModule::new()));

        // 2. Alibaba Qwen & Model Studio family (6 modules)
        factory.register(Arc::new(QwenProviderModule::dashscope()));
        factory.register(Arc::new(QwenProviderModule::dashscope_anthropic()));
        factory.register(Arc::new(QwenProviderModule::modelstudio_token_plan()));
        factory.register(Arc::new(
            QwenProviderModule::modelstudio_token_plan_anthropic(),
        ));
        factory.register(Arc::new(QwenProviderModule::modelstudio_coding_plan()));
        factory.register(Arc::new(
            QwenProviderModule::modelstudio_coding_plan_anthropic(),
        ));

        // 3. Additional Direct Model Labs (15 modules: Moonshot/Kimi, Z.ai, MiniMax, Cohere, Perplexity, Meta, Nous, etc.)
        for lab in FrontierLabProviderModule::all() {
            factory.register(Arc::new(*lab));
        }

        // 4. Primary Multi-Model & Fast Acceleration Hubs
        factory.register(Arc::new(OpenRouterProviderModule::new()));
        factory.register(Arc::new(GroqProviderModule::new()));
        factory.register(Arc::new(CerebrasProviderModule::new()));
        factory.register(Arc::new(TogetherProviderModule::new()));
        factory.register(Arc::new(FireworksProviderModule::new()));

        // 5. Coding Gateways (3 modules: Codewhale, OpenCode Zen, OpenCode Go)
        for gw in CodingGatewayProviderModule::all() {
            factory.register(Arc::new(*gw));
        }

        // 6. Regional, Enterprise & Open-Weights Cloud Hubs (20 modules)
        for hub in CloudHubProviderModule::all() {
            factory.register(Arc::new(*hub));
        }

        // 7. Local & Self-Hosted Runtimes (Ollama, vLLM, SGLang, LM Studio, Apple Playground, LiteLLM, Custom)
        factory.register(Arc::new(OllamaProviderModule::new()));
        for local_rt in LocalRuntimeProviderModule::all() {
            factory.register(Arc::new(*local_rt));
        }
        factory.register(Arc::new(CustomProviderModule::new()));
        factory
    }

    pub fn register(&mut self, adapter: Arc<dyn IProviderModule>) {
        let id = adapter.id();
        if !self.adapters.contains_key(id) {
            self.order.push(id);
        }
        self.aliases.insert(id.to_ascii_lowercase(), id);
        self.aliases.insert(normalize_lookup_key(id), id);
        for alias in adapter.aliases() {
            self.aliases.insert(alias.to_ascii_lowercase(), id);
            self.aliases.insert(normalize_lookup_key(alias), id);
        }
        self.adapters.insert(id, adapter);
    }

    pub fn create(&self, raw_provider: &str) -> Arc<dyn IProviderModule> {
        let normalized = self.normalize_provider_id(raw_provider);
        self.adapters
            .get(normalized.as_str())
            .or_else(|| self.adapters.get("custom"))
            .expect("custom provider module must always be registered")
            .clone()
    }

    pub fn is_registered(&self, raw_provider: &str) -> bool {
        let normalized = self.normalize_provider_id(raw_provider);
        normalized != "custom" && self.adapters.contains_key(normalized.as_str())
    }

    pub fn registered_count(&self) -> usize {
        self.adapters.len()
    }

    pub fn registered_ids(&self) -> Vec<&'static str> {
        self.order.clone()
    }

    pub fn catalog_for_tier(&self, tier: ProviderTier) -> Vec<FactoryProviderDescriptor> {
        self.catalog()
            .into_iter()
            .filter(|desc| desc.tier == tier)
            .collect()
    }

    /// Lists every curated `(provider_id, model_descriptor)` pair across all 65 registered providers.
    pub fn all_catalog_models(&self) -> Vec<(String, FactoryModelDescriptor)> {
        let mut out = Vec::new();
        for id in &self.order {
            if let Some(adapter) = self.adapters.get(id) {
                for model in adapter.models() {
                    out.push(((*id).to_string(), model));
                }
            }
        }
        out
    }
}

impl IProviderFactory for ProviderFactory {
    fn normalize_provider_id(&self, raw_provider: &str) -> String {
        let trimmed = raw_provider.trim();
        if trimmed.is_empty() {
            return "custom".to_string();
        }
        let lower = trimmed.to_ascii_lowercase();
        if let Some(canonical) = self.aliases.get(&lower) {
            return (*canonical).to_string();
        }
        let kebab = normalize_lookup_key(trimmed);
        if let Some(canonical) = self.aliases.get(&kebab) {
            return (*canonical).to_string();
        }
        lower
    }

    fn resolve_model(&self, raw_provider: &str, raw_model: &str) -> ResolvedFactoryModel {
        let normalized_provider = self.normalize_provider_id(raw_provider);
        let adapter = self.create(&normalized_provider);
        let is_known_provider = self.adapters.contains_key(normalized_provider.as_str());
        let (model_desc, is_catalog_model) = adapter.describe_model(raw_model);

        let effective_provider_id = if is_known_provider {
            adapter.id().to_string()
        } else {
            normalized_provider.clone()
        };
        let effective_display_name = if is_known_provider {
            adapter.display_name().to_string()
        } else {
            humanize_model_slug(&effective_provider_id)
        };
        let effective_monogram = if is_known_provider {
            adapter.monogram().to_string()
        } else {
            effective_provider_id
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .take(2)
                .collect::<String>()
                .to_ascii_uppercase()
        };

        ResolvedFactoryModel {
            provider_id: effective_provider_id,
            provider_display_name: effective_display_name,
            provider_monogram: if effective_monogram.is_empty() {
                "CU".to_string()
            } else {
                effective_monogram
            },
            provider_color: adapter.color_hex().to_string(),
            provider_tier: adapter.tier(),
            wire_dialect: adapter.wire_dialect(),
            billing_class: model_desc.billing_class,
            is_local: adapter.is_local(),
            model_id: model_desc.id,
            model_display_name: model_desc.display_name,
            model_role: model_desc.role,
            model_summary: model_desc.summary,
            context_window_tokens: model_desc.context_window_tokens,
            is_catalog_model,
        }
    }

    fn is_placeholder(&self, raw_provider: &str, raw_model: &str) -> bool {
        is_placeholder_provider_or_model(raw_provider, raw_model)
    }

    fn catalog(&self) -> Vec<FactoryProviderDescriptor> {
        self.order
            .iter()
            .filter_map(|id| self.adapters.get(id))
            .map(|adapter| adapter.descriptor())
            .collect()
    }
}

/// Process-wide immutable singleton factory for zero-allocation hot-path resolution.
pub fn global_provider_factory() -> &'static ProviderFactory {
    static FACTORY: OnceLock<ProviderFactory> = OnceLock::new();
    FACTORY.get_or_init(ProviderFactory::new)
}

#[cfg(test)]
mod tests {
    use super::ProviderFactory;
    use crate::domain::providers::traits::IProviderFactory;
    use crate::domain::providers::types::ProviderTier;
    use crate::domain::types::provider_catalog_data::ProviderBillingClass;
    use crate::domain::types::provider_catalog_data::PROVIDER_DESCRIPTORS;

    #[test]
    fn heav3ns_factory_covers_every_active_provider_descriptor_1_to_1() {
        let factory = ProviderFactory::new();
        assert_eq!(factory.registered_count(), 66);
        assert!(!factory.is_registered("cline-pass"));
        assert!(!factory.is_registered("clinePass"));

        // Verify EVERY active (non-retired) provider in PROVIDER_DESCRIPTORS is registered in ProviderFactory!
        for desc in PROVIDER_DESCRIPTORS.iter().filter(|d| !d.retired) {
            let resolved = factory.create(desc.id);
            assert_eq!(
                resolved.id(),
                desc.id,
                "provider '{}' from PROVIDER_DESCRIPTORS must be registered in ProviderFactory",
                desc.id
            );
        }

        // Verify camelCase RPC prefixes & aliases resolve cleanly
        assert_eq!(factory.create("opencodeGo").id(), "opencode-go");
        assert_eq!(factory.create("siliconflowCN").id(), "siliconflow-CN");
        assert_eq!(factory.create("codex").id(), "openai-codex");
        assert_eq!(factory.create("claude").id(), "anthropic");
        assert_eq!(factory.create("google").id(), "gemini");
        assert_eq!(factory.create("kimi").id(), "moonshot");
        assert_eq!(factory.create("zhipu").id(), "zai");
        assert_eq!(factory.create("dashscope").id(), "qwen");
        assert_eq!(factory.create("lm-studio").id(), "lmstudio");
        assert_eq!(factory.create("apple").id(), "apple-playground");
        assert_eq!(factory.create("unknown-lab").id(), "custom");

        // Verify full model catalog coverage across all frontier vendors
        let models = factory.all_catalog_models();
        assert!(
            models.len() >= 80,
            "expected >= 80 curated models, got {}",
            models.len()
        );

        let sonnet = factory.resolve_model("claude", "claude-sonnet-5-5");
        assert_eq!(sonnet.provider_id, "anthropic");
        assert_eq!(sonnet.model_id, "claude-sonnet-5.5");
        assert_eq!(sonnet.provider_monogram, "CL");
        assert_eq!(sonnet.provider_color, "#30d158");
        assert!(sonnet.is_catalog_model);

        let codex = factory.resolve_model("codex", "gpt-6-luna");
        assert_eq!(codex.provider_id, "openai-codex");
        assert_eq!(codex.billing_class, ProviderBillingClass::Subscription);
        assert_eq!(codex.provider_tier, ProviderTier::SubscriptionHub);

        let local = factory.resolve_model("ollama", "gemma4");
        assert!(local.is_local);
        assert_eq!(local.billing_class, ProviderBillingClass::LocalNoBill);

        assert!(factory.is_placeholder("scripted", "flight-test-1"));
        assert!(factory.is_placeholder("synthetic-lab", "token-mill-9x-loop"));
        assert!(!factory.is_placeholder("openai", "gpt-6-luna"));
    }
}
