// [LAYER: UI]
use crate::core::engine::AgentEngine;
use crate::domain::providers::global_provider_factory;
use crate::domain::providers::IProviderFactory;
use crate::domain::types::provider_registry::canonicalize_provider_id;
use crate::domain::types::provider_registry::is_retired_provider;
use crate::domain::types::provider_registry::lookup_provider_descriptor;
use crate::domain::types::provider_registry::PROVIDER_DESCRIPTORS;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::text_tokens::mask_secret_preview;
use crate::ui::cli_presenter::Heav3nsUserConfig;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub fn sync_vault_keys_from_disk(provider_keys: &mut BTreeMap<String, String>) {
    if let Some(ucfg) = Heav3nsUserConfig::load() {
        for (k, v) in ucfg.effective_provider_keys() {
            provider_keys.entry(k).or_insert(v);
        }
    }
}

pub fn persist_model_selection_to_disk(provider: &str, model: &str, reasoning: &str) {
    let _g = USER_CONFIG_IO_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut ucfg = Heav3nsUserConfig::load().unwrap_or_default();
    ucfg.provider = Some(provider.to_string());
    ucfg.model = Some(model.to_string());
    ucfg.reasoning_effort = if reasoning == "default" {
        None
    } else {
        Some(reasoning.to_string())
    };
    ucfg.record_recent_selection(provider, model, reasoning);
    let _ = ucfg.save();
}

pub fn is_valid_ipc_model_id(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 200 {
        return false;
    }
    let rest = raw.strip_prefix('~').unwrap_or(raw);
    let mut chars = rest.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(c, '.' | '_' | ':' | '/' | '[' | ']' | '-' | '@' | '+')
    })
}

/// Handles ChatGPT multi-account mutations (`switch`, `rename`, `remove`, `signOut`, `clearLimit`, `setAuto`).
pub fn handle_account_mutation_rpc(method: &str, params: &Value) -> Result<Value, String> {
    let store = AgentEngine::default_account_store();
    let target = params.get("account").and_then(Value::as_str).unwrap_or("");
    match method {
        "switch" => store.switch_account(target),
        "rename" => {
            let label = params.get("label").and_then(Value::as_str).unwrap_or("");
            store.rename_account(target, label)
        }
        "remove" => store.remove_account(target),
        "signOut" => {
            let all = params.get("all").and_then(Value::as_bool).unwrap_or(true);
            store.sign_out(all)
        }
        "clearLimit" => store.clear_limit(target),
        "setAuto" => {
            let enabled = params
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            store.set_auto_switch(enabled)
        }
        _ => Ok(store.rpc_snapshot()),
    }
}

/// Handles xAI / Grok OAuth multi-account mutations (`switch`, `rename`, `remove`, `signOut`, `clearLimit`, `setAuto`, `importGrokCli`).
pub fn handle_xai_account_mutation_rpc(method: &str, params: &Value) -> Result<Value, String> {
    let store = AgentEngine::default_xai_account_store();
    let target = params.get("account").and_then(Value::as_str).unwrap_or("");
    match method {
        "switch" => store.switch_account(target),
        "rename" => {
            let label = params.get("label").and_then(Value::as_str).unwrap_or("");
            store.rename_account(target, label)
        }
        "remove" => store.remove_account(target),
        "signOut" => {
            let all = params.get("all").and_then(Value::as_bool).unwrap_or(true);
            store.sign_out(all)
        }
        "clearLimit" => store.clear_limit(target),
        "setAuto" => {
            let enabled = params
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            store.set_auto_switch(enabled)
        }
        _ => Ok(store.rpc_snapshot()),
    }
}

