// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};

/// Canonical wire transport dialect across all 65+ providers (`Codewhale wire.rs` parity).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireDialect {
    ChatCompletions,
    AnthropicMessages,
    OpenAiResponses,
    GoogleGemini,
}

impl WireDialect {
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChatCompletions => "chat_completions",
            Self::AnthropicMessages => "anthropic_messages",
            Self::OpenAiResponses => "openai_responses",
            Self::GoogleGemini => "google_gemini",
        }
    }

    pub fn parse_override(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "chat" | "chat_completions" | "openai" | "openai_chat" => Some(Self::ChatCompletions),
            "anthropic" | "anthropic_messages" | "messages" | "claude" => {
                Some(Self::AnthropicMessages)
            }
            "responses" | "openai_responses" | "codex" => Some(Self::OpenAiResponses),
            "gemini" | "google" | "google_gemini" => Some(Self::GoogleGemini),
            _ => None,
        }
    }
}

/// Billing semantics declared per provider descriptor (`Codewhale Honest Pricing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderBillingClass {
    Metered,
    LocalNoBill,
    Subscription,
}

/// Static sovereign metadata for a canonical LLM provider (`Codewhale provider_descriptors.json` distilled).
#[derive(Debug, Clone, Copy)]
pub struct ProviderDescriptor {
    pub id: &'static str,
    pub display_name: &'static str,
    pub aliases: &'static [&'static str],
    pub env_vars: &'static [&'static str],
    pub endpoint_env: Option<&'static str>,
    pub default_endpoint: &'static str,
    pub default_model: &'static str,
    pub wire_dialect: WireDialect,
    pub responses_profile: Option<&'static str>,
    pub billing_class: ProviderBillingClass,
    pub secret_slot: &'static str,
    pub catalog_vendor: &'static str,
    pub requires_api_key: bool,
    pub credential_url: &'static str,
    pub model_aware: bool,
    pub retired: bool,
}

