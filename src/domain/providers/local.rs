// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

#[derive(Debug, Default)]
pub struct OllamaProviderModule;

impl OllamaProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for OllamaProviderModule {
    fn id(&self) -> &'static str {
        "ollama"
    }
    fn display_name(&self) -> &'static str {
        "Ollama (Local)"
    }
    fn monogram(&self) -> &'static str {
        "OL"
    }
    fn color_hex(&self) -> &'static str {
        "#34d399"
    }
    fn tier(&self) -> ProviderTier {
        ProviderTier::LocalCustom
    }
    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }
    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::LocalNoBill
    }
    fn is_local(&self) -> bool {
        true
    }
    fn best_for(&self) -> &'static str {
        "100% private $0/token local Apple Silicon & workstation coding"
    }
    fn billing_hint(&self) -> &'static str {
        "Free local ($0.00)"
    }
    fn docs_url(&self) -> &'static str {
        "https://ollama.com/library"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["local", "ollama-local"]
    }
    fn models(&self) -> Vec<FactoryModelDescriptor> {
        let l = ProviderBillingClass::LocalNoBill;
        vec![
            FactoryModelDescriptor {
                id: "gemma4".to_string(),
                display_name: "Gemma 4 Local".to_string(),
                role: "Local Balanced".to_string(),
                summary: "Private on-device coding assistant with zero per-token API fees."
                    .to_string(),
                context_window_tokens: 128_000,
                billing_class: l,
                aliases: vec![],
            },
            FactoryModelDescriptor {
                id: "qwen3.8:27b-q4_K_M".to_string(),
                display_name: "Qwen 3.8 27B (Q4)".to_string(),
                role: "Local Deep".to_string(),
                summary:
                    "Quantized 27B open weights for multi-file local refactoring on Apple Silicon."
                        .to_string(),
                context_window_tokens: 128_000,
                billing_class: l,
                aliases: vec!["qwen3".to_string()],
            },
            FactoryModelDescriptor {
                id: "qwen2.5-coder:14b".to_string(),
                display_name: "Qwen 2.5 Coder 14B".to_string(),
                role: "Local Code Specialist".to_string(),
                summary: "Compact local code generation specialist.".to_string(),
                context_window_tokens: 32_768,
                billing_class: l,
                aliases: vec![],
            },
        ]
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LocalRuntimeProviderModule {
    id: &'static str,
    display_name: &'static str,
    monogram: &'static str,
    color_hex: &'static str,
    billing_class: ProviderBillingClass,
    is_local: bool,
    best_for: &'static str,
    billing_hint: &'static str,
    docs_url: &'static str,
    aliases: &'static [&'static str],
    default_model: Option<(&'static str, &'static str)>,
}

impl LocalRuntimeProviderModule {
    pub const fn all() -> &'static [Self] {
        &[
            Self {
                id: "vllm",
                display_name: "vLLM (Local)",
                monogram: "VL",
                color_hex: "#2dd4bf",
                billing_class: ProviderBillingClass::LocalNoBill,
                is_local: true,
                best_for: "High-throughput local PagedAttention GPU server ($0.00)",
                billing_hint: "Free local ($0.00)",
                docs_url: "https://docs.vllm.ai",
                aliases: &["vllm-local"],
                default_model: None,
            },
            Self {
                id: "sglang",
                display_name: "SGLang (Local)",
                monogram: "SG",
                color_hex: "#22c55e",
                billing_class: ProviderBillingClass::LocalNoBill,
                is_local: true,
                best_for: "RadixAttention prefix-cached local GPU serving ($0.00)",
                billing_hint: "Free local ($0.00)",
                docs_url: "https://docs.sglang.ai",
                aliases: &["sglang-local"],
                default_model: None,
            },
            Self {
                id: "lmstudio",
                display_name: "LM Studio (Local)",
                monogram: "LM",
                color_hex: "#4ade80",
                billing_class: ProviderBillingClass::LocalNoBill,
                is_local: true,
                best_for: "Desktop GGUF/MLX local workstation inference ($0.00)",
                billing_hint: "Free local ($0.00)",
                docs_url: "https://lmstudio.ai",
                aliases: &["lm-studio", "mlx", "llama.cpp"],
                default_model: None,
            },
            Self {
                id: "apple-playground",
                display_name: "On-Device Playground",
                monogram: "AP",
                color_hex: "#a3e635",
                billing_class: ProviderBillingClass::LocalNoBill,
                is_local: true,
                best_for: "Native macOS Apple Intelligence Foundation Models ($0.00)",
                billing_hint: "Free on-device",
                docs_url: "https://developer.apple.com/documentation/foundationmodels",
                aliases: &["apple", "apple-foundation", "foundation-models"],
                default_model: Some(("apple-foundation-local", "Apple Foundation Local")),
            },
            Self {
                id: "litellm",
                display_name: "LiteLLM Proxy",
                monogram: "LL",
                color_hex: "#94a3b8",
                billing_class: ProviderBillingClass::Metered,
                is_local: false,
                best_for: "Self-hosted enterprise gateway & internal model routing",
                billing_hint: "Self-hosted proxy",
                docs_url: "https://docs.litellm.ai",
                aliases: &["lite-llm", "proxy"],
                default_model: None,
            },
        ]
    }
}

impl IProviderModule for LocalRuntimeProviderModule {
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
        ProviderTier::LocalCustom
    }
    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }
    fn billing_class(&self) -> ProviderBillingClass {
        self.billing_class
    }
    fn is_local(&self) -> bool {
        self.is_local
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
        match self.default_model {
            Some((id, label)) => vec![FactoryModelDescriptor {
                id: id.to_string(),
                display_name: label.to_string(),
                role: "Local Default".to_string(),
                summary: format!("{} on {}.", label, self.display_name),
                context_window_tokens: 65_536,
                billing_class: self.billing_class,
                aliases: vec![],
            }],
            None => vec![],
        }
    }
}

#[derive(Debug, Default)]
pub struct CustomProviderModule;

impl CustomProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for CustomProviderModule {
    fn id(&self) -> &'static str {
        "custom"
    }
    fn display_name(&self) -> &'static str {
        "Custom OpenAI Gateway"
    }
    fn monogram(&self) -> &'static str {
        "CU"
    }
    fn color_hex(&self) -> &'static str {
        "#cbd5e1"
    }
    fn tier(&self) -> ProviderTier {
        ProviderTier::LocalCustom
    }
    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }
    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }
    fn best_for(&self) -> &'static str {
        "Any verified custom OpenAI-compatible or private endpoint"
    }
    fn billing_hint(&self) -> &'static str {
        "Custom"
    }
    fn docs_url(&self) -> &'static str {
        "https://meowacc.com/rankings"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["openai-compatible", "custom-openai"]
    }
    fn models(&self) -> Vec<FactoryModelDescriptor> {
        vec![]
    }
}
