// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};
use serde_json::Value;
use crate::domain::types::model_catalog_defaults::EMBEDDED_MODEL_SEEDS;
use std::collections::BTreeMap;

/// Abstract contract for querying live or cached model pricing & context-window metadata.
pub trait IModelCatalog {
    fn lookup_entry(&self, provider: &str, model: &str) -> Option<&ModelCatalogEntry>;
    fn model_count(&self) -> usize;
}

/// Abstract contract for dynamic fast/strong model tier recommendation per provider.
pub trait IModelTierRecommender {
    fn recommend_fast_and_strong(&self, provider: &str) -> (String, String);
}

/// Normalized per-million-token pricing and capability entry for a single LLM.
pub use crate::domain::types::model_catalog_entry::ModelCatalogEntry;

/// Pure, zero-I/O model pricing and capability catalog (`DOMAIN`).
/// Seeded with November 2026 frontier models and hot-upgraded in memory from live
/// `https://openrouter.ai/api/v1/models` JSON payloads (`460+` models) via `INFRASTRUCTURE`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelPricingCatalog {
    pub schema: String,
    #[serde(rename = "fetchedAtMs")]
    pub fetched_at_ms: u64,
    pub source: String,
    pub entries: BTreeMap<String, ModelCatalogEntry>,
    #[serde(rename = "bareIndex")]
    pub bare_index: BTreeMap<String, String>,
}

impl Default for ModelPricingCatalog {
    fn default() -> Self {
        Self::embedded_baseline()
    }
}

impl IModelCatalog for ModelPricingCatalog {
    fn lookup_entry(&self, provider: &str, model: &str) -> Option<&ModelCatalogEntry> {
        self.lookup(provider, model)
    }

    fn model_count(&self) -> usize {
        self.entries.len()
    }
}

impl IModelTierRecommender for ModelPricingCatalog {
    fn recommend_fast_and_strong(&self, provider: &str) -> (String, String) {
        self.recommend_tiers(provider)
    }
}

impl ModelPricingCatalog {
    /// Embedded November 2026 frontier baseline used offline before the first live auto-refresh completes.
    pub fn embedded_baseline() -> Self {
        let mut catalog = Self {
            schema: "heav3ns.model_catalog/v1".to_string(),
            fetched_at_ms: 0,
            source: "embedded_2026_11".to_string(),
            entries: BTreeMap::new(),
            bare_index: BTreeMap::new(),
        };


        for &(id, display_name, ctx, inp, outp, cache, created) in EMBEDDED_MODEL_SEEDS {
            catalog.upsert_entry(ModelCatalogEntry {
                id: id.to_string(),
                display_name: display_name.to_string(),
                context_length: ctx,
                input_per_million: inp,
                output_per_million: outp,
                cached_per_million: cache,
                cache_write_per_million: None,
                created_unix: created,
            });
        }
        catalog
    }

    pub fn upsert_entry(&mut self, entry: ModelCatalogEntry) {
        let canonical = entry.id.trim().to_ascii_lowercase();
        if canonical.is_empty() || canonical.ends_with(":batch") || canonical.ends_with(":free") {
            return;
        }
        let bare = canonical
            .split_once('/')
            .map(|(_, slug)| slug.to_string())
            .unwrap_or_else(|| canonical.clone());

        let replace_bare = match self
            .bare_index
            .get(&bare)
            .and_then(|existing_id| self.entries.get(existing_id))
        {
            Some(existing) => entry.created_unix >= existing.created_unix,
            None => true,
        };
        if replace_bare {
            self.bare_index.insert(bare, canonical.clone());
        }
        self.entries.insert(canonical, entry);
    }

    /// Parses live `https://openrouter.ai/api/v1/models` JSON (`{"data": [...]}`), merging all valid
    /// metered models over `embedded_baseline()` so newly released frontier models are recognized automatically.
    pub fn parse_openrouter_models_json(
        raw_json: &str,
        fetched_at_ms: u64,
    ) -> Result<Self, String> {
        let parsed: Value = serde_json::from_str(raw_json)
            .map_err(|e| format!("Invalid model catalog JSON: {e}"))?;
        let data = parsed
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| "Model catalog JSON missing 'data' array".to_string())?;

        let mut catalog = Self::embedded_baseline();
        catalog.fetched_at_ms = fetched_at_ms;
        catalog.source = "live_openrouter_v1".to_string();

