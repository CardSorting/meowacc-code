// [LAYER: DOMAIN]
//! Pure domain models for Sovereign Self-Driving Auto-Pilot Mode (`G20`–`G25`):
//! CEO Parent Bot → PM Orchestrator → Dynamically Hired Specialists → Escalation-Only Human Gates
//! (`<= 3` structs per file, 0% I/O).

use crate::domain::types::arbiter_types::ArbiterTriangulationState;
use crate::domain::types::executive_registry_types::MissionExecutiveState;
use crate::domain::types::handoff_ledger_types::HandoffLedgerEntry;
use crate::domain::types::project_phase_types::ProjectPhasePlan;
use serde::{Deserialize, Serialize};

pub const DEFAULT_CEO_BOT_ID: &str = "ceo-parent";
pub const DEFAULT_PM_BOT_ID: &str = "project-manager";
pub const DEFAULT_ARBITER_BOT_ID: &str = "arbiter";
pub const DEFAULT_MAX_HIRED_BOTS_PER_MISSION: usize = 6;
pub const HARD_MAX_HIRED_BOTS_PER_MISSION: usize = 12;
pub const MAX_AUTOPILOT_DELEGATION_DEPTH: u32 = 4;
pub const MAX_AUTOPILOT_JOBS_PER_MISSION: usize = 32;
pub const MAX_AUTOPILOT_MISSIONS_HISTORY: usize = 32;
pub const MAX_AUTOPILOT_ESCALATIONS: usize = 64;
pub const MAX_MISSION_HANDOFF_LEDGER_ENTRIES: usize = 128;
pub const AUTOPILOT_FAILURE_ESCALATION_THRESHOLD: usize = 3;

/// Execution lifecycle state of a self-driving Auto-Pilot mission (`G20`, `G23`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AutopilotMissionStatus {
    #[default]
    Running,
    AwaitingUserGate,
    Paused,
    Completed,
    Aborted,
}

/// Reason category for why the Parent CEO bot escalated to the human user (`G23`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EscalationGateKind {
    #[default]
    AuthRequired,
    ApprovalGate,
    BudgetOrCapReached,
    ExternalDependency,
    AmbiguousRequirement,
    RepeatedFailure,
    MandateConflict,
    InterpretationReview,
}

impl EscalationGateKind {
    pub fn from_slug(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auth" | "auth_required" | "oauth" => Self::AuthRequired,
            "approval" | "approval_gate" | "permission" => Self::ApprovalGate,
            "budget" | "cap" | "budget_or_cap_reached" => Self::BudgetOrCapReached,
            "external" | "external_dependency" => Self::ExternalDependency,
            "mandate_conflict" | "conflict" | "directive_conflict" => Self::MandateConflict,
            "interpretation_review" | "plan_review" | "interpretation" => {
                Self::InterpretationReview
            }
            "ambiguous" | "ambiguous_requirement" | "followup" | "follow_up" => {
                Self::AmbiguousRequirement
            }
            "failure" | "repeated_failure" => Self::RepeatedFailure,
            _ => Self::AmbiguousRequirement,
        }
    }
}

/// Resolution state of a CEO-to-User escalation gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EscalationStatus {
    #[default]
    Open,
    Resolved,
    Dismissed,
}

/// Persistent record of a self-driving Auto-Pilot mission led by the Parent CEO Bot (`G20`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutopilotMission {
    pub id: String,
    pub objective: String,
    pub status: AutopilotMissionStatus,
    pub ceo_bot_id: String,
    pub pm_bot_id: String,
    #[serde(default = "default_arbiter_bot_id")]
    pub arbiter_bot_id: String,
    #[serde(default)]
    pub hired_bot_ids: Vec<String>,
    #[serde(default)]
    pub active_job_ids: Vec<String>,
    #[serde(default)]
    pub completed_job_ids: Vec<String>,
    #[serde(default)]
    pub failed_job_ids: Vec<String>,
    #[serde(default)]
    pub escalation_ids: Vec<String>,
    #[serde(default)]
    pub docs_brief_hash: String,
    #[serde(default = "default_max_hired")]
    pub max_hired_bots: usize,
    #[serde(default = "default_max_depth")]
    pub max_delegation_depth: u32,
    #[serde(default = "default_max_jobs")]
    pub max_total_jobs: usize,
    #[serde(default)]
    pub total_jobs_enqueued: usize,
    #[serde(default)]
    pub closeout_enqueued: bool,
    #[serde(default)]
    pub parked_jobs: Vec<serde_json::Value>,
    #[serde(default)]
    pub handoff_ledger: Vec<HandoffLedgerEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_plan: Option<ProjectPhasePlan>,
    #[serde(default)]
    pub arbiter_state: ArbiterTriangulationState,
    #[serde(default)]
    pub executive_state: MissionExecutiveState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executive_summary: Option<String>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

impl AutopilotMission {
    /// Appends a handoff ledger entry while enforcing the hard `MAX_MISSION_HANDOFF_LEDGER_ENTRIES`
    /// FIFO bound directly at the domain aggregate level (`MEOW96 Law IV`).
    pub fn push_handoff_entry_bounded(&mut self, entry: HandoffLedgerEntry) {
        self.handoff_ledger.push(entry);
        if self.handoff_ledger.len() > MAX_MISSION_HANDOFF_LEDGER_ENTRIES {
            let excess = self.handoff_ledger.len() - MAX_MISSION_HANDOFF_LEDGER_ENTRIES;
            self.handoff_ledger.drain(0..excess);
        }
    }
}

fn default_arbiter_bot_id() -> String {
    DEFAULT_ARBITER_BOT_ID.to_string()
}

fn default_max_hired() -> usize {
    DEFAULT_MAX_HIRED_BOTS_PER_MISSION
}

fn default_max_depth() -> u32 {
    MAX_AUTOPILOT_DELEGATION_DEPTH
}

fn default_max_jobs() -> usize {
    MAX_AUTOPILOT_JOBS_PER_MISSION
}

/// Structured CEO-to-User escalation gate blocking autonomous advancement (`G23`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutopilotEscalation {
    pub id: String,
    pub mission_id: String,
    pub raised_by_bot_id: String,
    pub gate_kind: EscalationGateKind,
    pub title: String,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_action: Option<String>,
    pub status: EscalationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_note: Option<String>,
    pub created_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at_ms: Option<u64>,
}

/// Serializable persistent snapshot of all Auto-Pilot missions and escalations (`G24`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AutopilotSnapshot {
    pub epoch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_mission_id: Option<String>,
    #[serde(default)]
    pub missions: Vec<AutopilotMission>,
    #[serde(default)]
    pub escalations: Vec<AutopilotEscalation>,
}
