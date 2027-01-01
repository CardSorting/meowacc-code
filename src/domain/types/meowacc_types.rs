// [LAYER: DOMAIN]
//! Pure MEOW/ACC authentication, team/plan binding, canonical tier/role permissions,
//! legal/telemetry consent, and RPC-safe summary contracts (0% I/O).

use serde::{Deserialize, Serialize};

use crate::domain::types::posture_types::ExecutionPosture;

pub const DEFAULT_MEOWACC_ENDPOINT: &str = "https://meowacc.com";
pub const TERMS_VERSION: &str = "2026.12";
pub const PRIVACY_VERSION: &str = "2026.12";
pub const TELEMETRY_POLICY_VERSION: &str = "2026.12";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LegalConsentSnapshot {
    pub terms_version: String,
    pub privacy_version: String,
    pub telemetry_policy_version: String,
    pub accepted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeowAccWorkspaceOption {
    pub org_id: String,
    pub name: String,
    pub tier: String,
    pub cost_center_code: String,
    pub seat_limit: usize,
    pub active: bool,
}

/// Canonical native desktop & runtime capability contract synced from MEOW/ACC (`AccountTier::native_permissions`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NativeClientPermissions {
    pub tier: String,
    pub tier_label: String,
    pub seat_limit: usize,
    pub max_concurrent_workspaces: usize,
    pub allowed_postures: Vec<String>,
    pub agent_swarm_enabled: bool,
    pub specialist_teams_enabled: bool,
    pub critical_review_enabled: bool,
    pub swarm_radar_enabled: bool,
    #[serde(default)]
    pub studio_projects_enabled: bool,
    #[serde(default)]
    pub studio_bots_enabled: bool,
    #[serde(default)]
    pub overlay_enabled: bool,
    #[serde(default = "default_true")]
    pub pro_desk_rankings: bool,
    #[serde(default)]
    pub can_manage_seats: bool,
    #[serde(default)]
    pub can_manage_budgets: bool,
    #[serde(default)]
    pub can_view_statements: bool,
    #[serde(default)]
    pub can_rotate_desk_key: bool,
    #[serde(default)]
    pub org_guardrails_enforced: bool,
}

impl NativeClientPermissions {
    /// Deterministic capability matrix matching MEOW/ACC open access (`SeatRole`-aware).
    /// Subscription tier paywalls have been released: every non-Finance user gets full native
    /// capabilities across all 5 postures, 32 concurrent workspaces, Swarm, Projects, Bots, and Overlay.
    /// FinOps spend thresholds (`_cap_breached`) are strictly advisory observability.
    pub fn derive(tier: &str, role: &str, _cap_breached: bool) -> Self {
        let tier_norm = normalize_tier_slug(tier);
        let r = role.trim().to_ascii_lowercase();
        let is_finance = r == "finance";
        let allowed_postures: Vec<String> = if is_finance {
            vec!["plan".to_string(), "ask".to_string()]
        } else {
            vec![
                "plan".to_string(),
                "ask".to_string(),
                "accept_edits".to_string(),
                "auto_review".to_string(),
                "full_access".to_string(),
            ]
        };
        Self {
            tier: tier_norm.to_string(),
            tier_label: "Open Access".to_string(),
            seat_limit: 250,
            max_concurrent_workspaces: 32,
            allowed_postures,
            agent_swarm_enabled: !is_finance,
            specialist_teams_enabled: !is_finance,
            critical_review_enabled: !is_finance,
            swarm_radar_enabled: !is_finance,
            studio_projects_enabled: !is_finance,
            studio_bots_enabled: !is_finance,
            overlay_enabled: !is_finance,
            pro_desk_rankings: true,
            can_manage_seats: r == "owner" || r == "lead",
            can_manage_budgets: r == "owner" || r == "finance",
            can_view_statements: r == "owner" || r == "finance" || r == "lead",
            can_rotate_desk_key: r == "owner",
            // FinOps guardrails are strictly advisory observability, never operational blockers.
            org_guardrails_enforced: false,
        }
    }

    pub fn allows_posture(&self, posture: ExecutionPosture) -> bool {
        let target = posture.slug();
        self.allowed_postures
            .iter()
            .any(|p| p.trim().to_ascii_lowercase().replace('-', "_") == target)
    }

