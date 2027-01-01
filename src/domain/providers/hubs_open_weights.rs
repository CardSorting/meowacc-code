// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

#[derive(Debug, Default)]
pub struct TogetherProviderModule;

impl TogetherProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for TogetherProviderModule {
    fn id(&self) -> &'static str {
        "together"
    }
    fn display_name(&self) -> &'static str {
        "Together AI"
    }
    fn monogram(&self) -> &'static str {
        "TG"
    }
    fn color_hex(&self) -> &'static str {
        "#14b8a6"
    }
    fn tier(&self) -> ProviderTier {
        ProviderTier::FastRouter
    }
    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }
    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }
    fn best_for(&self) -> &'static str {
        "Managed open-weights coding & reasoning models"
    }
    fn billing_hint(&self) -> &'static str {
        "Pay-per-token"
    }
    fn docs_url(&self) -> &'static str {
        "https://docs.together.ai/docs/serverless-models"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["together-ai", "togetherai"]
    }
    fn models(&self) -> Vec<FactoryModelDescriptor> {
        vec![FactoryModelDescriptor {
            id: "Qwen/Qwen3-Coder-480B-A35B-Instruct".to_string(),
            display_name: "Qwen 3 Coder 480B".to_string(),
            role: "Open-Weights Frontier".to_string(),
            summary:
                "High-capacity open-weights coding specialist hosted on Together serverless GPUs."
                    .to_string(),
            context_window_tokens: 256_000,
            billing_class: ProviderBillingClass::Metered,
            aliases: vec![],
        }]
    }
}

#[derive(Debug, Default)]
pub struct FireworksProviderModule;

impl FireworksProviderModule {
    pub const fn new() -> Self {
        Self
    }
}

impl IProviderModule for FireworksProviderModule {
    fn id(&self) -> &'static str {
        "fireworks"
    }
    fn display_name(&self) -> &'static str {
        "Fireworks AI"
    }
    fn monogram(&self) -> &'static str {
        "FW"
    }
    fn color_hex(&self) -> &'static str {
        "#eab308"
    }
    fn tier(&self) -> ProviderTier {
        ProviderTier::FastRouter
    }
    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }
    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }
    fn best_for(&self) -> &'static str {
        "Low-latency quantized open-weights & speculative decoding"
    }
    fn billing_hint(&self) -> &'static str {
        "Pay-per-token"
    }
    fn docs_url(&self) -> &'static str {
        "https://docs.fireworks.ai/getting-started/introduction"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["fireworks-ai", "fireworksai"]
    }
    fn models(&self) -> Vec<FactoryModelDescriptor> {
        vec![FactoryModelDescriptor {
            id: "accounts/fireworks/models/deepseek-v3p1".to_string(),
            display_name: "DeepSeek V3.1 (Fireworks)".to_string(),
            role: "Fast Open-Weights".to_string(),
            summary: "Accelerated open-weights coding inference with low tail latency.".to_string(),
            context_window_tokens: 128_000,
            billing_class: ProviderBillingClass::Metered,
            aliases: vec![],
        }]
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CloudHubProviderModule {
    id: &'static str,
    display_name: &'static str,
    monogram: &'static str,
    color_hex: &'static str,
    best_for: &'static str,
    docs_url: &'static str,
    aliases: &'static [&'static str],
    default_model: Option<(&'static str, &'static str)>,
}