        let mut ingested = 0usize;
        for item in data {
            let Some(raw_id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let norm_id = raw_id.trim().to_ascii_lowercase();
            if norm_id.ends_with(":batch")
                || norm_id.ends_with(":free")
                || norm_id.starts_with("openrouter/auto")
            {
                continue;
            }
            let Some(pricing) = item.get("pricing").and_then(Value::as_object) else {
                continue;
            };
            let Some(prompt_per_tok) = parse_decimal_field(pricing.get("prompt")) else {
                continue;
            };
            let Some(comp_per_tok) = parse_decimal_field(pricing.get("completion")) else {
                continue;
            };
            if prompt_per_tok < 0.0
                || comp_per_tok < 0.0
                || (prompt_per_tok == 0.0 && comp_per_tok == 0.0)
            {
                continue;
            }
            let cache_per_tok = parse_decimal_field(
                pricing
                    .get("input_cache_read")
                    .or_else(|| pricing.get("inputCacheRead")),
            )
            .filter(|v| *v >= 0.0)
            .unwrap_or(prompt_per_tok);
            let cache_write_per_tok = parse_decimal_field(
                pricing
                    .get("input_cache_write")
                    .or_else(|| pricing.get("inputCacheWrite")),
            )
            .filter(|v| *v >= 0.0);

            let display_name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(raw_id)
                .to_string();
            let context_length = item
                .get("context_length")
                .and_then(Value::as_u64)
                .unwrap_or(128_000) as usize;
            let created_unix = item.get("created").and_then(Value::as_u64).unwrap_or(0);

            catalog.upsert_entry(ModelCatalogEntry {
                id: norm_id,
                display_name,
                context_length,
                input_per_million: prompt_per_tok * 1_000_000.0,
                output_per_million: comp_per_tok * 1_000_000.0,
                cached_per_million: cache_per_tok * 1_000_000.0,
                cache_write_per_million: cache_write_per_tok.map(|v| v * 1_000_000.0),
                created_unix,
            });
            ingested += 1;
        }

        if ingested == 0 {
            return Err("Model catalog JSON contained 0 valid priced models".to_string());
        }
        Ok(catalog)
    }

