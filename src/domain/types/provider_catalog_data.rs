// [LAYER: DOMAIN]
use crate::domain::types::provider_catalog_data_ext::is_official_deepseek_endpoint;
use crate::domain::types::provider_catalog_data_ext::p;
use crate::domain::types::provider_catalog_data_ext::PROVIDER_DESCRIPTORS_TAIL;
pub(crate) use crate::domain::types::provider_catalog_data_ext::normalize_provider_token;
pub use crate::domain::types::provider_catalog_data_ext::opencode_go_model_id;
pub use crate::domain::types::provider_catalog_data_ext::resolve_opencode_go_model;
pub use crate::domain::types::provider_catalog_data_ext::ProviderBillingClass;
pub use crate::domain::types::provider_catalog_data_ext::ProviderDescriptor;
pub use crate::domain::types::provider_catalog_data_ext::WireDialect;
pub use crate::domain::types::provider_catalog_data_ext::LEGACY_ANTIGRAVITY_TOMBSTONE_MESSAGE;
pub use crate::domain::types::provider_catalog_data_ext::OPENCODE_GO_TRANSPORTS;
use crate::plumbing::hash_and_math::levenshtein;

const fn concat_descriptors<const A: usize, const B: usize, const N: usize>(
    a: &[ProviderDescriptor; A],
    b: &[ProviderDescriptor; B],
) -> [ProviderDescriptor; N] {
    assert!(A + B == N);
    let mut out = [a[0]; N];
    let mut i = 0;
    while i < A {
        out[i] = a[i];
        i += 1;
    }
    let mut j = 0;
    while j < B {
        out[A + j] = b[j];
        j += 1;
    }
    out
}