    pub fn clamp_posture(&self, requested: ExecutionPosture) -> ExecutionPosture {
        if self.allows_posture(requested) {
            return requested;
        }
        for fallback in [
            ExecutionPosture::AutoReview,
            ExecutionPosture::AcceptEdits,
            ExecutionPosture::Ask,
            ExecutionPosture::Plan,
        ] {
            if self.allows_posture(fallback) {
                return fallback;
            }
        }
        ExecutionPosture::Ask
    }

    pub fn next_allowed_posture(&self, current: ExecutionPosture) -> ExecutionPosture {
        let order = [
            ExecutionPosture::Ask,
            ExecutionPosture::AcceptEdits,
            ExecutionPosture::Plan,
            ExecutionPosture::AutoReview,
            ExecutionPosture::FullAccess,
        ];
        let allowed: Vec<ExecutionPosture> = order
            .into_iter()
            .filter(|p| self.allows_posture(*p))
            .collect();
        if allowed.is_empty() {
            return ExecutionPosture::Ask;
        }
        if let Some(idx) = allowed.iter().position(|p| *p == current) {
            allowed[(idx + 1) % allowed.len()]
        } else {
            allowed[0]
        }
    }
}

/// Persisted on disk at `~/.heav3ns/meowacc_auth.json` (`0o600`). Never serialized over RPC.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MeowAccBinding {
    pub endpoint_url: String,
    pub bearer_token: String,
    #[serde(default)]
    pub token_id: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub org_id: String,
    #[serde(default)]
    pub org_name: String,
    #[serde(default)]
    pub plan_tier: String,
    #[serde(default)]
    pub subscription_status: String,
    #[serde(default)]
    pub billing_interval: String,
    #[serde(default = "default_true")]
    pub tier_subscribed: bool,
    #[serde(default)]
    pub native_desktop_entitled: bool,
    #[serde(default)]
    pub upgrade_url: String,
    #[serde(default)]
    pub cost_center_code: String,
    #[serde(default)]
    pub seat_id: String,
    #[serde(default)]
    pub seat_handle: String,
    #[serde(default)]
    pub seat_role: String,
    #[serde(default)]
    pub seat_status: String,
    #[serde(default)]
    pub client_install_hash: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub monthly_budget_cap_usd: Option<f64>,
    #[serde(default)]
    pub current_month_spend_usd: f64,
    #[serde(default)]
    pub cap_breached: bool,
    #[serde(default = "default_telemetry_opt_in")]
    pub telemetry_opt_in: bool,
    #[serde(default)]
    pub legal_consent: Option<LegalConsentSnapshot>,
    #[serde(default)]
    pub native_permissions: Option<NativeClientPermissions>,
    #[serde(default)]
    pub workspaces: Vec<MeowAccWorkspaceOption>,
    #[serde(default)]
    pub updated_at_ms: u64,
}

fn default_telemetry_opt_in() -> bool {
    true
}

fn default_true() -> bool {
    true
}

pub fn normalize_tier_slug(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "enterprise" => "enterprise",
        "studio" | "small_studio" | "team" => "studio",
        "native" | "pro" | "cockpit" | "mac" => "native",
        _ => "solo",
    }
}

pub fn is_subscription_paid_entitled(_status: &str) -> bool {
    true
}

pub fn default_upgrade_url(_endpoint: &str, _tier: &str) -> String {
    String::new()
}

impl MeowAccBinding {
    pub fn has_valid_consent(&self) -> bool {
        self.legal_consent.is_some() && self.telemetry_opt_in
    }

    pub fn effective_tier(&self) -> &'static str {
        normalize_tier_slug(&self.plan_tier)
    }

    pub fn effective_permissions(&self) -> NativeClientPermissions {
        NativeClientPermissions::derive(self.effective_tier(), &self.seat_role, self.cap_breached)
    }

    /// Projects an IPC/UI-safe summary with zero secrets (`bearer_token` stripped).
    pub fn to_summary(&self) -> MeowAccSummary {
        let eff_tier = self.effective_tier();
        let authenticated = !self.bearer_token.trim().is_empty();
        MeowAccSummary {
            authenticated,
            legal_accepted: self.has_valid_consent(),
            endpoint_url: self.endpoint_url.clone(),
            account_id: Some(self.account_id.clone()),
            display_name: Some(self.display_name.clone()),
            org_id: Some(self.org_id.clone()),
            org_name: Some(self.org_name.clone()),
            plan_tier: Some(eff_tier.to_string()),
            subscription_status: Some("free".to_string()),
            billing_interval: Some("free".to_string()),
            tier_subscribed: authenticated,
            native_desktop_entitled: authenticated,
            upgrade_url: None,
            cost_center_code: Some(self.cost_center_code.clone()),
            seat_id: Some(self.seat_id.clone()),
            seat_handle: Some(self.seat_handle.clone()),
            seat_role: Some(self.seat_role.clone()),
            seat_status: Some(self.seat_status.clone()),
            monthly_budget_cap_usd: self.monthly_budget_cap_usd,
            current_month_spend_usd: self.current_month_spend_usd,
            cap_breached: self.cap_breached,
            telemetry_opt_in: self.telemetry_opt_in,
            legal_consent: self.legal_consent.clone(),
            native_permissions: Some(self.effective_permissions()),
            workspaces: self.workspaces.clone(),
        }
    }
}

