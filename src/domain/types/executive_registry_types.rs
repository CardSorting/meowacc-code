// [LAYER: DOMAIN]
//! Pure domain models for the tamper-evident Executive Directive Registry & per-mission
//! executive governance state (`<= 3` structs per file, 0% I/O).

use crate::domain::types::executive_ledger_types::ExecutiveAssessment;
use crate::domain::types::executive_mandate_types::{
    ExecutiveDeliberation, ExecutiveDisposition, ExecutiveMandate, OperationalPlan,
    OperationalPlanStatus,
};
use crate::domain::types::executive_types::{Commission, DirectiveWeight, ExecutiveOrder};
use serde::{Deserialize, Serialize};

pub const GENESIS_CHAIN_HASH: &str = "GEN3_EXECUTIVE_LEDGER_GENESIS_V1";
pub const MAX_DIRECTIVE_HISTORY: usize = 128;
pub const MAX_DIRECTIVE_EVENTS: usize = 512;

/// Immutable hash-chained audit record of every executive governance mutation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveLedgerEvent {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub actor_bot_id: String,
    pub action: String,
    pub entity_id: String,
    pub version: u32,
    pub content_digest: String,
    pub prev_chain_hash: String,
    pub chain_hash: String,
}

/// Per-mission executive governance binding persisted inside `AutopilotMission`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MissionExecutiveState {
    #[serde(default)]
    pub enforcement_active: bool,
    #[serde(default)]
    pub recommended_weight: DirectiveWeight,
    #[serde(default)]
    pub weight_reasons: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_inspected_registry_epoch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_deliberation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_order_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_order_version: Option<u32>,
    #[serde(default)]
    pub active_commission_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_mandate_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_mandate_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_operational_plan_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pm_plan_status: Option<OperationalPlanStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_assessment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_disposition: Option<ExecutiveDisposition>,
    #[serde(default)]
    pub mandate_stale: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmandated_closeout_warning: Option<String>,
}

/// Persistent snapshot of all Executive Orders, Commissions, Deliberations, Mandates,
/// Operational Plans, Assessments, and the hash-chained audit ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutiveDirectiveSnapshot {
    pub epoch: u64,
    pub next_seq: u64,
    pub ledger_chain_hash: String,
    #[serde(default)]
    pub orders: Vec<ExecutiveOrder>,
    #[serde(default)]
    pub commissions: Vec<Commission>,
    #[serde(default)]
    pub deliberations: Vec<ExecutiveDeliberation>,
    #[serde(default)]
    pub mandates: Vec<ExecutiveMandate>,
    #[serde(default)]
    pub operational_plans: Vec<OperationalPlan>,
    #[serde(default)]
    pub assessments: Vec<ExecutiveAssessment>,
    #[serde(default)]
    pub events: Vec<DirectiveLedgerEvent>,
}

impl Default for ExecutiveDirectiveSnapshot {
    fn default() -> Self {
        Self {
            epoch: 0,
            next_seq: 1,
            ledger_chain_hash: GENESIS_CHAIN_HASH.to_string(),
            orders: Vec::new(),
            commissions: Vec::new(),
            deliberations: Vec::new(),
            mandates: Vec::new(),
            operational_plans: Vec::new(),
            assessments: Vec::new(),
            events: Vec::new(),
        }
    }
}