    pub fn canonical_vendor_prefix(provider: &str) -> &'static str {
        if let Some(desc) =
            crate::domain::types::provider_registry::lookup_provider_descriptor(provider)
        {
            if desc.catalog_vendor != "openrouter"
                && desc.catalog_vendor != "local"
                && desc.catalog_vendor != "custom"
            {
                return desc.catalog_vendor;
            }
        }
        let p = provider.trim().to_ascii_lowercase();
        if p.contains("anthropic") || p.contains("claude") {
            "anthropic"
        } else if p.contains("gemini") || p == "google" {
            "google"
        } else if p.contains("deepseek") {
            "deepseek"
        } else if p == "xai" || p == "x-ai" || p.contains("grok") {
            "x-ai"
        } else if p == "qwen" || p == "dashscope" {
            "qwen"
        } else if p == "moonshot" || p == "moonshotai" || p.contains("kimi") {
            "moonshotai"
        } else if p == "zai" || p == "z-ai" || p == "zhipu" {
            "z-ai"
        } else if p.contains("mistral") {
            "mistralai"
        } else if p.contains("groq") {
            "groq"
        } else if p.contains("cerebras") {
            "cerebras"
        } else if p.contains("minimax") {
            "minimax"
        } else if p.contains("nvidia") || p == "nim" {
            "nvidia"
        } else if p.contains("nous") {
            "nousresearch"
        } else if p.contains("xiaomi") || p.contains("mimo") {
            "xiaomi"
        } else if p.contains("cohere") {
            "cohere"
        } else if p.contains("perplexity") {
            "perplexity"
        } else {
            "openai"
        }
    }

    pub fn lookup(&self, provider: &str, model: &str) -> Option<&ModelCatalogEntry> {
        let norm_model = model
            .trim()
            .to_ascii_lowercase()
            .trim_end_matches(":latest")
            .to_string();
        if norm_model.is_empty() {
            return None;
        }
        let vendor = Self::canonical_vendor_prefix(provider);

        // 1. Direct canonical match (`vendor/slug`) or provider-prefixed match
        if let Some(hit) = self.entries.get(&norm_model) {
            return Some(hit);
        }
        let with_vendor = format!("{vendor}/{norm_model}");
        if let Some(hit) = self.entries.get(&with_vendor) {
            return Some(hit);
        }
        if let Some(canon) = self.bare_index.get(&norm_model) {
            if let Some(hit) = self.entries.get(canon) {
                return Some(hit);
            }
        }

        // 2. Strip trailing snapshot date (`-20261015`, `-20250514`, `-1017`, `-latest`, `-preview`)
        let stripped = strip_model_snapshot_suffix(&norm_model);
        if stripped != norm_model {
            if let Some(hit) = self.entries.get(&stripped) {
                return Some(hit);
            }
            let vendor_stripped = format!("{vendor}/{stripped}");
            if let Some(hit) = self.entries.get(&vendor_stripped) {
                return Some(hit);
            }
            if let Some(canon) = self.bare_index.get(&stripped) {
                if let Some(hit) = self.entries.get(canon) {
                    return Some(hit);
                }
            }
        }
        None
    }

    /// Dynamically selects the newest fast-tier and strong-tier models for `provider` from the catalog.
    pub fn recommend_tiers(&self, provider: &str) -> (String, String) {
        let p = provider.trim().to_ascii_lowercase();
        if p == "ollama" {
            return (
                "qwen2.5-coder:14b".to_string(),
                "qwen2.5-coder:14b".to_string(),
            );
        }
        let vendor_prefix = format!("{}/", Self::canonical_vendor_prefix(provider));
        let use_full_id = matches!(
            p.as_str(),
            "openrouter"
                | "orcarouter"
                | "codewhale"
                | "nvidia-nim"
                | "nvidia"
                | "together"
                | "fireworks"
                | "deepinfra"
                | "huggingface"
                | "modelscope"
                | "atlascloud"
                | "siliconflow"
                | "siliconflow-cn"
                | "baseten"
                | "novita"
                | "edenai"
                | "zenmux"
        );

        let mut newest_fast: Option<&ModelCatalogEntry> = None;
        let mut newest_strong: Option<&ModelCatalogEntry> = None;

        for entry in self.entries.values() {
            if !entry.id.starts_with(&vendor_prefix) || entry.context_length < 128_000 {
                continue;
            }
            let slug = entry
                .id
                .split_once('/')
                .map(|(_, s)| s)
                .unwrap_or(&entry.id);
            if slug.contains("image")
                || slug.contains("audio")
                || slug.contains("embed")
                || slug.contains("vision-exp")
            {
                continue;
            }
            if entry.input_per_million > 0.0 && entry.input_per_million <= 0.90 {
                if newest_fast.is_none_or(|cur| entry.created_unix > cur.created_unix) {
                    newest_fast = Some(entry);
                }
            } else if entry.input_per_million > 0.90 && entry.input_per_million <= 10.0
                && newest_strong.is_none_or(|cur| entry.created_unix > cur.created_unix) {
                    newest_strong = Some(entry);
                }
        }

        let format_id = |e: &ModelCatalogEntry| -> String {
            if use_full_id {
                e.id.clone()
            } else {
                e.id.split_once('/')
                    .map(|(_, s)| s.to_string())
                    .unwrap_or_else(|| e.id.clone())
            }
        };

        let (default_fast, default_strong) = match Self::canonical_vendor_prefix(provider) {
            "anthropic" => ("claude-haiku-5.5", "claude-sonnet-5.5"),
            "google" => ("gemini-3.8-flash", "gemini-4-carbon"),
            "deepseek" => ("deepseek-v4.1-flash", "deepseek-v4-pro"),
            "x-ai" => ("grok-build-0.1", "grok-4.7"),
            "qwen" => ("qwen3.8-flash", "qwen3.8-max-prime"),
            "moonshotai" => ("kimi-k2.7-code", "kimi-k3.1-pro"),
            "z-ai" => ("glm-5.3-flashx-legal", "glm-5.1"),
            "mistralai" => ("codestral-latest", "mistral-large-latest"),
            "groq" => ("llama-3.1-8b-instant", "llama-3.3-70b-versatile"),
            "cerebras" => ("llama-3.3-70b", "llama-3.3-70b"),
            "minimax" => ("MiniMax-M2.5", "MiniMax-M2.5"),
            "nvidia" => (
                "nvidia/llama-3.3-nemotron-super-49b-v1",
                "nvidia/llama-3.3-nemotron-super-49b-v1",
            ),
            "nousresearch" => ("Hermes-4-70B", "Hermes-4-405B"),
            "xiaomi" => ("mimo-v2-flash", "mimo-v2-flash"),
            "cohere" => ("command-a-03-2025", "command-a-03-2025"),
            "perplexity" => ("sonar-reasoning-pro", "sonar-reasoning-pro"),
            _ => ("gpt-6-luna", "gpt-6.3-astra"),
        };

        let fast = newest_fast
            .map(format_id)
            .unwrap_or_else(|| default_fast.to_string());
        let strong = newest_strong
            .map(format_id)
            .unwrap_or_else(|| default_strong.to_string());
        (fast, strong)
    }

    /// Returns the newest `limit` models for a provider family, sorted newest-first by `created_unix`.
    pub fn newest_models_for_provider(
        &self,
        provider: &str,
        limit: usize,
    ) -> Vec<&ModelCatalogEntry> {
        let p = provider.trim().to_ascii_lowercase();
        let mut matches: Vec<&ModelCatalogEntry> = if p == "openrouter" {
            self.entries.values().collect()
        } else {
            let prefix = format!("{}/", Self::canonical_vendor_prefix(provider));
            self.entries
                .values()
                .filter(|e| e.id.starts_with(&prefix))
                .collect()
        };
        matches.sort_by(|a, b| {
            b.created_unix
                .cmp(&a.created_unix)
                .then_with(|| a.id.cmp(&b.id))
        });
        matches.truncate(limit);
        matches
    }
}

fn parse_decimal_field(val: Option<&Value>) -> Option<f64> {
    match val? {
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
        Value::Number(n) => n.as_f64().filter(|v| v.is_finite()),
        _ => None,
    }
}

fn strip_model_snapshot_suffix(slug: &str) -> String {
    let mut s = slug
        .trim_end_matches("-latest")
        .trim_end_matches("-preview")
        .to_string();
    if let Some((base, tail)) = s.rsplit_once('-') {
        let all_digits = !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit());
        if all_digits && (tail.len() == 8 || tail.len() == 4) {
            s = base.to_string();
        }
    }
    s
}
