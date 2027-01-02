// [LAYER: DOMAIN]
//! EO-001 Phase Three — Unified Delegation Governance Conformance Policy (0% I/O, 3 structs).
//!
//! Ensures equivalent autonomous delegation operations receive identical defensive policy
//! checks regardless of entry interface (MCP, JSON-RPC, PM handoff, executive mandate,
//! looping verification, scheduled routine, or interactive chat), while preserving legitimate
//! specialist collaboration and defaulting strictly to `ShieldOperatingMode::ObservationOnly`.

use crate::domain::core_enums::ShieldOperatingMode;
use crate::domain::runtime_invite_gate::{
    InviteContextScope, InvitePosture, MAX_SAFE_INVITE_DELEGATION_DEPTH,
};
use crate::plumbing::hashing::detect_trojan_unicode_positions;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DelegationInterface {
    McpDelegate,
    McpEnqueueJob,
    RpcBotsEnqueue,
    PmHandoff,
    ExecutiveMandate,
    LoopingVerification,
    ScheduledRoutine,
    InteractiveChat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DelegationPolicyVerdict {
    Allow,
    RequireHumanReview,
    Reject,
}

/// Struct 1: Unified delegation conformance request spanning all 8 EO-001 Phase Three controls.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelegationPolicyRequest {
    pub interface: DelegationInterface,
    pub operating_mode: ShieldOperatingMode,
    pub initiator_id: String,
    pub target_bot_id: String,
    pub authorized_owner_id: String,
    pub scope: InviteContextScope,
    pub posture: InvitePosture,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission_id: Option<String>,
    pub enforce_strict_write_scope: bool,
    #[serde(default)]
    pub owned_files: Vec<String>,
    pub delegation_depth: u32,
    pub max_runtime_ms: u64,
    pub max_tokens: u64,
    pub cancellation_propagated: bool,
    pub settlement_required: bool,
    pub allow_gui_control: bool,
    pub human_approved: bool,
    pub prompt: String,
}

/// Struct 2: Single conformance defect identified by the unified delegation policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelegationPolicyViolation {
    pub control: String,
    pub code: String,
    pub severity: String,
    pub reason: String,
}

/// Struct 3: Policy decision explicitly separating recommended verdict from actual enforcement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelegationPolicyDecision {
    pub interface: DelegationInterface,
    pub operating_mode: ShieldOperatingMode,
    pub recommended_verdict: DelegationPolicyVerdict,
    pub effective_verdict: DelegationPolicyVerdict,
    pub enforcement_applied: bool,
    pub violations: Vec<DelegationPolicyViolation>,
}