const PROVIDER_DESCRIPTORS_HEAD: [ProviderDescriptor; 33] = [
    p!(model_aware: "openai", "OpenAI API", &["openai-api", "gpt", "chatgpt-api"], &["OPENAI_API_KEY"], Some("OPENAI_BASE_URL"), "https://api.openai.com/v1", "gpt-6.3-astra", ChatCompletions, Some("standard"), Metered, "openai", "openai", true, "https://platform.openai.com/api-keys"),
    p!(
        "openai-codex",
        "OpenAI Codex (Responses)",
        &["codex", "chatgpt", "openai-responses"],
        &["CODEX_API_KEY", "OPENAI_API_KEY"],
        Some("OPENAI_BASE_URL"),
        "https://api.openai.com/v1",
        "gpt-6.3-astra",
        OpenAiResponses,
        Some("codex"),
        Subscription,
        "openai-codex",
        "openai",
        true,
        "https://platform.openai.com/api-keys"
    ),
    p!(
        "anthropic",
        "Anthropic Claude",
        &["claude", "anthropic-api"],
        &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"],
        Some("ANTHROPIC_BASE_URL"),
        "https://api.anthropic.com/v1",
        "claude-sonnet-5.5",
        AnthropicMessages,
        None,
        Metered,
        "anthropic",
        "anthropic",
        true,
        "https://console.anthropic.com/settings/keys"
    ),
    p!(
        "claude-subscription-directsdk-experimental",
        "Claude Subscription",
        &["claude-subscription", "claude-max", "claude-code"],
        &[
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_API_KEY"
        ],
        Some("ANTHROPIC_BASE_URL"),
        "https://api.anthropic.com/v1",
        "claude-sonnet-4.6",
        AnthropicMessages,
        None,
        Subscription,
        "claude-subscription",
        "anthropic",
        true,
        "https://claude.ai/settings"
    ),
    p!(
        "gemini",
        "Google Gemini",
        &["google", "google-gemini", "ai-studio", "gemini-api"],
        &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        Some("GEMINI_BASE_URL"),
        "https://generativelanguage.googleapis.com/v1beta",
        "gemini-4-carbon",
        GoogleGemini,
        None,
        Metered,
        "gemini",
        "google",
        true,
        "https://aistudio.google.com/apikey"
    ),
    p!(model_aware: "deepseek", "DeepSeek", &["deepseek-chat", "deepseek-v4"], &["DEEPSEEK_API_KEY"], Some("DEEPSEEK_BASE_URL"), "https://api.deepseek.com/v1", "deepseek-v4-pro", ChatCompletions, Some("deepseek_stateless_plain_reasoning"), Metered, "deepseek", "deepseek", true, "https://platform.deepseek.com/api_keys"),
    p!(
        "deepseek-anthropic",
        "DeepSeek (Anthropic Wire)",
        &["deepseek-claude"],
        &["DEEPSEEK_API_KEY"],
        Some("DEEPSEEK_ANTHROPIC_BASE_URL"),
        "https://api.deepseek.com/anthropic/v1",
        "deepseek-chat",
        AnthropicMessages,
        None,
        Metered,
        "deepseek",
        "deepseek",
        true,
        "https://platform.deepseek.com/api_keys"
    ),
    p!(
        "openrouter",
        "OpenRouter",
        &["or"],
        &["OPENROUTER_API_KEY"],
        Some("OPENROUTER_BASE_URL"),
        "https://openrouter.ai/api/v1",
        "anthropic/claude-sonnet-5.5",
        ChatCompletions,
        None,
        Metered,
        "openrouter",
        "openrouter",
        true,
        "https://openrouter.ai/keys"
    ),
    p!(
        "orcarouter",
        "OrcaRouter",
        &["orca-router", "orca_router"],
        &["ORCAROUTER_API_KEY"],
        Some("ORCAROUTER_BASE_URL"),
        "https://api.orcarouter.ai/v1",
        "deepseek/deepseek-v4.1-flash-1017",
        ChatCompletions,
        None,
        Metered,
        "orcarouter",
        "openrouter",
        true,
        "https://www.orcarouter.ai"
    ),
    p!(
        "xai",
        "xAI Grok",
        &["x-ai", "grok"],
        &["XAI_API_KEY"],
        Some("XAI_BASE_URL"),
        "https://api.x.ai/v1",
        "grok-4.7",
        ChatCompletions,
        None,
        Metered,
        "xai",
        "x-ai",
        true,
        "https://console.x.ai"
    ),
    p!(
        "xai-auth",
        "xAI Grok (OAuth)",
        &[
            "xai-oauth",
            "xai_oauth",
            "grok-oauth",
            "grok-subscription",
            "supergrok"
        ],
        &["XAI_OAUTH_TOKEN"],
        Some("XAI_CLI_BASE_URL"),
        "https://cli-chat-proxy.grok.com/v1",
        "grok-4.6",
        OpenAiResponses,
        Some("xai_oauth"),
        Subscription,
        "xai-auth",
        "x-ai",
        true,
        "https://accounts.x.ai"
    ),
    p!(
        "groq",
        "Groq",
        &["groqcloud"],
        &["GROQ_API_KEY"],
        Some("GROQ_BASE_URL"),
        "https://api.groq.com/openai/v1",
        "llama-3.3-70b-versatile",
        ChatCompletions,
        None,
        Metered,
        "groq",
        "groq",
        true,
        "https://console.groq.com/keys"
    ),
    p!(
        "mistral",
        "Mistral AI",
        &["mistralai", "codestral"],
        &["MISTRAL_API_KEY"],
        Some("MISTRAL_BASE_URL"),
        "https://api.mistral.ai/v1",
        "mistral-large-latest",
        ChatCompletions,
        None,
        Metered,
        "mistral",
        "mistralai",
        true,
        "https://console.mistral.ai/api-keys"
    ),
    p!(
        "qwen",
        "Alibaba Qwen (DashScope)",
        &["dashscope", "alibaba", "aliyun", "tongyi"],
        &["DASHSCOPE_API_KEY", "QWEN_API_KEY"],
        Some("DASHSCOPE_BASE_URL"),
        "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        "qwen3.8-max-prime",
        ChatCompletions,
        None,
        Metered,
        "qwen",
        "qwen",
        true,
        "https://bailian.console.aliyun.com"
    ),
    p!(
        "qwen-anthropic",
        "Qwen (Anthropic Wire)",
        &["dashscope-anthropic"],
        &["DASHSCOPE_API_KEY", "QWEN_API_KEY"],
        None,
        "https://dashscope-intl.aliyuncs.com/apps/anthropic/v1",
        "qwen3.8-max-prime",
        AnthropicMessages,
        None,
        Metered,
        "qwen",
        "qwen",
        true,
        "https://bailian.console.aliyun.com"
    ),
    p!(
        "modelstudio-token-plan",
        "Alibaba Cloud Model Studio",
        &[
            "modelstudio",
            "alibaba-token-plan",
            "dashscope-token-plan",
            "modelstudio_token_plan"
        ],
        &["MODELSTUDIO_API_KEY", "DASHSCOPE_API_KEY"],
        Some("MODELSTUDIO_BASE_URL"),
        "https://token-plan.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1",
        "qwen3.8-max",
        ChatCompletions,
        None,
        Subscription,
        "modelstudio-token-plan",
        "qwen",
        true,
        "https://modelstudio.console.alibabacloud.com/"
    ),
    p!(
        "modelstudio-token-plan-anthropic",
        "Model Studio (Token Plan, Anthropic)",
        &[
            "alibaba-token-plan-anthropic",
            "modelstudio_token_plan_anthropic"
        ],
        &["MODELSTUDIO_API_KEY", "DASHSCOPE_API_KEY"],
        None,
        "https://token-plan.ap-southeast-1.maas.aliyuncs.com/apps/anthropic",
        "qwen3.8-max",
        AnthropicMessages,
        None,
        Subscription,
        "modelstudio-token-plan",
        "qwen",
        true,
        "https://modelstudio.console.alibabacloud.com/"
    ),
    p!(
        "modelstudio-coding-plan",
        "Model Studio (Coding Plan)",
        &[
            "alibaba-coding-plan",
            "dashscope-coding-plan",
            "modelstudio_coding_plan"
        ],
        &["MODELSTUDIO_API_KEY", "DASHSCOPE_API_KEY"],
        None,
        "https://coding-intl.dashscope.aliyuncs.com/v1",
        "qwen3.8-max",
        ChatCompletions,
        None,
        Subscription,
        "modelstudio-token-plan",
        "qwen",
        true,
        "https://modelstudio.console.alibabacloud.com/"
    ),
    p!(
        "modelstudio-coding-plan-anthropic",
        "Model Studio (Coding Plan, Anthropic)",
        &[
            "alibaba-coding-plan-anthropic",
            "modelstudio_coding_plan_anthropic"
        ],
        &["MODELSTUDIO_API_KEY", "DASHSCOPE_API_KEY"],
        None,
        "https://coding-intl.dashscope.aliyuncs.com/apps/anthropic",
        "qwen3.8-max",
        AnthropicMessages,
        None,
        Subscription,
        "modelstudio-token-plan",
        "qwen",
        true,
        "https://modelstudio.console.alibabacloud.com/"
    ),
    p!(
        "moonshot",
        "Moonshot Kimi",
        &["moonshotai", "kimi"],
        &["MOONSHOT_API_KEY", "KIMI_API_KEY"],
        Some("MOONSHOT_BASE_URL"),
        "https://api.moonshot.ai/v1",
        "kimi-k3.1-pro",
        ChatCompletions,
        None,
        Metered,
        "moonshot",
        "moonshotai",
        true,
        "https://platform.moonshot.ai/console/api-keys"
    ),
    p!(
        "kimi-code",
        "Kimi Code (Anthropic Wire)",
        &["kimi-coding", "moonshot-anthropic"],
        &["KIMI_CODE_API_KEY", "MOONSHOT_API_KEY"],
        None,
        "https://api.kimi.com/coding/v1",
        "kimi-k2.7-code",
        AnthropicMessages,
        None,
        Subscription,
        "kimi-code",
        "moonshotai",
        true,
        "https://www.kimi.com/code"
    ),
    p!(
        "zai",
        "Z.ai GLM",
        &["z-ai", "zhipu", "glm", "bigmodel"],
        &["ZAI_API_KEY", "ZHIPU_API_KEY"],
        Some("ZAI_BASE_URL"),
        "https://api.z.ai/api/paas/v4",
        "glm-5.3-flashx-legal",
        ChatCompletions,
        None,
        Metered,
        "zai",
        "z-ai",
        true,
        "https://z.ai/manage-apikey/apikey-list"
    ),
    p!(
        "zai-anthropic",
        "Z.ai GLM (Anthropic Wire)",
        &["glm-anthropic", "zhipu-anthropic"],
        &["ZAI_API_KEY", "ZHIPU_API_KEY"],
        None,
        "https://api.z.ai/api/anthropic/v1",
        "glm-5.3-flashx-legal",
        AnthropicMessages,
        None,
        Metered,
        "zai",
        "z-ai",
        true,
        "https://z.ai/manage-apikey/apikey-list"
    ),
    p!(
        "minimax",
        "MiniMax",
        &["minimax-io"],
        &["MINIMAX_API_KEY"],
        Some("MINIMAX_BASE_URL"),
        "https://api.minimax.io/v1",
        "MiniMax-M2.5",
        ChatCompletions,
        None,
        Metered,
        "minimax",
        "minimax",
        true,
        "https://platform.minimax.io"
    ),
    p!(
        "minimax-anthropic",
        "MiniMax (Anthropic Wire)",
        &["minimax-claude"],
        &["MINIMAX_API_KEY"],
        None,
        "https://api.minimax.io/anthropic/v1",
        "MiniMax-M2.5",
        AnthropicMessages,
        None,
        Metered,
        "minimax",
        "minimax",
        true,
        "https://platform.minimax.io"
    ),
    p!(
        "volcengine",
        "Volcengine Ark",
        &["ark", "doubao", "bytedance"],
        &["ARK_API_KEY", "VOLCENGINE_API_KEY"],
        Some("ARK_BASE_URL"),
        "https://ark.cn-beijing.volces.com/api/v3",
        "doubao-seed-2.0-pro",
        ChatCompletions,
        None,
        Metered,
        "volcengine",
        "bytedance",
        true,
        "https://console.volcengine.com/ark"
    ),
    p!(
        "wanjie-ark",
        "Wanjie Ark",
        &[
            "wanjie",
            "wanjie_ark",
            "ark-wanjie",
            "wanjieark",
            "wanjie-maas"
        ],
        &[
            "WANJIE_ARK_API_KEY",
            "WANJIE_API_KEY",
            "WANJIE_MAAS_API_KEY"
        ],
        Some("WANJIE_ARK_BASE_URL"),
        "https://maas-openapi.wanjiedata.com/api/v1",
        "deepseek-reasoner",
        ChatCompletions,
        None,
        Metered,
        "wanjie-ark",
        "deepseek",
        true,
        "https://wanjiedata.com"
    ),
    p!(
        "nvidia-nim",
        "NVIDIA NIM",
        &["nvidia", "nim", "build-nvidia"],
        &["NVIDIA_API_KEY", "NGC_API_KEY"],
        Some("NVIDIA_BASE_URL"),
        "https://integrate.api.nvidia.com/v1",
        "nvidia/llama-3.3-nemotron-super-49b-v1",
        ChatCompletions,
        None,
        Metered,
        "nvidia-nim",
        "nvidia",
        true,
        "https://build.nvidia.com"
    ),
    p!(
        "together",
        "Together AI",
        &["togetherai", "together-ai"],
        &["TOGETHER_API_KEY"],
        Some("TOGETHER_BASE_URL"),
        "https://api.together.xyz/v1",
        "deepseek-ai/DeepSeek-V3",
        ChatCompletions,
        None,
        Metered,
        "together",
        "together",
        true,
        "https://api.together.ai/settings/api-keys"
    ),
    p!(
        "fireworks",
        "Fireworks AI",
        &["fireworks-ai", "fw"],
        &["FIREWORKS_API_KEY"],
        Some("FIREWORKS_BASE_URL"),
        "https://api.fireworks.ai/inference/v1",
        "accounts/fireworks/models/deepseek-v3",
        ChatCompletions,
        None,
        Metered,
        "fireworks",
        "fireworks",
        true,
        "https://fireworks.ai/account/api-keys"
    ),
    p!(
        "deepinfra",
        "DeepInfra",
        &["deep-infra"],
        &["DEEPINFRA_API_KEY"],
        Some("DEEPINFRA_BASE_URL"),
        "https://api.deepinfra.com/v1/openai",
        "deepseek-ai/DeepSeek-V3",
        ChatCompletions,
        None,
        Metered,
        "deepinfra",
        "deepinfra",
        true,
        "https://deepinfra.com/dash/api_keys"
    ),
    p!(
        "atlascloud",
        "AtlasCloud",
        &["atlas-cloud", "atlas_cloud", "atlas"],
        &["ATLASCLOUD_API_KEY"],
        Some("ATLASCLOUD_BASE_URL"),
        "https://api.atlascloud.ai/v1",
        "deepseek-ai/deepseek-v4-flash",
        ChatCompletions,
        None,
        Metered,
        "atlascloud",
        "deepseek",
        true,
        "https://www.atlascloud.ai/console/api-keys"
    ),
    p!(
        "siliconflow",
        "SiliconFlow",
        &["sf", "silicon-flow"],
        &["SILICONFLOW_API_KEY"],
        Some("SILICONFLOW_BASE_URL"),
        "https://api.siliconflow.com/v1",
        "deepseek-ai/DeepSeek-V3",
        ChatCompletions,
        None,
        Metered,
        "siliconflow",
        "deepseek",
        true,
        "https://cloud.siliconflow.com/account/ak"
    ),
];