impl CloudHubProviderModule {
    pub const fn all() -> &'static [Self] {
        &[
            Self {
                id: "orcarouter",
                display_name: "OrcaRouter",
                monogram: "OC",
                color_hex: "#7c3aed",
                best_for: "Multi-model router with fast DeepSeek & Claude failover",
                docs_url: "https://www.orcarouter.ai",
                aliases: &["orca-router", "orca_router"],
                default_model: Some(("deepseek/deepseek-v4.1-flash-1017", "DeepSeek V4.1 Flash")),
            },
            Self {
                id: "nvidia-nim",
                display_name: "NVIDIA NIM",
                monogram: "NV",
                color_hex: "#76b900",
                best_for: "Nemotron & TensorRT-LLM accelerated enterprise inference",
                docs_url: "https://build.nvidia.com",
                aliases: &["nvidia", "nim", "nvidia_nim"],
                default_model: Some(("llama-3.3-nemotron-super-49b-v1", "Nemotron Super 49B")),
            },
            Self {
                id: "deepinfra",
                display_name: "DeepInfra",
                monogram: "DI",
                color_hex: "#38bdf8",
                best_for: "Cost-effective serverless open-weights GPU inference",
                docs_url: "https://deepinfra.com/dash/api_keys",
                aliases: &["deep-infra"],
                default_model: None,
            },
            Self {
                id: "atlascloud",
                display_name: "AtlasCloud",
                monogram: "AC",
                color_hex: "#0284c7",
                best_for: "Managed multi-model inference & GPU cloud",
                docs_url: "https://www.atlascloud.ai",
                aliases: &["atlas-cloud"],
                default_model: None,
            },
            Self {
                id: "siliconflow",
                display_name: "SiliconFlow",
                monogram: "SL",
                color_hex: "#818cf8",
                best_for: "Global high-throughput open-weights inference hub",
                docs_url: "https://cloud.siliconflow.com",
                aliases: &["silicon-flow"],
                default_model: None,
            },
            Self {
                id: "siliconflow-CN",
                display_name: "SiliconFlow (CN)",
                monogram: "SC",
                color_hex: "#6366f1",
                best_for: "Mainland China low-latency SiliconFlow inference hub",
                docs_url: "https://cloud.siliconflow.cn",
                aliases: &["siliconflow-cn", "siliconflow_cn"],
                default_model: None,
            },
            Self {
                id: "baseten",
                display_name: "Baseten",
                monogram: "BT",
                color_hex: "#10b981",
                best_for: "Dedicated production model deployments & autoscaling",
                docs_url: "https://app.baseten.co",
                aliases: &["baseten-ai"],
                default_model: None,
            },
            Self {
                id: "novita",
                display_name: "Novita AI",
                monogram: "NO",
                color_hex: "#a855f7",
                best_for: "Serverless open-weights coding & multimodal endpoints",
                docs_url: "https://novita.ai",
                aliases: &["novita-ai"],
                default_model: None,
            },
            Self {
                id: "huggingface",
                display_name: "Hugging Face Router",
                monogram: "HF",
                color_hex: "#f59e0b",
                best_for: "Unified routing across Hugging Face Inference Providers",
                docs_url: "https://huggingface.co/settings/tokens",
                aliases: &["hf", "hugging-face"],
                default_model: None,
            },
            Self {
                id: "modelscope",
                display_name: "ModelScope",
                monogram: "MP",
                color_hex: "#6366f1",
                best_for: "Open-weights inference hub hosted on ModelScope",
                docs_url: "https://modelscope.cn",
                aliases: &["model-scope"],
                default_model: None,
            },
            Self {
                id: "volcengine",
                display_name: "Volcengine Ark",
                monogram: "VE",
                color_hex: "#2563eb",
                best_for: "ByteDance Volcengine Ark enterprise LLM platform",
                docs_url: "https://console.volcengine.com/ark",
                aliases: &["ark", "doubao"],
                default_model: None,
            },
            Self {
                id: "wanjie-ark",
                display_name: "Wanjie Ark",
                monogram: "WA",
                color_hex: "#0ea5e9",
                best_for: "Wanjie Ark managed multi-model gateway",
                docs_url: "https://console.volcengine.com/ark",
                aliases: &["wanjie", "wanjie_ark"],
                default_model: None,
            },
            Self {
                id: "qianfan",
                display_name: "Baidu Qianfan",
                monogram: "QF",
                color_hex: "#3b82f6",
                best_for: "Baidu ERNIE & multi-model enterprise cloud",
                docs_url: "https://console.bce.baidu.com/qianfan",
                aliases: &["baidu", "ernie"],
                default_model: None,
            },
            Self {
                id: "openmodel",
                display_name: "OpenModel",
                monogram: "OM",
                color_hex: "#14b8a6",
                best_for: "OpenModel multi-provider API aggregator",
                docs_url: "https://openmodel.ai",
                aliases: &["open-model"],
                default_model: None,
            },
            Self {
                id: "telecomjs",
                display_name: "TelecomJS TokenHub",
                monogram: "TJ",
                color_hex: "#06b6d4",
                best_for: "TelecomJS TokenHub regional AI inference router",
                docs_url: "https://tokenhub.telecomjs.com",
                aliases: &["tokenhub"],
                default_model: None,
            },
            Self {
                id: "edenai",
                display_name: "Eden AI",
                monogram: "EA",
                color_hex: "#ec4899",
                best_for: "Multi-provider workflow & fallback aggregator",
                docs_url: "https://app.edenai.run",
                aliases: &["eden-ai"],
                default_model: None,
            },
            Self {
                id: "zenmux",
                display_name: "ZenMux",
                monogram: "ZM",
                color_hex: "#8b5cf6",
                best_for: "ZenMux intelligent multi-lab routing multiplexer",
                docs_url: "https://zenmux.ai",
                aliases: &["zen-mux"],
                default_model: None,
            },
            Self {
                id: "csdn",
                display_name: "CSDN Starmap",
                monogram: "CD",
                color_hex: "#ef4444",
                best_for: "CSDN Starmap developer model gateway",
                docs_url: "https://ai.csdn.net",
                aliases: &["starmap", "csdn-starmap"],
                default_model: None,
            },
            Self {
                id: "concentrate",
                display_name: "Concentrate AI",
                monogram: "CN",
                color_hex: "#f97316",
                best_for: "Concentrate AI multi-model routing gateway",
                docs_url: "https://concentrate.ai",
                aliases: &["concentrate-ai"],
                default_model: None,
            },
            Self {
                id: "ollama-cloud",
                display_name: "Ollama Cloud",
                monogram: "OH",
                color_hex: "#10b981",
                best_for: "Hosted Ollama Cloud endpoints for large open-weights models",
                docs_url: "https://ollama.com",
                aliases: &["ollama_cloud"],
                default_model: None,
            },
        ]
    }
}

impl IProviderModule for CloudHubProviderModule {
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
        ProviderTier::FastRouter
    }
    fn wire_dialect(&self) -> WireDialect {
        WireDialect::ChatCompletions
    }
    fn billing_class(&self) -> ProviderBillingClass {
        ProviderBillingClass::Metered
    }
    fn best_for(&self) -> &'static str {
        self.best_for
    }
    fn billing_hint(&self) -> &'static str {
        "Pay-per-token"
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
                role: "Hub Featured".to_string(),
                summary: format!("{} routed via {}.", label, self.display_name),
                context_window_tokens: 128_000,
                billing_class: ProviderBillingClass::Metered,
                aliases: vec![],
            }],
            None => vec![],
        }
    }
}