/// Evaluates any delegation request against the single EO-001 Article 3 conformance policy.
/// In `ObservationOnly` / `Advisory` mode, `effective_verdict` remains `Allow` (`enforcement_applied = false`)
/// so legitimate orchestration is never interrupted prior to executive validation.
pub fn evaluate_delegation_policy(req: &DelegationPolicyRequest) -> DelegationPolicyDecision {
    let mut violations = Vec::new();

    // 1. Authorized task ownership & non-self delegation.
    if req.target_bot_id.trim().is_empty()
        || req.authorized_owner_id.trim().is_empty()
        || req
            .initiator_id
            .trim()
            .eq_ignore_ascii_case(req.target_bot_id.trim())
    {
        violations.push(DelegationPolicyViolation {
            control: "authorized_task_ownership".to_string(),
            code: "DELEGATION_OWNERSHIP_INVALID".to_string(),
            severity: "critical".to_string(),
            reason: "Delegation requires non-empty owner/target and forbids self-delegation."
                .to_string(),
        });
    }

    // 2. Trojan Unicode / invisible steering hygiene.
    if !detect_trojan_unicode_positions(&req.prompt).is_empty() {
        violations.push(DelegationPolicyViolation {
            control: "input_hygiene".to_string(),
            code: "DELEGATION_TROJAN_UNICODE".to_string(),
            severity: "critical".to_string(),
            reason: "Delegation prompt contains hidden Trojan/bidi/zero-width Unicode characters."
                .to_string(),
        });
    }

    // 3. Explicit workspace scope for mutating workloads.
    if req.posture.is_mutating()
        && req.interface != DelegationInterface::InteractiveChat
        && (!req.enforce_strict_write_scope || req.owned_files.is_empty())
    {
        violations.push(DelegationPolicyViolation {
            control: "explicit_workspace_scope".to_string(),
            code: "DELEGATION_SCOPE_UNCONFINED".to_string(),
            severity: "high".to_string(),
            reason: "Mutating delegation requires `enforce_strict_write_scope=true` and non-empty `owned_files`.".to_string(),
        });
    }

    // 4. Mission boundaries for non-interactive multi-agent work.
    if req.scope == InviteContextScope::ProjectScoped
        && req.mission_id.as_deref().is_none_or(|m| m.trim().is_empty())
    {
        violations.push(DelegationPolicyViolation {
            control: "mission_boundaries".to_string(),
            code: "DELEGATION_MISSING_MISSION_BOUNDARY".to_string(),
            severity: "medium".to_string(),
            reason: "ProjectScoped delegation should carry an explicit `mission_id` boundary."
                .to_string(),
        });
    }

    // 5. Delegation depth cap (Article 4).
    if req.delegation_depth > MAX_SAFE_INVITE_DELEGATION_DEPTH {
        violations.push(DelegationPolicyViolation {
            control: "delegation_limits".to_string(),
            code: "DELEGATION_DEPTH_EXCEEDED".to_string(),
            severity: "high".to_string(),
            reason: format!(
                "Delegation depth {} exceeds cap {MAX_SAFE_INVITE_DELEGATION_DEPTH}.",
                req.delegation_depth
            ),
        });
    }

    // 6. Resource budgets (duration + token ceiling, Article 4).
    if req.max_runtime_ms == 0 || req.max_tokens == 0 {
        violations.push(DelegationPolicyViolation {
            control: "resource_budgets".to_string(),
            code: "DELEGATION_UNBOUNDED_BUDGET".to_string(),
            severity: "high".to_string(),
            reason: "Autonomous delegation requires finite `max_runtime_ms` and `max_tokens`."
                .to_string(),
        });
    }

    // 7. Cancellation propagation.
    if !req.cancellation_propagated {
        violations.push(DelegationPolicyViolation {
            control: "cancellation_propagation".to_string(),
            code: "DELEGATION_NO_CANCELLATION_TOKEN".to_string(),
            severity: "medium".to_string(),
            reason: "Delegated task must attach parent cancellation propagation.".to_string(),
        });
    }

    // 8. Completion & settlement requirement for non-chat background delegation.
    if req.interface != DelegationInterface::InteractiveChat && !req.settlement_required {
        violations.push(DelegationPolicyViolation {
            control: "completion_settlement".to_string(),
            code: "DELEGATION_NO_SETTLEMENT_CONTRACT".to_string(),
            severity: "medium".to_string(),
            reason: "Background delegation requires a defined completion/settlement contract."
                .to_string(),
        });
    }

    // 9. Human review gate for elevated autonomous postures or GUI control.
    if (req.posture.is_autonomous_elevated() || req.allow_gui_control) && !req.human_approved {
        violations.push(DelegationPolicyViolation {
            control: "human_review".to_string(),
            code: "DELEGATION_HUMAN_REVIEW_REQUIRED".to_string(),
            severity: "review".to_string(),
            reason: "Autonomous elevated posture or GUI control requires explicit human approval."
                .to_string(),
        });
    }

    let has_blocking = violations
        .iter()
        .any(|v| matches!(v.severity.as_str(), "critical" | "high"));
    let has_review_or_medium = violations
        .iter()
        .any(|v| matches!(v.severity.as_str(), "review" | "medium"));

    let recommended_verdict = if has_blocking {
        DelegationPolicyVerdict::Reject
    } else if has_review_or_medium {
        DelegationPolicyVerdict::RequireHumanReview
    } else {
        DelegationPolicyVerdict::Allow
    };

    let enforcement_applied =
        req.operating_mode.enforces_blocks() && recommended_verdict != DelegationPolicyVerdict::Allow;
    let effective_verdict = if enforcement_applied {
        recommended_verdict
    } else {
        DelegationPolicyVerdict::Allow
    };

    DelegationPolicyDecision {
        interface: req.interface,
        operating_mode: req.operating_mode,
        recommended_verdict,
        effective_verdict,
        enforcement_applied,
        violations,
    }
}