/// Handles `<provider>.{status,saveKey,clearKey}` and `provider.{status,saveKey,clearKey}` RPCs across all 43+ providers.
pub(crate) static USER_CONFIG_IO_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn handle_provider_credential_rpc(
    method: &str,
    params: &Value,
    provider_keys: &mut BTreeMap<String, String>,
    active_provider: &str,
    active_model: &str,
    engine: &AgentEngine,
) -> Value {
    let raw_prefix = method.split('.').next().unwrap_or("openrouter");
    let action = method.split('.').nth(1).unwrap_or("status");
    let target_raw = if raw_prefix == "provider" {
        params
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or(active_provider)
    } else {
        raw_prefix
    };
    let desc = lookup_provider_descriptor(target_raw);
    if desc.is_none()
        && (target_raw.is_empty()
            || target_raw.len() > 64
            || !target_raw
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
    {
        return json!({ "error": "Invalid provider identifier." });
    }
    let slot = desc
        .map(|d| d.secret_slot.to_string())
        .unwrap_or_else(|| canonicalize_provider_id(target_raw));
    if slot.is_empty() || slot.len() > 64 {
        return json!({ "error": "Invalid provider slot." });
    }
    let canon_id = desc
        .map(|d| d.id.to_string())
        .unwrap_or_else(|| slot.clone());

    let persist = params.get("persist").and_then(Value::as_bool) == Some(true);
    let active_slot = lookup_provider_descriptor(active_provider)
        .map(|d| d.secret_slot)
        .unwrap_or(active_provider);
    let eng_prov = engine.config_snapshot().provider;
    let eng_slot = lookup_provider_descriptor(&eng_prov)
        .map(|d| d.secret_slot)
        .unwrap_or(&eng_prov);
    let matches_ui_active =
        active_slot.eq_ignore_ascii_case(&slot) || active_provider.eq_ignore_ascii_case(&canon_id);
    let matches_engine_active =
        eng_slot.eq_ignore_ascii_case(&slot) || eng_prov.eq_ignore_ascii_case(&canon_id);
    let affects_active = matches_ui_active || matches_engine_active;
    let target_switch_provider = if matches_ui_active {
        active_provider
    } else {
        eng_prov.as_str()
    };

    let apply_clear = |keys: &mut BTreeMap<String, String>| {
        keys.remove(&slot);
        keys.remove(raw_prefix);
        keys.remove(&canon_id);
        keys.retain(|k, _| {
            lookup_provider_descriptor(k)
                .map(|d| !d.secret_slot.eq_ignore_ascii_case(&slot))
                .unwrap_or(true)
        });
        if persist {
            let _cfg_guard = USER_CONFIG_IO_LOCK
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(mut ucfg) = Heav3nsUserConfig::load() {
                ucfg.set_provider_key(&slot, String::new());
                let cfg_matches = ucfg.provider.as_deref().is_some_and(|p| {
                    lookup_provider_descriptor(p)
                        .map(|d| d.secret_slot.eq_ignore_ascii_case(&slot))
                        .unwrap_or_else(|| {
                            p.eq_ignore_ascii_case(&slot) || p.eq_ignore_ascii_case(&canon_id)
                        })
                });
                if cfg_matches {
                    ucfg.api_key = None;
                }
                let _ = ucfg.save();
            }
        }
        if affects_active {
            let endpoints = Heav3nsUserConfig::load()
                .map(|c| c.provider_endpoints)
                .unwrap_or_default();
            engine.switch_http_provider_with_vault(
                target_switch_provider,
                active_model,
                None,
                Some(String::new()),
                keys,
                &endpoints,
            );
        }
    };

    match action {
        "saveKey" => {
            if let Some(raw_k) = params
                .get("key")
                .or_else(|| params.get("apiKey"))
                .and_then(Value::as_str)
            {
                let clean = raw_k.trim().to_string();
                if clean.len() > 4096 {
                    return json!({ "error": "API key exceeds 4096-byte safety limit." });
                }
                if clean.is_empty() {
                    apply_clear(provider_keys);
                } else {
                    provider_keys.insert(slot.clone(), clean.clone());
                    if raw_prefix != "provider" {
                        provider_keys.insert(raw_prefix.to_string(), clean.clone());
                    }
                    if persist {
                        let _cfg_guard = USER_CONFIG_IO_LOCK
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        let mut ucfg = Heav3nsUserConfig::load().unwrap_or_default();
                        ucfg.set_provider_key(&slot, clean.clone());
                        let _ = ucfg.save();
                    }
                    if affects_active {
                        let endpoints = Heav3nsUserConfig::load()
                            .map(|c| c.provider_endpoints)
                            .unwrap_or_default();
                        engine.switch_http_provider_with_vault(
                            target_switch_provider,
                            active_model,
                            None,
                            Some(clean),
                            provider_keys,
                            &endpoints,
                        );
                    }
                }
            }
        }
        "clearKey" => apply_clear(provider_keys),
        _ => {}
    }

    let saved_val = provider_keys
        .get(&slot)
        .or_else(|| {
            if raw_prefix != "provider" {
                provider_keys.get(raw_prefix)
            } else {
                None
            }
        })
        .cloned();
    let env_val = desc.and_then(|d| {
        d.env_vars
            .iter()
            .find_map(|ev| std::env::var(ev).ok().filter(|v| !v.trim().is_empty()))
    });
    let effective = saved_val.clone().or(env_val);
    let has_oauth = (canon_id == "openai-codex"
        && AgentEngine::default_account_store().has_active_account())
        || (canon_id == "xai-auth"
            && AgentEngine::default_xai_account_store().has_active_account());
    json!({
        "provider": if raw_prefix == "provider" && !target_raw.is_empty() { target_raw } else { raw_prefix },
        "canonicalProvider": canon_id,
        "configured": effective.is_some() || has_oauth,
        "saved": saved_val.is_some() || has_oauth,
        "maskedKey": effective.as_deref().map(mask_secret_preview),
        "updatedAt": now_ms() as f64
    })
}

fn catalog_model_slugs(provider: &str, keep_vendor: bool, limit: usize) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    if let Some(d) = lookup_provider_descriptor(provider) {
        if is_valid_ipc_model_id(d.default_model) && seen.insert(d.default_model.to_string()) {
            out.push(d.default_model.to_string());
        }
    }
    for entry in AgentEngine::model_catalog_snapshot().newest_models_for_provider(provider, limit) {
        let slug = if keep_vendor {
            entry.id.clone()
        } else {
            entry
                .id
                .split_once('/')
                .map(|(_, s)| s.to_string())
                .unwrap_or_else(|| entry.id.clone())
        };
        if is_valid_ipc_model_id(&slug) && seen.insert(slug.clone()) {
            out.push(slug);
        }
    }
    out
}