const PROVIDER_DESCRIPTORS_ALL: [ProviderDescriptor; 66] =
    concat_descriptors(&PROVIDER_DESCRIPTORS_HEAD, &PROVIDER_DESCRIPTORS_TAIL);

/// Complete sovereign provider registry (`64` active providers + `1` retired tombstone = `65` descriptors; full `Codewhale provider_descriptors.json` parity).
pub const PROVIDER_DESCRIPTORS: &[ProviderDescriptor] = &PROVIDER_DESCRIPTORS_ALL;

/// Looks up a [`ProviderDescriptor`] by canonical ID, camelCase RPC prefix (`opencodeGo`, `siliconflowCN`), alias, or shared `secret_slot`.
pub fn lookup_provider_descriptor(raw: &str) -> Option<&'static ProviderDescriptor> {
    let norm = normalize_provider_token(raw);
    if norm.is_empty() {
        return None;
    }
    PROVIDER_DESCRIPTORS
        .iter()
        .find(|d| {
            normalize_provider_token(d.id) == norm
                || d.aliases
                    .iter()
                    .any(|a| normalize_provider_token(a) == norm)
        })
        .or_else(|| {
            PROVIDER_DESCRIPTORS
                .iter()
                .find(|d| normalize_provider_token(d.secret_slot) == norm)
        })
}


