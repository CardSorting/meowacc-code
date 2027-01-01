// [LAYER: DOMAIN]
use crate::domain::providers::traits::IProviderModule;
use crate::domain::providers::types::FactoryModelDescriptor;
use crate::domain::providers::types::ProviderTier;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;

type StaticModelSeed = (&'static str, &'static str, &'static str, u32);

#[derive(Debug, Clone, Copy)]
pub struct FrontierLabProviderModule {
    id: &'static str,
    display_name: &'static str,
    monogram: &'static str,
    color_hex: &'static str,
    wire_dialect: WireDialect,
    best_for: &'static str,
    docs_url: &'static str,
    aliases: &'static [&'static str],
    model_seeds: &'static [StaticModelSeed],
}

impl FrontierLabProviderModule {
    pub const fn all() -> &'static [Self] {
        &[
            Self {
                id: "moonshot",
                display_name: "Moonshot Kimi",
                monogram: "KM",
                color_hex: "#0ea5e9",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "Long-context Kimi K3.1 Pro & K2.7 Code agentic sessions",
                docs_url: "https://platform.moonshot.ai",
                aliases: &["kimi", "moonshotai"],
                model_seeds: &[
                    ("kimi-k3.1-pro", "Kimi K3.1 Pro", "Flagship", 256_000),
                    (
                        "kimi-k2.7-code",
                        "Kimi K2.7 Code",
                        "Code Specialist",
                        256_000,
                    ),
                ],
            },
            Self {
                id: "kimi-code",
                display_name: "Kimi Code (Anthropic Wire)",
                monogram: "KC",
                color_hex: "#0284c7",
                wire_dialect: WireDialect::AnthropicMessages,
                best_for: "Kimi coding models over Anthropic Messages transport",
                docs_url: "https://www.kimi.com/coding/docs/en/",
                aliases: &["kimi-coding", "kimi-for-coding", "kimi_code"],
                model_seeds: &[(
                    "kimi-k2.7-code",
                    "Kimi K2.7 Code",
                    "Code Specialist",
                    256_000,
                )],
            },
            Self {
                id: "zai",
                display_name: "Z.ai GLM",
                monogram: "ZA",
                color_hex: "#2563eb",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "GLM-5 reasoning & high-speed tool calling",
                docs_url: "https://z.ai/manage-apikey/apikey-list",
                aliases: &["z-ai", "zhipu", "glm", "bigmodel"],
                model_seeds: &[
                    (
                        "glm-5.3-flashx-legal",
                        "GLM-5.3 FlashX",
                        "Fast Specialist",
                        128_000,
                    ),
                    ("glm-5.1", "GLM-5.1", "Flagship", 128_000),
                ],
            },
            Self {
                id: "zai-anthropic",
                display_name: "Z.ai GLM (Anthropic Wire)",
                monogram: "ZB",
                color_hex: "#1d4ed8",
                wire_dialect: WireDialect::AnthropicMessages,
                best_for: "GLM-5 models over Anthropic Messages wire",
                docs_url: "https://z.ai/manage-apikey/apikey-list",
                aliases: &["zhipu-anthropic", "glm-anthropic"],
                model_seeds: &[("glm-5.1", "GLM-5.1", "Flagship", 128_000)],
            },
            Self {
                id: "minimax",
                display_name: "MiniMax",
                monogram: "MM",
                color_hex: "#f43f5e",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "MiniMax M2.5 long-context agent execution",
                docs_url: "https://platform.minimax.io",
                aliases: &["minimax-io"],
                model_seeds: &[("minimax-m2.5", "MiniMax M2.5", "Flagship", 204_800)],
            },
            Self {
                id: "minimax-anthropic",
                display_name: "MiniMax (Anthropic Wire)",
                monogram: "MA",
                color_hex: "#e11d48",
                wire_dialect: WireDialect::AnthropicMessages,
                best_for: "MiniMax M2.5 via Anthropic Messages wire",
                docs_url: "https://platform.minimax.io",
                aliases: &["minimax-claude"],
                model_seeds: &[("minimax-m2.5", "MiniMax M2.5", "Flagship", 204_800)],
            },
            Self {
                id: "cohere",
                display_name: "Cohere",
                monogram: "CO",
                color_hex: "#10b981",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "Enterprise RAG, grounded search & Command A coding",
                docs_url: "https://dashboard.cohere.com/api-keys",
                aliases: &["cohere-ai"],
                model_seeds: &[("command-a-03-2025", "Command A", "Enterprise", 256_000)],
            },
            Self {
                id: "perplexity",
                display_name: "Perplexity Sonar",
                monogram: "PX",
                color_hex: "#06b6d4",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "Live web-grounded technical research & Sonar Reasoning",
                docs_url: "https://www.perplexity.ai/settings/api",
                aliases: &["pplx", "sonar"],
                model_seeds: &[(
                    "sonar-reasoning-pro",
                    "Sonar Reasoning Pro",
                    "Web-Grounded",
                    128_000,
                )],
            },
            Self {
                id: "meta",
                display_name: "Meta Model API",
                monogram: "MT",
                color_hex: "#3b82f6",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "Direct Meta Llama & Muse Spark open-weights endpoints",
                docs_url: "https://llama.developer.meta.com",
                aliases: &["llama-api", "meta-llama"],
                model_seeds: &[(
                    "muse-spark-open",
                    "Muse Spark Open",
                    "Open Frontier",
                    128_000,
                )],
            },
            Self {
                id: "nous",
                display_name: "Nous Research",
                monogram: "NR",
                color_hex: "#a855f7",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "Hermes 4 open reasoning & structured function calling",
                docs_url: "https://portal.nousresearch.com",
                aliases: &["nousresearch", "hermes"],
                model_seeds: &[
                    ("hermes-4-405b", "Hermes 4 405B", "Flagship Open", 131_072),
                    ("hermes-4-70b", "Hermes 4 70B", "Fast Open", 131_072),
                ],
            },
            Self {
                id: "xiaomi-mimo",
                display_name: "Xiaomi MiMo",
                monogram: "XM",
                color_hex: "#fb923c",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "Fast MiMo V2 reasoning & compact code synthesis",
                docs_url: "https://platform.xiaomimimo.com",
                aliases: &["mimo", "xiaomi"],
                model_seeds: &[("mimo-v2-flash", "MiMo V2 Flash", "Fast", 128_000)],
            },
            Self {
                id: "arcee",
                display_name: "Arcee AI",
                monogram: "AR",
                color_hex: "#64748b",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "Specialized small & domain-adapted enterprise models",
                docs_url: "https://conductor.arcee.ai",
                aliases: &["arcee-ai"],
                model_seeds: &[(
                    "virtuoso-large",
                    "Arcee Virtuoso Large",
                    "Enterprise",
                    128_000,
                )],
            },
            Self {
                id: "stepfun",
                display_name: "StepFun",
                monogram: "SF",
                color_hex: "#22d3ee",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "Multimodal & long-context Step models",
                docs_url: "https://platform.stepfun.com",
                aliases: &["step"],
                model_seeds: &[("step-2-16k", "Step 2", "Generalist", 128_000)],
            },
            Self {
                id: "sakana",
                display_name: "Sakana AI (Fugu)",
                monogram: "SK",
                color_hex: "#f87171",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "Evolutionary model merges & Japanese/multilingual engineering",
                docs_url: "https://sakana.ai",
                aliases: &["sakana-ai", "fugu"],
                model_seeds: &[("fugu-1", "Sakana Fugu", "Specialist", 128_000)],
            },
            Self {
                id: "longcat",
                display_name: "Meituan LongCat",
                monogram: "LC",
                color_hex: "#facc15",
                wire_dialect: WireDialect::ChatCompletions,
                best_for: "High-throughput LongCat coding & reasoning",
                docs_url: "https://longcat.chat",
                aliases: &["meituan", "meituan-longcat"],
                model_seeds: &[("longcat-flash-chat", "LongCat Flash", "Fast", 128_000)],
            },
        ]
    }
}

impl IProviderModule for FrontierLabProviderModule {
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
        ProviderTier::Flagship
    }
    fn wire_dialect(&self) -> WireDialect {
        self.wire_dialect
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
        self.model_seeds
            .iter()
            .map(|(id, label, role, ctx)| FactoryModelDescriptor {
                id: (*id).to_string(),
                display_name: (*label).to_string(),
                role: (*role).to_string(),
                summary: format!("{} routed via {}.", label, self.display_name),
                context_window_tokens: *ctx,
                billing_class: ProviderBillingClass::Metered,
                aliases: vec![],
            })
            .collect()
    }
}