pub fn reasoning_options_for_model(model: &str) -> Vec<&'static str> {
    let low = model.trim().to_ascii_lowercase();
    let bare = low.split_once('/').map(|(_, s)| s).unwrap_or(&low);
    if bare.starts_with("gpt-4")
        || bare.starts_with("gpt-3.5")
        || bare.starts_with("chatgpt-4o")
        || bare.starts_with("claude-3-5")
        || bare.starts_with("claude-3.5")
        || bare.starts_with("claude-3-haiku")
        || bare.starts_with("claude-3-sonnet")
        || bare.starts_with("claude-3-opus")
        || bare.starts_with("gemini-1.")
        || bare.starts_with("gemini-2.0")
        || bare.starts_with("apple-")
        || bare.starts_with("grok-4.3")
        || bare.contains("non-reasoning")
    {
        vec![]
    } else if bare.contains("astra")
        || bare.starts_with("gpt-5")
        || bare.starts_with("gpt-6")
        || bare.contains("terra")
        || bare.contains("sol")
        || bare.contains("luna")
        || bare.starts_with("codex")
        || bare.starts_with("o1")
        || bare.starts_with("o3")
        || bare.starts_with("o4")
        || bare.contains("2.5-pro")
        || bare.starts_with("gemini-3")
        || bare.starts_with("gemini-4")
        || bare == "deepseek-reasoner"
        || bare.starts_with("grok-4.6")
        || bare.starts_with("grok-4.7")
    {
        vec!["low", "medium", "high", "xhigh"]
    } else if bare.starts_with("grok-4.5") {
        vec!["low", "medium", "high"]
    } else {
        vec!["none", "low", "medium", "high", "xhigh"]
    }
}