/// RPC-safe projection returned to `HEAV3NS-CODE` native Swift app (zero bearer tokens or raw emails).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MeowAccSummary {
    pub authenticated: bool,
    pub legal_accepted: bool,
    pub endpoint_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billing_interval: Option<String>,
    #[serde(default = "default_true")]
    pub tier_subscribed: bool,
    #[serde(default)]
    pub native_desktop_entitled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upgrade_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_center_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seat_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seat_handle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seat_role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seat_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monthly_budget_cap_usd: Option<f64>,
    pub current_month_spend_usd: f64,
    pub cap_breached: bool,
    pub telemetry_opt_in: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legal_consent: Option<LegalConsentSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_permissions: Option<NativeClientPermissions>,
    pub workspaces: Vec<MeowAccWorkspaceOption>,
}

impl MeowAccSummary {
    pub fn signed_out(endpoint_url: impl Into<String>) -> Self {
        let ep = endpoint_url.into();
        Self {
            authenticated: false,
            legal_accepted: false,
            endpoint_url: ep,
            account_id: None,
            display_name: None,
            org_id: None,
            org_name: None,
            plan_tier: None,
            subscription_status: None,
            billing_interval: None,
            tier_subscribed: false,
            native_desktop_entitled: false,
            upgrade_url: None,
            cost_center_code: None,
            seat_id: None,
            seat_handle: None,
            seat_role: None,
            seat_status: None,
            monthly_budget_cap_usd: None,
            current_month_spend_usd: 0.0,
            cap_breached: false,
            telemetry_opt_in: false,
            legal_consent: None,
            native_permissions: None,
            workspaces: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_access_role_matrix_matches_meowacc() {
        for tier in ["solo", "native", "studio", "enterprise"] {
            let perms = NativeClientPermissions::derive(tier, "owner", false);
            assert_eq!(perms.tier_label, "Open Access");
            assert_eq!(perms.seat_limit, 250);
            assert_eq!(perms.max_concurrent_workspaces, 32);
            assert!(perms.agent_swarm_enabled);
            assert!(perms.specialist_teams_enabled);
            assert!(perms.critical_review_enabled);
            assert!(perms.swarm_radar_enabled);
            assert!(perms.studio_projects_enabled);
            assert!(perms.studio_bots_enabled);
            assert!(perms.overlay_enabled);
            assert!(perms.allows_posture(ExecutionPosture::AcceptEdits));
            assert!(perms.allows_posture(ExecutionPosture::AutoReview));
            assert!(perms.allows_posture(ExecutionPosture::FullAccess));
            assert_eq!(
                perms.clamp_posture(ExecutionPosture::FullAccess),
                ExecutionPosture::FullAccess
            );
            assert!(perms.can_rotate_desk_key);
        }

        // Advisory FinOps spend alert (`cap_breached = true`) must NEVER strip execution postures.
        let alerted = NativeClientPermissions::derive("solo", "owner", true);
        assert!(alerted.allows_posture(ExecutionPosture::FullAccess));
        assert_eq!(
            alerted.clamp_posture(ExecutionPosture::FullAccess),
            ExecutionPosture::FullAccess
        );
        assert!(!alerted.org_guardrails_enforced);

        let finance = NativeClientPermissions::derive("enterprise", "finance", false);
        assert!(!finance.agent_swarm_enabled);
        assert!(!finance.swarm_radar_enabled);
        assert!(!finance.allows_posture(ExecutionPosture::AcceptEdits));
        assert!(finance.allows_posture(ExecutionPosture::Plan));
        assert!(finance.allows_posture(ExecutionPosture::Ask));
        assert!(finance.can_manage_budgets);
        assert!(finance.can_view_statements);
        assert_eq!(
            finance.clamp_posture(ExecutionPosture::FullAccess),
            ExecutionPosture::Ask
        );
    }
}
