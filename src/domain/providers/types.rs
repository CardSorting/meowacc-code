// [LAYER: DOMAIN]
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::provider_catalog_data::WireDialect;
use serde::{Deserialize, Serialize};

/// Canonical workflow tier matching MEOW/ACC's `RankingProviderTier` 1:1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProviderTier {
    #[default]
    Flagship,
    SubscriptionHub,
    FastRouter,
    LocalCustom,
}

impl ProviderTier {
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Flagship => "flagship",
            Self::SubscriptionHub => "subscription_hub",
            Self::FastRouter => "fast_router",
            Self::LocalCustom => "local_custom",
        }
    }

    #[inline]
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Flagship => "Direct Model Labs",
            Self::SubscriptionHub => "Subscription Engines",
            Self::FastRouter => "Fast & Multi-Model Hubs",
            Self::LocalCustom => "Local & Self-Hosted",
        }
    }
}

/// Authoritative catalog metadata for a single model under a factory provider (maps 1:1 to MEOW/ACC).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactoryModelDescriptor {
    pub id: String,
    pub display_name: String,
    pub role: String,
    pub summary: String,
    pub context_window_tokens: u32,
    pub billing_class: ProviderBillingClass,
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// Public descriptor for a provider registered in `ProviderFactory` (maps 1:1 to MEOW/ACC).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactoryProviderDescriptor {
    pub id: String,
    pub display_name: String,
    pub monogram: String,
    pub color_hex: String,
    pub tier: ProviderTier,
    pub wire_dialect: WireDialect,
    pub billing_class: ProviderBillingClass,
    pub is_local: bool,
    pub best_for: String,
    pub billing_hint: String,
    pub docs_url: String,
    pub aliases: Vec<String>,
    pub models: Vec<FactoryModelDescriptor>,
}

/// Canonical resolved provider + model mapping emitted into receipts, RPCs, and MEOW/ACC telemetry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedFactoryModel {
    pub provider_id: String,
    pub provider_display_name: String,
    pub provider_monogram: String,
    pub provider_color: String,
    pub provider_tier: ProviderTier,
    pub wire_dialect: WireDialect,
    pub billing_class: ProviderBillingClass,
    pub is_local: bool,
    pub model_id: String,
    pub model_display_name: String,
    pub model_role: String,
    pub model_summary: String,
    pub context_window_tokens: u32,
    pub is_catalog_model: bool,
}