pub(crate) fn normalize_provider_token(raw: &str) -> String {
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


macro_rules! p {
    ($id:expr, $name:expr, $aliases:expr, $envs:expr, $ep_env:expr, $ep:expr, $model:expr, $wire:ident, $rprof:expr, $bill:ident, $slot:expr, $vendor:expr, $req_key:expr, $url:expr) => {
        ProviderDescriptor {
            id: $id,
            display_name: $name,
            aliases: $aliases,
            env_vars: $envs,
            endpoint_env: $ep_env,
            default_endpoint: $ep,
            default_model: $model,
            wire_dialect: WireDialect::$wire,
            responses_profile: $rprof,
            billing_class: ProviderBillingClass::$bill,
            secret_slot: $slot,
            catalog_vendor: $vendor,
            requires_api_key: $req_key,
            credential_url: $url,
            model_aware: false,
            retired: false,
        }
    };
    (model_aware: $id:expr, $name:expr, $aliases:expr, $envs:expr, $ep_env:expr, $ep:expr, $model:expr, $wire:ident, $rprof:expr, $bill:ident, $slot:expr, $vendor:expr, $req_key:expr, $url:expr) => {
        ProviderDescriptor {
            id: $id,
            display_name: $name,
            aliases: $aliases,
            env_vars: $envs,
            endpoint_env: $ep_env,
            default_endpoint: $ep,
            default_model: $model,
            wire_dialect: WireDialect::$wire,
            responses_profile: $rprof,
            billing_class: ProviderBillingClass::$bill,
            secret_slot: $slot,
            catalog_vendor: $vendor,
            requires_api_key: $req_key,
            credential_url: $url,
            model_aware: true,
            retired: false,
        }
    };
}
pub(crate) use p;

pub(crate) const PROVIDER_DESCRIPTORS_TAIL: [ProviderDescriptor; 33] = [
    p!(
        "siliconflow-CN",
        "SiliconFlow (CN)",
        &["siliconflow-cn", "siliconflow_cn", "siliconflowcn"],
        &["SILICONFLOW_API_KEY"],
        Some("SILICONFLOW_CN_BASE_URL"),
        "https://api.siliconflow.cn/v1",
        "deepseek-ai/DeepSeek-V4-Pro",
        ChatCompletions,
        None,
        Metered,
        "siliconflow",
        "deepseek",
        true,
        "https://cloud.siliconflow.cn/account/ak"
    ),
    p!(
        "cerebras",
        "Cerebras",
        &["cerebras-ai"],
        &["CEREBRAS_API_KEY"],
        Some("CEREBRAS_BASE_URL"),
        "https://api.cerebras.ai/v1",
        "llama-3.3-70b",
        ChatCompletions,
        None,
        Metered,
        "cerebras",
        "cerebras",
        true,
        "https://cloud.cerebras.ai"
    ),
    p!(
        "baseten",
        "Baseten",
        &["baseten-ai"],
        &["BASETEN_API_KEY"],
        Some("BASETEN_BASE_URL"),
        "https://inference.baseten.co/v1",
        "deepseek-ai/DeepSeek-V3",
        ChatCompletions,
        None,
        Metered,
        "baseten",
        "deepseek",
        true,
        "https://app.baseten.co/settings/api_keys"
    ),
    p!(
        "novita",
        "Novita AI",
        &["novita-ai", "novitaai"],
        &["NOVITA_API_KEY"],
        Some("NOVITA_BASE_URL"),
        "https://api.novita.ai/v3/openai",
        "deepseek/deepseek-v3",
        ChatCompletions,
        None,
        Metered,
        "novita",
        "deepseek",
        true,
        "https://novita.ai/settings/key-management"
    ),
    p!(
        "arcee",
        "Arcee AI",
        &["arcee-ai", "arcee_ai"],
        &["ARCEE_API_KEY"],
        Some("ARCEE_BASE_URL"),
        "https://api.arcee.ai/api/v1",
        "trinity-large-thinking",
        ChatCompletions,
        None,
        Metered,
        "arcee",
        "arcee-ai",
        true,
        "https://chat.arcee.ai/account/api-keys"
    ),
    p!(
        "xiaomi-mimo",
        "Xiaomi MiMo",
        &["xiaomi", "mimo"],
        &["MIMO_API_KEY", "XIAOMI_API_KEY"],
        Some("MIMO_BASE_URL"),
        "https://api.xiaomimimo.com/v1",
        "mimo-v2-flash",
        ChatCompletions,
        None,
        Metered,
        "xiaomi-mimo",
        "xiaomi",
        true,
        "https://platform.xiaomimimo.com"
    ),
    p!(
        "stepfun",
        "StepFun",
        &["step", "step-ai"],
        &["STEPFUN_API_KEY"],
        Some("STEPFUN_BASE_URL"),
        "https://api.stepfun.com/v1",
        "step-3",
        ChatCompletions,
        None,
        Metered,
        "stepfun",
        "stepfun",
        true,
        "https://platform.stepfun.com"
    ),
    p!(
        "huggingface",
        "Hugging Face Router",
        &["hf", "hf-inference"],
        &["HF_TOKEN", "HUGGINGFACE_API_KEY"],
        Some("HF_BASE_URL"),
        "https://router.huggingface.co/v1",
        "Qwen/Qwen3-Coder-480B-A35B-Instruct",
        ChatCompletions,
        None,
        Metered,
        "huggingface",
        "qwen",
        true,
        "https://huggingface.co/settings/tokens"
    ),
    p!(
        "modelscope",
        "ModelScope",
        &["model-scope", "model_scope", "modelscope-cn"],
        &["MODELSCOPE_API_KEY"],
        Some("MODELSCOPE_BASE_URL"),
        "https://api-inference.modelscope.cn/v1",
        "Qwen/Qwen3.5-397B-A17B",
        ChatCompletions,
        None,
        Metered,
        "modelscope",
        "qwen",
        true,
        "https://modelscope.cn/my/myaccesstoken"
    ),
    p!(
        "qianfan",
        "Baidu Qianfan",
        &["baidu-qianfan", "baidu_qianfan", "baidu"],
        &["QIANFAN_API_KEY", "BAIDU_QIANFAN_API_KEY"],
        Some("QIANFAN_BASE_URL"),
        "https://api.baiduqianfan.ai/v1",
        "ernie-4.0-turbo-8k",
        ChatCompletions,
        None,
        Metered,
        "qianfan",
        "baidu",
        true,
        "https://console.bce.baidu.com/iam/#/iam/apikey/list"
    ),
    p!(
        "openmodel",
        "OpenModel",
        &["open-model", "open_model"],
        &["OPENMODEL_API_KEY"],
        Some("OPENMODEL_BASE_URL"),
        "https://api.openmodel.ai",
        "deepseek-v4-flash",
        AnthropicMessages,
        None,
        Metered,
        "openmodel",
        "deepseek",
        true,
        "https://console.openmodel.ai/api-keys"
    ),
    p!(
        "sakana",
        "Sakana AI (Fugu)",
        &["sakana-ai", "sakana_ai", "fugu"],
        &["FUGU_API_KEY", "SAKANA_API_KEY"],
        Some("SAKANA_BASE_URL"),
        "https://api.sakana.ai/v1",
        "fugu",
        ChatCompletions,
        None,
        Metered,
        "sakana",
        "sakana",
        true,
        "https://console.sakana.ai/"
    ),
    p!(
        "longcat",
        "Meituan LongCat",
        &["long-cat", "long_cat", "meituan-longcat", "meituan"],
        &["LONGCAT_API_KEY"],
        Some("LONGCAT_BASE_URL"),
        "https://api.longcat.chat/openai/v1",
        "LongCat-2.0",
        ChatCompletions,
        None,
        Metered,
        "longcat",
        "longcat",
        true,
        "https://longcat.chat/platform/api_keys"
    ),
    p!(
        "meta",
        "Meta Model API",
        &["meta-ai", "meta_ai", "meta-model-api", "muse", "muse-spark"],
        &["META_MODEL_API_KEY", "MODEL_API_KEY"],
        Some("META_BASE_URL"),
        "https://api.meta.ai/v1",
        "muse-spark-1.3",
        ChatCompletions,
        None,
        Metered,
        "meta",
        "meta",
        true,
        "https://developers.facebook.com"
    ),
    p!(
        "telecomjs",
        "TelecomJS TokenHub",
        &["telecom-js", "telecom_js", "telecomjs-cn", "tokenhub"],
        &["TELECOMJS_API_KEY"],
        Some("TELECOMJS_BASE_URL"),
        "https://aigw.telecomjs.com/v1",
        "deepseek-v4-pro",
        ChatCompletions,
        None,
        Metered,
        "telecomjs",
        "deepseek",
        true,
        "https://aigw.telecomjs.com/"
    ),
    p!(
        "edenai",
        "Eden AI",
        &["eden-ai", "eden_ai"],
        &["EDENAI_API_KEY"],
        Some("EDENAI_BASE_URL"),
        "https://api.edenai.run/v3",
        "deepseek/deepseek-v4-pro",
        ChatCompletions,
        None,
        Metered,
        "edenai",
        "openrouter",
        true,
        "https://app.edenai.run/admin/account/developer"
    ),
    p!(
        "zenmux",
        "ZenMux",
        &["zen-mux", "zen_mux"],
        &["ZENMUX_API_KEY"],
        Some("ZENMUX_BASE_URL"),
        "https://zenmux.ai/api/v1",
        "deepseek/deepseek-v4.1-flash",
        ChatCompletions,
        None,
        Metered,
        "zenmux",
        "openrouter",
        true,
        "https://zenmux.ai/settings/keys"
    ),
    p!(
        "csdn",
        "CSDN Starmap",
        &["csdn-ai", "csdn_ai", "csdn-coding-plan", "starmap"],
        &["CSDN_API_KEY"],
        Some("CSDN_BASE_URL"),
        "https://ai.csdn.net/api/model/v1",
        "glm_for_coding",
        ChatCompletions,
        None,
        Metered,
        "csdn",
        "z-ai",
        true,
        "https://ai.csdn.net"
    ),
    p!(
        "perplexity",
        "Perplexity Sonar",
        &["pplx", "sonar"],
        &["PERPLEXITY_API_KEY", "PPLX_API_KEY"],
        None,
        "https://api.perplexity.ai",
        "sonar-reasoning-pro",
        ChatCompletions,
        None,
        Metered,
        "perplexity",
        "perplexity",
        true,
        "https://www.perplexity.ai/settings/api"
    ),
    p!(
        "cohere",
        "Cohere",
        &["command-r", "command-a"],
        &["COHERE_API_KEY", "CO_API_KEY"],
        None,
        "https://api.cohere.ai/compatibility/v1",
        "command-a-03-2025",
        ChatCompletions,
        None,
        Metered,
        "cohere",
        "cohere",
        true,
        "https://dashboard.cohere.com/api-keys"
    ),
    p!(
        "concentrate",
        "Concentrate AI",
        &["concentrate-ai"],
        &["CONCENTRATE_API_KEY"],
        Some("CONCENTRATE_BASE_URL"),
        "https://api.concentrate.ai/v1",
        "gpt-5.4",
        OpenAiResponses,
        Some("concentrate"),
        Metered,
        "concentrate",
        "openai",
        true,
        "https://concentrate.ai"
    ),
    p!(model_aware: "codewhale", "Codewhale", &["codewhale-api", "codewhale_api", "cw-api", "codewhale-cloud"], &["CODEWHALE_API_KEY"], Some("CODEWHALE_API_BASE"), "https://api.codewhale.net/v1", "deepseek/deepseek-v4-pro", ChatCompletions, None, Metered, "codewhale", "openrouter", true, "https://codewhale.net"),
    p!(model_aware: "opencode", "OpenCode Zen", &["opencode-zen", "opencode_zen", "zen"], &["OPENCODE_API_KEY"], Some("OPENCODE_BASE_URL"), "https://opencode.ai/zen/v1", "claude-sonnet-4.6", ChatCompletions, None, Metered, "opencode", "anthropic", true, "https://opencode.ai/zen"),
    p!(model_aware: "opencode-go", "OpenCode Go", &["opencode_go", "opencodego"], &["OPENCODE_GO_API_KEY"], Some("OPENCODE_GO_BASE_URL"), "https://opencode.ai/zen/go/v1", "deepseek-v4-pro", ChatCompletions, None, Subscription, "opencode-go", "deepseek", true, "https://opencode.ai/auth"),
    p!(
        "nous",
        "Nous Research",
        &["nousresearch", "hermes"],
        &["NOUS_API_KEY"],
        Some("NOUS_BASE_URL"),
        "https://inference-api.nousresearch.com/v1",
        "Hermes-4-70B",
        ChatCompletions,
        None,
        Metered,
        "nous",
        "nousresearch",
        true,
        "https://portal.nousresearch.com"
    ),
    p!(
        "ollama-cloud",
        "Ollama Cloud",
        &["ollama_cloud", "ollamacloud"],
        &["OLLAMA_CLOUD_API_KEY", "OLLAMA_API_KEY"],
        Some("OLLAMA_CLOUD_BASE_URL"),
        "https://ollama.com/v1",
        "gpt-oss:120b",
        ChatCompletions,
        None,
        Metered,
        "ollama-cloud",
        "ollama",
        true,
        "https://ollama.com/settings/keys"
    ),
    p!(
        "ollama",
        "Ollama (Local)",
        &["ollama-local"],
        &["OLLAMA_API_KEY"],
        Some("OLLAMA_BASE_URL"),
        "http://127.0.0.1:11434/v1",
        "qwen2.5-coder:14b",
        ChatCompletions,
        None,
        LocalNoBill,
        "ollama",
        "local",
        false,
        "https://ollama.com"
    ),
    p!(
        "vllm",
        "vLLM (Local)",
        &["vllm-local"],
        &["VLLM_API_KEY"],
        Some("VLLM_BASE_URL"),
        "http://127.0.0.1:8000/v1",
        "Qwen/Qwen2.5-Coder-32B-Instruct",
        ChatCompletions,
        None,
        LocalNoBill,
        "vllm",
        "local",
        false,
        "https://docs.vllm.ai"
    ),
    p!(
        "sglang",
        "SGLang (Local)",
        &["sglang-local"],
        &["SGLANG_API_KEY"],
        Some("SGLANG_BASE_URL"),
        "http://127.0.0.1:30000/v1",
        "Qwen/Qwen2.5-Coder-32B-Instruct",
        ChatCompletions,
        None,
        LocalNoBill,
        "sglang",
        "local",
        false,
        "https://docs.sglang.ai"
    ),
    p!(
        "lmstudio",
        "LM Studio (Local)",
        &["lm-studio", "lms"],
        &["LM_STUDIO_API_KEY"],
        Some("LM_STUDIO_BASE_URL"),
        "http://127.0.0.1:1234/v1",
        "qwen2.5-coder-14b-instruct",
        ChatCompletions,
        None,
        LocalNoBill,
        "lmstudio",
        "local",
        false,
        "https://lmstudio.ai"
    ),
    p!(
        "apple-playground",
        "On-Device Playground",
        &["apple", "foundation-models", "apple-intelligence"],
        &["HEAV3NS_LOCAL_MODEL_TOKEN"],
        Some("HEAV3NS_LOCAL_MODEL_URL"),
        "http://127.0.0.1:11434/v1",
        "apple-foundation-local",
        ChatCompletions,
        None,
        LocalNoBill,
        "apple-playground",
        "local",
        false,
        "https://developer.apple.com/documentation/foundationmodels"
    ),
    p!(
        "custom",
        "Custom OpenAI Gateway",
        &["openai-compatible", "litellm", "gateway"],
        &["CUSTOM_LLM_API_KEY", "LITELLM_API_KEY"],
        Some("CUSTOM_LLM_BASE_URL"),
        "http://127.0.0.1:4000/v1",
        "gpt-5.4",
        ChatCompletions,
        None,
        Metered,
        "custom",
        "custom",
        false,
        "https://docs.litellm.ai"
    ),
    ProviderDescriptor {
        id: "antigravity",
        display_name: "Antigravity (Retired)",
        aliases: &["agy"],
        env_vars: &[],
        endpoint_env: None,
        default_endpoint: "https://generativelanguage.googleapis.com/v1beta/openai",
        default_model: "gemini-3-pro",
        wire_dialect: WireDialect::ChatCompletions,
        responses_profile: None,
        billing_class: ProviderBillingClass::Metered,
        secret_slot: "antigravity",
        catalog_vendor: "google",
        requires_api_key: true,
        credential_url: "https://aistudio.google.com/apikey",
        model_aware: false,
        retired: true,
    },
];

pub const LEGACY_ANTIGRAVITY_TOMBSTONE_MESSAGE: &str =
    "Provider 'antigravity' ('agy') is retired and disabled; switch to 'gemini' (GEMINI_API_KEY) instead.";


/// OpenCode Go's closed transport roster: `(canonical_wire_id, WireDialect)` (`Codewhale opencode_go.rs` parity).
pub const OPENCODE_GO_TRANSPORTS: &[(&str, WireDialect)] = &[
    ("deepseek-v4-pro", WireDialect::ChatCompletions),
    ("grok-4.5", WireDialect::ChatCompletions),
    ("glm-5.2", WireDialect::ChatCompletions),
    ("glm-5.1", WireDialect::ChatCompletions),
    ("kimi-k3", WireDialect::ChatCompletions),
    ("kimi-k2.7-code", WireDialect::ChatCompletions),
    ("kimi-k2.6", WireDialect::ChatCompletions),
    ("deepseek-v4-flash", WireDialect::ChatCompletions),
    ("mimo-v2.5", WireDialect::ChatCompletions),
    ("mimo-v2.5-pro", WireDialect::ChatCompletions),
    ("glm-5.3-flash", WireDialect::ChatCompletions),
    ("glm-5.3", WireDialect::ChatCompletions),
    ("longcat-2.0", WireDialect::ChatCompletions),
    ("deepseek-v4-flash-vision-exp", WireDialect::ChatCompletions),
    ("hy4-preview", WireDialect::ChatCompletions),
    ("hy3", WireDialect::ChatCompletions),
    ("omen-alpha", WireDialect::ChatCompletions),
    ("deepseek-v4.1-flash", WireDialect::ChatCompletions),
    ("grok-4.6", WireDialect::OpenAiResponses),
    ("gpt-5.6-luna", WireDialect::OpenAiResponses),
    ("muse-spark-1.3-contributor", WireDialect::OpenAiResponses),
    ("muse-spark-1.2-contributor", WireDialect::OpenAiResponses),
    ("minimax-m3", WireDialect::AnthropicMessages),
    ("minimax-m2.7", WireDialect::AnthropicMessages),
    ("minimax-m2.5", WireDialect::AnthropicMessages),
    ("qwen3.8-max", WireDialect::AnthropicMessages),
    ("qwen3.8-flash", WireDialect::AnthropicMessages),
    ("qwen3.7-max", WireDialect::AnthropicMessages),
    ("qwen3.7-plus", WireDialect::AnthropicMessages),
    ("qwen3.6-plus", WireDialect::AnthropicMessages),
];

/// Canonicalizes an OpenCode Go model selector and resolves its documented wire dialect (`None` if unsupported).
pub fn resolve_opencode_go_model(model: &str) -> Option<(&'static str, WireDialect)> {
    let norm = model.trim().to_ascii_lowercase().replace(['_', ' '], "-");
    let stripped = norm.strip_prefix("opencode-go/").unwrap_or(&norm);
    let aliased = match stripped {
        "grok-4-5" => "grok-4.5",
        "glm-5-2" => "glm-5.2",
        "glm-5-1" => "glm-5.1",
        "kimi-k2-7-code" => "kimi-k2.7-code",
        "kimi-k2-6" => "kimi-k2.6",
        "deepseek-v4pro" => "deepseek-v4-pro",
        "deepseek-v4flash" => "deepseek-v4-flash",
        "deepseek-flash" => "deepseek-v4.1-flash",
        "mimo-v2-5" => "mimo-v2.5",
        "mimo-v2-5-pro" => "mimo-v2.5-pro",
        other => other,
    };
    OPENCODE_GO_TRANSPORTS
        .iter()
        .copied()
        .find(|(id, _)| *id == aliased)
}

/// Canonicalizes an OpenCode Go model ID (`Codewhale opencode_go_model_id` parity).
#[inline]
pub fn opencode_go_model_id(model: &str) -> Option<&'static str> {
    resolve_opencode_go_model(model).map(|(id, _)| id)
}

pub(crate) fn is_official_deepseek_endpoint(endpoint: &str) -> bool {
    let trimmed = endpoint.trim().trim_end_matches('/').to_ascii_lowercase();
    matches!(
        trimmed.as_str(),
        "" | "https://api.deepseek.com"
            | "https://api.deepseek.com/v1"
            | "https://api.deepseek.com/beta"
            | "https://api.deepseeki.com"
            | "https://api.deepseeki.com/v1"
            | "https://api.deepseeki.com/beta"
    )
}