pub fn normalize_ipc_reasoning_for_model(raw: &str, model: &str) -> &'static str {
    let norm = normalize_ipc_reasoning(raw);
    let opts = reasoning_options_for_model(model);
    if opts.is_empty() {
        "default"
    } else if norm == "none" && !opts.contains(&"none") {
        "low"
    } else {
        norm
    }
}

fn normalize_ipc_reasoning(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "default" => "default",
        "none" | "off" | "disabled" => "none",
        "low" | "minimal" => "low",
        "medium" | "med" => "medium",
        "high" => "high",
        "xhigh" | "max" => "xhigh",
        _ => "default",
    }
}

/// Builds the synchronized `models.list` catalog across all 64 active canonical providers (`WorkspaceModelCatalog` contract).
pub fn build_sovereign_model_catalog(
    provider: &str,
    model: &str,
    reasoning: &str,
    revision: i64,
    local_ollama: &[String],
) -> Value {
    build_sovereign_model_catalog_with_state(
        provider,
        model,
        reasoning,
        revision,
        local_ollama,
        &[],
        &BTreeMap::new(),
        false,
    )
}

pub fn build_sovereign_model_catalog_with_recent(
    provider: &str,
    model: &str,
    reasoning: &str,
    revision: i64,
    local_ollama: &[String],
    recent_entries: &[(String, String, String)],
) -> Value {
    build_sovereign_model_catalog_with_state(
        provider,
        model,
        reasoning,
        revision,
        local_ollama,
        recent_entries,
        &BTreeMap::new(),
        false,
    )
}

fn provider_category_slug(id: &str) -> &'static str {
    if matches!(id, "ollama" | "vllm" | "sglang" | "lmstudio" | "apple-playground") {
        "local"
    } else if matches!(
        id,
        "openai"
            | "openai-codex"
            | "anthropic"
            | "claude-subscription-directsdk-experimental"
            | "gemini"
            | "deepseek"
            | "deepseek-anthropic"
            | "xai"
            | "xai-auth"
            | "mistral"
            | "qwen"
            | "qwen-anthropic"
            | "moonshot"
            | "kimi-code"
            | "zai"
            | "zai-anthropic"
            | "minimax"
            | "minimax-anthropic"
            | "meta"
    ) {
        "frontier"
    } else {
        "gateway"
    }
}

#[allow(clippy::too_many_arguments)]
fn enrich_provider_entry(
    id: &str,
    label: &str,
    detail: &str,
    default_model: &str,
    models: Vec<String>,
    vault_keys: &BTreeMap<String, String>,
    has_codex_oauth: bool,
    has_xai_oauth: bool,
) -> Value {
    let desc = lookup_provider_descriptor(id);
    let requires_key = desc.map(|d| d.requires_api_key).unwrap_or(true);
    let slot = desc.map(|d| d.secret_slot).unwrap_or(id);
    let auth_kind = if !requires_key {
        "local"
    } else if matches!(
        id,
        "openai-codex" | "claude-subscription-directsdk-experimental" | "xai-auth"
    ) {
        "oauth"
    } else {
        "api_key"
    };
    let has_vault = vault_keys.get(slot).or_else(|| vault_keys.get(id)).is_some_and(|v| !v.trim().is_empty());
    let has_env = desc.is_some_and(|d| d.env_vars.iter().any(|ev| std::env::var(ev).ok().is_some_and(|v| !v.trim().is_empty())));
    let oauth_ready =
        (id == "openai-codex" && has_codex_oauth) || (id == "xai-auth" && has_xai_oauth);
    let saved = !requires_key || has_vault || oauth_ready;
    let configured = saved || has_env;
    let monogram = global_provider_factory().create(id).monogram();
    json!({
        "id": id,
        "label": label,
        "detail": detail,
        "defaultModel": default_model,
        "models": models,
        "category": provider_category_slug(id),
        "authKind": auth_kind,
        "configured": configured,
        "saved": saved,
        "portalUrl": desc.map(|d| d.credential_url).unwrap_or(""),
        "envVar": desc.and_then(|d| d.env_vars.first().copied()).unwrap_or(""),
        "monogram": monogram
    })
}