/// Returns a fail-closed remediation message when `raw` names a retired provider tombstone (`antigravity` / `agy`).
pub fn retired_provider_remediation(raw: &str) -> Option<&'static str> {
    let desc = lookup_provider_descriptor(raw)?;
    if desc.retired {
        Some(LEGACY_ANTIGRAVITY_TOMBSTONE_MESSAGE)
    } else {
        None
    }
}

/// Returns `true` when `raw` resolves to a retired provider tombstone.
#[inline]
pub fn is_retired_provider(raw: &str) -> bool {
    retired_provider_remediation(raw).is_some()
}


/// Resolves per-model wire dialect and normalized wire model ID for `model_aware` & gateway providers.
pub fn resolve_model_aware_wire_and_model(
    provider_id: &str,
    raw_model: &str,
    endpoint: &str,
    default_wire: WireDialect,
) -> (WireDialect, String) {
    let trimmed = raw_model.trim();
    let canon_prov = lookup_provider_descriptor(provider_id)
        .map(|d| d.id)
        .unwrap_or(provider_id);

    match canon_prov {
        "openai" => {
            let low = trimmed.to_ascii_lowercase();
            let bare = low.split_once('/').map(|(_, s)| s).unwrap_or(&low);
            let ep = endpoint.trim().trim_end_matches('/').to_ascii_lowercase();
            let official_openai = ep.is_empty()
                || ep == "https://api.openai.com"
                || ep == "https://api.openai.com/v1";
            if official_openai
                && (bare.starts_with("gpt-6")
                    || bare.starts_with("gpt-5")
                    || bare.starts_with("o1")
                    || bare.starts_with("o3")
                    || bare.starts_with("o4")
                    || bare.starts_with("codex")
                    || bare.contains("astra")
                    || bare.contains("terra")
                    || bare.contains("sol")
                    || bare.contains("luna"))
            {
                (WireDialect::OpenAiResponses, trimmed.to_string())
            } else {
                (default_wire, trimmed.to_string())
            }
        }
        "concentrate" => {
            let stripped = trimmed.strip_prefix("concentrate/").unwrap_or(trimmed);
            (WireDialect::OpenAiResponses, stripped.to_string())
        }
        "codewhale" => {
            if trimmed.to_ascii_lowercase().starts_with("anthropic/") {
                (WireDialect::AnthropicMessages, trimmed.to_string())
            } else {
                (WireDialect::ChatCompletions, trimmed.to_string())
            }
        }
        "opencode-go" => {
            if let Some((canonical_id, dialect)) = resolve_opencode_go_model(trimmed) {
                (dialect, canonical_id.to_string())
            } else {
                (default_wire, trimmed.to_string())
            }
        }
        "opencode" => {
            let unprefixed = trimmed
                .strip_prefix("opencode/")
                .or_else(|| trimmed.strip_prefix("opencode-zen/"))
                .unwrap_or(trimmed);
            let low = unprefixed.to_ascii_lowercase();
            if low == "gpt-5.6" {
                return (WireDialect::OpenAiResponses, "gpt-5.6-sol".to_string());
            }
            if low.contains("muse-spark")
                || low.starts_with("gpt-5")
                || low.starts_with("gpt-6")
                || matches!(
                    low.as_str(),
                    "grok-4.7" | "grok-4.6" | "grok-4.5" | "grok-build-0.1"
                )
            {
                (WireDialect::OpenAiResponses, unprefixed.to_string())
            } else if low.starts_with("claude-")
                || matches!(
                    low.as_str(),
                    "qwen3.8-flash"
                        | "qwen3.7-max"
                        | "qwen3.7-plus"
                        | "qwen3.6-plus"
                        | "qwen3.5-plus"
                )
            {
                (WireDialect::AnthropicMessages, unprefixed.to_string())
            } else {
                (WireDialect::ChatCompletions, unprefixed.to_string())
            }
        }
        "deepseek" => {
            let low = trimmed.to_ascii_lowercase();
            if is_official_deepseek_endpoint(endpoint)
                && matches!(low.as_str(), "deepseek-flash" | "deepseek-v4-flash")
            {
                (WireDialect::OpenAiResponses, trimmed.to_string())
            } else {
                (WireDialect::ChatCompletions, trimmed.to_string())
            }
        }
        "gemini" => {
            let ep_low = endpoint.trim().to_ascii_lowercase();
            let path_part = ep_low
                .split(['?', '#'])
                .next()
                .unwrap_or(&ep_low)
                .trim_end_matches('/');
            if path_part.ends_with("/openai")
                || path_part.contains("/openai/")
                || path_part.ends_with("/chat/completions")
            {
                (WireDialect::ChatCompletions, trimmed.to_string())
            } else {
                (default_wire, trimmed.to_string())
            }
        }
        _ => (default_wire, trimmed.to_string()),
    }
}

/// Fuzzy-matches a mistyped provider selector against active sovereign providers (`Levenshtein <= 2`).
pub fn suggest_provider_slug(raw: &str) -> Option<&'static str> {
    let norm = normalize_provider_token(raw);
    if norm.len() < 2 {
        return None;
    }
    let mut best: Option<(usize, &'static str)> = None;
    for desc in PROVIDER_DESCRIPTORS {
        if desc.retired {
            continue;
        }
        let d_id = normalize_provider_token(desc.id);
        let mut min_d = levenshtein(&norm, &d_id);
        if d_id.starts_with(&norm) || norm.starts_with(&d_id) {
            min_d = min_d.min(1);
        }
        for alias in desc.aliases {
            let a_norm = normalize_provider_token(alias);
            min_d = min_d.min(levenshtein(&norm, &a_norm));
        }
        let max_allowed = if norm.len() <= 4 { 1 } else { 2 };
        if min_d <= max_allowed && best.is_none_or(|(prev, _)| min_d < prev) {
            best = Some((min_d, desc.id));
        }
    }
    best.map(|(_, id)| id)
}