#[allow(clippy::too_many_arguments)]
pub fn build_sovereign_model_catalog_with_state(
    provider: &str,
    model: &str,
    reasoning: &str,
    revision: i64,
    local_ollama: &[String],
    recent_entries: &[(String, String, String)],
    vault_keys: &BTreeMap<String, String>,
    has_codex_oauth: bool,
) -> Value {
    build_sovereign_model_catalog_with_oauth_state(
        provider,
        model,
        reasoning,
        revision,
        local_ollama,
        recent_entries,
        vault_keys,
        has_codex_oauth,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_sovereign_model_catalog_with_oauth_state(
    provider: &str,
    model: &str,
    reasoning: &str,
    revision: i64,
    local_ollama: &[String],
    recent_entries: &[(String, String, String)],
    vault_keys: &BTreeMap<String, String>,
    has_codex_oauth: bool,
    has_xai_oauth: bool,
) -> Value {
    let active_prov = canonicalize_provider_id(provider);
    let safe_prov = if active_prov.is_empty()
        || active_prov == "scripted"
        || is_retired_provider(&active_prov)
        || lookup_provider_descriptor(&active_prov).is_none()
    {
        "openai-codex".to_string()
    } else {
        active_prov
    };
    let safe_reasoning = normalize_ipc_reasoning_for_model(reasoning, model);
    let ollama_models: Vec<String> = {
        let mut dedup = Vec::new();
        for m in local_ollama {
            let trimmed = m.trim();
            if is_valid_ipc_model_id(trimmed) && !dedup.iter().any(|x| x == trimmed) {
                dedup.push(trimmed.to_string());
            }
        }
        if dedup.is_empty() {
            vec![
                "qwen2.5-coder:14b".to_string(),
                "deepseek-r1:14b".to_string(),
                "llama3.2".to_string(),
            ]
        } else {
            dedup
        }
    };

    let curated: &[(&str, &str, &str, bool)] = &[
        ("openai-codex", "OpenAI Codex", "OpenAI Responses (/v1/responses) reasoning & tool execution", false),
        ("openai", "OpenAI API", "Direct OpenAI Chat Completions frontier models", false),
        ("claude-subscription-directsdk-experimental", "Claude Code", "Anthropic Claude subscription & OAuth direct SDK", false),
        ("anthropic", "Anthropic Claude", "Native Anthropic Messages (/v1/messages) with KV-pinning", false),
        ("gemini", "Google Gemini", "Native Gemini v1beta high-context multimodal synthesis", false),
        ("deepseek", "DeepSeek", "DeepSeek V4 Pro / V4.1 Flash / Reasoner", false),
        ("xai-auth", "xAI Grok (OAuth)", "SuperGrok / Grok CLI OAuth Responses (/v1/responses)", false),
        ("xai", "xAI Grok", "Grok 4.7 & Grok Build fast engineering models", false),
        ("groq", "Groq", "Ultra-low-latency LPU inference gateway", false),
        ("mistral", "Mistral AI", "Mistral Large & Codestral code specialists", false),
        ("qwen", "Alibaba Qwen", "DashScope Qwen 3.8 Max Prime & Coder", false),
        ("moonshot", "Moonshot Kimi", "Kimi K3.1 Pro & K2.7 Code 1M-context models", false),
        ("zai", "Z.ai GLM", "GLM 5.3 FlashX & GLM 5.1 reasoning suite", false),
        ("nvidia-nim", "NVIDIA NIM", "NVIDIA Nemotron & enterprise NIM endpoints", true),
        ("openrouter", "OpenRouter", "Live auto-refreshed 460+ multi-vendor gateway", true),
        ("orcarouter", "OrcaRouter", "Unified multi-vendor reasoning & coding router", true),
        ("codewhale", "Codewhale", "Model-aware multi-dialect cloud gateway", true),
        ("nous", "Nous Research", "Hermes 4 70B & 405B open-weights frontier", false),
        ("opencode", "OpenCode Zen", "OpenCode Zen model-aware coding router", false),
        ("opencode-go", "OpenCode Go", "OpenCode Go multi-dialect subscription roster", false),
        ("ollama", "Local Ollama (Zero-Key)", "100% local private inference on localhost:11434", false),
        ("apple-playground", "On this Mac (Playground)", "Local Apple Foundation Models on-device loopback", false),
    ];

    let mut seen_ids = BTreeSet::new();
    let mut providers_json = Vec::with_capacity(PROVIDER_DESCRIPTORS.len());
    for &(id, label, detail, keep_vendor) in curated {
        seen_ids.insert(id.to_string());
        let models = match id {
            "ollama" => ollama_models.clone(),
            "apple-playground" => vec![
                "apple-foundation-local".to_string(),
                "apple-foundation-model".to_string(),
                "apple-playground-coding".to_string(),
            ],
            _ => catalog_model_slugs(id, keep_vendor, 6),
        };
        let default_model = lookup_provider_descriptor(id)
            .map(|d| d.default_model)
            .filter(|m| is_valid_ipc_model_id(m))
            .map(String::from)
            .unwrap_or_else(|| models.first().cloned().unwrap_or_default());
        providers_json.push(enrich_provider_entry(
            id,
            label,
            detail,
            &default_model,
            models,
            vault_keys,
            has_codex_oauth,
            has_xai_oauth,
        ));
    }

    for d in PROVIDER_DESCRIPTORS {
        if d.retired {
            continue;
        }
        if seen_ids.insert(d.id.to_string()) {
            let keep_vendor = matches!(
                d.id,
                "together"
                    | "fireworks"
                    | "deepinfra"
                    | "huggingface"
                    | "modelscope"
                    | "atlascloud"
                    | "siliconflow"
                    | "siliconflow-CN"
                    | "baseten"
                    | "novita"
                    | "edenai"
                    | "zenmux"
            );
            providers_json.push(enrich_provider_entry(
                d.id,
                d.display_name,
                &format!("{} ({})", d.display_name, d.wire_dialect.as_str()),
                d.default_model,
                catalog_model_slugs(d.id, keep_vendor, 6),
                vault_keys,
                has_codex_oauth,
                has_xai_oauth,
            ));
        }
    }

    let mut recent_json = Vec::new();
    let mut seen_recent = BTreeSet::new();
    for (rp, rm, rr) in recent_entries {
        let canon_rp = canonicalize_provider_id(rp);
        if seen_ids.contains(&canon_rp)
            && is_valid_ipc_model_id(rm)
            && seen_recent.insert((canon_rp.clone(), rm.clone()))
        {
            recent_json.push(json!({
                "provider": canon_rp,
                "model": rm,
                "reasoningEffort": normalize_ipc_reasoning_for_model(rr, rm),
            }));
            if recent_json.len() >= 8 {
                break;
            }
        }
    }

    json!({
        "provider": safe_prov,
        "model": model,
        "revision": revision,
        "reasoningEffort": safe_reasoning,
        "reasoningOptions": reasoning_options_for_model(model),
        "busy": false,
        "blocked": null,
        "providers": providers_json,
        "recent": recent_json
    })
}

/// Builds `models.discover` payload with deduplicated, validated model IDs for any canonical provider.
pub fn build_sovereign_model_discovery(provider: &str, live_probed: &[String]) -> Value {
    let valid_provider = lookup_provider_descriptor(provider)
        .filter(|d| !d.retired)
        .map(|d| d.id)
        .unwrap_or("openai-codex");
    let cat = AgentEngine::model_catalog_snapshot();
    let models: Vec<Value> = match valid_provider {
        "ollama" => {
            let mut seen = BTreeSet::new();
            let live: Vec<Value> = live_probed
                .iter()
                .map(|m| m.trim())
                .filter(|m| is_valid_ipc_model_id(m) && seen.insert((*m).to_string()))
                .map(|m| json!({ "id": m, "label": m, "detail": "Live local Ollama tag (/api/tags)" }))
                .collect();
            if live.is_empty() {
                vec![
                    json!({ "id": "qwen2.5-coder:14b", "label": "Qwen 2.5 Coder 14B", "detail": "Local code specialist" }),
                    json!({ "id": "llama3.2", "label": "Llama 3.2 (Local)", "detail": "Zero-key local Ollama inference" }),
                ]
            } else {
                live
            }
        }
        "apple-playground" => vec![
            json!({ "id": "apple-foundation-local", "label": "Apple Foundation Local", "detail": "On-device Apple Intelligence loopback" }),
            json!({ "id": "apple-foundation-model", "label": "Apple On-Device Model", "detail": "Local macOS Foundation Models adapter" }),
        ],
        _ => {
            let keep_vendor = matches!(
                valid_provider,
                "openrouter"
                    | "orcarouter"
                    | "codewhale"
                    | "nvidia-nim"
                    | "together"
                    | "fireworks"
                    | "deepinfra"
                    | "huggingface"
                    | "modelscope"
                    | "atlascloud"
                    | "siliconflow"
                    | "siliconflow-CN"
                    | "baseten"
                    | "novita"
                    | "edenai"
                    | "zenmux"
            );
            let mut seen = BTreeSet::new();
            let mut list = Vec::new();
            for m in live_probed {
                let id = m.trim();
                if is_valid_ipc_model_id(id) && seen.insert(id.to_string()) {
                    if let Some(e) = cat.lookup(valid_provider, id) {
                        list.push(json!({
                            "id": id,
                            "label": e.display_name,
                            "detail": format!("{}k ctx · ${:.2}/${:.2} per MTok · Live", e.context_length / 1000, e.input_per_million, e.output_per_million)
                        }));
                    } else {
                        list.push(json!({ "id": id, "label": id, "detail": "Live gateway /v1/models discovery" }));
                    }
                }
            }
            for e in cat.newest_models_for_provider(valid_provider, 12) {
                let id = if keep_vendor {
                    e.id.clone()
                } else {
                    e.id.split_once('/')
                        .map(|(_, s)| s.to_string())
                        .unwrap_or_else(|| e.id.clone())
                };
                if is_valid_ipc_model_id(&id) && seen.insert(id.clone()) {
                    list.push(json!({
                        "id": id,
                        "label": e.display_name,
                        "detail": format!("{}k ctx · ${:.2}/${:.2} per MTok", e.context_length / 1000, e.input_per_million, e.output_per_million)
                    }));
                }
            }
            if list.is_empty() {
                if let Some(d) = lookup_provider_descriptor(valid_provider) {
                    if is_valid_ipc_model_id(d.default_model) {
                        list.push(json!({
                            "id": d.default_model,
                            "label": d.default_model,
                            "detail": format!("{} default route ({})", d.display_name, d.wire_dialect.as_str())
                        }));
                    }
                }
            }
            list
        }
    };
    let factory = global_provider_factory();
    let factory_meta = factory.resolve_model(valid_provider, "");
    json!({
        "provider": valid_provider,
        "canonicalProvider": factory_meta.provider_id,
        "providerDisplayName": factory_meta.provider_display_name,
        "providerMonogram": factory_meta.provider_monogram,
        "providerColor": factory_meta.provider_color,
        "providerTier": factory_meta.provider_tier.as_str(),
        "state": "ready",
        "source": format!("HEAV3NS-MICRO Catalog ({})", cat.source),
        "message": "Available reasoning and code orchestration models verified.",
        "checkedAt": now_ms() as f64,
        "limited": false,
        "models": models
    })
}
